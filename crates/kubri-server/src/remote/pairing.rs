//! Pairing a new device. This computer shows a one-time address as a QR code; the device opens
//! it and asks to be added under a name, and shows a six-digit code. The user compares the code
//! with the one shown here and approves the device with its rights. The device then makes its
//! passkey, which it signs in with from then on.

use std::net::IpAddr;
use std::time::{Duration, Instant};

use kubri_core::{Device, DeviceRights};
use serde::{Deserialize, Serialize};

use super::qr::Qr;
use super::store::{ms, now_ms};
use super::{random, same};

/// How long the address in the QR code works.
pub(crate) const OFFER_FOR: Duration = Duration::from_secs(2 * 60);
/// How long a device waits for the user's answer.
pub(crate) const ANSWER_WITHIN: Duration = Duration::from_secs(5 * 60);
/// How long an approved device has to make its passkey.
pub(crate) const REGISTER_WITHIN: Duration = Duration::from_secs(2 * 60);
/// The longest name a device may give itself.
const MAX_NAME: usize = 60;

/// The address a new device opens, shown as a QR code at this computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PairingOffer {
    /// The published address with a one-time token after `#pair=`. The token stays in the
    /// browser until the page sends it, so it is in no log on the way.
    pub url: String,
    /// When the address stops working, in Unix milliseconds.
    pub expires_at: u64,
    /// The address as a QR code.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub qr: Option<Qr>,
}

/// A device that asks to be added, as shown at this computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PairingRequest {
    pub id: String,
    /// The name the device gave itself.
    pub name: String,
    /// The six digits the device shows. The user approves only when they match.
    pub code: String,
    /// The device's network address, as the provider saw it.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// When the request ends unanswered, in Unix milliseconds.
    pub expires_at: u64,
}

/// What the user decided at this computer: the device's name and what it may do.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Approval {
    pub name: String,
    pub rights: DeviceRights,
}

/// Why a device cannot pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refused {
    /// The token is wrong, used up or expired.
    Token,
    /// The name is empty, too long or holds control characters.
    Name,
}

/// Where a device's request stands, as the device sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Progress {
    Waiting,
    Denied,
    /// Ended unanswered, or never was.
    Expired,
    /// Approved: the device makes its passkey for `user` with `challenge`.
    Approved {
        user: String,
        challenge: Vec<u8>,
    },
}

struct Offer {
    token: String,
    until: Instant,
    expires_at: u64,
    qr: Option<Qr>,
}

enum Answer {
    Waiting,
    Approved {
        device: Device,
        /// The new device's ID, which its passkey carries as its user handle.
        user: String,
        challenge: Vec<u8>,
    },
    Denied,
}

struct Request {
    id: String,
    name: String,
    code: String,
    address: Option<IpAddr>,
    until: Instant,
    expires_at: u64,
    answer: Answer,
}

/// The one offer and the one request there may be at a time.
#[derive(Default)]
pub(crate) struct Pairing {
    offer: Option<Offer>,
    request: Option<Request>,
}

impl Pairing {
    /// A new address for the QR code at `origin`. It replaces the one before, and ends a
    /// request still waiting.
    pub fn offer(&mut self, origin: &str, now: Instant) -> PairingOffer {
        let token = random::<32>();
        let expires_at = now_ms() + ms(OFFER_FOR);
        let url = format!("{origin}/#pair={token}");
        let qr = Qr::of(&url);
        self.offer = Some(Offer {
            token,
            until: now + OFFER_FOR,
            expires_at,
            qr: qr.clone(),
        });
        self.request = None;
        PairingOffer { url, expires_at, qr }
    }

    /// The offer shown at this computer now.
    pub fn current_offer(&self, origin: &str, now: Instant) -> Option<PairingOffer> {
        let offer = self.offer.as_ref().filter(|o| o.until > now)?;
        Some(PairingOffer {
            url: format!("{origin}/#pair={}", offer.token),
            expires_at: offer.expires_at,
            qr: offer.qr.clone(),
        })
    }

    /// A device asks to be added under `name`, with the token from the QR code. The token
    /// works once. Answers the request's ID, which the device asks about it with, and the code
    /// it shows.
    pub fn claim(
        &mut self,
        token: &str,
        name: &str,
        address: Option<IpAddr>,
        now: Instant,
    ) -> Result<(String, String), Refused> {
        let valid = self
            .offer
            .as_ref()
            .is_some_and(|offer| offer.until > now && same(&offer.token, token));
        if !valid {
            return Err(Refused::Token);
        }
        let name = device_name(name).ok_or(Refused::Name)?;
        self.offer = None;
        let request = Request {
            id: random::<32>(),
            name,
            code: code(),
            address,
            until: now + ANSWER_WITHIN,
            expires_at: now_ms() + ms(ANSWER_WITHIN),
            answer: Answer::Waiting,
        };
        let reply = (request.id.clone(), request.code.clone());
        self.request = Some(request);
        Ok(reply)
    }

