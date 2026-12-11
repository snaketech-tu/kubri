//! Contexts added in Kubri from a kubeconfig the user picks, kept apart from their own
//! kubeconfig files, which Kubri never changes.
//!
//! Each added context is one file in `kubeconfigs` in Kubri's config folder, with its cluster
//! and user renamed after the context so they cannot clash with entries of the same name in
//! other files. A context can be added under another name than the one in its file, such as
//! when every file a company hands out names its context `default`; its cluster and user are
//! then named after the new name. They are merged after the files in `KUBECONFIG`, and handed
//! to helm and k9s plugins the same way.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use kube::config::{Kubeconfig, NamedAuthInfo, NamedCluster, NamedContext};
use serde::Serialize;

use crate::{Error, Result};

/// One context of a kubeconfig about to be added.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NewContext {
    pub name: String,
    pub server: Option<String>,
    pub user: Option<String>,
    pub namespace: Option<String>,
    /// The command it runs to sign in, like `aws` or `gke-gcloud-auth-plugin`.
    pub exec: Option<String>,
    /// A context with this name is already there, so it can be added only under another name.
    pub taken: bool,
    /// Why it cannot be added under any name; `None` when it can.
    pub problem: Option<String>,
}

/// The names in the kubeconfig Kubri reads. An added context must not take the name of one of
/// its contexts, nor give its cluster or user the name of one there, as the earlier one would
/// win the merge and the context would use it.
#[derive(Debug, Default)]
pub(crate) struct Taken {
    contexts: HashSet<String>,
    /// The names of its clusters and users.
    entries: HashSet<String>,
}

impl Taken {
    pub(crate) fn of(kubeconfig: &Kubeconfig) -> Self {
        let clusters = kubeconfig.clusters.iter().map(|c| c.name.clone());
        let users = kubeconfig.auth_infos.iter().map(|a| a.name.clone());
        Taken {
            contexts: kubeconfig.contexts.iter().map(|c| c.name.clone()).collect(),
            entries: clusters.chain(users).collect(),
        }
    }

    /// Whether a context added as `name` would clash with what is there.
    fn has(&self, name: &str) -> bool {
        self.contexts.contains(name) || self.entries.contains(&entry_name(name))
    }
}

/// The name of the cluster and user of the context added as `context`.
fn entry_name(context: &str) -> String {
    format!("kubri-{context}")
}

/// The folder of added contexts.
pub(crate) fn dir() -> Option<PathBuf> {
    crate::config_dir().map(|d| d.join("kubeconfigs"))
}

/// The files of added contexts, in a stable order.
pub(crate) fn files() -> Vec<PathBuf> {
    dir().map(|d| files_in(&d)).unwrap_or_default()
}

fn files_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "yaml"))
        .collect();
    files.sort();
    files
}

/// Reads pasted or dropped kubeconfig text; several documents are merged.
pub(crate) fn parse(text: &str) -> Result<Kubeconfig> {
    Kubeconfig::from_yaml(text).map_err(|e| Error::InvalidKubeconfig(e.to_string()))
}

/// A path written relative to the kubeconfig it came from, which Kubri cannot resolve.
fn relative(path: &Option<String>) -> Option<&str> {
    path.as_deref()
        .filter(|p| !p.is_empty() && !Path::new(p).is_absolute())
}

/// A path to a file, absolute or not.
fn named(path: &Option<String>) -> Option<&str> {
    path.as_deref().filter(|p| !p.is_empty())
}

