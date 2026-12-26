//! What Kubri asks Grafana and Loki for: dashboards, links to logs, and log history.

use std::time::Duration;

use k8s_openapi::api::core::v1::{Pod, Service};
use kube::api::ListParams;
use kube::{Api, Client};
use serde_json::Value;

use super::{Endpoint, NO_TEAM_LOGQL};
use crate::{Error, ObjectRef, Result, grafana, loki};

/// Grafana's frontend settings, with its data sources, or `None` when it does not answer in a few
/// seconds: a Grafana that needs a login or a client certificate answers no one but the browser.
pub(super) async fn grafana_settings(
    client: &Client,
    endpoint: &Endpoint,
    token: Option<&str>,
) -> Option<Value> {
    tokio::time::timeout(
        Duration::from_secs(5),
        endpoint.get_json(client, "/api/frontend/settings", token),
    )
    .await
    .ok()?
    .ok()
}

/// How long Grafana's dashboards are kept before Kubri asks again.
const DASHBOARDS_FOR: std::time::Duration = std::time::Duration::from_secs(300);

impl crate::Kubri {
    /// The dashboards of the connected cluster's Grafana, and why Grafana's own list could not
    /// be read if it could not; kept for a few minutes.
    async fn grafana_dashboards(
        &self,
        session: &crate::Session,
    ) -> Result<(Vec<grafana::Dashboard>, Option<String>)> {
        let integrations = self.integrations(false).await?;
        let endpoint = integrations.endpoint("grafana").cloned().ok_or_else(|| {
            Error::Unsupported("no Grafana found; give its URL on the integrations page".into())
        })?;
        let mut cached = session.grafana.lock().await;
        if let Some((at, dashboards, note)) = cached.as_ref()
            && at.elapsed() < DASHBOARDS_FOR
        {
            return Ok((dashboards.clone(), note.clone()));
        }
        let token = self
            .settings()
            .context(&session.info.context)
            .integrations
            .grafana_token;
        let token = Some(token.as_str()).filter(|t| !t.is_empty());
        let (api, mut dashboards) = futures::join!(
            grafana::from_api(&session.proxy_client, &endpoint, token),
            grafana::from_config_maps(&session.client)
        );
        let note = match api {
            Ok(found) => {
                dashboards.splice(0..0, found);
                None
            }
            Err(err) => Some(err.to_string()),
        };
        *cached = Some((std::time::Instant::now(), dashboards.clone(), note.clone()));
        Ok((dashboards, note))
    }

    /// The Grafana dashboards that show `target`, as links with its variables filled in: its
    /// logs in Explore first, then the dashboards Grafana lists, then a search of Grafana for
    /// the object's name.
    pub async fn dashboards(&self, target: &ObjectRef) -> Result<grafana::Dashboards> {
        let session = self.object_session(target).await?;
        let kind = session.info_for(&target.resource)?.kind.clone();
        let namespace = target.namespace.clone().unwrap_or_default();
        let subject = match (target.resource.group.as_str(), kind.as_str()) {
            ("", "Pod") => Some(grafana::Subject::Pod {
                namespace,
                name: target.name.clone(),
            }),
            ("", "Node") => Some(grafana::Subject::Node {
                name: target.name.clone(),
            }),
            ("", "Namespace") => Some(grafana::Subject::Namespace {
                name: target.name.clone(),
            }),
            ("apps", "Deployment" | "StatefulSet" | "DaemonSet" | "ReplicaSet")
            | ("batch", "Job" | "CronJob") => Some(grafana::Subject::Workload {
                kind,
                namespace,
                name: target.name.clone(),
            }),
            _ => None,
        };
        let found = self
            .integrations(false)
            .await
            .is_ok_and(|i| i.endpoint("grafana").is_some());
        if !found {
            return Err(Error::Unsupported(
                "no Grafana found; give its URL on the integrations page".into(),
            ));
        }
        let listed = async {
            match &subject {
                Some(_) => Some(self.grafana_dashboards(&session).await),
                None => None,
            }
        };
        let (logs, listed) = futures::join!(self.grafana_logs(target), listed);
        // Objects outside a namespace, like nodes, have no logs of their own.
        let mut links: Vec<_> = logs.ok().into_iter().collect();
        let mut note = None;
        if let (Some(subject), Some(listed)) = (subject, listed) {
            // Such as a Grafana behind a client certificate, which the browser can still open.
            let (listed, why) = listed.unwrap_or_else(|err| (Vec::new(), Some(err.to_string())));
            let settings = self.settings().context(&session.info.context).integrations;
            // The dashboards given in the settings come first, so they win over listed ones.
            let mut dashboards: Vec<_> = settings
                .dashboards
                .iter()
                .filter_map(|d| grafana::pasted(d))
                .collect();
            dashboards.extend(listed);
            grafana::fix(&mut dashboards, &settings.grafana_variables);
            let found = grafana::links(&dashboards, &subject, &self.loki_labels(&session.info.context));
            // Why Grafana's list could not be read matters only when nothing matched.
            note = why.filter(|_| found.is_empty());
            links.extend(found);
        }
        links.push(grafana::search_link(&target.name));
        Ok(grafana::Dashboards { links, note })
    }

