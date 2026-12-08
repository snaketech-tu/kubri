//! The routes devices reach: the UI's files, pairing and signing in, and the API of a signed-in
//! device, which confirms changes with the device's passkey.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Instant;

use axum::body::{Body, Bytes, to_bytes};
use axum::extract::ws::WebSocketUpgrade;
use axum::extract::{ConnectInfo, Path, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, post};
use axum::{Extension, Json, Router};
use kubri_core::{Effect, Kubri, Locked};
use kubri_remote::Refusal;
use ring::digest;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::watch;
use tower::ServiceExt;

use super::passkey::{self, Assertion};
use super::sessions::{CHALLENGE_FOR, Limits, Purpose, Session, Tickets};
use super::store::{self, APPROVED_FOR, Passkey, Stored, ms, now_ms};
use super::{BAD_NAME, NOT_PUBLISHED, Remote, State as Shared, assets, pairing, random};
use crate::api::{self, Ending};
use crate::audit::{self, Audit, Recorder};
use crate::caller::Caller;

/// The session cookie: sent only over HTTPS, only to this address, never to scripts.
const COOKIE: &str = "__Host-kubri_remote";
/// The header that carries a passkey's confirmation of a request.
const CONFIRM: &str = "kubri-confirm";
/// The largest request a device sends.
const MAX_BODY: usize = 8 * 1024 * 1024;

const SIGN_IN: &str = "sign in on this device first";
const CONFIRM_FIRST: &str = "confirm this with your passkey";
const NOT_CONFIRMED: &str = "the confirmation was not accepted; try again";
const PAIRING_GONE: &str = "this pairing code is used up or has expired; show a new one at the computer";
const NOT_ACCEPTED: &str = "the passkey was not accepted";
const APPROVAL_ENDED: &str = "the approval of this device has ended; approve it again at the computer";
const TOO_MANY: &str = "too many failed tries; wait 10 minutes";
const WRONG_PAGE: &str = "this request did not come from Kubri's page";
const NO_SHELL: &str = "the shell was not confirmed or the confirmation has expired; open it again";

pub(super) fn router(remote: Arc<Remote>) -> Router {
    let api = Router::new()
        .route("/session", get(session))
        .route("/logout", post(logout))
        .route("/remote/pair", post(pair))
        .route("/remote/pair/{id}", get(pair_progress))
        .route("/remote/register", post(register))
        .route("/remote/challenge", post(challenge))
        .route("/remote/sign-in", post(sign_in))
        .route("/remote/secrets", post(secrets))
        .route("/remote/terminal", post(terminal_ticket))
        .fallback(device_api);
    Router::new()
        .nest("/api", api)
        .fallback(asset)
        .layer(from_fn_with_state(Arc::clone(&remote), checks))
        .with_state(remote)
}

/// Where a request came from, as the provider saw it.
#[derive(Debug, Clone, Copy)]
struct Peer {
    address: Option<IpAddr>,
}

