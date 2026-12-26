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
//! settings is kept under its name, noted for the cluster it reaches now; settings there that no
//! context matches move aside, to the name with their server. A guard rail turned on goes on in
//! those too, for a cluster whose address changes back.

use std::collections::{BTreeMap, HashMap, HashSet};

use kube::config::Kubeconfig;

use crate::Kubri;
use crate::session::Session;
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

/// Settings as a context that borrows them reads them: without what the user allowed or gave
/// only the cluster they were made for, which are changes by AI agents and the Grafana token.
fn lent(kept: &ContextSettings) -> ContextSettings {
    let mut settings = kept.clone();
    settings.integrations.grafana_token.clear();
    settings.agent_writes = false;
    settings
}

/// Turns on in `kept` the guard rails that `now` has and `before` had not.
fn add_guard_rails(kept: &mut ContextSettings, before: &ContextSettings, now: &ContextSettings) {
    kept.production |= now.production && !before.production;
    kept.read_only |= now.read_only && !before.read_only;
    kept.locked |= now.locked && !before.locked;
    let lists = [
        (
            &mut kept.production_namespaces,
            &before.production_namespaces,
            &now.production_namespaces,
        ),
        (
            &mut kept.production_labels,
            &before.production_labels,
            &now.production_labels,
        ),
    ];
    for (kept, before, now) in lists {
        for added in now.iter().filter(|n| !before.contains(n)) {
            if !kept.contains(added) {
                kept.push(added.clone());
            }
        }
    }
    kept.agent_writes &= now.agent_writes || !before.agent_writes;
}

