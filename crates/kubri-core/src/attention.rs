//! What needs a look on the overview: objects that are not healthy now, grouped by the workload
//! they belong to, with the warnings of the last hour about them.

use std::collections::{HashMap, HashSet};

use k8s_openapi::api::apps::v1::{DaemonSet, Deployment, StatefulSet};
use k8s_openapi::api::batch::v1::Job;
use k8s_openapi::api::core::v1::{Node, PersistentVolumeClaim, Pod};
use k8s_openapi::apimachinery::pkg::apis::meta::v1::{ObjectMeta, OwnerReference};
use k8s_openapi::jiff::{SignedDuration, Timestamp};
use serde::Serialize;

use crate::ObjectRef;
use crate::health::{self, Health, Status};
use crate::pulse::{Owners, RecentEvent, finished};
use crate::rollouts;
use crate::typed::resource_ref;

/// Objects younger than this that are only on their way, such as a pod pulling its image, are
/// left out: most get there on their own.
const GRACE: SignedDuration = SignedDuration::from_mins(3);
/// How long a Job, or a pod of no controller, stays listed after it failed: after that it is
/// history, not what fails now. A CronJob's newest run counts however old it is.
const FAILED_FOR: SignedDuration = SignedDuration::from_hours(24);
/// Entries the overview lists, at most.
const ENTRIES: usize = 20;
/// Objects named per entry, at most.
const OBJECTS: usize = 10;

/// One workload, or one object of no workload, that needs a look.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Attention {
    /// Such as `Deployment`, `Node`, or `Pod` for a pod of no workload.
    pub kind: String,
    pub object: ObjectRef,
    /// How bad the state of it or its objects is; `None` when only warnings tell of it.
    pub health: Option<Health>,
    /// Its own state, such as `0/3 ready` or `NotReady`; empty when only its objects or the
    /// warnings tell of it.
    pub state: String,
    /// What in it is not healthy, such as its pods, the worst first.
    pub objects: Vec<AttentionObject>,
    /// How many of its objects are not healthy; `objects` names the first few.
    pub unhealthy: usize,
    /// The newest warning of the last hour about it or its objects.
    pub event: Option<RecentEvent>,
    /// Every reason those warnings give, the newest first.
    pub reasons: Vec<String>,
    /// How often those warnings came, together.
    pub warnings: i32,
}

/// A pod or Job that is not healthy, inside an [`Attention`] entry.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AttentionObject {
    pub kind: String,
    pub object: ObjectRef,
    pub health: Health,
    /// Such as `CrashLoopBackOff`, `OOMKilled` or `Unschedulable`.
    pub detail: String,
    /// The container that keeps restarting, whose last run's log may say why.
    pub container: Option<String>,
}

/// The objects the overview listed; a kind that could not be listed is empty.
#[derive(Default)]
pub(crate) struct Objects<'a> {
    pub pods: &'a [Pod],
    pub deployments: &'a [Deployment],
    pub stateful_sets: &'a [StatefulSet],
    pub daemon_sets: &'a [DaemonSet],
    pub jobs: &'a [Job],
    pub nodes: &'a [Node],
    pub claims: &'a [PersistentVolumeClaim],
}

/// What needs a look, the failing first. `warnings` are the warnings of the last hour about
/// objects that still exist, the newest first; they join the entry of what they are about.
pub(crate) fn gather(
    objects: &Objects,
    owners: &Owners,
    warnings: &[RecentEvent],
    now: Timestamp,
) -> Vec<Attention> {
    let mut found = Found::default();
    found.pods(objects.pods, owners, now);
    found.workloads(
        objects.deployments,
        health::deployment,
        rollouts::deployment_rolls,
        now,
    );
    found.workloads(
        objects.stateful_sets,
        health::stateful_set,
        rollouts::stateful_set_rolls,
        now,
    );
    found.workloads(
        objects.daemon_sets,
        health::daemon_set,
        rollouts::daemon_set_rolls,
        now,
    );
    found.jobs(objects.jobs, owners, now);
    found.nodes(objects.nodes);
    found.claims(objects.claims, objects.pods, now);
    for warning in warnings {
        found.warning(warning);
    }
    found.finish()
}

/// The entries by kind, namespace and name.
#[derive(Default)]
struct Found {
    entries: HashMap<String, Attention>,
    /// The workloads with pods that are only starting, by the same key: short of ready pods,
    /// such as after a pod was replaced or while scaling up, they are on their way.
    starting: HashSet<String>,
}

