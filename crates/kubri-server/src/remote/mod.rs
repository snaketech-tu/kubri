//! Serves the Kubri on this computer to the user's approved devices, such as a phone, through
//! a remote access provider (see the kubri-remote crate).
//!
//! The desktop app runs [`Remote::serve`] on `127.0.0.1` and has a provider publish that port.
//! Every request passes, in order:
//!
//! 1. the provider's checks ([`Reach`]): it came through the provider, for the published
//!    address, from the user's own account or, on a public address, from the internet;
//! 2. a request that changes something or opens a socket must come from a page of the published
//!    address;
//! 3. sign-in: a device pairs once, approved at this computer, and makes a passkey. From then on
//!    it signs in with the passkey (Face ID, a fingerprint or its PIN). Sessions end after
//!    30 minutes without use and after 12 hours, on a public address after 10 minutes;
//! 4. the device's rights, held in the core ([`Kubri::for_device`]). Each change of a cluster,
//!    each shell and showing the values of Secrets is confirmed with the passkey again, for
//!    exactly that request.

mod access;
mod assets;
mod cbor;
mod pairing;
mod passkey;
mod qr;
mod routes;
mod sessions;
mod store;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::http::HeaderValue;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use kubri_core::{Kubri, Locked};
use kubri_remote::{Exposure, Gate, Publication, Published};
use ring::rand::{SecureRandom, SystemRandom};
use serde::Serialize;
use tokio::sync::watch;

use crate::api::Keys;
use crate::audit::AuditLog;

pub use access::{Access, AccessState, PUBLIC_IDLE, Providers, Readiness, Stopped};
pub use assets::{Asset, Assets, DirAssets, mime};
pub use pairing::{Approval, PairingOffer, PairingRequest};
pub use qr::Qr;
pub use routes::DeviceSession;
pub use store::RemoteDevice;

use pairing::Pairing;
use sessions::{Challenges, Failures, Session};
use store::{APPROVED_FOR, Devices, ms, now_ms};

/// Why the user cannot answer a pairing request.
pub(crate) const NO_REQUEST: &str = "this device no longer waits for an answer";
/// Why a name cannot be given to a device.
pub(crate) const BAD_NAME: &str = "give the device a name of up to 60 characters";
/// Why there is nothing to pair with.
const NOT_PUBLISHED: &str = "remote access is off";
/// Why a device cannot be changed.
const NO_DEVICE: &str = "this device is not approved";

/// How often ended sessions are let go, which closes their sockets.
const SWEEP_EVERY: Duration = Duration::from_secs(15);

/// What the remote access of this computer needs.
pub struct Options {
    /// The Kubri at this computer, which the devices' Kubris share kubeconfig and settings with.
    pub base: Arc<Kubri>,
    pub audit: Arc<AuditLog>,
    pub assets: Arc<dyn Assets>,
    /// Where Explain finds a provider's key at this computer.
    pub keys: Keys,
    /// The file approved devices are kept in; `None` keeps them only while Kubri runs.
    pub store: Option<PathBuf>,
}

/// Where Kubri is published, and the provider's checks of each request that arrives there.
#[derive(Clone)]
pub struct Reach {
    /// `https://pc.example.ts.net`, with the port when not 443: what browsers send as `Origin`.
    origin: String,
    /// `pc.example.ts.net`, the name the devices' passkeys belong to.
    rp_id: String,
    exposure: Exposure,
    gate: Arc<dyn Gate>,
}

impl Reach {
    /// Where `published` is. Its address must be `https://` with a name.
    pub fn new(published: &Published, gate: Arc<dyn Gate>) -> Result<Self, String> {
        let (origin, rp_id) = origin_of(&published.url)
            .ok_or_else(|| format!("{} is not an address Kubri can be reached at", published.url))?;
        Ok(Self {
            origin,
            rp_id,
            exposure: published.exposure,
            gate,
        })
    }

    pub fn of(publication: &Publication) -> Result<Self, String> {
        Self::new(publication.published(), publication.gate())
    }

    fn party(&self) -> passkey::Party<'_> {
        passkey::Party {
            origin: &self.origin,
            rp_id: &self.rp_id,
        }
    }
}

