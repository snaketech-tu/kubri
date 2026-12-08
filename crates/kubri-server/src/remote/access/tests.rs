//! Starting and stopping remote access, with a stand-in for the provider.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use futures::FutureExt;
use futures::future::BoxFuture;
use kubri_core::{DeviceAccess, ExperimentalSettings, Locked};
use kubri_remote::{
    Account, Blocked, Exposure, Problem, Provider, ProviderKind, Publication, Published, Running,
};

use super::*;
use crate::remote::tests::{HOST, ORIGIN, StandIn, Test, pair, unpublished};

/// A provider that publishes at once and writes down what it was asked.
#[derive(Clone, Default)]
struct StandInProvider {
    said: Arc<Mutex<Vec<String>>>,
    /// Why the publication ended by itself, once it did.
    ended: Arc<Mutex<Option<String>>>,
    /// The problem `check` and `publish` answer, if any.
    problem: Arc<Mutex<Option<Problem>>>,
    /// Publishes at an address that is not `https://`.
    plain: bool,
}

impl StandInProvider {
    fn providers(&self) -> Providers {
        let provider = self.clone();
        Arc::new(move |_| Box::new(provider.clone()))
    }

    fn said(&self) -> Vec<String> {
        self.said.locked().clone()
    }

    fn blocked(&self) -> Option<Blocked> {
        self.problem.locked().clone().map(|problem| Blocked {
            provider: ProviderKind::Tailscale,
            problem,
            help: None,
        })
    }
}

fn account() -> Account {
    Account {
        login: "me@example.com".into(),
        host: HOST.into(),
    }
}

impl Provider for StandInProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Tailscale
    }

    fn exposures(&self) -> &'static [Exposure] {
        &[Exposure::Private, Exposure::Public]
    }

    fn check(&self, _: Exposure) -> BoxFuture<'_, Result<Account, Blocked>> {
        let answer = self.blocked().map_or_else(|| Ok(account()), Err);
        async move { answer }.boxed()
    }

    fn publish(&self, exposure: Exposure, port: u16) -> BoxFuture<'_, Result<Publication, Blocked>> {
        self.said.locked().push(format!("publish {exposure:?} on {port}"));
        let answer = match self.blocked() {
            Some(blocked) => Err(blocked),
            None => {
                let url = if self.plain {
                    format!("http://{HOST}/")
                } else {
                    format!("{ORIGIN}/")
                };
                let published = Published {
                    provider: ProviderKind::Tailscale,
                    exposure,
                    url,
                    account: account(),
                };
                let running = StandInRunning {
                    said: Arc::clone(&self.said),
                    ended: Arc::clone(&self.ended),
                };
                Ok(Publication::new(
                    published,
                    Arc::new(StandIn(exposure)),
                    Box::new(running),
                ))
            }
        };
        async move { answer }.boxed()
    }
}

struct StandInRunning {
    said: Arc<Mutex<Vec<String>>>,
    ended: Arc<Mutex<Option<String>>>,
}

impl Running for StandInRunning {
    fn ended(&mut self) -> Option<String> {
        self.ended.locked().clone()
    }

    fn stop(self: Box<Self>) -> BoxFuture<'static, ()> {
        self.said.locked().push("stop".into());
        async {}.boxed()
    }
}

fn access(test: &Test, provider: &StandInProvider) -> Arc<Access> {
    Access::new(Arc::clone(&test.remote), provider.providers())
}

/// Turns public addresses on or off, as the user does in the experimental settings.
fn allow_public(test: &Test, allowed: bool) {
    test.remote
        .base
        .set_experimental_settings(ExperimentalSettings {
            public_remote_access: allowed,
        })
        .unwrap();
}

/// The port the stand-in was asked to publish.
fn port(said: &str) -> u16 {
    said.rsplit(' ').next().unwrap().parse().unwrap()
}