    /// The logs of `target` in Grafana's Explore, from Loki: those of a pod, a workload's pods,
    /// a Service's pods, a namespace, or for any other object those of its namespace.
    pub async fn grafana_logs(&self, target: &ObjectRef) -> Result<grafana::DashboardLink> {
        let session = self.object_session(target).await?;
        let kind = session.info_for(&target.resource)?.kind.clone();
        let endpoint = self.grafana_endpoint().await?;
        let own = (target.resource.group.is_empty() && matches!(kind.as_str(), "Pod" | "Service"))
            || matches!(
                (target.resource.group.as_str(), kind.as_str()),
                ("apps", "Deployment" | "StatefulSet" | "DaemonSet" | "ReplicaSet")
                    | ("batch", "Job" | "CronJob")
            );
        let (title, query) = match target.namespace.as_deref().filter(|n| !n.is_empty()) {
            Some(_) if own => (
                format!("Logs of {} {}", kind.to_ascii_lowercase(), target.name),
                self.loki_query(&session, target, None).await?,
            ),
            Some(namespace) => (
                format!("Logs of namespace {namespace}"),
                loki::namespace_query(namespace, &self.loki_labels(&session.info.context)),
            ),
            None if target.resource.group.is_empty() && kind == "Namespace" => (
                format!("Logs of namespace {}", target.name),
                loki::namespace_query(&target.name, &self.loki_labels(&session.info.context)),
            ),
            None => {
                return Err(Error::Unsupported(format!(
                    "{kind} {} has no logs of its own; open a namespace, pod or workload",
                    target.name
                )));
            }
        };
        let source = self.grafana_loki_source(&session, &endpoint).await;
        Ok(grafana::DashboardLink {
            title,
            folder: "Explore".into(),
            path: grafana::explore_path(source.as_deref(), &query),
            filled: Vec::new(),
        })
    }

    /// The logs of a namespace, or of every namespace for `None`, in Grafana's Explore.
    pub async fn grafana_namespace_logs(&self, namespace: Option<&str>) -> Result<grafana::DashboardLink> {
        let session = self.session().await?;
        let endpoint = self.grafana_endpoint().await?;
        let labels = self.loki_labels(&session.info.context);
        let (title, query) = match namespace {
            Some(namespace) => (
                format!("Logs of namespace {namespace}"),
                loki::namespace_query(namespace, &labels),
            ),
            None => (
                "Logs of every namespace".to_owned(),
                loki::all_namespaces_query(&labels),
            ),
        };
        let source = self.grafana_loki_source(&session, &endpoint).await;
        Ok(grafana::DashboardLink {
            title,
            folder: "Explore".into(),
            path: grafana::explore_path(source.as_deref(), &query),
            filled: Vec::new(),
        })
    }

    /// Where Grafana is, or why there is none to open.
    async fn grafana_endpoint(&self) -> Result<Endpoint> {
        self.integrations(false)
            .await?
            .endpoint("grafana")
            .cloned()
            .ok_or_else(|| {
                Error::Unsupported("no Grafana found; give its URL on the integrations page".into())
            })
    }

