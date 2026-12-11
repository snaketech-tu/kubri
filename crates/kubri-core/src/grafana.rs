//! Grafana for an object: its logs in Grafana's Explore, and the dashboards whose variables
//! Kubri can fill with its namespace, pod, workload or node, as links that open them already
//! filtered. A dashboard may name the namespace and pod variables as the context's label
//! template names its labels, like `exposed_namespace`, or by the usual names.
//!
//! Dashboards come from Grafana's search API and from ConfigMaps labeled `grafana_dashboard`,
//! which is how kube-prometheus-stack and most charts ship them; the ConfigMaps need no
//! Grafana login.

use std::collections::BTreeMap;

use k8s_openapi::api::core::v1::ConfigMap;
use kube::api::ListParams;
use kube::{Api, Client};
use serde::Serialize;
use serde_json::Value;

use crate::integrations::Endpoint;
use crate::loki::Labels;
use crate::percent::encode;

/// Dashboards whose variables are fetched one by one from the API, at most.
const MAX_FETCHED: usize = 150;

/// A dashboard and the names of its variables.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Dashboard {
    pub uid: String,
    pub title: String,
    pub folder: String,
    pub variables: Vec<String>,
    /// Query parameters a link keeps where Kubri fills nothing in, such as `var-cluster=eu`
    /// from a pasted address or the context's settings.
    pub query: Vec<(String, String)>,
}

/// The dashboards read, when, and why Grafana's own list could not be.
pub(crate) type Cached = (std::time::Instant, Vec<Dashboard>, Option<String>);

/// A dashboard to open for an object.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DashboardLink {
    pub title: String,
    pub folder: String,
    /// The path and query on Grafana, like `/d/uid?var-namespace=shop`.
    pub path: String,
    /// The variables Kubri filled in.
    pub filled: Vec<String>,
}

/// Grafana's dashboard search for `name`, which works even where Kubri cannot read
/// Grafana's list, as the browser signs in.
pub(crate) fn search_link(name: &str) -> DashboardLink {
    DashboardLink {
        title: format!("Search Grafana for {name}"),
        folder: String::new(),
        path: format!("/dashboards?query={}", encode(name)),
        filled: Vec::new(),
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Dashboards {
    pub links: Vec<DashboardLink>,
    /// Why Grafana's own list could not be read, when only ConfigMaps were.
    pub note: Option<String>,
}

/// The variables of a dashboard's JSON, without data sources, constants and intervals.
fn variables(dashboard: &Value) -> Vec<String> {
    dashboard
        .pointer("/templating/list")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|v| {
            !matches!(
                v.get("type").and_then(Value::as_str),
                Some("datasource" | "constant" | "interval" | "adhoc")
            )
        })
        .filter_map(|v| v.get("name").and_then(Value::as_str).map(str::to_owned))
        .collect()
}

fn from_json(dashboard: &Value, folder: &str) -> Option<Dashboard> {
    Some(Dashboard {
        uid: dashboard.get("uid")?.as_str()?.to_owned(),
        title: dashboard
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        folder: folder.to_owned(),
        variables: variables(dashboard),
        query: Vec::new(),
    })
}

/// A dashboard given by its address in Grafana, like
/// `https://grafana.example.com/d/uid/pods?var-cluster=eu&var-pod=web-1`, for a Grafana whose
/// list Kubri cannot read: its variables are the ones the address sets.
pub(crate) fn pasted(address: &str) -> Option<Dashboard> {
    let url = reqwest::Url::parse(address).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let mut segments = url.path_segments()?.skip_while(|s| *s != "d").skip(1);
    let uid = segments.next().filter(|uid| !uid.is_empty())?.to_owned();
    let title = segments
        .next()
        .filter(|slug| !slug.is_empty())
        .map_or_else(|| uid.clone(), |slug| slug.replace('-', " "));
    let query: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(k, v)| kept_in_links(k, v))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    let mut variables: Vec<String> = Vec::new();
    for (key, _) in &query {
        if let Some(name) = key.strip_prefix("var-")
            && !variables.iter().any(|v| v == name)
        {
            variables.push(name.to_owned());
        }
    }
    Some(Dashboard {
        uid,
        title,
        folder: String::new(),
        variables,
        query,
    })
}

