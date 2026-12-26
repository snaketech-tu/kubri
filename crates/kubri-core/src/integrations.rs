//! Tools many clusters run, found without setup: Prometheus, Grafana and Loki by their
//! Services, Flux, Argo CD and cert-manager by their API groups.
//!
//! Kubri reaches a Service through the API server's service proxy, with the kubeconfig's
//! credentials, so nothing needs to be exposed or port-forwarded. A URL in the context's
//! settings takes the place of what was found.

use std::collections::BTreeMap;
use std::time::Duration;

use kube::{Api, Client};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::prometheus::{self, Charts, Limits, Marker, Range, Subject};
use crate::{ChangeKind, Error, ObjectRef, Result, grafana};

mod dashboards;
mod detect;
mod endpoint;

use dashboards::grafana_settings;
pub(crate) use detect::detect;
use endpoint::browser_only;
pub use endpoint::{BrowserOnly, Endpoint};

const TIMEOUT: Duration = Duration::from_secs(30);

/// Where a tool is reached: the turned-off value in the settings, a URL, or a Service.
pub const OFF: &str = "off";

/// The URLs a context's settings give for its tools; empty finds them, `off` turns them off.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct IntegrationSettings {
    pub prometheus: String,
    pub grafana: String,
    /// A Grafana service account token, sent to a Grafana given by URL. Kept in its own file,
    /// never in `settings.json`.
    pub grafana_token: String,
    pub loki: String,
    /// The Loki data source in Grafana for logs in Explore, by UID or name; found when empty.
    pub grafana_logs: String,
    /// The label template whose names the logs use, by name; empty for the usual names.
    pub labels: String,
    /// Grafana dashboards given by their address, for a Grafana whose list Kubri cannot read,
    /// such as one behind a client certificate.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub dashboards: Vec<String>,
    /// Values every dashboard gets for the variables it has, such as `cluster` in a Grafana
    /// shared by several clusters.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    #[ts(as = "Option<BTreeMap<String, String>>", optional)]
    pub grafana_variables: BTreeMap<String, String>,
}

impl IntegrationSettings {
    pub(crate) fn normalized(mut self) -> Result<Self> {
        for (name, url) in [
            ("Prometheus", &mut self.prometheus),
            ("Grafana", &mut self.grafana),
            ("Loki", &mut self.loki),
        ] {
            *url = url.trim().trim_end_matches('/').to_owned();
            if url.eq_ignore_ascii_case(OFF) {
                *url = OFF.to_owned();
            } else if !url.is_empty() {
                Endpoint::from_url(url).map_err(|e| Error::Unsupported(format!("{name}: {e}")))?;
            }
        }
        self.grafana_token = self.grafana_token.trim().to_owned();
        self.grafana_logs = self.grafana_logs.trim().to_owned();
        self.labels = self.labels.trim().to_owned();
        self.dashboards = self.pasted_dashboards()?;
        self.grafana_variables = std::mem::take(&mut self.grafana_variables)
            .into_iter()
            .map(|(name, value)| {
                let name = name.trim();
                (
                    name.strip_prefix("var-").unwrap_or(name).to_owned(),
                    value.trim().to_owned(),
                )
            })
            .filter(|(name, _)| !name.is_empty())
            .collect();
        Ok(self)
    }

    /// The pasted dashboards, each once, after checking that each is a dashboard's address.
    /// Only its UID and query are used, on the Grafana Kubri reaches, so an address copied
    /// through another host name works too and a link never opens somewhere else.
    fn pasted_dashboards(&self) -> Result<Vec<String>> {
        let mut kept: Vec<String> = Vec::new();
        for address in self.dashboards.iter().map(|d| d.trim()).filter(|d| !d.is_empty()) {
            if crate::grafana::pasted(address).is_none() {
                return Err(Error::Unsupported(format!(
                    "`{address}` is not the address of a Grafana dashboard; copy it from the dashboard in Grafana"
                )));
            }
            if !kept.iter().any(|k| k == address) {
                kept.push(address.to_owned());
            }
        }
        Ok(kept)
    }
}

