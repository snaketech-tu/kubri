//! Kubeconfig files that use the same names. kubectl merges its files with the first one
//! winning: a later file's context of a name an earlier file has is left out, and a later
//! context whose cluster or user is named like one in an earlier file uses the earlier one, so
//! it reaches another server or signs in as someone else. That is common when every file a
//! company hands out names its context, cluster and user `default`.
//!
//! Kubri reads each context as it is in its own file instead. A context whose name an earlier
//! file has for another server gets a name made from its file's name, and a cluster or user that
//! would clash gets a name of its own. A context of a name an earlier file has for the same
//! server is left out, as kubectl leaves it out: it is the same cluster, whatever its namespace
//! or user, and settings kept under its name, such as production or locked, stay with it.
//! Nothing is stored: the names follow from the files each time they are read, and helm and
//! k9s plugins get the files as Kubri reads them.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use kube::config::{Kubeconfig, NamedAuthInfo, NamedCluster};
use serde_json::{Value, json};

/// The extension a renamed context carries with its name in its file, so Kubri can tell it is
/// the same context when its name changes (see `follow.rs`). kubectl keeps extensions as they are.
pub(crate) const NAME_IN_FILE: &str = "kubri.snaketech.eu/name-in-file";

/// The name `context` has in its kubeconfig file.
pub(crate) fn name_in_file(context: &kube::config::NamedContext) -> &str {
    context
        .context
        .as_ref()
        .and_then(|c| c.extensions.as_ref())
        .and_then(|e| e.iter().find(|e| e.name == NAME_IN_FILE))
        .and_then(|e| e.extension.as_str())
        .unwrap_or(&context.name)
}

/// A kubeconfig file as it was read.
pub(crate) struct Part {
    pub path: PathBuf,
    pub kubeconfig: Kubeconfig,
}

/// A kubeconfig file as Kubri reads it, merged after the files before it.
pub(crate) struct Fitted {
    pub path: PathBuf,
    pub kubeconfig: Kubeconfig,
    /// Contexts with a name of their own: the name in the file, then the one in Kubri.
    pub renamed: BTreeMap<String, String>,
    /// Contexts that keep their name but get a cluster or user of their own.
    pub separated: Vec<String>,
    /// Contexts an earlier file has for the same server, so this file's is left out.
    pub shadowed: Vec<String>,
}

impl Fitted {
    /// Whether Kubri reads it otherwise than kubectl would.
    pub(crate) fn changed(&self) -> bool {
        !self.renamed.is_empty() || !self.separated.is_empty()
    }
}

/// What the files read so far have, first one winning.
#[derive(Default)]
struct Earlier {
    /// Every context name in any of the files, so a new name takes none of them.
    taken: HashSet<String>,
    /// The contexts so far, as Kubri names them.
    contexts: HashSet<String>,
    /// The servers each context so far reaches, by its name in its file, to tell the same
    /// context from another: a later copy of a context Kubri renamed is still the same.
    seen: HashMap<String, Vec<Value>>,
    clusters: HashMap<String, Value>,
    users: HashMap<String, Value>,
}

/// The files in `parts`, in order, each with its clashes with the files before it taken apart.
pub(crate) fn fit(parts: Vec<Part>) -> Vec<Fitted> {
    let mut earlier = Earlier {
        taken: parts
            .iter()
            .flat_map(|p| p.kubeconfig.contexts.iter().map(|c| c.name.clone()))
            .collect(),
        ..Default::default()
    };
    parts
        .into_iter()
        .map(|part| fit_one(part, &mut earlier))
        .collect()
}

/// The server a context of `kubeconfig` reaches, with the file's own clusters first. Two
/// contexts of one name that reach the same server are one cluster, even when their namespace,
/// their user or the way a file writes a certificate differ, as when `kubens` changed one of
/// them or a token was renewed in one file only.
fn server_of(kubeconfig: &Kubeconfig, earlier: &Earlier, context: &str) -> Value {
    let Some(entry) = kubeconfig
        .contexts
        .iter()
        .find(|c| c.name == context)
        .and_then(|c| c.context.as_ref())
    else {
        return Value::Null;
    };
    match cluster_value(kubeconfig, &entry.cluster).or_else(|| earlier.clusters.get(&entry.cluster).cloned())
    {
        Some(cluster) => cluster.get("server").cloned().unwrap_or(Value::Null),
        None => json!({ "missing": entry.cluster }),
    }
}

