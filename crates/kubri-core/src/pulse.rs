//! The cluster overview: how healthy each kind of workload is, what needs a look, recent
//! warnings, rollouts in progress, and how much CPU and memory is in use.

use std::collections::{HashMap, HashSet};
use std::fmt::Debug;
use std::future::Future;

use k8s_openapi::NamespaceResourceScope;
use k8s_openapi::api::apps::v1::{DaemonSet, Deployment, ReplicaSet, StatefulSet};
use k8s_openapi::api::autoscaling::v2::HorizontalPodAutoscaler;
use k8s_openapi::api::batch::v1::{CronJob, Job};
use k8s_openapi::api::core::v1::{Event, Namespace, Node, PersistentVolume, PersistentVolumeClaim, Pod};
use k8s_openapi::jiff::{SignedDuration, Timestamp};
use kube::{Api, Client};
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::sync::Semaphore;

use crate::attention::Attention;
use crate::health::{self, Health, Status};
use crate::rollouts::Rollout;
use crate::typed::resource_ref;
use crate::{Error, EventInfo, Kubri, MetricsKind, ObjectRef, ResourceRef, Result, Usage, parse_quantity};

/// Warning events older than this are left out of the overview.
const RECENT: SignedDuration = SignedDuration::from_hours(1);
const RECENT_WARNINGS: usize = 8;

#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Pulse {
    pub kinds: Vec<KindPulse>,
    pub events: EventPulse,
    /// In millicores.
    pub cpu: Utilization,
    /// In bytes.
    pub memory: Utilization,
    /// cert-manager Certificates that expire soon or are not ready, soonest first.
    pub certificates: Vec<CertificateAlert>,
    /// Pods no node has taken yet, the ones asking for the most CPU first.
    pub waiting: Vec<WaitingPod>,
    /// What is not healthy now or was warned about in the last hour, one entry per workload,
    /// the failing first.
    pub attention: Vec<Attention>,
    /// Deployments and StatefulSets on their way to a new version.
    pub rollouts: Vec<Rollout>,
    /// What reserves or uses the most CPU and memory.
    pub top: Consumers,
}

/// A pod that waits for a node, and what it asks for.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WaitingPod {
    pub object: ObjectRef,
    /// In millicores.
    pub cpu: f64,
    /// In bytes.
    pub memory: f64,
}

/// Waiting pods the overview names, at most.
const WAITING_PODS: usize = 100;

#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CertificateAlert {
    pub object: ObjectRef,
    pub health: Health,
    pub detail: String,
    pub not_after: Option<String>,
}

/// Certificates shown in the overview, at most.
const CERTIFICATE_ALERTS: usize = 8;

/// How many objects of one kind are healthy.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct KindPulse {
    pub kind: String,
    pub resource: ResourceRef,
    pub total: usize,
    pub ok: usize,
    pub warning: usize,
    pub failed: usize,
    /// Why the kind could not be listed, for example missing permissions.
    pub error: Option<String>,
}

/// Events of the last hour.
#[derive(Debug, Clone, Default, PartialEq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct EventPulse {
    pub normal: usize,
    pub warning: usize,
    /// The newest warnings, newest first.
    pub recent: Vec<RecentEvent>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RecentEvent {
    #[serde(flatten)]
    pub event: EventInfo,
    /// The object the event is about, such as `Pod`.
    pub object_kind: String,
    pub object: ObjectRef,
    /// The workload a pod or ReplicaSet belongs to, such as its Deployment.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workload: Option<Workload>,
}

/// The Deployment, StatefulSet, DaemonSet, Job or CronJob at the top of an object's owners.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct Workload {
    pub kind: String,
    pub object: ObjectRef,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Utilization {
    /// Measured by metrics-server on all nodes; `None` when it is not installed.
    pub used: Option<f64>,
    /// Requested by the pods that are not finished.
    pub requested: Option<f64>,
    /// The part of `requested` that pods no node has taken yet ask for.
    pub waiting: Option<f64>,
    /// Allocatable on all nodes.
    pub capacity: Option<f64>,
    /// With a namespace selected, its part; the other fields still count the whole cluster,
    /// since a new pod may land on any node.
    pub namespace: Option<NamespaceShare>,
    /// `requested` and `waiting` count only the selected namespace: pods in all namespaces
    /// may not be listed.
    pub partial: bool,
}

/// What the pods of the selected namespace reserve and use.
#[derive(Debug, Clone, Default, PartialEq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NamespaceShare {
    /// Requested by its pods a node has taken.
    pub reserved: f64,
    /// Measured by metrics-server; `None` when it is not installed.
    pub used: Option<f64>,
}

