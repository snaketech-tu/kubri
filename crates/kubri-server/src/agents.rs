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

pub struct Agents {
    kubri: Arc<Kubri>,
    hub: Arc<Hub>,
    http: Arc<HttpState>,
    url: String,
    token_error: Option<String>,
}

impl Agents {
    /// The MCP server of this web server: a Kubri of its own, read-only when `read_only`.
    pub fn new(kubri: Arc<Kubri>, addr: SocketAddr, read_only: bool) -> Arc<Self> {
        let hub = Arc::new(Hub::for_this_computer());
        let (token, token_error) = match kubri_mcp::http::token() {
            Ok(token) => (token, None),
            Err(err) => (String::new(), Some(format!("cannot keep a token: {err}"))),
        };
        let (on, named, made) = (kubri.clone(), kubri.clone(), hub.clone());
        let http = Arc::new(HttpState::new(
            Mcp::load(None, Transport::Http, hub.clone(), read_only),
            token,
            Box::new(move || on.settings().agents.http),
            Box::new(move || named.settings().agents.named.into_iter().map(|a| a.id).collect()),
            Box::new(move |id| Mcp::load(Some(id), Transport::Http, made.clone(), read_only)),
        ));
        let host = if addr.ip().is_unspecified() {
            SocketAddr::from(([127, 0, 0, 1], addr.port()))
        } else {
            addr
        };
        Arc::new(Self {
            kubri,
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
        Connection {
            url: (on && self.token_error.is_none()).then(|| self.url.clone()),
            error: if on { self.token_error.clone() } else { None },
            token: (!token.is_empty()).then_some(token),
            tokens: self.http.named_tokens(),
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
                    tokens: Default::default(),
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

/// Which token `/agents/token` makes anew: a named agent's, or the shared one.
#[derive(Deserialize, Default)]
struct NewToken {
    id: Option<String>,
}

async fn new_token(
    State(agents): State<Arc<Agents>>,
    body: Option<Json<NewToken>>,
) -> Result<Json<Connection>, (StatusCode, String)> {
    let failed = |e: std::io::Error| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    match body.unwrap_or_default().0.id {
        Some(id) => {
            agents.http.new_named_token(&id).map_err(failed)?;
        }
        None => {
            let token = kubri_mcp::http::new_token().map_err(failed)?;
            *agents.http.token.write().unwrap_or_else(|e| e.into_inner()) = token;
        }
    }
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
