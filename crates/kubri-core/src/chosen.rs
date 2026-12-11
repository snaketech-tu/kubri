//! Kubeconfig files the user chose in Kubri. Unlike added contexts, which are copied into
//! Kubri's own folder, these are read where they are, every time Kubri reads the kubeconfig:
//! changes to them show up on the next reload, and paths written relative to them work.
//! They come after the files in `KUBECONFIG`, so a context there keeps its name, and one of the
//! same name in a chosen file is named after its file, as in [`crate::clashes`].

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use kube::config::Kubeconfig;
use serde::Serialize;

use crate::clashes::Part;
use crate::{Error, Result};

const LIST: &str = "kubeconfig-files.json";

/// A kubeconfig file Kubri reads, with what it found in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct KubeconfigFile {
    pub path: String,
    /// Chosen in Kubri, so it can be removed there; otherwise from `KUBECONFIG` or the default.
    pub chosen: bool,
    /// The file of a context added in Kubri, listed only when Kubri names its context otherwise
    /// or gives it a cluster or user of its own. The context is removed on its card.
    pub added: bool,
    /// The contexts as Kubri names them.
    pub contexts: Vec<String>,
    /// Contexts an earlier file has exactly the same, so this file's are not used.
    pub shadowed: Vec<String>,
    /// Contexts whose name an earlier file has for another context, so Kubri names them after
    /// this file: the name in the file, then the one in Kubri.
    pub renamed: BTreeMap<String, String>,
    /// Contexts whose cluster or user an earlier file has otherwise under the same name; they
    /// keep this file's, where kubectl would use the earlier one.
    pub separated: Vec<String>,
    /// It does not exist, so it is skipped, as kubectl skips it.
    pub missing: bool,
    /// Why Kubri cannot read it.
    pub problem: Option<String>,
}

/// The chosen files, in the order they were chosen.
pub(crate) fn files() -> Vec<PathBuf> {
    crate::config_dir()
        .map(|d| read_list(&d.join(LIST)))
        .unwrap_or_default()
}

fn read_list(path: &Path) -> Vec<PathBuf> {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Vec<PathBuf>>(&bytes).ok())
        .unwrap_or_default()
}

fn write_list(path: &Path, files: &[PathBuf]) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, serde_json::to_string_pretty(files)? + "\n")?;
    std::fs::rename(&temp, path)?;
    Ok(())
}

fn list_path() -> Result<PathBuf> {
    crate::config_dir()
        .map(|d| d.join(LIST))
        .ok_or_else(|| Error::Unsupported("Kubri has no config folder to remember files in".into()))
}

/// `~/…` in the user's home folder; other paths as they are.
fn expand(path: &str) -> PathBuf {
    let path = path.trim();
    match path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\")) {
        Some(rest) => dirs::home_dir()
            .map(|h| h.join(rest))
            .unwrap_or_else(|| path.into()),
        None if path == "~" => dirs::home_dir().unwrap_or_else(|| path.into()),
        None => path.into(),
    }
}

/// Checks that `path` is a kubeconfig file Kubri can read; returns it with `~` expanded.
fn check(path: &str) -> Result<PathBuf> {
    let full = expand(path);
    if !full.is_absolute() {
        return Err(Error::Unsupported(format!(
            "{path}: give the full path of the file"
        )));
    }
    if !full.exists() {
        return Err(Error::Unsupported(format!("{path} does not exist")));
    }
    if full.is_dir() {
        return Err(Error::Unsupported(format!(
            "{path} is a folder, not a kubeconfig file"
        )));
    }
    Kubeconfig::read_from(&full)
        .map_err(|e| Error::Unsupported(format!("{path} is not a kubeconfig Kubri can read: {e}")))?;
    Ok(full)
}

/// Adds `paths` to `list`, skipping ones in `own` or already there; returns how many were new.
fn add_to(list: &Path, own: &[PathBuf], paths: &[String]) -> Result<usize> {
    let checked = paths.iter().map(|p| check(p)).collect::<Result<Vec<_>>>()?;
    let mut files = read_list(list);
    let before = files.len();
    for path in checked {
        if !own.contains(&path) && !files.contains(&path) {
            files.push(path);
        }
    }
    let added = files.len() - before;
    if added > 0 {
        write_list(list, &files)?;
    }
    Ok(added)
}