#[tokio::test]
async fn publishes_the_server_for_devices_until_stopped() {
    let test = unpublished();
    let provider = StandInProvider::default();
    let access = access(&test, &provider);
    assert_eq!(
        access.check(ProviderKind::Tailscale, Exposure::Private).await,
        Readiness::Ready { account: account() }
    );
    assert!(access.state().published.is_none());
    assert!(test.remote.offer_pairing().is_err());

    let published = access
        .start(ProviderKind::Tailscale, Exposure::Private)
        .await
        .unwrap();
    assert_eq!(published.url, format!("{ORIGIN}/"));
    let state = access.state();
    assert_eq!(state.published, Some(published));
    assert_eq!(state.status.origin.as_deref(), Some(ORIGIN));
    assert!(test.remote.offer_pairing().is_ok());

    // The server listens on 127.0.0.1 at the port the provider publishes.
    let said = provider.said();
    assert_eq!(said.len(), 1);
    assert!(said[0].starts_with("publish Private on "), "{said:?}");
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port(&said[0])))
        .await
        .unwrap();
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let ask =
        format!("GET /api/session HTTP/1.1\r\nHost: {HOST}\r\ntest-sender: own\r\nConnection: close\r\n\r\n");
    stream.write_all(ask.as_bytes()).await.unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");

    // Starting again replaces the publication, on the same port.
    allow_public(&test, true);
    access
        .start(ProviderKind::Tailscale, Exposure::Public)
        .await
        .unwrap();
    let said = provider.said();
    assert_eq!(said[1], "stop");
    assert_eq!(port(&said[2]), port(&said[0]));
    assert_eq!(access.state().status.exposure, Some(Exposure::Public));

    access.stop().await;
    assert_eq!(provider.said().last().map(String::as_str), Some("stop"));
    let state = access.state();
    assert_eq!((state.published, state.stopped), (None, None));
    assert!(state.status.origin.is_none());
    assert!(test.remote.offer_pairing().is_err());
    assert_eq!(
        test.get("/api/session", None).await.status,
        StatusCode::SERVICE_UNAVAILABLE
    );
    // Stopping twice is fine.
    access.stop().await;
}

#[tokio::test]
async fn says_why_it_cannot_publish() {
    let test = unpublished();
    let provider = StandInProvider::default();
    *provider.problem.locked() = Some(Problem::HttpsOff);
    let access = access(&test, &provider);
    let blocked = Blocked {
        provider: ProviderKind::Tailscale,
        problem: Problem::HttpsOff,
        help: None,
    };
    assert_eq!(
        access.check(ProviderKind::Tailscale, Exposure::Private).await,
        Readiness::Blocked {
            blocked: blocked.clone()
        }
    );
    assert_eq!(
        access.start(ProviderKind::Tailscale, Exposure::Private).await,
        Err(blocked)
    );
    assert!(access.state().published.is_none());

    // An address that is not https:// is taken down again at once.
    let provider = StandInProvider {
        plain: true,
        ..Default::default()
    };
    let access = Access::new(Arc::clone(&test.remote), provider.providers());
    let refused = access
        .start(ProviderKind::Tailscale, Exposure::Private)
        .await
        .unwrap_err();
    assert!(matches!(refused.problem, Problem::Failed { .. }), "{refused:?}");
    assert_eq!(provider.said()[1], "stop");
    assert!(access.state().published.is_none());
    assert!(test.remote.offer_pairing().is_err());
}

#[tokio::test]
async fn goes_down_when_the_provider_stops_publishing() {
    let test = unpublished();
    let provider = StandInProvider::default();
    let access = access(&test, &provider);
    access
        .start(ProviderKind::Tailscale, Exposure::Private)
        .await
        .unwrap();
    access.look(Instant::now()).await;
    assert!(access.state().published.is_some());

    let message = "tailscale stopped publishing (exit status: 1)".to_owned();
    *provider.ended.locked() = Some(message.clone());
    access.look(Instant::now()).await;
    let state = access.state();
    assert_eq!(state.published, None);
    assert_eq!(state.stopped, Some(Stopped::ProviderEnded { message }));
    assert!(state.status.origin.is_none());

    // Starting again forgets why it went down.
    *provider.ended.locked() = None;
    access
        .start(ProviderKind::Tailscale, Exposure::Private)
        .await
        .unwrap();
    assert_eq!(access.state().stopped, None);
}

