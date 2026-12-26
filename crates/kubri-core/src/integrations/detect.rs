//! Finding the tools in a cluster: by their Services, or by the API groups they serve.

use k8s_openapi::api::core::v1::{Service, ServicePort};
use k8s_openapi::api::networking::v1::Ingress;
use kube::{Api, Client};

use super::{Endpoint, Integration, IntegrationSettings, Integrations, OFF};
use crate::ResourceInfo;

/// Which of the tools that live on Services a Service could be, best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tool {
    Prometheus,
    Grafana,
    Loki,
    Alertmanager,
    ArgoCd,
}

/// Whether a Service's port speaks TLS, by its name, its app protocol or its number.
fn speaks_tls(port: &ServicePort) -> bool {
    let name = port.name.as_deref().unwrap_or_default();
    let protocol = port
        .app_protocol
        .as_deref()
        .unwrap_or_default()
        .to_ascii_lowercase();
    name == "https"
        || name == "tls"
        || name.starts_with("https-")
        || protocol == "https"
        || protocol.ends_with("/https")
        || matches!(port.port, 443 | 8443)
}

/// What [`score`] reads of a Service.
struct Candidate<'a> {
    name: &'a str,
    /// `app.kubernetes.io/name`, else `app`.
    app: &'a str,
    /// `app.kubernetes.io/component`.
    component: &'a str,
    ports: &'a [ServicePort],
    headless: bool,
}

impl<'a> Candidate<'a> {
    fn of(service: &'a Service) -> Option<Self> {
        let label = |key: &str| {
            service
                .metadata
                .labels
                .as_ref()
                .and_then(|labels| labels.get(key))
                .map(String::as_str)
        };
        let spec = service.spec.as_ref()?;
        Some(Self {
            name: service.metadata.name.as_deref().unwrap_or_default(),
            app: label("app.kubernetes.io/name")
                .or_else(|| label("app"))
                .unwrap_or_default(),
            component: label("app.kubernetes.io/component").unwrap_or_default(),
            ports: spec.ports.as_deref().unwrap_or_default(),
            headless: spec.cluster_ip.as_deref() == Some("None"),
        })
    }

    /// The port of one of these names or numbers, else the only one.
    fn port(&self, names: &[&str], numbers: &[i32]) -> Option<ServicePort> {
        self.ports
            .iter()
            .find(|p| p.name.as_deref().is_some_and(|n| names.contains(&n)) || numbers.contains(&p.port))
            .or_else(|| (self.ports.len() == 1).then(|| &self.ports[0]))
            .filter(|p| u16::try_from(p.port).is_ok())
            .cloned()
    }

    /// Three less for a headless Service, as its port reaches only one pod.
    fn headless_penalty(&self) -> i32 {
        i32::from(self.headless) * 3
    }
}

/// How well a Service fits a tool: higher is better, `None` is not it.
fn score(tool: Tool, service: &Service) -> Option<(i32, ServicePort)> {
    let candidate = Candidate::of(service)?;
    match tool {
        Tool::Prometheus => prometheus_score(&candidate),
        Tool::Grafana => grafana_score(&candidate),
        Tool::Loki => loki_score(&candidate),
        Tool::Alertmanager => alertmanager_score(&candidate),
        Tool::ArgoCd => argocd_score(&candidate),
    }
}

fn prometheus_score(c: &Candidate) -> Option<(i32, ServicePort)> {
    let others = [
        "alertmanager",
        "operator",
        "node-exporter",
        "pushgateway",
        "adapter",
        "kube-state",
        "blackbox",
        "thanos-sidecar",
        "config-reloader",
        // kube-prometheus-stack names all of its Services after itself.
        "grafana",
        "kubelet",
        "coredns",
        "kube-proxy",
        "kube-etcd",
        "kube-scheduler",
        "kube-controller-manager",
    ];
    let name = c.name;
    if others.iter().any(|o| name.contains(o)) {
        return None;
    }
    if c.app != "prometheus" && !name.contains("prometheus") {
        return None;
    }
    let port = c.port(&["http-web", "web", "http"], &[9090, 80])?;
    // kube-prometheus-stack's own Service, then the prometheus chart's, then the operator's
    // headless one.
    let mut score = 10 - c.headless_penalty();
    if name.ends_with("-prometheus") || name == "prometheus" || name == "prometheus-k8s" {
        score += 5;
    }
    if name == "prometheus-server" {
        score += 4;
    }
    Some((score, port))
}

