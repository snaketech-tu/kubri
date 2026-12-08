//! Signed-in devices, the challenges their passkeys sign, and the count of failed tries.

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use kubri_core::{Kubri, Locked};
use kubri_remote::Exposure;
use ring::hmac;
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
/// Confirmations open at once for one session; the oldest goes first.
const OPEN_CONFIRMS: usize = 8;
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
    session: String,
    action: [u8; 32],
    until: Instant,
}

/// The challenges handed out and not signed yet. Each works once.
///
/// Anyone who reaches the address may ask for a sign-in challenge, so those are not kept:
/// each carries when it ends and a MAC with a key only Kubri knows, and only used ones are
/// remembered until they end. Asking for many cannot push out another device's challenge.
/// Confirmations are kept, a few per session, so one session cannot push out another's.
pub(crate) struct Challenges {
    key: hmac::Key,
    /// When the times in sign-in challenges count from.
    epoch: Instant,
    used: HashMap<Vec<u8>, Instant>,
    confirms: VecDeque<Challenge>,
}

impl Default for Challenges {
    fn default() -> Self {
        Self {
            key: hmac::Key::new(hmac::HMAC_SHA256, &super::random_array::<32>()),
            epoch: Instant::now(),
            used: HashMap::new(),
            confirms: VecDeque::new(),
        }
    }
}

/// The length of a sign-in challenge: when it ends, random bytes and the MAC of both.
const SIGN_IN_LENGTH: usize = 8 + 16 + 32;

impl Challenges {
    pub fn issue(&mut self, purpose: Purpose, now: Instant) -> Vec<u8> {
        match purpose {
            Purpose::SignIn => self.sign_in(now),
            Purpose::Confirm { session, action } => {
                self.confirms.retain(|c| c.until > now);
                let open = self.confirms.iter().filter(|c| c.session == session).count();
                if open >= OPEN_CONFIRMS
                    && let Some(oldest) = self.confirms.iter().position(|c| c.session == session)
                {
                    self.confirms.remove(oldest);
                }
                let bytes = super::random_array::<32>().to_vec();
                self.confirms.push_back(Challenge {
                    bytes: bytes.clone(),
                    session,
                    action,
                    until: now + CHALLENGE_FOR,
                });
                bytes
            }
        }
    }

    fn sign_in(&self, now: Instant) -> Vec<u8> {
        let until = ms_since(self.epoch, now + CHALLENGE_FOR);
        let mut bytes = until.to_be_bytes().to_vec();
        bytes.extend_from_slice(&super::random_array::<16>());
        let tag = hmac::sign(&self.key, &bytes);
        bytes.extend_from_slice(tag.as_ref());
        bytes
    }

    /// What `bytes` was handed out for, once.
    pub fn take(&mut self, bytes: &[u8], now: Instant) -> Option<Purpose> {
        self.confirms.retain(|c| c.until > now);
        if let Some(at) = self.confirms.iter().position(|c| c.bytes == bytes) {
            return self.confirms.remove(at).map(|c| Purpose::Confirm {
                session: c.session,
                action: c.action,
            });
        }
        self.take_sign_in(bytes, now).then_some(Purpose::SignIn)
    }

    fn take_sign_in(&mut self, bytes: &[u8], now: Instant) -> bool {
        if bytes.len() != SIGN_IN_LENGTH {
            return false;
        }
        let (signed, tag) = bytes.split_at(8 + 16);
        if hmac::verify(&self.key, signed, tag).is_err() {
            return false;
        }
        let mut until = [0; 8];
        until.copy_from_slice(&signed[..8]);
        let until = self.epoch + Duration::from_millis(u64::from_be_bytes(until));
        self.used.retain(|_, until| *until > now);
        if until <= now || self.used.contains_key(bytes) {
            return false;
        }
        self.used.insert(bytes.to_vec(), until);
        true
    }

    /// Forgets the challenges of `session`.
    pub fn forget(&mut self, session: &str) {
        self.confirms.retain(|c| c.session != session);
    }

    /// Forgets every challenge handed out so far.
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// Milliseconds from `epoch` to `then`.
fn ms_since(epoch: Instant, then: Instant) -> u64 {
    u64::try_from(then.saturating_duration_since(epoch).as_millis()).unwrap_or(u64::MAX)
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
        assert_eq!(challenges.take(&change, now), Some(confirm.clone()));
        assert_eq!(challenges.take(&change, now), None);
        assert_eq!(challenges.take(&sign_in, now + CHALLENGE_FOR), None);

        // Asking for many sign-in challenges pushes out no other challenge.
        let first = challenges.issue(Purpose::SignIn, now);
        let open = Purpose::Confirm {
            session: "t".into(),
            action: [3; 32],
        };
        let other = challenges.issue(open.clone(), now);
        for _ in 0..10_000 {
            challenges.issue(Purpose::SignIn, now);
        }
        assert_eq!(challenges.take(&first, now), Some(Purpose::SignIn));
        assert_eq!(challenges.take(&first, now), None);
        assert_eq!(challenges.take(&other, now), Some(open));

        // A session's own confirmations push out only its oldest.
        let old = challenges.issue(confirm.clone(), now);
        for _ in 0..OPEN_CONFIRMS {
            challenges.issue(confirm.clone(), now);
        }
        assert_eq!(challenges.take(&old, now), None);

        // A sign-in challenge Kubri did not make, or changed, is no challenge.
        let mut forged = challenges.issue(Purpose::SignIn, now);
        forged[0] ^= 1;
        assert_eq!(challenges.take(&forged, now), None);
        assert_eq!(challenges.take(&[0; SIGN_IN_LENGTH], now), None);
        // Nor is one from before the challenges were cleared.
        let before = challenges.issue(Purpose::SignIn, now);
        challenges.clear();
        assert_eq!(challenges.take(&before, now), None);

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
