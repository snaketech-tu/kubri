//! MCP over streamable HTTP, served by the running Kubri on localhost: `POST /mcp` with one
//! JSON-RPC message, answered with JSON. Every request needs the bearer token from Kubri's
//! settings, and requests from web pages on other sites are refused.

use std::collections::{BTreeMap, HashMap};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use kubri_core::Locked;
use serde_json::{Value, json};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use crate::{Mcp, parse_error};

/// Makes the server of the named agent with the id it is given.
pub type MakeServer = Box<dyn Fn(&str) -> Arc<Mcp> + Send + Sync>;

/// A named agent's token and, once it called, its server.
struct Named {
    token: String,
    mcp: Option<Arc<Mcp>>,
}

pub struct HttpState {
    /// The server for agents that use the shared token.
    pub mcp: Arc<Mcp>,
    /// The shared bearer token; [`new_token`] makes another.
    pub token: std::sync::RwLock<String>,
    /// Whether the endpoint is on now; the settings can turn it off at any time.
    pub enabled: Box<dyn Fn() -> bool + Send + Sync>,
    /// The ids of the named agents the settings list now.
    named: Box<dyn Fn() -> Vec<String> + Send + Sync>,
    /// Makes the server of a named agent, with a Kubri of its own acting for it.
    make: MakeServer,
    /// Named agents' tokens and servers, by id, read or made on first use.
    agents: std::sync::Mutex<HashMap<String, Named>>,
    /// Where named agents' tokens are kept, one file per agent.
    tokens_dir: Option<PathBuf>,
}

impl HttpState {
    pub fn new(
        mcp: Arc<Mcp>,
        token: String,
        enabled: Box<dyn Fn() -> bool + Send + Sync>,
        named: Box<dyn Fn() -> Vec<String> + Send + Sync>,
        make: MakeServer,
    ) -> Self {
        Self {
            mcp,
            token: std::sync::RwLock::new(token),
            enabled,
            named,
            make,
            agents: Default::default(),
            tokens_dir: kubri_core::config_dir().map(|d| d.join("mcp-tokens")),
        }
    }

    #[cfg(test)]
    fn keeping_tokens_in(mut self, dir: PathBuf) -> Self {
        self.tokens_dir = Some(dir);
        self
    }

    fn token_path(&self, id: &str) -> std::io::Result<PathBuf> {
        // The id names a file: only what the settings accept as an id may get here.
        if !kubri_core::valid_agent_id(id) {
            return Err(std::io::Error::other(format!("`{id}` is not an agent id")));
        }
        let dir = self
            .tokens_dir
            .as_ref()
            .ok_or_else(|| std::io::Error::other("there is no config folder"))?;
        Ok(dir.join(id))
    }