/// An object's key among the entries.
fn key(kind: &str, object: &ObjectRef) -> String {
    let namespace = object.namespace.as_deref().unwrap_or_default();
    format!("{kind}/{namespace}/{}", object.name)
}

impl Found {
    fn entry(&mut self, kind: &str, object: ObjectRef) -> &mut Attention {
        self.entries
            .entry(key(kind, &object))
            .or_insert_with(|| Attention {
                kind: kind.to_owned(),
                object: ObjectRef {
                    namespace: object.namespace.clone().filter(|n| !n.is_empty()),
                    ..object
                },
                health: None,
                state: String::new(),
                objects: Vec::new(),
                unhealthy: 0,
                event: None,
                reasons: Vec::new(),
                warnings: 0,
            })
    }

    /// The workload or object itself is not healthy.
    fn own(&mut self, kind: &str, object: ObjectRef, status: Status) {
        let entry = self.entry(kind, object);
        entry.health = entry.health.max(Some(status.health));
        entry.state = status.detail;
    }

    /// One of the objects of `about` is not healthy.
    fn part(&mut self, kind: &str, about: ObjectRef, part: AttentionObject) {
        let entry = self.entry(kind, about);
        entry.health = entry.health.max(Some(part.health));
        entry.unhealthy += 1;
        entry.objects.push(part);
    }

    fn pods(&mut self, pods: &[Pod], owners: &Owners, now: Timestamp) {
        for pod in pods {
            let status = health::pod(pod);
            let workload = pod
                .metadata
                .uid
                .as_deref()
                .and_then(|uid| owners.workload(uid, "Pod"));
            if !pod_needs_look(pod, &status, now) {
                if let Some(w) = &workload
                    && status.health == Health::Warning
                    && young(&pod.metadata, now)
                {
                    self.starting.insert(key(&w.kind, &w.object));
                }
                continue;
            }
            let object = object_of(pod);
            let (kind, about) = match workload {
                Some(w) => (w.kind, w.object),
                None => ("Pod".to_owned(), object.clone()),
            };
            let crashing = crashing(pod);
            let detail = match crashing {
                Some((_, Some("OOMKilled"))) => "OOMKilled".to_owned(),
                _ => status.detail,
            };
            let part = AttentionObject {
                kind: "Pod".into(),
                object,
                health: status.health,
                detail,
                container: crashing.map(|(name, _)| name.to_owned()),
            };
            self.part(&kind, about, part);
        }
    }

    /// Deployments, StatefulSets or DaemonSets that are not healthy. One that is not ready while
    /// it rolls out, was just made or has pods that are only starting is on its way, not in
    /// trouble, unless its rollout is stuck or some of its pods are in trouble already. Pods that
    /// crash or cannot pull their image still show, from [`Self::pods`].
    fn workloads<K: kube::Resource<DynamicType = ()>>(
        &mut self,
        items: &[K],
        check: fn(&K) -> Status,
        rolls: fn(&K) -> bool,
        now: Timestamp,
    ) {
        for item in items {
            let status = check(item);
            let stuck = status.detail.ends_with("rollout stuck");
            let object = object_of(item);
            let key = key(&K::kind(&()), &object);
            let troubled = self.entries.get(&key).is_some_and(|e| e.unhealthy > 0);
            let starting = self.starting.contains(&key) && !troubled;
            let on_its_way = !stuck && (rolls(item) || young(item.meta(), now) || starting);
            if status.health == Health::Ok || on_its_way {
                continue;
            }
            self.own(&K::kind(&()), object, status);
        }
    }

