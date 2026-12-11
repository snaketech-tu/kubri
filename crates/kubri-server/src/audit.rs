//! The audit log: every change made through Kubri, who made it, in which context, to which
//! object, and whether it worked. Written as JSON lines to a file or to stdout with
//! `KUBRI_AUDIT_LOG`, and kept in memory for the Activity panel.

use kubri_core::Locked;
use std::collections::VecDeque;
use std::io::Write;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::body::{Body, to_bytes};
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use kubri_core::{Kubri, ObjectRef, PortForwardInfo};
use serde::Serialize;
use serde_json::Value;

use crate::caller::Caller;

/// Changes kept for the Activity panel.
const KEEP: usize = 1000;
/// The largest request body read to find what a change is about; larger ones are refused
/// by the routes anyway.
const MAX_BODY: usize = 64 * 1024 * 1024;
/// Values of a request worth writing down, besides the object.
const DETAILS: [&str; 9] = [
    "replicas",
    "revision",
    "cordoned",
    "suspend",
    "install",
    "remotePort",
    "localPort",
    "image",
    "images",
];

pub struct AuditLog {
    out: Option<Mutex<Box<dyn Write + Send>>>,
    recent: Mutex<VecDeque<Entry>>,
    /// Groups whose members see everyone's changes on the Activity panel.
    readers: Vec<String>,
}

/// One change.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// RFC 3339, in UTC.
    pub time: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub person: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<String>,
    /// The remote device the change came from, by the name it was approved with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    /// The browser's address.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    pub action: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<Target>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<Value>,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl Entry {
    /// An entry for `action`, now, that went well; the rest is filled in by the caller.
    pub fn new(action: &str) -> Self {
        Self {
            time: now(),
            person: None,
            groups: Vec::new(),
            device: None,
            client: None,
            context: None,
            action: action.to_owned(),
            target: None,
            detail: None,
            ok: true,
            error: None,
        }
    }
}

/// Now in RFC 3339, always with three digits for the milliseconds, so times line up and sort
/// as text.
fn now() -> String {
    format!("{:.3}", jiff::Timestamp::now())
}

/// The object a change was made to.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Target {
    /// Plural, with the group: `deployments.apps`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resource: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub namespace: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl Target {
    pub fn of(object: &ObjectRef) -> Self {
        Self {
            resource: Some(resource_name(&object.resource.plural, &object.resource.group)),
            namespace: object.namespace.clone(),
            name: Some(object.name.clone()),
        }
    }
}

fn resource_name(plural: &str, group: &str) -> String {
    if group.is_empty() {
        plural.to_owned()
    } else {
        format!("{plural}.{group}")
    }
}

impl AuditLog {
    /// Writes to `path`, appending, or to stdout for `-`; keeps entries only in memory
    /// without one.
    pub fn open(path: Option<&str>, readers: Vec<String>) -> Result<Self, String> {
        let out: Option<Box<dyn Write + Send>> = match path {
            None => None,
            Some("-") => Some(Box::new(std::io::stdout())),
            Some(path) => {
                let mut options = std::fs::OpenOptions::new();
                options.create(true).append(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    options.mode(0o600);
                }
                let file = options
                    .open(path)
                    .map_err(|e| format!("cannot open the audit log {path}: {e}"))?;
                Some(Box::new(file))
            }
        };
        Ok(Self {
            out: out.map(Mutex::new),
            recent: Mutex::new(VecDeque::new()),
            readers,
        })
    }

    /// Keeps entries only in memory.
    pub fn in_memory() -> Self {
        Self {
            out: None,
            recent: Mutex::new(VecDeque::new()),
            readers: Vec::new(),
        }
    }

    pub fn write(&self, entry: Entry) {
        if let Some(out) = &self.out
            && let Ok(line) = serde_json::to_string(&entry)
        {
            let mut out = out.locked();
            if let Err(err) = writeln!(out, "{line}").and_then(|()| out.flush()) {
                tracing::error!("cannot write the audit log: {err}");
            }
        }
        let mut recent = self.recent.locked();
        if recent.len() == KEEP {
            recent.pop_back();
        }
        recent.push_front(entry);
    }

    /// The changes `caller` may see, newest first: everyone's where nobody signs in by
    /// name or the caller is in a reader group, otherwise their own.
    pub fn visible_to(&self, caller: &Caller) -> Vec<Entry> {
        let recent = self.recent.locked();
        match &caller.person {
            None => recent.iter().cloned().collect(),
            Some(person) if person.groups.iter().any(|g| self.readers.contains(g)) => {
                recent.iter().cloned().collect()
            }
            Some(person) => recent
                .iter()
                .filter(|e| e.person.as_deref() == Some(person.name.as_str()))
                .cloned()
                .collect(),
        }
    }

