//! Settings that stay with their cluster when its context's name changes. Settings are kept by
//! context name, but a name can move to another cluster: Kubri names a context after its file
//! when an earlier kubeconfig file has one of the same name for another server, so adding,
//! removing or reordering files can give a name to a different cluster.
//!
//! So each context's settings note the cluster they were made for: its server, and the
//! context's name in its file. Whenever settings are read, each context gets, in this order:
//!
//! 1. the settings under its name, if they were made for the server it reaches (or note none);
//! 2. otherwise settings made for its server under its name in its file, kept under another
//!    name, as when the context was renamed;
//! 3. otherwise the settings under its name if no context is the one they were made for, as
//!    when the cluster's address changed, so its guard rails are not lost. They are borrowed:
//!    a Grafana token stays with them, and a change is kept apart from them;
//! 4. otherwise none.
//!
//! Nothing is moved when the files change: every Kubri, also one serving an AI agent that read
//! the files earlier, finds the settings for the names it knows. A change to a context's
//! settings is kept under its name where that is free, noted for the cluster it reaches now.

use std::collections::{BTreeMap, HashMap, HashSet};

use kube::config::Kubeconfig;

use crate::Kubri;
use crate::settings::{ContextSettings, Settings};

/// What each context is: the server it reaches and its name in its kubeconfig file.
pub(crate) type Identities = BTreeMap<String, (String, String)>;

/// The identity of each context of `kubeconfig` that reaches a server.
pub(crate) fn identities(kubeconfig: &Kubeconfig) -> Identities {
    kubeconfig
        .contexts
        .iter()
        .filter_map(|named| {
            let cluster = &named.context.as_ref()?.cluster;
            let found = kubeconfig.clusters.iter().find(|c| &c.name == cluster)?;
            let server = found.cluster.as_ref()?.server.clone()?;
            let in_file = crate::clashes::name_in_file(named).to_owned();
            Some((named.name.clone(), (server, in_file)))
        })
        .collect()
}

/// For each context of `identities`, the name its settings are kept under in `raw`, as the
/// module says.
fn claims(raw: &Settings, identities: &Identities) -> HashMap<String, String> {
    let mut keys: HashMap<String, String> = HashMap::new();
    for (name, (server, _)) in identities {
        if raw
            .contexts
            .get(name)
            .is_some_and(|own| own.server.is_empty() || own.server == *server)
        {
            keys.insert(name.clone(), name.clone());
        }
    }
    for (name, (server, in_file)) in identities {
        if keys.contains_key(name) {
            continue;
        }
        let mut found = raw.contexts.iter().filter(|(key, kept)| {
            !keys.values().any(|k| k == *key)
                && !kept.server.is_empty()
                && kept.server == *server
                && kept.name_in_file == *in_file
        });
        if let (Some((key, _)), None) = (found.next(), found.next()) {
            let key = key.clone();
            keys.insert(name.clone(), key);
        }
    }
    let present: HashSet<&(String, String)> = identities.values().collect();
    for name in identities.keys() {
        if !keys.contains_key(name)
            && !keys.values().any(|k| k == name)
            && raw
                .contexts
                .get(name)
                .is_some_and(|kept| !present.contains(&(kept.server.clone(), kept.name_in_file.clone())))
        {
            keys.insert(name.clone(), name.clone());
        }
    }
    keys
}

/// The settings as each context of `identities` reads them, and for each the name its settings
/// are kept under. Settings kept under a name no context has stay under it; with no identities
/// at all, the settings are as kept.
pub(crate) fn resolve(raw: &Settings, identities: &Identities) -> (Settings, HashMap<String, String>) {
    let mut keys = claims(raw, identities);
    let mut settings = raw.clone();
    settings.contexts = keys
        .iter()
        .map(|(name, key)| {
            let kept = &raw.contexts[key];
            let borrowed = identities.get(name).is_some_and(|id| borrows(kept, id));
            (name.clone(), if borrowed { lent(kept) } else { kept.clone() })
        })
        .collect();
    // Settings under a name no context has are shown as they are; those under a context's
    // name that were made for another cluster are not that context's.
    for (key, kept) in &raw.contexts {
        if !identities.contains_key(key) && !keys.values().any(|k| k == key) {
            settings.contexts.insert(key.clone(), kept.clone());
            keys.insert(key.clone(), key.clone());
        }
    }
    (settings, keys)
}