    /// Deletes the tokens of named agents not in `ids`.
    fn prune_tokens(&self, ids: &[String]) {
        let Some(Ok(entries)) = self.tokens_dir.as_ref().map(std::fs::read_dir) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !ids.contains(&name) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    /// The tokens of the named agents the settings list, by id. Tokens of agents no longer
    /// listed are deleted, so an agent removed and added again gets a new one.
    pub fn named_tokens(&self) -> BTreeMap<String, String> {
        let ids = (self.named)();
        let mut agents = self.agents.locked();
        agents.retain(|id, _| ids.contains(id));
        self.prune_tokens(&ids);
        let mut tokens = BTreeMap::new();
        for id in ids {
            if let Some(token) = self.token_in(&mut agents, &id) {
                tokens.insert(id, token);
            }
        }
        tokens
    }

    /// Gives the named agent `id` a new token; the old one is refused from now on.
    pub fn new_named_token(&self, id: &str) -> std::io::Result<String> {
        if !(self.named)().iter().any(|n| n == id) {
            return Err(std::io::Error::other(format!(
                "there is no agent with the id `{id}`"
            )));
        }
        let token = write_token(&self.token_path(id)?)?;
        self.agents.locked().insert(
            id.to_owned(),
            Named {
                token: token.clone(),
                mcp: None,
            },
        );
        Ok(token)
    }

    fn token_in(&self, agents: &mut HashMap<String, Named>, id: &str) -> Option<String> {
        if let Some(named) = agents.get(id) {
            return Some(named.token.clone());
        }
        let token = self
            .token_path(id)
            .and_then(|path| read_or_make(&path))
            .inspect_err(|err| tracing::warn!("cannot keep a token for agent {id}: {err}"))
            .ok()?;
        agents.insert(
            id.to_owned(),
            Named {
                token: token.clone(),
                mcp: None,
            },
        );
        Some(token)
    }

    /// The server for the agent whose token `given` is, if any.
    fn server_for(&self, given: &str) -> Option<Arc<Mcp>> {
        let shared = self.token.read().unwrap_or_else(|e| e.into_inner()).clone();
        if !shared.is_empty() && same(given.as_bytes(), shared.as_bytes()) {
            return Some(self.mcp.clone());
        }
        let ids = (self.named)();
        let mut agents = self.agents.locked();
        // An agent removed in the settings is locked out at once, and gets a new token if it
        // is added again.
        if agents.keys().any(|id| !ids.contains(id)) {
            agents.retain(|id, _| ids.contains(id));
            self.prune_tokens(&ids);
        }
        for id in &ids {
            let Some(token) = self.token_in(&mut agents, id) else {
                continue;
            };
            if !same(given.as_bytes(), token.as_bytes()) {
                continue;
            }
            let named = agents.get_mut(id)?;
            return Some(named.mcp.get_or_insert_with(|| (self.make)(id)).clone());
        }
        None
    }
}

/// The `/mcp` route.
pub fn router(state: Arc<HttpState>) -> Router {
    Router::new()
        .route("/mcp", post(message).get(no_stream).delete(no_stream))
        .with_state(state)
}

fn refuse(status: StatusCode, message: &str) -> Response {
    (status, axum::Json(json!({ "error": message }))).into_response()
}

/// Whether a request may come from where its `Origin` says: no origin (not a browser), or a
/// page on this computer. This stops other sites from reaching the endpoint through DNS
/// rebinding.
fn local_origin(headers: &HeaderMap) -> bool {
    let Some(origin) = headers.get(header::ORIGIN) else {
        return true;
    };
    let Ok(origin) = origin.to_str() else {
        return false;
    };
    let host = origin
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(origin)
        .trim_end_matches('/');
    let host = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => host.split(':').next().unwrap_or(""),
    };
    matches!(host, "localhost" | "127.0.0.1" | "::1")
}

/// Compares in constant time, so the token cannot be guessed from response times.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

/// The server for this request's agent, or why the request is refused.
fn checked(state: &HttpState, headers: &HeaderMap) -> Result<Arc<Mcp>, Box<Response>> {
    if !(state.enabled)() {
        return Err(Box::new(refuse(
            StatusCode::NOT_FOUND,
            "MCP over HTTP is off; turn it on under Settings → AI agents in Kubri",
        )));
    }
    if !local_origin(headers) {
        return Err(Box::new(refuse(
            StatusCode::FORBIDDEN,
            "requests from other sites are refused",
        )));
    }
    bearer(headers)
        .and_then(|given| state.server_for(given))
        .ok_or_else(|| {
            Box::new(refuse(
                StatusCode::UNAUTHORIZED,
                "missing or wrong token; Kubri's settings show the right one",
            ))
        })
}

async fn message(State(state): State<Arc<HttpState>>, headers: HeaderMap, body: Bytes) -> Response {
    let mcp = match checked(&state, &headers) {
        Ok(mcp) => mcp,
        Err(refused) => return *refused,
    };
    let message: Value = match serde_json::from_slice(&body) {
        Ok(message) => message,
        Err(err) => {
            return (StatusCode::BAD_REQUEST, axum::Json(parse_error(&err.to_string()))).into_response();
        }
    };
    match mcp.handle(message).await {
        Some(answer) => axum::Json(answer).into_response(),
        // Notifications and responses are accepted without a body.
        None => StatusCode::ACCEPTED.into_response(),
    }
}

