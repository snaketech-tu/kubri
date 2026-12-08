//! Which requests that reach Kubri came through Tailscale, and from whom.

use http::HeaderMap;

use crate::{Account, Exposure, Gate, Refusal, Sender};

/// Set by Tailscale to the account of a person's device that sent a request through Serve.
const LOGIN: &str = "tailscale-user-login";
/// Set by Tailscale to `?1` on a request that came from the internet through Funnel.
const FUNNEL: &str = "tailscale-funnel-request";

/// The checks for one publication.
#[derive(Debug)]
pub(super) struct TailscaleGate {
    /// The published name, lowercase.
    host: String,
    port: u16,
    login: String,
    exposure: Exposure,
}

impl TailscaleGate {
    pub(super) fn new(account: &Account, port: u16, exposure: Exposure) -> Self {
        Self {
            host: account.host.to_ascii_lowercase(),
            port,
            login: account.login.clone(),
            exposure,
        }
    }

    /// Whether `host`, from the `Host` header, names the published address. Tailscale passes
    /// on the name the sender gave, so this does not prove a request came through it; it keeps
    /// out a web page that points a name of its own at this computer.
    fn is_published(&self, host: &str) -> bool {
        let (name, port) = match host.rsplit_once(':') {
            Some((name, port)) => (name, port.parse::<u16>().ok()),
            None => (host, Some(443)),
        };
        name.eq_ignore_ascii_case(&self.host) && port == Some(self.port)
    }
}

impl Gate for TailscaleGate {
    fn sender(&self, host: Option<&str>, headers: &HeaderMap) -> Result<Sender, Refusal> {
        if !host.is_some_and(|host| self.is_published(host)) {
            return Err(Refusal::WrongHost);
        }
        match (only(headers, FUNNEL)?, only(headers, LOGIN)?) {
            (Some(_), Some(_)) => Err(Refusal::Unclear),
            (Some("?1"), None) => match self.exposure {
                Exposure::Public => Ok(Sender::Internet),
                Exposure::Private => Err(Refusal::NotPublic),
            },
            (Some(_), None) | (None, None) => Err(Refusal::NotThroughProvider),
            // Both come from the same profile in Tailscale, so they match exactly.
            (None, Some(login)) if is_login(login, &self.login) => Ok(Sender::OwnDevice {
                login: self.login.clone(),
            }),
            (None, Some(_)) => Err(Refusal::OtherAccount),
        }
    }
}

/// Whether `value`, as Tailscale sends it, is `login`. Tailscale sends a login as it is, unless
/// it has letters outside ASCII: then it sends it as encoded words of RFC 2047, such as
/// `=?utf-8?q?j=C3=BCrgen@example.com?=`.
fn is_login(value: &str, login: &str) -> bool {
    // As Go's `mime.QEncoding` decides, which Tailscale uses.
    let encoded = login.chars().any(|c| !(' '..='~').contains(&c) && c != '\t');
    if encoded {
        decoded(value).is_some_and(|value| value == login)
    } else {
        value == login
    }
}

/// The text of `value`, encoded words in UTF-8 and the Q encoding as Go writes them: one or
/// more, separated by a space.
fn decoded(value: &str) -> Option<String> {
    let mut bytes = Vec::new();
    for word in value.split(' ') {
        let text = word.strip_prefix("=?utf-8?q?")?.strip_suffix("?=")?;
        let mut text = text.bytes();
        while let Some(byte) = text.next() {
            match byte {
                b'_' => bytes.push(b' '),
                b'=' => {
                    let high = hex(text.next()?)?;
                    let low = hex(text.next()?)?;
                    bytes.push(high << 4 | low);
                }
                byte => bytes.push(byte),
            }
        }
    }
    String::from_utf8(bytes).ok()
}

fn hex(digit: u8) -> Option<u8> {
    char::from(digit).to_digit(16).and_then(|d| u8::try_from(d).ok())
}

/// The one value of header `name`. Tailscale sets each once; a second value, or one that is
/// not text, came from somewhere else.
fn only<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, Refusal> {
    let mut values = headers.get_all(name).iter();
    let Some(value) = values.next() else {
        return Ok(None);
    };
    if values.next().is_some() {
        return Err(Refusal::Unclear);
    }
    value.to_str().map(Some).map_err(|_| Refusal::Unclear)
}

#[cfg(test)]
mod tests {
    use http::HeaderValue;

    use super::*;