/// Where the overview looks.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Scope<'a> {
    All,
    One(&'a str),
    /// The namespaces the context's settings limit Kubri to.
    Some(&'a [String]),
}

/// Lists of single namespaces running at once, over all kinds, when the settings name several.
const AT_ONCE: usize = 12;

/// Lists a namespaced kind everywhere `scope` covers. Of several namespaces, one that cannot be
/// listed is left out, unless none can.
async fn list_in<K>(client: &Client, scope: Scope<'_>, limit: &Semaphore) -> Result<Vec<K>, String>
where
    K: kube::Resource<Scope = NamespaceResourceScope, DynamicType = ()> + Clone + DeserializeOwned + Debug,
{
    let names = match scope {
        Scope::All => return list(Api::all(client.clone())).await,
        Scope::One(ns) => return list(Api::namespaced(client.clone(), ns)).await,
        Scope::Some(names) => names,
    };
    // Made first, so no closure is held across the await and the future stays `Send`.
    let lists: Vec<_> = names
        .iter()
        .map(|ns| limited(limit, list(Api::<K>::namespaced(client.clone(), ns))))
        .collect();
    merge(futures::future::join_all(lists).await)
}

/// The Certificates everywhere `scope` covers; `None` when cert-manager is not installed.
async fn certificates_in(
    client: &Client,
    scope: Scope<'_>,
    limit: &Semaphore,
) -> Option<Result<Vec<serde_json::Value>, String>> {
    let names = match scope {
        Scope::All => return crate::certmanager::list(client, None).await,
        Scope::One(ns) => return crate::certmanager::list(client, Some(ns)).await,
        Scope::Some(names) => names,
    };
    let lists: Vec<_> = names
        .iter()
        .map(|ns| limited(limit, crate::certmanager::list(client, Some(ns))))
        .collect();
    let found: Vec<_> = futures::future::join_all(lists)
        .await
        .into_iter()
        .flatten()
        .collect();
    (!found.is_empty()).then(|| merge(found))
}

/// Runs `task` once `limit` lets it, so the namespaces of every kind are not all listed at once.
async fn limited<F: Future>(limit: &Semaphore, task: F) -> F::Output {
    // The semaphore is never closed, so this waits for a permit and holds it while `task` runs.
    let _permit = limit.acquire().await;
    task.await
}

/// The lists together; an error only when every one failed.
fn merge<T>(lists: Vec<Result<Vec<T>, String>>) -> Result<Vec<T>, String> {
    let mut items = Vec::new();
    let mut error = None;
    let mut listed = lists.is_empty();
    for result in lists {
        match result {
            Ok(more) => {
                listed = true;
                items.extend(more);
            }
            Err(e) => {
                error.get_or_insert(e);
            }
        }
    }
    match error {
        Some(e) if !listed => Err(e),
        _ => Ok(items),
    }
}

/// What the list of a kind holds, or nothing when it could not be listed.
fn ok<K>(listed: &Result<Vec<K>, String>) -> &[K] {
    listed.as_deref().unwrap_or_default()
}

/// Everything the overview lists, each kind on its own, so one that fails leaves the others.
struct Listed {
    nodes: Result<Vec<Node>, String>,
    pods: Result<Vec<Pod>, String>,
    /// Pods in all namespaces when the scope is narrower, for the room left on the nodes.
    all_pods: Option<Result<Vec<Pod>, String>>,
    deployments: Result<Vec<Deployment>, String>,
    stateful_sets: Result<Vec<StatefulSet>, String>,
    daemon_sets: Result<Vec<DaemonSet>, String>,
    replica_sets: Result<Vec<ReplicaSet>, String>,
    jobs: Result<Vec<Job>, String>,
    cron_jobs: Result<Vec<CronJob>, String>,
    autoscalers: Result<Vec<HorizontalPodAutoscaler>, String>,
    claims: Result<Vec<PersistentVolumeClaim>, String>,
    volumes: Result<Vec<PersistentVolume>, String>,
}

/// Lists everything the overview needs, all at once: no list depends on another. Certificates
/// only where the cluster serves cert-manager's.
async fn fetch(
    c: &Client,
    scope: Scope<'_>,
    cert_manager: bool,
) -> (Listed, Result<Vec<Event>, String>, Certificates) {
    let limit = &Semaphore::new(AT_ONCE);
    // Room for new pods is a question about the whole cluster, so its requests count every pod.
    let all_pods = async {
        match scope {
            Scope::All => None,
            _ => Some(list(Api::<Pod>::all(c.clone())).await),
        }
    };
    let certificates = async {
        if cert_manager {
            certificates_in(c, scope, limit).await
        } else {
            None
        }
    };
    let (
        nodes,
        pods,
        all_pods,
        deployments,
        stateful_sets,
        daemon_sets,
        replica_sets,
        jobs,
        cron_jobs,
        autoscalers,
        claims,
        volumes,
        events,
        certificates,
    ) = futures::join!(
        list(Api::<Node>::all(c.clone())),
        list_in::<Pod>(c, scope, limit),
        all_pods,
        list_in::<Deployment>(c, scope, limit),
        list_in::<StatefulSet>(c, scope, limit),
        list_in::<DaemonSet>(c, scope, limit),
        list_in::<ReplicaSet>(c, scope, limit),
        list_in::<Job>(c, scope, limit),
        list_in::<CronJob>(c, scope, limit),
        list_in::<HorizontalPodAutoscaler>(c, scope, limit),
        list_in::<PersistentVolumeClaim>(c, scope, limit),
        list(Api::<PersistentVolume>::all(c.clone())),
        list_in::<Event>(c, scope, limit),
        certificates,
    );
    let listed = Listed {
        nodes,
        pods,
        all_pods,
        deployments,
        stateful_sets,
        daemon_sets,
        replica_sets,
        jobs,
        cron_jobs,
        autoscalers,
        claims,
        volumes,
    };
    (listed, events, certificates)
}

type Certificates = Option<Result<Vec<serde_json::Value>, String>>;

/// Lists everything the overview needs at once. Kinds that cannot be listed are reported
/// in [`KindPulse::error`] instead of failing the whole overview.
pub(crate) async fn gather(
    client: Client,
    scope: Scope<'_>,
    metrics: impl Future<Output = Result<Vec<Usage>>>,
    namespace_metrics: impl Future<Output = Option<Result<Vec<Usage>>>>,
    resolve: impl Fn(&str, &str) -> Option<ResourceRef>,
    now: Timestamp,
) -> Pulse {
    let cert_manager = resolve("cert-manager.io/v1", "Certificate").is_some();
    let ((listed, events, certificates), (usage, namespace_usage)) = futures::join!(
        fetch(&client, scope, cert_manager),
        futures::future::join(metrics, namespace_metrics)
    );
    let (certificate_pulse, certificates) = match certificates {
        Some(listed) => certificate_pulse(listed, now),
        None => (None, Vec::new()),
    };
    let owners = listed.owners();
    let (events, warnings) = match events {
        Ok(events) => tally_events(events, now, &resolve, &listed.live(), &owners),
        Err(error) => (
            EventPulse {
                error: Some(error),
                ..Default::default()
            },
            Vec::new(),
        ),
    };
    let (cpu, memory) = listed.utilization(scope, &usage, namespace_usage.as_ref());
    Pulse {
        attention: crate::attention::gather(&listed.objects(), &owners, &warnings, now),
        rollouts: crate::rollouts::gather(ok(&listed.deployments), ok(&listed.stateful_sets)),
        top: listed.top(scope, namespace_usage.as_ref()),
        waiting: listed.cluster_pods().0.map(waiting_pods).unwrap_or_default(),
        kinds: listed.kinds().into_iter().chain(certificate_pulse).collect(),
        events,
        cpu,
        memory,
        certificates,
    }
}

fn sum(usage: Option<&Result<Vec<Usage>>>, pick: fn(&Usage) -> f64) -> Option<f64> {
    match usage {
        Some(Ok(usage)) => Some(usage.iter().map(pick).sum()),
        _ => None,
    }
}

impl Listed {
    /// Warnings about objects a rollout or a restart already replaced, or that were deleted, are
    /// not news. Not nodes: the kubelet reports about its node with the node's name as its UID.
    fn live(&self) -> Live {
        Live::of(&[
            ("Pod", uids(&self.pods)),
            ("ReplicaSet", uids(&self.replica_sets)),
            ("Deployment", uids(&self.deployments)),
            ("StatefulSet", uids(&self.stateful_sets)),
            ("DaemonSet", uids(&self.daemon_sets)),
            ("Job", uids(&self.jobs)),
            ("CronJob", uids(&self.cron_jobs)),
            ("HorizontalPodAutoscaler", uids(&self.autoscalers)),
            ("PersistentVolumeClaim", uids(&self.claims)),
        ])
    }

    fn owners(&self) -> Owners {
        let mut owners = Owners::default();
        owners.add("Pod", &self.pods);
        owners.add("ReplicaSet", &self.replica_sets);
        owners.add("Deployment", &self.deployments);
        owners.add("StatefulSet", &self.stateful_sets);
        owners.add("DaemonSet", &self.daemon_sets);
        owners.add("Job", &self.jobs);
        owners.add("CronJob", &self.cron_jobs);
        owners
    }

    fn objects(&self) -> crate::attention::Objects<'_> {
        crate::attention::Objects {
            pods: ok(&self.pods),
            deployments: ok(&self.deployments),
            stateful_sets: ok(&self.stateful_sets),
            daemon_sets: ok(&self.daemon_sets),
            jobs: ok(&self.jobs),
            nodes: ok(&self.nodes),
            claims: ok(&self.claims),
        }
    }

    /// The pods whose requests count for the room on the nodes, and whether they are only some
    /// of the cluster's.
    fn cluster_pods(&self) -> (Result<&[Pod], ()>, bool) {
        match &self.all_pods {
            Some(Ok(all)) => (Ok(all.as_slice()), false),
            Some(Err(_)) => (self.pods.as_deref().map_err(|_| ()), self.pods.is_ok()),
            None => (self.pods.as_deref().map_err(|_| ()), false),
        }
    }

    /// CPU in millicores and memory in bytes.
    fn utilization(
        &self,
        scope: Scope<'_>,
        usage: &Result<Vec<Usage>>,
        namespace_usage: Option<&Result<Vec<Usage>>>,
    ) -> (Utilization, Utilization) {
        let (cluster_pods, partial) = self.cluster_pods();
        let nodes = self.nodes.as_deref().ok();
        let measure = |resource: &str, pick: fn(&Usage) -> f64, scale: f64| Utilization {
            used: sum(Some(usage), pick),
            requested: cluster_pods.ok().map(|p| requested(p, resource) * scale),
            waiting: cluster_pods
                .ok()
                .map(|p| requested(unplaced(p), resource) * scale),
            capacity: nodes.map(|n| allocatable(n, resource) * scale),
            namespace: match (scope, &self.pods) {
                (Scope::One(_), Ok(pods)) => Some(NamespaceShare {
                    reserved: reserved(pods, resource) * scale,
                    used: sum(namespace_usage, pick),
                }),
                _ => None,
            },
            partial,
        };
        (
            measure("cpu", |u| u.cpu, 1000.0),
            measure("memory", |u| u.memory, 1.0),
        )
    }

    /// The pods of the selected namespace that reserve or use the most, or the namespaces that
    /// reserve the most when the overview covers several.
    fn top(&self, scope: Scope<'_>, namespace_usage: Option<&Result<Vec<Usage>>>) -> Consumers {
        let Ok(pods) = &self.pods else {
            return Consumers::default();
        };
        // metrics-server that has measured nothing yet, as just after it starts, is no measure.
        let usage = match namespace_usage {
            Some(Ok(usage)) if !usage.is_empty() => Some(usage.as_slice()),
            _ => None,
        };
        let rank = |resource: &str, scale: f64, pick: fn(&Usage) -> f64| match scope {
            Scope::One(_) => top_pods(pods, usage, resource, scale, pick),
            _ => top_namespaces(pods, resource, scale),
        };
        Consumers {
            cpu: rank("cpu", 1000.0, |u| u.cpu),
            memory: rank("memory", 1.0, |u| u.memory),
        }
    }

    fn kinds(self) -> Vec<KindPulse> {
        vec![
            summarize(self.nodes, health::node),
            summarize(self.pods, counted_pod),
            summarize(self.deployments, health::deployment),
            summarize(self.stateful_sets, health::stateful_set),
            summarize(self.daemon_sets, health::daemon_set),
            summarize(self.replica_sets, health::replica_set),
            summarize(self.jobs, health::job),
            summarize(self.cron_jobs, health::cron_job),
            summarize(self.autoscalers, health::autoscaler),
            summarize(self.claims, health::claim),
            summarize(self.volumes, health::volume),
        ]
    }
}

/// Consumers the overview names, at most.
const CONSUMERS: usize = 5;

/// What reserves or uses the most CPU and memory.
#[derive(Debug, Clone, Default, PartialEq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Consumers {
    pub cpu: Vec<Consumer>,
    pub memory: Vec<Consumer>,
}