/// Kubri sends nothing on its own, so it offers no event stream and no sessions to end.
async fn no_stream(State(state): State<Arc<HttpState>>, headers: HeaderMap) -> Response {
    if let Err(refused) = checked(&state, &headers) {
        return *refused;
    }
    StatusCode::METHOD_NOT_ALLOWED.into_response()
}

fn token_path() -> Option<PathBuf> {
    kubri_core::config_dir().map(|d| d.join("mcp-token"))
}

/// The token agents send, made on first use and kept in Kubri's config folder, readable only
/// by the user.
pub fn token() -> std::io::Result<String> {
    let path = token_path().ok_or_else(|| std::io::Error::other("there is no config folder"))?;
    read_or_make(&path)
}

fn read_or_make(path: &std::path::Path) -> std::io::Result<String> {
    match std::fs::read_to_string(path) {
        Ok(token) if !token.trim().is_empty() => Ok(token.trim().to_owned()),
        _ => write_token(path),
    }
}

/// Makes a new token; agents using the old one are refused from now on.
pub fn new_token() -> std::io::Result<String> {
    let path = token_path().ok_or_else(|| std::io::Error::other("there is no config folder"))?;
    write_token(&path)
}

fn write_token(path: &std::path::Path) -> std::io::Result<String> {
    let mut bytes = [0u8; 24];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes)
        .map_err(|_| std::io::Error::other("no random numbers"))?;
    let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    std::io::Write::write_all(&mut options.open(path)?, token.as_bytes())?;
    Ok(token)
}

