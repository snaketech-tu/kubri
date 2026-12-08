//! Signed-in devices, the challenges their passkeys sign, and the count of failed tries.

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use kubri_core::{Kubri, Locked};
use kubri_remote::Exposure;
use serde_json::Value;
use tokio::sync::watch;

use super::random;

/// How long a session lasts without use, for the user's own devices.
pub(crate) const IDLE: Duration = Duration::from_secs(30 * 60);
/// How long a session lasts at most, for the user's own devices.
pub(crate) const LONGEST: Duration = Duration::from_secs(12 * 60 * 60);
/// How long a session lasts on a public address, used or not.
pub(crate) const LONGEST_PUBLIC: Duration = Duration::from_secs(10 * 60);
/// How long a passkey has to sign a challenge.
pub(crate) const CHALLENGE_FOR: Duration = Duration::from_secs(2 * 60);
/// How long a device has to open a shell it confirmed.
const TICKET_FOR: Duration = Duration::from_secs(30);
/// Challenges open at once; the oldest goes first.
const OPEN_CHALLENGES: usize = 64;
/// Failed tries from one address before it has to wait.
const MAX_FAILURES: u32 = 10;
/// How long failed tries count, and how long an address waits after too many.
const FAILURES_FOR: Duration = Duration::from_secs(10 * 60);

/// When a session ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Limits {
    /// Without use; `None` when only `longest` counts.
    idle: Option<Duration>,
    longest: Duration,
}

impl Limits {
    pub fn of(exposure: Exposure) -> Self {
        match exposure {
            Exposure::Private => Self {
                idle: Some(IDLE),
                longest: LONGEST,
            },
            Exposure::Public => Self {
                idle: None,
                longest: LONGEST_PUBLIC,
            },
        }
    }

    pub fn longest(self) -> Duration {
        self.longest
    }
}

/// A shell a device confirmed, to open once over a socket.
struct Ticket {
    id: String,
    request: Value,
    until: Instant,
}

/// The shells a session confirmed and has yet to open.
#[derive(Clone, Default)]
pub(crate) struct Tickets(Arc<Mutex<Vec<Ticket>>>);

impl Tickets {
    /// Keeps `request` for a socket to open, and answers the ticket that opens it.
    pub fn issue(&self, request: Value, now: Instant) -> String {
        let id = random::<32>();
        let mut tickets = self.0.locked();
        tickets.retain(|t| t.until > now);
        tickets.push(Ticket {
            id: id.clone(),
            request,
            until: now + TICKET_FOR,
        });
        id
    }

    /// The request of `ticket`, once.
    pub fn take(&self, ticket: &str, now: Instant) -> Option<Value> {
        let mut tickets = self.0.locked();
        tickets.retain(|t| t.until > now);
        let at = tickets.iter().position(|t| super::same(&t.id, ticket))?;
        Some(tickets.remove(at).request)
    }
}

/// A signed-in device.
pub(crate) struct Session {
    /// The device's ID in the list of approved devices.
    pub device: String,
    /// The Kubri that acts for the device in this session.
    pub kubri: Arc<Kubri>,
    /// The device's routes, with the audit log.
    pub router: Router,
    pub tickets: Tickets,
    started: Instant,
    used: Instant,
    limits: Limits,
    /// Dropped with the session, which closes its sockets.
    ended: watch::Sender<bool>,
}

impl Session {
    pub fn new(device: String, kubri: Arc<Kubri>, router: Router, limits: Limits, now: Instant) -> Self {
        Self {
            device,
            kubri,
            router,
            tickets: Tickets::default(),
            started: now,
            used: now,
            limits,
            ended: watch::Sender::new(false),
        }
    }

    /// When the session ends unless it is used before.
    pub fn ends(&self) -> Instant {
        let longest = self.started + self.limits.longest;
        match self.limits.idle {
            Some(idle) => longest.min(self.used + idle),
            None => longest,
        }
    }

    pub fn live(&self, now: Instant) -> bool {
        self.ends() > now
    }

    pub fn touch(&mut self, now: Instant) {
        self.used = now;
    }

    /// Tells the session's sockets to close when it ends.
    pub fn ending(&self) -> watch::Receiver<bool> {
        self.ended.subscribe()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.ended.send_replace(true);
        self.kubri.hide_secrets();
    }
}

/// What a challenge is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Purpose {
    SignIn,
    /// Confirms `action`, a hash of exactly what the session asked to do.
    Confirm {
        session: String,
        action: [u8; 32],
    },
}

struct Challenge {
    bytes: Vec<u8>,
    purpose: Purpose,
    until: Instant,
}

/// The challenges handed out and not signed yet. Each works once.
#[derive(Default)]
pub(crate) struct Challenges(VecDeque<Challenge>);

impl Challenges {
    pub fn issue(&mut self, purpose: Purpose, now: Instant) -> Vec<u8> {
        self.0.retain(|c| c.until > now);
        if self.0.len() >= OPEN_CHALLENGES {
            self.0.pop_front();
        }
        let bytes = super::random_array::<32>().to_vec();
        self.0.push_back(Challenge {
            bytes: bytes.clone(),
            purpose,
            until: now + CHALLENGE_FOR,
        });
        bytes
    }

