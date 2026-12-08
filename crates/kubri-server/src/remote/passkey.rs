//! Passkeys (WebAuthn Level 3): checking what a browser sends when it makes a passkey for a
//! device, and when it signs in or confirms something with it. Only what Kubri needs: the
//! user must be verified (Face ID, a fingerprint or the device's PIN), attestation is not
//! asked for, and keys are ES256, Ed25519 or RS256, checked with ring.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::digest;
use ring::signature::{self, UnparsedPublicKey};
use serde::Deserialize;

use super::cbor::{self, Item};

/// The algorithms a device's passkey may use, as COSE numbers, in the order Kubri prefers them.
pub(crate) const ALGORITHMS: [i64; 3] = [ES256, EDDSA, RS256];
const ES256: i64 = -7;
const EDDSA: i64 = -8;
const RS256: i64 = -257;

/// The user was present.
const USER_PRESENT: u8 = 0x01;
/// The user was verified, with Face ID, a fingerprint or the device's PIN.
const USER_VERIFIED: u8 = 0x04;
/// The data holds a new passkey.
const ATTESTED: u8 = 0x40;
/// The data ends with extensions.
const EXTENSIONS: u8 = 0x80;

/// Where passkeys are used: the address the browser shows and the name passkeys belong to.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Party<'a> {
    /// `https://pc.example.ts.net`, with a port other than 443.
    pub origin: &'a str,
    /// `pc.example.ts.net`.
    pub rp_id: &'a str,
}

/// Why a passkey's answer is not accepted. For the log; the device only hears that it failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Rejected(pub &'static str);

impl std::fmt::Display for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

/// A passkey made for a device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NewPasskey {
    pub id: Vec<u8>,
    /// Its public key, as the COSE key the browser sent.
    pub key: Vec<u8>,
    pub sign_count: u32,
}

/// What a browser answers when a passkey signs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Assertion {
    pub id: Vec<u8>,
    pub client_data_json: Vec<u8>,
    pub authenticator_data: Vec<u8>,
    pub signature: Vec<u8>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClientData {
    #[serde(rename = "type")]
    kind: String,
    challenge: String,
    origin: String,
    #[serde(default)]
    cross_origin: bool,
}

/// The challenge a browser signed, to find what it was for. Checked again in full later.
pub(crate) fn challenge_of(client_data_json: &[u8]) -> Option<Vec<u8>> {
    let data: ClientData = serde_json::from_slice(client_data_json).ok()?;
    decode(&data.challenge)
}

/// Base64url, as WebAuthn writes it, without padding.
pub(crate) fn decode(text: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(text.trim_end_matches('=')).ok()
}

pub(crate) fn encode(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Checks the client data of a ceremony of `kind` for `challenge` at `party`.
fn check_client_data(party: Party<'_>, kind: &str, challenge: &[u8], json: &[u8]) -> Result<(), Rejected> {
    let data: ClientData =
        serde_json::from_slice(json).map_err(|_| Rejected("the client data is not JSON"))?;
    if data.kind != kind {
        return Err(Rejected("the client data is for another ceremony"));
    }
    if decode(&data.challenge).as_deref() != Some(challenge) {
        return Err(Rejected("the challenge is not the one Kubri gave"));
    }
    if data.origin != party.origin {
        return Err(Rejected("the passkey was used on another address"));
    }
    if data.cross_origin {
        return Err(Rejected("the passkey was used in a frame of another site"));
    }
    Ok(())
}

/// The parts of authenticator data Kubri reads.
struct AuthenticatorData<'a> {
    sign_count: u32,
    /// A new passkey's ID and COSE key.
    new: Option<(&'a [u8], &'a [u8])>,
}

impl<'a> AuthenticatorData<'a> {
    fn parse(party: Party<'_>, data: &'a [u8]) -> Result<Self, Rejected> {
        let short = Rejected("the authenticator data is too short");
        let rp_id_hash = data.get(..32).ok_or(short)?;
        let flags = *data.get(32).ok_or(short)?;
        let count = data.get(33..37).ok_or(short)?;
        if rp_id_hash != digest::digest(&digest::SHA256, party.rp_id.as_bytes()).as_ref() {
            return Err(Rejected("the passkey belongs to another address"));
        }
        if flags & USER_PRESENT == 0 || flags & USER_VERIFIED == 0 {
            return Err(Rejected("the user was not verified on the device"));
        }
        let sign_count = u32::from_be_bytes([count[0], count[1], count[2], count[3]]);
        let mut rest = &data[37..];
        let new = if flags & ATTESTED == 0 {
            None
        } else {
            // The authenticator's model (16 bytes), the ID's length and the ID, then the key.
            let length = rest.get(16..18).ok_or(short)?;
            let length = usize::from(u16::from_be_bytes([length[0], length[1]]));
            let id = rest.get(18..18 + length).ok_or(short)?;
            rest = &rest[18 + length..];
            let (_, used) = cbor::decode(rest).map_err(|_| Rejected("the passkey's key cannot be read"))?;
            let key = &rest[..used];
            rest = &rest[used..];
            Some((id, key))
        };
        if flags & EXTENSIONS != 0 {
            match cbor::decode(rest) {
                Ok((Item::Map(_), used)) => rest = &rest[used..],
                _ => return Err(Rejected("the extensions cannot be read")),
            }
        }
        if !rest.is_empty() {
            return Err(Rejected("the authenticator data is too long"));
        }
        Ok(Self { sign_count, new })
    }
}