    /// The request waiting for the user's answer.
    pub fn waiting(&self, now: Instant) -> Option<PairingRequest> {
        let request = self.live(now)?;
        matches!(request.answer, Answer::Waiting).then(|| PairingRequest {
            id: request.id.clone(),
            name: request.name.clone(),
            code: request.code.clone(),
            address: request.address.map(|a| a.to_string()),
            expires_at: request.expires_at,
        })
    }

    /// The user's answer to the request `id`: the device with its name and rights, or `None`
    /// to turn it away.
    pub fn answer(&mut self, id: &str, approval: Option<Approval>, now: Instant) -> Result<(), &'static str> {
        let Some(request) = self.request.as_mut().filter(|r| r.until > now && r.id == id) else {
            return Err(super::NO_REQUEST);
        };
        if !matches!(request.answer, Answer::Waiting) {
            return Err(super::NO_REQUEST);
        }
        request.answer = match approval {
            None => Answer::Denied,
            Some(approval) => {
                let name = device_name(&approval.name).ok_or(super::BAD_NAME)?;
                request.until = now + REGISTER_WITHIN;
                Answer::Approved {
                    device: Device {
                        name,
                        rights: approval.rights,
                    },
                    user: random::<16>(),
                    challenge: random_bytes(),
                }
            }
        };
        Ok(())
    }

    /// Where the request `id` stands, for the device that made it.
    pub fn progress(&self, id: &str, now: Instant) -> Progress {
        let Some(request) = self.live(now).filter(|r| same(&r.id, id)) else {
            return Progress::Expired;
        };
        match &request.answer {
            Answer::Waiting => Progress::Waiting,
            Answer::Denied => Progress::Denied,
            Answer::Approved { user, challenge, .. } => Progress::Approved {
                user: user.clone(),
                challenge: challenge.clone(),
            },
        }
    }

    /// Ends the approved request `id`, for the device to make its passkey: the device, its ID
    /// and the challenge the passkey signs.
    pub fn finish(&mut self, id: &str, now: Instant) -> Option<(Device, String, Vec<u8>)> {
        let approved = self
            .live(now)
            .is_some_and(|r| same(&r.id, id) && matches!(r.answer, Answer::Approved { .. }));
        if !approved {
            return None;
        }
        match self.request.take()?.answer {
            Answer::Approved {
                device,
                user,
                challenge,
            } => Some((device, user, challenge)),
            Answer::Waiting | Answer::Denied => None,
        }
    }

    /// Forgets the offer and the request, such as when Kubri is no longer published.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    fn live(&self, now: Instant) -> Option<&Request> {
        self.request.as_ref().filter(|r| r.until > now)
    }
}

/// A name a device gave itself, trimmed, or `None` when it cannot be shown as it is.
fn device_name(name: &str) -> Option<String> {
    let name = name.trim();
    let fits = !name.is_empty() && name.chars().count() <= MAX_NAME;
    (fits && !name.chars().any(char::is_control)).then(|| name.to_owned())
}

/// Six random digits.
fn code() -> String {
    let bytes = random_array::<4>();
    // 4294000000 is the largest multiple of a million below 2^32: above it the digits would
    // not be equally likely, so those values are drawn again.
    let mut n = u32::from_be_bytes(bytes);
    while n >= 4_294_000_000 {
        n = u32::from_be_bytes(random_array::<4>());
    }
    format!("{:06}", n % 1_000_000)
}

fn random_bytes() -> Vec<u8> {
    random_array::<32>().to_vec()
}

fn random_array<const N: usize>() -> [u8; N] {
    super::random_array()
}

#[cfg(test)]
mod tests {
    use super::*;
    use kubri_core::DeviceAccess;

    const ORIGIN: &str = "https://pc.example.ts.net";

    fn token_of(offer: &PairingOffer) -> &str {
        offer
            .url
            .strip_prefix("https://pc.example.ts.net/#pair=")
            .unwrap()
    }

    fn approval(name: &str) -> Approval {
        Approval {
            name: name.into(),
            rights: DeviceRights {
                access: DeviceAccess::Change,
                contexts: Default::default(),
            },
        }
    }