/// Whether links keep this part of a pasted address: not a fixed time range, nor an open panel
/// editor or inspector, which fit only the moment it was copied. A time relative to now, such
/// as `from=now-6h`, stays.
fn kept_in_links(key: &str, value: &str) -> bool {
    match key {
        "from" | "to" => value.starts_with("now"),
        "editPanel" | "inspect" => false,
        _ => true,
    }
}

/// Gives each dashboard the `fixed` values of the variables it has, such as the cluster of a
/// Grafana shared by several clusters.
pub(crate) fn fix(dashboards: &mut [Dashboard], fixed: &BTreeMap<String, String>) {
    for d in dashboards {
        for (name, value) in fixed {
            if d.variables.contains(name) {
                let key = format!("var-{name}");
                d.query.retain(|(k, _)| *k != key);
                d.query.push((key, value.clone()));
            }
        }
    }
}

/// Dashboards shipped in ConfigMaps for Grafana's sidecar.
pub(crate) async fn from_config_maps(client: &Client) -> Vec<Dashboard> {
    let api: Api<ConfigMap> = Api::all(client.clone());
    let Ok(list) = api.list(&ListParams::default().labels("grafana_dashboard")).await else {
        return Vec::new();
    };
    list.items
        .iter()
        .flat_map(|cm| {
            let folder = cm
                .metadata
                .annotations
                .as_ref()
                .and_then(|a| {
                    a.get("grafana_folder")
                        .or_else(|| a.get("k8s-sidecar-target-directory"))
                })
                .cloned()
                .unwrap_or_default();
            cm.data
                .iter()
                .flatten()
                .filter_map(move |(_, text)| from_json(&serde_json::from_str(text).ok()?, &folder))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Dashboards Grafana lists, with their variables.
pub(crate) async fn from_api(
    client: &Client,
    endpoint: &Endpoint,
    token: Option<&str>,
) -> crate::Result<Vec<Dashboard>> {
    let found = endpoint
        .get_json(client, "/api/search?type=dash-db&limit=5000", token)
        .await?;
    let items: Vec<Value> = found.as_array().cloned().unwrap_or_default();
    let fetches = items.iter().take(MAX_FETCHED).filter_map(|item| {
        let uid = item.get("uid")?.as_str()?.to_owned();
        let folder = item
            .get("folderTitle")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        Some(async move {
            let answer = endpoint
                .get_json(client, &format!("/api/dashboards/uid/{uid}"), token)
                .await
                .ok()?;
            from_json(answer.get("dashboard")?, &folder)
        })
    });
    Ok(futures::future::join_all(fetches)
        .await
        .into_iter()
        .flatten()
        .collect())
}

/// What an object fills in: its kind decides which variables it can give.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Subject {
    Pod {
        namespace: String,
        name: String,
    },
    Workload {
        kind: String,
        namespace: String,
        name: String,
    },
    Node {
        name: String,
    },
    Namespace {
        name: String,
    },
}

/// The names a dashboard's variable for a label may have: the template's, then the usual one.
fn names<'a>(given: &'a str, usual: &'a str) -> Vec<&'a str> {
    if given == usual {
        vec![usual]
    } else {
        vec![given, usual]
    }
}

/// The dashboards that show `subject`, best first: those that take its own variable, with
/// the variables it can fill in the link. `labels` names the namespace and pod variables, as
/// the context's label template does for its logs. Of several names for one value, only the
/// first the dashboard has is filled: one that has both the template's name and the usual one
/// means another label by the usual one, such as the exporter's namespace.
pub(crate) fn links(dashboards: &[Dashboard], subject: &Subject, labels: &Labels) -> Vec<DashboardLink> {
    let namespaces = names(&labels.namespace, "namespace");
    let pods = names(&labels.pod, "pod");
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<(usize, DashboardLink)> = Vec::new();
    for d in dashboards {
        if !seen.insert(d.uid.clone()) {
            continue;
        }
        let has = |name: &str| d.variables.iter().any(|v| v == name);
        let mut values: BTreeMap<String, String> = BTreeMap::new();
        let mut put = |names: &[&str], value: &str| {
            if let Some(name) = names.iter().find(|n| has(n)) {
                values.insert((*name).to_owned(), value.to_owned());
            }
        };
        let fits = match subject {
            Subject::Pod { namespace, name } => {
                put(&namespaces, namespace);
                put(&pods, name);
                pods.iter().any(|v| has(v))
            }
            Subject::Workload {
                kind,
                namespace,
                name,
            } => {
                let kind = kind.to_ascii_lowercase();
                put(&namespaces, namespace);
                if has("workload") {
                    put(&["workload"], name);
                    put(&["type", "workload_type"], &kind);
                    true
                } else if has(&kind) {
                    put(&[kind.as_str()], name);
                    true
                } else {
                    false
                }
            }
            Subject::Node { name } => {
                put(&["node"], name);
                has("node")
            }
            // A namespace's own dashboards: none that also need a pod, workload or node.
            Subject::Namespace { name } => {
                put(&namespaces, name);
                namespaces.iter().any(|v| has(v))
                    && !pods
                        .iter()
                        .chain(&["workload", "node", "deployment", "statefulset"])
                        .any(|v| has(v))
            }
        };
        if !fits {
            continue;
        }
        let filled: Vec<String> = d
            .variables
            .iter()
            .filter(|v| values.contains_key(*v))
            .cloned()
            .collect();
        let mut query: Vec<String> = filled
            .iter()
            .map(|v| format!("var-{v}={}", encode(&values[v])))
            .collect();
        query.extend(
            d.query
                .iter()
                .filter(|(k, _)| {
                    !k.strip_prefix("var-")
                        .is_some_and(|v| filled.iter().any(|f| f == v))
                })
                .map(|(k, v)| format!("{}={}", encode(k), encode(v))),
        );
        out.push((
            filled.len(),
            DashboardLink {
                title: d.title.clone(),
                folder: d.folder.clone(),
                path: format!("/d/{}?{}", encode(&d.uid), query.join("&")),
                filled,
            },
        ));
    }
    out.sort_by(|(a, x), (b, y)| b.cmp(a).then_with(|| x.title.cmp(&y.title)));
    out.into_iter().map(|(_, link)| link).collect()
}

/// Grafana's Explore with the logs `query` finds over the last hour, from the Loki data source
/// `source` (its UID or name), or from Grafana's default data source.
pub(crate) fn explore_path(source: Option<&str>, query: &str) -> String {
    // The query names no data source of its own: Grafana gives it the pane's, found by UID or
    // by name, where a query's own must be a UID.
    let target = serde_json::json!({"refId": "A", "expr": query, "queryType": "range"});
    let mut pane = serde_json::json!({"queries": [target], "range": {"from": "now-1h", "to": "now"}});
    if let Some(source) = source.filter(|s| !s.is_empty()) {
        pane["datasource"] = source.into();
    }
    let panes = serde_json::json!({ "kubri": pane });
    format!("/explore?schemaVersion=1&panes={}", encode(&panes.to_string()))
}

/// The UID of the Loki data source in Grafana's frontend settings: the default one, else the
/// one named `Loki`, else the first by name.
pub(crate) fn loki_source(settings: &Value) -> Option<String> {
    let (_, source) = loki_entry(settings)?;
    source.get("uid").and_then(Value::as_str).map(str::to_owned)
}

/// The name of the Loki data source [`loki_source`] picks, to show.
pub(crate) fn loki_source_name(settings: &Value) -> Option<String> {
    loki_entry(settings).map(|(name, _)| name.clone())
}

fn loki_entry(settings: &Value) -> Option<(&String, &Value)> {
    let sources = settings.get("datasources")?.as_object()?;
    let mut lokis: Vec<(&String, &Value)> = sources
        .iter()
        .filter(|(_, s)| s.get("type").and_then(Value::as_str) == Some("loki"))
        .collect();
    lokis.sort_by_key(|(name, s)| {
        let default = s.get("isDefault").and_then(Value::as_bool) == Some(true);
        (
            !default,
            !name.eq_ignore_ascii_case("loki"),
            name.to_ascii_lowercase(),
        )
    });
    lokis.first().copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dashboard(uid: &str, title: &str, vars: &[&str]) -> Dashboard {
        Dashboard {
            uid: uid.into(),
            title: title.into(),
            folder: "Kubernetes".into(),
            variables: vars.iter().map(|v| v.to_string()).collect(),
            query: Vec::new(),
        }
    }

    #[test]
    fn pasted_dashboards_leave_out_the_moment_they_were_copied() {
        let fixed = "https://g.example/d/abc/pods?from=1765400000000&to=2026-12-10T20:00:00.000Z&editPanel=2&inspect=2&viewPanel=4&refresh=30s";
        let query = pasted(fixed).unwrap().query;
        assert_eq!(
            query,
            [
                ("viewPanel".to_owned(), "4".to_owned()),
                ("refresh".to_owned(), "30s".to_owned())
            ]
        );
        let relative = pasted("https://g.example/d/abc/pods?from=now-6h&to=now")
            .unwrap()
            .query;
        assert_eq!(relative.len(), 2);
    }

    #[test]
    fn pasted_dashboards_keep_what_kubri_does_not_fill() {
        let address = "https://example.com/grafana/d/abc/k8s-pods?orgId=1&var-cluster=us&var-namespace=x&var-pod=a&var-pod=b";
        let mut given = pasted(address).unwrap();
        assert_eq!((given.uid.as_str(), given.title.as_str()), ("abc", "k8s pods"));
        assert_eq!(given.variables, ["cluster", "namespace", "pod"]);
        let fixed = BTreeMap::from([("cluster".to_owned(), "eu west".to_owned())]);
        fix(std::slice::from_mut(&mut given), &fixed);
        let pod = Subject::Pod {
            namespace: "shop".into(),
            name: "web-1".into(),
        };
        let links = links(&[given], &pod, &Labels::default());
        assert_eq!(
            links[0].path,
            "/d/abc?var-namespace=shop&var-pod=web-1&orgId=1&var-cluster=eu%20west"
        );
        assert_eq!(links[0].filled, ["namespace", "pod"]);
        // A dashboard Grafana lists gets the fixed values of the variables it has.
        let mut listed = [
            dashboard("n", "Nodes", &["node", "cluster"]),
            dashboard("p", "Pods", &["pod"]),
        ];
        fix(&mut listed, &fixed);
        assert_eq!(
            listed[0].query,
            [("var-cluster".to_owned(), "eu west".to_owned())]
        );
        assert!(listed[1].query.is_empty());
        for wrong in [
            "https://example.com/dashboards",
            "https://example.com/d/",
            "ftp://x/d/abc",
            "not a url",
        ] {
            assert!(pasted(wrong).is_none(), "{wrong}");
        }
    }

    #[test]
    fn reads_variables() {
        let json = serde_json::json!({
            "uid": "pod", "title": "Pod",
            "templating": { "list": [
                { "name": "datasource", "type": "datasource" },
                { "name": "cluster", "type": "query" },
                { "name": "namespace", "type": "query" },
                { "name": "pod", "type": "query" },
                { "name": "interval", "type": "interval" }
            ]}
        });
        assert_eq!(
            from_json(&json, "").unwrap().variables,
            ["cluster", "namespace", "pod"]
        );
    }

    #[test]
    fn links_fill_what_the_object_gives() {
        let dashboards = [
            dashboard(
                "ns",
                "Compute Resources / Namespace (Pods)",
                &["cluster", "namespace"],
            ),
            dashboard("pod", "Compute Resources / Pod", &["cluster", "namespace", "pod"]),
            dashboard(
                "wl",
                "Compute Resources / Workload",
                &["cluster", "namespace", "type", "workload"],
            ),
            dashboard("node", "Node (Pods)", &["cluster", "node"]),
            dashboard("pod", "Compute Resources / Pod", &["cluster", "namespace", "pod"]),
        ];
        let usual = Labels::default();
        let pod = links(
            &dashboards,
            &Subject::Pod {
                namespace: "shop".into(),
                name: "web-1".into(),
            },
            &usual,
        );
        assert_eq!(pod.len(), 1);
        assert_eq!(pod[0].path, "/d/pod?var-namespace=shop&var-pod=web-1");
        let workload = links(
            &dashboards,
            &Subject::Workload {
                kind: "Deployment".into(),
                namespace: "shop".into(),
                name: "web".into(),
            },
            &usual,
        );
        assert_eq!(
            workload[0].path,
            "/d/wl?var-namespace=shop&var-type=deployment&var-workload=web"
        );
        let namespace = links(&dashboards, &Subject::Namespace { name: "shop".into() }, &usual);
        assert_eq!(
            namespace.iter().map(|l| l.title.as_str()).collect::<Vec<_>>(),
            ["Compute Resources / Namespace (Pods)"]
        );
        assert_eq!(
            links(&dashboards, &Subject::Node { name: "n 1".into() }, &usual)[0].path,
            "/d/node?var-node=n%201"
        );
    }

    #[test]
    fn links_fill_the_variables_the_label_template_names() {
        let labels = Labels {
            namespace: "exposed_namespace".into(),
            pod: "exposed_pod".into(),
            container: "container".into(),
        };
        let dashboards = [
            dashboard("own", "Team / Pod", &["exposed_namespace", "exposed_pod"]),
            dashboard("usual", "Compute Resources / Pod", &["namespace", "pod"]),
            dashboard("ns", "Team / Namespace", &["cluster", "exposed_namespace"]),
            dashboard("wl", "Workload", &["exposed_namespace", "workload"]),
        ];
        let pod = Subject::Pod {
            namespace: "shop".into(),
            name: "web-1".into(),
        };
        let paths = |subject: &Subject| -> Vec<String> {
            links(&dashboards, subject, &labels)
                .into_iter()
                .map(|l| l.path)
                .collect()
        };
        // Both the dashboards that use the template's names and those with the usual ones.
        assert_eq!(
            paths(&pod),
            [
                "/d/usual?var-namespace=shop&var-pod=web-1",
                "/d/own?var-exposed_namespace=shop&var-exposed_pod=web-1",
            ]
        );
        assert_eq!(
            paths(&Subject::Namespace { name: "shop".into() }),
            ["/d/ns?var-exposed_namespace=shop"]
        );
        let workload = Subject::Workload {
            kind: "Deployment".into(),
            namespace: "shop".into(),
            name: "web".into(),
        };
        assert_eq!(
            paths(&workload),
            ["/d/wl?var-exposed_namespace=shop&var-workload=web"]
        );
        // Without a template only the usual names count.
        assert!(links(&dashboards[..1], &pod, &Labels::default()).is_empty());
        // With both names, the usual one is another label, such as the exporter's namespace.
        let both = [dashboard(
            "both",
            "Team / Pod",
            &["exposed_namespace", "namespace", "exposed_pod"],
        )];
        assert_eq!(
            links(&both, &pod, &labels)[0].path,
            "/d/both?var-exposed_namespace=shop&var-exposed_pod=web-1"
        );
    }

    #[test]
    fn searches_grafana_for_the_name() {
        assert_eq!(search_link("web 1").path, "/dashboards?query=web%201");
    }

    #[test]
    fn explore_shows_the_query_from_loki() {
        let path = explore_path(Some("loki-uid"), r#"{namespace="shop", pod="web-1"}"#);
        let panes = path
            .strip_prefix("/explore?schemaVersion=1&panes=")
            .expect("an Explore path");
        assert!(!panes.contains(['{', '"', ' ', '&']), "{panes}");
        let decoded: Value = serde_json::from_str(&decode(panes)).unwrap();
        let pane = &decoded["kubri"];
        assert_eq!(pane["datasource"], "loki-uid");
        assert_eq!(pane["queries"][0]["expr"], r#"{namespace="shop", pod="web-1"}"#);
        assert_eq!(pane["range"]["from"], "now-1h");
        assert!(pane["queries"][0].get("datasource").is_none());
        // Without a data source Grafana takes its default one.
        let decoded: Value = serde_json::from_str(&decode(
            explore_path(None, "{namespace=\"shop\"}")
                .strip_prefix("/explore?schemaVersion=1&panes=")
                .unwrap(),
        ))
        .unwrap();
        assert!(decoded["kubri"].get("datasource").is_none());
    }

    fn decode(text: &str) -> String {
        let bytes = text.as_bytes();
        let mut out = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'%' {
                out.push(u8::from_str_radix(&text[i + 1..i + 3], 16).unwrap());
                i += 3;
            } else {
                out.push(bytes[i]);
                i += 1;
            }
        }
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn finds_the_loki_data_source() {
        let settings = serde_json::json!({"datasources": {
            "Prometheus": {"type": "prometheus", "uid": "prom", "isDefault": true},
            "Loki old": {"type": "loki", "uid": "old"},
            "Loki": {"type": "loki", "uid": "main", "isDefault": false},
        }});
        assert_eq!(loki_source(&settings).as_deref(), Some("main"));
        assert_eq!(loki_source_name(&settings).as_deref(), Some("Loki"));
        let settings = serde_json::json!({"datasources": {
            "B": {"type": "loki", "uid": "b"},
            "A": {"type": "loki", "uid": "a", "isDefault": true},
        }});
        assert_eq!(loki_source(&settings).as_deref(), Some("a"));
        assert_eq!(loki_source(&serde_json::json!({"datasources": {}})), None);
        assert_eq!(loki_source(&serde_json::json!([])), None);
    }
}