fn cluster_value(kubeconfig: &Kubeconfig, name: &str) -> Option<Value> {
    let found = kubeconfig.clusters.iter().find(|c| c.name == name)?;
    serde_json::to_value(&found.cluster).ok()
}

fn user_value(kubeconfig: &Kubeconfig, name: &str) -> Option<Value> {
    let found = kubeconfig.auth_infos.iter().find(|a| a.name == name)?;
    serde_json::to_value(&found.auth_info).ok()
}

/// Whether this file has an entry `name` that an earlier file has otherwise.
fn clashes(own: Option<Value>, earlier: &HashMap<String, Value>, name: &str) -> bool {
    own.is_some_and(|own| earlier.get(name).is_some_and(|e| *e != own))
}

fn fit_one(part: Part, earlier: &mut Earlier) -> Fitted {
    let Part { path, mut kubeconfig } = part;
    let mut shadowed = Vec::new();
    let mut renaming = Vec::new();
    let mut separated = Vec::new();
    for named in &kubeconfig.contexts {
        let Some(entry) = &named.context else { continue };
        let entry_clashes = clashes(
            cluster_value(&kubeconfig, &entry.cluster),
            &earlier.clusters,
            &entry.cluster,
        ) || entry
            .user
            .as_ref()
            .is_some_and(|u| clashes(user_value(&kubeconfig, u), &earlier.users, u));
        let uses = server_of(&kubeconfig, earlier, &named.name);
        if earlier
            .seen
            .get(&named.name)
            .is_some_and(|seen| seen.contains(&uses))
        {
            shadowed.push(named.name.clone());
        } else if earlier.contexts.contains(&named.name) {
            renaming.push(named.name.clone());
        } else if entry_clashes {
            separated.push(named.name.clone());
        }
    }
    let renamed = new_names(&path, &kubeconfig, &renaming, &mut earlier.taken);
    for context in renamed.keys().chain(&separated) {
        let name = renamed.get(context).unwrap_or(context);
        own_entries(&mut kubeconfig, context, name, earlier);
    }
    for named in &mut kubeconfig.contexts {
        if let Some(name) = renamed.get(&named.name) {
            if let Some(context) = named.context.as_mut() {
                context
                    .extensions
                    .get_or_insert_with(Vec::new)
                    .push(kube::config::NamedExtension {
                        name: NAME_IN_FILE.to_owned(),
                        extension: Value::String(named.name.clone()),
                    });
            }
            named.name.clone_from(name);
        }
    }
    // `current-context` keeps its name: kubectl takes it as the context of that name in all the
    // files, the earlier file's, so Kubri starts where kubectl does.
    remember(&kubeconfig, &shadowed, &renamed, earlier);
    Fitted {
        path,
        kubeconfig,
        renamed,
        separated,
        shadowed,
    }
}

/// Notes what `kubeconfig` adds for the files after it; `renamed` maps the names in the file to
/// the ones in Kubri.
fn remember(
    kubeconfig: &Kubeconfig,
    shadowed: &[String],
    renamed: &BTreeMap<String, String>,
    earlier: &mut Earlier,
) {
    for named in &kubeconfig.contexts {
        if shadowed.contains(&named.name) || !earlier.contexts.insert(named.name.clone()) {
            continue;
        }
        let in_file = renamed
            .iter()
            .find(|(_, to)| **to == named.name)
            .map_or(&named.name, |(from, _)| from);
        let uses = server_of(kubeconfig, earlier, &named.name);
        earlier.seen.entry(in_file.clone()).or_default().push(uses);
    }
    for named in &kubeconfig.clusters {
        if let Some(value) = cluster_value(kubeconfig, &named.name) {
            earlier.clusters.entry(named.name.clone()).or_insert(value);
        }
    }
    for named in &kubeconfig.auth_infos {
        if let Some(value) = user_value(kubeconfig, &named.name) {
            earlier.users.entry(named.name.clone()).or_insert(value);
        }
    }
}

/// A name of its own for each context in `contexts`, taken from the file's name, or else from
/// the server's host. A file with several contexts adds the context's name, whether or not the
/// others clash, so the name does not change when another file later takes one of theirs.
fn new_names(
    path: &Path,
    kubeconfig: &Kubeconfig,
    contexts: &[String],
    taken: &mut HashSet<String>,
) -> BTreeMap<String, String> {
    let stem = file_stem(path);
    let mut names = BTreeMap::new();
    for context in contexts {
        let base = match &stem {
            Some(stem) if kubeconfig.contexts.len() > 1 => format!("{stem}-{context}"),
            Some(stem) => stem.clone(),
            None => server_host(kubeconfig, context).unwrap_or_else(|| context.clone()),
        };
        let name = free(&base, taken);
        taken.insert(name.clone());
        names.insert(context.clone(), name);
    }
    names
}

