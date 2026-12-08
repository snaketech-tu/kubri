//! Tailscale as a provider. Kubri asks `tailscale status --json` whether this computer is
//! signed in and may serve HTTPS, then runs `tailscale serve` (only the user's own devices)
//! or `tailscale funnel` (the internet) in the foreground, as a child process: the address
//! goes down with it when Kubri stops or drops the publication. A Kubri that is killed leaves
//! the child running, and the address up, so the app stops it when it quits.
//!
//! Tailscale passes each request on to `127.0.0.1` with the sender's account in
//! `Tailscale-User-Login`, or `Tailscale-Funnel-Request` for one from the internet, and removes
//! those headers from what the sender sent. Another program on this computer can send them
//! too, so they only narrow who gets as far as pairing and signing in; they never stand in
//! for it.

mod gate;
mod serve;
mod status;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures::FutureExt;
use futures::future::BoxFuture;

use crate::{Account, Blocked, Exposure, Problem, Provider, ProviderKind, Publication, Published};

/// How long `tailscale status` may take.
const STATUS_TIMEOUT: Duration = Duration::from_secs(10);

/// The ports Tailscale publishes HTTPS on, in the order Kubri tries them. Funnel allows only
/// these; another program may already use one of them.
const PORTS: [u16; 3] = [443, 8443, 10000];

/// Tailscale's command-line tool on this computer, if it is installed.
pub struct Tailscale {
    program: Option<PathBuf>,
}

impl Tailscale {
    /// Tailscale as installed on this computer.
    pub fn find() -> Self {
        Self {
            program: crate::command::find(&candidates()),
        }
    }

    /// Tailscale's command-line tool at `program`, as in tests.
    pub fn at(program: PathBuf) -> Self {
        Self {
            program: Some(program),
        }
    }

    fn blocked(&self, problem: Problem) -> Blocked {
        Blocked {
            provider: ProviderKind::Tailscale,
            help: help(&problem).map(Into::into),
            problem,
        }
    }

    async fn account(&self, exposure: Exposure) -> Result<Account, Problem> {
        let program = self.program.as_deref().ok_or(Problem::NotInstalled)?;
        let output = crate::command::output(program, &["status", "--json"], STATUS_TIMEOUT)
            .await
            .map_err(|err| match err.kind() {
                std::io::ErrorKind::NotFound => Problem::NotInstalled,
                _ => Problem::Failed {
                    message: err.to_string(),
                },
            })?;
        if !output.status.success() {
            // `tailscale status` fails when tailscaled does not run.
            tracing::info!(stderr = %String::from_utf8_lossy(&output.stderr), "tailscale status failed");
            return Err(Problem::NotRunning);
        }
        status::Status::parse(&output.stdout)?.account(exposure)
    }

    async fn start(&self, exposure: Exposure, port: u16) -> Result<Publication, Problem> {
        let account = self.account(exposure).await?;
        let program = self.program.as_deref().ok_or(Problem::NotInstalled)?;
        for public_port in PORTS {
            let url = url(&account.host, public_port);
            match serve::start(program, exposure, public_port, port, &url).await {
                Ok(child) => {
                    let gate = gate::TailscaleGate::new(&account, public_port, exposure);
                    let published = Published {
                        provider: ProviderKind::Tailscale,
                        exposure,
                        url,
                        account,
                    };
                    return Ok(Publication::new(published, Arc::new(gate), Box::new(child)));
                }
                Err(serve::Start::PortTaken) => {
                    tracing::info!(
                        public_port,
                        "tailscale already publishes something here, trying the next port"
                    );
                }
                Err(serve::Start::Problem(problem)) => return Err(problem),
            }
        }
        Err(Problem::PortsTaken)
    }
}

impl Provider for Tailscale {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Tailscale
    }

    fn exposures(&self) -> &'static [Exposure] {
        &[Exposure::Private, Exposure::Public]
    }

    fn check(&self, exposure: Exposure) -> BoxFuture<'_, Result<Account, Blocked>> {
        async move { self.account(exposure).await.map_err(|p| self.blocked(p)) }.boxed()
    }

    fn publish(&self, exposure: Exposure, port: u16) -> BoxFuture<'_, Result<Publication, Blocked>> {
        async move { self.start(exposure, port).await.map_err(|p| self.blocked(p)) }.boxed()
    }
}

/// The address of `host` on `port`, as Tailscale prints it.
fn url(host: &str, port: u16) -> String {
    match port {
        443 => format!("https://{host}/"),
        port => format!("https://{host}:{port}/"),
    }
}