/// An endpoint of its own on `127.0.0.1:port`, for the desktop app. Dropping the sender stops it.
pub async fn serve(
    port: u16,
    state: Arc<HttpState>,
) -> std::io::Result<(oneshot::Sender<()>, JoinHandle<()>)> {
    let listener = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], port))).await?;
    let (stop, stopped) = oneshot::channel::<()>();
    let task = tokio::spawn(async move {
        let serving = axum::serve(listener, router(state)).with_graceful_shutdown(async {
            let _ = stopped.await;
        });
        if let Err(err) = serving.await {
            tracing::warn!("the MCP endpoint stopped: {err}");
        }
    });
    Ok((stop, task))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Hub, Transport};
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    fn state(enabled: bool) -> Arc<HttpState> {
        let kubri = Arc::new(kubri_core::Kubri::from_kubeconfig(Default::default()));
        let hub = Arc::new(Hub::new(None));
        Arc::new(HttpState::new(
            Arc::new(Mcp::new(kubri, Transport::Http, hub.clone())),
            "secret".into(),
            Box::new(move || enabled),
            Box::new(Vec::new),
            Box::new(move |_| {
                let kubri = Arc::new(kubri_core::Kubri::from_kubeconfig(Default::default()));
                Arc::new(Mcp::new(kubri, Transport::Http, hub.clone()))
            }),
        ))
    }

    fn app(enabled: bool) -> Router {
        router(state(enabled))
    }

    fn request(token: Option<&str>, origin: Option<&str>, body: &str) -> Request<Body> {
        let mut builder = Request::post("/mcp").header("content-type", "application/json");
        if let Some(token) = token {
            builder = builder.header("authorization", format!("Bearer {token}"));
        }
        if let Some(origin) = origin {
            builder = builder.header("origin", origin);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    const PING: &str = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;

    #[tokio::test]
    async fn needs_the_token_a_local_origin_and_the_setting() {
        let status = |r: Response| r.status();
        assert_eq!(
            status(app(true).oneshot(request(None, None, PING)).await.unwrap()),
            401
        );
        assert_eq!(
            status(
                app(true)
                    .oneshot(request(Some("nope"), None, PING))
                    .await
                    .unwrap()
            ),
            401
        );
        assert_eq!(
            status(
                app(true)
                    .oneshot(request(Some("secret"), Some("https://evil.example"), PING))
                    .await
                    .unwrap()
            ),
            403
        );
        assert_eq!(
            status(
                app(false)
                    .oneshot(request(Some("secret"), None, PING))
                    .await
                    .unwrap()
            ),
            404
        );

        let answer = app(true)
            .oneshot(request(Some("secret"), Some("http://localhost:6274"), PING))
            .await
            .unwrap();
        assert_eq!(answer.status(), 200);
        let body = answer.into_body().collect().await.unwrap().to_bytes();
        let body: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["result"], json!({}));
    }

    #[tokio::test]
    async fn accepts_notifications_without_a_body() {
        let notification = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
        let answer = app(true)
            .oneshot(request(Some("secret"), None, notification))
            .await
            .unwrap();
        assert_eq!(answer.status(), 202);
    }

    #[tokio::test]
    async fn named_agents_have_tokens_of_their_own() {
        let dir = std::env::temp_dir().join(format!("kubri-mcp-tokens-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let listed = Arc::new(std::sync::Mutex::new(vec!["codex".to_owned()]));
        let ids = listed.clone();
        let hub = Arc::new(Hub::new(None));
        let state = Arc::new(
            HttpState::new(
                Arc::new(Mcp::new(
                    Arc::new(kubri_core::Kubri::from_kubeconfig(Default::default())),
                    Transport::Http,
                    hub.clone(),
                )),
                "secret".into(),
                Box::new(|| true),
                Box::new(move || ids.lock().unwrap().clone()),
                Box::new(move |_| {
                    let kubri = Arc::new(kubri_core::Kubri::from_kubeconfig(Default::default()));
                    Arc::new(Mcp::new(kubri, Transport::Http, hub.clone()))
                }),
            )
            .keeping_tokens_in(dir.clone()),
        );
        let tokens = state.named_tokens();
        let codex = tokens["codex"].clone();
        assert_eq!(codex.len(), 48);
        assert_ne!(codex, "secret");
        assert_eq!(std::fs::read_to_string(dir.join("codex")).unwrap(), codex);
        let named = state.server_for(&codex).unwrap();
        assert!(!Arc::ptr_eq(&named, &state.mcp));
        assert!(
            Arc::ptr_eq(&state.server_for(&codex).unwrap(), &named),
            "one server per agent"
        );
        assert!(Arc::ptr_eq(&state.server_for("secret").unwrap(), &state.mcp));
        assert!(state.server_for("nope").is_none());
        let status = router(state.clone())
            .oneshot(request(Some(&codex), None, PING))
            .await
            .unwrap()
            .status();
        assert_eq!(status, 200);

        let renewed = state.new_named_token("codex").unwrap();
        assert!(state.server_for(&codex).is_none(), "the old token is refused");
        assert!(state.server_for(&renewed).is_some());
        assert!(
            state.new_named_token("cursor").is_err(),
            "only listed agents get tokens"
        );

        listed.lock().unwrap().clear();
        assert!(
            state.server_for(&renewed).is_none(),
            "a removed agent is refused at once"
        );
        listed.lock().unwrap().push("codex".into());
        assert!(
            state.server_for(&renewed).is_none(),
            "added again, it gets a new token"
        );
        listed.lock().unwrap().clear();
        assert!(state.named_tokens().is_empty());
        assert!(!dir.join("codex").exists(), "its token is deleted");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tells_local_origins() {
        let origin = |o: &str| {
            let mut headers = HeaderMap::new();
            headers.insert(header::ORIGIN, o.parse().unwrap());
            local_origin(&headers)
        };
        assert!(origin("http://localhost:3000"));
        assert!(origin("http://127.0.0.1"));
        assert!(origin("http://[::1]:8080"));
        assert!(!origin("http://localhost.evil.example"));
        assert!(!origin("null"));
    }
}
