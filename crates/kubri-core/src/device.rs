//! Remote access: another device, such as a phone, using the Kubri on this computer. Each
//! device has rights the user gave it when approving it at this computer: whether it may only
//! look or also change, whether production stays off limits, and which contexts it sees.
//!
//! A remote device acts with this computer's credentials, so every call is classified by
//! [`Call::effect`], and a device never makes a call that reads or changes this computer
//! itself: its files, settings, programs or network. The rules hold in the core, whatever app
//! or server passes the device's requests on.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::{Call, Error, Kubri, Result, team};

/// Why a remote device may not make a call that uses this computer itself.
pub(crate) const ONLY_HERE: &str = "this works only at the computer Kubri runs on, not from a remote device";
/// Why a device that may only look cannot change anything.
pub(crate) const LOOK_ONLY: &str = "this device may only look at the clusters";
pub(crate) const NO_PRODUCTION_CONTEXT: &str = "this device never changes a production context";
pub(crate) const NO_PRODUCTION_NAMESPACE: &str = "this device never changes a production namespace";
pub(crate) const LOCKED: &str = "this context is locked; a remote device cannot unlock it";
/// A chart named by the device could be a folder on this computer or an address in its network.
pub(crate) const NO_NEW_CHART: &str =
    "from a remote device, a release can only be upgraded with the chart it already runs";
pub(crate) const NO_LOCAL_TERMINAL: &str =
    "A remote device has no local terminal: it would be a shell on the computer Kubri runs on.";
pub(crate) const NO_EXPLAIN_CLI: &str =
    "A remote device cannot use Claude Code or Codex: they would run on the computer Kubri runs on.";

/// What a call does, for deciding whether a remote device may make it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Reads the cluster, or what Kubri knows about it.
    Reads,
    /// Changes the cluster.
    ChangesCluster,
    /// Reads or changes this computer: its files, settings, programs, ports or network.
    UsesComputer,
}

impl Call {
    /// What the call does. Every call is named here, without a catch-all, so a new call does
    /// not compile until someone decides what a remote device may do with it.
    pub fn effect(self) -> Effect {
        use Call::*;
        match self {
            // Contexts and kubeconfig files on this computer.
            ReloadContexts | KubeconfigFiles | InspectKubeconfig | AddContexts | RemoveContext => {
                Effect::UsesComputer
            }
            // Unlocking is a decision made at this computer, like the settings.
            Unlock | Lock => Effect::UsesComputer,
            SetContextSettings
            | SetDiffSettings
            | SetHistorySettings
            | SetConnectionSettings
            | SetTerminalSettings
            | SetLabelTemplates
            | SetColumnSettings
            | SetAgentSettings
            | SetExplainSettings
            | SetSavedSearches => Effect::UsesComputer,
            // Programs, ports and the network of this computer.
            ExplainClis | FetchManifest | HelmChartValues | RunPlugin | LocalClusters => Effect::UsesComputer,
            PortForwards | StartPortForward | StartFavoriteForwards | StopPortForward | PortsInUse => {
                Effect::UsesComputer
            }
            Benchmarks | StartBenchmark | StopBenchmark | RemoveBenchmark => Effect::UsesComputer,

            ReplaceObject | PatchObject | DeleteObject | Scale | Restart | Debug | Apply | TriggerCronJob
            | SuspendCronJob | Gitops | RenewCertificate | SetImages | Rollback | SetMemoryLimit
            | SetResources | Cordon | Drain | HelmRollback | HelmUninstall | HelmChange => {
                Effect::ChangesCluster
            }

            Contexts | SwitchContext | CancelSwitch | CloseSnapshot | Resources | RefreshResources
            | Schema | Access | WhoAmI | ReadableNamespaces | Guard | Settings | History | HistoryDetail
            | GetObject | GetObjectElsewhere | Preview | Drill | UsedBy | ManagedBy | Events | MemoryFix
            | Scheduling | ServiceCheck | Capacity | RightSizing | Search | FleetCluster | Views
            | RenderView | Metrics | Pulse | Xray | Graph | Sanitize | Rbac | Permissions | Integrations
            | Charts | UsageHistory | Dashboards | GrafanaLogs | IntegrationUrl | LokiLogs | HelmReleases
            | HelmRelease | HelmHistory | HelmVersion | HelmSearch | LatestRelease | K9sConfig | K9sSkin
            | LocalTerminalInfo => Effect::Reads,
        }
    }
}