/// `base`, or with `-2`, `-3` and so on when it is taken.
fn free(base: &str, taken: &HashSet<String>) -> String {
    if !taken.contains(base) {
        return base.to_owned();
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|name| !taken.contains(name))
        .unwrap_or_default()
}

/// The file's name without its extension, unless it says nothing about the cluster.
fn file_stem(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_string_lossy();
    let lower = name.to_lowercase();
    let mut stem = name.as_ref();
    for extension in [".yaml", ".yml", ".json", ".conf", ".kubeconfig"] {
        if lower.ends_with(extension) {
            stem = &name[..name.len() - extension.len()];
            break;
        }
    }
    // A second download of the same file: `kubeconfig (1).yaml`.
    if let Some(open) = stem.rfind(" (")
        && stem.ends_with(')')
        && let digits = &stem[open + 2..stem.len() - 1]
        && !digits.is_empty()
        && digits.chars().all(|c| c.is_ascii_digit())
    {
        stem = &stem[..open];
    }
    let stem = stem.trim();
    let generic = [
        "",
        "config",
        "kubeconfig",
        "kube-config",
        "kube_config",
        "admin",
        "default",
    ];
    (!generic.contains(&stem.to_lowercase().as_str())).then(|| stem.to_owned())
}

/// The host of the server `context` reaches, as named in its file.
fn server_host(kubeconfig: &Kubeconfig, context: &str) -> Option<String> {
    let entry = kubeconfig
        .contexts
        .iter()
        .find(|c| c.name == context)?
        .context
        .as_ref()?;
    let server = kubeconfig
        .clusters
        .iter()
        .find(|c| c.name == entry.cluster)?
        .cluster
        .as_ref()?
        .server
        .as_deref()?;
    let authority = server.split_once("://").map_or(server, |(_, rest)| rest);
    let authority = authority.split('/').next()?;
    let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    let host = match host.strip_prefix('[') {
        Some(rest) => rest.split(']').next()?,
        None => host.split(':').next()?,
    };
    (!host.is_empty()).then(|| host.to_owned())
}

/// Gives the context `context`, called `name` in Kubri, its own copy of each cluster or user of
/// this file that an earlier file has otherwise.
fn own_entries(kubeconfig: &mut Kubeconfig, context: &str, name: &str, earlier: &Earlier) {
    let Some(index) = kubeconfig.contexts.iter().position(|c| c.name == context) else {
        return;
    };
    let Some(entry) = kubeconfig.contexts[index].context.clone() else {
        return;
    };
    let mut cluster_names: HashSet<String> = kubeconfig.clusters.iter().map(|c| c.name.clone()).collect();
    cluster_names.extend(earlier.clusters.keys().cloned());
    let mut user_names: HashSet<String> = kubeconfig.auth_infos.iter().map(|a| a.name.clone()).collect();
    user_names.extend(earlier.users.keys().cloned());
    let own = format!("kubri-{name}");

    if clashes(
        cluster_value(kubeconfig, &entry.cluster),
        &earlier.clusters,
        &entry.cluster,
    ) && let Some(found) = kubeconfig.clusters.iter().find(|c| c.name == entry.cluster)
    {
        let copy = NamedCluster {
            name: free(&own, &cluster_names),
            ..found.clone()
        };
        if let Some(e) = kubeconfig.contexts[index].context.as_mut() {
            e.cluster.clone_from(&copy.name);
        }
        kubeconfig.clusters.push(copy);
    }
    if let Some(user) = &entry.user
        && clashes(user_value(kubeconfig, user), &earlier.users, user)
        && let Some(found) = kubeconfig.auth_infos.iter().find(|a| &a.name == user)
    {
        let copy = NamedAuthInfo {
            name: free(&own, &user_names),
            ..found.clone()
        };
        if let Some(e) = kubeconfig.contexts[index].context.as_mut() {
            e.user = Some(copy.name.clone());
        }
        kubeconfig.auth_infos.push(copy);
    }
}

/// The folder in Kubri's config folder that holds the copies for tools.
const TOOLS_DIR: &str = "kubeconfigs-for-tools";