#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Consumer {
    /// A pod, or a namespace when the overview covers more than one.
    pub object: ObjectRef,
    /// Requested by its pods a node has taken: millicores or bytes.
    pub requested: f64,
    /// Measured by metrics-server; `None` when that is not known.
    pub used: Option<f64>,
}

/// Running pods, the ones that use the most first, or reserve the most without metrics-server.
fn top_pods(
    pods: &[Pod],
    usage: Option<&[Usage]>,
    resource: &str,
    scale: f64,
    pick: fn(&Usage) -> f64,
) -> Vec<Consumer> {
    let by_name: Option<HashMap<&str, &Usage>> =
        usage.map(|u| u.iter().map(|u| (u.name.as_str(), u)).collect());
    let consumers = pods
        .iter()
        .filter(|p| placed(p) && !finished(p))
        .map(|p| {
            let name = p.metadata.name.as_deref().unwrap_or_default();
            let used = by_name.as_ref().map(|u| u.get(name).map_or(0.0, |u| pick(u)));
            Consumer {
                object: crate::attention::object_of(p),
                requested: pod_request(p, resource) * scale,
                used,
            }
        })
        .collect();
    ranked(consumers, usage.is_some())
}

/// Namespaces by what their running pods reserve.
fn top_namespaces(pods: &[Pod], resource: &str, scale: f64) -> Vec<Consumer> {
    let mut reserved: std::collections::BTreeMap<&str, f64> = std::collections::BTreeMap::new();
    for pod in pods.iter().filter(|p| placed(p) && !finished(p)) {
        let namespace = pod.metadata.namespace.as_deref().unwrap_or_default();
        *reserved.entry(namespace).or_default() += pod_request(pod, resource) * scale;
    }
    let consumers = reserved
        .into_iter()
        .map(|(namespace, requested)| Consumer {
            object: ObjectRef {
                context: None,
                resource: resource_ref::<Namespace>(),
                namespace: None,
                name: namespace.to_owned(),
            },
            requested,
            used: None,
        })
        .collect();
    ranked(consumers, false)
}