    /// Whether `caller` sees everyone's changes.
    pub fn sees_everyone(&self, caller: &Caller) -> bool {
        caller
            .person
            .as_ref()
            .is_none_or(|p| p.groups.iter().any(|g| self.readers.contains(g)))
    }
}

/// What the audit middleware of one Kubri needs, and what handlers of sockets use to
/// write down what they opened.
#[derive(Clone)]
pub struct Recorder {
    log: Arc<AuditLog>,
    kubri: Arc<Kubri>,
    caller: Caller,
    client: Option<String>,
}

impl Recorder {
    /// Writes down that `action` was done to `target`.
    pub async fn record(&self, action: &str, target: Option<Target>, result: Result<(), String>) {
        let context = self.kubri.cluster().await.map(|c| c.context);
        self.log.write(self.entry(action, context, target, None, result));
    }

    fn entry(
        &self,
        action: &str,
        context: Option<String>,
        target: Option<Target>,
        detail: Option<Value>,
        result: Result<(), String>,
    ) -> Entry {
        let person = self.caller.person.as_ref();
        Entry {
            time: now(),
            person: person.map(|p| p.name.clone()),
            groups: person.map(|p| p.groups.clone()).unwrap_or_default(),
            device: self.caller.device.clone(),
            client: self.client.clone(),
            context,
            action: action.to_owned(),
            target,
            detail,
            ok: result.is_ok(),
            error: result.err(),
        }
    }
}

/// The state of [`record`] for one Kubri.
#[derive(Clone)]
pub struct Audit {
    pub log: Arc<AuditLog>,
    pub kubri: Arc<Kubri>,
}

/// Writes every change down after it is made, and gives socket handlers a [`Recorder`].
pub async fn record(State(audit): State<Audit>, mut request: Request, next: Next) -> Response {
    let recorder = Recorder {
        log: audit.log.clone(),
        kubri: audit.kubri.clone(),
        caller: request.extensions().get::<Caller>().cloned().unwrap_or_default(),
        client: request
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| c.0.ip().to_string()),
    };
    // A call names what it does in its body.
    let is_call = request.method() == Method::POST && request.uri().path() == "/call";
    let route_action = action(request.method(), request.uri().path());
    if route_action.is_none() && !is_call {
        request.extensions_mut().insert(recorder);
        return next.run(request).await;
    }
    let (parts, body) = request.into_parts();
    let Ok(bytes) = to_bytes(body, MAX_BODY).await else {
        return (StatusCode::PAYLOAD_TOO_LARGE, "the request is too large").into_response();
    };
    let json: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    let call = json.get("call").and_then(Value::as_str);
    let Some(action) = route_action.or_else(|| call.and_then(call_action)) else {
        let mut request = Request::from_parts(parts, Body::from(bytes));
        request.extensions_mut().insert(recorder);
        return next.run(request).await;
    };
    // A dry run changes nothing. Decided by the call itself: a `dryRun` sent along with a call
    // that has none would otherwise keep a real change out of the log.
    if is_call && serde_json::from_value::<kubri_core::Request>(json.clone()).is_ok_and(|r| r.is_dry_run()) {
        return next.run(Request::from_parts(parts, Body::from(bytes))).await;
    }
    let (context, target) = context_and_target(&audit.kubri, &json, action).await;
    let detail = detail(&json);
    let response = next.run(Request::from_parts(parts, Body::from(bytes))).await;
    let favorites = action == "port-forward favorites";
    if response.status().is_success() && !favorites {
        audit
            .log
            .write(recorder.entry(action, context, target, detail, Ok(())));
        return response;
    }
    let (response, body) = read(response).await;
    // The app starts the favorite port-forwards on every connect; most of the time there are none.
    if favorites && body.as_ref() == b"[]" {
        return response;
    }
    let result = if response.status().is_success() {
        Ok(())
    } else {
        Err(error_message(response.status(), &body))
    };
    if let Err(err) = &result {
        tracing::info!(action, error = err, "change failed");
    }
    audit
        .log
        .write(recorder.entry(action, context, target, detail, result));
    response
}