/// Remembers `paths` as chosen files; ones already read are skipped. Each must be a
/// kubeconfig Kubri can read, or none is added.
pub(crate) fn add(own: &[PathBuf], paths: &[String]) -> Result<usize> {
    add_to(&list_path()?, own, paths)
}

/// Forgets the chosen file `path`; false when it was not chosen in Kubri.
pub(crate) fn remove(path: &str) -> Result<bool> {
    remove_from(&list_path()?, path)
}

fn remove_from(list: &Path, path: &str) -> Result<bool> {
    let mut files = read_list(list);
    let before = files.len();
    let path = expand(path);
    files.retain(|f| f != &path);
    if files.len() == before {
        return Ok(false);
    }
    write_list(list, &files)?;
    Ok(true)
}

/// Every kubeconfig file Kubri reads, own files first, with their contexts. `added` are the
/// files of the contexts added in Kubri, which come last.
pub(crate) fn describe(own: &[PathBuf], chosen: &[PathBuf], added: &[PathBuf]) -> Vec<KubeconfigFile> {
    let listed: Vec<(&PathBuf, bool)> = own
        .iter()
        .map(|p| (p, false))
        .chain(chosen.iter().filter(|p| !own.contains(p)).map(|p| (p, true)))
        .collect();
    let mut parts = Vec::new();
    let mut files = Vec::new();
    for (path, chosen) in listed {
        let (kubeconfig, missing, problem) = read_one(path);
        if let Some(kubeconfig) = kubeconfig {
            parts.push(Part {
                path: path.clone(),
                kubeconfig,
            });
        }
        files.push(KubeconfigFile {
            path: path.display().to_string(),
            chosen,
            added: false,
            contexts: Vec::new(),
            shadowed: Vec::new(),
            renamed: BTreeMap::new(),
            separated: Vec::new(),
            missing,
            problem,
        });
    }
    parts.extend(added.iter().filter_map(|path| {
        let kubeconfig = Kubeconfig::read_from(path).ok()?;
        Some(Part {
            path: path.clone(),
            kubeconfig,
        })
    }));
    for fitted in crate::clashes::fit(parts) {
        let path = fitted.path.display().to_string();
        let index = match files.iter().position(|f| f.path == path) {
            Some(index) => index,
            None if fitted.changed() => {
                files.push(KubeconfigFile {
                    path,
                    chosen: false,
                    added: true,
                    contexts: Vec::new(),
                    shadowed: Vec::new(),
                    renamed: BTreeMap::new(),
                    separated: Vec::new(),
                    missing: false,
                    problem: None,
                });
                files.len() - 1
            }
            None => continue,
        };
        let file = &mut files[index];
        file.contexts = fitted.kubeconfig.contexts.into_iter().map(|c| c.name).collect();
        file.shadowed = fitted.shadowed;
        file.renamed = fitted.renamed;
        file.separated = fitted.separated;
    }
    files
}

