//! Settings that stay with their cluster when its context's name changes. Settings are kept by
//! context name, but a name can move to another cluster: Kubri names a context after its file
//! when an earlier kubeconfig file has one of the same name for another server, so adding,
//! removing or reordering files can give a name to a different cluster. Each context's
//! settings remember the server they were made for; when that server is now reached under
//! another name, they move there. Where that is not clear, the context now using the name keeps
//! them, and the protections (production, read-only, locked, production namespaces) of
//! settings that could not move are added to the context that reaches their server, so a
//! guard rail is never lost on the way.

use std::collections::{BTreeMap, HashMap};

use kube::config::Kubeconfig;

use crate::Kubri;
use crate::settings::{ContextSettings, Settings};

/// The server each context of `kubeconfig` reaches.
pub(crate) fn servers(kubeconfig: &Kubeconfig) -> HashMap<String, String> {
    kubeconfig
        .contexts
        .iter()
        .filter_map(|named| {
            let cluster = &named.context.as_ref()?.cluster;
            let found = kubeconfig.clusters.iter().find(|c| &c.name == cluster)?;
            let server = found.cluster.as_ref()?.server.clone()?;
            Some((named.name.clone(), server))
        })
        .collect()
}

/// Notes the server of each context's settings that has none yet, from `servers`. Returns
/// whether anything changed.
pub(crate) fn stamp(settings: &mut Settings, servers: &HashMap<String, String>) -> bool {
    let mut changed = false;
    for (name, context) in &mut settings.contexts {
        if context.server.is_empty()
            && let Some(server) = servers.get(name)
        {
            context.server.clone_from(server);
            changed = true;
        }
    }
    changed
}

/// Moves each context's settings to the context that now reaches the server they were made for,
/// as [`crate::follow`] says. Returns the moves made, from the old name to the new one.
pub(crate) fn follow(settings: &mut Settings, servers: &HashMap<String, String>) -> Vec<(String, String)> {
    let reaches = |name: &str, server: &str| servers.get(name).is_some_and(|s| s == server);
    // Settings whose name no longer reaches their server.
    let astray: Vec<String> = settings
        .contexts
        .iter()
        .filter(|(name, c)| !c.server.is_empty() && !reaches(name, &c.server))
        .map(|(name, _)| name.clone())
        .collect();
    let mut wanted: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for name in &astray {
        let server = &settings.contexts[name].server;
        let mut found = servers.iter().filter(|(_, s)| *s == server).map(|(n, _)| n);
        if let (Some(target), None) = (found.next(), found.next()) {
            wanted.entry(target.clone()).or_default().push(name.clone());
        }
    }
    // A move is made only to a context wanted by these settings alone, and whose own settings
    // are moving away too, so a move never replaces settings that stay.
    let mut moves: BTreeMap<String, String> = wanted
        .into_iter()
        .filter_map(|(target, from)| match from.as_slice() {
            [from] => Some((from.clone(), target)),
            _ => None,
        })
        .collect();
    loop {
        let before = moves.len();
        let leaving: Vec<String> = moves.keys().cloned().collect();
        moves.retain(|_, target| !settings.contexts.contains_key(target) || leaving.contains(target));
        if moves.len() == before {
            break;
        }
    }
    let moves: Vec<(String, String)> = moves.into_iter().collect();
    apply(settings, servers, &moves);
    moves
}

/// Makes `moves`, then adds the protections of settings left astray to the context that
/// reaches their server.
fn apply(settings: &mut Settings, servers: &HashMap<String, String>, moves: &[(String, String)]) {
    let mut taken: Vec<(String, ContextSettings)> = moves
        .iter()
        .filter_map(|(from, to)| Some((to.clone(), settings.contexts.remove(from)?)))
        .collect();
    for (to, context) in taken.drain(..) {
        settings.contexts.insert(to, context);
    }
    let left: Vec<(String, ContextSettings)> = settings
        .contexts
        .iter()
        .filter(|(name, c)| !c.server.is_empty() && servers.get(*name) != Some(&c.server))
        .map(|(n, c)| (n.clone(), c.clone()))
        .collect();
    for (_, astray) in left {
        for (name, server) in servers {
            if *server == astray.server {
                let context = settings
                    .contexts
                    .entry(name.clone())
                    .or_insert_with(|| ContextSettings {
                        server: server.clone(),
                        ..Default::default()
                    });
                protect(context, &astray);
            }
        }
    }
}