/// The changes a route makes, by method and path. Sockets that open a shell, a plugin or a
/// local terminal are written down by their handlers, which know the target and the outcome.
fn action(method: &Method, path: &str) -> Option<&'static str> {
    Some(match (method.as_str(), path) {
        ("PUT", "/explain/key") => "change settings",
        _ => return None,
    })
}

/// The changes a call of the core's call table makes, by its name. Every call is here or in
/// [`UNRECORDED`], which a test checks, so a new call that changes something cannot miss the
/// audit log.
fn call_action(call: &str) -> Option<&'static str> {
    Some(match call {
        "replaceObject" => "edit",
        "patchObject" => "patch",
        "deleteObject" => "delete",
        "scale" => "scale",
        "restart" => "restart",
        "setImages" => "set image",
        "setResources" => "set resources",
        "setMemoryLimit" => "set memory limit",
        "debug" => "debug",
        "apply" => "apply",
        "triggerCronJob" => "trigger",
        "suspendCronJob" => "suspend",
        "gitops" => "gitops",
        "renewCertificate" => "renew certificate",
        "rollback" => "rollback",
        "helmRollback" => "helm rollback",
        "helmUninstall" => "helm uninstall",
        "helmChange" => "helm install or upgrade",
        "runPlugin" => "plugin",
        "startPortForward" => "port-forward",
        "startFavoriteForwards" => "port-forward favorites",
        "stopPortForward" => "stop port-forward",
        "reconnectPortForward" => "reconnect port-forward",
        "startBenchmark" => "benchmark",
        "cordon" => "cordon",
        "drain" => "drain",
        "unlock" => "unlock context",
        "lock" => "lock context",
        "addContexts" | "removeContext" => "change contexts",
        "setContextSettings"
        | "setDiffSettings"
        | "setHistorySettings"
        | "setConnectionSettings"
        | "setTerminalSettings"
        | "setExperimentalSettings"
        | "setLabelTemplates"
        | "setColumnSettings"
        | "setAgentSettings"
        | "setExplainSettings"
        | "setSavedSearches"
        | "copyFavoriteForwards" => "change settings",
        _ => return None,
    })
}

/// The calls that change nothing worth writing down: they read, or change only what this
/// browser sees, such as the connected context or a benchmark's results.
#[cfg(test)]
const UNRECORDED: &[&str] = &[
    "explainClis",
    "contexts",
    "reloadContexts",
    "kubeconfigFiles",
    "inspectKubeconfig",
    "switchContext",
    "cancelSwitch",
    "closeSnapshot",
    "resources",
    "refreshResources",
    "schema",
    "access",
    "whoAmI",
    "readableNamespaces",
    "guard",
    "settings",
    "history",
    "historyDetail",
    "getObject",
    "getObjectElsewhere",
    "preview",
    "fetchManifest",
    "drill",
    "usedBy",
    "managedBy",
    "events",
    "memoryFix",
    "scheduling",
    "serviceCheck",
    "capacity",
    "rightSizing",
    "search",
    "fleetCluster",
    "views",
    "renderView",
    "metrics",
    "pulse",
    "xray",
    "graph",
    "sanitize",
    "rbac",
    "permissions",
    "integrations",
    "charts",
    "usageHistory",
    "dashboards",
    "grafanaLogs",
    "grafanaNamespaceLogs",
    "integrationUrl",
    "lokiLogs",
    "portForwards",
    "portsInUse",
    "benchmarks",
    "stopBenchmark",
    "removeBenchmark",
    "helmReleases",
    "helmRelease",
    "helmHistory",
    "helmVersion",
    "helmChartValues",
    "helmSearch",
    "latestRelease",
    "k9sConfig",
    "k9sSkin",
    "localTerminalInfo",
    "localClusters",
];

/// The context and the object of a request: those it names, else those of the port-forward it
/// stops or reconnects, which may run in another context; else the connected context. Looked
/// up before the call, while the forward still runs.
async fn context_and_target(kubri: &Kubri, json: &Value, action: &str) -> (Option<String>, Option<Target>) {
    let forward = forward_of(kubri.port_forwards(), json);
    let target = target(json, action).or_else(|| {
        forward.as_ref().map(|f| Target {
            resource: Some(resource_name(&f.target.resource.plural, &f.target.resource.group)),
            namespace: f.target.namespace.clone(),
            name: Some(f.target.name.clone()),
        })
    });
    let context = match (named_context(json), forward) {
        (Some(context), _) => Some(context.to_owned()),
        (None, Some(forward)) => Some(forward.context),
        (None, None) => kubri.cluster().await.map(|c| c.context),
    };
    (context, target)
}