/// The kubeconfig at `path`, whether it is missing, and why Kubri cannot read it.
fn read_one(path: &Path) -> (Option<Kubeconfig>, bool, Option<String>) {
    if path.is_dir() {
        return (None, false, Some("It is a folder, not a file".to_owned()));
    }
    match Kubeconfig::read_from(path) {
        Ok(k) => (Some(k), false, None),
        Err(kube::config::KubeconfigError::ReadConfig(err, _))
            if err.kind() == std::io::ErrorKind::NotFound =>
        {
            (None, true, None)
        }
        Err(err) => (None, false, Some(err.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::k9s::tests::scratch;

    fn kubeconfig(dir: &Path, name: &str, contexts: &[&str]) -> PathBuf {
        let path = dir.join(name);
        let entries: Vec<String> = contexts
            .iter()
            .map(|c| format!("- {{name: {c}, context: {{cluster: c}}}}"))
            .collect();
        std::fs::write(&path, format!("contexts:\n{}\n", entries.join("\n"))).unwrap();
        path
    }

    #[test]
    fn remembers_chosen_files_once() {
        let dir = scratch("add");
        let list = dir.join(LIST);
        let own = kubeconfig(&dir, "own.yaml", &["a"]);
        let extra = kubeconfig(&dir, "extra.yaml", &["b"]);
        let as_text = |p: &Path| p.display().to_string();

        assert_eq!(
            add_to(
                &list,
                std::slice::from_ref(&own),
                &[as_text(&extra), as_text(&own)]
            )
            .unwrap(),
            1
        );
        assert_eq!(add_to(&list, &[], &[as_text(&extra)]).unwrap(), 0);
        assert_eq!(read_list(&list), std::slice::from_ref(&extra));

        // One bad file and nothing is added.
        let broken = dir.join("broken.yaml");
        std::fs::write(&broken, "contexts: [ {").unwrap();
        let other = kubeconfig(&dir, "other.yaml", &["c"]);
        assert!(add_to(&list, &[], &[as_text(&other), as_text(&broken)]).is_err());
        assert!(
            add_to(&list, &[], &[as_text(&dir)])
                .unwrap_err()
                .to_string()
                .contains("is a folder")
        );
        assert!(add_to(&list, &[], &["relative.yaml".into()]).is_err());
        assert!(add_to(&list, &[], &[as_text(&dir.join("missing.yaml"))]).is_err());
        assert_eq!(read_list(&list), std::slice::from_ref(&extra));

        assert!(remove_from(&list, &as_text(&extra)).unwrap());
        assert!(!remove_from(&list, &as_text(&extra)).unwrap());
        assert!(read_list(&list).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn describes_every_file_read() {
        let dir = scratch("describe");
        let own = kubeconfig(&dir, "own.yaml", &["a", "b"]);
        let missing = dir.join("missing.yaml");
        let extra = kubeconfig(&dir, "extra.yaml", &["b", "c"]);
        let files = describe(&[own.clone(), missing], &[extra, own], &[]);
        assert_eq!(files.len(), 3);
        assert!(!files[0].chosen && files[0].contexts == ["a", "b"] && files[0].problem.is_none());
        assert!(files[1].missing && files[1].problem.is_none());
        assert!(files[2].chosen);
        assert_eq!(files[2].shadowed, ["b"]);
        assert!(
            files
                .iter()
                .all(|f| f.renamed.is_empty() && f.separated.is_empty())
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn says_which_contexts_kubri_keeps_apart() {
        let dir = scratch("apart");
        let file = |name: &str, contexts: &str| {
            let path = dir.join(name);
            let text = format!(
                "clusters: [{{name: default, cluster: {{server: 'https://{name}'}}}}]\n\
                 users: [{{name: default, user: {{token: t}}}}]\n\
                 contexts: [{contexts}]\n"
            );
            std::fs::write(&path, text).unwrap();
            path
        };
        let office = file(
            "office.yaml",
            "{name: default, context: {cluster: default, user: default}}",
        );
        let lab = file(
            "lab.yaml",
            "{name: default, context: {cluster: default, user: default}}, \
             {name: test, context: {cluster: default, user: default}}",
        );
        let added = file(
            "added.yaml",
            "{name: lab-default, context: {cluster: default, user: default}}",
        );
        let files = describe(&[office], &[lab], &[added]);
        assert!(files[0].renamed.is_empty() && files[0].separated.is_empty());
        // `lab-default` is taken by an added context, so lab.yaml's `default` is called
        // `lab-default-2`.
        assert_eq!(
            files[1].renamed,
            BTreeMap::from([("default".into(), "lab-default-2".into())])
        );
        assert_eq!(files[1].separated, ["test"]);
        assert_eq!(files[1].contexts, ["lab-default-2", "test"]);
        assert!(files[1].shadowed.is_empty());
        // The added context keeps its name but gets a cluster of its own, as office.yaml has
        // another `default`; so its file is listed too, as added in Kubri.
        assert_eq!(files.len(), 3);
        assert!(files[2].added && !files[2].chosen);
        assert_eq!(files[2].separated, ["lab-default"]);
        assert!(files[..2].iter().all(|f| !f.added));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn expands_the_home_folder() {
        let home = dirs::home_dir().unwrap();
        assert_eq!(expand("~/.kube/lab.yaml"), home.join(".kube/lab.yaml"));
        assert_eq!(expand(" /etc/k.yaml "), PathBuf::from("/etc/k.yaml"));
    }
}