fn ranked(mut all: Vec<Consumer>, measured: bool) -> Vec<Consumer> {
    let key = |c: &Consumer| {
        if measured {
            c.used.unwrap_or(0.0)
        } else {
            c.requested
        }
    };
    all.retain(|c| key(c) > 0.0);
    all.sort_by(|a, b| key(b).total_cmp(&key(a)));
    all.truncate(CONSUMERS);
    all
}

/// How healthy the Certificates are, and those that need a look.
fn certificate_pulse(
    listed: Result<Vec<serde_json::Value>, String>,
    now: Timestamp,
) -> (Option<KindPulse>, Vec<CertificateAlert>) {
    let mut pulse = KindPulse {
        kind: "Certificate".into(),
        resource: crate::certmanager::resource(),
        total: 0,
        ok: 0,
        warning: 0,
        failed: 0,
        error: None,
    };
    let certs = match listed {
        Ok(certs) => certs,
        Err(error) => {
            pulse.error = Some(error);
            return (Some(pulse), Vec::new());
        }
    };
    let mut alerts = Vec::new();
    for cert in &certs {
        let status = crate::certmanager::status(cert, now);
        pulse.total += 1;
        match status.health {
            Health::Ok => {
                pulse.ok += 1;
                continue;
            }
            Health::Warning => pulse.warning += 1,
            Health::Failed => pulse.failed += 1,
        }
        let text = |p: &str| {
            cert.pointer(p)
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        };
        alerts.push(CertificateAlert {
            object: ObjectRef {
                context: None,
                resource: crate::certmanager::resource(),
                namespace: text("/metadata/namespace"),
                name: text("/metadata/name").unwrap_or_default(),
            },
            health: status.health,
            detail: status.detail,
            not_after: text("/status/notAfter"),
        });
    }
    // Failed first, then the soonest to expire; those without a date last.
    alerts.sort_by(|a, b| {
        b.health
            .cmp(&a.health)
            .then_with(|| a.not_after.is_none().cmp(&b.not_after.is_none()))
            .then_with(|| a.not_after.cmp(&b.not_after))
    });
    alerts.truncate(CERTIFICATE_ALERTS);
    (Some(pulse), alerts)
}

/// Lists everything, reporting failures as text for [`KindPulse::error`].
pub(crate) async fn list<K>(api: Api<K>) -> Result<Vec<K>, String>
where
    K: kube::Resource + Clone + DeserializeOwned + Debug,
{
    crate::typed::list(api).await.map_err(|e| e.to_string())
}

pub(crate) fn summarize<K: kube::Resource<DynamicType = ()>>(
    items: Result<Vec<K>, String>,
    check: fn(&K) -> Status,
) -> KindPulse {
    let mut pulse = KindPulse {
        kind: K::kind(&()).into_owned(),
        resource: resource_ref::<K>(),
        total: 0,
        ok: 0,
        warning: 0,
        failed: 0,
        error: None,
    };
    match items {
        Ok(items) => {
            pulse.total = items.len();
            for item in &items {
                match check(item).health {
                    Health::Ok => pulse.ok += 1,
                    Health::Warning => pulse.warning += 1,
                    Health::Failed => pulse.failed += 1,
                }
            }
        }
        Err(error) => pulse.error = Some(error),
    }
    pulse
}

/// What the scheduler reserves for pods that still run: the larger of the sum of the
/// containers and the largest init container, as `kubectl describe node` counts it.
pub(crate) fn requested<'a>(pods: impl IntoIterator<Item = &'a Pod>, resource: &str) -> f64 {
    pods.into_iter()
        .filter(|p| !finished(p))
        .map(|p| pod_request(p, resource))
        .sum()
}

/// What pods a node has taken reserve there, as the Clusters page and the overview show it:
/// [`requested`] without the pods that still wait for a node.
pub(crate) fn reserved(pods: &[Pod], resource: &str) -> f64 {
    (requested(pods, resource) - requested(unplaced(pods), resource)).max(0.0)
}