/// One tool and how it was found.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Integration {
    /// `prometheus`, `grafana`, `loki`, `alertmanager`, `flux`, `argocd` or `certManager`.
    #[ts(type = "'prometheus' | 'grafana' | 'loki' | 'alertmanager' | 'flux' | 'argocd' | 'certManager'")]
    pub id: String,
    pub name: String,
    /// Where Kubri reaches it, for the tools it talks to.
    pub endpoint: Option<Endpoint>,
    /// `found`, `settings` (the URL in the settings), `off` or `missing`.
    pub source: String,
    /// The version it reported, when asked.
    pub version: Option<String>,
    /// Why it cannot be used, when it was found but did not answer.
    pub error: Option<String>,
    /// Why it did not answer Kubri when it wants a client certificate or a sign-in, which the
    /// browser has: links to it still work.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub browser_only: Option<BrowserOnly>,
    /// For Grafana, the Loki data source its logs in Explore come from, by name, as found in
    /// Grafana when the settings name none.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub logs_source: Option<String>,
}

/// What the cluster runs, as the integrations page shows it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Integrations {
    pub items: Vec<Integration>,
}

impl Integrations {
    pub fn get(&self, id: &str) -> Option<&Integration> {
        self.items.iter().find(|i| i.id == id)
    }

    /// The endpoint of a tool Kubri talks to, if it is there and on.
    pub fn endpoint(&self, id: &str) -> Option<&Endpoint> {
        self.get(id).and_then(|i| i.endpoint.as_ref())
    }

    pub fn has(&self, id: &str) -> bool {
        self.get(id)
            .is_some_and(|i| i.source == "found" || i.source == "settings")
    }
}

/// Where a tool tells its version, which also shows that it answers.
fn version_path(id: &str) -> Option<&'static str> {
    match id {
        "prometheus" => Some("/api/v1/status/buildinfo"),
        "grafana" => Some("/api/health"),
        "loki" => Some("/loki/api/v1/status/buildinfo"),
        "alertmanager" => Some("/api/v2/status"),
        "argocd" => Some("/api/version"),
        _ => None,
    }
}

/// Asks each tool Kubri talks to for its version, which also shows that it answers. A Service
/// that answers only over the other scheme than the one expected is marked so, for the
/// browser's port-forward too.
pub(crate) async fn probe(client: &Client, integrations: &mut Integrations, grafana_token: Option<&str>) {
    let checks = integrations.items.iter().map(|item| {
        let path = version_path(&item.id);
        let token = (item.id == "grafana").then_some(grafana_token).flatten();
        let endpoint = item.endpoint.clone();
        async move {
            let (endpoint, path) = endpoint.zip(path)?;
            Some(match endpoint.fetch(client, path, token).await {
                Ok((text, scheme)) => {
                    let answer: Value = serde_json::from_str(&text).unwrap_or_default();
                    // Prometheus and Loki, Grafana, Alertmanager, Argo CD.
                    let version = answer
                        .pointer("/data/version")
                        .or_else(|| answer.get("version"))
                        .or_else(|| answer.pointer("/versionInfo/version"))
                        .or_else(|| answer.get("Version"))
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    Ok((version, scheme))
                }
                Err(err) => Err(err.to_string()),
            })
        }
    });
    let answers = futures::future::join_all(checks).await;
    for (item, answer) in integrations.items.iter_mut().zip(answers) {
        match answer {
            Some(Ok((version, scheme))) => {
                item.version = version;
                if let (Some(tls), Some(Endpoint::Service { https, .. })) = (scheme, item.endpoint.as_mut()) {
                    *https = tls;
                }
            }
            Some(Err(err)) => {
                item.browser_only = browser_only(&err);
                item.error = Some(err);
            }
            None => {}
        }
    }
}