/// Writes the files Kubri reads otherwise than kubectl would, as Kubri reads them, for helm and
/// k9s plugins. Returns, for each such file, the copy to pass in its place, or `None` when there
/// is none, so the file is left out rather than passed as kubectl would read it. Copies of files
/// that no longer need one are removed.
pub(crate) fn write_for_tools(fitted: &[Fitted]) -> HashMap<PathBuf, Option<PathBuf>> {
    crate::config_dir()
        .map(|d| write_copies(&d.join(TOOLS_DIR), fitted))
        .unwrap_or_default()
}

/// [`write_for_tools`] into `dir`. Each copy is named after its file's path, so it keeps its
/// name while other files come and go, and a terminal that has it keeps working.
fn write_copies(dir: &Path, fitted: &[Fitted]) -> HashMap<PathBuf, Option<PathBuf>> {
    let mut written = HashMap::new();
    for file in fitted.iter().filter(|f| f.changed()) {
        let copy = dir.join(copy_name(&file.path));
        let usable = match write_copy(&copy, &file.kubeconfig) {
            Ok(()) => true,
            Err(err) => {
                // Another Kubri or a tool may hold it open; the copy written before still serves.
                tracing::warn!("could not write {}: {err}", copy.display());
                copy.is_file()
            }
        };
        written.insert(file.path.clone(), usable.then_some(copy));
    }
    let kept: HashSet<&PathBuf> = written.values().flatten().collect();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return written;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let temporary = path.extension().is_some_and(|e| e == "tmp");
        // A temporary file another write may still be filling; one left by a crash goes later.
        let fresh = entry
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|age| age.as_secs() < 60));
        if !kept.contains(&path) && !(temporary && fresh) {
            let _ = std::fs::remove_file(&path);
        }
    }
    written
}

/// The name of the copy of the file at `path`: its name, and a hash of the whole path, which is
/// the same in every Kubri.
pub(crate) fn copy_name(path: &Path) -> String {
    let stem = file_stem(path).unwrap_or_else(|| "kubeconfig".into());
    file_name(&stem, &path.to_string_lossy())
}

/// A file name made of `label`, with only letters, digits, `-` and `_`, and a hash of `hashed`.
pub(crate) fn file_name(label: &str, hashed: &str) -> String {
    let stem: String = label
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .take(60)
        .collect();
    // FNV-1a.
    let hash = hashed.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{stem}-{hash:016x}.yaml")
}