/// `raw` with the settings of each context as `resolved` now has them. Unchanged settings stay
/// as they were kept, and so do borrowed ones; changed ones are kept under the context's name
/// where that is free, or else the name `keys` gave them, noted for the cluster the context
/// reaches now.
///
/// A cluster whose address changes back and forth has settings for each address. So a guard
/// rail turned on also goes on in the settings kept for the context's other addresses, where
/// no context reaches them now.
pub(crate) fn unresolve(
    raw: &Settings,
    resolved: &Settings,
    keys: &HashMap<String, String>,
    identities: &Identities,
) -> Settings {
    let mut kept = resolved.clone();
    kept.contexts = raw.contexts.clone();
    let mut changed = Vec::new();
    // Everything that stays is in place before a changed one looks for a free name.
    for (name, key) in keys {
        let Some(prior) = raw.contexts.get(key) else {
            continue;
        };
        let borrowed = identities.get(name).is_some_and(|id| borrows(prior, id));
        let before = if borrowed { lent(prior) } else { prior.clone() };
        let now = resolved.context(name);
        if resolved.contexts.contains_key(name) && now == before {
            continue;
        }
        if !borrowed {
            kept.contexts.remove(key);
        }
        changed.push((name, before, now));
    }
    for (name, now) in &resolved.contexts {
        if !keys.contains_key(name) {
            changed.push((name, ContextSettings::default(), now.clone()));
        }
    }
    changed.sort_by_key(|(name, ..)| *name);
    for (name, before, mut now) in changed {
        let Some((server, in_file)) = identities.get(name) else {
            if !now.is_default() {
                kept.contexts.insert(name.clone(), now);
            }
            continue;
        };
        for (key, other) in &mut kept.contexts {
            let other_address = other.name_in_file == *in_file
                && (key == name || key.starts_with(&format!("{name} @ ")))
                && !identities
                    .values()
                    .any(|(s, f)| *s == other.server && *f == other.name_in_file);
            if other_address {
                add_guard_rails(other, &before, &now);
            }
        }
        now.server.clone_from(server);
        now.name_in_file.clone_from(in_file);
        // Settings with everything turned off are kept where the context would borrow others
        // without them.
        if now.is_default() && !kept.contexts.contains_key(name) {
            continue;
        }
        // Settings under the context's name that no context has now make room for the newer
        // ones, which the next address then borrows.
        let orphan = kept.contexts.get(name).is_some_and(|other| {
            !identities
                .values()
                .any(|(s, f)| *s == other.server && *f == other.name_in_file)
        });
        if orphan && let Some(other) = kept.contexts.remove(name) {
            kept.contexts.insert(format!("{name} @ {}", other.server), other);
        }
        let key = if kept.contexts.contains_key(name) {
            // The context's name holds settings made for another cluster.
            keys.get(name)
                .filter(|key| !kept.contexts.contains_key(*key))
                .cloned()
                .unwrap_or_else(|| format!("{name} @ {server}"))
        } else {
            name.clone()
        };
        kept.contexts.insert(key, now);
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
    /// Finds settings for the contexts of `kubeconfig` from now on. Kept when a later one
    /// cannot be read, so no guard rail is lost meanwhile.
    pub(crate) fn know_clusters(&self, kubeconfig: &Kubeconfig) {
        self.settings_file().identities = identities(kubeconfig);
    }

    /// The server `context` reaches, as its kubeconfig entry names it.
    pub(crate) fn server_of(&self, context: &str) -> Option<String> {
        let file = self.settings.read().unwrap_or_else(|e| e.into_inner());
        file.identities.get(context).map(|(server, _)| server.clone())
    }

    /// Whether the name of `session`'s context reaches another cluster now, or none.
    pub(crate) fn moved(&self, session: &Session) -> bool {
        session.origin.is_some() && session.origin != self.server_of(&session.info.context)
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
        assert_eq!(raw.contexts["kind"].server, "https://127.0.0.1:42000");
        assert_eq!(raw.contexts["kind @ https://127.0.0.1:41000"].label, "kind");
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
        assert!(
            raw.contexts["default @ https://office"].production,
            "the office's settings stay"
        );
        assert_eq!(raw.contexts["default"].label, "Lab");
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

    /// `raw` after `change` to the settings of `name`, as the contexts of `now` read them.
    fn changed(
        raw: &Settings,
        now: &Identities,
        name: &str,
        change: impl Fn(&mut ContextSettings),
    ) -> Settings {
        let (mut settings, keys) = resolve(raw, now);
        change(settings.contexts.entry(name.to_owned()).or_default());
        unresolve(raw, &settings, &keys, now)
    }

    #[test]
    fn a_change_never_replaces_settings_kept_under_the_contexts_name() {
        // The office's settings are still under `default`, the lab's name now.
        let raw = kept(&[("default", "https://office", "default", true)]);
        for office in ["a-office", "office"] {
            let now = ids(&[
                ("default", "https://lab", "default"),
                (office, "https://office", "default"),
            ]);
            let raw = changed(&raw, &now, "default", |s| s.locked = true);
            let settings = resolve(&raw, &now).0;
            assert!(settings.context("default").locked && !settings.context("default").production);
            assert!(settings.context(office).production && !settings.context(office).locked);
        }
    }

    #[test]
    fn guard_rails_stay_when_an_address_changes_back_and_forth() {
        let at = |port: u16| ids(&[("kind", &format!("https://127.0.0.1:{port}"), "kind")]);
        let raw = changed(&Settings::default(), &at(1), "kind", |s| s.label = "Kind".into());
        let raw = changed(&raw, &at(2), "kind", |s| s.label = "Two".into());
        let raw = changed(&raw, &at(2), "kind", |s| s.production = true);
        for port in 1..4 {
            assert!(resolve(&raw, &at(port)).0.context("kind").production, "{port}");
        }
        assert_eq!(resolve(&raw, &at(1)).0.context("kind").label, "Kind");
        assert_eq!(resolve(&raw, &at(3)).0.context("kind").label, "Two", "the latest");
        // Turned off at one address, it stays off there and at a new one, with nothing else
        // set either.
        let raw = changed(&raw, &at(2), "kind", |s| *s = ContextSettings::default());
        assert!(!resolve(&raw, &at(2)).0.context("kind").production);
        assert!(!resolve(&raw, &at(3)).0.context("kind").production);
        assert!(resolve(&raw, &at(1)).0.context("kind").production);
    }

    #[test]
    fn a_borrowed_consent_for_agents_does_not_count() {
        let mut raw = kept(&[("default", "https://sandbox", "default", false)]);
        raw.contexts.get_mut("default").unwrap().agent_writes = true;
        let now = ids(&[("default", "https://prod", "default")]);
        assert!(!resolve(&raw, &now).0.context("default").agent_writes);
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
