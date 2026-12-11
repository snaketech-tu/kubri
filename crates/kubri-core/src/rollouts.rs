//! Rollouts in progress, for the overview: Deployments and StatefulSets whose pods are not all
//! of their current version yet.

use k8s_openapi::api::apps::v1::{DaemonSet, Deployment, StatefulSet};
use serde::Serialize;

use crate::ObjectRef;
use crate::attention::object_of;

/// Rollouts the overview lists, at most.
const ROLLOUTS: usize = 10;

#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Rollout {
    /// `Deployment` or `StatefulSet`.
    pub kind: String,
    pub object: ObjectRef,
    /// The pods it should have.
    pub desired: i32,
    /// Its pods of the new version.
    pub updated: i32,
    pub ready: i32,
    /// It made no progress for longer than its deadline.
    pub stuck: bool,
}

/// The rollouts in progress, stuck ones first.
pub(crate) fn gather(deployments: &[Deployment], stateful_sets: &[StatefulSet]) -> Vec<Rollout> {
    let mut all: Vec<Rollout> = deployments
        .iter()
        .filter_map(deployment)
        .chain(stateful_sets.iter().filter_map(stateful_set))
        .collect();
    all.sort_by(|a, b| {
        b.stuck
            .cmp(&a.stuck)
            .then_with(|| a.object.namespace.cmp(&b.object.namespace))
            .then_with(|| a.object.name.cmp(&b.object.name))
    });
    all.truncate(ROLLOUTS);
    all
}

/// A Deployment rolls out while it has not seen its latest change, or old pods remain. A paused
/// one does not: it stays half done until someone resumes it, and never gets stuck either.
fn deployment(d: &Deployment) -> Option<Rollout> {
    if d.spec.paused == Some(true) {
        return None;
    }
    let desired = d.spec.replicas.unwrap_or(1);
    let status = d.status.as_ref()?;
    let updated = status.updated_replicas.unwrap_or(0);
    let unseen = d.metadata.generation > status.observed_generation;
    let rolling = unseen || updated < desired || status.replicas.unwrap_or(0) > updated;
    if desired == 0 || !rolling {
        return None;
    }
    let stuck = status.conditions.iter().flatten().any(|c| {
        c.type_.as_deref() == Some("Progressing") && c.reason.as_deref() == Some("ProgressDeadlineExceeded")
    });
    Some(Rollout {
        kind: "Deployment".into(),
        object: object_of(d),
        desired,
        updated,
        ready: status.ready_replicas.unwrap_or(0),
        stuck,
    })
}

/// A StatefulSet rolls out while some pods are of an older revision. With `OnDelete` they
/// change only when someone deletes them, so that is no rollout in progress; pods below a
/// partition keep the older revision on purpose. Once all are of the new one, the current
/// revision is the new one, and a pod that is missing then is no rollout either.
fn stateful_set(s: &StatefulSet) -> Option<Rollout> {
    let spec = &s.spec;
    let desired = spec.replicas.unwrap_or(1);
    let status = s.status.as_ref()?;
    let strategy = spec.update_strategy.as_ref();
    let on_delete = strategy.and_then(|u| u.type_.as_deref()) == Some("OnDelete");
    let partition = strategy
        .and_then(|u| u.rolling_update.as_ref())
        .and_then(|r| r.partition)
        .unwrap_or(0);
    let updated = status.updated_replicas.unwrap_or(0);
    let unseen = s.metadata.generation > status.observed_generation;
    let new_revision = status.update_revision.is_some() && status.update_revision != status.current_revision;
    let behind = new_revision && updated < (desired - partition).max(0);
    if desired == 0 || on_delete || !(unseen || behind) {
        return None;
    }
    Some(Rollout {
        kind: "StatefulSet".into(),
        object: object_of(s),
        desired,
        updated,
        ready: status.ready_replicas.unwrap_or(0),
        stuck: false,
    })
}

/// Whether a Deployment is on its way to a new version and has not got stuck.
pub(crate) fn deployment_rolls(d: &Deployment) -> bool {
    deployment(d).is_some_and(|r| !r.stuck)
}

pub(crate) fn stateful_set_rolls(s: &StatefulSet) -> bool {
    stateful_set(s).is_some()
}

