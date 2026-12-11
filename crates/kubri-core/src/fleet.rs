//! The fleet home page: every context at once, how to reach it and how healthy it is.

use crate::Locked;
use std::fmt::Debug;
use std::time::{Duration, Instant};

use k8s_openapi::NamespaceResourceScope;
use k8s_openapi::api::apps::v1::{DaemonSet, Deployment, StatefulSet};
use k8s_openapi::api::core::v1::{Node, Pod};
use kube::{Api, Client};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::health;
use crate::pulse::{KindPulse, allocatable, counted_pod, reserved, summarize};
use crate::{Error, Kubri, Result, client_config, limited_namespaces};

/// How long one context may take before the page calls it unreachable.
const FLEET_TIMEOUT: Duration = Duration::from_secs(10);
/// How long the page keeps using a client it made for a context. The page checks every
/// minute; signing in each time would run a context's exec plugin, like `aws`, each time too.
const KEEP_CLIENT_FOR: Duration = Duration::from_secs(15 * 60);

/// A client the page made for a context, the API server it talks to, and when it was made.
#[derive(Clone)]
pub(crate) struct Kept {
    made: Instant,
    server: String,
    client: Client,
}

/// Why the page could not check a context, so it can say what helps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum FleetProblem {
    /// The cluster turned the credentials down, or getting them failed, as with an expired
    /// token or a sign-in command that did not work: signing in again helps.
    SignIn,
    /// The API server did not answer in time, as when a VPN is off.
    TimedOut,
    /// The API server could not be reached.
    Unreachable,
    /// The kubeconfig's settings for the context cannot be used.
    Kubeconfig,
}

/// What kind of problem `err` is.
fn problem_of(err: &Error) -> FleetProblem {
    match err {
        Error::Timeout => FleetProblem::TimedOut,
        Error::InvalidKubeconfig(_) | Error::Kubeconfig(_) | Error::NoKubeconfig(_) => {
            FleetProblem::Kubeconfig
        }
        Error::Kube(err) => kube_problem(err),
        _ => FleetProblem::Unreachable,
    }
}

/// A 401 or credentials that could not be had, settings the client cannot use, or what the
/// layers of the client say the trouble was.
fn kube_problem(err: &kube::Error) -> FleetProblem {
    match err {
        kube::Error::Api(status) if status.code == 401 => FleetProblem::SignIn,
        kube::Error::Auth(_) => FleetProblem::SignIn,
        kube::Error::InferConfig(_)
        | kube::Error::InferKubeconfig(_)
        | kube::Error::ProxyProtocolUnsupported { .. }
        | kube::Error::ProxyProtocolDisabled { .. } => FleetProblem::Kubeconfig,
        other => cause_problem(other),
    }
}

/// Credentials of an exec plugin fail on the way to the cluster, and a connection that times
/// out does so below the client, each wrapped in the client's other layers.
fn cause_problem(err: &kube::Error) -> FleetProblem {
    let mut source = std::error::Error::source(err);
    while let Some(cause) = source {
        if cause.is::<kube::client::AuthError>() {
            return FleetProblem::SignIn;
        }
        if cause
            .downcast_ref::<std::io::Error>()
            .is_some_and(|io| io.kind() == std::io::ErrorKind::TimedOut)
        {
            return FleetProblem::TimedOut;
        }
        source = cause.source();
    }
    FleetProblem::Unreachable
}

/// One context on the fleet page.
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FleetCluster {
    pub context: String,
    pub server: Option<String>,
    /// The API server's version; `None` when it could not be reached.
    pub version: Option<String>,
    /// Why it could not be reached.
    pub error: Option<String>,
    /// What kind of problem `error` is, when the API server did not answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub problem: Option<FleetProblem>,
    /// How long the API server took to say its version.
    pub millis: u64,
    /// Nodes, pods, Deployments, StatefulSets and DaemonSets, healthy or not.
    pub kinds: Vec<KindPulse>,
    /// CPU reserved by pods a node has taken, and allocatable, in millicores.
    pub cpu: Option<(f64, f64)>,
    /// Memory reserved by pods a node has taken, and allocatable, in bytes.
    pub memory: Option<(f64, f64)>,
    /// The namespaces pods and workloads were counted in, from the context's settings; empty
    /// for the whole cluster.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub namespaces: Vec<String>,
    /// Pods could not be listed across the cluster because RBAC does not allow it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub forbidden: bool,
}

/// A list, and whether RBAC refused it.
type Listed<K> = (Result<Vec<K>, String>, bool);

async fn fetch<K>(api: Api<K>) -> Listed<K>
where
    K: kube::Resource + Clone + DeserializeOwned + Debug,
{
    match crate::typed::list(api).await {
        Ok(items) => (Ok(items), false),
        Err(err) => {
            let denied = err.api_status() == Some(403);
            (Err(err.to_string()), denied)
        }
    }
}