#[tokio::test]
async fn a_public_address_goes_down_after_hours_without_a_device() {
    let test = unpublished();
    let provider = StandInProvider::default();
    let access = access(&test, &provider);

    // Only the user's own devices: up until the user stops it.
    let start = Instant::now();
    access
        .start(ProviderKind::Tailscale, Exposure::Private)
        .await
        .unwrap();
    access.look(start + PUBLIC_IDLE * 3).await;
    assert!(access.state().published.is_some());

    allow_public(&test, true);
    let start = Instant::now();
    access
        .start(ProviderKind::Tailscale, Exposure::Public)
        .await
        .unwrap();
    // A device signed in keeps it up; the hours count from when it was last seen.
    pair(&test, DeviceAccess::Look).await;
    let seen = start + Duration::from_secs(60);
    access.look(seen).await;
    access.look(start + PUBLIC_IDLE).await;
    assert!(access.state().published.is_some());
    access.look(seen + PUBLIC_IDLE).await;
    let state = access.state();
    assert_eq!(state.published, None);
    assert_eq!(state.stopped, Some(Stopped::Idle));
    assert_eq!(provider.said().last().map(String::as_str), Some("stop"));
}

#[tokio::test]
async fn a_public_address_only_after_the_user_turned_it_on() {
    let test = unpublished();
    let provider = StandInProvider::default();
    let access = access(&test, &provider);
    let off = Blocked {
        provider: ProviderKind::Tailscale,
        problem: Problem::PublicOff,
        help: None,
    };
    assert_eq!(
        access.check(ProviderKind::Tailscale, Exposure::Public).await,
        Readiness::Blocked { blocked: off.clone() }
    );
    assert_eq!(
        access.start(ProviderKind::Tailscale, Exposure::Public).await,
        Err(off)
    );
    // The provider was not even asked, and the user's own devices still work.
    assert!(provider.said().is_empty());
    assert!(access.state().published.is_none());
    access
        .start(ProviderKind::Tailscale, Exposure::Private)
        .await
        .unwrap();

    allow_public(&test, true);
    assert_eq!(
        access.check(ProviderKind::Tailscale, Exposure::Public).await,
        Readiness::Ready { account: account() }
    );
    access
        .start(ProviderKind::Tailscale, Exposure::Public)
        .await
        .unwrap();
    access.look(Instant::now()).await;
    assert!(access.state().published.is_some());

    // Turned off again, the public address goes down at the next look; a private one stays.
    allow_public(&test, false);
    access.look(Instant::now()).await;
    let state = access.state();
    assert_eq!(state.published, None);
    assert_eq!(state.stopped, Some(Stopped::PublicOff));
    assert_eq!(provider.said().last().map(String::as_str), Some("stop"));
    access
        .start(ProviderKind::Tailscale, Exposure::Private)
        .await
        .unwrap();
    access.look(Instant::now()).await;
    assert!(access.state().published.is_some());
}

#[test]
fn only_a_public_address_goes_idle() {
    let start = Instant::now();
    let later = start + PUBLIC_IDLE;
    assert!(idle(Exposure::Public, false, start, later));
    assert!(!idle(Exposure::Public, true, start, later));
    assert!(!idle(
        Exposure::Public,
        false,
        start,
        later - Duration::from_secs(1)
    ));
    assert!(!idle(Exposure::Private, false, start, later + PUBLIC_IDLE));
    // A clock that seems to go back never counts as idle.
    assert!(!idle(Exposure::Public, false, later, start));
}