    /// Failed Jobs. A CronJob keeps its older runs for their history; only its newest says how
    /// it does now. Jobs of other controllers each count, until a day after they failed.
    fn jobs(&mut self, jobs: &[Job], owners: &Owners, now: Timestamp) {
        let mut newest: HashMap<&str, &Job> = HashMap::new();
        let mut alone = Vec::new();
        for job in jobs {
            match controller(&job.metadata).filter(|o| o.kind == "CronJob") {
                Some(cron) => {
                    let kept = newest.entry(cron.uid.as_str()).or_insert(job);
                    if created(&job.metadata) > created(&kept.metadata) {
                        *kept = job;
                    }
                }
                None if long_ago(job_failed_at(job), now) => {}
                None => alone.push(job),
            }
        }
        for job in alone.into_iter().chain(newest.into_values()) {
            let status = health::job(job);
            if status.health != Health::Failed {
                continue;
            }
            let object = object_of(job);
            match job
                .metadata
                .uid
                .as_deref()
                .and_then(|uid| owners.workload(uid, "Job"))
            {
                Some(cron) => {
                    let part = AttentionObject {
                        kind: "Job".into(),
                        object,
                        health: status.health,
                        detail: status.detail,
                        container: None,
                    };
                    self.part(&cron.kind, cron.object, part);
                }
                None => self.own("Job", object, status),
            }
        }
    }

    /// Nodes that are not ready or short of memory, disk or process IDs. A node cordoned on
    /// purpose is not a problem.
    fn nodes(&mut self, nodes: &[Node]) {
        for node in nodes {
            let status = health::node(node);
            if status.health == Health::Ok || status.detail.ends_with("SchedulingDisabled") {
                continue;
            }
            self.own("Node", object_of(node), status);
        }
    }

    /// Claims that lost their volume, or that a pod has waited on for a while. A claim no pod
    /// uses yet may wait for its first one on purpose, as with a storage class that binds a
    /// volume only once a pod needs it.
    fn claims(&mut self, claims: &[PersistentVolumeClaim], pods: &[Pod], now: Timestamp) {
        let used: HashSet<(&str, &str)> = pods
            .iter()
            .filter(|p| !finished(p))
            .flat_map(|p| {
                let namespace = p.metadata.namespace.as_deref().unwrap_or_default();
                let volumes = p.spec.iter().flat_map(|s| s.volumes.iter().flatten());
                volumes
                    .filter_map(|v| v.persistent_volume_claim.as_ref())
                    .map(move |c| (namespace, c.claim_name.as_str()))
            })
            .collect();
        for claim in claims {
            let status = health::claim(claim);
            let name = (
                claim.metadata.namespace.as_deref().unwrap_or_default(),
                claim.metadata.name.as_deref().unwrap_or_default(),
            );
            let waiting =
                status.health == Health::Warning && (young(&claim.metadata, now) || !used.contains(&name));
            if status.health == Health::Ok || waiting {
                continue;
            }
            self.own("PersistentVolumeClaim", object_of(claim), status);
        }
    }

    /// A warning joins the entry of the workload it is about, or starts one of its own.
    fn warning(&mut self, warning: &RecentEvent) {
        let (kind, about) = match &warning.workload {
            Some(w) => (w.kind.as_str(), w.object.clone()),
            None => (warning.object_kind.as_str(), warning.object.clone()),
        };
        let entry = self.entry(kind, about);
        if entry.event.is_none() {
            entry.event = Some(warning.clone());
        }
        if !entry.reasons.contains(&warning.event.reason) {
            entry.reasons.push(warning.event.reason.clone());
        }
        entry.warnings = entry.warnings.saturating_add(warning.event.count.max(1));
    }

    /// Failing first, then those with the most objects in trouble, then the latest warnings;
    /// by kind, namespace and name after that, so the order stays the same between refreshes.
    fn finish(self) -> Vec<Attention> {
        let mut all: Vec<Attention> = self.entries.into_values().collect();
        for entry in &mut all {
            entry.objects.sort_by(|a, b| {
                b.health
                    .cmp(&a.health)
                    .then_with(|| a.object.name.cmp(&b.object.name))
            });
            entry.objects.truncate(OBJECTS);
        }
        let seen = |a: &Attention| {
            let last = a.event.as_ref()?.event.last_seen.as_deref()?;
            last.parse::<Timestamp>().ok()
        };
        all.sort_by(|a, b| {
            b.health
                .cmp(&a.health)
                .then_with(|| b.unhealthy.cmp(&a.unhealthy))
                .then_with(|| seen(b).cmp(&seen(a)))
                .then_with(|| a.kind.cmp(&b.kind))
                .then_with(|| a.object.namespace.cmp(&b.object.namespace))
                .then_with(|| a.object.name.cmp(&b.object.name))
        });
        all.truncate(ENTRIES);
        all
    }
}

