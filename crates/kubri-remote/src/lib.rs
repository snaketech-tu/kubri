//! Remote access: makes the Kubri on this computer reachable from the user's other devices,
//! such as a phone, through a provider such as Tailscale.
//!
//! A [`Provider`] says whether it is ready on this computer ([`Provider::check`]) and publishes
//! Kubri's local port at an address the other devices open ([`Provider::publish`]). What it
//! publishes comes back as a [`Publication`], which judges every request that arrives
//! ([`Publication::sender`]): only a request that came through the provider, from the user's
//! own account or, on a public address, from the internet, gets further. Pairing devices and
//! signing in come after that and do not depend on the provider.
//!
//! A new provider is a type that implements [`Provider`] and a variant of [`ProviderKind`].

mod command;
mod tailscale;
mod tether;

use std::sync::Arc;

use futures::future::BoxFuture;
use http::HeaderMap;
use serde::{Deserialize, Serialize};

pub use tailscale::Tailscale;

/// A provider Kubri can publish through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "RemoteProvider")]
pub enum ProviderKind {
    Tailscale,
}

impl ProviderKind {
    /// Every provider, the recommended one first.
    pub const ALL: &[ProviderKind] = &[ProviderKind::Tailscale];

    /// The provider as installed on this computer.
    pub fn provider(self) -> Box<dyn Provider> {
        match self {
            ProviderKind::Tailscale => Box::new(Tailscale::find()),
        }
    }
}

/// How far a published Kubri reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "RemoteExposure")]
pub enum Exposure {
    /// Only the user's own devices, signed in to the provider with the user's account.
    Private,
    /// Anyone on the internet who has the address. They still have to pair a device or sign
    /// in before they see anything.
    Public,
}

/// Who the user is at the provider, and the name this computer has there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "RemoteAccount")]
pub struct Account {
    /// The account the user's own devices send requests as, such as an email address.
    pub login: String,
    /// This computer's name at the provider, such as `pc.example.ts.net`.
    pub host: String,
}

/// Why Kubri cannot publish now. Each says what the user can do about it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS, thiserror::Error)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", tag = "problem")]
#[ts(export, rename = "RemoteProblem")]
pub enum Problem {
    #[error("the provider's app is not installed on this computer")]
    NotInstalled,
    #[error("the provider's app is installed but does not run")]
    NotRunning,
    #[error("this computer is not signed in to the provider")]
    SignedOut,
    #[error("the provider is turned off on this computer")]
    Stopped,
    /// The computer belongs to no one person at the provider, as with Tailscale's tags.
    #[error(
        "this computer belongs to no person at the provider, so Kubri cannot tell your devices from others"
    )]
    NoOwner,
    #[error("HTTPS certificates are off for your private network")]
    HttpsOff,
    #[error("public addresses are not allowed for this computer")]
    PublicNotAllowed,
    /// The user has not turned on public addresses in Kubri's own settings.
    #[error("remote access on the internet is off; turn it on under Settings, Experimental")]
    PublicOff,
    /// Publishing needs a permission on this computer, given once by running `command`.
    #[error("publishing needs a permission on this computer: run {command}")]
    NeedsPermission { command: String },
    /// The provider asks the user to turn the feature on at `url`, from its own output: shown
    /// for the user to open, never opened by Kubri itself.
    #[error("the provider asks to turn this on first: {url}")]
    NeedsApproval { url: String },
    #[error("every port the provider can publish on is taken")]
    PortsTaken,
    /// The provider failed in a way Kubri does not know; the text is the provider's own.
    #[error("{message}")]
    Failed { message: String },
}

/// A problem, and the provider's page that helps with it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS, thiserror::Error)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "RemoteBlocked")]
#[error("{problem}")]
pub struct Blocked {
    pub provider: ProviderKind,
    pub problem: Problem,
    /// A page of the provider about the problem.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
}

/// Something that makes Kubri reachable from the user's other devices.
pub trait Provider: Send + Sync {
    fn kind(&self) -> ProviderKind;

    /// The exposures this provider can publish with.
    fn exposures(&self) -> &'static [Exposure];

    /// Whether Kubri can publish with `exposure` now, and for which account.
    fn check(&self, exposure: Exposure) -> BoxFuture<'_, Result<Account, Blocked>>;

    /// Publishes Kubri, which listens on `127.0.0.1:port`, until the publication is stopped
    /// or dropped.
    fn publish(&self, exposure: Exposure, port: u16) -> BoxFuture<'_, Result<Publication, Blocked>>;
}

/// What a publication shows the user: where it is and how far it reaches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "RemotePublished")]
pub struct Published {
    pub provider: ProviderKind,
    pub exposure: Exposure,
    /// The address the other devices open, such as `https://pc.example.ts.net/`.
    pub url: String,
    pub account: Account,
}

/// Who sent a request that passed the provider's checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sender {
    /// One of the user's own devices, signed in to the provider as `login`.
    OwnDevice { login: String },
    /// Someone on the internet, through the public address. Who it is shows only when they
    /// pair a device or sign in.
    Internet,
}

/// Why a request does not get further than the provider's checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    #[error("the request is not for the published address")]
    WrongHost,
    #[error("the request did not come through the provider from a person's device")]
    NotThroughProvider,
    #[error("the request came from another account than yours")]
    OtherAccount,
    #[error("Kubri is not published on the internet")]
    NotPublic,
    #[error("the request names its sender more than once or in a way Kubri cannot read")]
    Unclear,
}

/// Judges each request that reaches a publication.
pub trait Gate: Send + Sync {
    /// Who sent a request with this `Host` and these headers, or why it gets no further.
    fn sender(&self, host: Option<&str>, headers: &HeaderMap) -> Result<Sender, Refusal>;
}

/// What keeps a publication up. Dropping it takes the address down.
pub trait Running: Send {
    /// Why the publication ended by itself, if it did.
    fn ended(&mut self) -> Option<String>;

    /// Takes the address down and waits until it is.
    fn stop(self: Box<Self>) -> BoxFuture<'static, ()>;
}

/// Kubri, published by a provider.
pub struct Publication {
    published: Published,
    gate: Arc<dyn Gate>,
    running: Box<dyn Running>,
}

impl Publication {
    pub fn new(published: Published, gate: Arc<dyn Gate>, running: Box<dyn Running>) -> Self {
        Self {
            published,
            gate,
            running,
        }
    }

    pub fn published(&self) -> &Published {
        &self.published
    }

    /// Who sent a request with this `Host` and these headers, or why it gets no further.
    pub fn sender(&self, host: Option<&str>, headers: &HeaderMap) -> Result<Sender, Refusal> {
        self.gate.sender(host, headers)
    }

    /// The checks of requests, for a server to keep while the publication runs.
    pub fn gate(&self) -> Arc<dyn Gate> {
        Arc::clone(&self.gate)
    }

    /// Why the publication ended by itself, if it did, such as when the provider's app quit.
    pub fn ended(&mut self) -> Option<String> {
        self.running.ended()
    }

    /// Takes the address down and waits until it is.
    pub async fn stop(self) {
        self.running.stop().await;
    }
}