/// The containers' requests and limits added up, in millicores and bytes; a sum is only
/// known when every container sets it.
fn pod_spec_limits(spec: &Value) -> (Limits, Limits) {
    let containers = spec
        .get("containers")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let total = |kind: &str, resource: &str, factor: f64| {
        containers
            .iter()
            .map(|c| {
                c.pointer(&format!("/resources/{kind}/{resource}"))
                    .and_then(Value::as_str)
                    .and_then(crate::parse_quantity)
            })
            .sum::<Option<f64>>()
            .filter(|_| !containers.is_empty())
            .map(|v| v * factor)
    };
    (
        Limits {
            cpu: total("requests", "cpu", 1000.0),
            memory: total("requests", "memory", 1.0),
        },
        Limits {
            cpu: total("limits", "cpu", 1000.0),
            memory: total("limits", "memory", 1.0),
        },
    )
}

fn timestamp(value: Option<&Value>) -> Option<f64> {
    let text = value?.as_str()?;
    let at: k8s_openapi::jiff::Timestamp = text.parse().ok()?;
    Some(at.as_millisecond() as f64 / 1000.0)
}

/// When a pod's containers last ended, as markers: a restart shows where it happened.
fn restart_markers(pod: &Value) -> Vec<Marker> {
    let statuses = pod
        .pointer("/status/containerStatuses")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    statuses
        .iter()
        .filter_map(|s| {
            let ended = s.pointer("/lastState/terminated")?;
            let at = timestamp(ended.get("finishedAt"))?;
            let reason = ended.get("reason").and_then(Value::as_str).unwrap_or("ended");
            let name = s.get("name").and_then(Value::as_str).unwrap_or_default();
            Some(Marker {
                at,
                label: format!("{name} restarted ({reason})"),
            })
        })
        .collect()
}

/// Why a member of a team cannot give a tool's URL.
pub(crate) const NO_TEAM_URL: &str = "On a Kubri shared by a team, the server asks a tool given by URL with its own access, so only the server's settings file can name one. Leave the URL empty to find the tool in the cluster, or name its Service.";

/// Why a member of a team cannot set or remove the Grafana token.
pub(crate) const NO_TEAM_TOKEN: &str = "On a Kubri shared by a team, the server signs in to Grafana with its token for everyone, so only the server's settings can set or remove it.";

/// Why a member of a team cannot ask Loki their own query.
pub(crate) const NO_TEAM_LOGQL: &str = "On a Kubri shared by a team, Loki answers with the server's access, so Kubri asks it only for the logs of the object you opened, not for a query of your own.";

impl crate::Kubri {
    /// The tools the cluster runs, found once per connection; `fresh` looks again and asks
    /// each tool whether it answers.
    pub async fn integrations(&self, fresh: bool) -> Result<Integrations> {
        let session = self.session().await?;
        let settings = self.settings().context(&session.info.context).integrations;
        let mut cached = session.integrations.lock().await;
        // Changed settings count as looking again.
        if let Some((_, found)) = cached.as_ref().filter(|(used, _)| !fresh && *used == settings) {
            return Ok(found.clone());
        }
        let mut found = detect(&session.client, &session.resources, &settings).await;
        if fresh {
            let token = Some(settings.grafana_token.as_str()).filter(|t| !t.is_empty());
            probe(&session.proxy_client, &mut found, token).await;
            if settings.grafana_logs.is_empty()
                && let Some(grafana) = found.items.iter_mut().find(|i| i.id == "grafana")
                && grafana.error.is_none()
                && let Some(endpoint) = &grafana.endpoint
            {
                grafana.logs_source = grafana_settings(&session.proxy_client, endpoint, token)
                    .await
                    .and_then(|settings| grafana::loki_source_name(&settings));
            }
        }
        *cached = Some((settings, found.clone()));
        Ok(found)
    }

    /// Where Prometheus is, or why there is none to ask.
    async fn prometheus(&self) -> Result<Endpoint> {
        self.integrations(false)
            .await?
            .endpoint("prometheus")
            .cloned()
            .ok_or_else(|| {
                Error::Unsupported("no Prometheus found; give its URL on the integrations page".into())
            })
    }

