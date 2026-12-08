//! Remote access as the desktop app runs it: the server for devices on `127.0.0.1`, started
//! when first needed, and a provider's publication of it, which the user starts and stops.
//! It goes down by itself when the provider stops publishing, and a public address after
//! hours without a device. A public address needs the user's opt-in in the experimental
//! settings, and goes down when they turn it off.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kubri_core::Locked;
use kubri_remote::{Account, Blocked, Exposure, Problem, Provider, ProviderKind, Publication, Published};
use serde::Serialize;
use tokio::sync::OnceCell;

use super::{Reach, Remote, RemoteStatus};

/// How long a public address stays up while no device is signed in.
pub const PUBLIC_IDLE: Duration = Duration::from_secs(8 * 60 * 60);

/// How often Kubri looks whether the publication still runs.
const LOOK_EVERY: Duration = Duration::from_secs(5);

/// The providers on this computer; tests put stand-ins in their place.
pub type Providers = Arc<dyn Fn(ProviderKind) -> Box<dyn Provider> + Send + Sync>;

/// Whether Kubri can be published now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", tag = "kind")]
#[ts(export, rename = "RemoteReadiness")]
pub enum Readiness {
    /// It can, for this account at the provider.
    Ready {
        account: Account,
    },
    Blocked {
        blocked: Blocked,
    },
}

/// Why remote access went down without the user stopping it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", tag = "reason")]
#[ts(export, rename = "RemoteStopped")]
pub enum Stopped {
    /// The provider stopped publishing, as when its app quit. The text is its own.
    ProviderEnded { message: String },
    /// The public address had no device signed in for [`PUBLIC_IDLE`].
    Idle,
    /// The user turned public addresses off in the settings while one was up.
    PublicOff,
}

/// Remote access as the desktop app shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "RemoteAccessState")]
pub struct AccessState {
    /// Where and how far Kubri is published, while it is.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub published: Option<Published>,
    /// Why it went down by itself, until the user starts it again.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stopped: Option<Stopped>,
    pub status: RemoteStatus,
}

/// Remote access to the Kubri on this computer, started and stopped by the user.
pub struct Access {
    remote: Arc<Remote>,
    providers: Providers,
    /// The port of the server for devices on `127.0.0.1`, once it listens.
    port: OnceCell<u16>,
    current: tokio::sync::Mutex<Option<Current>>,
    /// What [`Access::state`] shows, kept apart so reading it never waits for a provider.
    shown: Mutex<Shown>,
}

struct Current {
    publication: Publication,
    /// When a device was last seen signed in, or when the publication started.
    device_seen: Instant,
}

#[derive(Default)]
struct Shown {
    published: Option<Published>,
    stopped: Option<Stopped>,
}

impl Access {
    pub fn new(remote: Arc<Remote>, providers: Providers) -> Arc<Self> {
        Arc::new(Self {
            remote,
            providers,
            port: OnceCell::new(),
            current: tokio::sync::Mutex::default(),
            shown: Mutex::default(),
        })
    }

    /// The providers as installed on this computer.
    pub fn installed() -> Providers {
        Arc::new(ProviderKind::provider)
    }

    pub fn remote(&self) -> &Arc<Remote> {
        &self.remote
    }

    pub fn state(&self) -> AccessState {
        let shown = self.shown.locked();
        AccessState {
            published: shown.published.clone(),
            stopped: shown.stopped.clone(),
            status: self.remote.status(),
        }
    }

    /// Whether `kind` can publish with `exposure` now.
    pub async fn check(&self, kind: ProviderKind, exposure: Exposure) -> Readiness {
        if let Err(blocked) = self.allowed(kind, exposure) {
            return Readiness::Blocked { blocked };
        }
        let provider = (self.providers)(kind);
        if !provider.exposures().contains(&exposure) {
            return Readiness::Blocked {
                blocked: unsupported(kind, exposure),
            };
        }
        match provider.check(exposure).await {
            Ok(account) => Readiness::Ready { account },
            Err(blocked) => Readiness::Blocked { blocked },
        }
    }

