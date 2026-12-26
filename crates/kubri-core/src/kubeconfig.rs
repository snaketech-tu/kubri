//! Kubeconfigs read the way kubectl reads them. kube-rs parses the same files, but it accepts
//! and refuses different things than client-go: it stops at a missing file in `KUBECONFIG`,
//! refuses a token user with a leftover client key, sends an empty token instead of reading
//! `tokenFile`, runs an exec plugin next to a client certificate, and takes settings kubectl
//! rejects. This follows client-go's loader, its check before connecting (`ConfirmUsable`)
//! and its transport, with kubectl's messages, so that a context works in Kubri when it works
//! in kubectl and fails when kubectl fails.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use http::{HeaderName, HeaderValue};
use kube::config::{AuthInfo, Cluster, Kubeconfig, KubeconfigError};
use secrecy::{ExposeSecret, SecretString};

use crate::clashes::{Fitted, Part};
use crate::{Error, Result};

const EXEC_V1: &str = "client.authentication.k8s.io/v1";
const EXEC_V1BETA1: &str = "client.authentication.k8s.io/v1beta1";
const EXEC_V1ALPHA1: &str = "client.authentication.k8s.io/v1alpha1";

/// Loads the files listed in `KUBECONFIG`, merged with the first one winning, or
/// `~/.kube/config`, then the files chosen in Kubri and the contexts added there. Listed
/// files that do not exist are skipped, as in kubectl. Contexts of the same name, and clusters
/// and users that would mix, are kept apart as in [`crate::clashes`].
pub(crate) fn read() -> Result<Kubeconfig, String> {
    let fitted = crate::clashes::fit(sources()?);
    // Kept current here too, so a copy no longer needed, with its credentials, goes right away.
    crate::clashes::write_for_tools(&fitted);
    let kept_apart = needs_own_file(&fitted, &own_paths());
    let mut merged = merge(fitted)?;
    mark_kept_apart(&mut merged, &kept_apart);
    Ok(merged)
}

/// The extension a context carries in the merged kubeconfig when [`needs_own_file`] says so,
/// so whoever lists the contexts goes by the same reading of the files as the connection.
const KEPT_APART: &str = "kubri.snaketech.eu/kept-apart";

fn mark_kept_apart(merged: &mut Kubeconfig, names: &HashSet<String>) {
    for named in &mut merged.contexts {
        let Some(context) = named.context.as_mut() else {
            continue;
        };
        unmark_kept_apart(context);
        if names.contains(&named.name) {
            context
                .extensions
                .get_or_insert_with(Vec::new)
                .push(kube::config::NamedExtension {
                    name: KEPT_APART.to_owned(),
                    extension: serde_json::Value::Bool(true),
                });
        }
    }
}

/// Removes the mark from `context`: it is for Kubri only, never for a file it writes.
pub(crate) fn unmark_kept_apart(context: &mut kube::config::Context) {
    if let Some(extensions) = context.extensions.as_mut() {
        extensions.retain(|e| e.name != KEPT_APART);
        if extensions.is_empty() {
            context.extensions = None;
        }
    }
}

/// The contexts of `merged` that need a file of their own for kubectl, as [`read`] marked them.
pub(crate) fn kept_apart(merged: &Kubeconfig) -> HashSet<String> {
    merged
        .contexts
        .iter()
        .filter(|named| {
            named
                .context
                .as_ref()
                .and_then(|c| c.extensions.as_ref())
                .is_some_and(|e| e.iter().any(|e| e.name == KEPT_APART))
        })
        .map(|named| named.name.clone())
        .collect()
}

/// The contexts added in Kubri, as Kubri names them, with the file of each.
pub(crate) fn added_contexts() -> HashMap<String, PathBuf> {
    let added = crate::added::files();
    if added.is_empty() {
        return HashMap::new();
    }
    sources()
        .map(|parts| added_in(crate::clashes::fit(parts), &added))
        .unwrap_or_default()
}

/// The contexts of `fitted` that come from the files in `added`, with the file of each.
fn added_in(fitted: Vec<Fitted>, added: &[PathBuf]) -> HashMap<String, PathBuf> {
    let mut found = HashMap::new();
    for file in fitted {
        if !added.contains(&file.path) {
            continue;
        }
        for context in file.kubeconfig.contexts {
            if !file.shadowed.contains(&context.name) {
                found.insert(context.name, file.path.clone());
            }
        }
    }
    found
}

/// The contexts that plain `kubectl --context <name>`, with the user's own kubeconfig, would not
/// find or would read with another file's cluster or user: those Kubri renamed or gave a cluster
/// or user of their own, and those in files chosen or added in Kubri, which kubectl does not
/// read. A shadowed context is the earlier file's, which kubectl finds by its name.
fn needs_own_file(fitted: &[Fitted], own: &[PathBuf]) -> HashSet<String> {
    let mut found = HashSet::new();
    for file in fitted {
        let unknown_to_kubectl = !own.contains(&file.path);
        for context in &file.kubeconfig.contexts {
            let name = &context.name;
            let read_otherwise = file.renamed.values().any(|n| n == name) || file.separated.contains(name);
            if !file.shadowed.contains(name) && (read_otherwise || unknown_to_kubectl) {
                found.insert(name.clone());
            }
        }
    }
    found
}

/// A kubeconfig with only `name`, its cluster and its user as `merged` has them, so kubectl
/// reaches the context as Kubri does whichever files define its parts; `None` for an unknown
/// context.
fn alone(merged: &Kubeconfig, name: &str) -> Option<Kubeconfig> {
    let mut context = merged.contexts.iter().find(|c| c.name == name)?.clone();
    unmark_kept_apart(context.context.as_mut()?);
    let entry = context.context.as_ref()?;
    let clusters = merged
        .clusters
        .iter()
        .filter(|c| c.name == entry.cluster)
        .take(1)
        .cloned()
        .collect();
    let auth_infos = entry
        .user
        .as_ref()
        .and_then(|user| merged.auth_infos.iter().find(|a| &a.name == user))
        .cloned()
        .into_iter()
        .collect();
    Some(Kubeconfig {
        current_context: Some(name.to_owned()),
        contexts: vec![context],
        clusters,
        auth_infos,
        ..Kubeconfig::default()
    })
}

/// Writes a kubeconfig of its own for each of `names`, as [`alone`] makes it, in
/// `kubeconfigs-for-kubectl` in Kubri's config folder, readable only by the user. Returns the
/// file of each context written.
pub(crate) fn write_for_kubectl(merged: &Kubeconfig, names: &HashSet<String>) -> HashMap<String, PathBuf> {
    crate::config_dir()
        .map(|d| write_alone(&d.join("kubeconfigs-for-kubectl"), merged, names))
        .unwrap_or_default()
}

