//! Remote access: another device, such as a phone, using the Kubri on this computer. Each
//! device has rights the user gave it when approving it at this computer: whether it may only
//! look or also change, whether production stays off limits, and which contexts it sees.
//!
//! A remote device acts with this computer's credentials, so every call is classified by
//! [`Call::effect`], and a device never makes a call that reads or changes this computer
//! itself: its files, settings, programs or network. The rules hold in the core, whatever app
//! or server passes the device's requests on.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Call, Error, Kubri, Result, team};

/// Why a remote device may not make a call that uses this computer itself.
pub(crate) const ONLY_HERE: &str = "this works only at the computer Kubri runs on, not from a remote device";
/// Why a device that may only look cannot change anything.
pub(crate) const LOOK_ONLY: &str = "this device may only look at the clusters";
/// Why a device that may change cannot change a context marked as production.
pub(crate) const NO_PRODUCTION_CONTEXT: &str = "this device never changes a production context";
/// Why a device that may change cannot change a production namespace of any context.
pub(crate) const NO_PRODUCTION_NAMESPACE: &str = "this device never changes a production namespace";
/// Why a device cannot change a context the user locked at this computer.
pub(crate) const LOCKED: &str = "this context is locked; a remote device cannot unlock it";
/// Why a Kubri that keeps out of production namespaces opens no shell on a node.
pub(crate) const NO_NODE_SHELL: &str =
    "a shell on a node reaches every namespace on it, and this context has production namespaces";
/// A chart named by the device could be a folder on this computer or an address in its network.
pub(crate) const NO_NEW_CHART: &str =
    "from a remote device, a release can only be upgraded with the chart it already runs";
/// Why a device cannot upgrade a release whose subcharts this computer would fetch.
pub(crate) const NO_SUBCHARTS: &str = "the chart of this release has subcharts that this computer would fetch again; upgrade it at the computer";
/// Shown instead of the local terminal on a remote device.
pub(crate) const NO_LOCAL_TERMINAL: &str =
    "A remote device has no local terminal: it would be a shell on the computer Kubri runs on.";
/// Shown instead of Claude Code, Codex and Antigravity as providers on a remote device.
pub(crate) const NO_EXPLAIN_CLI: &str = "A remote device cannot use Claude Code, Codex or Antigravity: they would run on the computer Kubri runs on.";

/// Why a device does not write a Secret that holds values it was not shown.
pub(crate) const HIDDEN_VALUES: &str =
    "this Secret holds values that are hidden on this device; show them first, then change it";