/// The origin and host name of an `https://` address.
fn origin_of(url: &str) -> Option<(String, String)> {
    let rest = url.strip_prefix("https://")?;
    let authority = rest.split(['/', '?', '#']).next()?.to_ascii_lowercase();
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority.as_str(), None),
    };
    let named = !host.is_empty()
        && host
            .split('.')
            .all(|label| !label.is_empty() && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    if !named {
        return None;
    }
    let origin = match port {
        None | Some("443") => format!("https://{host}"),
        Some(port) if !port.is_empty() && port.parse::<u16>().is_ok() => format!("https://{host}:{port}"),
        Some(_) => return None,
    };
    Some((origin, host.to_owned()))
}

/// Remote access as the user sees it at this computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RemoteStatus {
    /// Where devices reach Kubri, while it is published.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exposure: Option<Exposure>,
    /// The QR code shown for a new device.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offer: Option<PairingOffer>,
    /// A device that waits for the user's answer.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request: Option<PairingRequest>,
    pub devices: Vec<RemoteDevice>,
}

/// Remote access to the Kubri on this computer.
pub struct Remote {
    base: Arc<Kubri>,
    audit: Arc<AuditLog>,
    assets: Arc<dyn Assets>,
    keys: Keys,
    csp: HeaderValue,
    state: Mutex<State>,
    /// Counts up whenever what [`Remote::status`] shows changed.
    changes: watch::Sender<u64>,
}

struct State {
    reach: Option<Reach>,
    devices: Devices,
    pairing: Pairing,
    sessions: HashMap<String, Session>,
    challenges: Challenges,
    failures: Failures,
}

impl Remote {
    pub fn new(options: Options) -> Arc<Self> {
        let index = options
            .assets
            .get("index.html")
            .map(|a| a.bytes)
            .unwrap_or_default();
        let csp = assets::content_security_policy(&index);
        Arc::new(Self {
            base: options.base,
            audit: options.audit,
            assets: options.assets,
            keys: options.keys,
            csp: HeaderValue::from_str(&csp)
                .unwrap_or_else(|_| HeaderValue::from_static("default-src 'self'")),
            state: Mutex::new(State {
                reach: None,
                devices: Devices::load(options.store),
                pairing: Pairing::default(),
                sessions: HashMap::new(),
                challenges: Challenges::default(),
                failures: Failures::default(),
            }),
            changes: watch::Sender::new(0),
        })
    }

    /// Where approved devices are kept by default: `remote-devices.json` in Kubri's config
    /// folder.
    pub fn default_store() -> Option<PathBuf> {
        kubri_core::config_dir().map(|dir| dir.join("remote-devices.json"))
    }

    /// The routes devices reach, for a server on `127.0.0.1`.
    pub fn router(self: &Arc<Self>) -> Router {
        routes::router(Arc::clone(self))
    }

    /// Serves devices on `listener` until it fails, letting go of ended sessions on the way.
    /// The listener must be on this computer's loopback address: the provider's checks trust
    /// headers that only the provider's own proxy may set.
    pub async fn serve(self: Arc<Self>, listener: tokio::net::TcpListener) -> std::io::Result<()> {
        if !listener.local_addr()?.ip().is_loopback() {
            return Err(std::io::Error::other("remote access listens only on 127.0.0.1"));
        }
        let app = self
            .router()
            .into_make_service_with_connect_info::<std::net::SocketAddr>();
        let sweeper = async {
            let mut every = tokio::time::interval(SWEEP_EVERY);
            loop {
                every.tick().await;
                self.sweep();
            }
        };
        tokio::select! {
            served = axum::serve(listener, app) => served,
            () = sweeper => Ok(()),
        }
    }

    /// Lets devices in through `reach`. Sessions from before end.
    pub fn publish(&self, reach: Reach) {
        let mut state = self.state.locked();
        Self::end_all(&mut state);
        state.reach = Some(reach);
        drop(state);
        self.changed();
    }

    /// Lets no device in any more, and ends their sessions.
    pub fn unpublish(&self) {
        let mut state = self.state.locked();
        Self::end_all(&mut state);
        state.reach = None;
        drop(state);
        self.changed();
    }

    fn end_all(state: &mut State) {
        state.sessions.clear();
        state.pairing.clear();
        state.challenges.clear();
    }

    /// What the user sees at this computer.
    pub fn status(&self) -> RemoteStatus {
        let now = Instant::now();
        let state = self.state.locked();
        let reach = state.reach.as_ref();
        let devices = state
            .devices
            .list()
            .iter()
            .map(|d| d.view(state.sessions.values().any(|s| s.device == d.id && s.live(now))))
            .collect();
        RemoteStatus {
            origin: reach.map(|r| r.origin.clone()),
            exposure: reach.map(|r| r.exposure),
            offer: reach.and_then(|r| state.pairing.current_offer(&r.origin, now)),
            request: state.pairing.waiting(now),
            devices,
        }
    }