/// The objects of a kind in `namespaces`, or in the whole cluster for `None`. One namespace
/// that cannot be listed makes the count unknown rather than too low.
async fn list_in<K>(client: &Client, namespaces: Option<&[String]>) -> Listed<K>
where
    K: kube::Resource<Scope = NamespaceResourceScope, DynamicType = ()> + Clone + DeserializeOwned + Debug,
{
    let Some(namespaces) = namespaces else {
        return fetch(Api::<K>::all(client.clone())).await;
    };
    let lists = futures::future::join_all(
        namespaces
            .iter()
            .map(|ns| fetch(Api::<K>::namespaced(client.clone(), ns))),
    )
    .await;
    let mut items = Vec::new();
    for (list, denied) in lists {
        match list {
            Ok(mut found) => items.append(&mut found),
            Err(err) => return (Err(err), denied),
        }
    }
    (Ok(items), false)
}

/// Nodes, and pods and workloads of the whole cluster or of `namespaces`.
async fn gather(client: Client, namespaces: Option<&[String]>, cluster: &mut FleetCluster) {
    let ((nodes, _), (pods, pods_denied), (deployments, _), (stateful_sets, _), (daemon_sets, _)) = futures::join!(
        fetch(Api::<Node>::all(client.clone())),
        list_in::<Pod>(&client, namespaces),
        list_in::<Deployment>(&client, namespaces),
        list_in::<StatefulSet>(&client, namespaces),
        list_in::<DaemonSet>(&client, namespaces),
    );
    // What pods of a few namespaces reserve says little about how full the nodes are.
    if let (Ok(nodes), Ok(pods), None) = (&nodes, &pods, namespaces) {
        cluster.cpu = Some((reserved(pods, "cpu") * 1000.0, allocatable(nodes, "cpu") * 1000.0));
        cluster.memory = Some((reserved(pods, "memory"), allocatable(nodes, "memory")));
    }
    cluster.forbidden = pods_denied && namespaces.is_none();
    cluster.kinds = vec![
        summarize(nodes, health::node),
        summarize(pods, counted_pod),
        summarize(deployments, health::deployment),
        summarize(stateful_sets, health::stateful_set),
        summarize(daemon_sets, health::daemon_set),
    ];
}