fn grafana_score(c: &Candidate) -> Option<(i32, ServicePort)> {
    let name = c.name;
    let named = c.app == "grafana" || name == "grafana" || name.ends_with("-grafana");
    if !named || name.contains("operator") || name.contains("image-renderer") {
        return None;
    }
    let port = c.port(&["http-web", "service", "http", "grafana"], &[80, 3000])?;
    Some((10 - c.headless_penalty(), port))
}

fn loki_score(c: &Candidate) -> Option<(i32, ServicePort)> {
    let name = c.name;
    let named = c.app == "loki" || name == "loki" || name.starts_with("loki-") || name.ends_with("-loki");
    let skip = [
        "memberlist",
        "headless",
        "canary",
        "cache",
        "write",
        "backend",
        "ingester",
        "distributor",
        "compactor",
        "index-gateway",
        "ruler",
        "query-scheduler",
        "results",
    ];
    if !named || name.contains("promtail") || skip.iter().any(|s| name.contains(s)) {
        return None;
    }
    let port = c.port(&["http-metrics", "http", "http-web"], &[3100, 80])?;
    let mut score = 10 - c.headless_penalty();
    if c.component == "gateway" || name.ends_with("-gateway") {
        score += 5;
    } else if c.component == "read" || name.ends_with("-read") || name.contains("query-frontend") {
        score += 3;
    }
    Some((score, port))
}

/// kube-prometheus-stack's `…-alertmanager`, the prometheus chart's, or the operator's headless
/// `alertmanager-operated`.
fn alertmanager_score(c: &Candidate) -> Option<(i32, ServicePort)> {
    let name = c.name;
    let named = c.app == "alertmanager" || name.contains("alertmanager");
    if !named || name.contains("operator") || name.contains("snmp") || name.contains("webhook") {
        return None;
    }
    let port = c.port(&["http-web", "web", "http"], &[9093])?;
    let mut score = 10 - c.headless_penalty();
    if name.ends_with("-alertmanager") || name == "alertmanager" {
        score += 5;
    }
    Some((score, port))
}

/// The API server and UI of Argo CD, `argocd-server` or a chart's `…-argocd-server`, over HTTPS
/// when it offers it: it redirects plain HTTP there.
fn argocd_score(c: &Candidate) -> Option<(i32, ServicePort)> {
    let name = c.name;
    let named = c.app == "argocd-server" || name == "argocd-server" || name.ends_with("-argocd-server");
    if !named || name.contains("metrics") {
        return None;
    }
    let port = c.port(&["https"], &[443]).or_else(|| c.port(&["http"], &[80]))?;
    Some((10 - c.headless_penalty(), port))
}

/// The best Service for `tool`, if any.
fn best(tool: Tool, services: &[Service]) -> Option<Endpoint> {
    services
        .iter()
        .filter_map(|s| score(tool, s).map(|(score, port)| (score, port, s)))
        .max_by_key(|(score, _, s)| (*score, std::cmp::Reverse(s.metadata.name.clone())))
        .map(|(_, port, s)| Endpoint::Service {
            namespace: s.metadata.namespace.clone().unwrap_or_default(),
            name: s.metadata.name.clone().unwrap_or_default(),
            port: port.port as u16,
            https: speaks_tls(&port),
        })
}

