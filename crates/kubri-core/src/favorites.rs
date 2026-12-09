//! Favorite port-forwards shared between contexts: a stack, or all favorites of one context,
//! copied to another, such as from dev to staging, on the same local ports.

use serde::Serialize;

use crate::{ContextSettings, Error, FavoriteForward, Kubri, Result, Settings};

/// What copying favorites to another context did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FavoriteCopy {
    /// How many favorites the context has now that it did not have before.
    pub added: u32,
    /// Favorites the context has already: the same target and port.
    pub skipped: Vec<FavoriteForward>,
    /// Favorites left out because one there uses their local port.
    pub conflicts: Vec<PortTaken>,
    /// The settings after the copy, as the UI gets them.
    pub settings: Settings,
}

/// A favorite not copied, and the favorite of the other context on its local port.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PortTaken {
    pub favorite: FavoriteForward,
    pub by: FavoriteForward,
}

/// Whether two favorites forward to the same target and port, whatever their local port.
fn same_forward(a: &FavoriteForward, b: &FavoriteForward) -> bool {
    a.target.resource == b.target.resource
        && a.target.namespace == b.target.namespace
        && a.target.name == b.target.name
        && a.remote_port == b.remote_port
}

/// A favorite as another context gets it: for that context, not the one it was copied from,
/// and never started on connect in a production context, where nobody asked for it to start.
fn copied(mut favorite: FavoriteForward, to: &ContextSettings) -> FavoriteForward {
    favorite.target.context = None;
    if to.production {
        favorite.start_on_connect = false;
    }
    favorite
}

/// Adds `favorites` to `kept` on their own local ports, leaving out those `kept` forwards
/// already and those whose local port a favorite there uses.
fn copy_into(kept: &mut Vec<FavoriteForward>, favorites: Vec<FavoriteForward>) -> FavoriteCopy {
    let mut copy = FavoriteCopy::default();
    for favorite in favorites {
        if kept.iter().any(|k| same_forward(k, &favorite)) {
            copy.skipped.push(favorite);
        } else if let Some(by) = kept.iter().find(|k| k.local_port == favorite.local_port) {
            copy.conflicts.push(PortTaken {
                by: by.clone(),
                favorite,
            });
        } else {
            kept.push(favorite);
            copy.added += 1;
        }
    }
    copy
}

impl Kubri {
    /// Copies favorite port-forwards into the settings of the context `to`, with their names,
    /// stacks and local ports; into a production context, they do not start on connect. Says which were there already and which were left out because
    /// their local port is taken there.
    pub async fn copy_favorite_forwards(
        &self,
        to: &str,
        favorites: Vec<FavoriteForward>,
    ) -> Result<FavoriteCopy> {
        self.ensure_context_allowed(to)?;
        if !self.context_names().await.contains(to) {
            return Err(Error::UnknownContext(to.to_owned()));
        }
        let mut copy = FavoriteCopy::default();
        self.update_settings(|settings| {
            let mut context = settings.context(to);
            let favorites = favorites.into_iter().map(|f| copied(f, &context)).collect();
            copy = copy_into(&mut context.forwards, favorites);
            settings.set_context(to, context)
        })?;
        copy.settings = self.shown_settings();
        Ok(copy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ObjectRef, ResourceRef};

    fn favorite(name: &str, remote_port: u16, local_port: u16) -> FavoriteForward {
        FavoriteForward {
            target: ObjectRef {
                context: None,
                resource: ResourceRef {
                    group: String::new(),
                    version: "v1".into(),
                    plural: "services".into(),
                },
                namespace: Some("shop".into()),
                name: name.into(),
            },
            name: String::new(),
            remote_port,
            local_port,
            address: String::new(),
            start_on_connect: false,
            group: "Checkout flow".into(),
            env: String::new(),
            scheme: String::new(),
            path: String::new(),
        }
    }

    #[test]
    fn copies_skip_what_is_there_and_keep_local_ports() {
        let mut kept = vec![favorite("orders", 80, 20001), favorite("cart", 80, 20002)];
        let copy = copy_into(
            &mut kept,
            vec![
                // Forwarded there already, on another local port: left as it is.
                favorite("orders", 80, 30001),
                // Its local port is cart's there.
                favorite("payments", 80, 20002),
                favorite("search", 80, 20003),
                // A second one on the same new port conflicts with the first.
                favorite("users", 80, 20003),
            ],
        );
        assert_eq!(copy.added, 1);
        assert_eq!(copy.skipped, vec![favorite("orders", 80, 30001)]);
        let conflicts: Vec<_> = copy
            .conflicts
            .iter()
            .map(|c| (c.favorite.target.name.as_str(), c.by.target.name.as_str()))
            .collect();
        assert_eq!(conflicts, [("payments", "cart"), ("users", "search")]);
        assert_eq!(kept.len(), 3);
        assert_eq!(kept[2], favorite("search", 80, 20003));
    }

    #[test]
    fn copies_are_for_their_context_and_start_on_their_own_only_outside_production() {
        let starting = FavoriteForward {
            target: ObjectRef {
                context: Some("dev".into()),
                ..favorite("orders", 80, 20001).target
            },
            start_on_connect: true,
            ..favorite("orders", 80, 20001)
        };
        let staging = copied(starting.clone(), &ContextSettings::default());
        assert_eq!(staging.target.context, None);
        assert!(staging.start_on_connect);
        let prod = ContextSettings {
            production: true,
            ..Default::default()
        };
        let prod = copied(starting, &prod);
        assert_eq!(prod.target.context, None);
        assert!(!prod.start_on_connect);
    }

    #[tokio::test]
    async fn copies_go_to_contexts_of_the_kubeconfig_only() {
        let kubeconfig = kube::config::Kubeconfig::from_yaml(
            r#"
clusters: [{name: c, cluster: {server: "https://192.0.2.1:6443"}}]
users: [{name: u, user: {token: t}}]
contexts: [{name: dev, context: {cluster: c, user: u}}, {name: staging, context: {cluster: c, user: u}}]
"#,
        )
        .unwrap();
        let kubri = Kubri::from_kubeconfig(kubeconfig);
        kubri
            .set_context_settings(
                "staging",
                ContextSettings {
                    forwards: vec![favorite("cart", 80, 20002)],
                    ..Default::default()
                },
            )
            .unwrap();
        let copy = kubri
            .copy_favorite_forwards(
                "staging",
                vec![favorite("orders", 80, 20001), favorite("cart", 80, 20002)],
            )
            .await
            .unwrap();
        assert_eq!((copy.added, copy.skipped.len()), (1, 1));
        let forwards = &copy.settings.contexts["staging"].forwards;
        assert_eq!(forwards.len(), 2);
        assert_eq!(forwards[1].group, "Checkout flow");
        assert_eq!(kubri.settings().context("staging").forwards, *forwards);
        let unknown = kubri
            .copy_favorite_forwards("prod", vec![favorite("orders", 80, 1)])
            .await;
        assert!(matches!(unknown, Err(Error::UnknownContext(ref c)) if c == "prod"));
    }
}