/// What a device may do in the clusters.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum DeviceAccess {
    /// Only look.
    #[default]
    Look,
    /// Look and change, but never a production context or namespace.
    Change,
    /// Look and change, production too.
    ChangeProduction,
}

/// The contexts a device sees. The others do not exist for it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase", tag = "kind")]
#[ts(export)]
pub enum DeviceContexts {
    #[default]
    All,
    Only {
        names: BTreeSet<String>,
    },
}

impl DeviceContexts {
    pub fn allows(&self, context: &str) -> bool {
        match self {
            DeviceContexts::All => true,
            DeviceContexts::Only { names } => names.contains(context),
        }
    }
}

/// What the user allowed a device when approving it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeviceRights {
    pub access: DeviceAccess,
    pub contexts: DeviceContexts,
}

impl DeviceRights {
    /// Refuses `call` when the device may not make it, before anything runs.
    pub fn admit(&self, call: Call) -> Result<()> {
        match (call.effect(), self.access) {
            (Effect::Reads, _) => Ok(()),
            (Effect::UsesComputer, _) => Err(Error::Unsupported(ONLY_HERE.into())),
            (Effect::ChangesCluster, DeviceAccess::Look) => Err(Error::ReadOnly(LOOK_ONLY.into())),
            (Effect::ChangesCluster, DeviceAccess::Change | DeviceAccess::ChangeProduction) => Ok(()),
        }
    }
}

/// A device the user approved at this computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Device {
    /// The name shown at this computer and in the audit log, such as the phone's model.
    pub name: String,
    pub rights: DeviceRights,
}

/// Whom a Kubri acts for, when not for its own user at this computer.
#[derive(Debug, Clone)]
pub(crate) enum Remote {
    /// A person signed in to a Kubri shared by a team.
    Person(team::ActAs),
    /// A device using the Kubri on this computer from elsewhere.
    Device(Device),
}

impl Kubri {
    /// A Kubri for a remote device. It shares this Kubri's kubeconfig, settings and change
    /// history, is read-only when this one is, and refuses what the device may not do. It
    /// has a connection of its own, so the device switching contexts does not move this one.
    /// A device's rights are fixed for the Kubri made for it: make a new one when they change.
    pub fn for_device(&self, device: Device) -> Kubri {
        let mut kubri = Kubri::sharing(self.kubeconfig.clone(), self.settings.clone());
        kubri.remote = Some(Remote::Device(device));
        if self.read_only.load(std::sync::atomic::Ordering::Relaxed) {
            kubri.set_read_only();
        }
        // What this computer recorded is the device user's own history.
        if let Ok(store) = self.history_store() {
            let _ = kubri.history.set(Ok(store));
        }
        kubri
    }

    /// The device this Kubri acts for, when it serves a remote device.
    pub fn device(&self) -> Option<&Device> {
        match &self.remote {
            Some(Remote::Device(device)) => Some(device),
            Some(Remote::Person(_)) | None => None,
        }
    }

    /// Acts for someone elsewhere: a person on a shared server or a remote device.
    pub(crate) fn is_remote(&self) -> bool {
        self.remote.is_some()
    }

    /// Refuses `call` when this Kubri serves a remote device that may not make it.
    pub(crate) fn admit(&self, call: Call) -> Result<()> {
        match self.device() {
            Some(device) => device.rights.admit(call),
            None => Ok(()),
        }
    }

    /// Fails as if `context` did not exist when this Kubri serves a device that may not see it.
    pub(crate) fn ensure_context_allowed(&self, context: &str) -> Result<()> {
        match self.device() {
            Some(device) if !device.rights.contexts.allows(context) => {
                Err(Error::UnknownContext(context.to_owned()))
            }
            _ => Ok(()),
        }
    }

    /// Whether this Kubri may show `context` at all.
    pub(crate) fn sees_context(&self, context: &str) -> bool {
        self.ensure_context_allowed(context).is_ok()
    }

    /// Fails for a call that only works at this computer: for a person on a shared server
    /// with `team_reason`, for a remote device with [`ONLY_HERE`].
    pub(crate) fn ensure_local(&self, team_reason: &str) -> Result<()> {
        match &self.remote {
            None => Ok(()),
            Some(Remote::Person(_)) => Err(Error::Unsupported(team_reason.to_owned())),
            Some(Remote::Device(_)) => Err(Error::Unsupported(ONLY_HERE.into())),
        }
    }