/// The Service an Ingress of the cluster sends `url` to: the backend of the root path of the
/// rule for its host. Only for a URL without a path, as an Ingress may rewrite one.
fn behind_ingress(url: &str, ingresses: &[Ingress], services: &[Service]) -> Option<Endpoint> {
    let parsed = reqwest::Url::parse(url).ok()?;
    if !matches!(parsed.path(), "" | "/") {
        return None;
    }
    let host = parsed.host_str()?.to_ascii_lowercase();
    let fits = |rule: &str| {
        let rule = rule.to_ascii_lowercase();
        match rule.strip_prefix("*.") {
            // A wildcard stands for exactly one label.
            Some(domain) => host
                .split_once('.')
                .is_some_and(|(label, rest)| !label.is_empty() && rest == domain),
            None => rule == host,
        }
    };
    // An exact host wins over a wildcard, as in Ingress controllers.
    let mut found: Option<(bool, Endpoint)> = None;
    for ingress in ingresses {
        let namespace = ingress.metadata.namespace.clone().unwrap_or_default();
        let annotations = ingress.metadata.annotations.clone().unwrap_or_default();
        let backend_tls = annotations
            .get("nginx.ingress.kubernetes.io/backend-protocol")
            .is_some_and(|p| p.eq_ignore_ascii_case("https"))
            || annotations
                .get("traefik.ingress.kubernetes.io/service.serversscheme")
                .is_some_and(|p| p.eq_ignore_ascii_case("https"));
        let Some(spec) = ingress.spec.as_ref() else {
            continue;
        };
        for rule in spec.rules.iter().flatten() {
            let Some(rule_host) = rule.host.as_deref().filter(|h| fits(h)) else {
                continue;
            };
            let exact = !rule_host.starts_with("*.");
            if found.as_ref().is_some_and(|(was_exact, _)| *was_exact || !exact) {
                continue;
            }
            let backend = match rule.http.as_ref() {
                Some(http) => http
                    .paths
                    .iter()
                    .find(|p| matches!(p.path.as_deref(), None | Some("" | "/" | "/*")))
                    .and_then(|p| p.backend.service.clone()),
                None => spec.default_backend.as_ref().and_then(|b| b.service.clone()),
            };
            let Some(backend) = backend else {
                continue;
            };
            let service = services.iter().find(|s| {
                s.metadata.namespace.as_deref() == Some(namespace.as_str())
                    && s.metadata.name.as_deref() == Some(backend.name.as_str())
            });
            let wanted = backend.port.as_ref();
            let port = service
                .and_then(|s| s.spec.as_ref())
                .and_then(|spec| spec.ports.as_ref())
                .and_then(|ports| {
                    ports.iter().find(|p| match wanted {
                        Some(w) if w.number.is_some() => w.number == Some(p.port),
                        Some(w) => w.name.is_some() && w.name == p.name,
                        None => false,
                    })
                })
                .cloned()
                .or_else(|| {
                    // A Service Kubri may not read: the number in the Ingress is enough.
                    let number = wanted?.number?;
                    Some(ServicePort {
                        port: number,
                        ..Default::default()
                    })
                });
            let Some(port) = port.filter(|p| u16::try_from(p.port).is_ok()) else {
                continue;
            };
            found = Some((
                exact,
                Endpoint::Service {
                    namespace: namespace.clone(),
                    name: backend.name.clone(),
                    port: port.port as u16,
                    https: backend_tls || speaks_tls(&port),
                },
            ));
        }
    }
    found.map(|(_, endpoint)| endpoint)
}

/// Finds the tools: Services across the cluster for those Kubri talks to, served API groups
/// for the operators. `settings` override what is found.
pub(crate) async fn detect(
    client: &Client,
    resources: &[ResourceInfo],
    settings: &IntegrationSettings,
) -> Integrations {
    let services = match crate::typed::list(Api::<Service>::all(client.clone())).await {
        Ok(services) => services,
        Err(err) => {
            tracing::debug!("cannot list Services to find integrations: {err}");
            Vec::new()
        }
    };
    // The Ingresses only matter for a tool given by URL.
    let urls = [&settings.prometheus, &settings.grafana, &settings.loki]
        .into_iter()
        .any(|s| s.starts_with("http"));
    let ingresses = if urls {
        crate::typed::list(Api::<Ingress>::all(client.clone()))
            .await
            .unwrap_or_else(|err| {
                tracing::debug!("cannot list Ingresses to find the Services behind URLs: {err}");
                Vec::new()
            })
    } else {
        Vec::new()
    };
    let mut items = Vec::new();
    for (id, name, tool, setting) in [
        ("prometheus", "Prometheus", Tool::Prometheus, &settings.prometheus),
        ("grafana", "Grafana", Tool::Grafana, &settings.grafana),
        ("loki", "Loki", Tool::Loki, &settings.loki),
    ] {
        let (endpoint, source) = if setting == OFF {
            (None, "off")
        } else if !setting.is_empty() {
            let endpoint = Endpoint::from_url(setting).ok().map(|endpoint| match endpoint {
                Endpoint::Url { url, .. } => {
                    let behind = behind_ingress(&url, &ingresses, &services).map(Box::new);
                    Endpoint::Url { url, behind }
                }
                service @ Endpoint::Service { .. } => service,
            });
            (endpoint, "settings")
        } else {
            match best(tool, &services) {
                Some(endpoint) => (Some(endpoint), "found"),
                None => (None, "missing"),
            }
        };
        items.push(Integration {
            id: id.into(),
            name: name.into(),
            endpoint,
            source: source.into(),
            version: None,
            error: None,
            browser_only: None,
            logs_source: None,
        });
    }
    items.extend(other_tools(resources, &services));
    Integrations { items }
}