/// Tailscale's page about `problem`, from its own documentation and error messages.
fn help(problem: &Problem) -> Option<&'static str> {
    match problem {
        Problem::NotInstalled => Some("https://tailscale.com/download"),
        Problem::HttpsOff => Some("https://tailscale.com/s/https"),
        Problem::PublicNotAllowed => Some("https://tailscale.com/s/no-funnel"),
        Problem::NeedsPermission { .. } => {
            Some("https://tailscale.com/docs/reference/troubleshooting/linux/linux-operator-permission")
        }
        Problem::NotRunning
        | Problem::PublicOff
        | Problem::SignedOut
        | Problem::Stopped
        | Problem::NoOwner
        | Problem::NeedsApproval { .. }
        | Problem::PortsTaken
        | Problem::Failed { .. } => None,
    }
}

/// Where Tailscale's installers put its command-line tool: on the `PATH`, in the macOS app,
/// with Homebrew, and in Program Files on Windows.
fn candidates() -> Vec<PathBuf> {
    let mut candidates = vec![PathBuf::from("tailscale")];
    if cfg!(target_os = "macos") {
        candidates.extend(
            [
                "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
                "/opt/homebrew/bin/tailscale",
                "/usr/local/bin/tailscale",
            ]
            .map(PathBuf::from),
        );
    } else if cfg!(windows) {
        let program_files = std::env::var_os("ProgramFiles")
            .map_or_else(|| PathBuf::from(r"C:\Program Files"), PathBuf::from);
        candidates.push(program_files.join("Tailscale").join("tailscale.exe"));
    } else {
        candidates.extend(
            [
                "/usr/bin/tailscale",
                "/usr/local/bin/tailscale",
                "/run/current-system/sw/bin/tailscale",
            ]
            .map(PathBuf::from),
        );
    }
    candidates
}

/// Runs the provider against a stand-in for Tailscale's command-line tool, a shell script
/// that answers from files next to it and writes down how it was called.
#[cfg(test)]
#[cfg(unix)]
mod tests {
    use std::path::{Path, PathBuf};

    use http::{HeaderMap, HeaderValue};

    use super::*;
    use crate::Sender;

    const SCRIPT: &str = r#"#!/bin/sh
dir=$(dirname "$0")
for arg in "$@"; do printf '[%s]' "$arg" >> "$dir/args"; done
echo >> "$dir/args"
case "$1" in
status)
  if [ -f "$dir/down" ]; then echo "failed to connect to local tailscaled" >&2; exit 1; fi
  cat "$dir/status.json"
  exit 0 ;;