/// The contexts of `new`, whether their names are taken, and why any of them cannot be added.
///
/// `local` says whether a context may run commands and read files on the machine Kubri runs
/// on. On a web server that machine is the server, and everyone who signs in could use a
/// context they add to run commands there, or to send a file from there to a server of their
/// choice as a token. So the server allows it only where it allows local terminals.
pub(crate) fn inspect(new: &Kubeconfig, taken: &Taken, local: bool) -> Vec<NewContext> {
    new.contexts
        .iter()
        .map(|named_context| {
            let context = named_context.context.as_ref();
            let cluster_name = context.map(|c| c.cluster.clone()).unwrap_or_default();
            let user_name = context.and_then(|c| c.user.clone());
            let cluster = new
                .clusters
                .iter()
                .find(|c| c.name == cluster_name)
                .and_then(|c| c.cluster.as_ref());
            let user = user_name
                .as_ref()
                .and_then(|u| new.auth_infos.iter().find(|a| &a.name == u))
                .and_then(|a| a.auth_info.as_ref());
            // Each file a context can name, with the field that holds the content instead.
            let files = [
                (cluster.map(|c| &c.certificate_authority), "certificate-authority-data"),
                (user.map(|u| &u.client_certificate), "client-certificate-data"),
                (user.map(|u| &u.client_key), "client-key-data"),
                (user.map(|u| &u.token_file), "token"),
            ];
            // An exec plugin, or the gcp auth provider's `cmd-path`.
            let command = user.and_then(|u| u.exec.as_ref()).and_then(|e| e.command.clone()).or_else(|| {
                user.and_then(|u| u.auth_provider.as_ref())
                    .and_then(|p| p.config.get("cmd-path").cloned())
            });
            let problem = if cluster.is_none() {
                Some(format!("Its cluster `{cluster_name}` is not in the file"))
            } else if user_name.is_some() && user.is_none() {
                Some(format!("Its user `{}` is not in the file", user_name.clone().unwrap_or_default()))
            } else if !local && let Some(command) = &command {
                Some(format!(
                    "It signs in by running `{command}` on the server, which the server allows only when started with KUBRI_LOCAL_TERMINAL=true"
                ))
            } else if !local {
                files.iter().find_map(|&(path, data)| {
                    let file = named(path?)?;
                    Some(format!(
                        "It reads the file `{file}` on the server; put the file's content in `{data}` instead"
                    ))
                })
            } else {
                files.iter().find_map(|&(path, _)| relative(path?)).map(|file| {
                    format!(
                        "It names the file `{file}` relative to where the kubeconfig was; add the kubeconfig to KUBECONFIG instead, or use an absolute path"
                    )
                })
            };
            NewContext {
                name: named_context.name.clone(),
                server: cluster.and_then(|c| c.server.clone()),
                user: user_name,
                namespace: context.and_then(|c| c.namespace.clone()),
                exec: command,
                taken: taken.has(&named_context.name),
                problem,
            }
        })
        .collect()
}

/// `name` as a file name: letters, digits, dots, dashes and underscores.
fn file_stem(name: &str) -> String {
    let stem: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    stem.trim_start_matches('.').chars().take(80).collect()
}

/// The kubeconfig with only `context`, named `name`, its cluster and user renamed after `name`.
fn single(new: &Kubeconfig, context: &str, name: &str) -> Result<Kubeconfig> {
    let named = new
        .contexts
        .iter()
        .find(|c| c.name == context)
        .ok_or_else(|| Error::UnknownContext(context.to_owned()))?;
    let mut entry = named.context.clone().unwrap_or_default();
    let own = entry_name(name);
    let cluster = new
        .clusters
        .iter()
        .find(|c| c.name == entry.cluster)
        .map(|c| NamedCluster {
            name: own.clone(),
            ..c.clone()
        });
    let user = entry
        .user
        .as_ref()
        .and_then(|u| new.auth_infos.iter().find(|a| &a.name == u))
        .map(|a| NamedAuthInfo {
            name: own.clone(),
            ..a.clone()
        });
    entry.cluster = own.clone();
    if user.is_some() {
        entry.user = Some(own);
    }
    Ok(Kubeconfig {
        api_version: Some("v1".into()),
        kind: Some("Config".into()),
        clusters: cluster.into_iter().collect(),
        auth_infos: user.into_iter().collect(),
        contexts: vec![NamedContext {
            name: name.to_owned(),
            context: Some(entry),
            ..named.clone()
        }],
        ..Default::default()
    })
}