    fn gate(exposure: Exposure, port: u16) -> TailscaleGate {
        let account = Account {
            login: "me@example.com".into(),
            host: "pc.example.ts.net".into(),
        };
        TailscaleGate::new(&account, port, exposure)
    }

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.append(*name, HeaderValue::from_str(value).unwrap());
        }
        headers
    }

    const HOST: Option<&str> = Some("pc.example.ts.net");

    #[test]
    fn lets_in_the_users_own_devices() {
        let gate = gate(Exposure::Private, 443);
        let own = headers(&[(LOGIN, "me@example.com")]);
        assert_eq!(
            gate.sender(HOST, &own),
            Ok(Sender::OwnDevice {
                login: "me@example.com".into()
            })
        );
        // Host names are not case-sensitive.
        assert!(gate.sender(Some("PC.example.ts.net"), &own).is_ok());
        assert!(gate.sender(Some("pc.example.ts.net:443"), &own).is_ok());
    }

    #[test]
    fn refuses_other_accounts_and_devices_without_one() {
        let gate = gate(Exposure::Public, 443);
        for login in [
            "other@example.com",
            "me@example.com.evil.test",
            "xme@example.com",
            "me@example.com ",
            "Me@Example.COM",
            "",
        ] {
            let sent = headers(&[(LOGIN, login)]);
            assert_eq!(gate.sender(HOST, &sent), Err(Refusal::OtherAccount), "{login:?}");
        }
        // Tagged devices and programs on this computer send no account.
        assert_eq!(
            gate.sender(HOST, &HeaderMap::new()),
            Err(Refusal::NotThroughProvider)
        );
        let name_only = headers(&[("tailscale-user-name", "Me")]);
        assert_eq!(gate.sender(HOST, &name_only), Err(Refusal::NotThroughProvider));
    }

    fn gate_for(login: &str) -> TailscaleGate {
        let account = Account {
            login: login.into(),
            host: "pc.example.ts.net".into(),
        };
        TailscaleGate::new(&account, 443, Exposure::Private)
    }

    #[test]
    fn reads_a_login_with_letters_outside_ascii() {
        // As Tailscale encodes them, with Go's `mime.QEncoding`: a long one in two words.
        let gate = gate_for("jürgen@exämple.de");
        let sent = headers(&[(LOGIN, "=?utf-8?q?j=C3=BCrgen@ex=C3=A4mple.de?=")]);
        assert_eq!(
            gate.sender(HOST, &sent),
            Ok(Sender::OwnDevice {
                login: "jürgen@exämple.de".into()
            })
        );
        let long =
            gate_for("ünïcödé-with-a-very-long-local-part-that-goes-on-and-on@sehr-lange-domäne.example.de");
        let sent = headers(&[(
            LOGIN,
            "=?utf-8?q?=C3=BCn=C3=AFc=C3=B6d=C3=A9-with-a-very-long-local-part-that-go?= \
             =?utf-8?q?es-on-and-on@sehr-lange-dom=C3=A4ne.example.de?=",
        )]);
        assert!(long.sender(HOST, &sent).is_ok());

        for other in [
            "=?utf-8?q?j=C3=BCrgen@ex=C3=A4mple.de.evil.test?=",
            "=?utf-8?b?asdf?=",
            "=?iso-8859-1?q?j=FCrgen@ex=E4mple.de?=",
            "=?utf-8?q?j=C3=BCrgen@ex=C3=A4mple.de",
            "=?utf-8?q?j=C3=BCrgen@ex=C3=A4mple.de?= x",
            "=?utf-8?q?j=C3=BCrgen@ex=C3=A4mple.d=?=",
            "=?utf-8?q?j=C3?=",
            "",
        ] {
            let sent = headers(&[(LOGIN, other)]);
            assert_eq!(gate.sender(HOST, &sent), Err(Refusal::OtherAccount), "{other}");
        }
        // An ASCII login arrives as it is, so it is never decoded.
        let gate = gate_for("me@example.com");
        let sent = headers(&[(LOGIN, "=?utf-8?q?me@example.com?=")]);
        assert_eq!(gate.sender(HOST, &sent), Err(Refusal::OtherAccount));
    }

    #[test]
    fn requests_from_the_internet_only_reach_a_public_address() {
        let funnel = headers(&[(FUNNEL, "?1")]);
        assert_eq!(
            gate(Exposure::Private, 443).sender(HOST, &funnel),
            Err(Refusal::NotPublic)
        );
        assert_eq!(
            gate(Exposure::Public, 443).sender(HOST, &funnel),
            Ok(Sender::Internet)
        );
        // Tailscale only ever sets `?1`.
        let odd = headers(&[(FUNNEL, "?0")]);
        assert_eq!(
            gate(Exposure::Public, 443).sender(HOST, &odd),
            Err(Refusal::NotThroughProvider)
        );
    }

    #[test]
    fn refuses_senders_named_twice_or_garbled() {
        let gate = gate(Exposure::Public, 443);
        let both = headers(&[(FUNNEL, "?1"), (LOGIN, "me@example.com")]);
        assert_eq!(gate.sender(HOST, &both), Err(Refusal::Unclear));
        let twice = headers(&[(LOGIN, "other@example.com"), (LOGIN, "me@example.com")]);
        assert_eq!(gate.sender(HOST, &twice), Err(Refusal::Unclear));
        let twice = headers(&[(LOGIN, "me@example.com"), (LOGIN, "me@example.com")]);
        assert_eq!(gate.sender(HOST, &twice), Err(Refusal::Unclear));
        let funnel_twice = headers(&[(FUNNEL, "?1"), (FUNNEL, "?1")]);
        assert_eq!(gate.sender(HOST, &funnel_twice), Err(Refusal::Unclear));
        let mut garbled = HeaderMap::new();
        garbled.insert(LOGIN, HeaderValue::from_bytes(b"me\xff@example.com").unwrap());
        assert_eq!(gate.sender(HOST, &garbled), Err(Refusal::Unclear));
    }

    #[test]
    fn only_the_published_address_counts() {
        let own = headers(&[(LOGIN, "me@example.com")]);
        let gate443 = gate(Exposure::Private, 443);
        for host in [
            None,
            Some(""),
            Some("localhost"),
            Some("127.0.0.1:7878"),
            Some("pc.example.ts.net.evil.test"),
            Some("evil-pc.example.ts.net"),
            Some("pc.example.ts.net."),
            Some("pc.example.ts.net:8443"),
            Some("pc.example.ts.net:"),
            Some("pc.example.ts.net:443:443"),
            Some("pc"),
            Some("100.64.0.1"),
        ] {
            assert_eq!(gate443.sender(host, &own), Err(Refusal::WrongHost), "{host:?}");
        }
        let gate8443 = gate(Exposure::Private, 8443);
        assert!(gate8443.sender(Some("pc.example.ts.net:8443"), &own).is_ok());
        assert_eq!(gate8443.sender(HOST, &own), Err(Refusal::WrongHost));
    }
}