/// With `OnDelete`, a DaemonSet's pods change only when someone deletes them.
pub(crate) fn daemon_set_rolls(d: &DaemonSet) -> bool {
    let strategy = d.spec.update_strategy.as_ref();
    let on_delete = strategy.and_then(|u| u.type_.as_deref()) == Some("OnDelete");
    !on_delete
        && d.status
            .as_ref()
            .is_some_and(|s| s.updated_number_scheduled.unwrap_or(0) < s.desired_number_scheduled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn from<T: serde::de::DeserializeOwned>(value: serde_json::Value) -> T {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn finds_rollouts_in_progress() {
        let deployment = |name: &str, status: serde_json::Value| -> Deployment {
            from(
                json!({ "metadata": { "name": name, "namespace": "shop", "generation": 2 },
                "spec": { "replicas": 3, "selector": {}, "template": {} }, "status": status }),
            )
        };
        let deployments = [
            deployment(
                "done",
                json!({ "observedGeneration": 2, "replicas": 3, "updatedReplicas": 3, "readyReplicas": 3 }),
            ),
            deployment(
                "rolling",
                json!({ "observedGeneration": 2, "replicas": 4, "updatedReplicas": 2, "readyReplicas": 3 }),
            ),
            deployment(
                "stuck",
                json!({ "observedGeneration": 2, "replicas": 3, "updatedReplicas": 1, "readyReplicas": 2,
                "conditions": [{ "type": "Progressing", "status": "False", "reason": "ProgressDeadlineExceeded" }] }),
            ),
            deployment(
                "unseen",
                json!({ "observedGeneration": 1, "replicas": 3, "updatedReplicas": 3, "readyReplicas": 3 }),
            ),
        ];
        let mut paused = deployments[1].clone();
        paused.spec.paused = Some(true);
        assert!(!deployment_rolls(&paused));
        let set = |strategy: &str| -> StatefulSet {
            from(
                json!({ "metadata": { "name": format!("db-{strategy}"), "namespace": "shop" },
                "spec": { "replicas": 3, "selector": {}, "serviceName": "db", "template": {},
                    "updateStrategy": { "type": strategy } },
                "status": { "replicas": 3, "updatedReplicas": 1, "readyReplicas": 3,
                    "currentRevision": "db-1", "updateRevision": "db-2" } }),
            )
        };
        let sets = [set("RollingUpdate"), set("OnDelete")];
        let found = gather(&deployments, &sets);
        let names: Vec<&str> = found.iter().map(|r| r.object.name.as_str()).collect();
        assert_eq!(names, ["stuck", "db-RollingUpdate", "rolling", "unseen"]);
        assert_eq!((found[2].desired, found[2].updated, found[2].ready), (3, 2, 3));
        assert!(deployment_rolls(&deployments[1]));
        assert!(!deployment_rolls(&deployments[2]));
    }

    fn stateful_set(spec: serde_json::Value, status: serde_json::Value) -> StatefulSet {
        from(json!({ "metadata": { "name": "db", "namespace": "shop" }, "spec": spec, "status": status }))
    }

    #[test]
    fn leaves_partitioned_and_finished_stateful_sets_alone() {
        let spec = |partition: i32| {
            json!({ "replicas": 3, "selector": {}, "serviceName": "db", "template": {},
                "updateStrategy": { "type": "RollingUpdate", "rollingUpdate": { "partition": partition } } })
        };
        let status = |updated: i32, current: &str| {
            json!({ "replicas": 3, "updatedReplicas": updated, "readyReplicas": 3,
                "currentRevision": current, "updateRevision": "db-2" })
        };
        // Pods 1 and 2 are updated; pod 0 stays below the partition on purpose.
        assert!(!stateful_set_rolls(&stateful_set(spec(1), status(2, "db-1"))));
        assert!(stateful_set_rolls(&stateful_set(spec(1), status(1, "db-1"))));
        // All of the new revision, one pod missing: not a rollout.
        assert!(!stateful_set_rolls(&stateful_set(spec(0), status(2, "db-2"))));
        let none: serde_json::Value =
            json!({ "replicas": 0, "selector": {}, "serviceName": "db", "template": {} });
        assert!(!stateful_set_rolls(&stateful_set(none, status(0, "db-1"))));
    }

    #[test]
    fn a_deployment_scaled_to_zero_does_not_roll() {
        let d: Deployment = from(json!({ "metadata": { "name": "web", "generation": 2 },
            "spec": { "replicas": 0, "selector": {}, "template": {} },
            "status": { "observedGeneration": 1, "replicas": 1, "updatedReplicas": 0 } }));
        assert!(gather(&[d], &[]).is_empty());
    }

    #[test]
    fn a_daemon_set_updated_on_delete_does_not_roll() {
        let set = |strategy: &str| -> DaemonSet {
            from(json!({ "metadata": { "name": "agent" },
                "spec": { "selector": {}, "template": {}, "updateStrategy": { "type": strategy } },
                "status": { "desiredNumberScheduled": 3, "currentNumberScheduled": 3, "numberMisscheduled": 0,
                    "numberReady": 3, "updatedNumberScheduled": 1 } }))
        };
        assert!(daemon_set_rolls(&set("RollingUpdate")));
        assert!(!daemon_set_rolls(&set("OnDelete")));
    }
}