/// The port-forward among `forwards` that a call stops or reconnects, by its id.
fn forward_of(forwards: Vec<PortForwardInfo>, json: &Value) -> Option<PortForwardInfo> {
    let call = json.get("call").and_then(Value::as_str);
    if !matches!(call, Some("stopPortForward" | "reconnectPortForward")) {
        return None;
    }
    let id = json.get("id").and_then(Value::as_u64)?;
    forwards.into_iter().find(|f| u64::from(f.id) == id)
}

/// The context a request names: its target's, or the one favorites are copied to. None for
/// the connected context.
fn named_context(json: &Value) -> Option<&str> {
    let copied_to = (json.get("call").and_then(Value::as_str) == Some("copyFavoriteForwards"))
        .then(|| json.get("to"))
        .flatten();
    json.pointer("/target/context")
        .or(copied_to)
        .and_then(Value::as_str)
}

/// The object a request names: an object reference as `target`, a whole object, or a
/// node or Helm release by name.
fn target(json: &Value, action: &str) -> Option<Target> {
    let text = |value: &Value, key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
    if let Some(target) = json.get("target").filter(|t| t.is_object()) {
        let resource = target.get("resource").map(|r| {
            resource_name(
                r.get("plural").and_then(Value::as_str).unwrap_or_default(),
                r.get("group").and_then(Value::as_str).unwrap_or_default(),
            )
        });
        return Some(Target {
            resource,
            namespace: text(target, "namespace"),
            name: text(target, "name"),
        });
    }
    let name = text(json, "name")?;
    let resource = matches!(action, "cordon" | "drain").then(|| "nodes".to_owned());
    Some(Target {
        resource,
        namespace: text(json, "namespace"),
        name: Some(name),
    })
}

fn detail(json: &Value) -> Option<Value> {
    let found: serde_json::Map<String, Value> = DETAILS
        .iter()
        .filter_map(|key| json.get(*key).map(|v| ((*key).to_owned(), v.clone())))
        .collect();
    (!found.is_empty()).then_some(Value::Object(found))
}

/// The response again, and its body: an error, or the favorite port-forwards started. Both
/// are small.
async fn read(response: Response) -> (Response, axum::body::Bytes) {
    let (parts, body) = response.into_parts();
    match to_bytes(body, 1024 * 1024).await {
        Ok(bytes) => (Response::from_parts(parts, Body::from(bytes.clone())), bytes),
        Err(_) => (
            (StatusCode::BAD_GATEWAY, "the answer was too large").into_response(),
            Default::default(),
        ),
    }
}

/// The message of an error answer: `{"error": "..."}`, or its text.
fn error_message(status: StatusCode, body: &[u8]) -> String {
    serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_owned))
        .unwrap_or_else(|| {
            let text = String::from_utf8_lossy(body).trim().to_owned();
            if text.is_empty() { status.to_string() } else { text }
        })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Activity {
    /// Whether the entries are everyone's, or only the caller's own.
    everyone: bool,
    entries: Vec<Entry>,
}