    /// Charts of a pod, workload or node over `range`, from Prometheus.
    pub async fn charts(&self, target: &ObjectRef, range: Range) -> Result<Charts> {
        let session = self.object_session(target).await?;
        let endpoint = self.prometheus().await?;
        let info = session.info_for(&target.resource)?;
        let kind = info.kind.clone();
        let object = serde_json::to_value(
            session
                .api(&target.resource, target.namespace.as_deref())?
                .get(&target.name)
                .await?,
        )?;
        let namespace = target.namespace.clone().unwrap_or_default();
        let mut markers = Vec::new();
        let (subject, requests, limits) = match (target.resource.group.as_str(), kind.as_str()) {
            ("", "Pod") => {
                markers = restart_markers(&object);
                // Request and limit lines only fit a chart with one line.
                let spec = object.get("spec").cloned().unwrap_or_default();
                let single = spec
                    .get("containers")
                    .and_then(Value::as_array)
                    .is_some_and(|c| c.len() == 1);
                let (requests, limits) = if single {
                    pod_spec_limits(&spec)
                } else {
                    Default::default()
                };
                (
                    Subject::Pod {
                        namespace,
                        name: target.name.clone(),
                    },
                    requests,
                    limits,
                )
            }
            ("", "Node") => {
                let allocatable = Limits {
                    cpu: object
                        .pointer("/status/allocatable/cpu")
                        .and_then(Value::as_str)
                        .and_then(crate::parse_quantity)
                        .map(|c| c * 1000.0),
                    memory: object
                        .pointer("/status/allocatable/memory")
                        .and_then(Value::as_str)
                        .and_then(crate::parse_quantity),
                };
                (
                    Subject::Node {
                        name: target.name.clone(),
                    },
                    allocatable,
                    Limits::default(),
                )
            }
            ("apps", "Deployment" | "StatefulSet" | "DaemonSet" | "ReplicaSet")
            | ("batch", "Job" | "CronJob") => {
                let template = if kind == "CronJob" {
                    object.pointer("/spec/jobTemplate/spec/template/spec")
                } else {
                    object.pointer("/spec/template/spec")
                };
                let (requests, limits) = template.map(pod_spec_limits).unwrap_or_default();
                markers = self.rollouts(&session, &kind, &object).await;
                (
                    Subject::Workload {
                        kind: kind.clone(),
                        namespace,
                        name: target.name.clone(),
                    },
                    requests,
                    limits,
                )
            }
            ("", "Namespace") => (
                Subject::Namespace {
                    namespace: Some(target.name.clone()),
                },
                Limits::default(),
                Limits::default(),
            ),
            _ => {
                return Err(Error::Unsupported(format!(
                    "Kubri draws charts for pods, workloads, nodes and namespaces, not for a {kind}"
                )));
            }
        };
        self.recorded_markers(&session.info.context, &kind, &object, &range, &mut markers);
        prometheus::charts(
            &session.proxy_client,
            &endpoint,
            &subject,
            range,
            requests,
            limits,
            markers,
        )
        .await
    }

    /// Changes from the change history in `range`: for a workload or node its own, for a
    /// namespace those that start new pods. Rollouts already marked from ReplicaSets are not
    /// marked twice.
    fn recorded_markers(
        &self,
        context: &str,
        kind: &str,
        object: &Value,
        range: &Range,
        markers: &mut Vec<Marker>,
    ) {
        let Ok(store) = self.history_store() else {
            return;
        };
        let (start, end, _) = range.resolve();
        let text = |path: &str| object.pointer(path).and_then(Value::as_str).map(str::to_owned);
        let mut query = crate::HistoryQuery {
            context: Some(context.to_owned()),
            since: Some((start * 1000.0) as i64),
            until: Some((end * 1000.0) as i64),
            limit: Some(200),
            ..Default::default()
        };
        match kind {
            "Pod" => return,
            "Namespace" => {
                query.namespace = text("/metadata/name");
                query.changes = vec![
                    ChangeKind::Image,
                    ChangeKind::Restarted,
                    ChangeKind::Rollout,
                    ChangeKind::Scaled,
                    ChangeKind::Data,
                ];
            }
            _ => query.uid = text("/metadata/uid"),
        }
        let Ok((entries, _)) = store.query(context, &query) else {
            return;
        };
        let from_replica_sets = markers.clone();
        for entry in entries.iter().filter(|e| e.change != ChangeKind::Warning) {
            let at = entry.at as f64 / 1000.0;
            let starts_pods = matches!(
                entry.change,
                ChangeKind::Image | ChangeKind::Restarted | ChangeKind::Rollout
            );
            if starts_pods && from_replica_sets.iter().any(|m| (m.at - at).abs() < 120.0) {
                continue;
            }
            let label = if kind == "Namespace" {
                format!("{} {}: {}", entry.kind, entry.name, entry.summary)
            } else {
                entry.summary.clone()
            };
            markers.push(Marker { at, label });
        }
        markers.sort_by(|a, b| a.at.total_cmp(&b.at));
    }