/// Each context of `names` with the name it is added under: its own, or the one in `rename`.
/// Every context must be one [`inspect`] found no problem with, for the same `local`, and every
/// name must be free.
fn plan<'a>(
    new: &Kubeconfig,
    names: &'a [String],
    rename: &'a BTreeMap<String, String>,
    taken: &Taken,
    local: bool,
) -> Result<Vec<(&'a str, &'a str)>> {
    let checked = inspect(new, taken, local);
    let mut planned = Vec::new();
    for name in names {
        match checked.iter().find(|c| &c.name == name) {
            None => return Err(Error::UnknownContext(name.clone())),
            Some(NewContext { problem: Some(p), .. }) => {
                return Err(Error::InvalidKubeconfig(format!("{name}: {p}")));
            }
            Some(_) => {}
        }
        let to = rename.get(name).unwrap_or(name).trim();
        if to.is_empty() {
            return Err(Error::Unsupported(format!("{name}: give the context a name")));
        }
        if taken.contexts.contains(to) {
            return Err(Error::Unsupported(format!(
                "there is already a context named {to}; add it under another name"
            )));
        }
        if taken.entries.contains(&entry_name(to)) {
            return Err(Error::Unsupported(format!(
                "there is already a cluster or user named {}; add the context under another name",
                entry_name(to)
            )));
        }
        if planned.iter().any(|&(_, other)| other == to) {
            return Err(Error::Unsupported(format!(
                "two contexts would be named {to}; give each its own name"
            )));
        }
        planned.push((name.as_str(), to));
    }
    Ok(planned)
}

/// Writes one file per context in `names`, each under its name in `rename` if it has one there,
/// readable only by the user since it holds credentials.
pub(crate) fn add(
    dir: &Path,
    new: &Kubeconfig,
    names: &[String],
    rename: &BTreeMap<String, String>,
    taken: &Taken,
    local: bool,
) -> Result<()> {
    let planned = plan(new, names, rename, taken, local)?;
    std::fs::create_dir_all(dir)?;
    for (context, name) in planned {
        // JSON is YAML too, and kubectl, helm and Kubri read it as a kubeconfig.
        let text = serde_json::to_string_pretty(&single(new, context, name)?)?;
        let stem = file_stem(name);
        let mut path = dir.join(format!("{stem}.yaml"));
        let mut n = 2;
        while path.exists() {
            path = dir.join(format!("{stem}-{n}.yaml"));
            n += 1;
        }
        write_private(&path, &text)?;
    }
    Ok(())
}

fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)?.write_all(text.as_bytes())
}