    /// What `bytes` was handed out for, once.
    pub fn take(&mut self, bytes: &[u8], now: Instant) -> Option<Purpose> {
        self.0.retain(|c| c.until > now);
        let at = self.0.iter().position(|c| c.bytes == bytes)?;
        self.0.remove(at).map(|c| c.purpose)
    }

    /// Forgets the challenges of `session`.
    pub fn forget(&mut self, session: &str) {
        self.0
            .retain(|c| !matches!(&c.purpose, Purpose::Confirm { session: s, .. } if s == session));
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

/// Failed tries by address: too many, and the address waits.
#[derive(Default)]
pub(crate) struct Failures(HashMap<Option<IpAddr>, (u32, Instant)>);

impl Failures {
    pub fn blocked(&self, address: Option<IpAddr>, now: Instant) -> bool {
        self.0
            .get(&address)
            .is_some_and(|&(count, since)| count >= MAX_FAILURES && now < since + FAILURES_FOR)
    }

    pub fn failed(&mut self, address: Option<IpAddr>, now: Instant) {
        if self.0.len() > 10_000 {
            self.0.retain(|_, (_, since)| now < *since + FAILURES_FOR);
        }
        let entry = self.0.entry(address).or_insert((0, now));
        if now >= entry.1 + FAILURES_FOR {
            *entry = (0, now);
        }
        entry.0 += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(exposure: Exposure, now: Instant) -> Session {
        let kubri = Arc::new(Kubri::from_kubeconfig(Default::default()));
        Session::new("d".into(), kubri, Router::new(), Limits::of(exposure), now)
    }

    #[test]
    fn sessions_end_unused_and_at_the_latest() {
        let now = Instant::now();
        let mut own = session(Exposure::Private, now);
        assert!(own.live(now + IDLE - Duration::from_secs(1)));
        assert!(!own.live(now + IDLE));
        // Used, it lasts longer, but never past the longest.
        let mut at = now;
        while at < now + LONGEST {
            at += IDLE / 2;
            own.touch(at);
        }
        assert!(!own.live(now + LONGEST));
        assert_eq!(own.ends(), now + LONGEST);

        let mut public = session(Exposure::Public, now);
        public.touch(now + Duration::from_secs(9 * 60));
        assert!(public.live(now + Duration::from_secs(9 * 60)));
        assert!(!public.live(now + LONGEST_PUBLIC));
    }

    #[tokio::test]
    async fn an_ended_session_closes_its_sockets() {
        let now = Instant::now();
        let own = session(Exposure::Private, now);
        own.kubri.show_secrets();
        let kubri = own.kubri.clone();
        let mut ending = own.ending();
        assert!(!*ending.borrow());
        drop(own);
        assert!(ending.wait_for(|ended| *ended).await.is_ok());
        // A Kubri still held by a socket shows no Secrets any more.
        assert!(kubri.secrets_shown_until().is_none());
    }

    #[test]
    fn challenges_work_once_and_for_what_they_were_for() {
        let now = Instant::now();
        let mut challenges = Challenges::default();
        let sign_in = challenges.issue(Purpose::SignIn, now);
        let confirm = Purpose::Confirm {
            session: "s".into(),
            action: [1; 32],
        };
        let change = challenges.issue(confirm.clone(), now);
        assert_ne!(sign_in, change);
        assert_eq!(challenges.take(&change, now), Some(confirm));
        assert_eq!(challenges.take(&change, now), None);
        assert_eq!(challenges.take(&sign_in, now + CHALLENGE_FOR), None);

        let old = challenges.issue(Purpose::SignIn, now);
        for _ in 0..OPEN_CHALLENGES {
            challenges.issue(Purpose::SignIn, now);
        }
        assert_eq!(challenges.take(&old, now), None);

        let mine = challenges.issue(
            Purpose::Confirm {
                session: "s".into(),
                action: [2; 32],
            },
            now,
        );
        let theirs = challenges.issue(Purpose::SignIn, now);
        challenges.forget("s");
        assert_eq!(challenges.take(&mine, now), None);
        assert_eq!(challenges.take(&theirs, now), Some(Purpose::SignIn));
    }

    #[test]
    fn tickets_open_one_shell_soon() {
        let now = Instant::now();
        let tickets = Tickets::default();
        let ticket = tickets.issue(Value::from("shell"), now);
        assert_eq!(tickets.take("other", now), None);
        assert_eq!(tickets.take(&ticket, now), Some(Value::from("shell")));
        assert_eq!(tickets.take(&ticket, now), None);
        let late = tickets.issue(Value::Null, now);
        assert_eq!(tickets.take(&late, now + TICKET_FOR), None);
    }

    #[test]
    fn too_many_failures_make_an_address_wait() {
        let now = Instant::now();
        let mut failures = Failures::default();
        let phone = "100.64.0.7".parse().ok();
        for _ in 0..MAX_FAILURES - 1 {
            failures.failed(phone, now);
        }
        assert!(!failures.blocked(phone, now));
        failures.failed(phone, now);
        assert!(failures.blocked(phone, now));
        assert!(!failures.blocked("100.64.0.8".parse().ok(), now));
        assert!(!failures.blocked(phone, now + FAILURES_FOR));
        failures.failed(phone, now + FAILURES_FOR);
        assert!(!failures.blocked(phone, now + FAILURES_FOR));
    }
}