    #[test]
    fn pairs_a_device_the_user_approved() {
        let mut pairing = Pairing::default();
        let now = Instant::now();
        let offer = pairing.offer(ORIGIN, now);
        let token = token_of(&offer).to_owned();
        assert_eq!(token.len(), 43);
        assert_eq!(pairing.current_offer(ORIGIN, now), Some(offer.clone()));

        let address = "100.64.0.7".parse().ok();
        let (id, code) = pairing.claim(&token, "  Tolga's iPhone ", address, now).unwrap();
        assert!(
            code.len() == 6 && code.chars().all(|c| c.is_ascii_digit()),
            "{code}"
        );
        // The token works once, and the QR code is gone.
        assert_eq!(pairing.claim(&token, "other", None, now), Err(Refused::Token));
        assert_eq!(pairing.current_offer(ORIGIN, now), None);

        let waiting = pairing.waiting(now).unwrap();
        assert_eq!(
            (waiting.name.as_str(), waiting.code.as_str()),
            ("Tolga's iPhone", code.as_str())
        );
        assert_eq!(waiting.address.as_deref(), Some("100.64.0.7"));
        assert_eq!(pairing.progress(&id, now), Progress::Waiting);
        assert_eq!(pairing.finish(&id, now), None);

        pairing.answer(&id, Some(approval("iPhone")), now).unwrap();
        assert!(pairing.waiting(now).is_none());
        // Answered once.
        assert!(pairing.answer(&id, None, now).is_err());
        let Progress::Approved { user, challenge } = pairing.progress(&id, now) else {
            panic!("not approved");
        };
        assert_eq!(challenge.len(), 32);
        assert_eq!(pairing.progress("someone else", now), Progress::Expired);
        let (device, made_for, signed) = pairing.finish(&id, now).unwrap();
        assert_eq!(device.name, "iPhone");
        assert_eq!(device.rights.access, DeviceAccess::Change);
        assert_eq!((made_for, signed), (user, challenge));
        // Finished once.
        assert_eq!(pairing.finish(&id, now), None);
        assert_eq!(pairing.progress(&id, now), Progress::Expired);
    }

    #[test]
    fn tokens_requests_and_approvals_run_out() {
        let mut pairing = Pairing::default();
        let now = Instant::now();
        let offer = pairing.offer(ORIGIN, now);
        assert_eq!(
            pairing.claim(token_of(&offer), "phone", None, now + OFFER_FOR),
            Err(Refused::Token)
        );
        assert_eq!(pairing.claim("", "phone", None, now), Err(Refused::Token));
        assert_eq!(
            pairing.claim(&token_of(&offer)[1..], "phone", None, now),
            Err(Refused::Token)
        );

        let (id, _) = pairing.claim(token_of(&offer), "phone", None, now).unwrap();
        assert_eq!(pairing.progress(&id, now + ANSWER_WITHIN), Progress::Expired);
        assert!(
            pairing
                .answer(&id, Some(approval("phone")), now + ANSWER_WITHIN)
                .is_err()
        );

        let offer = pairing.offer(ORIGIN, now);
        let (id, _) = pairing.claim(token_of(&offer), "phone", None, now).unwrap();
        let later = now + Duration::from_secs(60);
        pairing.answer(&id, Some(approval("phone")), later).unwrap();
        assert_eq!(pairing.finish(&id, later + REGISTER_WITHIN), None);

        let offer = pairing.offer(ORIGIN, now);
        let (id, _) = pairing.claim(token_of(&offer), "phone", None, now).unwrap();
        pairing.answer(&id, None, now).unwrap();
        assert_eq!(pairing.progress(&id, now), Progress::Denied);
        assert_eq!(pairing.finish(&id, now), None);
    }

    #[test]
    fn a_new_offer_ends_the_request_before() {
        let mut pairing = Pairing::default();
        let now = Instant::now();
        let offer = pairing.offer(ORIGIN, now);
        let (id, _) = pairing.claim(token_of(&offer), "phone", None, now).unwrap();
        let again = pairing.offer(ORIGIN, now);
        assert_ne!(token_of(&again), token_of(&offer));
        assert_eq!(pairing.progress(&id, now), Progress::Expired);
        assert!(pairing.waiting(now).is_none());
        pairing.clear();
        assert_eq!(
            pairing.claim(token_of(&again), "phone", None, now),
            Err(Refused::Token)
        );
    }

    #[test]
    fn names_must_be_shown_as_they_are() {
        let mut pairing = Pairing::default();
        let now = Instant::now();
        for name in ["", "   ", "line\nbreak", "bell\u{7}", &"x".repeat(61)] {
            let offer = pairing.offer(ORIGIN, now);
            assert_eq!(
                pairing.claim(token_of(&offer), name, None, now),
                Err(Refused::Name),
                "{name:?}"
            );
            // A refused name leaves the token for another try.
            assert!(pairing.claim(token_of(&offer), "phone", None, now).is_ok());
        }
        assert_eq!(device_name(&"ü".repeat(60)).as_deref(), Some(&*"ü".repeat(60)));
        let offer = pairing.offer(ORIGIN, now);
        let (id, _) = pairing.claim(token_of(&offer), "phone", None, now).unwrap();
        assert_eq!(
            pairing.answer(&id, Some(approval(" ")), now),
            Err(super::super::BAD_NAME)
        );
        assert_eq!(pairing.progress(&id, now), Progress::Waiting);
    }

    #[test]
    fn codes_are_six_digits() {
        for _ in 0..1000 {
            let code = code();
            assert!(
                code.len() == 6 && code.chars().all(|c| c.is_ascii_digit()),
                "{code}"
            );
        }
    }
}