/// Removes `file`, an added context's file; false when it is not one in `dir`. Which file holds
/// a context comes from the kubeconfig as Kubri reads it, as Kubri may name an added context
/// otherwise than its file does.
pub(crate) fn remove(dir: &Path, file: &Path) -> Result<bool> {
    if !files_in(dir).iter().any(|f| f == file) {
        return Ok(false);
    }
    std::fs::remove_file(file)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"
apiVersion: v1
kind: Config
clusters:
- name: default
  cluster: { server: "https://10.0.0.1:6443", certificate-authority-data: Y2E= }
- name: rel
  cluster: { server: "https://10.0.0.2:6443", certificate-authority: ca.crt }
users:
- name: default
  user: { token: secret-token }
- name: eks
  user:
    exec: { apiVersion: client.authentication.k8s.io/v1beta1, command: aws, args: [eks, get-token] }
- name: google
  user:
    auth-provider: { name: gcp, config: { cmd-path: /usr/bin/gcloud, cmd-args: config config-helper } }
- name: from-files
  user: { tokenFile: /var/run/secrets/kubernetes.io/serviceaccount/token }
contexts:
- name: lab
  context: { cluster: default, user: default, namespace: shop }
- name: prod
  context: { cluster: default, user: eks }
- name: relative
  context: { cluster: rel, user: default }
- name: lost
  context: { cluster: nowhere, user: default }
- name: gcp
  context: { cluster: default, user: google }
- name: files
  context: { cluster: default, user: from-files }
"#;

    #[test]
    fn says_what_can_be_added() {
        let new = parse(FILE).unwrap();
        let taken = Taken {
            contexts: ["prod".to_owned()].into(),
            ..Default::default()
        };
        let found = inspect(&new, &taken, true);
        let problem = |name: &str| found.iter().find(|c| c.name == name).unwrap().problem.clone();
        assert_eq!(problem("lab"), None);
        // A taken name is no problem: the context can be added under another one.
        assert_eq!(problem("prod"), None);
        assert!(found.iter().find(|c| c.name == "prod").unwrap().taken);
        assert!(!found.iter().find(|c| c.name == "lab").unwrap().taken);
        assert!(problem("relative").unwrap().contains("`ca.crt`"));
        assert!(problem("lost").unwrap().contains("`nowhere`"));
        assert_eq!(problem("files"), None);
        assert_eq!(problem("gcp"), None);
        let gcp = found.iter().find(|c| c.name == "gcp").unwrap();
        assert_eq!(gcp.exec.as_deref(), Some("/usr/bin/gcloud"));
        let lab = &found[0];
        assert_eq!(lab.server.as_deref(), Some("https://10.0.0.1:6443"));
        assert_eq!(lab.namespace.as_deref(), Some("shop"));
        assert_eq!(found[1].exec.as_deref(), Some("aws"));
    }

    #[test]
    fn a_server_runs_no_commands_and_reads_no_files_for_added_contexts() {
        let new = parse(FILE).unwrap();
        let found = inspect(&new, &Taken::default(), false);
        let problem = |name: &str| found.iter().find(|c| c.name == name).unwrap().problem.clone();
        assert_eq!(problem("lab"), None);
        let prod = problem("prod").unwrap();
        assert!(prod.contains("running `aws`"), "{prod}");
        assert!(prod.contains("KUBRI_LOCAL_TERMINAL=true"), "{prod}");
        assert!(problem("gcp").unwrap().contains("running `/usr/bin/gcloud`"));
        let files = problem("files").unwrap();
        assert!(
            files.contains("`/var/run/secrets/kubernetes.io/serviceaccount/token`"),
            "{files}"
        );
        assert!(files.contains("`token`"), "{files}");
        assert!(
            problem("relative")
                .unwrap()
                .contains("`certificate-authority-data`")
        );

        let dir = std::env::temp_dir().join(format!("kubri-added-server-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for name in ["prod", "gcp", "files"] {
            assert!(add(&dir, &new, &[name.into()], &none(), &Taken::default(), false).is_err());
        }
        assert!(files_in(&dir).is_empty());
        add(&dir, &new, &["lab".into()], &none(), &Taken::default(), false).unwrap();
        assert_eq!(files_in(&dir).len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn adds_and_removes_one_file_per_context() {
        let dir = std::env::temp_dir().join(format!("kubri-added-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let new = parse(FILE).unwrap();
        let free = Taken::default();
        add(&dir, &new, &["lab".into(), "prod".into()], &none(), &free, true).unwrap();
        assert!(add(&dir, &new, &["relative".into()], &none(), &free, true).is_err());
        let files = files_in(&dir);
        assert_eq!(files.len(), 2);

        let lab = Kubeconfig::read_from(&files[0]).unwrap();
        assert_eq!(lab.contexts[0].name, "lab");
        let entry = lab.contexts[0].context.as_ref().unwrap();
        assert_eq!(entry.cluster, "kubri-lab");
        assert_eq!(entry.user.as_deref(), Some("kubri-lab"));
        assert_eq!(entry.namespace.as_deref(), Some("shop"));
        assert_eq!(lab.clusters[0].name, "kubri-lab");
        use secrecy::ExposeSecret;
        let token = lab.auth_infos[0]
            .auth_info
            .as_ref()
            .unwrap()
            .token
            .as_ref()
            .unwrap();
        assert_eq!(token.expose_secret(), "secret-token");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&files[0]).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }

        let lab = files_in(&dir)
            .into_iter()
            .find(|f| Kubeconfig::read_from(f).unwrap().contexts[0].name == "lab")
            .unwrap();
        assert!(remove(&dir, &lab).unwrap());
        assert!(!remove(&dir, &lab).unwrap());
        // Only files of added contexts.
        let elsewhere = std::env::temp_dir().join("kubri-not-added.yaml");
        assert!(!remove(&dir, &elsewhere).unwrap());
        assert_eq!(files_in(&dir).len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn none() -> BTreeMap<String, String> {
        BTreeMap::new()
    }

    /// A file as some companies hand them out: every one names its context, cluster and user
    /// `default`.
    fn handed_out(server: &str, token: &str) -> Kubeconfig {
        parse(&format!(
            r#"
clusters: [{{name: default, cluster: {{server: "{server}"}}}}]
users: [{{name: default, user: {{token: {token}}}}}]
contexts: [{{name: default, context: {{cluster: default, user: default}}}}]
"#
        ))
        .unwrap()
    }

    #[test]
    fn adds_a_context_under_another_name_with_its_own_cluster_and_user() {
        let dir = std::env::temp_dir().join(format!("kubri-added-renamed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let names = ["default".to_owned()];
        let as_name = |to: &str| BTreeMap::from([("default".to_owned(), to.to_owned())]);
        let merged = || {
            let files = files_in(&dir);
            let mut merged = Kubeconfig::read_from(&files[0]).unwrap();
            for file in &files[1..] {
                merged = merged.merge(Kubeconfig::read_from(file).unwrap()).unwrap();
            }
            merged
        };

        let office = handed_out("https://office:6443", "office-token");
        add(&dir, &office, &names, &as_name("office"), &Taken::default(), true).unwrap();
        let lab = handed_out("https://lab:6443", "lab-token");
        let taken = Taken::of(&merged());
        // `default` is still free, as the first one was renamed; `office` is not.
        assert!(!inspect(&lab, &taken, true)[0].taken);
        let err = add(&dir, &lab, &names, &as_name("office"), &taken, true).unwrap_err();
        assert!(
            err.to_string().contains("already a context named office"),
            "{err}"
        );
        assert!(add(&dir, &lab, &names, &as_name(" "), &taken, true).is_err());
        add(&dir, &lab, &names, &as_name("lab"), &taken, true).unwrap();

        // Each context reaches its own server with its own token after the merge.
        let merged = merged();
        use secrecy::ExposeSecret;
        for (context, server, token) in [
            ("office", "https://office:6443", "office-token"),
            ("lab", "https://lab:6443", "lab-token"),
        ] {
            let entry = merged.contexts.iter().find(|c| c.name == context).unwrap();
            let entry = entry.context.as_ref().unwrap();
            let cluster = merged.clusters.iter().find(|c| c.name == entry.cluster).unwrap();
            assert_eq!(cluster.cluster.as_ref().unwrap().server.as_deref(), Some(server));
            let user = entry.user.as_ref().unwrap();
            let user = merged.auth_infos.iter().find(|a| &a.name == user).unwrap();
            let secret = user.auth_info.as_ref().unwrap().token.as_ref().unwrap();
            assert_eq!(secret.expose_secret(), token);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_new_name_cannot_clash() {
        let new = parse(FILE).unwrap();
        let names = ["lab".to_owned(), "gcp".to_owned()];
        let both = BTreeMap::from([
            ("lab".to_owned(), "same".to_owned()),
            ("gcp".to_owned(), "same".to_owned()),
        ]);
        let err = plan(&new, &names, &both, &Taken::default(), true).unwrap_err();
        assert!(
            err.to_string().contains("two contexts would be named same"),
            "{err}"
        );
        // A cluster or user of the name an added context would give its own also blocks it.
        let taken = Taken {
            entries: ["kubri-mine".to_owned()].into(),
            ..Default::default()
        };
        let mine = BTreeMap::from([("lab".to_owned(), "mine".to_owned())]);
        let err = plan(&new, &names[..1], &mine, &taken, true).unwrap_err();
        assert!(
            err.to_string().contains("a cluster or user named kubri-mine"),
            "{err}"
        );
        let planned = plan(&new, &names, &mine, &Taken::default(), true).unwrap();
        assert_eq!(planned, [("lab", "mine"), ("gcp", "gcp")]);
        // Spaces around a name are left out, before it is checked.
        let spaced = BTreeMap::from([("lab".to_owned(), " office ".to_owned())]);
        let taken = Taken {
            contexts: ["office".to_owned()].into(),
            ..Default::default()
        };
        let err = plan(&new, &names[..1], &spaced, &taken, true).unwrap_err();
        assert!(err.to_string().contains("context named office;"), "{err}");
        let planned = plan(&new, &names[..1], &spaced, &Taken::default(), true).unwrap();
        assert_eq!(planned, [("lab", "office")]);
    }

    #[test]
    fn file_names_stay_in_the_folder() {
        assert_eq!(
            file_stem("arn:aws:eks:eu-west-1:1:cluster/prod"),
            "arn_aws_eks_eu-west-1_1_cluster_prod"
        );
        assert_eq!(file_stem("../../etc"), "_.._etc");
    }
}