/// Checks the answer to `navigator.credentials.create` for `challenge`, and returns the
/// new passkey.
pub(crate) fn register(
    party: Party<'_>,
    challenge: &[u8],
    client_data_json: &[u8],
    attestation_object: &[u8],
) -> Result<NewPasskey, Rejected> {
    check_client_data(party, "webauthn.create", challenge, client_data_json)?;
    let attestation =
        cbor::decode_all(attestation_object).map_err(|_| Rejected("the attestation cannot be read"))?;
    // Kubri asks for no attestation, so whatever statement comes along is not checked.
    if !matches!(attestation.field("fmt"), Some(Item::Text(_))) {
        return Err(Rejected("the attestation has no format"));
    }
    let data = attestation
        .field("authData")
        .and_then(Item::as_bytes)
        .ok_or(Rejected("the attestation has no authenticator data"))?;
    let parsed = AuthenticatorData::parse(party, data)?;
    let (id, key) = parsed.new.ok_or(Rejected("the answer holds no new passkey"))?;
    if id.is_empty() || id.len() > 1023 {
        return Err(Rejected("the passkey's ID has an odd length"));
    }
    PublicKey::from_cose(key)?;
    Ok(NewPasskey {
        id: id.to_vec(),
        key: key.to_vec(),
        sign_count: parsed.sign_count,
    })
}

/// Checks the answer to `navigator.credentials.get` for `challenge`, signed by the passkey
/// whose COSE key is `key` and whose counter last was `stored_count`. Returns the new count.
pub(crate) fn verify(
    party: Party<'_>,
    challenge: &[u8],
    key: &[u8],
    stored_count: u32,
    assertion: &Assertion,
) -> Result<u32, Rejected> {
    check_client_data(party, "webauthn.get", challenge, &assertion.client_data_json)?;
    let parsed = AuthenticatorData::parse(party, &assertion.authenticator_data)?;
    let client_data_hash = digest::digest(&digest::SHA256, &assertion.client_data_json);
    let signed = [assertion.authenticator_data.as_slice(), client_data_hash.as_ref()].concat();
    if !PublicKey::from_cose(key)?.verify(&signed, &assertion.signature) {
        return Err(Rejected("the signature does not match the device's passkey"));
    }
    // Passkeys that sync between devices count nothing; one that counts never goes back,
    // unless it was copied.
    if (parsed.sign_count != 0 || stored_count != 0) && parsed.sign_count <= stored_count {
        return Err(Rejected("the passkey's counter went back, so it may be a copy"));
    }
    Ok(parsed.sign_count.max(stored_count))
}

/// A passkey's public key.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PublicKey {
    /// An uncompressed P-256 point.
    Es256(Vec<u8>),
    Ed25519(Vec<u8>),
    Rs256 {
        n: Vec<u8>,
        e: Vec<u8>,
    },
}

impl PublicKey {
    fn from_cose(bytes: &[u8]) -> Result<Self, Rejected> {
        let key = cbor::decode_all(bytes).map_err(|_| Rejected("the passkey's key cannot be read"))?;
        let number = |label| key.label(label).and_then(Item::as_integer);
        let bytes = |label| key.label(label).and_then(Item::as_bytes);
        let unsupported = Rejected("the passkey's key is of a kind Kubri does not take");
        match (number(1), number(3).and_then(|alg| i64::try_from(alg).ok())) {
            // EC2 on P-256.
            (Some(2), Some(ES256)) if number(-1) == Some(1) => {
                let (x, y) = (bytes(-2).ok_or(unsupported)?, bytes(-3).ok_or(unsupported)?);
                if x.len() != 32 || y.len() != 32 {
                    return Err(unsupported);
                }
                Ok(PublicKey::Es256([&[4], x, y].concat()))
            }
            // OKP on Ed25519.
            (Some(1), Some(EDDSA)) if number(-1) == Some(6) => match bytes(-2) {
                Some(x) if x.len() == 32 => Ok(PublicKey::Ed25519(x.to_vec())),
                _ => Err(unsupported),
            },
            // RSA, 2048 bits or more.
            (Some(3), Some(RS256)) => {
                let (n, e) = (bytes(-1).ok_or(unsupported)?, bytes(-2).ok_or(unsupported)?);
                if n.len() < 256 || n.len() > 1024 || e.is_empty() || e.len() > 8 {
                    return Err(unsupported);
                }
                Ok(PublicKey::Rs256 {
                    n: n.to_vec(),
                    e: e.to_vec(),
                })
            }
            _ => Err(unsupported),
        }
    }