serve|funnel)
  port=${2#--https=}
  if grep -qx "$port" "$dir/taken" 2>/dev/null; then
    echo "error: listener already exists for port $port" >&2; exit 1
  fi
  if [ -f "$dir/denied" ]; then echo "Access denied: serve config denied" >&2; exit 1; fi
  if [ -f "$dir/approval" ]; then
    echo "Serve is not enabled on your tailnet."; echo; echo "         https://login.tailscale.com/f/serve?node=nX1"
    exit 0
  fi
  echo $$ > "$dir/pid"
  url="https://pc.example.ts.net/"
  if [ "$port" != 443 ]; then url="https://pc.example.ts.net:$port/"; fi
  echo "Available within your tailnet:"; echo; echo "$url"; echo "|-- proxy $3"; echo; echo "Press Ctrl+C to exit."
  if [ -f "$dir/quits" ]; then exit 0; fi
  exec sleep 600 ;;
esac
exit 2
"#;

    const STATUS: &str = r#"{
        "BackendState": "Running",
        "Self": { "DNSName": "pc.example.ts.net.", "UserID": 1, "CapMap": { "https": null, "funnel": null } },
        "CertDomains": ["pc.example.ts.net"],
        "User": { "1": { "LoginName": "me@example.com" } }
    }"#;

    /// The script, written once before any test starts a process: a process started while
    /// the script is open for writing would keep it open, and running it would fail with
    /// "text file busy".
    fn script() -> &'static Path {
        static SCRIPT_FILE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        SCRIPT_FILE.get_or_init(|| {
            use std::os::unix::fs::PermissionsExt;
            let dir = std::env::temp_dir().join(format!("kubri-remote-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let program = dir.join("tailscale");
            std::fs::write(&program, SCRIPT).unwrap();
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
            program
        })
    }

    /// A folder with the stand-in and a status that allows everything. The stand-in is a link
    /// to the script, which answers from the folder the link is in.
    fn stand_in(name: &str) -> PathBuf {
        let script = script();
        let dir = std::env::temp_dir().join(format!("kubri-remote-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::os::unix::fs::symlink(script, dir.join("tailscale")).unwrap();
        std::fs::write(dir.join("status.json"), STATUS).unwrap();
        dir
    }

    fn calls(dir: &Path) -> Vec<String> {
        std::fs::read_to_string(dir.join("args"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn alive(dir: &Path) -> bool {
        let pid = std::fs::read_to_string(dir.join("pid")).unwrap();
        std::process::Command::new("kill")
            .args(["-0", pid.trim()])
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap()
            .success()
    }

    async fn problem(dir: &Path, exposure: Exposure) -> Problem {
        let tailscale = Tailscale::at(dir.join("tailscale"));
        match tailscale.publish(exposure, 7878).await {
            Ok(_) => panic!("published"),
            Err(blocked) => blocked.problem,
        }
    }

    #[tokio::test]
    async fn publishes_to_the_users_devices_until_stopped() {
        let dir = stand_in("serve");
        let tailscale = Tailscale::at(dir.join("tailscale"));
        let publication = tailscale.publish(Exposure::Private, 7878).await.unwrap();
        assert_eq!(publication.published().url, "https://pc.example.ts.net/");
        assert_eq!(publication.published().account.login, "me@example.com");
        // Each argument on its own, built from numbers: nothing for a shell to read.
        assert_eq!(
            calls(&dir),
            ["[status][--json]", "[serve][--https=443][http://127.0.0.1:7878]"]
        );
        let mut headers = HeaderMap::new();
        headers.insert("tailscale-user-login", HeaderValue::from_static("me@example.com"));
        assert!(matches!(
            publication.sender(Some("pc.example.ts.net"), &headers),
            Ok(Sender::OwnDevice { .. })
        ));
        let mut publication = publication;
        assert_eq!(publication.ended(), None);
        assert!(alive(&dir));
        publication.stop().await;
        assert!(!alive(&dir), "tailscale serve still runs after stopping");
    }

    #[tokio::test]
    async fn dropping_a_publication_takes_it_down() {
        let dir = stand_in("drop");
        let tailscale = Tailscale::at(dir.join("tailscale"));
        let publication = tailscale.publish(Exposure::Public, 7878).await.unwrap();
        assert_eq!(calls(&dir)[1], "[funnel][--https=443][http://127.0.0.1:7878]");
        drop(publication);
        for _ in 0..50 {
            if !alive(&dir) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("tailscale funnel still runs after the publication was dropped");
    }

    #[tokio::test]
    async fn moves_to_the_next_port_when_one_is_taken() {
        let dir = stand_in("taken");
        std::fs::write(dir.join("taken"), "443\n").unwrap();
        let tailscale = Tailscale::at(dir.join("tailscale"));
        let publication = tailscale.publish(Exposure::Private, 7878).await.unwrap();
        assert_eq!(publication.published().url, "https://pc.example.ts.net:8443/");
        let mut headers = HeaderMap::new();
        headers.insert("tailscale-user-login", HeaderValue::from_static("me@example.com"));
        assert!(
            publication
                .sender(Some("pc.example.ts.net:8443"), &headers)
                .is_ok()
        );
        assert!(publication.sender(Some("pc.example.ts.net"), &headers).is_err());

        std::fs::write(dir.join("taken"), "443\n8443\n10000\n").unwrap();
        assert_eq!(problem(&dir, Exposure::Private).await, Problem::PortsTaken);
    }

    #[tokio::test]
    async fn says_what_the_user_has_to_do() {
        let dir = stand_in("problems");
        std::fs::write(dir.join("denied"), "").unwrap();
        let tailscale = Tailscale::at(dir.join("tailscale"));
        let blocked = tailscale.publish(Exposure::Private, 7878).await.err().unwrap();
        assert_eq!(
            blocked.problem,
            Problem::NeedsPermission {
                command: "sudo tailscale set --operator=$USER".into()
            }
        );
        assert!(blocked.help.is_some());

        std::fs::remove_file(dir.join("denied")).unwrap();
        std::fs::write(dir.join("approval"), "").unwrap();
        assert_eq!(
            problem(&dir, Exposure::Private).await,
            Problem::NeedsApproval {
                url: "https://login.tailscale.com/f/serve?node=nX1".into()
            }
        );

        std::fs::write(dir.join("down"), "").unwrap();
        assert_eq!(problem(&dir, Exposure::Private).await, Problem::NotRunning);
        let missing = Tailscale::at(dir.join("nothing-here"));
        let blocked = missing.check(Exposure::Private).await.unwrap_err();
        assert_eq!(blocked.problem, Problem::NotInstalled);
        assert_eq!(blocked.help.as_deref(), Some("https://tailscale.com/download"));
    }

    #[tokio::test]
    async fn never_starts_funnel_where_it_is_not_allowed() {
        let dir = stand_in("no-funnel");
        let status = STATUS.replace(r#", "funnel": null"#, "");
        std::fs::write(dir.join("status.json"), status).unwrap();
        assert_eq!(problem(&dir, Exposure::Public).await, Problem::PublicNotAllowed);
        assert_eq!(calls(&dir), ["[status][--json]"]);
    }

    #[tokio::test]
    async fn notices_when_tailscale_stops_by_itself() {
        let dir = stand_in("quits");
        std::fs::write(dir.join("quits"), "").unwrap();
        let tailscale = Tailscale::at(dir.join("tailscale"));
        let mut publication = tailscale.publish(Exposure::Private, 7878).await.unwrap();
        for _ in 0..100 {
            if publication.ended().is_some() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the publication did not notice that tailscale ended");
    }
}