/// The tools Kubri does not ask for data: those of an API group, which are there when it is
/// served, and those it only opens in the browser, found by their Service.
fn other_tools(resources: &[ResourceInfo], services: &[Service]) -> Vec<Integration> {
    let mut items = Vec::new();
    let served = |group: &str, plural: &str| {
        resources
            .iter()
            .any(|r| r.reference.group == group && r.reference.plural == plural)
    };
    // Found by their Service only, to open in the browser; Argo CD also by its API group, as
    // Kubri may not be allowed to read its Service.
    let alertmanager = best(Tool::Alertmanager, services);
    let argocd = best(Tool::ArgoCd, services);
    for (id, name, present, endpoint) in [
        (
            "alertmanager",
            "Alertmanager",
            alertmanager.is_some(),
            alertmanager,
        ),
        (
            "flux",
            "Flux",
            served("kustomize.toolkit.fluxcd.io", "kustomizations")
                || served("helm.toolkit.fluxcd.io", "helmreleases"),
            None,
        ),
        (
            "argocd",
            "Argo CD",
            served("argoproj.io", "applications") || argocd.is_some(),
            argocd,
        ),
        (
            "certManager",
            "cert-manager",
            served("cert-manager.io", "certificates"),
            None,
        ),
    ] {
        items.push(Integration {
            id: id.into(),
            name: name.into(),
            endpoint,
            source: if present { "found" } else { "missing" }.into(),
            version: None,
            error: None,
            browser_only: None,
            logs_source: None,
        });
    }
    items
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    fn service(
        namespace: &str,
        name: &str,
        labels: &[(&str, &str)],
        ports: &[(&str, i32)],
        headless: bool,
    ) -> Service {
        serde_json::from_value(serde_json::json!({
            "metadata": {
                "namespace": namespace,
                "name": name,
                "labels": labels.iter().map(|(k, v)| (k.to_string(), serde_json::Value::from(*v))).collect::<serde_json::Map<_, _>>(),
            },
            "spec": {
                "clusterIP": if headless { "None" } else { "10.43.0.10" },
                "ports": ports.iter().map(|(n, p)| serde_json::json!({ "name": n, "port": p })).collect::<Vec<_>>(),
            }
        }))
        .unwrap()
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "longer than the limit; split it with the next change here"
    )]
    fn finds_kube_prometheus_stack() {
        let services = vec![
            service(
                "monitoring",
                "prometheus-operated",
                &[("app.kubernetes.io/name", "prometheus")],
                &[("web", 9090)],
                true,
            ),
            service(
                "monitoring",
                "kps-prometheus",
                &[("app", "kube-prometheus-stack-prometheus")],
                &[("http-web", 9090), ("reloader-web", 8080)],
                false,
            ),
            service(
                "monitoring",
                "kps-alertmanager",
                &[],
                &[("http-web", 9093)],
                false,
            ),
            service("monitoring", "kps-operator", &[], &[("https", 443)], false),
            service(
                "monitoring",
                "kps-prometheus-node-exporter",
                &[],
                &[("http-metrics", 9100)],
                false,
            ),
            service(
                "monitoring",
                "kps-grafana",
                &[("app.kubernetes.io/name", "grafana")],
                &[("http-web", 80)],
                false,
            ),
            service(
                "logging",
                "loki-memberlist",
                &[("app.kubernetes.io/name", "loki")],
                &[("tcp", 7946)],
                true,
            ),
            service(
                "logging",
                "loki",
                &[("app.kubernetes.io/name", "loki")],
                &[("http-metrics", 3100), ("grpc", 9095)],
                false,
            ),
            service(
                "logging",
                "loki-gateway",
                &[
                    ("app.kubernetes.io/name", "loki"),
                    ("app.kubernetes.io/component", "gateway"),
                ],
                &[("http-metrics", 80)],
                false,
            ),
        ];
        let svc = |namespace: &str, name: &str, port| Endpoint::Service {
            namespace: namespace.into(),
            name: name.into(),
            port,
            https: false,
        };
        assert_eq!(
            best(Tool::Prometheus, &services),
            Some(svc("monitoring", "kps-prometheus", 9090))
        );
        assert_eq!(
            best(Tool::Grafana, &services),
            Some(svc("monitoring", "kps-grafana", 80))
        );
        assert_eq!(
            best(Tool::Loki, &services),
            Some(svc("logging", "loki-gateway", 80))
        );
        assert_eq!(
            best(Tool::Loki, &services[..8]),
            Some(svc("logging", "loki", 3100))
        );
        // The prometheus chart.
        let chart = [service(
            "monitoring",
            "prometheus-server",
            &[],
            &[("http", 80)],
            false,
        )];
        assert_eq!(
            best(Tool::Prometheus, &chart),
            Some(svc("monitoring", "prometheus-server", 80))
        );
        assert_eq!(best(Tool::Grafana, &chart), None);
        // kube-prometheus-stack with its Prometheus turned off, as with Prometheus elsewhere.
        let without = [
            service(
                "monitoring",
                "kube-prometheus-stack-grafana",
                &[("app.kubernetes.io/name", "grafana")],
                &[("http-web", 80)],
                false,
            ),
            service(
                "kube-system",
                "kube-prometheus-stack-coredns",
                &[],
                &[("http-metrics", 9153)],
                true,
            ),
            service(
                "kube-system",
                "kube-prometheus-stack-kubelet",
                &[],
                &[("https-metrics", 10250), ("http-metrics", 10255)],
                true,
            ),
        ];
        assert_eq!(best(Tool::Prometheus, &without), None);
        assert_eq!(
            best(Tool::Grafana, &without),
            Some(svc("monitoring", "kube-prometheus-stack-grafana", 80))
        );
    }

    #[test]
    fn finds_alertmanager_and_argocd() {
        let services = vec![
            // kube-prometheus-stack: its own Service, and the operator's headless one.
            service(
                "monitoring",
                "alertmanager-operated",
                &[("app.kubernetes.io/name", "alertmanager")],
                &[("http-web", 9093), ("tcp-mesh", 9094)],
                true,
            ),
            service(
                "monitoring",
                "kps-alertmanager",
                &[("app", "kube-prometheus-stack-alertmanager")],
                &[("http-web", 9093), ("reloader-web", 8080)],
                false,
            ),
            service("monitoring", "kps-operator", &[], &[("https", 443)], false),
            // Argo CD's chart: the server, and its metrics beside it.
            service(
                "argocd",
                "argo-argocd-server-metrics",
                &[("app.kubernetes.io/name", "argocd-server-metrics")],
                &[("http-metrics", 8083)],
                false,
            ),
            service(
                "argocd",
                "argo-argocd-server",
                &[("app.kubernetes.io/name", "argocd-server")],
                &[("http", 80), ("https", 443)],
                false,
            ),
        ];
        let at = |namespace: &str, name: &str, port, https| Endpoint::Service {
            namespace: namespace.into(),
            name: name.into(),
            port,
            https,
        };
        assert_eq!(
            best(Tool::Alertmanager, &services),
            Some(at("monitoring", "kps-alertmanager", 9093, false))
        );
        assert_eq!(
            best(Tool::Alertmanager, &services[..1]),
            Some(at("monitoring", "alertmanager-operated", 9093, false))
        );
        assert_eq!(
            best(Tool::ArgoCd, &services),
            Some(at("argocd", "argo-argocd-server", 443, true))
        );
        // Neither is taken for Prometheus.
        assert_eq!(best(Tool::Prometheus, &services), None);
        let insecure = service("argocd", "argocd-server", &[], &[("http", 80)], false);
        assert_eq!(
            best(Tool::ArgoCd, &[insecure]),
            Some(at("argocd", "argocd-server", 80, false))
        );
    }

    #[test]
    fn finds_services_that_speak_tls() {
        let grafana = |ports: &[(&str, i32)]| {
            [service(
                "ops",
                "grafana",
                &[("app.kubernetes.io/name", "grafana")],
                ports,
                false,
            )]
        };
        let https = |services: &[Service]| match best(Tool::Grafana, services) {
            Some(Endpoint::Service { https, port, .. }) => (port, https),
            other => panic!("{other:?}"),
        };
        assert_eq!(https(&grafana(&[("https", 443)])), (443, true));
        assert_eq!(https(&grafana(&[("web", 8443)])), (8443, true));
        assert_eq!(https(&grafana(&[("http-web", 80)])), (80, false));
        // Plain HTTP first, where the Service has both.
        assert_eq!(https(&grafana(&[("https", 443), ("http-web", 80)])), (80, false));
    }

    fn ingress(namespace: &str, host: &str, service: &str, port: Value, annotations: Value) -> Ingress {
        serde_json::from_value(serde_json::json!({
            "metadata": { "namespace": namespace, "name": service, "annotations": annotations },
            "spec": { "rules": [{ "host": host, "http": { "paths": [
                { "path": "/api", "pathType": "Prefix", "backend": { "service": { "name": "other", "port": { "number": 1 } } } },
                { "path": "/", "pathType": "Prefix", "backend": { "service": { "name": service, "port": port } } }
            ] } }] }
        }))
        .unwrap()
    }

    #[test]
    fn finds_the_service_behind_an_ingress() {
        let services = [service(
            "ops",
            "grafana",
            &[],
            &[("service", 80), ("tls", 3443)],
            false,
        )];
        let ingresses = [
            ingress(
                "ops",
                "*.example.com",
                "wild",
                serde_json::json!({ "number": 8080 }),
                serde_json::json!({}),
            ),
            ingress(
                "ops",
                "grafana.example.com",
                "grafana",
                serde_json::json!({ "name": "service" }),
                serde_json::json!({}),
            ),
        ];
        let svc = |name: &str, port, https| Endpoint::Service {
            namespace: "ops".into(),
            name: name.into(),
            port,
            https,
        };
        // The exact host wins over the wildcard, whichever comes first; a port by its name.
        assert_eq!(
            behind_ingress("https://Grafana.example.com", &ingresses, &services),
            Some(svc("grafana", 80, false))
        );
        // A Service Kubri cannot read still has the Ingress's port number.
        assert_eq!(
            behind_ingress("https://loki.example.com", &ingresses, &services),
            Some(svc("wild", 8080, false))
        );
        assert_eq!(
            behind_ingress("https://a.b.example.com", &ingresses, &services),
            None
        );
        assert_eq!(
            behind_ingress("https://grafana.example.com/grafana", &ingresses, &services),
            None
        );
        assert_eq!(
            behind_ingress("https://grafana.example.org", &ingresses, &services),
            None
        );
        let tls = [ingress(
            "ops",
            "grafana.example.com",
            "grafana",
            serde_json::json!({ "name": "tls" }),
            serde_json::json!({}),
        )];
        assert_eq!(
            behind_ingress("https://grafana.example.com", &tls, &services),
            Some(svc("grafana", 3443, true))
        );
        let annotated = [ingress(
            "ops",
            "grafana.example.com",
            "grafana",
            serde_json::json!({ "number": 80 }),
            serde_json::json!({ "nginx.ingress.kubernetes.io/backend-protocol": "HTTPS" }),
        )];
        assert_eq!(
            behind_ingress("https://grafana.example.com", &annotated, &services),
            Some(svc("grafana", 80, true))
        );
    }
}