/// How long a file another Kubri may still hand out is kept after it was last written or
/// handed out.
const KEEP_FOR_KUBECTL: std::time::Duration = std::time::Duration::from_secs(30 * 24 * 60 * 60);

/// [`write_for_kubectl`] into `dir`. Each file is named after its context and what it holds, so
/// Kubris that read other files never write over each other's. A file is marked as handed out
/// each time, and files no Kubri handed out for 30 days go, with any temporary file left behind.
fn write_alone(dir: &Path, merged: &Kubeconfig, names: &HashSet<String>) -> HashMap<String, PathBuf> {
    let mut written = HashMap::new();
    for name in names {
        let Some(kubeconfig) = alone(merged, name) else {
            continue;
        };
        let Ok(mut held) = serde_json::to_value(&kubeconfig) else {
            continue;
        };
        // Parts of a user, such as a command's environment, come in another order each time.
        held.sort_all_objects();
        // Named after the context only: what it holds goes into the hash, never into the name.
        let path = dir.join(crate::clashes::file_name(name, &format!("{name}\n{held}")));
        // Marks it as handed out, so another Kubri does not remove it; the name says what it
        // holds, so a file there is up to date. One that is not there, or just went, is written.
        let handed_out = std::fs::File::options()
            .append(true)
            .open(&path)
            .and_then(|file| file.set_modified(std::time::SystemTime::now()));
        if handed_out.is_err()
            && let Err(err) = crate::clashes::write_copy(&path, &kubeconfig)
        {
            tracing::warn!("could not write {}: {err}", path.display());
            continue;
        }
        written.insert(name.clone(), path);
    }
    let kept: HashSet<&PathBuf> = written.values().collect();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let old = entry
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t.elapsed().is_ok_and(|age| age > KEEP_FOR_KUBECTL));
            if old && !kept.contains(&path) {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
    written
}

/// Every file Kubri reads, in order, as read.
pub(crate) fn sources() -> Result<Vec<Part>, String> {
    let own = own_paths();
    let mut result = read_own();
    for path in crate::chosen::files() {
        if !own.contains(&path) {
            result = join(
                result,
                read_parts(std::slice::from_ref(&path)),
                "a file chosen in Kubri",
            );
        }
    }
    let added = crate::added::files();
    if !added.is_empty() {
        result = join(result, read_parts(&added), "the contexts added in Kubri");
    }
    result
}

/// The files of `fitted` merged in order, the first one winning.
fn merge(fitted: Vec<Fitted>) -> Result<Kubeconfig, String> {
    fitted
        .into_iter()
        .map(|f| f.kubeconfig)
        .try_fold(Kubeconfig::default(), Kubeconfig::merge)
        .map_err(|e| e.to_string())
}

/// `base` with `extra` after it. Without a kubeconfig of their own, the extra contexts are all
/// there is; a broken extra file only leaves itself out.
fn join(
    base: Result<Vec<Part>, String>,
    extra: Result<Vec<Part>, String>,
    what: &str,
) -> Result<Vec<Part>, String> {
    match (base, extra) {
        (Ok(mut base), Ok(extra)) => {
            base.extend(extra);
            Ok(base)
        }
        (Ok(base), Err(err)) => {
            tracing::warn!("left out {what}: {err}");
            Ok(base)
        }
        (Err(err), Ok(extra)) => {
            tracing::warn!("{err}");
            Ok(extra)
        }
        (Err(err), Err(_)) => Err(err),
    }
}

/// The files in `KUBECONFIG`, or `~/.kube/config` when it is not set.
pub(crate) fn own_paths() -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = Vec::new();
    if let Some(value) = std::env::var_os("KUBECONFIG") {
        for path in std::env::split_paths(&value) {
            if !path.as_os_str().is_empty() && !paths.contains(&path) {
                paths.push(path);
            }
        }
    }
    if paths.is_empty() {
        paths.extend(dirs::home_dir().map(|h| h.join(".kube").join("config")));
    }
    paths
}