/// Whether a pod is in trouble: failed, or for longer than a moment not running as it should.
/// A finished pod of a workload is left to it: the workload replaces it, and a Job counts it.
fn pod_needs_look(pod: &Pod, status: &Status, now: Timestamp) -> bool {
    match status.health {
        Health::Ok => false,
        _ if finished(pod) && controller(&pod.metadata).is_some() => false,
        _ if finished(pod) && long_ago(pod_ended_at(pod), now) => false,
        Health::Failed => true,
        Health::Warning => status.detail != "Terminating" && !young(&pod.metadata, now),
    }
}

/// The container that waits in CrashLoopBackOff, and why its last run ended.
fn crashing(pod: &Pod) -> Option<(&str, Option<&str>)> {
    let status = pod.status.as_ref()?;
    let init = status.init_container_statuses.iter().flatten();
    init.chain(status.container_statuses.iter().flatten())
        .find(|c| {
            let waiting = c.state.as_ref().and_then(|s| s.waiting.as_ref());
            waiting.and_then(|w| w.reason.as_deref()) == Some("CrashLoopBackOff")
        })
        .map(|c| {
            let last = c.last_state.as_ref().and_then(|s| s.terminated.as_ref());
            (c.name.as_str(), last.and_then(|t| t.reason.as_deref()))
        })
}

/// Whether `at` is more than [`FAILED_FOR`] ago; false when it is not known.
fn long_ago(at: Option<Timestamp>, now: Timestamp) -> bool {
    at.is_some_and(|at| at < now - FAILED_FOR)
}

/// When a Job failed, from its `Failed` condition.
fn job_failed_at(job: &Job) -> Option<Timestamp> {
    let conditions = job.status.as_ref()?.conditions.iter().flatten();
    let failed = conditions
        .into_iter()
        .find(|c| c.type_ == "Failed" && c.status == "True")?;
    failed.last_transition_time.as_ref().map(|t| t.0)
}

/// When a finished pod ended: when its last container ended, else when it stopped being ready.
fn pod_ended_at(pod: &Pod) -> Option<Timestamp> {
    let status = pod.status.as_ref()?;
    let containers = status.init_container_statuses.iter().flatten();
    let ended = containers
        .chain(status.container_statuses.iter().flatten())
        .filter_map(|c| c.state.as_ref()?.terminated.as_ref()?.finished_at.as_ref())
        .map(|t| t.0)
        .max();
    let ready = || {
        let conditions = status.conditions.iter().flatten();
        let ready = conditions.into_iter().find(|c| c.type_ == "Ready")?;
        ready.last_transition_time.as_ref().map(|t| t.0)
    };
    ended.or_else(ready)
}

fn controller(meta: &ObjectMeta) -> Option<&OwnerReference> {
    meta.owner_references
        .iter()
        .flatten()
        .find(|o| o.controller == Some(true))
}

fn created(meta: &ObjectMeta) -> Option<Timestamp> {
    meta.creation_timestamp.as_ref().map(|t| t.0)
}

fn young(meta: &ObjectMeta, now: Timestamp) -> bool {
    created(meta).is_some_and(|t| t > now - GRACE)
}