    /// Publishes Kubri through `kind` with `exposure`, in place of a publication before.
    pub async fn start(&self, kind: ProviderKind, exposure: Exposure) -> Result<Published, Blocked> {
        self.allowed(kind, exposure)?;
        let mut current = self.current.lock().await;
        self.take_down(&mut current, None).await;
        let provider = (self.providers)(kind);
        if !provider.exposures().contains(&exposure) {
            return Err(unsupported(kind, exposure));
        }
        let port = self.port().await.map_err(|err| failed(kind, err.to_string()))?;
        let publication = provider.publish(exposure, port).await?;
        let reach = match Reach::of(&publication) {
            Ok(reach) => reach,
            Err(message) => {
                publication.stop().await;
                return Err(failed(kind, message));
            }
        };
        let published = publication.published().clone();
        tracing::info!(url = %published.url, ?exposure, "remote access is on");
        *self.shown.locked() = Shown {
            published: Some(published.clone()),
            stopped: None,
        };
        *current = Some(Current {
            publication,
            device_seen: Instant::now(),
        });
        self.remote.publish(reach);
        Ok(published)
    }

    /// A public address only once the user turned it on in the experimental settings.
    fn allowed(&self, kind: ProviderKind, exposure: Exposure) -> Result<(), Blocked> {
        match exposure {
            Exposure::Public if !self.remote.public_allowed() => Err(Blocked {
                provider: kind,
                problem: Problem::PublicOff,
                help: None,
            }),
            Exposure::Public | Exposure::Private => Ok(()),
        }
    }

    /// Takes Kubri's address down and signs every device out.
    pub async fn stop(&self) {
        let mut current = self.current.lock().await;
        self.take_down(&mut current, None).await;
    }

    /// Looks every few seconds whether the publication still runs, and takes down a public
    /// address no device used for [`PUBLIC_IDLE`]. Runs until Kubri quits.
    pub async fn watch(self: Arc<Self>) {
        let mut every = tokio::time::interval(LOOK_EVERY);
        loop {
            every.tick().await;
            self.look(Instant::now()).await;
        }
    }

    async fn look(&self, now: Instant) {
        let mut current = self.current.lock().await;
        let Some(running) = current.as_mut() else {
            return;
        };
        let online = self.remote.any_online(now);
        if online {
            running.device_seen = now;
        }
        let exposure = running.publication.published().exposure;
        let stopped = match running.publication.ended() {
            Some(message) => Some(Stopped::ProviderEnded { message }),
            None if exposure == Exposure::Public && !self.remote.public_allowed() => Some(Stopped::PublicOff),
            None if idle(exposure, online, running.device_seen, now) => Some(Stopped::Idle),
            None => None,
        };
        if let Some(stopped) = stopped {
            tracing::info!(?stopped, "remote access went down");
            self.take_down(&mut current, Some(stopped)).await;
        }
    }

    async fn take_down(&self, current: &mut Option<Current>, stopped: Option<Stopped>) {
        let Some(running) = current.take() else {
            return;
        };
        // Devices are let go before the address goes down, so none gets in on the way.
        *self.shown.locked() = Shown {
            published: None,
            stopped,
        };
        self.remote.unpublish();
        running.publication.stop().await;
    }

    /// The port of the server for devices, which listens on `127.0.0.1` from the first call.
    async fn port(&self) -> std::io::Result<u16> {
        self.port
            .get_or_try_init(|| async {
                let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
                let port = listener.local_addr()?.port();
                let remote = Arc::clone(&self.remote);
                tokio::spawn(async move {
                    if let Err(err) = remote.serve(listener).await {
                        tracing::error!(%err, "the server for remote devices stopped");
                    }
                });
                Ok(port)
            })
            .await
            .copied()
    }
}

/// Whether a publication with `exposure` has gone unused too long: a public address after
/// [`PUBLIC_IDLE`] without a device signed in. A private one stays up until the user stops it.
fn idle(exposure: Exposure, online: bool, device_seen: Instant, now: Instant) -> bool {
    exposure == Exposure::Public && !online && now.saturating_duration_since(device_seen) >= PUBLIC_IDLE
}

fn failed(kind: ProviderKind, message: String) -> Blocked {
    Blocked {
        provider: kind,
        problem: Problem::Failed { message },
        help: None,
    }
}

fn unsupported(kind: ProviderKind, exposure: Exposure) -> Blocked {
    match exposure {
        Exposure::Public => Blocked {
            provider: kind,
            problem: Problem::PublicNotAllowed,
            help: None,
        },
        Exposure::Private => failed(kind, "this provider publishes only on the internet".into()),
    }
}

#[cfg(test)]
mod tests;