    /// Why this Kubri never changes a namespace marked as production, if it does not.
    pub(crate) fn production_namespace_rule(&self) -> Option<&'static str> {
        if self.agent.load(std::sync::atomic::Ordering::Relaxed) {
            return Some(crate::PRODUCTION_NAMESPACE);
        }
        match self.device()?.rights.access {
            DeviceAccess::Look | DeviceAccess::Change => Some(NO_PRODUCTION_NAMESPACE),
            DeviceAccess::ChangeProduction => None,
        }
    }

    /// The guard for a remote device in `context` with these settings, or `None` when this
    /// Kubri does not serve one. A device never unlocks a locked context.
    pub(crate) fn device_guard(
        &self,
        context: Option<&str>,
        settings: &crate::ContextSettings,
    ) -> Option<crate::Guard> {
        let device = self.device()?;
        let reason = match (device.rights.access, context) {
            (_, Some(context)) if !device.rights.contexts.allows(context) => {
                Some(Error::UnknownContext(context.to_owned()).to_string())
            }
            (DeviceAccess::Look, _) => Some(LOOK_ONLY.into()),
            (DeviceAccess::Change, _) if settings.production => Some(NO_PRODUCTION_CONTEXT.into()),
            _ if settings.locked => Some(LOCKED.into()),
            _ => None,
        };
        Some(crate::Guard {
            read_only: reason.is_some(),
            reason,
            ..Default::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::Locked;
    use std::sync::Arc;

    use kube::config::Kubeconfig;
    use serde_json::json;

    use super::*;
    use crate::history::{ChangeKind, NewEntry};
    use crate::session::Session;
    use crate::{
        ClusterInfo, ContextSettings, HelmChange, HelmChartRef, ObjectRef, Request, ResourceInfo,
        ResourceRef, testing,
    };

    fn call(name: &str) -> Call {
        *Call::ALL
            .iter()
            .find(|call| call.name() == name)
            .unwrap_or_else(|| panic!("no call {name}"))
    }

    fn device(access: DeviceAccess, contexts: DeviceContexts) -> Device {
        Device {
            name: "phone".into(),
            rights: DeviceRights { access, contexts },
        }
    }

    fn only(names: &[&str]) -> DeviceContexts {
        DeviceContexts::Only {
            names: names.iter().map(|n| (*n).to_owned()).collect(),
        }
    }

    /// A Kubri with the contexts `dev` and `prod`, at an address nothing answers.
    fn computer() -> Kubri {
        let kubeconfig = Kubeconfig::from_yaml(
            r#"
clusters: [{name: c, cluster: {server: "https://192.0.2.1:6443"}}]
users: [{name: u, user: {token: t}}]
contexts: [{name: dev, context: {cluster: c, user: u}}, {name: prod, context: {cluster: c, user: u}}]
"#,
        )
        .unwrap();
        Kubri::from_kubeconfig(kubeconfig)
    }

    /// Connects `kubri` to `context` on a fake API server that accepts everything.
    async fn connect(kubri: &Kubri, context: &str) -> Arc<std::sync::Mutex<Vec<testing::Recorded>>> {
        let (client, requests) = testing::client(|_| (200, r#"{"kind":"Status","status":"Success"}"#.into()));
        let info = ClusterInfo {
            context: context.into(),
            server: "https://fake".into(),
            version: "v1.36.0".into(),
            default_namespace: "default".into(),
            snapshot: None,
            resumed: false,
        };
        let configmaps = ResourceInfo {
            reference: configmaps(),
            kind: "ConfigMap".into(),
            singular: "configmap".into(),
            short_names: Vec::new(),
            namespaced: true,
            verbs: vec!["list".into(), "patch".into()],
            subresources: Vec::new(),
        };
        *kubri.session.write().await = Some(Arc::new(Session::new(info, client, vec![configmaps])));
        requests
    }

    fn configmaps() -> ResourceRef {
        ResourceRef {
            group: String::new(),
            version: "v1".into(),
            plural: "configmaps".into(),
        }
    }

    fn config_map(namespace: &str) -> ObjectRef {
        ObjectRef {
            resource: configmaps(),
            namespace: Some(namespace.into()),
            name: "settings".into(),
            context: None,
        }
    }

    fn request(value: serde_json::Value) -> Request {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn calls_that_reach_this_computer_are_never_made_for_a_device() {
        // Each of these reads or changes the computer Kubri runs on: its files, settings,
        // programs, ports or network. A device that may change everything still may not.
        let local = [
            "reloadContexts",
            "kubeconfigFiles",
            "inspectKubeconfig",
            "addContexts",
            "removeContext",
            "unlock",
            "lock",
            "setContextSettings",
            "setDiffSettings",
            "setHistorySettings",
            "setConnectionSettings",
            "setTerminalSettings",
            "setLabelTemplates",
            "setColumnSettings",
            "setAgentSettings",
            "setExplainSettings",
            "setSavedSearches",
            "explainClis",
            "fetchManifest",
            "helmChartValues",
            "runPlugin",
            "localClusters",
            "portForwards",
            "startPortForward",
            "startFavoriteForwards",
            "stopPortForward",
            "portsInUse",
            "benchmarks",
            "startBenchmark",
            "stopBenchmark",
            "removeBenchmark",
        ];
        let rights = device(DeviceAccess::ChangeProduction, DeviceContexts::All).rights;
        for name in local {
            assert_eq!(call(name).effect(), Effect::UsesComputer, "{name}");
            let refused = rights.admit(call(name)).unwrap_err();
            assert_eq!(refused.to_string(), ONLY_HERE, "{name}");
        }
        // Every call a setter of settings, so a new one cannot slip into the reads.
        for call in Call::ALL {
            if call.name().starts_with("set") && call.name().ends_with("Settings") {
                assert_eq!(call.effect(), Effect::UsesComputer, "{}", call.name());
            }
        }
    }

    #[test]
    fn a_device_that_may_only_look_changes_nothing() {
        let look = device(DeviceAccess::Look, DeviceContexts::All).rights;
        let change = device(DeviceAccess::Change, DeviceContexts::All).rights;
        let mut changes = 0;
        for &call in Call::ALL {
            match call.effect() {
                Effect::ChangesCluster => {
                    changes += 1;
                    let refused = look.admit(call).unwrap_err();
                    assert!(
                        matches!(refused, Error::ReadOnly(ref why) if why == LOOK_ONLY),
                        "{}",
                        call.name()
                    );
                    change.admit(call).unwrap();
                }
                Effect::Reads => {
                    look.admit(call).unwrap();
                    change.admit(call).unwrap();
                }
                Effect::UsesComputer => {}
            }
        }
        for name in [
            "patchObject",
            "deleteObject",
            "apply",
            "drain",
            "helmChange",
            "debug",
            "scale",
        ] {
            assert_eq!(call(name).effect(), Effect::ChangesCluster, "{name}");
        }
        assert!(changes >= 20, "{changes}");
    }

    #[tokio::test]
    async fn a_refused_call_does_nothing() {
        let computer = computer();
        let phone = computer.for_device(device(DeviceAccess::ChangeProduction, DeviceContexts::All));
        let search =
            json!({ "call": "setSavedSearches", "searches": [{ "name": "a", "query": "kind:pod" }] });
        let refused = phone.call(request(search)).await.unwrap_err();
        assert_eq!(refused.to_string(), ONLY_HERE);
        assert!(computer.settings().searches.is_empty());

        let phone = computer.for_device(device(DeviceAccess::Look, DeviceContexts::All));
        let requests = connect(&phone, "dev").await;
        let patch =
            json!({ "call": "patchObject", "target": config_map("web"), "patch": { "data": { "a": "b" } } });
        let refused = phone.call(request(patch)).await.unwrap_err();
        assert!(refused.to_string().contains(LOOK_ONLY), "{refused}");
        assert!(requests.locked().is_empty(), "{:?}", requests.locked());
        // The guard says so too, for the routes outside the call table.
        let guard = phone.guard().await;
        assert!(guard.read_only && !guard.can_unlock, "{guard:?}");
        assert!(phone.patch(&config_map("web"), json!({})).await.is_err());
        assert!(requests.locked().is_empty());
    }

    #[tokio::test]
    async fn production_stays_off_limits_unless_allowed() {
        let computer = computer();
        let production = ContextSettings {
            production: true,
            ..Default::default()
        };
        computer.set_context_settings("prod", production).unwrap();
        let shop = ContextSettings {
            production_namespaces: vec!["shop".into()],
            ..Default::default()
        };
        computer.set_context_settings("dev", shop).unwrap();

        let phone = computer.for_device(device(DeviceAccess::Change, DeviceContexts::All));
        let guard = phone.guard_for(Some("prod")).await;
        assert_eq!(guard.reason.as_deref(), Some(NO_PRODUCTION_CONTEXT));
        assert!(guard.read_only && !guard.can_unlock);

        let requests = connect(&phone, "dev").await;
        let refused = phone.patch(&config_map("shop"), json!({})).await.unwrap_err();
        assert!(refused.to_string().contains(NO_PRODUCTION_NAMESPACE), "{refused}");
        assert!(requests.locked().is_empty(), "{:?}", requests.locked());
        phone.patch(&config_map("web"), json!({})).await.unwrap();

        let trusted = computer.for_device(device(DeviceAccess::ChangeProduction, DeviceContexts::All));
        assert!(!trusted.guard_for(Some("prod")).await.read_only);
        let requests = connect(&trusted, "dev").await;
        trusted.patch(&config_map("shop"), json!({})).await.unwrap();
        assert!(
            requests
                .locked()
                .iter()
                .any(|r| r.uri.contains("/namespaces/shop/"))
        );
    }

    #[tokio::test]
    async fn a_device_never_unlocks_a_locked_context() {
        let computer = computer();
        let locked = ContextSettings {
            locked: true,
            ..Default::default()
        };
        computer.set_context_settings("dev", locked).unwrap();
        let phone = computer.for_device(device(DeviceAccess::ChangeProduction, DeviceContexts::All));
        connect(&phone, "dev").await;
        let guard = phone.guard().await;
        assert_eq!(guard.reason.as_deref(), Some(LOCKED));
        assert!(guard.read_only && !guard.can_unlock);
        let refused = phone
            .call(request(json!({ "call": "unlock" })))
            .await
            .unwrap_err();
        assert_eq!(refused.to_string(), ONLY_HERE);
        // Unlocking it at the computer does not unlock it for the device.
        connect(&computer, "dev").await;
        computer.unlock().await.unwrap();
        assert!(phone.guard().await.read_only);
    }

    #[tokio::test]
    async fn other_contexts_do_not_exist_for_a_device() {
        let computer = computer();
        computer
            .set_context_settings("prod", ContextSettings::default())
            .unwrap();
        computer
            .set_context_settings(
                "dev",
                ContextSettings {
                    namespace: "web".into(),
                    ..Default::default()
                },
            )
            .unwrap();
        let phone = computer.for_device(device(DeviceAccess::ChangeProduction, only(&["dev"])));
        let names: Vec<String> = phone
            .contexts()
            .await
            .unwrap()
            .contexts
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(names, ["dev"]);
        assert_eq!(computer.contexts().await.unwrap().contexts.len(), 2);
        assert_eq!(
            phone.shown_settings().contexts.keys().collect::<Vec<_>>(),
            ["dev"]
        );

        let unknown = |result: Result<_>| matches!(result, Err(Error::UnknownContext(ref c)) if c == "prod");
        assert!(unknown(phone.switch_context("prod").await.map(|_| ())));
        assert!(unknown(phone.fleet_cluster("prod").await.map(|_| ())));
        let history = crate::HistoryQuery {
            context: Some("prod".into()),
            ..Default::default()
        };
        assert!(unknown(phone.history(&history).await.map(|_| ())));
        connect(&phone, "dev").await;
        let mut elsewhere = config_map("web");
        elsewhere.context = Some("prod".into());
        assert!(unknown(phone.get_elsewhere(&elsewhere).await.map(|_| ())));
        let search: crate::SearchRequest =
            serde_json::from_value(json!({ "text": "web", "contexts": ["prod"] })).unwrap();
        let found = phone.search(&search).await.unwrap();
        assert!(found.hits.is_empty());
        assert!(
            found.problems.iter().all(|p| p.context == "prod"),
            "{:?}",
            found.problems
        );
        assert!(!found.problems.is_empty());
        assert!(phone.guard_for(Some("prod")).await.read_only);

        // Changes recorded in the other context are not there for the device.
        let store = computer.history_store().unwrap();
        let entry = NewEntry {
            at: 1,
            resource: configmaps(),
            kind: "ConfigMap".into(),
            namespace: Some("web".into()),
            name: "settings".into(),
            uid: "u1".into(),
            change: ChangeKind::Created,
            summary: String::new(),
            unwatched: false,
            before: None,
            after: None,
        };
        let in_prod = store.record("prod", &entry).unwrap();
        let in_dev = store.record("dev", &entry).unwrap();
        assert!(matches!(phone.history_detail(in_prod), Err(Error::NotFound(_))));
        assert_eq!(phone.history_detail(in_dev).unwrap().entry.context, "dev");
        assert_eq!(computer.history_detail(in_prod).unwrap().entry.context, "prod");
    }

    #[tokio::test]
    async fn a_device_runs_nothing_on_this_computer() {
        let computer = computer();
        computer.allow_local_terminal();
        let phone = computer.for_device(device(DeviceAccess::ChangeProduction, DeviceContexts::All));
        let refused = phone.add_contexts("apiVersion: v1", &[]).await.unwrap_err();
        assert_eq!(refused.to_string(), ONLY_HERE);
        let refused = phone.add_kubeconfig_files(&["/etc/x".into()]).await.unwrap_err();
        assert_eq!(refused.to_string(), ONLY_HERE);
        let run: crate::PluginRun = serde_json::from_value(json!({ "plugin": "anything" })).unwrap();
        assert_eq!(phone.run_plugin(&run).await.unwrap_err().to_string(), ONLY_HERE);
        assert!(phone.k9s_config().await.plugins.is_empty());
        let info = phone.local_terminal_info().await;
        assert!(!info.enabled && !info.allowed);
        assert_eq!(info.reason.as_deref(), Some(NO_LOCAL_TERMINAL));
        assert_eq!(phone.explain_clis().await.reason.as_deref(), Some(NO_EXPLAIN_CLI));

        // A chart named by the device could be a folder here or an address in this network.
        connect(&phone, "dev").await;
        for chart in [
            "/home/someone/secrets",
            "oci://192.168.1.10/charts/x",
            "file:///etc",
        ] {
            let change = HelmChange {
                namespace: "web".into(),
                name: "web".into(),
                chart: Some(HelmChartRef {
                    chart: chart.into(),
                    repo: None,
                    version: None,
                }),
                values: String::new(),
                install: false,
                create_namespace: false,
                dry_run: true,
            };
            let refused = phone.helm_change(&change).await.unwrap_err();
            assert_eq!(refused.to_string(), NO_NEW_CHART, "{chart}");
        }
    }

    #[tokio::test]
    async fn a_device_of_a_read_only_kubri_is_read_only() {
        let computer = computer();
        computer.set_read_only();
        let phone = computer.for_device(device(DeviceAccess::ChangeProduction, DeviceContexts::All));
        let guard = phone.guard_for(Some("dev")).await;
        assert!(guard.read_only && guard.fixed, "{guard:?}");
    }

    #[tokio::test]
    async fn people_on_a_shared_server_are_not_devices() {
        let computer = computer();
        let person = computer.for_person(team::ActAs::Impersonate(team::Person {
            name: "alice".into(),
            groups: Vec::new(),
        }));
        assert!(person.device().is_none());
        person.admit(call("patchObject")).unwrap();
        // A person keeps the team's own reasons.
        let refused = person.add_contexts("apiVersion: v1", &[]).await.unwrap_err();
        assert!(refused.to_string().contains("shared by a team"), "{refused}");
        let phone = computer.for_device(device(DeviceAccess::Look, DeviceContexts::All));
        assert!(phone.person().is_none());
        assert_eq!(phone.device().map(|d| d.name.as_str()), Some("phone"));
    }

    #[test]
    fn rights_are_read_strictly() {
        let rights: DeviceRights = serde_json::from_value(
            json!({ "access": "change", "contexts": { "kind": "only", "names": ["dev"] } }),
        )
        .unwrap();
        assert_eq!(rights.access, DeviceAccess::Change);
        assert!(rights.contexts.allows("dev") && !rights.contexts.allows("prod"));
        // A missing or unknown right is an error, never more access.
        assert!(serde_json::from_value::<DeviceRights>(json!({ "access": "change" })).is_err());
        assert!(
            serde_json::from_value::<DeviceRights>(json!({ "access": "all", "contexts": { "kind": "all" } }))
                .is_err()
        );
        assert!(
            serde_json::from_value::<DeviceRights>(
                json!({ "access": "look", "contexts": { "kind": "only" } })
            )
            .is_err()
        );
        assert_eq!(DeviceRights::default().access, DeviceAccess::Look);
    }
}