    /// When a workload rolled out a new revision: its ReplicaSets or ControllerRevisions.
    async fn rollouts(&self, session: &crate::Session, kind: &str, object: &Value) -> Vec<Marker> {
        let uid = object
            .pointer("/metadata/uid")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let namespace = object
            .pointer("/metadata/namespace")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let owned: Vec<Value> = match kind {
            "Deployment" => {
                let api: Api<k8s_openapi::api::apps::v1::ReplicaSet> =
                    Api::namespaced(session.client.clone(), namespace);
                crate::typed::list(api)
                    .await
                    .map(|items| {
                        items
                            .into_iter()
                            .filter_map(|i| serde_json::to_value(i).ok())
                            .collect()
                    })
                    .unwrap_or_default()
            }
            "StatefulSet" | "DaemonSet" => {
                let api: Api<k8s_openapi::api::apps::v1::ControllerRevision> =
                    Api::namespaced(session.client.clone(), namespace);
                crate::typed::list(api)
                    .await
                    .map(|items| {
                        items
                            .into_iter()
                            .filter_map(|i| serde_json::to_value(i).ok())
                            .collect()
                    })
                    .unwrap_or_default()
            }
            _ => Vec::new(),
        };
        let mut markers: Vec<Marker> = owned
            .iter()
            .filter(|o| {
                o.pointer("/metadata/ownerReferences")
                    .and_then(Value::as_array)
                    .is_some_and(|refs| {
                        refs.iter()
                            .any(|r| r.get("uid").and_then(Value::as_str) == Some(uid))
                    })
            })
            .filter_map(|o| {
                let at = timestamp(o.pointer("/metadata/creationTimestamp"))?;
                let revision = o
                    .pointer("/metadata/annotations/deployment.kubernetes.io~1revision")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .or_else(|| o.get("revision").map(|r| r.to_string()));
                Some(Marker {
                    at,
                    label: revision.map_or_else(|| "Rollout".to_owned(), |r| format!("Revision {r}")),
                })
            })
            .collect();
        markers.sort_by(|a, b| a.at.total_cmp(&b.at));
        markers
    }

    /// CPU and memory of a namespace, or the cluster, over `range`, for the overview's trends.
    pub async fn usage_history(&self, namespace: Option<&str>, range: Range) -> Result<Charts> {
        let session = self.session().await?;
        let endpoint = self.prometheus().await?;
        // On a Kubri shared by a team, a Prometheus given by URL is asked from the server: show
        // a namespace's use, or the cluster's, only to who may list its pods.
        if self.act_as().is_some() && matches!(endpoint, Endpoint::Url { .. }) {
            let pods = crate::ResourceRef {
                group: String::new(),
                version: "v1".into(),
                plural: "pods".into(),
            };
            session
                .ensure_granted(crate::AccessCheck::new("list", &pods, namespace))
                .await?;
        }
        let subject = Subject::Namespace {
            namespace: namespace.map(str::to_owned),
        };
        let mut charts = prometheus::charts(
            &session.proxy_client,
            &endpoint,
            &subject,
            range,
            Limits::default(),
            Limits::default(),
            Vec::new(),
        )
        .await?;
        charts.charts.retain(|c| c.id == "cpu" || c.id == "memory");
        charts.missing.retain(|m| m == "CPU" || m == "Memory");
        Ok(charts)
    }