/// Writes `kubeconfig` to `path`, readable only by this user, unless it is there already.
pub(crate) fn write_copy(path: &Path, kubeconfig: &Kubeconfig) -> crate::Result<()> {
    // JSON is YAML too, and kubectl, helm and Kubri read it as a kubeconfig.
    let text = serde_json::to_string_pretty(kubeconfig)?;
    if std::fs::read_to_string(path).is_ok_and(|old| old == text) {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(dir)?;
    }
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let temp = path.with_extension(format!("{}-{n}.tmp", std::process::id()));
    crate::write_private(&temp, &text)?;
    std::fs::rename(&temp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&temp);
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file handed out with everything named `default`.
    fn handed_out(path: &str, server: &str, token: &str) -> Part {
        let text = format!(
            "clusters: [{{name: default, cluster: {{server: '{server}'}}}}]\n\
             users: [{{name: default, user: {{token: {token}}}}}]\n\
             contexts: [{{name: default, context: {{cluster: default, user: default}}}}]\n\
             current-context: default\n"
        );
        Part {
            path: path.into(),
            kubeconfig: Kubeconfig::from_yaml(&text).unwrap(),
        }
    }

    fn merged(fitted: &[Fitted]) -> Kubeconfig {
        fitted
            .iter()
            .map(|f| f.kubeconfig.clone())
            .try_fold(Kubeconfig::default(), Kubeconfig::merge)
            .unwrap()
    }

    /// The server and token `context` reaches in `kubeconfig`.
    fn reaches(kubeconfig: &Kubeconfig, context: &str) -> (String, String) {
        let entry = kubeconfig
            .contexts
            .iter()
            .find(|c| c.name == context)
            .unwrap()
            .context
            .clone()
            .unwrap();
        let cluster = kubeconfig
            .clusters
            .iter()
            .find(|c| c.name == entry.cluster)
            .unwrap();
        let user = kubeconfig
            .auth_infos
            .iter()
            .find(|a| Some(&a.name) == entry.user.as_ref())
            .unwrap();
        let token = user.auth_info.as_ref().unwrap().token.as_ref().unwrap();
        (
            cluster.cluster.as_ref().unwrap().server.clone().unwrap(),
            secrecy::ExposeSecret::expose_secret(token).to_owned(),
        )
    }

    #[test]
    fn names_each_handed_out_context_after_its_file() {
        let fitted = fit(vec![
            handed_out("/home/me/.kube/acme-office.yaml", "https://office:6443", "o"),
            handed_out("/home/me/Downloads/acme-lab.yml", "https://lab:6443", "l"),
            handed_out(
                "/home/me/Downloads/kubeconfig (1).yaml",
                "https://10.0.0.7:6443",
                "x",
            ),
            handed_out("/home/me/Downloads/config", "https://[fd00::1]:6443", "y"),
        ]);
        assert!(!fitted[0].changed());
        assert_eq!(
            fitted[1].renamed,
            BTreeMap::from([("default".into(), "acme-lab".into())])
        );
        assert_eq!(fitted[2].renamed["default"], "10.0.0.7");
        assert_eq!(fitted[3].renamed["default"], "fd00::1");
        // `current-context` names the context kubectl takes for it, the first file's.
        assert_eq!(fitted[1].kubeconfig.current_context.as_deref(), Some("default"));

        let all = merged(&fitted);
        let names: Vec<_> = all.contexts.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["default", "acme-lab", "10.0.0.7", "fd00::1"]);
        assert_eq!(all.current_context.as_deref(), Some("default"));
        // Each reaches its own server with its own token.
        assert_eq!(
            reaches(&all, "default"),
            ("https://office:6443".into(), "o".into())
        );
        assert_eq!(reaches(&all, "acme-lab"), ("https://lab:6443".into(), "l".into()));
        assert_eq!(
            reaches(&all, "10.0.0.7"),
            ("https://10.0.0.7:6443".into(), "x".into())
        );
    }

    #[test]
    fn leaves_out_a_context_an_earlier_file_has_the_same() {
        let fitted = fit(vec![
            handed_out("/a/office.yaml", "https://office:6443", "o"),
            handed_out("/a/copy-of-office.yaml", "https://office:6443", "o"),
        ]);
        assert!(!fitted[1].changed());
        assert_eq!(fitted[1].shadowed, ["default"]);
        assert_eq!(merged(&fitted).contexts.len(), 1);
    }

    /// A context the same server has twice is one cluster: a second name for it would have none
    /// of the settings kept for the first, such as production or locked.
    #[test]
    fn leaves_out_a_context_of_the_same_server_whatever_its_namespace_or_user() {
        let mut office = handed_out("/a/office.yaml", "https://office:6443", "o");
        if let Some(entry) = office.kubeconfig.contexts[0].context.as_mut() {
            entry.namespace = Some("shop".into());
        }
        let fitted = fit(vec![
            office,
            handed_out("/a/office-renewed.yaml", "https://office:6443", "renewed"),
        ]);
        assert!(!fitted[1].changed());
        assert_eq!(fitted[1].shadowed, ["default"]);
        let all = merged(&fitted);
        assert_eq!(all.contexts.len(), 1);
        assert_eq!(
            reaches(&all, "default"),
            ("https://office:6443".into(), "o".into())
        );
    }

    #[test]
    fn a_new_name_stays_when_more_contexts_of_its_file_clash() {
        let lab = || {
            Part {
            path: "/a/acme-lab.yaml".into(),
            kubeconfig: Kubeconfig::from_yaml(
                "contexts: [{name: default, context: {cluster: lab}}, {name: admin, context: {cluster: lab}}]\n",
            )
            .unwrap(),
        }
        };
        let office = |contexts: &str| Part {
            path: "/a/office.yaml".into(),
            kubeconfig: Kubeconfig::from_yaml(&format!("contexts: [{contexts}]\n")).unwrap(),
        };
        let fitted = fit(vec![office("{name: default, context: {cluster: office}}"), lab()]);
        assert_eq!(
            fitted[1].renamed,
            BTreeMap::from([("default".into(), "acme-lab-default".into())])
        );
        // The office gets an `admin` too: the lab's `default` keeps its name.
        let both = "{name: default, context: {cluster: office}}, {name: admin, context: {cluster: office}}";
        let fitted = fit(vec![office(both), lab()]);
        assert_eq!(fitted[1].renamed["default"], "acme-lab-default");
        assert_eq!(fitted[1].renamed["admin"], "acme-lab-admin");
    }

    #[test]
    fn gives_a_context_its_own_cluster_and_user_when_only_they_clash() {
        let office = handed_out("/a/office.yaml", "https://office:6443", "o");
        let lab = Part {
            path: "/a/lab.yaml".into(),
            kubeconfig: Kubeconfig::from_yaml(
                "clusters: [{name: default, cluster: {server: 'https://lab:6443'}}]\n\
                 users: [{name: default, user: {token: l}}, {name: kubri-lab, user: {token: other}}]\n\
                 contexts: [{name: lab, context: {cluster: default, user: default}}]\n",
            )
            .unwrap(),
        };
        let fitted = fit(vec![office, lab]);
        assert!(fitted[1].renamed.is_empty());
        assert_eq!(fitted[1].separated, ["lab"]);
        let all = merged(&fitted);
        assert_eq!(reaches(&all, "lab"), ("https://lab:6443".into(), "l".into()));
        assert_eq!(
            reaches(&all, "default"),
            ("https://office:6443".into(), "o".into())
        );
        let lab = all
            .contexts
            .iter()
            .find(|c| c.name == "lab")
            .unwrap()
            .context
            .clone()
            .unwrap();
        assert_eq!(lab.cluster, "kubri-lab");
        // `kubri-lab` is a user of the file already.
        assert_eq!(lab.user.as_deref(), Some("kubri-lab-2"));
    }

    #[test]
    fn a_new_name_takes_no_name_any_file_has() {
        let mut later = handed_out("/a/added.yaml", "https://other:6443", "z");
        later.kubeconfig.contexts[0].name = "lab".into();
        let fitted = fit(vec![
            handed_out("/a/office.yaml", "https://office:6443", "o"),
            handed_out("/a/lab.yaml", "https://lab:6443", "l"),
            later,
        ]);
        // `lab` belongs to the last file, so the second one's `default` is called `lab-2`.
        assert_eq!(fitted[1].renamed["default"], "lab-2");
        // The last keeps its name; only its cluster and user, `default` as in the first, are its own.
        assert!(fitted[2].renamed.is_empty());
        assert_eq!(fitted[2].separated, ["lab"]);
        let all = merged(&fitted);
        assert_eq!(reaches(&all, "lab"), ("https://other:6443".into(), "z".into()));
        assert_eq!(reaches(&all, "lab-2"), ("https://lab:6443".into(), "l".into()));
    }

    #[test]
    fn names_several_clashing_contexts_of_one_file_after_the_file_and_the_context() {
        let first = Part {
            path: "/a/office.yaml".into(),
            kubeconfig: Kubeconfig::from_yaml(
                "contexts: [{name: admin, context: {cluster: a}}, {name: view, context: {cluster: a}}]\n",
            )
            .unwrap(),
        };
        let second = Part {
            path: "/a/lab.yaml".into(),
            kubeconfig: Kubeconfig::from_yaml(
                "contexts: [{name: admin, context: {cluster: b}}, {name: view, context: {cluster: b}}]\n",
            )
            .unwrap(),
        };
        let fitted = fit(vec![first, second]);
        assert_eq!(
            fitted[1].renamed,
            BTreeMap::from([
                ("admin".into(), "lab-admin".into()),
                ("view".into(), "lab-view".into())
            ])
        );
    }

    #[test]
    fn reads_the_name_of_a_file() {
        let stem = |p: &str| file_stem(Path::new(p));
        assert_eq!(stem("/x/acme-office.yaml").as_deref(), Some("acme-office"));
        assert_eq!(stem("/x/Lab.KUBECONFIG").as_deref(), Some("Lab"));
        assert_eq!(stem("/x/team (2).yml").as_deref(), Some("team"));
        assert_eq!(stem("/x/kube-config.yaml"), None);
        assert_eq!(stem("/x/config"), None);
    }

    #[test]
    fn names_follow_the_order_of_the_files() {
        let office = || handed_out("/a/acme-office.yaml", "https://office:6443", "o");
        let lab = || handed_out("/a/acme-lab.yaml", "https://lab:6443", "l");
        // The first file keeps `default`; the later one is named after its file.
        let fitted = fit(vec![office(), lab()]);
        assert!(fitted[0].renamed.is_empty());
        assert_eq!(fitted[1].renamed["default"], "acme-lab");
        // The other way round, the names change places: `default` is now the lab, and settings
        // kept under a context's name go with the name, not with the cluster.
        let fitted = fit(vec![lab(), office()]);
        assert!(fitted[0].renamed.is_empty());
        assert_eq!(fitted[1].renamed["default"], "acme-office");
        let all = merged(&fitted);
        assert_eq!(reaches(&all, "default"), ("https://lab:6443".into(), "l".into()));
    }

    /// `text` written to `dir` as `name`, and read back as Kubri reads it.
    fn written(dir: &Path, name: &str, text: &str) -> Part {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        Part {
            kubeconfig: Kubeconfig::read_from(&path).unwrap(),
            path,
        }
    }

    fn handed_out_text(server: &str, token: &str) -> String {
        format!(
            "apiVersion: v1\nkind: Config\n\
             clusters: [{{name: default, cluster: {{server: '{server}'}}}}]\n\
             users: [{{name: default, user: {{token: {token}}}}}]\n\
             contexts: [{{name: default, context: {{cluster: default, user: default}}}}]\n\
             current-context: default\n"
        )
    }

    #[test]
    fn copies_only_files_kubri_reads_otherwise_and_never_the_first() {
        let dir = crate::k9s::tests::scratch("clashes-copies");
        let tools = dir.join("tools");
        std::fs::create_dir_all(&tools).unwrap();
        std::fs::write(tools.join("9-gone.yaml"), "{}").unwrap();
        let office = written(
            &dir,
            "acme-office.yaml",
            &handed_out_text("https://office:6443", "o"),
        );
        let lab = written(&dir, "acme-lab.yaml", &handed_out_text("https://lab:6443", "l"));
        let same = written(
            &dir,
            "office-again.yaml",
            &handed_out_text("https://office:6443", "o"),
        );
        let paths = [office.path.clone(), lab.path.clone(), same.path.clone()];

        let copies = write_copies(&tools, &fit(vec![office, lab, same]));
        // The first file and the exact duplicate are passed as they are.
        assert_eq!(copies.len(), 1);
        let copy = copies[&paths[1]].clone().unwrap();
        assert!(!copies.contains_key(&paths[0]) && !copies.contains_key(&paths[2]));
        // A copy no longer needed is removed.
        let left: Vec<_> = std::fs::read_dir(&tools)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .collect();
        assert_eq!(left, std::slice::from_ref(&copy));

        let read = Kubeconfig::read_from(&copy).unwrap();
        let names: Vec<_> = read.contexts.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["acme-lab"]);
        assert_eq!(read.current_context.as_deref(), Some("default"));
        assert_eq!(
            reaches(&read, "acme-lab"),
            ("https://lab:6443".into(), "l".into())
        );
        // The user's own file is not changed.
        assert_eq!(
            std::fs::read_to_string(&paths[1]).unwrap(),
            handed_out_text("https://lab:6443", "l")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn kubectl(kubeconfig: &[&Path], args: &[&str]) -> String {
        let output = std::process::Command::new("kubectl")
            .env("KUBECONFIG", std::env::join_paths(kubeconfig).unwrap())
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    }

    fn namespace(path: &Path, context: &str) -> Option<String> {
        let kubeconfig = Kubeconfig::read_from(path).unwrap();
        let found = kubeconfig.contexts.into_iter().find(|c| c.name == context)?;
        found.context?.namespace
    }

    /// What helm and k9s plugins see, checked with kubectl itself: the names Kubri shows, each
    /// with its own server and token, and where kubectl writes a change.
    #[test]
    #[ignore = "runs kubectl, which must be installed"]
    fn kubectl_reads_the_copies_as_kubri_does() {
        let dir = crate::k9s::tests::scratch("clashes-kubectl");
        let office = written(
            &dir,
            "acme-office.yaml",
            &handed_out_text("https://office:6443", "o"),
        );
        let lab = written(&dir, "acme-lab.yaml", &handed_out_text("https://lab:6443", "l"));
        let (office_path, lab_path) = (office.path.clone(), lab.path.clone());
        let tools = dir.join("tools");
        let copies = write_copies(&tools, &fit(vec![office, lab]));
        let copy = copies[&lab_path].clone().unwrap();
        let list = [office_path.as_path(), copy.as_path()];

        let mut names: Vec<_> = kubectl(&list, &["config", "get-contexts", "-o", "name"])
            .lines()
            .map(str::to_owned)
            .collect();
        names.sort();
        assert_eq!(names, ["acme-lab", "default"]);
        let reach = |context: &str| {
            let jsonpath = "-o=jsonpath={.clusters[0].cluster.server} {.users[0].user.token}";
            kubectl(
                &list,
                &[
                    "config",
                    "view",
                    "--raw",
                    "--minify",
                    "--context",
                    context,
                    jsonpath,
                ],
            )
        };
        assert_eq!(reach("default"), "https://office:6443 o");
        assert_eq!(reach("acme-lab"), "https://lab:6443 l");

        // A change to the first file's context goes to the user's own file.
        kubectl(&list, &["config", "set-context", "default", "--namespace=office"]);
        assert_eq!(namespace(&office_path, "default").as_deref(), Some("office"));
        // A change to a renamed context goes to the copy, as only the copy has that name; the
        // user's file stays as it was, and the next copy undoes the change.
        kubectl(&list, &["config", "set-context", "acme-lab", "--namespace=lab"]);
        assert_eq!(namespace(&copy, "acme-lab").as_deref(), Some("lab"));
        assert_eq!(namespace(&lab_path, "default"), None);
        let lab = Part {
            kubeconfig: Kubeconfig::read_from(&lab_path).unwrap(),
            path: lab_path,
        };
        let office = Part {
            kubeconfig: Kubeconfig::read_from(&office_path).unwrap(),
            path: office_path,
        };
        write_copies(&tools, &fit(vec![office, lab]));
        assert_eq!(namespace(&copy, "acme-lab"), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Two files with the same `default` user and token, checked with kubectl itself.
    #[test]
    #[ignore = "runs kubectl, which must be installed"]
    fn kubectl_reaches_both_servers_with_the_same_user() {
        let dir = crate::k9s::tests::scratch("clashes-same-user");
        let office = written(
            &dir,
            "acme-office.yaml",
            &handed_out_text("https://office:6443", "same"),
        );
        let lab = written(
            &dir,
            "acme-lab.yaml",
            &handed_out_text("https://lab:6443", "same"),
        );
        let (office_path, lab_path) = (office.path.clone(), lab.path.clone());
        let copies = write_copies(&dir.join("tools"), &fit(vec![office, lab]));
        let copy = copies[&lab_path].clone().unwrap();
        let list = [office_path.as_path(), copy.as_path()];

        let reach = |context: &str| {
            let jsonpath = "-o=jsonpath={.clusters[0].cluster.server} {.users[0].user.token}";
            kubectl(
                &list,
                &[
                    "config",
                    "view",
                    "--raw",
                    "--minify",
                    "--context",
                    context,
                    jsonpath,
                ],
            )
        };
        assert_eq!(reach("default"), "https://office:6443 same");
        assert_eq!(reach("acme-lab"), "https://lab:6443 same");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_copy_of_a_renamed_context_is_the_same_context() {
        let fitted = fit(vec![
            handed_out("/a/acme-office.yaml", "https://office:6443", "o"),
            handed_out("/a/acme-lab.yaml", "https://lab:6443", "l"),
            handed_out("/a/acme-lab-again.yaml", "https://lab:6443", "l"),
        ]);
        assert_eq!(fitted[1].renamed["default"], "acme-lab");
        // The same as the lab's `default`, which Kubri calls `acme-lab`: listed once.
        assert!(!fitted[2].changed());
        assert_eq!(fitted[2].shadowed, ["default"]);
        let all = merged(&fitted);
        let names: Vec<_> = all.contexts.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["default", "acme-lab"]);
    }

    #[test]
    fn a_copy_keeps_its_name_while_other_files_come_and_go() {
        let dir = crate::k9s::tests::scratch("clashes-stable");
        let tools = dir.join("tools");
        let text = |server: &str| handed_out_text(server, "t");
        let office = || written(&dir, "acme-office.yaml", &text("https://office:6443"));
        let lab = || written(&dir, "acme-lab.yaml", &text("https://lab:6443"));
        let lab_path = dir.join("acme-lab.yaml");
        let first = write_copies(&tools, &fit(vec![office(), lab()]))[&lab_path].clone();
        let test = written(&dir, "acme-test.yaml", &text("https://test:6443"));
        let second = write_copies(&tools, &fit(vec![test, office(), lab()]))[&lab_path].clone();
        assert!(first.is_some());
        assert_eq!(first, second);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_whose_copy_cannot_be_written_is_left_out() {
        let dir = crate::k9s::tests::scratch("clashes-unwritten");
        let tools = dir.join("tools");
        let office = written(
            &dir,
            "acme-office.yaml",
            &handed_out_text("https://office:6443", "o"),
        );
        let lab = written(&dir, "acme-lab.yaml", &handed_out_text("https://lab:6443", "l"));
        let lab_path = lab.path.clone();
        // A folder where the copy belongs, so it cannot be written.
        std::fs::create_dir_all(tools.join(copy_name(&lab_path))).unwrap();
        let copies = write_copies(&tools, &fit(vec![office, lab]));
        assert_eq!(copies[&lab_path], None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn empty_parentheses_stay_in_a_file_name() {
        assert_eq!(
            file_stem(Path::new("/x/acme ().yaml")).as_deref(),
            Some("acme ()")
        );
    }
}
