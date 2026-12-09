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

/// A Deployment rolls out while it has not seen its latest change, or old pods remain.
fn deployment(d: &Deployment) -> Option<Rollout> {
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
/// change only when someone deletes them, so that is no rollout in progress.
fn stateful_set(s: &StatefulSet) -> Option<Rollout> {
    let spec = &s.spec;
    let desired = spec.replicas.unwrap_or(1);
    let status = s.status.as_ref()?;
    let on_delete = spec.update_strategy.as_ref().and_then(|u| u.type_.as_deref()) == Some("OnDelete");
    let updated = status.updated_replicas.unwrap_or(0);
    let unseen = s.metadata.generation > status.observed_generation;
    if desired == 0 || on_delete || !(unseen || updated < desired) {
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

pub(crate) fn daemon_set_rolls(d: &DaemonSet) -> bool {
    d.status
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
        let set = |strategy: &str| -> StatefulSet {
            from(
                json!({ "metadata": { "name": format!("db-{strategy}"), "namespace": "shop" },
                "spec": { "replicas": 3, "selector": {}, "serviceName": "db", "template": {},
                    "updateStrategy": { "type": strategy } },
                "status": { "replicas": 3, "updatedReplicas": 1, "readyReplicas": 3 } }),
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
}