/// The value of `KUBECONFIG` for helm and k9s plugins: the user's files, the files chosen in
/// Kubri, then the contexts added there. A file Kubri reads otherwise than kubectl would, as it
/// has a context or entry of a name an earlier file has, is passed as Kubri reads it.
pub(crate) fn env_value() -> std::ffi::OsString {
    let mut paths = own_paths();
    for path in crate::chosen::files() {
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    paths.extend(crate::added::files());
    let copies = sources()
        .map(|parts| crate::clashes::write_for_tools(&crate::clashes::fit(parts)))
        .unwrap_or_default();
    std::env::join_paths(for_tools(paths, &copies)).unwrap_or_default()
}

/// `paths` with each file Kubri reads otherwise than kubectl replaced by its copy. A file whose
/// copy could not be written is left out: as it is, its contexts could reach another file's
/// server or use its credentials.
fn for_tools(paths: Vec<PathBuf>, copies: &HashMap<PathBuf, Option<PathBuf>>) -> Vec<PathBuf> {
    paths
        .into_iter()
        .filter_map(|p| match copies.get(&p) {
            Some(copy) => copy.clone(),
            None => Some(p),
        })
        .collect()
}

/// The user's own kubeconfig: the files in `KUBECONFIG`, or `~/.kube/config`.
fn read_own() -> Result<Vec<Part>, String> {
    if std::env::var_os("KUBECONFIG")
        .is_none_or(|v| std::env::split_paths(&v).all(|p| p.as_os_str().is_empty()))
    {
        let path = own_paths().into_iter().next().unwrap_or_default();
        if !path.exists() {
            return Err(format!("there is no kubeconfig at {}", path.display()));
        }
        let kubeconfig = Kubeconfig::read().map_err(|e| e.to_string())?;
        return Ok(vec![Part { path, kubeconfig }]);
    }
    read_parts(&own_paths())
}

/// Each of `paths` that exists, read; an error if none does or one cannot be read.
fn read_parts(paths: &[PathBuf]) -> Result<Vec<Part>, String> {
    let mut parts = Vec::new();
    for path in paths {
        // kubectl fails on a folder too, but only says "is a directory". The usual cause is
        // `docker run -v` with a file that does not exist: Docker mounts an empty folder.
        if path.is_dir() {
            return Err(format!(
                "error loading config file \"{}\": it is a folder, but KUBECONFIG lists kubeconfig files. \
                 With docker run -v, check that the kubeconfig file exists: Docker mounts an empty folder in place of a missing file",
                path.display()
            ));
        }
        let kubeconfig = match Kubeconfig::read_from(path) {
            Ok(next) => next,
            Err(KubeconfigError::ReadConfig(err, _)) if err.kind() == std::io::ErrorKind::NotFound => {
                continue;
            }
            Err(err @ KubeconfigError::ReadConfig(..)) => return Err(err.to_string()),
            Err(err) => return Err(format!("error loading config file \"{}\": {err}", path.display())),
        };
        parts.push(Part {
            path: path.clone(),
            kubeconfig,
        });
    }
    if parts.is_empty() {
        let paths: Vec<_> = paths.iter().map(|p| p.display().to_string()).collect();
        return Err(format!(
            "none of the files in KUBECONFIG exist: {}",
            paths.join(", ")
        ));
    }
    Ok(parts)
}

/// Checks the cluster and user of `context` the way kubectl does before it connects, and
/// rewrites the user's credentials so that kube-rs uses what kubectl would use.
pub(crate) fn prepare(kubeconfig: &mut Kubeconfig, name: &str) -> Result<()> {
    let Some(context) = kubeconfig
        .contexts
        .iter()
        .find(|c| c.name == name)
        .and_then(|c| c.context.clone())
    else {
        // kube-rs reports a missing context.
        return Ok(());
    };
    let mut errors = Vec::new();
    // kubectl falls back to localhost:8080 here; client-go's validation names the problem.
    if !kubeconfig.clusters.iter().any(|c| c.name == context.cluster) {
        errors.push(format!(
            "cluster {:?} was not found for context {name:?}",
            context.cluster
        ));
    }
    let user = context.user.as_deref().and_then(|name| {
        kubeconfig
            .auth_infos
            .iter_mut()
            .find(|u| u.name == name)
            .and_then(|u| u.auth_info.as_mut().map(|info| (name, info)))
    });
    let user = user.map(|(name, user)| {
        clean_user(user);
        check_user(name, user, &mut errors);
        user
    });
    let cluster = kubeconfig
        .clusters
        .iter_mut()
        .find(|c| c.name == context.cluster)
        .and_then(|c| c.cluster.as_mut());
    if let Some(cluster) = cluster {
        clean_cluster(cluster);
        check_cluster(&context.cluster, cluster, &mut errors);
    }
    if !errors.is_empty() {
        return Err(Error::InvalidKubeconfig(errors.join("; ")));
    }
    match user {
        Some(user) => settle_credentials(user),
        None => Ok(()),
    }
}

/// The impersonation headers kube-rs leaves out: `as-uid` and `as-user-extra`. kube-rs sends
/// the user and groups itself.
pub(crate) fn impersonation_headers(user: &AuthInfo) -> Result<Vec<(HeaderName, HeaderValue)>> {
    let mut headers = Vec::new();
    if user.impersonate.is_none() {
        return Ok(headers);
    }
    let invalid = |what: &str| Error::InvalidKubeconfig(format!("invalid {what} to impersonate"));
    if let Some(uid) = &user.impersonate_uid {
        let value = HeaderValue::from_str(uid).map_err(|_| invalid("uid"))?;
        headers.push((HeaderName::from_static("impersonate-uid"), value));
    }
    for (key, values) in user.impersonate_user_extra.iter().flatten() {
        let name = format!("impersonate-extra-{}", header_key_escape(key));
        let name = HeaderName::try_from(name).map_err(|_| invalid("user-extra key"))?;
        for value in values {
            let value = HeaderValue::from_str(value).map_err(|_| invalid("user-extra value"))?;
            headers.push((name.clone(), value));
        }
    }
    Ok(headers)
}

/// Percent-encodes what may not appear in a header name, as client-go's `headerKeyEscape`.
fn header_key_escape(key: &str) -> String {
    let legal = |b: u8| b.is_ascii_alphanumeric() || b"!#$&'*+-.^_`|~".contains(&b);
    key.bytes()
        .map(|b| {
            if legal(b) {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

fn empty(value: &Option<String>) -> bool {
    value.as_deref().is_none_or(str::is_empty)
}

fn empty_secret(value: &Option<SecretString>) -> bool {
    value.as_ref().is_none_or(|s| s.expose_secret().is_empty())
}

/// Empty values count as missing in kubectl.
fn clean_cluster(cluster: &mut Cluster) {
    for value in [
        &mut cluster.server,
        &mut cluster.certificate_authority,
        &mut cluster.certificate_authority_data,
        &mut cluster.tls_server_name,
        &mut cluster.proxy_url,
    ] {
        if empty(value) {
            *value = None;
        }
    }
}

fn clean_user(user: &mut AuthInfo) {
    for value in [
        &mut user.token_file,
        &mut user.username,
        &mut user.client_certificate,
        &mut user.client_certificate_data,
        &mut user.client_key,
        &mut user.impersonate,
        &mut user.impersonate_uid,
    ] {
        if empty(value) {
            *value = None;
        }
    }
    for value in [&mut user.token, &mut user.password, &mut user.client_key_data] {
        if empty_secret(value) {
            *value = None;
        }
    }
    if user.impersonate_groups.as_ref().is_some_and(Vec::is_empty) {
        user.impersonate_groups = None;
    }
    if user.impersonate_user_extra.as_ref().is_some_and(|e| e.is_empty()) {
        user.impersonate_user_extra = None;
    }
}

/// client-go's `validateClusterInfo`, plus the TLS check its transport makes.
fn check_cluster(name: &str, cluster: &Cluster, errors: &mut Vec<String>) {
    if cluster.certificate_authority.is_some() && cluster.certificate_authority_data.is_some() {
        errors.push(format!(
            "certificate-authority-data and certificate-authority are both specified for {name}. \
             certificate-authority-data will override."
        ));
    }
    if let Some(path) = &cluster.certificate_authority
        && let Err(err) = std::fs::File::open(path)
    {
        errors.push(format!(
            "unable to read certificate-authority {path} for {name} due to {err}"
        ));
    }
    let has_ca = cluster.certificate_authority.is_some() || cluster.certificate_authority_data.is_some();
    if has_ca && cluster.insecure_skip_tls_verify == Some(true) {
        errors.push("specifying a root certificates file with the insecure flag is not allowed".into());
    }
}

/// client-go's `validateAuthInfo`, plus the checks it makes when it sets up the exec plugin
/// or auth provider.
#[expect(
    clippy::too_many_lines,
    reason = "longer than the limit; split it with the next change here"
)]
fn check_user(name: &str, user: &AuthInfo, errors: &mut Vec<String>) {
    let mut methods = Vec::new();
    if user.token.is_some() {
        methods.push("token");
    }
    if user.username.is_some() || user.password.is_some() {
        methods.push("basicAuth");
    }

    if user.client_certificate.is_some() || user.client_certificate_data.is_some() {
        if user.client_certificate.is_some() && user.client_certificate_data.is_some() {
            errors.push(format!(
                "client-cert-data and client-cert are both specified for {name}. \
                 client-cert-data will override."
            ));
        }
        if user.client_key.is_some() && user.client_key_data.is_some() {
            errors.push(format!(
                "client-key-data and client-key are both specified for {name}; \
                 client-key-data will override"
            ));
        }
        if user.client_key.is_none() && user.client_key_data.is_none() {
            errors.push(format!(
                "client-key-data or client-key must be specified for {name} to use the \
                 clientCert authentication method."
            ));
        }
        for (what, path) in [
            ("client-cert", &user.client_certificate),
            ("client-key", &user.client_key),
        ] {
            if let Some(path) = path
                && let Err(err) = std::fs::File::open(path)
            {
                errors.push(format!("unable to read {what} {path} for {name} due to {err}"));
            }
        }
    }

    if let Some(exec) = &user.exec {
        if user.auth_provider.is_some() {
            errors.push(format!(
                "authProvider cannot be provided in combination with an exec plugin for {name}"
            ));
        }
        if empty(&exec.command) {
            errors.push(format!(
                "command must be specified for {name} to use exec authentication plugin"
            ));
        }
        let api_version = exec.api_version.as_deref().unwrap_or_default();
        if api_version.is_empty() {
            errors.push(format!(
                "apiVersion must be specified for {name} to use exec authentication plugin"
            ));
        }
        for env in exec.env.iter().flatten() {
            if env.get("name").is_none_or(String::is_empty) {
                errors.push(format!(
                    "env variable name must be specified for {name} to use exec authentication plugin"
                ));
            }
        }
        // client-go fills in IfAvailable for the beta and alpha versions only.
        if exec.interactive_mode.is_none() && api_version != EXEC_V1BETA1 && api_version != EXEC_V1ALPHA1 {
            errors.push(format!(
                "interactiveMode must be specified for {name} to use exec authentication plugin"
            ));
        }
        if !api_version.is_empty() && api_version != EXEC_V1 && api_version != EXEC_V1BETA1 {
            errors.push(format!("exec plugin: invalid apiVersion \"{api_version}\""));
        }
    }

    if methods.len() > 1 {
        errors.push(format!(
            "more than one authentication method found for {name}; found [{}], only one is allowed",
            methods.join(" ")
        ));
    }

    if (user.impersonate_uid.is_some()
        || user.impersonate_groups.is_some()
        || user.impersonate_user_extra.is_some())
        && user.impersonate.is_none()
    {
        errors.push(format!(
            "requesting uid, groups or user-extra for {name} without impersonating a user"
        ));
    }

    if let Some(provider) = &user.auth_provider {
        match provider.name.as_str() {
            "oidc" => {}
            "gcp" => errors.push(
                "The gcp auth plugin has been removed.\nPlease use the \"gke-gcloud-auth-plugin\" \
                 kubectl/client-go credential plugin instead.\nSee \
                 https://cloud.google.com/blog/products/containers-kubernetes/kubectl-auth-changes-in-gke \
                 for further details"
                    .into(),
            ),
            "azure" => errors.push(
                "The azure auth plugin has been removed.\nPlease use the \
                 https://github.com/Azure/kubelogin kubectl/client-go credential plugin instead.\nSee \
                 https://kubernetes.io/docs/reference/access-authn-authz/authentication/#client-go-credential-plugins \
                 for further details"
                    .into(),
            ),
            other => errors.push(format!("no Auth Provider found for name \"{other}\"")),
        }
    }
}

/// Leaves only the credentials kubectl would use.
fn settle_credentials(user: &mut AuthInfo) -> Result<()> {
    // client-go uses a client certificate only when both halves are set (`HasCertAuth`); a
    // lone key is ignored. A lone certificate was refused in `check_user`.
    let has_cert = user.client_certificate.is_some() || user.client_certificate_data.is_some();
    if !has_cert {
        user.client_key = None;
        user.client_key_data = None;
    }

    // A token from a file has surrounding whitespace trimmed. kube-rs sends it as it is, so
    // such a file is read here, which gives up re-reading it.
    if user.token.is_none()
        && let Some(path) = &user.token_file
    {
        let token = std::fs::read_to_string(path)
            .map_err(|err| Error::InvalidKubeconfig(format!("open {path}: {err}")))?;
        if token.trim() != token {
            user.token = Some(SecretString::from(token.trim().to_owned()));
            user.token_file = None;
        }
    }

    // client-go sends basic auth when a user name is set, with an empty password if none
    // is given; kube-rs needs both.
    if user.username.is_some() && user.password.is_none() {
        user.password = Some(SecretString::from(String::new()));
    }

    // With a token, basic auth or a client certificate, kubectl does not run the exec plugin.
    let static_auth =
        user.token.is_some() || user.token_file.is_some() || user.username.is_some() || has_cert;
    if static_auth {
        user.exec = None;
    }

    if let Some(exec) = &user.exec
        && let Some(command) = &exec.command
        && !command_exists(command)
    {
        let mut message = format!(
            "exec: executable {command} not found\n\nIt looks like you are trying to use a \
             client-go credential plugin that is not installed.\n\nTo learn more about this \
             feature, consult the documentation available at:\n      \
             https://kubernetes.io/docs/reference/access-authn-authz/authentication/#client-go-credential-plugins"
        );
        if let Some(hint) = exec.install_hint.as_deref().filter(|h| !h.is_empty()) {
            message.push_str("\n\n");
            message.push_str(hint);
        }
        return Err(Error::InvalidKubeconfig(message));
    }
    Ok(())
}

/// Whether `command` runs: a path that exists, or a name found on `PATH`.
fn command_exists(command: &str) -> bool {
    let path = Path::new(command);
    if path.components().count() > 1 || path.is_absolute() {
        return path.is_file();
    }
    let extensions: &[&str] = if cfg!(windows) {
        &["", ".exe", ".cmd", ".bat"]
    } else {
        &[""]
    };
    std::env::var_os("PATH").is_some_and(|dirs| {
        std::env::split_paths(&dirs).any(|dir| {
            extensions
                .iter()
                .any(|ext| dir.join(format!("{command}{ext}")).is_file())
        })
    })
}

#[cfg(test)]
mod tests {
    use kube::Client;

    use super::*;

    // A self-signed certificate and its key, only to have valid PEM data.
    const CERT: &str = "LS0tLS1CRUdJTiBDRVJUSUZJQ0FURS0tLS0tCk1JSUJiRENDQVJPZ0F3SUJBZ0lVV1ZybXVCRzlIOWlSVGo1b1d6QkVDNEpSdkg0d0NnWUlLb1pJemowRUF3SXcKRERFS01BZ0dBMVVFQXd3QmVEQWVGdzB5TmpFd01qa3dPVEV5TVRSYUZ3MHlOakV3TXpBd09URXlNVFJhTUF3eApDakFJQmdOVkJBTU1BWGd3V1RBVEJnY3Foa2pPUFFJQkJnZ3Foa2pPUFFNQkJ3TkNBQVJwMFpWV1BzUjEwbW5pCksxSWFwejdydTZjQmkyeVVsdityUGFUOUxqRzhJUU1lc3cxS0ZlK3JJeURNMS8rZ21CQmltZkM0QXBXU0JqOU8Kc3BnOGVyQ2pvMU13VVRBZEJnTlZIUTRFRmdRVXVqT2ZKdVhienU2RmxQejVCUUVSVDNiMFhqMHdId1lEVlIwagpCQmd3Rm9BVXVqT2ZKdVhienU2RmxQejVCUUVSVDNiMFhqMHdEd1lEVlIwVEFRSC9CQVV3QXdFQi96QUtCZ2dxCmhrak9QUVFEQWdOSEFEQkVBaUEzRm5wUStTRjh2cmJ5d04yZGZJeXVLRlpCWDhRQmIwOGs5cDNXZ3owMEd3SWcKV3RzN3F2dHU2NnB4VStoRGk3M28vN0FjU0EwckUyTGdQZTFqNlF3U1NOND0KLS0tLS1FTkQgQ0VSVElGSUNBVEUtLS0tLQo=";
    const KEY: &str = "LS0tLS1CRUdJTiBQUklWQVRFIEtFWS0tLS0tCk1JR0hBZ0VBTUJNR0J5cUdTTTQ5QWdFR0NDcUdTTTQ5QXdFSEJHMHdhd0lCQVFRZ2JJNGl4SitTMVI3dHRuREMKckVLOG5oWEZ4Q0hNa0N3RDk2S0x5WjZxcEV1aFJBTkNBQVJwMFpWV1BzUjEwbW5pSzFJYXB6N3J1NmNCaTJ5VQpsdityUGFUOUxqRzhJUU1lc3cxS0ZlK3JJeURNMS8rZ21CQmltZkM0QXBXU0JqOU9zcGc4ZXJDagotLS0tLUVORCBQUklWQVRFIEtFWS0tLS0tCg==";

    fn kubeconfig(user: &str) -> Kubeconfig {
        kubeconfig_with("{server: 'https://127.0.0.1:6443'}", user)
    }

    fn kubeconfig_with(cluster: &str, user: &str) -> Kubeconfig {
        Kubeconfig::from_yaml(&format!(
            "clusters:
- {{name: c, cluster: {cluster}}}
contexts:
- {{name: x, context: {{cluster: c, user: u}}}}
users:
- {{name: u, user: {user}}}"
        ))
        .unwrap()
    }

    /// The user as it is sent, or kubectl's error.
    fn prepared(user: &str) -> Result<AuthInfo, String> {
        let mut kubeconfig = kubeconfig(user);
        prepare(&mut kubeconfig, "x").map_err(|e| e.to_string())?;
        Ok(kubeconfig.auth_infos[0].auth_info.clone().unwrap())
    }

    fn error(user: &str) -> String {
        prepared(user).unwrap_err()
    }

    fn cluster_error(cluster: &str) -> String {
        let mut kubeconfig = kubeconfig_with(cluster, "{token: t}");
        prepare(&mut kubeconfig, "x").unwrap_err().to_string()
    }

    /// Builds the client the way `Kubri::switch_context` does.
    async fn client(user: &str) -> Result<Client> {
        Ok(Client::try_from(
            crate::client_config(&kubeconfig(user), "x", None).await?,
        )?)
    }

    fn scratch(name: &str) -> PathBuf {
        crate::k9s::tests::scratch(name)
    }

    #[tokio::test]
    async fn connects_with_a_token_next_to_a_lone_client_key() {
        let user = format!("{{token: secret, client-key-data: {KEY}}}");
        client(&user).await.unwrap();
        let user = prepared(&user).unwrap();
        assert!(user.client_key_data.is_none());
        assert!(user.token.is_some());
    }

    #[tokio::test]
    async fn treats_empty_values_as_missing() {
        client(&format!(
            "{{token: secret, client-certificate-data: '', client-key-data: {KEY}}}"
        ))
        .await
        .unwrap();
        client("{token: secret, client-certificate: '', client-key: /no/such/key}")
            .await
            .unwrap();

        let dir = scratch("kubeconfig-empty-token");
        std::fs::write(dir.join("token"), "from-file").unwrap();
        let user = prepared(&format!(
            "{{token: '', tokenFile: '{}'}}",
            dir.join("token").display()
        ))
        .unwrap();
        assert!(user.token.is_none());
        assert!(user.token_file.is_some());
    }

    #[tokio::test]
    async fn keeps_a_complete_client_certificate() {
        let user = format!("{{client-certificate-data: {CERT}, client-key-data: {KEY}}}");
        client(&user).await.unwrap();
        let user = prepared(&user).unwrap();
        assert!(user.client_certificate_data.is_some());
        assert!(user.client_key_data.is_some());
    }

    #[test]
    fn refuses_what_kubectl_refuses_for_client_certificates() {
        assert_eq!(
            error(&format!("{{client-certificate-data: {CERT}}}")),
            "invalid kubeconfig: client-key-data or client-key must be specified for u to use \
             the clientCert authentication method."
        );
        assert!(
            error(&format!(
                "{{client-certificate: /c, client-certificate-data: {CERT}, client-key-data: {KEY}}}"
            ))
            .contains("client-cert-data and client-cert are both specified for u.")
        );
        assert!(
            error(&format!(
                "{{client-certificate-data: {CERT}, client-key: /k, client-key-data: {KEY}}}"
            ))
            .contains("client-key-data and client-key are both specified for u;")
        );
        assert!(
            error(&format!(
                "{{client-certificate: /no/such.crt, client-key-data: {KEY}}}"
            ))
            .contains("unable to read client-cert /no/such.crt for u due to")
        );
    }

    #[test]
    fn refuses_two_ways_to_log_in() {
        assert_eq!(
            error("{token: t, username: a, password: b}"),
            "invalid kubeconfig: more than one authentication method found for u; found \
             [token basicAuth], only one is allowed"
        );
        // A token next to a client certificate is fine: kubectl sends both.
        let user = prepared(&format!(
            "{{token: t, client-certificate-data: {CERT}, client-key-data: {KEY}}}"
        ))
        .unwrap();
        assert!(user.token.is_some() && user.client_certificate_data.is_some());
    }

    #[test]
    fn sends_basic_auth_with_an_empty_password_like_kubectl() {
        let user = prepared("{username: admin}").unwrap();
        assert_eq!(user.password.unwrap().expose_secret(), "");
    }

    #[test]
    fn trims_a_token_file_like_kubectl() {
        let dir = scratch("kubeconfig-token-file");
        let path = dir.join("token");
        std::fs::write(&path, "abc\n").unwrap();
        let user = prepared(&format!("{{tokenFile: '{}'}}", path.display())).unwrap();
        assert_eq!(user.token.unwrap().expose_secret(), "abc");
        assert!(user.token_file.is_none());

        // Without whitespace the file stays, so that a rotated token is picked up.
        std::fs::write(&path, "abc").unwrap();
        let user = prepared(&format!("{{tokenFile: '{}'}}", path.display())).unwrap();
        assert!(user.token.is_none());
        assert!(user.token_file.is_some());

        assert!(error("{tokenFile: /no/such/token}").contains("open /no/such/token:"));
    }

    #[test]
    fn skips_the_exec_plugin_when_kubectl_does() {
        let exec = "{apiVersion: client.authentication.k8s.io/v1beta1, command: 'false'}";
        let user = prepared(&format!(
            "{{client-certificate-data: {CERT}, client-key-data: {KEY}, exec: {exec}}}"
        ))
        .unwrap();
        assert!(user.exec.is_none());
        assert!(
            prepared(&format!("{{token: t, exec: {exec}}}"))
                .unwrap()
                .exec
                .is_none()
        );
        assert!(prepared(&format!("{{exec: {exec}}}")).unwrap().exec.is_some());
    }

    #[test]
    fn checks_exec_plugins_like_kubectl() {
        let plugin = |extra: &str| format!("{{exec: {{command: 'true'{extra}}}}}");
        assert!(prepared(&plugin(", apiVersion: client.authentication.k8s.io/v1beta1")).is_ok());
        assert!(
            prepared(&plugin(
                ", apiVersion: client.authentication.k8s.io/v1, interactiveMode: Never"
            ))
            .is_ok()
        );
        assert!(
            error(&plugin(", apiVersion: client.authentication.k8s.io/v1"))
                .contains("interactiveMode must be specified for u to use exec authentication plugin")
        );
        let missing = error(&plugin(""));
        assert!(
            missing.contains("apiVersion must be specified for u"),
            "{missing}"
        );
        // Defaulted like v1beta1, so only the version itself is refused.
        assert_eq!(
            error(&plugin(", apiVersion: client.authentication.k8s.io/v1alpha1")),
            "invalid kubeconfig: exec plugin: invalid apiVersion \
             \"client.authentication.k8s.io/v1alpha1\""
        );
        assert!(
            error(&plugin(
                ", apiVersion: client.authentication.k8s.io/v1beta1, env: [{name: '', value: a}]"
            ))
            .contains("env variable name must be specified for u")
        );
        assert!(
            error(
                "{auth-provider: {name: oidc}, exec: {command: 'true', apiVersion: \
                 client.authentication.k8s.io/v1beta1}}"
            )
            .contains("authProvider cannot be provided in combination with an exec plugin for u")
        );
    }

    #[test]
    fn shows_the_install_hint_of_a_missing_exec_plugin() {
        let err = error(
            "{exec: {apiVersion: client.authentication.k8s.io/v1beta1, command: kubri-no-such-plugin, \
             installHint: 'brew install it'}}",
        );
        assert!(
            err.contains("exec: executable kubri-no-such-plugin not found"),
            "{err}"
        );
        assert!(err.ends_with("\n\nbrew install it"), "{err}");
        assert!(command_exists("sh"));
        assert!(!command_exists("/no/such/plugin"));
    }

    #[test]
    fn refuses_auth_providers_kubectl_removed() {
        assert!(error("{auth-provider: {name: gcp}}").contains("The gcp auth plugin has been removed."));
        assert!(error("{auth-provider: {name: azure}}").contains("The azure auth plugin has been removed."));
        assert!(error("{auth-provider: {name: foo}}").contains("no Auth Provider found for name \"foo\""));
        assert!(prepared("{auth-provider: {name: oidc, config: {id-token: t}}}").is_ok());
    }

    #[test]
    fn impersonates_like_kubectl() {
        assert!(
            error("{token: t, as-groups: [admins]}")
                .contains("requesting uid, groups or user-extra for u without impersonating a user")
        );
        let user = prepared(
            "{token: t, as: jane, as-uid: '42', as-user-extra: {scopes: [a, b], 'acme.com/team': [x]}}",
        )
        .unwrap();
        let headers: Vec<_> = impersonation_headers(&user)
            .unwrap()
            .into_iter()
            .map(|(k, v)| format!("{k}: {}", v.to_str().unwrap()))
            .collect();
        assert!(headers.contains(&"impersonate-uid: 42".to_owned()), "{headers:?}");
        assert!(headers.contains(&"impersonate-extra-scopes: a".to_owned()));
        assert!(headers.contains(&"impersonate-extra-scopes: b".to_owned()));
        assert!(
            headers.contains(&"impersonate-extra-acme.com%2fteam: x".to_owned()),
            "{headers:?}"
        );
        assert!(
            impersonation_headers(&prepared("{token: t}").unwrap())
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn checks_the_cluster_like_kubectl() {
        let dir = scratch("kubeconfig-ca");
        let ca = dir.join("ca.crt");
        std::fs::write(&ca, "").unwrap();
        let ca = ca.display();
        assert!(
            cluster_error(&format!(
                "{{server: 'https://k', certificate-authority: '{ca}', certificate-authority-data: {CERT}}}"
            ))
            .contains("certificate-authority-data and certificate-authority are both specified for c.")
        );
        assert!(
            cluster_error("{server: 'https://k', certificate-authority: /no/such/ca.crt}")
                .contains("unable to read certificate-authority /no/such/ca.crt for c due to")
        );
        assert!(
            cluster_error(&format!(
                "{{server: 'https://k', insecure-skip-tls-verify: true, certificate-authority-data: {CERT}}}"
            ))
            .contains("specifying a root certificates file with the insecure flag is not allowed")
        );
        let mut ok = kubeconfig_with(
            "{server: 'https://k', insecure-skip-tls-verify: true, certificate-authority-data: ''}",
            "{token: t}",
        );
        prepare(&mut ok, "x").unwrap();
        assert!(
            ok.clusters[0]
                .cluster
                .as_ref()
                .unwrap()
                .certificate_authority_data
                .is_none()
        );
    }

    #[test]
    fn names_a_missing_cluster_like_client_go() {
        let mut kubeconfig = Kubeconfig::from_yaml(
            "contexts:\n- {name: x, context: {cluster: nowhere, user: u}}\nusers:\n- {name: u, user: {token: t}}",
        )
        .unwrap();
        assert_eq!(
            prepare(&mut kubeconfig, "x").unwrap_err().to_string(),
            r#"invalid kubeconfig: cluster "nowhere" was not found for context "x""#
        );
    }

    fn read_files(paths: &[PathBuf]) -> Result<Kubeconfig, String> {
        merge(crate::clashes::fit(read_parts(paths)?))
    }

    #[test]
    fn skips_missing_files_in_kubeconfig_like_kubectl() {
        let dir = scratch("kubeconfig-files");
        let first = dir.join("first.yaml");
        let second = dir.join("second.yaml");
        std::fs::write(&first, "contexts:\n- {name: a, context: {cluster: c}}\n").unwrap();
        std::fs::write(
            &second,
            "contexts:\n- {name: a, context: {cluster: d}}\n- {name: b, context: {cluster: c}}\n",
        )
        .unwrap();
        let missing = dir.join("missing.yaml");

        let merged = read_files(&[missing.clone(), first.clone(), missing.clone(), second]).unwrap();
        let contexts: Vec<_> = merged
            .contexts
            .iter()
            .map(|c| (c.name.as_str(), c.context.as_ref().unwrap().cluster.as_str()))
            .collect();
        // The second file's `a` is another context, so it is named after its file and itself.
        assert_eq!(contexts, [("a", "c"), ("second-a", "d"), ("b", "c")]);

        let err = read_files(std::slice::from_ref(&missing)).unwrap_err();
        assert!(err.starts_with("none of the files in KUBECONFIG exist:"), "{err}");

        let folder = dir.join("folder");
        std::fs::create_dir_all(&folder).unwrap();
        let err = read_files(&[first.clone(), folder.clone()]).unwrap_err();
        assert!(
            err.starts_with(&format!(
                "error loading config file \"{}\": it is a folder",
                folder.display()
            )),
            "{err}"
        );

        let broken = dir.join("broken.yaml");
        std::fs::write(&broken, "users: [ {").unwrap();
        let err = read_files(&[first, broken.clone()]).unwrap_err();
        assert!(
            err.starts_with(&format!("error loading config file \"{}\":", broken.display())),
            "{err}"
        );
    }

    /// A file as a company hands it out: context, cluster and user all `default`, the same
    /// user with the same token in every file, only the server differs.
    fn same_user(dir: &Path, name: &str, server: &str) -> PathBuf {
        let path = dir.join(name);
        let text = format!(
            "apiVersion: v1\nkind: Config\n\
             clusters: [{{name: default, cluster: {{server: '{server}'}}}}]\n\
             users: [{{name: default, user: {{token: same-token}}}}]\n\
             contexts: [{{name: default, context: {{cluster: default, user: default}}}}]\n\
             current-context: default\n"
        );
        std::fs::write(&path, text).unwrap();
        path
    }

    /// The server and token Kubri connects to `context` with.
    async fn connects_to(kubeconfig: &Kubeconfig, context: &str) -> (String, String) {
        let config = crate::client_config(kubeconfig, context, None).await.unwrap();
        let token = config
            .auth_info
            .token
            .as_ref()
            .unwrap()
            .expose_secret()
            .to_owned();
        (config.cluster_url.to_string(), token)
    }

    #[tokio::test]
    async fn two_files_with_the_same_default_user_reach_their_own_servers() {
        let dir = scratch("same-user");
        let office = same_user(&dir, "acme-office.yaml", "https://office.example:6443");
        let lab = same_user(&dir, "acme-lab.yaml", "https://lab.example:6443");
        let merged = read_files(&[office, lab]).unwrap();

        let names: Vec<_> = merged.contexts.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["default", "acme-lab"]);
        // The user is the same in both, so it is kept once and both use it.
        let users: Vec<_> = merged.auth_infos.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(users, ["default"]);
        assert_eq!(
            connects_to(&merged, "default").await,
            ("https://office.example:6443/".into(), "same-token".into())
        );
        assert_eq!(
            connects_to(&merged, "acme-lab").await,
            ("https://lab.example:6443/".into(), "same-token".into())
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn two_files_with_the_same_server_and_user_are_one_context() {
        let dir = scratch("same-everything");
        let first = same_user(&dir, "acme-office.yaml", "https://office.example:6443");
        let second = same_user(&dir, "office-copy.yaml", "https://office.example:6443");
        let merged = read_files(&[first, second]).unwrap();
        assert_eq!(merged.contexts.len(), 1);
        assert_eq!(
            connects_to(&merged, "default").await,
            ("https://office.example:6443/".into(), "same-token".into())
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn each_context_of_a_shared_name_takes_its_own_display_name() {
        let dir = scratch("display-names");
        let office = same_user(&dir, "acme-office.yaml", "https://office.example:6443");
        let lab = same_user(&dir, "acme-lab.yaml", "https://lab.example:6443");
        let files = crate::chosen::describe(&[office.clone(), lab.clone()], &[], &[]);
        assert_eq!(files[1].renamed["default"], "acme-lab");
        let kubri = crate::Kubri::with_kubeconfig(read_files(&[office, lab]));

        // Both can be named, the one that kept `default` as well as the one named after its file.
        for (context, shown) in [("default", "ACME Office"), ("acme-lab", "ACME Lab")] {
            let settings = crate::ContextSettings {
                display_name: shown.into(),
                ..Default::default()
            };
            kubri.set_context_settings(context, settings).unwrap();
        }
        let settings = kubri.settings();
        assert_eq!(settings.context("default").display_name, "ACME Office");
        assert_eq!(settings.context("acme-lab").display_name, "ACME Lab");

        // A display name only changes what is shown: each still connects to its own server.
        let list = kubri.contexts().await.unwrap();
        let names: Vec<_> = list.contexts.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["acme-lab", "default"]);
        let kubeconfig = kubri.kubeconfig.read().await.clone().unwrap();
        assert_eq!(
            connects_to(&kubeconfig, "default").await.0,
            "https://office.example:6443/"
        );
        assert_eq!(
            connects_to(&kubeconfig, "acme-lab").await.0,
            "https://lab.example:6443/"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_added_context_is_known_by_the_name_kubri_gives_it() {
        let dir = scratch("added-renamed");
        let office = same_user(&dir, "acme-office.yaml", "https://office.example:6443");
        let added_dir = dir.join("kubeconfigs");
        std::fs::create_dir_all(&added_dir).unwrap();
        // Added in Kubri as `default` before the office file had a `default` of its own.
        let added = same_user(&added_dir, "default.yaml", "https://lab.example:6443");
        let parts = read_parts(std::slice::from_ref(&office))
            .unwrap()
            .into_iter()
            .chain(read_parts(std::slice::from_ref(&added)).unwrap())
            .collect();
        let found = added_in(crate::clashes::fit(parts), std::slice::from_ref(&added));
        // The office keeps `default`, so the added one is named after its server, and `Remove`
        // on that card removes the added file, not the office's context.
        assert_eq!(found, HashMap::from([("lab.example".to_owned(), added.clone())]));
        let files = crate::chosen::describe(&[office], &[], std::slice::from_ref(&added));
        assert!(files[1].added);
        assert_eq!(files[1].renamed["default"], "lab.example");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn tools_get_the_copies_and_never_a_file_without_one() {
        let paths = vec![PathBuf::from("/a"), PathBuf::from("/b"), PathBuf::from("/c")];
        let copies = HashMap::from([
            (PathBuf::from("/b"), Some(PathBuf::from("/copies/b"))),
            (PathBuf::from("/c"), None),
        ]);
        assert_eq!(
            for_tools(paths, &copies),
            [PathBuf::from("/a"), PathBuf::from("/copies/b")]
        );
    }

    fn part(path: &str, text: &str) -> Part {
        Part {
            path: PathBuf::from(path),
            kubeconfig: Kubeconfig::from_yaml(text).unwrap(),
        }
    }

    #[test]
    fn a_context_read_again_gets_the_same_file() {
        let text = "clusters: [{name: c, cluster: {server: 'https://lab'}}]\n\
                    users: [{name: u, user: {auth-provider: {name: oidc, config: {a: '1', b: '2', c: '3', d: '4'}}}}]\n\
                    contexts: [{name: lab, context: {cluster: c, user: u}}]\n";
        let dir = scratch("kubectl-again");
        let names = HashSet::from(["lab".to_owned()]);
        for _ in 0..20 {
            write_alone(&dir, &Kubeconfig::from_yaml(text).unwrap(), &names);
        }
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn kubectl_gets_a_file_of_its_own_for_contexts_it_reads_otherwise() {
        let office = "clusters: [{name: default, cluster: {server: 'https://office'}}]\n\
                      users: [{name: default, user: {token: o}}]\n\
                      contexts: [{name: default, context: {cluster: default, user: default}}, \
                                 {name: office, context: {cluster: default, user: default}}]\n";
        // The lab's `default` is another cluster: renamed. Its `lab` keeps its name but needs
        // the lab's own cluster and user, which kubectl would take from the office's file.
        let lab = "clusters: [{name: default, cluster: {server: 'https://lab'}}]\n\
                   users: [{name: default, user: {token: l}}]\n\
                   contexts: [{name: default, context: {cluster: default, user: default}}, \
                              {name: lab, context: {cluster: default, user: default}}]\n";
        // The same office cluster again: kubectl finds the office's `default`.
        let again = "clusters: [{name: default, cluster: {server: 'https://office'}}]\n\
                     users: [{name: default, user: {token: o}}]\n\
                     contexts: [{name: default, context: {cluster: default, user: default}}]\n";
        // Chosen in Kubri, so kubectl does not read it, and its cluster and user are in the
        // office's file.
        let chosen = "contexts: [{name: edge, context: {cluster: default, user: default}}]\n";
        let fitted = crate::clashes::fit(vec![
            part("/k/office.yaml", office),
            part("/k/lab.yaml", lab),
            part("/k/again.yaml", again),
            part("/chosen/edge.yaml", chosen),
        ]);
        assert_eq!(fitted[1].renamed["default"], "lab-default");
        let own = ["/k/office.yaml", "/k/lab.yaml", "/k/again.yaml"].map(PathBuf::from);
        let names = needs_own_file(&fitted, &own);
        let mut sorted: Vec<_> = names.iter().map(String::as_str).collect();
        sorted.sort_unstable();
        assert_eq!(sorted, ["edge", "lab", "lab-default"]);

        let mut merged = merge(fitted).unwrap();
        mark_kept_apart(&mut merged, &names);
        assert_eq!(
            kept_apart(&merged),
            names,
            "the list reads what the files were read as"
        );
        // A mark that got into a file is not believed.
        let mut read_back = merged.clone();
        mark_kept_apart(&mut read_back, &HashSet::new());
        assert!(kept_apart(&read_back).is_empty());
        let dir = scratch("kubectl-alone");
        std::fs::create_dir_all(&dir).unwrap();
        let stale = dir.join("gone.yaml");
        std::fs::write(&stale, "{}").unwrap();
        let recent = dir.join("another-kubri.yaml");
        std::fs::write(&recent, "{}").unwrap();
        let long_ago = std::time::SystemTime::now() - KEEP_FOR_KUBECTL - std::time::Duration::from_secs(60);
        std::fs::File::options()
            .append(true)
            .open(&stale)
            .unwrap()
            .set_modified(long_ago)
            .unwrap();
        let files = write_alone(&dir, &merged, &names);
        // A file removed by another Kubri in the meantime is written again.
        std::fs::remove_file(&files["lab"]).unwrap();
        assert_eq!(write_alone(&dir, &merged, &names), files);
        assert!(files["lab"].exists());
        assert!(!stale.exists(), "files no Kubri handed out for 30 days go");
        assert!(recent.exists(), "files another Kubri may still hand out stay");
        // Named after the context alone, never after what the file holds.
        for (name, path) in &files {
            let file = path.file_name().unwrap().to_str().unwrap();
            assert_eq!(file.len(), name.len() + "-0123456789abcdef.yaml".len(), "{file}");
            assert!(file.starts_with(&format!("{name}-")), "{file}");
        }
        let reaches = |name: &str| {
            let alone = Kubeconfig::read_from(&files[name]).unwrap();
            assert_eq!(alone.contexts.len(), 1);
            assert!(kept_apart(&alone).is_empty(), "the mark stays in Kubri");
            let cluster = alone.clusters[0]
                .cluster
                .as_ref()
                .unwrap()
                .server
                .clone()
                .unwrap();
            let user = alone.auth_infos[0]
                .auth_info
                .as_ref()
                .unwrap()
                .token
                .as_ref()
                .unwrap();
            (cluster, user.expose_secret().to_owned())
        };
        assert_eq!(reaches("lab"), ("https://lab".to_owned(), "l".to_owned()));
        assert_eq!(reaches("lab-default"), ("https://lab".to_owned(), "l".to_owned()));
        assert_eq!(reaches("edge"), ("https://office".to_owned(), "o".to_owned()));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