    /// The Loki data source to show logs from: the one in the settings, else the one Grafana
    /// says it has, looked up once; `None` leaves it to Grafana's default.
    async fn grafana_loki_source(&self, session: &crate::Session, endpoint: &Endpoint) -> Option<String> {
        let settings = self.settings().context(&session.info.context).integrations;
        if !settings.grafana_logs.is_empty() {
            return Some(settings.grafana_logs);
        }
        let mut cached = session.grafana_logs.lock().await;
        // Asked again once the Grafana or its token changes, as a token may be what it lacked.
        if let Some((asked, with, found)) = cached.as_ref()
            && asked == endpoint
            && *with == settings.grafana_token
        {
            return found.clone();
        }
        let token = Some(settings.grafana_token.as_str()).filter(|t| !t.is_empty());
        let found = grafana_settings(&session.proxy_client, endpoint, token)
            .await
            .and_then(|settings| grafana::loki_source(&settings));
        *cached = Some((endpoint.clone(), settings.grafana_token.clone(), found.clone()));
        found
    }

    /// Log history of a pod, workload or Service from Loki.
    pub async fn loki_logs(&self, request: &loki::LokiRequest) -> Result<loki::LokiLogs> {
        let session = self.object_session(&request.target).await?;
        let endpoint = self
            .integrations(false)
            .await?
            .endpoint("loki")
            .cloned()
            .ok_or_else(|| {
                Error::Unsupported("no Loki found; give its URL on the integrations page".into())
            })?;
        let custom = request.query.as_deref().map(str::trim).filter(|q| !q.is_empty());
        // On a Kubri shared by a team, a Loki given by URL is asked from the server, past the
        // person's own permissions: they get only the logs of the object, and only where
        // Kubernetes lets them read logs.
        let team = self.act_as().is_some() && matches!(endpoint, Endpoint::Url { .. });
        let query = match custom {
            Some(query) if !team => query.to_owned(),
            _ => {
                self.loki_query(&session, &request.target, request.container.as_deref())
                    .await?
            }
        };
        if team {
            if custom.is_some_and(|custom| custom != query) {
                return Err(Error::Unsupported(NO_TEAM_LOGQL.into()));
            }
            let pods = crate::ResourceRef {
                group: String::new(),
                version: "v1".into(),
                plural: "pods".into(),
            };
            let check = crate::AccessCheck::new("get", &pods, request.target.namespace.as_deref())
                .on_subresource("log");
            session.ensure_granted(check).await?;
        }
        let limit = request.limit.unwrap_or(loki::MAX_LINES).clamp(1, loki::MAX_LINES);
        let seconds = request.seconds.clamp(60, 30 * 24 * 3600);
        let labels = self.loki_labels(&session.info.context);
        loki::query(&session.proxy_client, &endpoint, &query, seconds, limit, &labels).await
    }

    /// The LogQL that finds an object's lines: by the names of its pods.
    async fn loki_query(
        &self,
        session: &crate::Session,
        target: &ObjectRef,
        container: Option<&str>,
    ) -> Result<String> {
        let kind = session.info_for(&target.resource)?.kind.clone();
        let namespace = target.namespace.clone().unwrap_or_default();
        let mut selected = None;
        if target.resource.group.is_empty() && kind == "Service" {
            let api: Api<Service> = Api::namespaced(session.client.clone(), &namespace);
            let selector = api.get(&target.name).await?.spec.and_then(|s| s.selector);
            let selector = selector
                .filter(|s| !s.is_empty())
                .ok_or_else(|| Error::Unsupported(format!("Service {} selects no pods", target.name)))?;
            let labels: Vec<String> = selector.iter().map(|(k, v)| format!("{k}={v}")).collect();
            let pods: Api<Pod> = Api::namespaced(session.client.clone(), &namespace);
            let names: Vec<String> = pods
                .list_metadata(&ListParams::default().labels(&labels.join(",")))
                .await?
                .items
                .into_iter()
                .filter_map(|p| p.metadata.name)
                .collect();
            if names.is_empty() {
                return Err(Error::Unsupported(format!(
                    "Service {} selects no pods right now",
                    target.name
                )));
            }
            selected = Some(names);
        }
        Ok(loki::default_query(
            &kind,
            &namespace,
            &target.name,
            selected.as_deref(),
            container,
            &self.loki_labels(&session.info.context),
        ))
    }

    /// The label names the logs of `context` use: those of the template its settings pick.
    fn loki_labels(&self, context: &str) -> loki::Labels {
        let settings = self.settings();
        let picked = settings.context(context).integrations.labels;
        let template = settings.label_templates.iter().find(|t| t.name == picked);
        loki::Labels::from_template(template.filter(|_| !picked.is_empty()))
    }
}
