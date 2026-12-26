//! AI agents: Kubri's MCP endpoint at `/mcp`, and the routes the settings page and the
//! confirmation dialog use.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use kubri_core::Kubri;
use kubri_mcp::http::HttpState;
use kubri_mcp::{CallRecord, ConfirmRequest, Connection, Hub, Mcp, Transport};
use serde::Deserialize;

/// Why agents cannot connect to a server not started with `--agents`.
const NOT_ALLOWED: &str =
    "AI agents can connect only when the server is started with --agents or KUBRI_AGENTS=true";

pub struct Agents {
    kubri: Arc<Kubri>,
    /// Started with `--agents`: without it the endpoint stays off whatever the settings say.
    allowed: bool,
    hub: Arc<Hub>,
    http: Arc<HttpState>,
    url: String,
    token_error: Option<String>,
}

impl Agents {
    /// The MCP server of this web server: a Kubri of its own, read-only when `read_only`, on
    /// only when `allowed`.
    pub fn new(kubri: Arc<Kubri>, addr: SocketAddr, read_only: bool, allowed: bool) -> Arc<Self> {
        let hub = Arc::new(Hub::for_this_computer());
        let agent = Arc::new(Kubri::load());
        if read_only {
            agent.set_read_only();
        }
        hub.set_for_the_browser();
        let (token, token_error) = match kubri_mcp::http::token() {
            Ok(token) => (token, None),
            Err(err) => (String::new(), Some(format!("cannot keep a token: {err}"))),
        };
        let settings = kubri.clone();
        let http = Arc::new(HttpState {
            mcp: Arc::new(Mcp::new(agent, Transport::Http, hub.clone())),
            token: std::sync::RwLock::new(token),
            enabled: Box::new(move || allowed && settings.settings().agents.http),
        });
        let host = if addr.ip().is_unspecified() {
            SocketAddr::from(([127, 0, 0, 1], addr.port()))
        } else {
            addr
        };
        Arc::new(Self {
            kubri,
            allowed,
            hub,
            http,
            url: format!("http://{host}/mcp"),
            token_error,
        })
    }

    /// `/mcp`, for agents; it checks its own token.
    pub fn endpoint(&self) -> Router {
        kubri_mcp::http::router(self.http.clone())
    }

    /// The routes for the Kubri window, behind its sign-in.
    pub fn router(self: &Arc<Self>) -> Router {
        Router::new()
            .route("/agents", get(connection))
            .route("/agents/token", post(new_token))
            .route("/agents/pending", get(pending))
            .route("/agents/answer", post(answer))
            .route("/agents/calls", get(calls))
            .with_state(self.clone())
    }

    fn connection(&self) -> Connection {
        let on = self.kubri.settings().agents.http;
        let token = self.http.token.read().unwrap_or_else(|e| e.into_inner()).clone();
        let error = if !self.allowed {
            Some(NOT_ALLOWED.to_owned())
        } else if on {
            self.token_error.clone()
        } else {
            None
        };
        Connection {
            url: (self.allowed && on && self.token_error.is_none()).then(|| self.url.clone()),
            error,
            token: (!token.is_empty()).then_some(token),
            command: kubri_mcp::stdio_command(),
        }
    }
}

/// The routes for a Kubri shared by a team, where agents cannot connect: they would act
/// with the server's own credentials, not as the person who let them in.
pub fn off() -> Router {
    const WHY: &str = "AI agents cannot connect to a Kubri shared by a team yet: they would act with the server's own credentials.";
    Router::new()
        .route(
            "/agents",
            get(|| async {
                Json(Connection {
                    url: None,
                    error: Some(WHY.into()),
                    token: None,
                    command: kubri_mcp::stdio_command(),
                })
            }),
        )
        .route("/agents/token", post(|| async { (StatusCode::FORBIDDEN, WHY) }))
        .route(
            "/agents/pending",
            get(|| async { Json(Vec::<ConfirmRequest>::new()) }),
        )
        .route("/agents/answer", post(|| async { Json(false) }))
        .route("/agents/calls", get(|| async { Json(Vec::<CallRecord>::new()) }))
}

async fn connection(State(agents): State<Arc<Agents>>) -> Json<Connection> {
    Json(agents.connection())
}

async fn new_token(State(agents): State<Arc<Agents>>) -> Result<Json<Connection>, (StatusCode, String)> {
    let token =
        kubri_mcp::http::new_token().map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    *agents.http.token.write().unwrap_or_else(|e| e.into_inner()) = token;
    Ok(Json(agents.connection()))
}

async fn pending(State(agents): State<Arc<Agents>>) -> Json<Vec<ConfirmRequest>> {
    Json(agents.hub.pending())
}

#[derive(Deserialize)]
struct Answer {
    id: u64,
    allow: bool,
}

async fn answer(State(agents): State<Arc<Agents>>, Json(answer): Json<Answer>) -> Json<bool> {
    Json(agents.hub.answer(answer.id, answer.allow))
}

async fn calls(State(agents): State<Arc<Agents>>) -> Json<Vec<CallRecord>> {
    Json(agents.hub.calls())
}