/// Whether settings made for another cluster are what a context of identity `id` reads, as in
/// rule 3 of the module.
fn borrows(kept: &ContextSettings, id: &(String, String)) -> bool {
    !kept.server.is_empty() && kept.server != id.0
}

/// Settings as a context that borrows them reads them: without the Grafana token, which is only
/// for the cluster it was given for.
fn lent(kept: &ContextSettings) -> ContextSettings {
    let mut settings = kept.clone();
    settings.integrations.grafana_token.clear();
    settings
}

/// `raw` with the settings of each context as `resolved` now has them. Unchanged settings stay
/// as they were kept; changed ones are kept under the context's name where that is free, or
/// else the name `keys` gave them, noted for the cluster the context reaches now.
pub(crate) fn unresolve(
    raw: &Settings,
    resolved: &Settings,
    keys: &HashMap<String, String>,
    identities: &Identities,
) -> Settings {
    let mut kept = resolved.clone();
    kept.contexts = raw.contexts.clone();
    for key in keys.values() {
        kept.contexts.remove(key);
    }
    for (name, settings) in &resolved.contexts {
        let prior = keys.get(name).and_then(|key| Some((key, raw.contexts.get(key)?)));
        let id = identities.get(name);
        let borrowed = prior.zip(id).is_some_and(|((_, prior), id)| borrows(prior, id));
        if let Some((key, prior)) = prior
            && (prior == settings || borrowed)
        {
            // Unchanged settings stay as they were kept, noted for the cluster they were made
            // for; so do borrowed ones, which a change does not touch.
            kept.contexts.insert(key.clone(), prior.clone());
            if !borrowed || lent(prior) == *settings {
                continue;
            }
        }
        let mut settings = settings.clone();
        if let Some((server, in_file)) = id {
            settings.server.clone_from(server);
            settings.name_in_file.clone_from(in_file);
        }
        // A change to borrowed settings is kept even when it turns everything off, so the
        // context no longer borrows them.
        if settings.is_default() && !borrowed {
            continue;
        }
        let key = if !kept.contexts.contains_key(name) {
            name.clone()
        } else if let Some(key) = keys.get(name).filter(|k| !kept.contexts.contains_key(*k)) {
            key.clone()
        } else {
            // The context's name holds settings made for another cluster.
            format!("{name} @ {}", settings.server)
        };
        kept.contexts.insert(key, settings);
    }
    kept
}

/// Notes the cluster of each context's settings that note none yet, from `identities`.
/// Returns whether anything changed.
pub(crate) fn stamp(raw: &mut Settings, identities: &Identities) -> bool {
    let mut changed = false;
    for (name, settings) in &mut raw.contexts {
        if settings.server.is_empty()
            && let Some((server, in_file)) = identities.get(name)
        {
            settings.server.clone_from(server);
            settings.name_in_file.clone_from(in_file);
            changed = true;
        }
    }
    changed
}

impl Kubri {
    /// The identities of the contexts in the kubeconfig read now; none while it is being read
    /// again, or when it could not be read.
    pub(crate) fn identities(&self) -> Identities {
        self.kubeconfig
            .try_read()
            .ok()
            .and_then(|k| k.as_ref().ok().map(identities))
            .unwrap_or_default()
    }