/// `GET /activity`: the changes the caller may see.
pub async fn activity(State(log): State<Arc<AuditLog>>, Extension(caller): Extension<Caller>) -> Response {
    Json(Activity {
        everyone: log.sees_everyone(&caller),
        entries: log.visible_to(&caller),
    })
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::Router;
    use axum::routing::{get, post, put};
    use kubri_core::Person;
    use tower::ServiceExt;

    fn caller(name: &str, groups: &[&str]) -> Caller {
        Caller {
            session: Some(format!("{name}-session")),
            person: Some(Person {
                name: name.to_owned(),
                groups: groups.iter().map(|g| (*g).to_owned()).collect(),
            }),
            token: None,
            device: None,
        }
    }

    /// Answers every call with success, except a drain, which the cluster refuses.
    fn app(log: Arc<AuditLog>) -> Router {
        let kubri = Arc::new(Kubri::from_kubeconfig(Default::default()));
        let call = |Json(body): Json<Value>| async move {
            if body["call"] == "drain" {
                let error = serde_json::json!({ "error": "nodes \"n1\" is forbidden" });
                return (StatusCode::FORBIDDEN, Json(error));
            }
            (StatusCode::OK, Json(Value::Null))
        };
        Router::new()
            .route("/call", post(call))
            .route("/explain/key", put(|| async { Json(()) }))
            .route("/pods", get(|| async { Json(()) }))
            .layer(axum::middleware::from_fn_with_state(Audit { log, kubri }, record))
    }

    async fn send(app: &Router, method: &str, path: &str, who: &Caller, body: Value) -> StatusCode {
        let mut request = Request::builder()
            .method(method)
            .uri(path)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        request.extensions_mut().insert(who.clone());
        app.clone().oneshot(request).await.unwrap().status()
    }

    #[tokio::test]
    async fn calls_are_written_by_their_name() {
        let log = Arc::new(AuditLog::open(None, vec![]).unwrap());
        let app = app(log.clone());
        let alice = caller("alice", &[]);
        let add = serde_json::json!({ "call": "addContexts", "text": "", "names": ["one"] });
        assert_eq!(send(&app, "POST", "/call", &alice, add).await, StatusCode::OK);
        // A call that only reads is not written down.
        let read = serde_json::json!({ "call": "contexts" });
        assert_eq!(send(&app, "POST", "/call", &alice, read).await, StatusCode::OK);
        // Only a call that has a dry run of its own can skip the log with one.
        let posing =
            serde_json::json!({ "call": "addContexts", "text": "", "names": ["two"], "dryRun": true });
        assert_eq!(send(&app, "POST", "/call", &alice, posing).await, StatusCode::OK);
        let written = log.visible_to(&alice);
        assert_eq!(written.len(), 2);
        assert!(written.iter().all(|e| e.action == "change contexts" && e.ok));
    }

    #[test]
    fn a_forward_is_written_with_its_own_context() {
        let forward = |id: u32, context: &str| PortForwardInfo {
            id,
            context: context.into(),
            target: ObjectRef {
                context: None,
                resource: kubri_core::ResourceRef {
                    group: "apps".into(),
                    version: "v1".into(),
                    plural: "deployments".into(),
                },
                namespace: Some("shop".into()),
                name: "web".into(),
            },
            namespace: "shop".into(),
            pod: String::new(),
            pod_ready: false,
            waiting: false,
            moved: None,
            remote_port: 80,
            pod_port: 8080,
            address: String::new(),
            local_port: 8081,
            started: String::new(),
            connections: 0,
            total_connections: 0,
            bytes_sent: 0,
            bytes_received: 0,
            error: None,
            last_end: None,
        };
        let forwards = || vec![forward(1, "dev"), forward(2, "prod")];
        for call in ["stopPortForward", "reconnectPortForward"] {
            let json = serde_json::json!({ "call": call, "id": 2 });
            assert_eq!(forward_of(forwards(), &json).unwrap().context, "prod");
        }
        // Another call with an id, or a forward that is gone, names none.
        let other = serde_json::json!({ "call": "stopBenchmark", "id": 2 });
        assert!(forward_of(forwards(), &other).is_none());
        let gone = serde_json::json!({ "call": "stopPortForward", "id": 3 });
        assert!(forward_of(forwards(), &gone).is_none());
    }

    #[test]
    fn every_call_says_whether_it_is_written_down() {
        for name in kubri_core::Request::names() {
            let recorded = call_action(&name).is_some();
            let unrecorded = UNRECORDED.contains(&name.as_str());
            assert!(
                recorded != unrecorded,
                "{name} must be in call_action if it changes something, or in UNRECORDED"
            );
        }
        let names = kubri_core::Request::names();
        for name in UNRECORDED {
            assert!(names.iter().any(|n| n == name), "{name} is not a call");
        }
    }

    /// The audit log and the rights of remote devices judge each call on their own lists, so
    /// they must agree: what changes the cluster is written down, and nothing written down
    /// passes for a read that any device may make.
    #[test]
    fn written_calls_are_never_reads_for_a_device() {
        use kubri_core::{Call, Effect};
        for &call in Call::ALL {
            let name = call.name();
            let written = call_action(&name).is_some();
            match call.effect() {
                Effect::ChangesCluster => {
                    assert!(written, "{name} changes the cluster but is not written down")
                }
                Effect::Reads => assert!(
                    !written,
                    "{name} is written down but counts as a read for devices"
                ),
                Effect::UsesComputer => {}
            }
        }
    }

    #[tokio::test]
    async fn changes_are_written_with_who_what_and_how_it_went() {
        let path = std::env::temp_dir().join(format!("kubri-audit-test-{}.jsonl", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let log = Arc::new(AuditLog::open(path.to_str(), vec!["admins".into()]).unwrap());
        let app = app(log.clone());
        let alice = caller("alice", &["devs"]);
        let bob = caller("bob", &["admins"]);
        let target = serde_json::json!({
            "target": {
                "context": "prod",
                "resource": {"group": "apps", "version": "v1", "plural": "deployments"},
                "namespace": "shop",
                "name": "web"
            },
            "replicas": 3
        });
        let mut scale = target;
        scale["call"] = "scale".into();
        assert_eq!(send(&app, "POST", "/call", &alice, scale).await, StatusCode::OK);
        let drain = serde_json::json!({ "call": "drain", "name": "n1" });
        assert_eq!(
            send(&app, "POST", "/call", &bob, drain).await,
            StatusCode::FORBIDDEN
        );
        // Reading, dry runs and the key itself are not written down.
        assert_eq!(
            send(&app, "GET", "/pods", &alice, Value::Null).await,
            StatusCode::OK
        );
        let dry =
            serde_json::json!({ "call": "helmChange", "name": "x", "namespace": "shop", "dryRun": true });
        send(&app, "POST", "/call", &alice, dry).await;
        let key = serde_json::json!({ "key": "sk-secret" });
        send(&app, "PUT", "/explain/key", &alice, key).await;

        let written = std::fs::read_to_string(&path).unwrap();
        assert!(!written.contains("sk-secret"));
        let lines: Vec<Value> = written
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 3, "{written}");
        assert_eq!(lines[0]["person"], "alice");
        assert_eq!(lines[0]["groups"], serde_json::json!(["devs"]));
        assert_eq!(lines[0]["context"], "prod");
        assert_eq!(lines[0]["action"], "scale");
        assert_eq!(
            lines[0]["target"],
            serde_json::json!({"resource": "deployments.apps", "namespace": "shop", "name": "web"})
        );
        assert_eq!(lines[0]["detail"], serde_json::json!({"replicas": 3}));
        assert_eq!(lines[0]["ok"], true);
        assert_eq!(lines[1]["action"], "drain");
        assert_eq!(
            lines[1]["target"],
            serde_json::json!({"resource": "nodes", "name": "n1"})
        );
        assert_eq!(lines[1]["ok"], false);
        assert_eq!(lines[1]["error"], "nodes \"n1\" is forbidden");
        assert_eq!(lines[2]["action"], "change settings");
        let time = lines[0]["time"].as_str().unwrap();
        assert!(
            time.ends_with('Z') && time.len() == "2026-11-05T00:36:28.040Z".len(),
            "{time}"
        );

        // Alice sees her own changes; Bob, in a reader group, sees everyone's.
        let mine = log.visible_to(&alice);
        assert_eq!(mine.len(), 2);
        assert!(mine.iter().all(|e| e.person.as_deref() == Some("alice")));
        assert!(!log.sees_everyone(&alice));
        assert_eq!(log.visible_to(&bob).len(), 3);
        assert_eq!(log.visible_to(&bob)[0].action, "change settings");
        // Without people signing in by name, everyone shares one identity.
        assert_eq!(log.visible_to(&Caller::default()).len(), 3);
        std::fs::remove_file(&path).unwrap();
    }

    #[tokio::test]
    async fn favorites_copied_to_another_context_are_written_for_that_context() {
        let log = Arc::new(AuditLog::open(None, vec![]).unwrap());
        let app = app(log.clone());
        let alice = caller("alice", &[]);
        let copy = serde_json::json!({ "call": "copyFavoriteForwards", "to": "prod", "favorites": [] });
        assert_eq!(send(&app, "POST", "/call", &alice, copy).await, StatusCode::OK);
        let written = log.visible_to(&alice);
        assert_eq!(written.len(), 1);
        assert_eq!(written[0].action, "change settings");
        assert_eq!(written[0].context.as_deref(), Some("prod"));
    }

    #[test]
    fn only_the_newest_changes_are_kept() {
        let log = AuditLog::open(None, vec![]).unwrap();
        let recorder = Recorder {
            log: Arc::new(AuditLog::open(None, vec![]).unwrap()),
            kubri: Arc::new(Kubri::from_kubeconfig(Default::default())),
            caller: Caller::default(),
            client: None,
        };
        for i in 0..KEEP + 5 {
            log.write(recorder.entry(&format!("change {i}"), None, None, None, Ok(())));
        }
        let entries = log.visible_to(&Caller::default());
        assert_eq!(entries.len(), KEEP);
        assert_eq!(entries[0].action, format!("change {}", KEEP + 4));
    }
}