/// Adds the protections of `from` to `to`.
fn protect(to: &mut ContextSettings, from: &ContextSettings) {
    to.production |= from.production;
    to.read_only |= from.read_only;
    to.locked |= from.locked;
    for namespace in &from.production_namespaces {
        if !to.production_namespaces.contains(namespace) {
            to.production_namespaces.push(namespace.clone());
        }
    }
    for selector in &from.production_labels {
        if !to.production_labels.contains(selector) {
            to.production_labels.push(selector.clone());
        }
    }
    to.agent_writes &= from.agent_writes;
}

impl Kubri {
    /// Notes the servers of settings made since the kubeconfig was last read, then lets them
    /// follow their clusters in `fresh`; `old` is the kubeconfig before, if there was one.
    pub(crate) fn follow_clusters(&self, old: Option<&Kubeconfig>, fresh: Option<&Kubeconfig>) {
        let mut file = self.settings_file();
        if file.error.is_some() {
            return;
        }
        let mut settings = file.settings.clone();
        let mut changed = old.is_some_and(|old| stamp(&mut settings, &servers(old)));
        if let Some(fresh) = fresh {
            let servers = servers(fresh);
            for (from, to) in follow(&mut settings, &servers) {
                tracing::info!("the settings of {from} moved to {to}, which now reaches their cluster");
            }
            changed |= settings != file.settings;
            changed |= stamp(&mut settings, &servers);
        }
        if !changed {
            return;
        }
        if let Some(path) = &file.path
            && let Err(err) = crate::settings::write(path, &settings)
        {
            tracing::warn!("cannot keep settings with their clusters: {err}");
            return;
        }
        file.settings = settings;
    }

    /// The settings of `context` as guard rails read them: its own, with the protections of any
    /// settings made for the cluster it reaches that are kept under a name this Kubri knows for
    /// another cluster, or not at all. That is the case when another Kubri sharing the settings
    /// file, such as the window while this one serves an AI agent, read the kubeconfig files
    /// later and moved them.
    pub(crate) fn guarded_settings(&self, context: &str) -> ContextSettings {
        let settings = self.settings();
        let mut own = settings.context(context);
        let Ok(kubeconfig) = self.kubeconfig.try_read() else {
            return own;
        };
        let Ok(kubeconfig) = kubeconfig.as_ref() else {
            return own;
        };
        let servers = servers(kubeconfig);
        let Some(mine) = servers.get(context) else {
            return own;
        };
        for (name, other) in &settings.contexts {
            if name != context && other.server == *mine && servers.get(name) != Some(mine) {
                protect(&mut own, other);
            }
        }
        own
    }

    /// The server `context` reaches in the kubeconfig read now, if known; `None` too while the
    /// kubeconfig is being read again.
    pub(crate) fn server_of(&self, context: &str) -> Option<String> {
        let kubeconfig = self.kubeconfig.try_read().ok()?;
        servers(kubeconfig.as_ref().ok()?).remove(context)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn servers(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(n, s)| ((*n).to_owned(), (*s).to_owned()))
            .collect()
    }

    fn with(entries: &[(&str, &str, bool)]) -> Settings {
        let mut settings = Settings::default();
        for (name, server, production) in entries {
            settings.contexts.insert(
                (*name).to_owned(),
                ContextSettings {
                    server: (*server).to_owned(),
                    production: *production,
                    label: (*name).to_owned(),
                    ..Default::default()
                },
            );
        }
        settings
    }

    #[test]
    fn settings_move_to_the_context_that_now_reaches_their_cluster() {
        // `default` was the office, marked production. A new file earlier in KUBECONFIG names
        // its lab `default`, so the office is now `office-default`.
        let mut settings = with(&[("default", "https://office", true)]);
        let now = servers(&[("default", "https://lab"), ("office-default", "https://office")]);
        let moves = follow(&mut settings, &now);
        assert_eq!(moves, [("default".to_owned(), "office-default".to_owned())]);
        assert!(settings.context("office-default").production);
        assert!(!settings.context("default").production);
        // Once moved, they stay.
        assert!(follow(&mut settings, &now).is_empty());
    }

    #[test]
    fn two_contexts_swapping_names_swap_settings() {
        let mut settings = with(&[("a", "https://one", true), ("b", "https://two", false)]);
        let now = servers(&[("a", "https://two"), ("b", "https://one")]);
        follow(&mut settings, &now);
        assert!(settings.context("b").production);
        assert_eq!(settings.context("b").label, "a");
        assert!(!settings.context("a").production);
        assert_eq!(settings.context("a").label, "b");
    }