pub(crate) fn object_of<K: kube::Resource<DynamicType = ()>>(item: &K) -> ObjectRef {
    ObjectRef {
        context: None,
        resource: resource_ref::<K>(),
        namespace: item.meta().namespace.clone(),
        name: item.meta().name.clone().unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EventInfo;
    use serde_json::{Value, json};

    fn from<T: serde::de::DeserializeOwned>(value: Value) -> T {
        serde_json::from_value(value).unwrap()
    }

    fn now() -> Timestamp {
        "2026-10-28T08:00:00Z".parse().unwrap()
    }

    fn meta(name: &str, uid: &str, owner: Option<(&str, &str)>, created: &str) -> Value {
        json!({ "name": name, "namespace": "shop", "uid": uid, "creationTimestamp": created,
            "ownerReferences": owner.map(|(kind, uid)| vec![json!({ "apiVersion": "apps/v1", "kind": kind,
                "name": "x", "uid": uid, "controller": true })]).unwrap_or_default() })
    }

    fn pod(name: &str, owner: Option<(&str, &str)>, status: Value) -> Pod {
        from(
            json!({ "metadata": meta(name, &format!("uid-{name}"), owner, "2026-10-28T07:00:00Z"),
            "status": status }),
        )
    }

    fn crash_looping(last: &str) -> Value {
        json!({ "phase": "Running", "containerStatuses": [{ "name": "app", "image": "i", "imageID": "",
            "ready": false, "restartCount": 7,
            "state": { "waiting": { "reason": "CrashLoopBackOff" } },
            "lastState": { "terminated": { "exitCode": 137, "reason": last } } }] })
    }

    fn owners(pods: &[Pod], deployments: &[Deployment]) -> Owners {
        let replica_sets: Vec<k8s_openapi::api::apps::v1::ReplicaSet> = vec![from(json!({
            "metadata": meta("web-1", "rs", Some(("Deployment", "d")), "2026-10-28T07:00:00Z") }))];
        let mut owners = Owners::default();
        owners.add("Pod", &Ok(pods.to_vec()));
        owners.add("ReplicaSet", &Ok(replica_sets));
        owners.add("Deployment", &Ok(deployments.to_vec()));
        owners
    }

    fn deployment(ready: i32) -> Deployment {
        from(
            json!({ "metadata": meta("web", "d", None, "2026-10-28T07:00:00Z"),
            "spec": { "replicas": 3, "selector": {}, "template": {} },
            "status": { "replicas": 3, "updatedReplicas": 3, "readyReplicas": ready } }),
        )
    }

    #[test]
    fn finds_failing_objects_without_any_warning() {
        let pods = [
            pod("web-a", Some(("ReplicaSet", "rs")), crash_looping("OOMKilled")),
            pod("web-b", Some(("ReplicaSet", "rs")), crash_looping("Error")),
            pod(
                "lonely",
                None,
                json!({ "phase": "Pending", "conditions": [{ "type": "PodScheduled",
                "status": "False", "reason": "Unschedulable" }] }),
            ),
        ];
        let deployments = [deployment(0)];
        let nodes: Vec<Node> = vec![
            from(
                json!({ "metadata": { "name": "n1" }, "status": { "conditions": [{ "type": "Ready", "status": "False" }] } }),
            ),
            from(
                json!({ "metadata": { "name": "n2" }, "spec": { "unschedulable": true },
                "status": { "conditions": [{ "type": "Ready", "status": "True" }] } }),
            ),
        ];
        let objects = Objects {
            pods: &pods,
            deployments: &deployments,
            nodes: &nodes,
            ..Default::default()
        };
        let found = gather(&objects, &owners(&pods, &deployments), &[], now());
        let names: Vec<(&str, &str)> = found
            .iter()
            .map(|a| (a.kind.as_str(), a.object.name.as_str()))
            .collect();
        assert_eq!(names, [("Deployment", "web"), ("Node", "n1"), ("Pod", "lonely")]);

        let web = &found[0];
        assert_eq!(
            (web.health, web.state.as_str(), web.unhealthy),
            (Some(Health::Failed), "0/3 ready", 2)
        );
        let details: Vec<&str> = web.objects.iter().map(|o| o.detail.as_str()).collect();
        assert_eq!(details, ["OOMKilled", "CrashLoopBackOff"]);
        assert_eq!(web.objects[0].container.as_deref(), Some("app"));
        assert_eq!(found[1].state, "NotReady");
        assert_eq!(found[2].objects[0].detail, "Unschedulable");
    }

    #[test]
    fn leaves_out_what_is_on_its_way() {
        let young_pod: Pod = from(
            json!({ "metadata": meta("new", "u-new", None, "2026-10-28T07:59:00Z"),
            "status": { "phase": "Pending" } }),
        );
        let evicted = pod(
            "old",
            Some(("ReplicaSet", "rs")),
            json!({ "phase": "Failed", "reason": "Evicted" }),
        );
        let rolling: Deployment = from(
            json!({ "metadata": meta("web", "d", None, "2026-10-28T07:00:00Z"),
            "spec": { "replicas": 3, "selector": {}, "template": {} },
            "status": { "replicas": 4, "updatedReplicas": 1, "readyReplicas": 2 } }),
        );
        let pods = [young_pod, evicted];
        let deployments = [rolling];
        let objects = Objects {
            pods: &pods,
            deployments: &deployments,
            ..Default::default()
        };
        assert!(gather(&objects, &owners(&pods, &deployments), &[], now()).is_empty());
    }

    /// A pod that was deleted, evicted or added by scaling up is replaced by a new one of the
    /// same version, so no rollout runs while the workload waits for it.
    #[test]
    fn gives_a_workload_time_while_its_new_pods_start() {
        let replacement = |created: &str| -> Pod {
            from(
                json!({ "metadata": meta("web-new", "u-web-new", Some(("ReplicaSet", "rs")), created),
                "status": { "phase": "Pending" } }),
            )
        };
        let deployments = [deployment(2)];
        let pods = [replacement("2026-10-28T07:59:00Z")];
        let objects = Objects {
            pods: &pods,
            deployments: &deployments,
            ..Default::default()
        };
        assert!(gather(&objects, &owners(&pods, &deployments), &[], now()).is_empty());
        // Still not ready after a few minutes: then it needs a look.
        let pods = [replacement("2026-10-28T07:50:00Z")];
        let objects = Objects {
            pods: &pods,
            deployments: &deployments,
            ..Default::default()
        };
        let found = gather(&objects, &owners(&pods, &deployments), &[], now());
        assert_eq!(names(&found), [("Deployment", "web")]);
        assert_eq!((found[0].state.as_str(), found[0].unhealthy), ("2/3 ready", 1));
    }

    #[test]
    fn judges_a_cron_job_by_its_newest_run() {
        let job = |name: &str, created: &str, failed: bool| -> Job {
            let condition = if failed { "Failed" } else { "Complete" };
            from(
                json!({ "metadata": meta(name, &format!("uid-{name}"), Some(("CronJob", "cron")), created),
                "status": { "conditions": [{ "type": condition, "status": "True", "reason": "BackoffLimitExceeded" }] } }),
            )
        };
        let cron: k8s_openapi::api::batch::v1::CronJob = from(json!({
            "metadata": meta("backup", "cron", None, "2026-10-01T00:00:00Z"), "spec": { "schedule": "@daily", "jobTemplate": {} } }));
        let mut owners = Owners::default();
        owners.add("CronJob", &Ok(vec![cron]));
        let failed_then_fine = [
            job("old", "2026-10-27T00:00:00Z", true),
            job("new", "2026-10-28T00:00:00Z", false),
        ];
        owners.add("Job", &Ok(failed_then_fine.to_vec()));
        let objects = Objects {
            jobs: &failed_then_fine,
            ..Default::default()
        };
        assert!(gather(&objects, &owners, &[], now()).is_empty());

        let failing = [
            job("old", "2026-10-27T00:00:00Z", false),
            job("new", "2026-10-28T00:00:00Z", true),
        ];
        owners.add("Job", &Ok(failing.to_vec()));
        let objects = Objects {
            jobs: &failing,
            ..Default::default()
        };
        let found = gather(&objects, &owners, &[], now());
        assert_eq!(
            (found[0].kind.as_str(), found[0].object.name.as_str()),
            ("CronJob", "backup")
        );
        assert_eq!(found[0].objects[0].detail, "BackoffLimitExceeded");
    }

    fn warning(name: &str, reason: &str, minute: u8, count: i32) -> RecentEvent {
        RecentEvent {
            event: EventInfo {
                kind: "Warning".into(),
                reason: reason.into(),
                message: String::new(),
                count,
                source: String::new(),
                first_seen: None,
                last_seen: Some(format!("2026-10-28T07:{minute:02}:00Z")),
            },
            object_kind: "Pod".into(),
            object: ObjectRef {
                context: None,
                resource: resource_ref::<Pod>(),
                namespace: Some("shop".into()),
                name: name.into(),
            },
            workload: None,
        }
    }

    #[test]
    fn groups_warnings_before_limiting_them() {
        // One noisy pod and nineteen others each warned once: all twenty get an entry.
        let mut warnings: Vec<RecentEvent> =
            (0..30).map(|m| warning("noisy", "BackOff", 59 - m, 5)).collect();
        warnings.extend((0..19).map(|i| warning(&format!("quiet-{i}"), "Unhealthy", 10, 1)));
        let found = gather(&Objects::default(), &Owners::default(), &warnings, now());
        assert_eq!(found.len(), 20);
        let noisy = found.iter().find(|a| a.object.name == "noisy").unwrap();
        assert_eq!(
            (noisy.warnings, noisy.reasons.as_slice()),
            (150, ["BackOff".to_owned()].as_slice())
        );
        assert_eq!(noisy.health, None);
        assert_eq!(
            noisy.event.as_ref().unwrap().event.last_seen.as_deref(),
            Some("2026-10-28T07:59:00Z")
        );
    }

    #[test]
    fn joins_warnings_to_the_failing_object_they_are_about() {
        let pods = [pod("lonely", None, crash_looping("Error"))];
        let objects = Objects {
            pods: &pods,
            ..Default::default()
        };
        let found = gather(
            &objects,
            &Owners::default(),
            &[warning("lonely", "BackOff", 50, 4)],
            now(),
        );
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].health, found[0].warnings), (Some(Health::Failed), 4));
        assert_eq!(found[0].reasons, ["BackOff"]);
    }

    fn names(found: &[Attention]) -> Vec<(&str, &str)> {
        found
            .iter()
            .map(|a| (a.kind.as_str(), a.object.name.as_str()))
            .collect()
    }

    #[test]
    fn gives_new_workloads_time_to_start() {
        let made = "2026-10-28T07:59:00Z";
        let deployments: Vec<Deployment> = vec![
            from(json!({ "metadata": meta("new", "d1", None, made),
                "spec": { "replicas": 1, "selector": {}, "template": {} },
                "status": { "replicas": 1, "updatedReplicas": 1 } })),
            from(json!({ "metadata": meta("stuck", "d2", None, made),
                "spec": { "replicas": 1, "selector": {}, "template": {} },
                "status": { "replicas": 1, "updatedReplicas": 1, "conditions": [{ "type": "Progressing",
                    "status": "False", "reason": "ProgressDeadlineExceeded" }] } })),
        ];
        let set = |name: &str, created: &str| -> StatefulSet {
            from(json!({ "metadata": meta(name, name, None, created),
                "spec": { "replicas": 1, "selector": {}, "serviceName": name, "template": {} },
                "status": { "replicas": 1, "updatedReplicas": 1, "currentRevision": "r1", "updateRevision": "r1" } }))
        };
        let stateful_sets = [set("db-new", made), set("db-old", "2026-10-28T07:00:00Z")];
        let daemon_sets: Vec<DaemonSet> = vec![from(json!({ "metadata": meta("agent", "ds", None, made),
            "spec": { "selector": {}, "template": {} },
            "status": { "desiredNumberScheduled": 2, "currentNumberScheduled": 2, "numberMisscheduled": 0,
                "numberReady": 0, "updatedNumberScheduled": 2 } }))];
        let objects = Objects {
            deployments: &deployments,
            stateful_sets: &stateful_sets,
            daemon_sets: &daemon_sets,
            ..Default::default()
        };
        let found = gather(&objects, &Owners::default(), &[], now());
        assert_eq!(
            names(&found),
            [("Deployment", "stuck"), ("StatefulSet", "db-old")]
        );
    }

    #[test]
    fn reports_every_failed_job_of_a_controller_other_than_a_cron_job() {
        let job = |name: &str| -> Job {
            from(
                json!({ "metadata": meta(name, name, Some(("Workflow", "wf")), "2026-10-28T07:00:00Z"),
                "status": { "conditions": [{ "type": "Failed", "status": "True", "reason": "BackoffLimitExceeded" }] } }),
            )
        };
        let jobs = [job("step-a"), job("step-b")];
        let objects = Objects {
            jobs: &jobs,
            ..Default::default()
        };
        let found = gather(&objects, &Owners::default(), &[], now());
        assert_eq!(names(&found), [("Job", "step-a"), ("Job", "step-b")]);
    }

    #[test]
    fn forgets_failures_of_a_day_ago() {
        let job = |name: &str, failed: &str| -> Job {
            from(
                json!({ "metadata": meta(name, name, None, "2026-10-26T07:00:00Z"),
                "status": { "conditions": [{ "type": "Failed", "status": "True", "lastTransitionTime": failed }] } }),
            )
        };
        let jobs = [
            job("migrate-12", "2026-10-26T07:05:00Z"),
            job("migrate-13", "2026-10-28T07:05:00Z"),
        ];
        let ended = |name: &str, at: &str| -> Pod {
            from(
                json!({ "metadata": meta(name, name, None, "2026-10-26T07:00:00Z"),
                "status": { "phase": "Failed", "containerStatuses": [{ "name": "app", "image": "i", "imageID": "",
                    "ready": false, "restartCount": 0, "state": { "terminated": { "exitCode": 1, "finishedAt": at } } }] } }),
            )
        };
        let pods = [
            ended("debug-old", "2026-10-26T08:00:00Z"),
            ended("debug-new", "2026-10-28T07:30:00Z"),
        ];
        let objects = Objects {
            pods: &pods,
            jobs: &jobs,
            ..Default::default()
        };
        let found = gather(&objects, &Owners::default(), &[], now());
        assert_eq!(names(&found), [("Pod", "debug-new"), ("Job", "migrate-13")]);
    }

    #[test]
    fn finds_nodes_and_claims_in_trouble() {
        let node = |name: &str, unschedulable: bool, pressure: &str| -> Node {
            from(
                json!({ "metadata": { "name": name }, "spec": { "unschedulable": unschedulable },
                "status": { "conditions": [{ "type": "Ready", "status": "True" },
                    { "type": "MemoryPressure", "status": pressure }] } }),
            )
        };
        let nodes = [
            node("cordoned", true, "False"),
            node("short", false, "True"),
            node("cordoned-and-short", true, "True"),
        ];
        let claim = |name: &str, created: &str, phase: &str| -> PersistentVolumeClaim {
            from(json!({ "metadata": meta(name, name, None, created), "status": { "phase": phase } }))
        };
        let claims = [
            claim("lost", "2026-10-28T07:00:00Z", "Lost"),
            claim("waiting-long", "2026-10-28T07:00:00Z", "Pending"),
            claim("waiting-new", "2026-10-28T07:59:00Z", "Pending"),
            // No pod uses it yet: its storage class may bind it only for its first pod.
            claim("unused", "2026-10-28T07:00:00Z", "Pending"),
        ];
        let uses = |claim: &str| -> Pod {
            from(
                json!({ "metadata": meta(&format!("uses-{claim}"), claim, None, "2026-10-28T07:59:00Z"),
                "spec": { "containers": [], "volumes": [{ "name": "data", "persistentVolumeClaim": { "claimName": claim } }] },
                "status": { "phase": "Pending" } }),
            )
        };
        let pods = [uses("waiting-long"), uses("waiting-new")];
        let objects = Objects {
            pods: &pods,
            nodes: &nodes,
            claims: &claims,
            ..Default::default()
        };
        let found = gather(&objects, &Owners::default(), &[], now());
        assert_eq!(
            names(&found),
            [
                ("PersistentVolumeClaim", "lost"),
                ("Node", "cordoned-and-short"),
                ("Node", "short"),
                ("PersistentVolumeClaim", "waiting-long"),
            ]
        );
        assert_eq!(found[2].state, "MemoryPressure");
    }

    #[test]
    fn keeps_the_same_order_between_refreshes() {
        let failing = |namespace: &str, i: usize| -> Pod {
            let mut pod = pod(
                &format!("p{i:02}"),
                None,
                json!({ "phase": "Failed", "reason": "Evicted" }),
            );
            pod.metadata.namespace = Some(namespace.into());
            pod.metadata.uid = Some(format!("{namespace}-{i}"));
            pod
        };
        let pods: Vec<Pod> = (0..15).flat_map(|i| [failing("b", i), failing("a", i)]).collect();
        let objects = Objects {
            pods: &pods,
            ..Default::default()
        };
        let first = gather(&objects, &Owners::default(), &[], now());
        assert_eq!(first.len(), ENTRIES);
        let place = |a: &Attention| (a.object.namespace.clone().unwrap(), a.object.name.clone());
        assert_eq!(place(&first[0]), ("a".into(), "p00".into()));
        assert_eq!(place(&first[14]), ("a".into(), "p14".into()));
        assert_eq!(place(&first[15]), ("b".into(), "p00".into()));
        for _ in 0..5 {
            assert_eq!(gather(&objects, &Owners::default(), &[], now()), first);
        }
    }

    #[test]
    fn orders_warnings_by_when_they_were_seen() {
        let mut early = warning("early", "BackOff", 0, 1);
        early.event.last_seen = Some("2026-10-28T07:59:59.9Z".into());
        let mut late = warning("late", "BackOff", 0, 1);
        late.event.last_seen = Some("2026-10-28T07:59:59.95Z".into());
        let found = gather(&Objects::default(), &Owners::default(), &[early, late], now());
        assert_eq!(names(&found), [("Pod", "late"), ("Pod", "early")]);
    }
}