    fn verify(&self, message: &[u8], sig: &[u8]) -> bool {
        match self {
            PublicKey::Es256(point) => UnparsedPublicKey::new(&signature::ECDSA_P256_SHA256_ASN1, point)
                .verify(message, sig)
                .is_ok(),
            PublicKey::Ed25519(x) => UnparsedPublicKey::new(&signature::ED25519, x)
                .verify(message, sig)
                .is_ok(),
            PublicKey::Rs256 { n, e } => signature::RsaPublicKeyComponents { n, e }
                .verify(&signature::RSA_PKCS1_2048_8192_SHA256, message, sig)
                .is_ok(),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use ring::rand::SystemRandom;
    use ring::signature::{EcdsaKeyPair, Ed25519KeyPair, KeyPair, RsaKeyPair};

    use super::*;
    use crate::remote::cbor::write::encode as to_cbor;

    pub(crate) const PARTY: Party<'static> = Party {
        origin: "https://pc.example.ts.net",
        rp_id: "pc.example.ts.net",
    };

    /// A passkey made up for tests: it signs like a phone would.
    pub(crate) enum TestKey {
        Es256(EcdsaKeyPair),
        Ed25519(Ed25519KeyPair),
        Rs256(RsaKeyPair),
    }

    impl TestKey {
        pub(crate) fn es256() -> Self {
            let rng = SystemRandom::new();
            let alg = &signature::ECDSA_P256_SHA256_ASN1_SIGNING;
            let pkcs8 = EcdsaKeyPair::generate_pkcs8(alg, &rng).unwrap();
            TestKey::Es256(EcdsaKeyPair::from_pkcs8(alg, pkcs8.as_ref(), &rng).unwrap())
        }

        fn ed25519() -> Self {
            let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
            TestKey::Ed25519(Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap())
        }

        /// A 2048-bit key made once with `openssl genpkey -algorithm RSA`.
        fn rs256() -> Self {
            let der = base64::engine::general_purpose::STANDARD
                .decode(include_str!("testdata/rsa-2048.pk8.b64").trim())
                .unwrap();
            TestKey::Rs256(RsaKeyPair::from_pkcs8(&der).unwrap())
        }

        pub(crate) fn cose(&self) -> Vec<u8> {
            let int = |n: i128| Item::Integer(n);
            let entries = match self {
                TestKey::Es256(pair) => {
                    let point = pair.public_key().as_ref();
                    vec![
                        (int(1), int(2)),
                        (int(3), int(-7)),
                        (int(-1), int(1)),
                        (int(-2), Item::Bytes(point[1..33].to_vec())),
                        (int(-3), Item::Bytes(point[33..].to_vec())),
                    ]
                }
                TestKey::Ed25519(pair) => vec![
                    (int(1), int(1)),
                    (int(3), int(-8)),
                    (int(-1), int(6)),
                    (int(-2), Item::Bytes(pair.public_key().as_ref().to_vec())),
                ],
                TestKey::Rs256(pair) => {
                    let public = signature::RsaPublicKeyComponents::<Vec<u8>>::from(pair.public());
                    vec![
                        (int(1), int(3)),
                        (int(3), int(-257)),
                        (int(-1), Item::Bytes(public.n)),
                        (int(-2), Item::Bytes(public.e)),
                    ]
                }
            };
            to_cbor(&Item::Map(entries))
        }

        fn sign(&self, message: &[u8]) -> Vec<u8> {
            let rng = SystemRandom::new();
            match self {
                TestKey::Es256(pair) => pair.sign(&rng, message).unwrap().as_ref().to_vec(),
                TestKey::Ed25519(pair) => pair.sign(message).as_ref().to_vec(),
                TestKey::Rs256(pair) => {
                    let mut out = vec![0; pair.public().modulus_len()];
                    pair.sign(&signature::RSA_PKCS1_SHA256, &rng, message, &mut out)
                        .unwrap();
                    out
                }
            }
        }

        /// What a browser answers `navigator.credentials.create` with: the client data and
        /// the attestation object, for a passkey with `id`.
        pub(crate) fn create(&self, party: Party<'_>, challenge: &[u8], id: &[u8]) -> (Vec<u8>, Vec<u8>) {
            let client_data = client_data("webauthn.create", challenge, party.origin);
            let mut data = authenticator_data(party.rp_id, USER_PRESENT | USER_VERIFIED | ATTESTED, 0);
            data.extend([0; 16]);
            data.extend(u16::try_from(id.len()).unwrap().to_be_bytes());
            data.extend(id);
            data.extend(self.cose());
            let attestation = to_cbor(&Item::Map(vec![
                (Item::Text("fmt".into()), Item::Text("none".into())),
                (Item::Text("attStmt".into()), Item::Map(vec![])),
                (Item::Text("authData".into()), Item::Bytes(data)),
            ]));
            (client_data, attestation)
        }

        /// What a browser answers `navigator.credentials.get` with.
        pub(crate) fn get(&self, party: Party<'_>, challenge: &[u8], id: &[u8], count: u32) -> Assertion {
            let client_data_json = client_data("webauthn.get", challenge, party.origin);
            let authenticator_data = authenticator_data(party.rp_id, USER_PRESENT | USER_VERIFIED, count);
            let hash = digest::digest(&digest::SHA256, &client_data_json);
            let signature = self.sign(&[authenticator_data.as_slice(), hash.as_ref()].concat());
            Assertion {
                id: id.to_vec(),
                client_data_json,
                authenticator_data,
                signature,
            }
        }
    }

    pub(crate) fn client_data(kind: &str, challenge: &[u8], origin: &str) -> Vec<u8> {
        serde_json::json!({ "type": kind, "challenge": encode(challenge), "origin": origin, "crossOrigin": false })
            .to_string()
            .into_bytes()
    }

    pub(crate) fn authenticator_data(rp_id: &str, flags: u8, count: u32) -> Vec<u8> {
        let mut data = digest::digest(&digest::SHA256, rp_id.as_bytes())
            .as_ref()
            .to_vec();
        data.push(flags);
        data.extend(count.to_be_bytes());
        data
    }

    #[test]
    fn makes_and_checks_passkeys_of_every_kind() {
        for key in [TestKey::es256(), TestKey::ed25519(), TestKey::rs256()] {
            let (client_data, attestation) = key.create(PARTY, b"register", b"id-1");
            let new = register(PARTY, b"register", &client_data, &attestation).unwrap();
            assert_eq!(new.id, b"id-1");
            assert_eq!(new.key, key.cose());
            let assertion = key.get(PARTY, b"sign in", b"id-1", 0);
            assert_eq!(
                challenge_of(&assertion.client_data_json).as_deref(),
                Some(&b"sign in"[..])
            );
            assert_eq!(verify(PARTY, b"sign in", &new.key, 0, &assertion), Ok(0));
        }
    }

    #[test]
    fn refuses_answers_for_anything_else() {
        let key = TestKey::es256();
        let cose = key.cose();
        let good = key.get(PARTY, b"challenge", b"id", 0);
        assert!(verify(PARTY, b"challenge", &cose, 0, &good).is_ok());
        let refused = |assertion: &Assertion| verify(PARTY, b"challenge", &cose, 0, assertion).unwrap_err().0;

        // Another challenge, address, name, ceremony or key.
        assert!(verify(PARTY, b"other", &cose, 0, &good).is_err());
        let elsewhere = Party {
            origin: "https://pc.example.ts.net:8443",
            ..PARTY
        };
        assert!(verify(elsewhere, b"challenge", &cose, 0, &good).is_err());
        let evil = Party {
            origin: "https://evil.example",
            rp_id: "evil.example",
        };
        assert_eq!(
            refused(&key.get(evil, b"challenge", b"id", 0)),
            "the passkey was used on another address"
        );
        let mut other_name = good.clone();
        other_name.authenticator_data = authenticator_data("evil.example", USER_PRESENT | USER_VERIFIED, 0);
        assert_eq!(refused(&other_name), "the passkey belongs to another address");
        let mut created = good.clone();
        created.client_data_json = client_data("webauthn.create", b"challenge", PARTY.origin);
        assert_eq!(refused(&created), "the client data is for another ceremony");
        assert!(verify(PARTY, b"challenge", &TestKey::es256().cose(), 0, &good).is_err());

        // Without Face ID, a fingerprint or the PIN; in a frame; a changed byte.
        let mut unverified = good.clone();
        unverified.authenticator_data = authenticator_data(PARTY.rp_id, USER_PRESENT, 0);
        assert_eq!(refused(&unverified), "the user was not verified on the device");
        let mut framed = good.clone();
        framed.client_data_json =
            serde_json::json!({ "type": "webauthn.get", "challenge": encode(b"challenge"),
            "origin": PARTY.origin, "crossOrigin": true })
            .to_string()
            .into_bytes();
        assert_eq!(
            refused(&framed),
            "the passkey was used in a frame of another site"
        );
        let mut changed = good.clone();
        changed.signature[10] ^= 1;
        assert!(verify(PARTY, b"challenge", &cose, 0, &changed).is_err());
        let mut longer = good.clone();
        longer.authenticator_data.push(0);
        assert_eq!(refused(&longer), "the authenticator data is too long");
    }

    #[test]
    fn a_counter_that_goes_back_marks_a_copy() {
        let key = TestKey::ed25519();
        let cose = key.cose();
        assert_eq!(
            verify(PARTY, b"c", &cose, 4, &key.get(PARTY, b"c", b"id", 5)),
            Ok(5)
        );
        assert!(verify(PARTY, b"c", &cose, 5, &key.get(PARTY, b"c", b"id", 5)).is_err());
        assert!(verify(PARTY, b"c", &cose, 5, &key.get(PARTY, b"c", b"id", 0)).is_err());
        assert_eq!(
            verify(PARTY, b"c", &cose, 0, &key.get(PARTY, b"c", b"id", 0)),
            Ok(0)
        );
    }

    #[test]
    fn refuses_new_passkeys_that_do_not_add_up() {
        let key = TestKey::es256();
        let (client_data, attestation) = key.create(PARTY, b"r", b"id");
        assert!(register(PARTY, b"other", &client_data, &attestation).is_err());
        let get = client_data_json_for("webauthn.get");
        assert!(register(PARTY, b"r", &get, &attestation).is_err());
        // A key of an algorithm Kubri does not take, such as P-384.
        let int = |n: i128| Item::Integer(n);
        let p384 = to_cbor(&Item::Map(vec![
            (int(1), int(2)),
            (int(3), int(-35)),
            (int(-1), int(2)),
            (int(-2), Item::Bytes(vec![1; 48])),
            (int(-3), Item::Bytes(vec![1; 48])),
        ]));
        assert!(PublicKey::from_cose(&p384).is_err());
        // An attestation without a new passkey.
        let empty = to_cbor(&Item::Map(vec![
            (Item::Text("fmt".into()), Item::Text("none".into())),
            (
                Item::Text("authData".into()),
                Item::Bytes(authenticator_data(PARTY.rp_id, USER_PRESENT | USER_VERIFIED, 0)),
            ),
        ]));
        assert_eq!(
            register(PARTY, b"r", &client_data, &empty),
            Err(Rejected("the answer holds no new passkey"))
        );
    }

    fn client_data_json_for(kind: &str) -> Vec<u8> {
        client_data(kind, b"r", PARTY.origin)
    }

    /// Changes, cuts and lengthens real answers many times over: each must be refused, and
    /// nothing may panic. The check faces the internet when Kubri is published there.
    #[test]
    fn survives_mangled_answers() {
        let key = TestKey::es256();
        let (client_data, attestation) = key.create(PARTY, b"r", b"id");
        let cose = key.cose();
        let good = key.get(PARTY, b"c", b"id", 0);
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let mut mangle = |bytes: &[u8]| -> Vec<u8> {
            let mut bytes = bytes.to_vec();
            match next() % 3 {
                0 if !bytes.is_empty() => {
                    let at = (next() as usize) % bytes.len();
                    bytes[at] ^= 1 << (next() % 8);
                }
                1 => bytes.truncate((next() as usize) % (bytes.len() + 1)),
                _ => bytes.extend((0..next() % 8).map(|_| next() as u8)),
            }
            bytes
        };
        for _ in 0..5_000 {
            let attestation = mangle(&attestation);
            let client_data = mangle(&client_data);
            let _ = register(PARTY, b"r", &client_data, &attestation);
            let mut assertion = good.clone();
            assertion.authenticator_data = mangle(&good.authenticator_data);
            assertion.signature = mangle(&good.signature);
            assertion.client_data_json = mangle(&good.client_data_json);
            if assertion != good {
                assert!(verify(PARTY, b"c", &cose, 0, &assertion).is_err());
            }
            let _ = PublicKey::from_cose(&mangle(&cose));
        }
    }
}