impl Kubri {
    /// How `context` is doing, without connecting Kubri to it. Gives up after ten seconds,
    /// so one cluster that is down does not hold up the others.
    pub async fn fleet_cluster(&self, context: &str) -> Result<FleetCluster> {
        self.ensure_context_allowed(context)?;
        let kubeconfig = match &*self.kubeconfig.read().await {
            Ok(kubeconfig) => kubeconfig.clone(),
            Err(err) => return Err(Error::NoKubeconfig(err.clone())),
        };
        if !kubeconfig.contexts.iter().any(|c| c.name == context) {
            return Err(Error::UnknownContext(context.to_owned()));
        }
        let settings = self.settings().context(context);
        let mut cluster = FleetCluster {
            context: context.to_owned(),
            server: None,
            version: None,
            error: None,
            problem: None,
            millis: 0,
            kinds: Vec::new(),
            cpu: None,
            memory: None,
            namespaces: Vec::new(),
            forbidden: false,
        };
        let reached = tokio::time::timeout(FLEET_TIMEOUT, async {
            let client = self.fleet_client(&kubeconfig, context).await?;
            cluster.server = Some(client.server);
            let started = Instant::now();
            cluster.version = Some(client.client.apiserver_version().await?.git_version);
            cluster.millis = started.elapsed().as_millis() as u64;
            let namespaces = limited_namespaces(&client.client, &settings).await?;
            cluster.namespaces = namespaces.clone().unwrap_or_default();
            gather(client.client, namespaces.as_deref(), &mut cluster).await;
            Ok::<_, Error>(())
        })
        .await;
        if cluster.version.is_none() {
            // Signing in again may be what helps, as after credentials changed.
            self.fleet.locked().remove(context);
        }
        match reached {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                cluster.problem = Some(problem_of(&e));
                cluster.error = Some(e.to_string());
            }
            // Reachable but slow to list: keep what came back, and say what is missing.
            Err(_) if cluster.version.is_some() => {
                cluster.error = Some("timed out while listing nodes and pods".into());
            }
            Err(_) => {
                cluster.problem = Some(FleetProblem::TimedOut);
                cluster.error = Some(Error::Timeout.to_string());
            }
        }
        Ok(cluster)
    }

    /// The page's client for `context`: the one it made before, while it is fresh.
    async fn fleet_client(&self, kubeconfig: &kube::config::Kubeconfig, context: &str) -> Result<Kept> {
        let kept = self.fleet.locked().get(context).cloned();
        if let Some(kept) = kept.filter(|k| k.made.elapsed() < KEEP_CLIENT_FOR) {
            return Ok(kept);
        }
        let config = client_config(kubeconfig, context, self.act_as()).await?;
        let kept = Kept {
            made: Instant::now(),
            server: config.cluster_url.to_string().trim_end_matches('/').to_owned(),
            client: Client::try_from(config)?,
        };
        self.fleet.locked().insert(context.to_owned(), kept.clone());
        Ok(kept)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use std::sync::{Arc, Mutex};

    /// A Kubri whose kubeconfig has the context `far`, at an address nothing answers.
    fn kubri() -> Kubri {
        let kubeconfig = kube::config::Kubeconfig::from_yaml(
            r#"
clusters: [{name: far, cluster: {server: "https://192.0.2.1:6443"}}]
users: [{name: far, user: {token: t}}]
contexts: [{name: far, context: {cluster: far, user: far}}]
"#,
        )
        .unwrap();
        Kubri::from_kubeconfig(kubeconfig)
    }

    const VERSION: &str = r#"{"major": "1", "minor": "36", "gitVersion": "v1.36.0", "gitCommit": "", "gitTreeState": "",
        "buildDate": "", "goVersion": "", "compiler": "", "platform": ""}"#;
    const EMPTY: &str = r#"{"apiVersion": "v1", "kind": "List", "metadata": {}, "items": []}"#;

    /// Keeps a client for `far` that answers with `respond`, and returns what it was asked.
    fn keep_with<F>(kubri: &Kubri, respond: F) -> Arc<Mutex<Vec<testing::Recorded>>>
    where
        F: Fn(&testing::Recorded) -> (u16, String) + Send + Sync + 'static,
    {
        let (client, log) = testing::client(respond);
        let kept = Kept {
            made: Instant::now(),
            server: "https://far.example:6443".into(),
            client,
        };
        kubri.fleet.locked().insert("far".into(), kept);
        log
    }

    fn keep(kubri: &Kubri, status: u16) {
        keep_with(kubri, move |r| match (status, r.uri.as_str()) {
            (200, "/version") => (200, VERSION.into()),
            (200, _) => (200, EMPTY.into()),
            _ => (status, testing::status(status, "Unauthorized")),
        });
    }

    #[tokio::test]
    async fn checks_with_the_client_it_made_before() {
        let kubri = kubri();
        keep(&kubri, 200);
        let far = kubri.fleet_cluster("far").await.unwrap();
        assert_eq!(far.error, None);
        assert_eq!(far.problem, None);
        assert_eq!(far.version.as_deref(), Some("v1.36.0"));
        assert_eq!(far.server.as_deref(), Some("https://far.example:6443"));
        assert!(kubri.fleet.locked().contains_key("far"));
    }

    #[tokio::test]
    async fn signs_in_again_after_a_client_failed() {
        let kubri = kubri();
        keep(&kubri, 401);
        let far = kubri.fleet_cluster("far").await.unwrap();
        assert_eq!(far.version, None);
        assert!(far.error.is_some());
        assert_eq!(far.problem, Some(FleetProblem::SignIn));
        assert!(!kubri.fleet.locked().contains_key("far"));
    }

    #[test]
    fn tells_a_sign_in_from_an_unreachable_cluster() {
        let api = |code: u16| {
            Error::Kube(kube::Error::Api(
                kube::core::Status::failure("no", "").with_code(code).boxed(),
            ))
        };
        let exec = || kube::client::AuthError::ExecPluginFailed;
        assert_eq!(problem_of(&api(401)), FleetProblem::SignIn);
        assert_eq!(
            problem_of(&Error::Kube(kube::Error::Auth(exec()))),
            FleetProblem::SignIn
        );
        // A token from an exec plugin that runs out is fetched again on the way to the cluster.
        let refresh = kube::Error::Service(Box::new(exec()));
        assert_eq!(problem_of(&Error::Kube(refresh)), FleetProblem::SignIn);
        let refused = std::io::Error::new(std::io::ErrorKind::ConnectionRefused, "Connection refused");
        assert_eq!(
            problem_of(&Error::Kube(kube::Error::Service(Box::new(refused)))),
            FleetProblem::Unreachable
        );
        assert_eq!(problem_of(&api(503)), FleetProblem::Unreachable);
        assert_eq!(problem_of(&Error::Timeout), FleetProblem::TimedOut);
        let missing = Error::InvalidKubeconfig("exec: executable aws not found".into());
        assert_eq!(problem_of(&missing), FleetProblem::Kubeconfig);
    }

    #[test]
    fn tells_a_timeout_and_a_proxy_the_client_cannot_use() {
        let slow = std::io::Error::new(std::io::ErrorKind::TimedOut, "connection timed out");
        assert_eq!(
            problem_of(&Error::Kube(kube::Error::Service(Box::new(slow)))),
            FleetProblem::TimedOut
        );
        let proxy = kube::Error::ProxyProtocolUnsupported {
            proxy_url: Box::new("ftp://proxy:21".parse().unwrap()),
        };
        assert_eq!(problem_of(&Error::Kube(proxy)), FleetProblem::Kubeconfig);
        let disabled = kube::Error::ProxyProtocolDisabled {
            proxy_url: Box::new("socks5://proxy:1080".parse().unwrap()),
            protocol_feature: "socks5",
        };
        assert_eq!(problem_of(&Error::Kube(disabled)), FleetProblem::Kubeconfig);
    }

    #[tokio::test]
    async fn counts_only_the_namespaces_of_the_settings() {
        let kubri = kubri();
        let settings = crate::ContextSettings {
            namespaces: vec!["shop".into(), " web ".into(), String::new()],
            ..Default::default()
        };
        kubri.set_context_settings("far", settings).unwrap();
        let log = keep_with(&kubri, |r| match r.uri.split('?').next().unwrap_or_default() {
            "/version" => (200, VERSION.into()),
            "/api/v1/namespaces/shop/pods" => (200, pods(2)),
            "/api/v1/namespaces/web/pods" => (200, pods(1)),
            "/api/v1/nodes" => (200, EMPTY.into()),
            path if path.contains("/namespaces/") => (200, EMPTY.into()),
            _ => (403, testing::status(403, "forbidden")),
        });
        let far = kubri.fleet_cluster("far").await.unwrap();
        assert_eq!(far.namespaces, ["shop", "web"]);
        let pods = far.kinds.iter().find(|k| k.kind == "Pod").unwrap();
        assert_eq!((pods.total, pods.error.as_deref()), (3, None));
        assert!(far.kinds.iter().all(|k| k.error.is_none()), "{:?}", far.kinds);
        // Requests of a few namespaces' pods would make the nodes look empty.
        assert_eq!(far.cpu, None);
        assert!(!far.forbidden);
        let asked = log.locked().iter().map(|r| r.uri.clone()).collect::<Vec<_>>();
        assert!(
            !asked.iter().any(|uri| uri.starts_with("/api/v1/pods")),
            "{asked:?}"
        );
    }

    #[tokio::test]
    async fn counts_the_namespaces_a_label_selects() {
        let kubri = kubri();
        let settings = crate::ContextSettings {
            namespace_selector: "team=shop".into(),
            ..Default::default()
        };
        kubri.set_context_settings("far", settings).unwrap();
        let namespaces = serde_json::json!({ "kind": "NamespaceList", "apiVersion": "v1", "metadata": {},
            "items": [{ "metadata": { "name": "shop" } }] });
        let log = keep_with(&kubri, move |r| {
            match r.uri.split('?').next().unwrap_or_default() {
                "/version" => (200, VERSION.into()),
                "/api/v1/namespaces" => (200, namespaces.to_string()),
                "/api/v1/namespaces/shop/pods" => (200, pods(2)),
                "/api/v1/nodes" => (200, EMPTY.into()),
                path if path.contains("/namespaces/") => (200, EMPTY.into()),
                _ => (403, testing::status(403, "forbidden")),
            }
        });
        let far = kubri.fleet_cluster("far").await.unwrap();
        assert_eq!(far.namespaces, ["shop"]);
        let pods = far.kinds.iter().find(|k| k.kind == "Pod").unwrap();
        assert_eq!(pods.total, 2);
        let asked = log.locked().iter().map(|r| r.uri.clone()).collect::<Vec<_>>();
        assert!(
            asked.iter().any(|uri| uri.contains("labelSelector=team%3Dshop")),
            "{asked:?}"
        );
    }

    #[tokio::test]
    async fn says_when_listing_across_the_cluster_is_forbidden() {
        let kubri = kubri();
        keep_with(&kubri, |r| match r.uri.as_str() {
            "/version" => (200, VERSION.into()),
            _ => (403, testing::status(403, "pods is forbidden")),
        });
        let far = kubri.fleet_cluster("far").await.unwrap();
        assert!(far.forbidden);
        assert!(far.namespaces.is_empty());
        assert_eq!(far.problem, None);
    }

    /// A pod list of `n` running pods.
    fn pods(n: usize) -> String {
        let pod = serde_json::json!({
            "metadata": { "name": "p", "namespace": "shop" },
            "status": { "phase": "Running", "conditions": [{ "type": "Ready", "status": "True" }] }
        });
        serde_json::json!({ "apiVersion": "v1", "kind": "PodList", "metadata": {}, "items": vec![pod; n] })
            .to_string()
    }
}