/// Lets a request in only through the provider and, when it changes something or opens a
/// socket, only from Kubri's page; puts security headers on every answer.
async fn checks(State(remote): State<Arc<Remote>>, mut request: Request, next: Next) -> Response {
    let api = request.uri().path().starts_with("/api/");
    let mut response = match remote.admit(&request) {
        Ok(peer) => {
            request.extensions_mut().insert(peer);
            if let Some(address) = peer.address {
                // The audit log writes down the device's address, not the provider's.
                request
                    .extensions_mut()
                    .insert(ConnectInfo(SocketAddr::new(address, 0)));
            }
            next.run(request).await
        }
        Err(stop) => stop.into_response(),
    };
    let headers = response.headers_mut();
    assets::secure(headers, &remote.csp);
    if api {
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    response
}

impl Remote {
    fn admit(&self, request: &Request) -> Result<Peer, Stop> {
        // Only the provider's proxy on this computer connects; it alone sets the headers below.
        let connected = request.extensions().get::<ConnectInfo<SocketAddr>>();
        if connected.is_some_and(|ConnectInfo(from)| !from.ip().is_loopback()) {
            return Err(stop(
                StatusCode::FORBIDDEN,
                &Refusal::NotThroughProvider.to_string(),
            ));
        }
        let state = self.state.locked();
        let Some(reach) = &state.reach else {
            return Err(stop(StatusCode::SERVICE_UNAVAILABLE, NOT_PUBLISHED));
        };
        let headers = request.headers();
        let host = headers.get(header::HOST).and_then(|h| h.to_str().ok());
        if let Err(refusal) = reach.gate.sender(host, headers) {
            let status = match refusal {
                Refusal::WrongHost => StatusCode::MISDIRECTED_REQUEST,
                _ => StatusCode::FORBIDDEN,
            };
            return Err(stop(status, &refusal.to_string()));
        }
        let safe = matches!(*request.method(), Method::GET | Method::HEAD);
        let socket = headers.contains_key(header::UPGRADE);
        if (!safe || socket)
            && headers.get(header::ORIGIN).and_then(|o| o.to_str().ok()) != Some(&reach.origin)
        {
            return Err(stop(StatusCode::FORBIDDEN, WRONG_PAGE));
        }
        Ok(Peer {
            address: forwarded(headers),
        })
    }
}

/// The address the provider names as the sender: the last one, which it set itself.
fn forwarded(headers: &HeaderMap) -> Option<IpAddr> {
    let last = headers.get_all("x-forwarded-for").iter().next_back()?;
    last.to_str().ok()?.rsplit(',').next()?.trim().parse().ok()
}

/// An answer that ends a request early: its status and body.
struct Stop(StatusCode, Value);

impl IntoResponse for Stop {
    fn into_response(self) -> Response {
        (self.0, Json(self.1)).into_response()
    }
}

fn stop(status: StatusCode, message: &str) -> Stop {
    Stop(status, json!({ "error": message }))
}

fn refuse(status: StatusCode, message: &str) -> Response {
    stop(status, message).into_response()
}

/// The UI's files; any other path without an extension is the UI's page.
async fn asset(State(remote): State<Arc<Remote>>, method: Method, uri: Uri) -> Response {
    if !matches!(method, Method::GET | Method::HEAD) {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let path = uri.path().trim_start_matches('/');
    let page = path.rsplit('/').next().is_none_or(|name| !name.contains('.'));
    let (file, asset) = match remote
        .assets
        .get(if path.is_empty() { "index.html" } else { path })
    {
        Some(asset) => (path, asset),
        None if page => match remote.assets.get("index.html") {
            Some(asset) => ("index.html", asset),
            None => return StatusCode::NOT_FOUND.into_response(),
        },
        None => return StatusCode::NOT_FOUND.into_response(),
    };
    // Files whose names carry a hash of their content never change.
    let cache = if file.starts_with("_app/immutable/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let mime =
        HeaderValue::from_str(&asset.mime).unwrap_or(HeaderValue::from_static("application/octet-stream"));
    (
        [
            (header::CONTENT_TYPE, mime),
            (header::CACHE_CONTROL, HeaderValue::from_static(cache)),
        ],
        asset.bytes.into_owned(),
    )
        .into_response()
}

/// A signed-in device, for one request.
struct Signed {
    session: String,
    device: Stored,
    kubri: Arc<Kubri>,
    router: Router,
    tickets: Tickets,
    ending: watch::Receiver<bool>,
    ends: Instant,
}

/// What a signed-in device sees of its session.
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeviceSession {
    pub name: String,
    pub rights: kubri_core::DeviceRights,
    /// When the session ends unless used before, in Unix milliseconds.
    pub ends_at: u64,
    /// Until when the device sees the values of Secrets, in Unix milliseconds.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secrets_shown_until: Option<u64>,
    /// The ID of the device's passkey, which confirmations ask for.
    pub passkey: String,
}

impl Signed {
    fn view(&self) -> DeviceSession {
        let now = Instant::now();
        DeviceSession {
            name: self.device.device.name.clone(),
            rights: self.device.device.rights.clone(),
            ends_at: now_ms() + ms(self.ends.saturating_duration_since(now)),
            secrets_shown_until: self.kubri.secrets_shown_until().map(store::unix_ms),
            passkey: passkey::encode(&self.device.passkey.id),
        }
    }
}

impl Remote {
    /// The session of the request with `headers`, used now, while it lasts and its device is
    /// still approved.
    fn signed_in(&self, headers: &HeaderMap) -> Option<Signed> {
        let id = cookie(headers)?;
        let now = Instant::now();
        let mut guard = self.state.locked();
        let state = &mut *guard;
        let session = state.sessions.get_mut(id)?;
        let device = state
            .devices
            .get(&session.device)
            .filter(|d| !d.expired(now_ms()));
        let (Some(device), true) = (device, session.live(now)) else {
            state.sessions.remove(id);
            state.challenges.forget(id);
            drop(guard);
            self.changed();
            return None;
        };
        session.touch(now);
        Some(Signed {
            session: id.to_owned(),
            device: device.clone(),
            kubri: Arc::clone(&session.kubri),
            router: session.router.clone(),
            tickets: session.tickets.clone(),
            ending: session.ending(),
            ends: session.ends(),
        })
    }

    /// Signs `device` in, ending its sessions from before, and answers the new session's ID.
    fn start_session(&self, state: &mut Shared, device: &Stored, now: Instant) -> Option<(String, Limits)> {
        let limits = Limits::of(state.reach.as_ref()?.exposure);
        state.sessions.retain(|_, s| s.device != device.id);
        let kubri = Arc::new(self.base.for_device(device.device.clone()));
        let tickets = Tickets::default();
        let audit = Audit {
            log: Arc::clone(&self.audit),
            kubri: Arc::clone(&kubri),
        };
        let router = api::device_router(Arc::clone(&kubri), self.keys.clone())
            .route("/terminal", any(terminal))
            .layer(Extension(Shells {
                kubri: Arc::clone(&kubri),
                tickets: tickets.clone(),
            }))
            .layer(from_fn_with_state(audit, audit::record));
        let id = random::<32>();
        let mut session = Session::new(device.id.clone(), kubri, router, limits, now);
        session.tickets = tickets;
        state.sessions.insert(id.clone(), session);
        Some((id, limits))
    }

    /// Whether the passkey of the signed-in device confirmed `action` in `headers`. Without a
    /// confirmation, answers what the passkey has to sign.
    fn confirmed(
        &self,
        signed: &Signed,
        peer: Peer,
        headers: &HeaderMap,
        action: [u8; 32],
    ) -> Result<(), Stop> {
        let now = Instant::now();
        let mut guard = self.state.locked();
        let state = &mut *guard;
        if state.failures.blocked(peer.address, now) {
            return Err(stop(StatusCode::TOO_MANY_REQUESTS, TOO_MANY));
        }
        let Some(reach) = state.reach.clone() else {
            return Err(stop(StatusCode::SERVICE_UNAVAILABLE, NOT_PUBLISHED));
        };
        let purpose = Purpose::Confirm {
            session: signed.session.clone(),
            action,
        };
        let Some(answer) = headers.get(CONFIRM) else {
            let challenge = state.challenges.issue(purpose, now);
            let options = request_options(&reach.rp_id, &challenge, Some(&signed.device.passkey.id));
            let body = json!({ "error": CONFIRM_FIRST, "confirm": options });
            return Err(Stop(StatusCode::PRECONDITION_REQUIRED, body));
        };
        let assertion = answer
            .to_str()
            .ok()
            .and_then(passkey::decode)
            .and_then(|json| serde_json::from_slice::<Credential>(&json).ok())
            .and_then(Credential::assertion);
        let checked = assertion
            .ok_or("the confirmation cannot be read")
            .and_then(|assertion| {
                let challenge = passkey::challenge_of(&assertion.client_data_json).ok_or("no challenge")?;
                if state.challenges.take(&challenge, now) != Some(purpose) {
                    return Err("the challenge is not for this request");
                }
                let key = &signed.device.passkey;
                if assertion.id != key.id {
                    return Err("another passkey answered");
                }
                let stored = state
                    .devices
                    .get(&signed.device.id)
                    .ok_or("the device was removed")?;
                passkey::verify(
                    reach.party(),
                    &challenge,
                    &key.key,
                    stored.passkey.sign_count,
                    &assertion,
                )
                .map_err(|rejected| rejected.0)
            });
        match checked {
            Ok(count) => {
                state.devices.update(&signed.device.id, |d| {
                    d.passkey.sign_count = count;
                    d.last_seen = Some(now_ms());
                });
                Ok(())
            }
            Err(reason) => {
                tracing::info!(
                    device = signed.device.device.name,
                    "a confirmation failed: {reason}"
                );
                state.failures.failed(peer.address, now);
                Err(stop(StatusCode::FORBIDDEN, NOT_CONFIRMED))
            }
        }
    }

    /// Writes down what happened to a device that is not signed in, or at this computer.
    pub(super) fn record(
        &self,
        action: &str,
        device: Option<String>,
        client: Option<IpAddr>,
        result: Result<(), &str>,
    ) {
        let mut entry = audit::Entry::new(action);
        entry.device = device;
        entry.client = client.map(|a| a.to_string());
        if let Err(error) = result {
            entry.ok = false;
            entry.error = Some(error.to_owned());
        }
        self.audit.write(entry);
    }
}

/// The hash of exactly what a device asks to do, which its passkey confirms.
fn action(kind: &str, body: &[u8]) -> [u8; 32] {
    let mut context = digest::Context::new(&digest::SHA256);
    context.update(kind.as_bytes());
    context.update(b"\n");
    context.update(body);
    let mut action = [0; 32];
    action.copy_from_slice(context.finish().as_ref());
    action
}

/// The session ID in the request's cookies.
fn cookie(headers: &HeaderMap) -> Option<&str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|pair| pair.trim().strip_prefix(COOKIE)?.strip_prefix('='))
}

fn set_cookie(id: &str, limits: Limits) -> HeaderValue {
    let cookie = format!(
        "{COOKIE}={id}; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age={}",
        limits.longest().as_secs()
    );
    HeaderValue::from_str(&cookie).unwrap_or(HeaderValue::from_static(""))
}

fn clear_cookie() -> HeaderValue {
    HeaderValue::from_static("__Host-kubri_remote=; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=0")
}

/// What a passkey signs for signing in (`passkey` `None`, any of the user's passkeys for
/// Kubri here) or for a confirmation, as `PublicKeyCredential.parseRequestOptionsFromJSON`
/// takes it.
fn request_options(rp_id: &str, challenge: &[u8], passkey: Option<&[u8]>) -> Value {
    let allow: Vec<Value> = passkey
        .map(|id| json!({ "type": "public-key", "id": passkey::encode(id) }))
        .into_iter()
        .collect();
    json!({
        "challenge": passkey::encode(challenge),
        "rpId": rp_id,
        "timeout": ms(CHALLENGE_FOR),
        "userVerification": "required",
        "allowCredentials": allow,
    })
}

/// What a new device's passkey is made with, as `parseCreationOptionsFromJSON` takes it.
fn creation_options(rp_id: &str, user: &str, challenge: &[u8]) -> Value {
    let label = rp_id.split('.').next().unwrap_or(rp_id);
    let params: Vec<Value> = passkey::ALGORITHMS
        .iter()
        .map(|alg| json!({ "type": "public-key", "alg": alg }))
        .collect();
    json!({
        "challenge": passkey::encode(challenge),
        "rp": { "id": rp_id, "name": "Kubri" },
        "user": { "id": user, "name": format!("Kubri {label}"), "displayName": format!("Kubri {label}") },
        "pubKeyCredParams": params,
        "timeout": ms(CHALLENGE_FOR),
        "attestation": "none",
        "authenticatorSelection": {
            "residentKey": "required",
            "requireResidentKey": true,
            "userVerification": "required",
        },
    })
}

/// A passkey's answer, as `PublicKeyCredential.toJSON()` writes it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Credential {
    raw_id: String,
    response: CredentialResponse,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CredentialResponse {
    #[serde(rename = "clientDataJSON")]
    client_data_json: String,
    #[serde(default)]
    attestation_object: Option<String>,
    #[serde(default)]
    authenticator_data: Option<String>,
    #[serde(default)]
    signature: Option<String>,
    #[serde(default)]
    user_handle: Option<String>,
}

impl Credential {
    fn assertion(self) -> Option<Assertion> {
        Some(Assertion {
            id: passkey::decode(&self.raw_id)?,
            client_data_json: passkey::decode(&self.response.client_data_json)?,
            authenticator_data: passkey::decode(self.response.authenticator_data.as_deref()?)?,
            signature: passkey::decode(self.response.signature.as_deref()?)?,
        })
    }
}

/// `{ required, signedIn, method, exposure, device }`: what the UI asks first.
async fn session(State(remote): State<Arc<Remote>>, headers: HeaderMap) -> Json<Value> {
    let exposure = remote.state.locked().reach.as_ref().map(|r| r.exposure);
    let signed = remote.signed_in(&headers);
    Json(json!({
        "required": true,
        "signedIn": signed.is_some(),
        "method": "device",
        "exposure": exposure,
        "device": signed.map(|s| s.view()),
    }))
}

async fn logout(State(remote): State<Arc<Remote>>, headers: HeaderMap) -> Response {
    if let Some(id) = cookie(&headers) {
        let mut state = remote.state.locked();
        let ended = state.sessions.remove(id).is_some();
        state.challenges.forget(id);
        drop(state);
        if ended {
            remote.changed();
        }
    }
    (StatusCode::NO_CONTENT, [(header::SET_COOKIE, clear_cookie())]).into_response()
}

#[derive(Deserialize)]
struct PairBody {
    token: String,
    name: String,
}

/// A device asks to be added, with the token from the QR code.
async fn pair(
    State(remote): State<Arc<Remote>>,
    Extension(peer): Extension<Peer>,
    Json(body): Json<PairBody>,
) -> Response {
    let now = Instant::now();
    let mut state = remote.state.locked();
    if state.failures.blocked(peer.address, now) {
        return refuse(StatusCode::TOO_MANY_REQUESTS, TOO_MANY);
    }
    match state.pairing.claim(&body.token, &body.name, peer.address, now) {
        Ok((id, code)) => {
            drop(state);
            remote.record(
                "pair device",
                Some(body.name.trim().to_owned()),
                peer.address,
                Ok(()),
            );
            remote.changed();
            Json(json!({ "id": id, "code": code })).into_response()
        }
        Err(pairing::Refused::Token) => {
            state.failures.failed(peer.address, now);
            drop(state);
            remote.record("pair device", None, peer.address, Err(PAIRING_GONE));
            refuse(StatusCode::FORBIDDEN, PAIRING_GONE)
        }
        Err(pairing::Refused::Name) => refuse(StatusCode::UNPROCESSABLE_ENTITY, BAD_NAME),
    }
}

/// Where a device's request stands; once approved, with what its passkey is made with.
async fn pair_progress(State(remote): State<Arc<Remote>>, Path(id): Path<String>) -> Json<Value> {
    let state = remote.state.locked();
    let progress = state.pairing.progress(&id, Instant::now());
    Json(match (progress, &state.reach) {
        (pairing::Progress::Waiting, _) => json!({ "state": "waiting" }),
        (pairing::Progress::Denied, _) => json!({ "state": "denied" }),
        (pairing::Progress::Approved { user, challenge }, Some(reach)) => json!({
            "state": "approved",
            "options": creation_options(&reach.rp_id, &user, &challenge),
        }),
        (pairing::Progress::Expired | pairing::Progress::Approved { .. }, _) => json!({ "state": "expired" }),
    })
}

#[derive(Deserialize)]
struct RegisterBody {
    id: String,
    credential: Credential,
}

/// An approved device made its passkey: it is added and signed in.
async fn register(
    State(remote): State<Arc<Remote>>,
    Extension(peer): Extension<Peer>,
    Json(body): Json<RegisterBody>,
) -> Response {
    let now = Instant::now();
    let mut guard = remote.state.locked();
    let state = &mut *guard;
    if state.failures.blocked(peer.address, now) {
        return refuse(StatusCode::TOO_MANY_REQUESTS, TOO_MANY);
    }
    let Some((device, user, challenge)) = state.pairing.finish(&body.id, now) else {
        state.failures.failed(peer.address, now);
        return refuse(StatusCode::FORBIDDEN, PAIRING_GONE);
    };
    let name = device.name.clone();
    let made = state.reach.as_ref().ok_or(NOT_PUBLISHED).and_then(|reach| {
        let response = &body.credential.response;
        let client_data =
            passkey::decode(&response.client_data_json).ok_or("the client data cannot be read")?;
        let attestation = response.attestation_object.as_deref().and_then(passkey::decode);
        let new = passkey::register(
            reach.party(),
            &challenge,
            &client_data,
            &attestation.unwrap_or_default(),
        )
        .map_err(|rejected| rejected.0)?;
        if passkey::decode(&body.credential.raw_id).as_deref() != Some(&new.id[..]) {
            return Err("the passkey's ID does not match");
        }
        if state.devices.by_passkey(&new.id).is_some() {
            return Err("the passkey belongs to another device");
        }
        Ok(new)
    });
    let new = match made {
        Ok(new) => new,
        Err(reason) => {
            state.failures.failed(peer.address, now);
            drop(guard);
            remote.record("add device", Some(name), peer.address, Err(reason));
            return refuse(StatusCode::FORBIDDEN, NOT_ACCEPTED);
        }
    };
    let added = Stored {
        id: user,
        device,
        passkey: Passkey {
            id: new.id,
            key: new.key,
            sign_count: new.sign_count,
        },
        approved_at: now_ms(),
        expires_at: now_ms() + ms(APPROVED_FOR),
        last_seen: Some(now_ms()),
    };
    state.devices.add(added.clone());
    let started = remote.start_session(state, &added, now);
    drop(guard);
    remote.record("add device", Some(name), peer.address, Ok(()));
    remote.changed();
    signed_in_reply(&remote, started)
}

/// The reply that signs a device in: the session's cookie and what the device sees of it.
fn signed_in_reply(remote: &Remote, started: Option<(String, Limits)>) -> Response {
    let Some((id, limits)) = started else {
        return refuse(StatusCode::SERVICE_UNAVAILABLE, NOT_PUBLISHED);
    };
    let mut headers = HeaderMap::new();
    headers.insert(header::COOKIE, set_cookie_pair(&id));
    let device = remote.signed_in(&headers).map(|s| s.view());
    (
        [(header::SET_COOKIE, set_cookie(&id, limits))],
        Json(json!({ "signedIn": true, "device": device })),
    )
        .into_response()
}

fn set_cookie_pair(id: &str) -> HeaderValue {
    HeaderValue::from_str(&format!("{COOKIE}={id}")).unwrap_or(HeaderValue::from_static(""))
}

/// What a passkey signs to sign in.
async fn challenge(State(remote): State<Arc<Remote>>, Extension(peer): Extension<Peer>) -> Response {
    let now = Instant::now();
    let mut state = remote.state.locked();
    if state.failures.blocked(peer.address, now) {
        return refuse(StatusCode::TOO_MANY_REQUESTS, TOO_MANY);
    }
    let Some(rp_id) = state.reach.as_ref().map(|r| r.rp_id.clone()) else {
        return refuse(StatusCode::SERVICE_UNAVAILABLE, NOT_PUBLISHED);
    };
    let challenge = state.challenges.issue(Purpose::SignIn, now);
    Json(request_options(&rp_id, &challenge, None)).into_response()
}

#[derive(Deserialize)]
struct SignInBody {
    credential: Credential,
}

/// A device signs in with its passkey.
async fn sign_in(
    State(remote): State<Arc<Remote>>,
    Extension(peer): Extension<Peer>,
    Json(body): Json<SignInBody>,
) -> Response {
    let now = Instant::now();
    let mut guard = remote.state.locked();
    let state = &mut *guard;
    if state.failures.blocked(peer.address, now) {
        return refuse(StatusCode::TOO_MANY_REQUESTS, TOO_MANY);
    }
    let handle = body.credential.response.user_handle.clone();
    let mut known = None;
    let checked = body
        .credential
        .assertion()
        .ok_or(NOT_ACCEPTED)
        .and_then(|assertion| {
            let challenge = passkey::challenge_of(&assertion.client_data_json).ok_or(NOT_ACCEPTED)?;
            if state.challenges.take(&challenge, now) != Some(Purpose::SignIn) {
                return Err(NOT_ACCEPTED);
            }
            let device = state
                .devices
                .by_passkey(&assertion.id)
                .ok_or(NOT_ACCEPTED)?
                .clone();
            known = Some(device.device.name.clone());
            if handle.is_some_and(|h| h != device.id) {
                return Err(NOT_ACCEPTED);
            }
            if device.expired(now_ms()) {
                return Err(APPROVAL_ENDED);
            }
            let reach = state.reach.as_ref().ok_or(NOT_PUBLISHED)?;
            let count = passkey::verify(
                reach.party(),
                &challenge,
                &device.passkey.key,
                device.passkey.sign_count,
                &assertion,
            )
            .map_err(|rejected| {
                tracing::info!(device = device.device.name, "a sign-in failed: {rejected}");
                NOT_ACCEPTED
            })?;
            Ok((device, count))
        });
    let (device, count) = match checked {
        Ok(signed) => signed,
        Err(reason) => {
            state.failures.failed(peer.address, now);
            drop(guard);
            remote.record("sign in", known, peer.address, Err(reason));
            return refuse(StatusCode::FORBIDDEN, reason);
        }
    };
    state.devices.update(&device.id, |d| {
        d.passkey.sign_count = count;
        d.last_seen = Some(now_ms());
    });
    let started = remote.start_session(state, &device, now);
    drop(guard);
    remote.record("sign in", Some(device.device.name), peer.address, Ok(()));
    remote.changed();
    signed_in_reply(&remote, started)
}

#[derive(Deserialize)]
struct ShowSecrets {
    show: bool,
}

/// Shows the device the values of Secrets for 5 minutes, once confirmed, or hides them again.
async fn secrets(
    State(remote): State<Arc<Remote>>,
    Extension(peer): Extension<Peer>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(signed) = remote.signed_in(&headers) else {
        return refuse(StatusCode::UNAUTHORIZED, SIGN_IN);
    };
    let Ok(ShowSecrets { show }) = serde_json::from_slice(&body) else {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    };
    if show {
        if let Err(stop) = remote.confirmed(&signed, peer, &headers, action("secrets", &body)) {
            return stop.into_response();
        }
        signed.kubri.show_secrets();
        remote.record(
            "show secrets",
            Some(signed.device.device.name.clone()),
            peer.address,
            Ok(()),
        );
    } else {
        signed.kubri.hide_secrets();
    }
    Json(signed.view()).into_response()
}

/// Confirms a shell in a pod, and answers the ticket its socket opens it with.
async fn terminal_ticket(
    State(remote): State<Arc<Remote>>,
    Extension(peer): Extension<Peer>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(signed) = remote.signed_in(&headers) else {
        return refuse(StatusCode::UNAUTHORIZED, SIGN_IN);
    };
    let Ok(request) = serde_json::from_slice::<Value>(&body) else {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    };
    if serde_json::from_value::<api::TerminalRequest>(request.clone()).is_err() {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    }
    // A shell can change anything its container can.
    if let Err(err) = signed.device.device.rights.allows(Effect::ChangesCluster) {
        return api::ApiError(err).into_response();
    }
    if let Err(stop) = remote.confirmed(&signed, peer, &headers, action("terminal", &body)) {
        return stop.into_response();
    }
    let ticket = signed.tickets.issue(request, Instant::now());
    Json(json!({ "ticket": ticket })).into_response()
}

/// The Kubri of a session and the shells it confirmed.
#[derive(Clone)]
struct Shells {
    kubri: Arc<Kubri>,
    tickets: Tickets,
}

#[derive(Deserialize)]
struct OpenShell {
    ticket: String,
}

/// A shell the device confirmed: the client sends `{ "ticket": … }` first, then it works like
/// the terminal of the web server.
async fn terminal(
    Extension(shells): Extension<Shells>,
    recorder: Option<Extension<Recorder>>,
    ending: Option<Extension<Ending>>,
    ws: WebSocketUpgrade,
) -> Response {
    ws.on_upgrade(move |mut socket| {
        api::until_ended(ending, async move {
            let opened = match api::first_message::<OpenShell>(&mut socket).await {
                Ok(open) => {
                    let request = shells
                        .tickets
                        .take(&open.ticket, Instant::now())
                        .and_then(|request| serde_json::from_value::<api::TerminalRequest>(request).ok());
                    match request {
                        Some(request) => {
                            api::open_shell(&shells.kubri, recorder.as_ref().map(|r| &r.0), request).await
                        }
                        None => Err(NO_SHELL.to_owned()),
                    }
                }
                Err(err) => Err(err),
            };
            api::run_terminal(socket, opened).await;
        })
    })
}

/// Everything else under `/api`, for a signed-in device: its own Kubri's routes. A call that
/// changes a cluster runs only once the device's passkey confirmed exactly that call.
async fn device_api(
    State(remote): State<Arc<Remote>>,
    Extension(peer): Extension<Peer>,
    request: Request,
) -> Response {
    let Some(signed) = remote.signed_in(request.headers()) else {
        return refuse(StatusCode::UNAUTHORIZED, SIGN_IN);
    };
    let mut request = if request.method() == Method::POST && request.uri().path() == "/call" {
        match confirm_call(&remote, &signed, peer, request).await {
            Ok(request) => request,
            Err(stop) => return stop.into_response(),
        }
    } else {
        request
    };
    request.extensions_mut().insert(Caller {
        device: Some(signed.device.device.name.clone()),
        ..Caller::default()
    });
    request.extensions_mut().insert(Ending(signed.ending.clone()));
    signed.router.oneshot(request).await.into_response()
}

/// Asks for the passkey before a call that changes a cluster, when the device may make it.
async fn confirm_call(
    remote: &Remote,
    signed: &Signed,
    peer: Peer,
    request: Request,
) -> Result<Request, Stop> {
    let (parts, body) = request.into_parts();
    let Ok(bytes) = to_bytes(body, MAX_BODY).await else {
        return Err(stop(StatusCode::PAYLOAD_TOO_LARGE, "the request is too large"));
    };
    let changes = serde_json::from_slice::<kubri_core::Request>(&bytes).is_ok_and(|call| {
        let rights = &signed.device.device.rights;
        call.call().effect() == Effect::ChangesCluster
            && !call.is_dry_run()
            && rights.admit(call.call()).is_ok()
    });
    if changes {
        remote.confirmed(signed, peer, &parts.headers, action("call", &bytes))?;
    }
    Ok(Request::from_parts(parts, Body::from(bytes)))
}
