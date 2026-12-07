//! What `tailscale status --json` says about this computer.

use std::collections::HashMap;

use serde::Deserialize;

use crate::{Account, Exposure, Problem};

/// The capability for HTTPS certificates, which Serve and Funnel need.
const HTTPS: &str = "https";
/// The node attribute that allows Funnel.
const FUNNEL: &str = "funnel";

/// The parts of the status Kubri reads; Tailscale's `ipnstate.Status`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Status {
    /// `NoState`, `NeedsLogin`, `NeedsMachineAuth`, `Stopped`, `Starting` or `Running`.
    backend_state: String,
    #[serde(rename = "Self")]
    this: Option<Node>,
    /// The names Tailscale gets HTTPS certificates for, without trailing dots.
    #[serde(default)]
    cert_domains: Option<Vec<String>>,
    /// The accounts of the nodes, by user ID.
    #[serde(default)]
    user: Option<HashMap<String, User>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Node {
    /// The full name, ending with a dot: `pc.example.ts.net.`.
    #[serde(rename = "DNSName")]
    dns_name: String,
    #[serde(rename = "UserID")]
    user_id: i64,
    /// Tags make the node belong to no person.
    #[serde(default)]
    tags: Option<Vec<String>>,
    /// Older Tailscale lists capabilities here; newer ones as the keys of `CapMap` as well.
    #[serde(default)]
    capabilities: Option<Vec<String>>,
    #[serde(default)]
    cap_map: Option<HashMap<String, serde_json::Value>>,
}

impl Node {
    fn has(&self, capability: &str) -> bool {
        self.capabilities.iter().flatten().any(|c| c == capability)
            || self
                .cap_map
                .as_ref()
                .is_some_and(|map| map.contains_key(capability))
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct User {
    login_name: String,
}

impl Status {
    pub(super) fn parse(json: &[u8]) -> Result<Self, Problem> {
        serde_json::from_slice(json).map_err(|err| Problem::Failed {
            message: format!("Kubri cannot read what tailscale status says: {err}"),
        })
    }

    /// The account and name of this computer, when Tailscale can publish with `exposure`.
    pub(super) fn account(&self, exposure: Exposure) -> Result<Account, Problem> {
        match self.backend_state.as_str() {
            "Running" => {}
            "NeedsLogin" | "NeedsMachineAuth" => return Err(Problem::SignedOut),
            "Stopped" => return Err(Problem::Stopped),
            _ => return Err(Problem::NotRunning),
        }
        let node = self.this.as_ref().ok_or(Problem::NotRunning)?;
        if node.tags.as_ref().is_some_and(|tags| !tags.is_empty()) {
            return Err(Problem::NoOwner);
        }
        let login = self
            .user
            .as_ref()
            .and_then(|users| users.get(&node.user_id.to_string()))
            .map(|user| user.login_name.trim().to_owned())
            .filter(|login| !login.is_empty())
            .ok_or(Problem::NoOwner)?;
        let host = node.dns_name.trim_end_matches('.').to_ascii_lowercase();
        let certified = self
            .cert_domains
            .iter()
            .flatten()
            .any(|domain| domain.eq_ignore_ascii_case(&host));
        if host.is_empty() || !certified || !node.has(HTTPS) {
            return Err(Problem::HttpsOff);
        }
        if exposure == Exposure::Public && !node.has(FUNNEL) {
            return Err(Problem::PublicNotAllowed);
        }
        Ok(Account { login, host })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// A status as Tailscale 1.9x writes it, shortened.
    fn running() -> Value {
        json!({
            "Version": "1.92.1",
            "BackendState": "Running",
            "Self": {
                "ID": "nX1",
                "HostName": "pc",
                "DNSName": "pc.example.ts.net.",
                "UserID": 123,
                "TailscaleIPs": ["100.64.0.1"],
                "CapMap": { "https": null, "funnel": null, "https://tailscale.com/cap/file-sharing": null },
                "Online": true
            },
            "CertDomains": ["pc.example.ts.net"],
            "User": {
                "123": { "ID": 123, "LoginName": "me@example.com", "DisplayName": "Me" },
                "456": { "ID": 456, "LoginName": "other@example.com", "DisplayName": "Other" }
            }
        })
    }

    fn account(status: &Value, exposure: Exposure) -> Result<Account, Problem> {
        Status::parse(status.to_string().as_bytes())?.account(exposure)
    }

    #[test]
    fn reads_the_account_and_name_of_this_computer() {
        let account = account(&running(), Exposure::Public).unwrap();
        assert_eq!(account.login, "me@example.com");
        assert_eq!(account.host, "pc.example.ts.net");
    }

    #[test]
    fn says_what_keeps_tailscale_from_publishing() {
        for (state, problem) in [
            ("NeedsLogin", Problem::SignedOut),
            ("NeedsMachineAuth", Problem::SignedOut),
            ("Stopped", Problem::Stopped),
            ("Starting", Problem::NotRunning),
            ("NoState", Problem::NotRunning),
        ] {
            let mut status = running();
            status["BackendState"] = json!(state);
            assert_eq!(account(&status, Exposure::Private), Err(problem), "{state}");
        }

        let mut status = running();
        status["Self"]["CapMap"] = json!({ "funnel": null });
        assert_eq!(account(&status, Exposure::Private), Err(Problem::HttpsOff));
        let mut status = running();
        status["CertDomains"] = Value::Null;
        assert_eq!(account(&status, Exposure::Private), Err(Problem::HttpsOff));
        let mut status = running();
        status["Self"]["DNSName"] = json!("");
        status["CertDomains"] = json!([""]);
        assert_eq!(account(&status, Exposure::Private), Err(Problem::HttpsOff));

        let mut status = running();
        status["Self"]["CapMap"] = json!({ "https": null });
        assert!(account(&status, Exposure::Private).is_ok());
        assert_eq!(account(&status, Exposure::Public), Err(Problem::PublicNotAllowed));

        // Older versions list capabilities without CapMap.
        let mut status = running();
        status["Self"]["CapMap"] = Value::Null;
        status["Self"]["Capabilities"] = json!(["https", "funnel"]);
        assert!(account(&status, Exposure::Public).is_ok());

        let garbled = Status::parse(b"not json").unwrap_err();
        assert!(matches!(garbled, Problem::Failed { .. }));
    }

    #[test]
    fn a_computer_without_an_owner_cannot_tell_devices_apart() {
        // A tagged node belongs to no person, so there is no account to compare requests with.
        let mut status = running();
        status["Self"]["Tags"] = json!(["tag:server"]);
        assert_eq!(account(&status, Exposure::Private), Err(Problem::NoOwner));
        let mut status = running();
        status["Self"]["UserID"] = json!(789);
        assert_eq!(account(&status, Exposure::Private), Err(Problem::NoOwner));
        let mut status = running();
        status["User"]["123"]["LoginName"] = json!(" ");
        assert_eq!(account(&status, Exposure::Private), Err(Problem::NoOwner));
    }
}