    #[test]
    fn protections_are_never_lost_where_moving_is_not_clear() {
        // The office's settings were under `default`. The office file is gone, and the lab, whose
        // production settings were under `lab-default`, is now `default`.
        let mut settings = with(&[
            ("default", "https://office", false),
            ("lab-default", "https://lab", true),
        ]);
        let now = servers(&[("default", "https://lab")]);
        assert!(follow(&mut settings, &now).is_empty());
        assert!(settings.context("default").production, "the lab stays production");
        // Two contexts reach the office: which one the settings were for is not clear, so both
        // keep the protections.
        let mut settings = with(&[("default", "https://office", true)]);
        let now = servers(&[
            ("default", "https://lab"),
            ("admin", "https://office"),
            ("viewer", "https://office"),
        ]);
        assert!(follow(&mut settings, &now).is_empty());
        assert!(settings.context("default").production);
        assert!(settings.context("admin").production);
        assert!(settings.context("viewer").production);
    }

    #[test]
    fn a_move_never_replaces_settings_that_cannot_move() {
        // a's settings want b, but b's own settings (production, for s3) cannot move to c, which
        // has settings of its own that stay. Nothing moves, and s3's protection stays on c.
        let mut settings = with(&[("a", "s2", false), ("b", "s3", true), ("c", "s4", false)]);
        let now = servers(&[("a", "s1"), ("b", "s2"), ("c", "s3")]);
        assert!(follow(&mut settings, &now).is_empty());
        assert_eq!(settings.context("b").label, "b");
        assert!(settings.context("c").production);
        // Two settings for one server: neither moves, and the target keeps its own.
        let mut settings = with(&[("a", "s2", false), ("x", "s2", true), ("b", "s9", false)]);
        let now = servers(&[("a", "s1"), ("b", "s2"), ("x", "s8")]);
        assert!(follow(&mut settings, &now).is_empty());
        assert_eq!(settings.context("b").label, "b");
        assert!(settings.context("b").production);
    }

    #[test]
    fn a_kubri_that_read_the_files_earlier_keeps_the_guard_rails() {
        // This Kubri still knows the office as `default`; another one, which read the files after
        // a new one came first, moved its production settings to `office-default`.
        let kubeconfig = Kubeconfig::from_yaml(
            "clusters: [{name: o, cluster: {server: 'https://office'}}, {name: s, cluster: {server: 'https://staging'}}]\n\
             contexts: [{name: default, context: {cluster: o}}, {name: staging, context: {cluster: s}}]\n",
        )
        .unwrap();
        let kubri = Kubri::from_kubeconfig(kubeconfig);
        kubri.settings_file().settings = with(&[
            ("office-default", "https://office", true),
            ("staging", "https://staging", false),
        ]);
        assert!(kubri.guarded_settings("default").production);
        assert!(!kubri.guarded_settings("staging").production);
        // Another context of the same cluster, known as such here, does not take them.
        let kubeconfig = Kubeconfig::from_yaml(
            "clusters: [{name: o, cluster: {server: 'https://office'}}]\n\
             contexts: [{name: admin, context: {cluster: o}}, {name: viewer, context: {cluster: o}}]\n",
        )
        .unwrap();
        let kubri = Kubri::from_kubeconfig(kubeconfig);
        kubri.settings_file().settings = with(&[("admin", "https://office", true)]);
        assert!(!kubri.guarded_settings("viewer").production);
    }

    #[test]
    fn editing_settings_kept_for_another_cluster_keeps_them_for_it() {
        let kubeconfig = Kubeconfig::from_yaml(
            "clusters: [{name: l, cluster: {server: 'https://lab'}}]\n\
             contexts: [{name: default, context: {cluster: l}}, {name: new, context: {cluster: l}}]\n",
        )
        .unwrap();
        let kubri = Kubri::from_kubeconfig(kubeconfig);
        kubri.settings_file().settings = with(&[("default", "https://office", true)]);
        let edited = ContextSettings {
            label: "Lab".into(),
            production: true,
            ..Default::default()
        };
        let saved = kubri.set_context_settings("default", edited.clone()).unwrap();
        assert_eq!(saved.context("default").server, "https://office");
        let saved = kubri.set_context_settings("new", edited).unwrap();
        assert_eq!(saved.context("new").server, "https://lab");
    }

    #[test]
    fn settings_without_a_server_are_noted_and_left_alone() {
        let mut settings = with(&[("old", "", true)]);
        let now = servers(&[("old", "https://office")]);
        assert!(follow(&mut settings, &now).is_empty());
        assert!(stamp(&mut settings, &now));
        assert_eq!(settings.context("old").server, "https://office");
        assert!(!stamp(&mut settings, &now));
    }
}