pub(crate) fn finished(pod: &Pod) -> bool {
    let phase = pod.status.as_ref().and_then(|s| s.phase.as_deref());
    matches!(phase, Some("Succeeded" | "Failed"))
}

/// A pod's health as the counts take it. A finished pod of a controller fails no more: its
/// workload replaced it, or its Job counts the failure, as Needs attention judges it too.
pub(crate) fn counted_pod(pod: &Pod) -> Status {
    let status = health::pod(pod);
    let owned = pod
        .metadata
        .owner_references
        .iter()
        .flatten()
        .any(|o| o.controller == Some(true));
    if owned && finished(pod) {
        Status::new(Health::Ok, status.detail)
    } else {
        status
    }
}

/// One pod's request, in cores or bytes.
fn pod_request(pod: &Pod, resource: &str) -> f64 {
    let request = |c: &k8s_openapi::api::core::v1::Container| {
        c.resources
            .as_ref()
            .and_then(|r| r.requests.as_ref())
            .and_then(|r| r.get(resource))
            .and_then(|q| parse_quantity(&q.0))
            .unwrap_or(0.0)
    };
    let Some(spec) = pod.spec.as_ref() else { return 0.0 };
    let containers: f64 = spec.containers.iter().map(request).sum();
    let init = spec
        .init_containers
        .iter()
        .flatten()
        .map(request)
        .fold(0.0, f64::max);
    containers.max(init)
}

/// Whether a node has taken the pod.
fn placed(pod: &Pod) -> bool {
    pod.spec
        .as_ref()
        .and_then(|s| s.node_name.as_deref())
        .is_some_and(|n| !n.is_empty())
}

/// Pods that still run but no node has taken: they wait for room.
fn unplaced(pods: &[Pod]) -> impl Iterator<Item = &Pod> {
    pods.iter()
        .filter(|p| !placed(p) && !finished(p) && p.metadata.deletion_timestamp.is_none())
}

fn waiting_pods(pods: &[Pod]) -> Vec<WaitingPod> {
    let mut waiting: Vec<WaitingPod> = unplaced(pods)
        .map(|p| WaitingPod {
            object: ObjectRef {
                context: None,
                resource: resource_ref::<Pod>(),
                namespace: p.metadata.namespace.clone(),
                name: p.metadata.name.clone().unwrap_or_default(),
            },
            cpu: pod_request(p, "cpu") * 1000.0,
            memory: pod_request(p, "memory"),
        })
        .collect();
    waiting.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.memory.total_cmp(&a.memory)));
    waiting.truncate(WAITING_PODS);
    waiting
}

pub(crate) fn allocatable(nodes: &[Node], resource: &str) -> f64 {
    nodes
        .iter()
        .filter_map(|n| n.status.as_ref()?.allocatable.as_ref()?.get(resource))
        .filter_map(|q| parse_quantity(&q.0))
        .sum()
}

fn last_seen(event: &Event) -> Option<Timestamp> {
    event
        .series
        .as_ref()
        .and_then(|s| s.last_observed_time.as_ref())
        .map(|t| t.0)
        .or_else(|| event.last_timestamp.as_ref().map(|t| t.0))
        .or_else(|| event.event_time.as_ref().map(|t| t.0))
        .or_else(|| event.first_timestamp.as_ref().map(|t| t.0))
}