    /// Whether the user turned on publishing Kubri on the internet, under the experimental
    /// settings. Without it, only the user's own devices reach Kubri.
    pub fn public_allowed(&self) -> bool {
        self.base.settings().experimental.public_remote_access
    }

    /// Whether a device is signed in now.
    pub fn any_online(&self, now: Instant) -> bool {
        self.state.locked().sessions.values().any(|s| s.live(now))
    }

    /// Wakes up whenever what [`Remote::status`] shows may have changed.
    pub fn changes(&self) -> watch::Receiver<u64> {
        self.changes.subscribe()
    }

    fn changed(&self) {
        self.changes.send_modify(|n| *n = n.wrapping_add(1));
    }

    /// A new QR code for pairing a device.
    pub fn offer_pairing(&self) -> Result<PairingOffer, String> {
        let mut state = self.state.locked();
        let origin = state.reach.as_ref().ok_or(NOT_PUBLISHED)?.origin.clone();
        let offer = state.pairing.offer(&origin, Instant::now());
        drop(state);
        self.changed();
        Ok(offer)
    }

    /// The user's answer to the device `id` that asks to be added: what it may do, or `None`.
    pub fn answer_pairing(&self, id: &str, approval: Option<Approval>) -> Result<(), String> {
        let mut state = self.state.locked();
        state.pairing.answer(id, approval.clone(), Instant::now())?;
        drop(state);
        let action = if approval.is_some() {
            "approve device"
        } else {
            "deny device"
        };
        self.record(action, approval.map(|a| a.name.trim().to_owned()), None, Ok(()));
        self.changed();
        Ok(())
    }

    /// Removes the device `id`, which signs it out.
    pub fn remove_device(&self, id: &str) -> Result<(), String> {
        let mut state = self.state.locked();
        let removed = state.devices.remove(id).ok_or(NO_DEVICE)?;
        state.sessions.retain(|_, s| s.device != id);
        drop(state);
        self.record("remove device", Some(removed.device.name), None, Ok(()));
        self.changed();
        Ok(())
    }

    /// Approves the device `id` for another 30 days from now.
    pub fn extend_device(&self, id: &str) -> Result<(), String> {
        let mut state = self.state.locked();
        let mut name = None;
        let extended = state.devices.update(id, |d| {
            d.expires_at = now_ms() + ms(APPROVED_FOR);
            name = Some(d.device.name.clone());
        });
        drop(state);
        if !extended {
            return Err(NO_DEVICE.into());
        }
        self.record("extend device", name, None, Ok(()));
        self.changed();
        Ok(())
    }

    /// Signs every device out.
    pub fn sign_out_all(&self) {
        let mut state = self.state.locked();
        state.sessions.clear();
        state.challenges.clear();
        drop(state);
        self.changed();
    }

    /// Lets go of sessions that ended, which closes their sockets.
    fn sweep(&self) {
        let now = Instant::now();
        let mut state = self.state.locked();
        let before = state.sessions.len();
        let ended: Vec<String> = state
            .sessions
            .iter()
            .filter(|(_, s)| !s.live(now))
            .map(|(id, _)| id.clone())
            .collect();
        for id in &ended {
            state.sessions.remove(id);
            state.challenges.forget(id);
        }
        let gone = state.sessions.len() != before;
        drop(state);
        if gone {
            self.changed();
        }
    }
}

/// `N` random bytes as base64url, for IDs and tokens.
pub(crate) fn random<const N: usize>() -> String {
    URL_SAFE_NO_PAD.encode(random_array::<N>())
}

/// Random bytes from the operating system.
#[expect(
    clippy::expect_used,
    reason = "no token is safe without the system's random numbers"
)]
pub(crate) fn random_array<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    SystemRandom::new().fill(&mut bytes).expect("system random");
    bytes
}

/// Whether two secrets are the same, in time that does not depend on where they differ.
pub(crate) fn same(a: &str, b: &str) -> bool {
    let digest = |s: &str| ring::digest::digest(&ring::digest::SHA256, s.as_bytes());
    digest(a).as_ref() == digest(b).as_ref()
}

#[cfg(test)]
mod tests;