    /// Notes the cluster of settings made before Kubri noted them, with the contexts of
    /// `kubeconfig`, the kubeconfig those settings were made with.
    pub(crate) fn note_clusters(&self, kubeconfig: &Kubeconfig) {
        let mut file = self.settings_file();
        if file.error.is_some() {
            return;
        }
        let mut settings = file.settings.clone();
        if !stamp(&mut settings, &identities(kubeconfig)) {
            return;
        }
        if let Some(path) = &file.path
            && let Err(err) = crate::settings::write(path, &settings)
        {
            tracing::warn!("cannot note the clusters of the settings: {err}");
            return;
        }
        file.settings = settings;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Contexts as `(name, server, name in file)`.
    fn ids(contexts: &[(&str, &str, &str)]) -> Identities {
        contexts
            .iter()
            .map(|(n, s, f)| ((*n).to_owned(), ((*s).to_owned(), (*f).to_owned())))
            .collect()
    }

    /// Settings as `(key, server, name in file, production)`, labeled with their key.
    fn kept(entries: &[(&str, &str, &str, bool)]) -> Settings {
        let mut settings = Settings::default();
        for (key, server, in_file, production) in entries {
            settings.contexts.insert(
                (*key).to_owned(),
                ContextSettings {
                    server: (*server).to_owned(),
                    name_in_file: (*in_file).to_owned(),
                    production: *production,
                    label: (*key).to_owned(),
                    ..Default::default()
                },
            );
        }
        settings
    }

    #[test]
    fn settings_stay_with_a_renamed_context() {
        // `default` was the office, marked production. A new file earlier in KUBECONFIG names
        // its lab `default`, so the office is now `office`.
        let raw = kept(&[("default", "https://office", "default", true)]);
        let now = ids(&[
            ("default", "https://lab", "default"),
            ("office", "https://office", "default"),
        ]);
        let (settings, _) = resolve(&raw, &now);
        assert!(settings.context("office").production);
        assert!(!settings.context("default").production);
        // With the office file first again, it is `default` again.
        let before = ids(&[("default", "https://office", "default")]);
        assert!(resolve(&raw, &before).0.context("default").production);
    }

    #[test]
    fn a_context_named_back_gets_its_own_settings() {
        // The office file is gone, and the lab, renamed `lab` while it was there, is
        // `default` again: it gets the lab's settings, not the office's.
        let raw = kept(&[
            ("default", "https://office", "default", false),
            ("lab", "https://lab", "default", true),
        ]);
        let now = ids(&[("default", "https://lab", "default")]);
        let (settings, _) = resolve(&raw, &now);
        assert!(settings.context("default").production);
        assert_eq!(settings.context("default").label, "lab");
    }

    #[test]
    fn another_context_of_the_cluster_takes_nothing() {
        // `prod-admin` is gone; `prod-view` reaches the same cluster but is another context.
        let raw = kept(&[("prod-admin", "https://prod", "prod-admin", true)]);
        let now = ids(&[("prod-view", "https://prod", "prod-view")]);
        assert!(!resolve(&raw, &now).0.context("prod-view").production);
    }

    #[test]
    fn settings_stay_when_a_clusters_address_changes() {
        let raw = kept(&[("kind", "https://127.0.0.1:41000", "kind", true)]);
        let now = ids(&[("kind", "https://127.0.0.1:42000", "kind")]);
        let (settings, keys) = resolve(&raw, &now);
        assert!(settings.context("kind").production);
        // A change is noted for the new address, next to the settings as they were.
        let mut changed = settings.clone();
        changed.contexts.get_mut("kind").unwrap().label = "Kind".into();
        let raw = unresolve(&raw, &changed, &keys, &now);
        assert_eq!(raw.contexts["kind"].server, "https://127.0.0.1:41000");
        let (settings, _) = resolve(&raw, &now);
        assert_eq!(settings.context("kind").label, "Kind");
        assert!(settings.context("kind").production);
    }

    #[test]
    fn a_context_whose_cluster_is_gone_keeps_its_guard_rails() {
        // The office file is gone and the lab is `default` now: which cluster the settings were
        // for cannot be told from a cluster whose address changed, so they stay on the safe side.
        let raw = kept(&[("default", "https://office", "default", true)]);
        let lab = ids(&[("default", "https://lab", "default")]);
        assert!(resolve(&raw, &lab).0.context("default").production);
    }

    #[test]
    fn changes_are_kept_without_touching_another_clusters_settings() {
        // The settings under `default` are for the office, which another context reaches but
        // does not claim. The lab's settings, now `default`, are kept apart from them.
        let raw = kept(&[("default", "https://office", "old", true)]);
        let now = ids(&[
            ("default", "https://lab", "default"),
            ("office", "https://office", "office"),
        ]);
        let (mut settings, keys) = resolve(&raw, &now);
        // No context is the one the settings were made for, so the lab borrows them.
        assert!(settings.context("default").production);
        settings.contexts.insert(
            "default".into(),
            ContextSettings {
                label: "Lab".into(),
                ..Default::default()
            },
        );
        let raw = unresolve(&raw, &settings, &keys, &now);
        assert!(raw.contexts["default"].production, "the office's settings stay");
        assert_eq!(raw.contexts["default @ https://lab"].label, "Lab");
        assert_eq!(resolve(&raw, &now).0.context("default").label, "Lab");
    }

    #[test]
    fn another_change_leaves_settings_kept_for_a_cluster_that_is_gone() {
        // The office is gone, so the lab, `default` now, shows its settings to stay on the safe
        // side. A change elsewhere keeps them noted for the office, which finds them when back.
        let raw = kept(&[
            ("default", "https://office", "default", true),
            ("staging", "https://staging", "staging", false),
        ]);
        let lab = ids(&[
            ("default", "https://lab", "default"),
            ("staging", "https://staging", "staging"),
        ]);
        let (mut settings, keys) = resolve(&raw, &lab);
        settings.contexts.get_mut("staging").unwrap().label = "Staging".into();
        let raw = unresolve(&raw, &settings, &keys, &lab);
        assert_eq!(raw.contexts["default"].server, "https://office");
        let back = ids(&[
            ("default", "https://office", "default"),
            ("lab", "https://lab", "default"),
        ]);
        let (settings, _) = resolve(&raw, &back);
        assert!(settings.context("default").production);
        assert!(!settings.context("lab").production);
    }

    #[test]
    fn a_context_keeps_its_guard_rails_when_another_takes_its_old_address() {
        // Two local clusters swapped ports after a restart.
        let raw = kept(&[
            ("kind-a", "https://127.0.0.1:41000", "kind-a", true),
            ("kind-b", "https://127.0.0.1:42000", "kind-b", false),
        ]);
        let now = ids(&[
            ("kind-a", "https://127.0.0.1:42000", "kind-a"),
            ("kind-b", "https://127.0.0.1:41000", "kind-b"),
        ]);
        let (settings, _) = resolve(&raw, &now);
        assert!(settings.context("kind-a").production);
    }

    #[test]
    fn a_change_to_borrowed_settings_leaves_them_for_their_cluster() {
        // The office is gone and the lab, `default` now, borrows its settings, but not its
        // Grafana token. Turning production off on the lab keeps the office's for when it is back.
        let mut raw = kept(&[("default", "https://office", "default", true)]);
        raw.contexts
            .get_mut("default")
            .unwrap()
            .integrations
            .grafana_token = "secret".into();
        let lab = ids(&[("default", "https://lab", "default")]);
        let (mut settings, keys) = resolve(&raw, &lab);
        assert!(settings.context("default").production);
        assert!(settings.context("default").integrations.grafana_token.is_empty());
        // Unchanged, nothing is written apart.
        assert_eq!(unresolve(&raw, &settings, &keys, &lab), raw);
        settings
            .contexts
            .insert("default".into(), ContextSettings::default());
        let raw = unresolve(&raw, &settings, &keys, &lab);
        assert!(!resolve(&raw, &lab).0.context("default").production);
        let back = ids(&[
            ("default", "https://office", "default"),
            ("lab", "https://lab", "default"),
        ]);
        let (settings, _) = resolve(&raw, &back);
        assert!(settings.context("default").production);
        assert_eq!(settings.context("default").integrations.grafana_token, "secret");
        assert!(!settings.context("lab").production);
    }

    #[test]
    fn a_renamed_contexts_change_moves_its_settings_to_its_name() {
        let raw = kept(&[("default", "https://office", "default", true)]);
        let now = ids(&[
            ("default", "https://lab", "default"),
            ("office", "https://office", "default"),
        ]);
        let (mut settings, keys) = resolve(&raw, &now);
        settings.contexts.get_mut("office").unwrap().label = "Office".into();
        let raw = unresolve(&raw, &settings, &keys, &now);
        assert_eq!(raw.contexts.keys().collect::<Vec<_>>(), ["office"]);
        assert!(raw.contexts["office"].production);
    }

    #[test]
    fn settings_without_a_cluster_noted_are_read_by_name_and_then_noted() {
        let mut raw = kept(&[("old", "", "", true), ("elsewhere", "", "", false)]);
        let now = ids(&[("old", "https://office", "old")]);
        let (settings, _) = resolve(&raw, &now);
        assert!(settings.context("old").production);
        assert!(
            settings.contexts.contains_key("elsewhere"),
            "settings of unknown names stay"
        );
        assert!(stamp(&mut raw, &now));
        assert_eq!(raw.contexts["old"].server, "https://office");
        assert!(!stamp(&mut raw, &now));
        // Without any contexts known, the settings are as kept.
        assert_eq!(resolve(&raw, &Identities::new()).0, raw);
    }
}