/// The UIDs of the objects that exist now, by kind. A kind that could not be listed is left
/// out, so its warnings stay.
#[derive(Debug, Default)]
struct Live(HashMap<&'static str, HashSet<String>>);

impl Live {
    fn of(kinds: &[(&'static str, Option<HashSet<String>>)]) -> Self {
        Self(
            kinds
                .iter()
                .filter_map(|(kind, uids)| Some((*kind, uids.clone()?)))
                .collect(),
        )
    }

    /// False for an event about an object of a listed kind that is gone. Events without a
    /// UID, and kinds not listed, are kept.
    fn exists(&self, kind: &str, uid: Option<&str>) -> bool {
        match (self.0.get(kind), uid) {
            (Some(uids), Some(uid)) => uids.contains(uid),
            _ => true,
        }
    }
}

fn uids<K: kube::Resource>(listed: &Result<Vec<K>, String>) -> Option<HashSet<String>> {
    listed
        .as_ref()
        .ok()
        .map(|items| items.iter().filter_map(|i| i.meta().uid.clone()).collect())
}

/// Objects by UID with their controller, to find the workload a pod belongs to.
#[derive(Default)]
pub(crate) struct Owners(HashMap<String, Owned>);

struct Owned {
    kind: &'static str,
    resource: ResourceRef,
    namespace: Option<String>,
    name: String,
    controller: Option<String>,
}

impl Owners {
    pub(crate) fn add<K: kube::Resource<DynamicType = ()>>(
        &mut self,
        kind: &'static str,
        listed: &Result<Vec<K>, String>,
    ) {
        for item in listed.iter().flatten() {
            let meta = item.meta();
            let Some(uid) = meta.uid.clone() else { continue };
            let controller = meta
                .owner_references
                .iter()
                .flatten()
                .find(|o| o.controller == Some(true))
                .map(|o| o.uid.clone());
            self.0.insert(
                uid,
                Owned {
                    kind,
                    resource: resource_ref::<K>(),
                    namespace: meta.namespace.clone(),
                    name: meta.name.clone().unwrap_or_default(),
                    controller,
                },
            );
        }
    }

    /// The topmost known owner of `uid` that is a workload, if the object has an owner.
    pub(crate) fn workload(&self, uid: &str, kind: &str) -> Option<Workload> {
        if !matches!(kind, "Pod" | "ReplicaSet" | "Job") {
            return None;
        }
        let mut found = None;
        let mut next = self.0.get(uid)?.controller.as_deref();
        // A pod's chain is at most ReplicaSet, Deployment or Job, CronJob; the cap guards loops.
        for _ in 0..4 {
            let Some(owner) = next.and_then(|uid| self.0.get(uid)) else {
                break;
            };
            if owner.kind != "ReplicaSet" {
                found = Some(owner);
            }
            next = owner.controller.as_deref();
        }
        found.map(|o| Workload {
            kind: o.kind.to_string(),
            object: ObjectRef {
                context: None,
                resource: o.resource.clone(),
                namespace: o.namespace.clone(),
                name: o.name.clone(),
            },
        })
    }
}

/// Counts the events of the last hour and keeps the newest warnings, with all of them for what
/// needs attention. `resolve` finds the resource type of an `apiVersion` and kind, so a warning
/// can link to its object. Warnings about objects that no longer exist are counted but not kept.
fn tally_events(
    events: Vec<Event>,
    now: Timestamp,
    resolve: &impl Fn(&str, &str) -> Option<ResourceRef>,
    live: &Live,
    owners: &Owners,
) -> (EventPulse, Vec<RecentEvent>) {
    let since = now - RECENT;
    let mut pulse = EventPulse::default();
    let mut warnings = Vec::new();
    for event in events {
        let Some(seen) = last_seen(&event).filter(|t| *t >= since) else {
            continue;
        };
        if event.type_.as_deref() == Some("Warning") {
            pulse.warning += 1;
            warnings.push((seen, event));
        } else {
            pulse.normal += 1;
        }
    }
    warnings.sort_by_key(|w| std::cmp::Reverse(w.0));
    let linked: Vec<RecentEvent> = warnings
        .into_iter()
        .filter_map(|(_, event)| {
            let involved = event.involved_object.clone();
            let kind = involved.kind.unwrap_or_default();
            if !live.exists(&kind, involved.uid.as_deref()) {
                return None;
            }
            let resource = resolve(involved.api_version.as_deref().unwrap_or("v1"), &kind)?;
            let workload = involved
                .uid
                .as_deref()
                .and_then(|uid| owners.workload(uid, &kind));
            Some(RecentEvent {
                workload,
                object_kind: kind,
                object: ObjectRef {
                    context: None,
                    resource,
                    namespace: involved.namespace,
                    name: involved.name.unwrap_or_default(),
                },
                event: EventInfo::from_event(event),
            })
        })
        .collect();
    pulse.recent = linked.iter().take(RECENT_WARNINGS).cloned().collect();
    (pulse, linked)
}

impl Kubri {
    /// The cluster overview: health counts per kind, what needs a look, recent warnings and CPU
    /// and memory use. `None` covers all namespaces, or those the context's settings limit Kubri
    /// to; nodes and persistent volumes are always cluster-wide.
    pub async fn pulse(&self, namespace: Option<&str>) -> Result<Pulse> {
        let session = self.session().await?;
        // Without a namespace chosen, the namespaces the context's settings name, as lists show.
        let allowed = match namespace {
            Some(_) => None,
            None => self.allowed_namespaces(&session).await?,
        };
        if allowed.as_ref().is_some_and(Vec::is_empty) {
            return Err(Error::Unsupported(
                "no namespace matches the label selector in this context's settings".into(),
            ));
        }
        let scope = match (namespace, allowed.as_deref()) {
            (Some(ns), _) => Scope::One(ns),
            (None, Some(names)) => Scope::Some(names),
            (None, None) => Scope::All,
        };
        // Usage of the whole cluster comes from the nodes, of one namespace from its pods.
        let metrics = session.metrics(MetricsKind::Nodes, None);
        let namespace_metrics = async {
            match namespace {
                Some(_) => Some(session.metrics(MetricsKind::Pods, namespace).await),
                None => None,
            }
        };
        let resolve = |api_version: &str, kind: &str| session.resolve(api_version, kind);
        Ok(gather(
            session.client.clone(),
            scope,
            metrics,
            namespace_metrics,
            resolve,
            session.now(),
        )
        .await)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn from<T: DeserializeOwned>(value: serde_json::Value) -> T {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn counts_health_per_kind() {
        let pods: Vec<Pod> = vec![
            from(json!({ "metadata": { "name": "a" }, "status": { "phase": "Succeeded" } })),
            from(json!({ "metadata": { "name": "b" }, "status": { "phase": "Pending" } })),
            from(json!({ "metadata": { "name": "c" }, "status": { "phase": "Failed" } })),
        ];
        let pulse = summarize(Ok(pods), health::pod);
        assert_eq!(pulse.kind, "Pod");
        assert_eq!(pulse.resource.plural, "pods");
        assert_eq!((pulse.total, pulse.ok, pulse.warning, pulse.failed), (3, 1, 1, 1));

        // A pod a ReplicaSet or a Job left behind when it failed is no failure of its own.
        let owned = json!([{ "apiVersion": "apps/v1", "kind": "ReplicaSet", "name": "web", "uid": "rs", "controller": true }]);
        let evicted: Pod = from(json!({ "metadata": { "name": "d", "ownerReferences": owned },
            "status": { "phase": "Failed", "reason": "Evicted" } }));
        let pulse = summarize(Ok(vec![evicted]), counted_pod);
        assert_eq!((pulse.total, pulse.ok, pulse.failed), (1, 1, 0));

        let denied = summarize::<Node>(Err("forbidden".into()), health::node);
        assert_eq!(denied.error.as_deref(), Some("forbidden"));
        assert_eq!(denied.resource.group, "");
        assert_eq!(resource_ref::<Deployment>().group, "apps");
    }

    #[test]
    fn sums_requests_of_running_pods() {
        let pod = |phase: &str| -> Pod {
            from(json!({ "metadata": { "name": "p" }, "spec": {
                "containers": [
                    { "name": "a", "resources": { "requests": { "cpu": "100m", "memory": "64Mi" } } },
                    { "name": "b", "resources": { "requests": { "cpu": "50m" } } }
                ],
                "initContainers": [
                    { "name": "i", "resources": { "requests": { "cpu": "500m" } } }
                ]
            }, "status": { "phase": phase } }))
        };
        let pods = [pod("Running"), pod("Succeeded"), pod("Pending")];
        assert!((requested(&pods, "cpu") - 1.0).abs() < 1e-9);
        assert_eq!(requested(&pods, "memory"), 2.0 * 64.0 * 1024.0 * 1024.0);
    }

    #[test]
    fn names_pods_that_wait_for_a_node() {
        let pod = |name: &str, node: Option<&str>, phase: &str, cpu: &str| -> Pod {
            from(
                json!({ "metadata": { "name": name, "namespace": "shop" }, "spec": {
                "nodeName": node,
                "containers": [{ "name": "a", "resources": { "requests": { "cpu": cpu, "memory": "1Gi" } } }]
            }, "status": { "phase": phase } }),
            )
        };
        let pods = [
            pod("placed", Some("n1"), "Running", "1"),
            pod("small", None, "Pending", "100m"),
            pod("big", None, "Pending", "64"),
            pod("done", None, "Failed", "8"),
        ];
        assert!((requested(unplaced(&pods), "cpu") - 64.1).abs() < 1e-9);
        assert_eq!(
            requested(unplaced(&pods), "memory"),
            2.0 * 1024.0 * 1024.0 * 1024.0
        );
        let waiting = waiting_pods(&pods);
        let names: Vec<_> = waiting.iter().map(|w| w.object.name.as_str()).collect();
        assert_eq!(names, ["big", "small"]);
        assert_eq!(waiting[0].cpu, 64_000.0);
        assert_eq!(waiting[0].object.namespace.as_deref(), Some("shop"));
    }

    #[test]
    fn reserves_only_what_pods_on_a_node_ask_for() {
        let pod = |node: Option<&str>, cpu: &str| -> Pod {
            from(json!({ "metadata": { "name": "p" }, "spec": {
                "nodeName": node,
                "containers": [{ "name": "a", "resources": { "requests": { "cpu": cpu } } }]
            }, "status": { "phase": "Running" } }))
        };
        let pods = [pod(Some("n1"), "1"), pod(Some("n1"), "500m"), pod(None, "64")];
        assert!((reserved(&pods, "cpu") - 1.5).abs() < 1e-9);
    }

    /// The overview with namespace `shop` selected, on a 4-core node where `kube-system`
    /// reserves 2 cores and `shop` 1. `all` answers the list of pods in every namespace.
    async fn shop_pulse(all: (u16, String)) -> Pulse {
        let pod = |namespace: &str, cpu: &str| {
            json!({ "metadata": { "name": format!("{namespace}-{cpu}"), "namespace": namespace },
                "spec": { "nodeName": "n1",
                    "containers": [{ "name": "a", "resources": { "requests": { "cpu": cpu, "memory": "1Gi" } } }] },
                "status": { "phase": "Running" } })
        };
        let items = |items: Vec<serde_json::Value>| {
            json!({ "kind": "List", "apiVersion": "v1", "metadata": {}, "items": items }).to_string()
        };
        let shop = items(vec![pod("shop", "1")]);
        let (client, _) = crate::testing::client(move |r| {
            let path = r.uri.split('?').next().unwrap_or_default();
            match path {
                "/api/v1/nodes" => (
                    200,
                    items(vec![json!({ "metadata": { "name": "n1" },
                        "status": { "allocatable": { "cpu": "4", "memory": "8Gi" } } })]),
                ),
                "/api/v1/pods" => all.clone(),
                "/api/v1/namespaces/shop/pods" => (200, shop.clone()),
                _ => (200, items(vec![])),
            }
        });
        let metrics = async { Err(crate::Error::NotFound("metrics".into())) };
        let namespace_metrics = async { None };
        gather(
            client,
            Scope::One("shop"),
            metrics,
            namespace_metrics,
            |_, _| None,
            Timestamp::UNIX_EPOCH,
        )
        .await
    }

    #[tokio::test]
    async fn counts_the_whole_cluster_with_a_namespace_selected() {
        let all = json!({ "kind": "List", "apiVersion": "v1", "metadata": {}, "items": [
            { "metadata": { "name": "a", "namespace": "kube-system" }, "spec": { "nodeName": "n1",
                "containers": [{ "name": "a", "resources": { "requests": { "cpu": "2" } } }] }, "status": { "phase": "Running" } },
            { "metadata": { "name": "b", "namespace": "shop" }, "spec": { "nodeName": "n1",
                "containers": [{ "name": "a", "resources": { "requests": { "cpu": "1" } } }] }, "status": { "phase": "Running" } }
        ] });
        let pulse = shop_pulse((200, all.to_string())).await;
        assert_eq!(pulse.cpu.requested, Some(3000.0));
        assert_eq!(pulse.cpu.capacity, Some(4000.0));
        let share = pulse.cpu.namespace.unwrap();
        assert_eq!((share.reserved, share.used), (1000.0, None));
        assert!(!pulse.cpu.partial);
    }

    #[tokio::test]
    async fn says_when_only_the_namespace_could_be_counted() {
        let pulse = shop_pulse((403, crate::testing::status(403, "forbidden"))).await;
        assert_eq!(pulse.cpu.requested, Some(1000.0));
        assert_eq!(pulse.cpu.namespace.as_ref().unwrap().reserved, 1000.0);
        assert!(pulse.cpu.partial);
        assert_eq!(pulse.memory.namespace.unwrap().reserved, 1024.0 * 1024.0 * 1024.0);
    }

    #[test]
    fn finds_the_workload_a_pod_belongs_to() {
        let meta = |kind: &str, uid: &str, owner: Option<(&str, &str)>| {
            json!({ "metadata": { "name": format!("{kind}-{uid}"), "namespace": "shop", "uid": uid,
                "ownerReferences": owner.map(|(k, u)| vec![json!({ "apiVersion": "v1", "kind": k, "name": "x", "uid": u, "controller": true })]).unwrap_or_default() } })
        };
        let mut owners = Owners::default();
        owners.add::<Pod>(
            "Pod",
            &Ok(vec![
                from(meta("Pod", "p1", Some(("ReplicaSet", "rs1")))),
                from(meta("Pod", "p2", Some(("Job", "j1")))),
                from(meta("Pod", "p3", None)),
            ]),
        );
        owners.add::<ReplicaSet>(
            "ReplicaSet",
            &Ok(vec![from(meta("ReplicaSet", "rs1", Some(("Deployment", "d1"))))]),
        );
        owners.add::<Deployment>("Deployment", &Ok(vec![from(meta("Deployment", "d1", None))]));
        owners.add::<Job>("Job", &Ok(vec![from(meta("Job", "j1", Some(("CronJob", "c1"))))]));
        owners.add::<CronJob>("CronJob", &Ok(vec![from(meta("CronJob", "c1", None))]));

        let deployment = owners.workload("p1", "Pod").unwrap();
        assert_eq!(
            (deployment.kind.as_str(), deployment.object.name.as_str()),
            ("Deployment", "Deployment-d1")
        );
        assert_eq!(deployment.object.resource.plural, "deployments");
        assert_eq!(owners.workload("rs1", "ReplicaSet").unwrap().kind, "Deployment");
        assert_eq!(owners.workload("p2", "Pod").unwrap().kind, "CronJob");
        assert!(owners.workload("p3", "Pod").is_none());
        assert!(owners.workload("d1", "Deployment").is_none());
    }

    #[test]
    fn sums_node_allocatable() {
        let node = |cpu: &str| -> Node {
            from(
                json!({ "metadata": { "name": "n" }, "status": { "allocatable": { "cpu": cpu, "memory": "1Gi" } } }),
            )
        };
        assert_eq!(allocatable(&[node("2"), node("1500m")], "cpu"), 3.5);
    }

    #[test]
    fn keeps_as_many_warnings_as_can_link() {
        let event = |kind: &str, minute: usize| -> Event {
            from(json!({
                "metadata": { "name": format!("e{minute}") },
                "involvedObject": { "apiVersion": "example.com/v1", "kind": kind, "name": format!("o{minute}") },
                "type": "Warning", "reason": "Failed",
                "lastTimestamp": format!("2026-10-28T07:{minute:02}:00Z")
            }))
        };
        // The newest warnings are about a kind the cluster does not serve any more.
        let events = (0..20)
            .map(|minute| event(if minute >= 15 { "Gone" } else { "Thing" }, minute))
            .collect();
        let now: Timestamp = "2026-10-28T08:00:00Z".parse().unwrap();
        let resolve = |_: &str, kind: &str| {
            (kind == "Thing").then(|| ResourceRef {
                group: "example.com".into(),
                version: "v1".into(),
                plural: "things".into(),
            })
        };
        let (pulse, _) = tally_events(events, now, &resolve, &Live::default(), &Owners::default());
        assert_eq!(pulse.warning, 20);
        assert_eq!(pulse.recent.len(), RECENT_WARNINGS);
        assert_eq!(pulse.recent[0].object.name, "o14");
    }

    #[test]
    fn keeps_recent_warnings_newest_first() {
        let event = |name: &str, kind: &str, time: &str| -> Event {
            from(json!({
                "metadata": { "name": name, "namespace": "shop" },
                "involvedObject": { "apiVersion": "v1", "kind": "Pod", "name": name, "namespace": "shop" },
                "type": kind, "reason": "BackOff", "message": "restarting", "lastTimestamp": time
            }))
        };
        let events = vec![
            event("old", "Warning", "2026-10-28T06:00:00Z"),
            event("a", "Warning", "2026-10-28T07:40:00Z"),
            event("b", "Warning", "2026-10-28T07:50:00Z"),
            event("c", "Normal", "2026-10-28T07:55:00Z"),
        ];
        let now: Timestamp = "2026-10-28T08:00:00Z".parse().unwrap();
        let resolve = |api_version: &str, kind: &str| {
            (api_version == "v1" && kind == "Pod").then(|| ResourceRef {
                group: String::new(),
                version: "v1".into(),
                plural: "pods".into(),
            })
        };
        let (pulse, _) = tally_events(events, now, &resolve, &Live::default(), &Owners::default());
        assert_eq!((pulse.normal, pulse.warning), (1, 2));
        let names: Vec<&str> = pulse.recent.iter().map(|e| e.object.name.as_str()).collect();
        assert_eq!(names, ["b", "a"]);
        assert_eq!(pulse.recent[0].object.namespace.as_deref(), Some("shop"));
        assert_eq!(pulse.recent[0].event.reason, "BackOff");
    }

    #[test]
    fn drops_warnings_about_objects_that_are_gone() {
        let event = |name: &str, uid: &str| -> Event {
            from(json!({
                "metadata": { "name": name, "namespace": "shop" },
                "involvedObject": { "apiVersion": "v1", "kind": "Pod", "name": name, "namespace": "shop", "uid": uid },
                "type": "Warning", "reason": "BackOff", "lastTimestamp": "2026-10-28T07:50:00Z"
            }))
        };
        let events = vec![event("new", "u2"), event("old", "u1")];
        let now: Timestamp = "2026-10-28T08:00:00Z".parse().unwrap();
        let resolve = |_: &str, _: &str| {
            Some(ResourceRef {
                group: String::new(),
                version: "v1".into(),
                plural: "pods".into(),
            })
        };
        let live = Live::of(&[("Pod", Some(["u2".to_string()].into()))]);
        let (pulse, _) = tally_events(events.clone(), now, &resolve, &live, &Owners::default());
        assert_eq!(pulse.warning, 2);
        let names: Vec<&str> = pulse.recent.iter().map(|e| e.object.name.as_str()).collect();
        assert_eq!(names, ["new"]);
        // A kind that could not be listed keeps its warnings.
        let unknown = Live::of(&[("Pod", None)]);
        assert_eq!(
            tally_events(events, now, &resolve, &unknown, &Owners::default())
                .1
                .len(),
            2
        );
    }
}