/// How long a device sees the values of Secrets once the user confirmed it there.
pub const SECRETS_SHOWN_FOR: Duration = Duration::from_secs(5 * 60);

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
            | SetExperimentalSettings
            | SetLabelTemplates
            | SetColumnSettings
            | SetAgentSettings
            | SetExplainSettings
            | SetSavedSearches
            | CopyFavoriteForwards => Effect::UsesComputer,
            // Programs, ports and the network of this computer.
            ExplainClis | FetchManifest | HelmChartValues | RunPlugin | LocalClusters => Effect::UsesComputer,
            // Runs helm here to find charts, which a device cannot install anyway.
            HelmSearch => Effect::UsesComputer,
            PortForwards
            | StartPortForward
            | StartFavoriteForwards
            | StopPortForward
            | ReconnectPortForward
            | PortsInUse => Effect::UsesComputer,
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
            | Charts | UsageHistory | Dashboards | GrafanaLogs | GrafanaNamespaceLogs | IntegrationUrl
            | LokiLogs | HelmReleases | HelmRelease | HelmHistory | HelmVersion | LatestRelease
            | K9sConfig | K9sSkin | LocalTerminalInfo => Effect::Reads,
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
    /// Look and change, but never a production context or namespace. This keeps production
    /// safe from a slip, not from someone set on misusing the device: objects outside
    /// namespaces, such as a ClusterRoleBinding, reach every namespace.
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
        self.allows(call.effect())
    }

    /// Refuses what has `effect` when the device may not do it, such as opening a shell.
    pub fn allows(&self, effect: Effect) -> Result<()> {
        match (effect, self.access) {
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
    /// A device using the Kubri on this computer from elsewhere, and until when it sees the
    /// values of Secrets, in Unix milliseconds.
    Device(Device, Arc<AtomicU64>),
}

impl Kubri {
    /// A Kubri for a remote device. It shares this Kubri's kubeconfig, settings and change
    /// history, is read-only when this one is, and refuses what the device may not do. It
    /// has a connection of its own, so the device switching contexts does not move this one.
    /// A device's rights are fixed for the Kubri made for it: make a new one when they change.
    pub fn for_device(&self, device: Device) -> Kubri {
        let mut kubri = Kubri::sharing(self.kubeconfig.clone(), self.settings.clone());
        kubri.remote = Some(Remote::Device(device, Arc::default()));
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
            Some(Remote::Device(device, _)) => Some(device),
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
            Some(Remote::Device(..)) => Err(Error::Unsupported(ONLY_HERE.into())),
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

    /// A shell on a node reaches the pods of every namespace on it, so a Kubri that never
    /// changes a production namespace opens none where the connected context marks one.
    pub(crate) async fn ensure_node_shell_allowed(&self) -> Result<()> {
        if self.production_namespace_rule().is_none() {
            return Ok(());
        }
        let Some(cluster) = self.cluster().await else {
            return Ok(());
        };
        let settings = self.settings().context(&cluster.context);
        if settings.production_namespaces.is_empty() && settings.production_labels.is_empty() {
            return Ok(());
        }
        Err(Error::ReadOnly(NO_NODE_SHELL.into()))
    }

    /// Until when this Kubri, serving a remote device, shows the values of Secrets: `None`
    /// while they are hidden, and always for a Kubri at this computer.
    pub fn secrets_shown_until(&self) -> Option<SystemTime> {
        let Some(Remote::Device(_, until)) = &self.remote else {
            return None;
        };
        let until = UNIX_EPOCH + Duration::from_millis(until.load(Ordering::Relaxed));
        (until > SystemTime::now()).then_some(until)
    }

    /// Shows this device the values of Secrets for [`SECRETS_SHOWN_FOR`], once the user
    /// confirmed it on the device. Does nothing for a Kubri that is not a device's.
    pub fn show_secrets(&self) {
        if let Some(Remote::Device(_, until)) = &self.remote {
            let shown = SystemTime::now() + SECRETS_SHOWN_FOR;
            let millis = shown.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
            until.store(u64::try_from(millis).unwrap_or(u64::MAX), Ordering::Relaxed);
        }
    }

    /// Hides the values of Secrets again, such as when the device signs out.
    pub fn hide_secrets(&self) {
        if let Some(Remote::Device(_, until)) = &self.remote {
            until.store(0, Ordering::Relaxed);
        }
    }

    /// Whether this Kubri serves a device that does not see the values of Secrets now.
    pub(crate) fn secrets_hidden(&self) -> bool {
        self.device().is_some() && self.secrets_shown_until().is_none()
    }

    /// Replaces the values of Secrets in a reply for a device that does not see them now.
    pub(crate) fn hide_secret_values(&self, reply: &mut Value) {
        if self.secrets_hidden() {
            crate::redact::secrets_within(reply);
        }
    }

    /// Refuses to write `object` for a device when it holds a value hidden from the device:
    /// written back, the mark would replace the real value.
    pub(crate) fn ensure_no_hidden_values(&self, object: &Value) -> Result<()> {
        if self.device().is_some() && crate::redact::holds_hidden_value(object) {
            return Err(Error::Unsupported(HIDDEN_VALUES.into()));
        }
        Ok(())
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
        connect_with(kubri, context, |_| {
            (200, r#"{"kind":"Status","status":"Success"}"#.into())
        })
        .await
    }

    /// Connects `kubri` to `context` on a fake API server that gives these answers.
    async fn connect_with(
        kubri: &Kubri,
        context: &str,
        answer: impl Fn(&testing::Recorded) -> (u16, String) + Send + Sync + 'static,
    ) -> Arc<std::sync::Mutex<Vec<testing::Recorded>>> {
        let (client, requests) = testing::client(answer);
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
        let secrets = ResourceInfo {
            reference: ResourceRef {
                plural: "secrets".into(),
                ..configmaps.reference.clone()
            },
            kind: "Secret".into(),
            singular: "secret".into(),
            ..configmaps.clone()
        };
        *kubri.session.write().await = Some(Arc::new(Session::new(info, client, vec![configmaps, secrets])));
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
            "copyFavoriteForwards",
            "explainClis",
            "fetchManifest",
            "helmChartValues",
            "helmSearch",
            "runPlugin",
            "localClusters",
            "portForwards",
            "startPortForward",
            "startFavoriteForwards",
            "stopPortForward",
            "reconnectPortForward",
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
        // Every setter of settings uses this computer, so a new one cannot slip into the reads.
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
        let refused = phone
            .add_contexts("apiVersion: v1", &[], &Default::default())
            .await
            .unwrap_err();
        assert_eq!(refused.to_string(), ONLY_HERE);
        let refused = phone.add_kubeconfig_files(&["/etc/x".into()]).await.unwrap_err();
        assert_eq!(refused.to_string(), ONLY_HERE);
        assert_eq!(phone.kubeconfig_files().unwrap_err().to_string(), ONLY_HERE);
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

    /// A Kubernetes API server on a local port, for code that connects by itself. It knows
    /// ConfigMaps, says yes to every access check, finds no object and takes every change.
    /// Each request line is kept.
    async fn api_server() -> (String, Arc<std::sync::Mutex<Vec<String>>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let lines = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = lines.clone();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut request = Vec::new();
                let mut buf = [0u8; 4096];
                // Up to the end of the headers, then the body they announce.
                let (head, body) = loop {
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    request.extend_from_slice(&buf[..n]);
                    if let Some(end) = request.windows(4).position(|w| w == b"\r\n\r\n") {
                        break (String::from_utf8_lossy(&request[..end]).into_owned(), end + 4);
                    }
                    if n == 0 {
                        break (String::from_utf8_lossy(&request).into_owned(), request.len());
                    }
                };
                let length: usize = head
                    .lines()
                    .find_map(|l| {
                        l.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .map(|v| v.trim().to_owned())
                    })
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                while request.len() < body + length {
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    request.extend_from_slice(&buf[..n]);
                }
                let line = head.lines().next().unwrap_or_default().to_owned();
                let (status, answer) = api_answer(&line);
                seen.lock().unwrap().push(line);
                let reply = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                    answer.len()
                );
                let _ = socket.write_all(reply.as_bytes()).await;
            }
        });
        (url, lines)
    }

    fn api_answer(line: &str) -> (u16, String) {
        let mut parts = line.split(' ');
        let method = parts.next().unwrap_or_default();
        let path = parts
            .next()
            .unwrap_or_default()
            .split('?')
            .next()
            .unwrap_or_default();
        let answer = match (method, path) {
            ("GET", "/version") => json!({
                "major": "1", "minor": "36", "gitVersion": "v1.36.0", "gitCommit": "", "gitTreeState": "",
                "buildDate": "", "goVersion": "", "compiler": "", "platform": ""
            }),
            ("GET", "/api") => {
                json!({ "kind": "APIVersions", "versions": ["v1"], "serverAddressByClientCIDRs": [] })
            }
            ("GET", "/apis") => json!({ "kind": "APIGroupList", "apiVersion": "v1", "groups": [] }),
            ("GET", "/api/v1") => json!({ "kind": "APIResourceList", "groupVersion": "v1", "resources": [
                { "name": "configmaps", "singularName": "configmap", "namespaced": true, "kind": "ConfigMap",
                  "verbs": ["create", "get", "list", "patch"] }
            ]}),
            ("POST", "/apis/authorization.k8s.io/v1/selfsubjectaccessreviews") => json!({
                "apiVersion": "authorization.k8s.io/v1", "kind": "SelfSubjectAccessReview",
                "metadata": {}, "spec": {}, "status": { "allowed": true }
            }),
            ("PATCH", path) => {
                let name = path.rsplit('/').next().unwrap_or_default();
                json!({ "apiVersion": "v1", "kind": "ConfigMap", "metadata": { "name": name, "uid": "u" } })
            }
            _ => return (404, testing::status(404, "not found")),
        };
        (200, answer.to_string())
    }

    #[tokio::test]
    async fn production_namespaces_of_another_context_stay_off_limits() {
        let (url, lines) = api_server().await;
        let kubeconfig = Kubeconfig::from_yaml(&format!(
            r#"
clusters: [{{name: c, cluster: {{server: "https://192.0.2.1:6443"}}}}, {{name: staging, cluster: {{server: "{url}"}}}}]
users: [{{name: u, user: {{token: t}}}}]
contexts: [{{name: dev, context: {{cluster: c, user: u}}}}, {{name: staging, context: {{cluster: staging, user: u}}}}]
"#
        ))
        .unwrap();
        let computer = Kubri::from_kubeconfig(kubeconfig);
        let shop = ContextSettings {
            production_namespaces: vec!["shop".into()],
            ..Default::default()
        };
        computer.set_context_settings("staging", shop).unwrap();
        let phone = computer.for_device(device(DeviceAccess::Change, DeviceContexts::All));
        connect(&phone, "dev").await;
        let config_map = |namespace: &str| json!({ "apiVersion": "v1", "kind": "ConfigMap", "metadata": { "name": "settings", "namespace": namespace } });
        let apply: crate::ApplyRequest = serde_json::from_value(json!({
            "objects": [config_map("shop"), config_map("web")],
            "into": "staging",
        }))
        .unwrap();
        let items = phone.apply(apply).await.unwrap();
        assert_eq!(
            items[0].message.as_deref(),
            Some(NO_PRODUCTION_NAMESPACE),
            "{items:?}"
        );
        assert_eq!(items[1].message, None, "{items:?}");
        let lines = lines.lock().unwrap().clone();
        assert!(
            lines.iter().all(|l| !l.contains("/namespaces/shop/")),
            "{lines:?}"
        );
        assert!(
            lines
                .iter()
                .any(|l| l.starts_with("PATCH /api/v1/namespaces/web/configmaps/settings")),
            "{lines:?}"
        );

        // A context the device may not see is not there, whatever its settings say.
        let hidden = ContextSettings {
            read_only: true,
            ..Default::default()
        };
        computer.set_context_settings("staging", hidden).unwrap();
        let phone = computer.for_device(device(DeviceAccess::Change, only(&["dev"])));
        connect(&phone, "dev").await;
        let apply: crate::ApplyRequest =
            serde_json::from_value(json!({ "objects": [config_map("web")], "into": "staging" })).unwrap();
        let refused = phone.apply(apply).await.unwrap_err();
        assert!(
            matches!(refused, Error::UnknownContext(ref c) if c == "staging"),
            "{refused}"
        );
    }

    /// A fake API server with a finished pod in `namespace` on the node `node-1`.
    fn pod_on_node(namespace: &'static str) -> impl Fn(&testing::Recorded) -> (u16, String) + Send + Sync {
        move |r| {
            if r.method == "GET" && r.uri.starts_with("/api/v1/pods?") {
                let pod = json!({ "metadata": { "name": "job-1", "namespace": namespace },
                                  "spec": { "nodeName": "node-1", "containers": [] },
                                  "status": { "phase": "Succeeded" } });
                let list = json!({ "apiVersion": "v1", "kind": "PodList", "metadata": {}, "items": [pod] });
                return (200, list.to_string());
            }
            if r.method == "PATCH" && r.uri.starts_with("/api/v1/nodes/node-1") {
                return (
                    200,
                    json!({ "apiVersion": "v1", "kind": "Node", "metadata": { "name": "node-1" } })
                        .to_string(),
                );
            }
            (200, r#"{"kind":"Status","status":"Success"}"#.into())
        }
    }

    #[tokio::test]
    async fn nodes_with_production_pods_stay_as_they_are() {
        let computer = computer();
        let shop = ContextSettings {
            production_namespaces: vec!["shop".into()],
            ..Default::default()
        };
        computer.set_context_settings("dev", shop).unwrap();
        let phone = computer.for_device(device(DeviceAccess::Change, DeviceContexts::All));
        let requests = connect_with(&phone, "dev", pod_on_node("shop")).await;
        let refused = phone
            .drain("node-1", crate::DrainOptions::default())
            .await
            .unwrap_err();
        assert!(refused.to_string().contains(NO_PRODUCTION_NAMESPACE), "{refused}");
        // Only the pods were read: the node is not cordoned, nothing is evicted.
        assert!(
            requests.locked().iter().all(|r| r.method == "GET"),
            "{:?}",
            requests.locked()
        );

        // A shell on the node would reach those pods as well.
        let node: crate::DebugRequest =
            serde_json::from_value(json!({ "kind": "node", "node": "node-1" })).unwrap();
        let refused = phone.debug(node.clone()).await.unwrap_err();
        assert!(refused.to_string().contains(NO_NODE_SHELL), "{refused}");
        assert!(
            requests.locked().iter().all(|r| r.method == "GET"),
            "{:?}",
            requests.locked()
        );

        // A device that may change production may do both.
        let trusted = computer.for_device(device(DeviceAccess::ChangeProduction, DeviceContexts::All));
        let requests = connect_with(&trusted, "dev", pod_on_node("shop")).await;
        trusted
            .drain("node-1", crate::DrainOptions::default())
            .await
            .unwrap();
        assert!(
            requests
                .locked()
                .iter()
                .any(|r| r.method == "PATCH" && r.uri.starts_with("/api/v1/nodes/node-1"))
        );
        let other = trusted.debug(node).await.map(|_| ()).unwrap_err();
        assert!(!other.to_string().contains(NO_NODE_SHELL), "{other}");
    }

    #[tokio::test]
    async fn a_device_has_no_subcharts_fetched_from_addresses_in_the_cluster() {
        use base64::Engine;
        use std::io::Write;
        // Anyone who can write the release's record chooses where its subcharts come from.
        let record = json!({
            "name": "web", "namespace": "web", "version": 1,
            "info": { "status": "deployed" },
            "chart": { "metadata": { "name": "web", "version": "1.0.0", "dependencies": [
                { "name": "db", "version": "1.0.0", "repository": "oci://192.168.1.10/charts" }
            ]}, "templates": [] },
            "manifest": ""
        });
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(record.to_string().as_bytes()).unwrap();
        let helm = base64::engine::general_purpose::STANDARD.encode(gz.finish().unwrap());
        let data = base64::engine::general_purpose::STANDARD.encode(helm);
        let computer = computer();
        let phone = computer.for_device(device(DeviceAccess::ChangeProduction, DeviceContexts::All));
        connect_with(&phone, "dev", move |r| {
            let path = r.uri.split('?').next().unwrap_or_default();
            let answer = match path {
                "/api/v1/namespaces/web/secrets" => json!({
                    "apiVersion": "meta.k8s.io/v1", "kind": "PartialObjectMetadataList", "metadata": {},
                    "items": [{ "apiVersion": "meta.k8s.io/v1", "kind": "PartialObjectMetadata", "metadata": {
                        "name": "sh.helm.release.v1.web.v1", "namespace": "web",
                        "labels": { "owner": "helm", "name": "web", "version": "1", "status": "deployed" }
                    }}]
                }),
                "/api/v1/namespaces/web/secrets/sh.helm.release.v1.web.v1" => json!({
                    "apiVersion": "v1", "kind": "Secret", "type": "helm.sh/release.v1",
                    "metadata": { "name": "sh.helm.release.v1.web.v1", "namespace": "web" },
                    "data": { "release": data }
                }),
                _ => return (404, testing::status(404, "not found")),
            };
            (200, answer.to_string())
        })
        .await;
        let change = HelmChange {
            namespace: "web".into(),
            name: "web".into(),
            chart: None,
            values: String::new(),
            install: false,
            create_namespace: false,
            dry_run: true,
        };
        let refused = phone.helm_change(&change).await.unwrap_err();
        assert_eq!(refused.to_string(), NO_SUBCHARTS);
    }

    #[tokio::test]
    async fn a_device_reads_no_secret_values_by_path_or_by_guessing() {
        let list = json!({ "apiVersion": "v1", "kind": "SecretList", "metadata": {}, "items": [
            { "metadata": { "name": "db", "namespace": "web" }, "data": { "password": "aHVudGVyMg==" } }] });
        let secrets = ResourceRef {
            group: String::new(),
            version: "v1".into(),
            plural: "secrets".into(),
        };
        let search = crate::SearchRequest {
            kinds: vec![secrets.clone()],
            namespace: Some("web".into()),
            fields: vec![crate::FieldTest {
                path: ".data.password".into(),
                op: "~".into(),
                value: "^aHVu".into(),
            }],
            ..Default::default()
        };
        let scope = crate::TableScope {
            paths: Some(".data.password".into()),
            ..Default::default()
        };
        let computer = computer();
        let phone = computer.for_device(device(DeviceAccess::ChangeProduction, DeviceContexts::All));
        for (kubri, sees) in [(&computer, true), (&phone, false)] {
            let answer = list.clone();
            let requests = connect_with(kubri, "dev", move |_| (200, answer.to_string())).await;
            let found = kubri.search(&search).await.unwrap();
            assert_eq!(found.hits.len(), usize::from(sees), "{found:?}");
            let table = kubri
                .watch_table(&secrets, Some("web"), scope.clone())
                .await
                .unwrap();
            let _ = tokio::time::timeout(
                std::time::Duration::from_secs(2),
                futures::StreamExt::next(&mut Box::pin(table)),
            )
            .await;
            let whole = requests
                .locked()
                .iter()
                .any(|r| r.uri.contains("includeObject=Object"));
            assert_eq!(whole, sees, "{:?}", requests.locked());
        }
        // Once the device confirmed showing them, it may as well search them.
        phone.show_secrets();
        assert_eq!(phone.search(&search).await.unwrap().hits.len(), 1);
    }

    #[tokio::test]
    async fn a_device_sees_secret_values_only_once_shown() {
        let secret = json!({ "apiVersion": "v1", "kind": "Secret",
            "metadata": { "name": "db", "namespace": "web" }, "data": { "password": "aHVudGVyMg==" } });
        let answer = secret.clone();
        let computer = computer();
        let phone = computer.for_device(device(DeviceAccess::ChangeProduction, DeviceContexts::All));
        let requests = connect_with(&phone, "dev", move |_| (200, answer.to_string())).await;
        let target = ObjectRef {
            resource: ResourceRef {
                group: String::new(),
                version: "v1".into(),
                plural: "secrets".into(),
            },
            namespace: Some("web".into()),
            name: "db".into(),
            context: None,
        };
        let get = || request(json!({ "call": "getObject", "target": target }));
        let hidden = phone.call(get()).await.unwrap();
        assert_eq!(hidden["data"]["password"], "<hidden, 7 bytes>");
        assert_eq!(phone.secrets_shown_until(), None);

        // Written back, the marks would replace the values.
        let refused = phone.replace(&target, hidden.clone()).await.unwrap_err();
        assert_eq!(refused.to_string(), HIDDEN_VALUES);
        let patch = json!({ "data": { "password": "<hidden, 7 bytes>" } });
        assert!(phone.patch(&target, patch).await.is_err());
        let apply: crate::ApplyRequest = serde_json::from_value(json!({ "objects": [hidden] })).unwrap();
        assert!(phone.apply(apply).await.is_err());
        assert!(
            requests.locked().iter().all(|r| r.method == "GET"),
            "{:?}",
            requests.locked()
        );

        phone.show_secrets();
        assert!(phone.secrets_shown_until().is_some());
        assert_eq!(phone.call(get()).await.unwrap(), secret);
        phone.hide_secrets();
        assert_eq!(
            phone.call(get()).await.unwrap()["data"]["password"],
            "<hidden, 7 bytes>"
        );

        // At the computer, nothing is hidden and showing does nothing.
        connect_with(&computer, "dev", move |_| (200, secret.to_string())).await;
        computer.show_secrets();
        assert_eq!(computer.secrets_shown_until(), None);
        let value = computer.call(get()).await.unwrap();
        assert_eq!(value["data"]["password"], "aHVudGVyMg==");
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
        let refused = person
            .add_contexts("apiVersion: v1", &[], &Default::default())
            .await
            .unwrap_err();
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