    /// Runs a PromQL query over a range, for agents and the query field.
    pub async fn prometheus_query(&self, query: &str, range: Range) -> Result<Vec<prometheus::Series>> {
        let session = self.session().await?;
        let endpoint = self.prometheus().await?;
        let results =
            prometheus::query_range(&session.proxy_client, &endpoint, query, range.resolve()).await?;
        Ok(results
            .into_iter()
            .map(|(labels, points)| prometheus::Series {
                name: if labels.is_empty() {
                    "{}".to_owned()
                } else {
                    format!(
                        "{{{}}}",
                        labels
                            .iter()
                            .map(|(k, v)| format!("{k}=\"{v}\""))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                },
                points,
            })
            .collect())
    }
    /// Where the browser reaches a tool: its URL, or for one on a Service a port-forward to
    /// it, started once and used again.
    pub async fn integration_url(&self, id: &str) -> Result<String> {
        let integrations = self.integrations(false).await?;
        let endpoint = integrations
            .endpoint(id)
            .cloned()
            .ok_or_else(|| Error::Unsupported(format!("{id} is not found in this cluster")))?;
        // A Service may answer only over the other scheme than the one expected, and the
        // browser needs the one it answers.
        let scheme = match (&endpoint, version_path(id)) {
            (Endpoint::Service { .. }, Some(path)) => {
                let session = self.session().await?;
                endpoint
                    .fetch(&session.proxy_client, path, None)
                    .await
                    .ok()
                    .and_then(|(_, scheme)| scheme)
            }
            _ => None,
        };
        let (namespace, name, port, https) = match endpoint {
            Endpoint::Url { url, .. } => return Ok(url),
            Endpoint::Service {
                namespace,
                name,
                port,
                https,
            } => (namespace, name, port, scheme.unwrap_or(https)),
        };
        let context = self.cluster().await.map(|c| c.context).unwrap_or_default();
        let scheme = if https { "https" } else { "http" };
        let running = self.port_forwards().into_iter().find(|f| {
            f.context == context
                && f.target.resource.group.is_empty()
                && f.target.resource.plural == "services"
                && f.target.namespace.as_deref() == Some(namespace.as_str())
                && f.target.name == name
                && f.remote_port == port
        });
        let forward = match running {
            Some(forward) => forward,
            None => {
                self.start_port_forward(crate::PortForwardRequest {
                    target: ObjectRef {
                        context: None,
                        resource: crate::ResourceRef {
                            group: String::new(),
                            version: "v1".into(),
                            plural: "services".into(),
                        },
                        namespace: Some(namespace),
                        name,
                    },
                    remote_port: port,
                    local_port: None,
                    address: None,
                })
                .await?
            }
        };
        Ok(format!("{scheme}://127.0.0.1:{}", forward.local_port))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pasted_dashboards_must_be_dashboards() {
        let with = |grafana: &str, dashboards: &[&str]| IntegrationSettings {
            grafana: grafana.into(),
            dashboards: dashboards.iter().map(|d| d.to_string()).collect(),
            grafana_variables: BTreeMap::from([
                (" var-cluster ".into(), " eu ".into()),
                (" ".into(), "x".into()),
            ]),
            ..Default::default()
        };
        let ok = with(
            "https://grafana.example.com/",
            &[
                " https://grafana.example.com/d/a/pods?var-pod=x ",
                "https://grafana.example.com/d/a/pods?var-pod=x",
                "",
            ],
        )
        .normalized()
        .unwrap();
        assert_eq!(ok.dashboards, ["https://grafana.example.com/d/a/pods?var-pod=x"]);
        assert_eq!(
            ok.grafana_variables,
            BTreeMap::from([("cluster".into(), "eu".into())])
        );
        // Links open on the Grafana Kubri reaches, so another host name of it will do.
        for grafana in ["", "https://grafana.example.com"] {
            assert!(
                with(grafana, &["https://grafana.internal/d/a"])
                    .normalized()
                    .is_ok()
            );
        }
        for wrong in [
            "https://grafana.example.com/dashboards",
            "ftp://grafana.example.com/d/a",
        ] {
            assert!(with("", &[wrong]).normalized().is_err(), "{wrong}");
        }
    }
}
