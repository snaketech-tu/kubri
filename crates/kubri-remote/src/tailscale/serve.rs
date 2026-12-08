//! `tailscale serve` and `tailscale funnel`, run in the foreground as a child process.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use futures::FutureExt;
use futures::future::BoxFuture;
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::Child;
use tokio::sync::mpsc;

use crate::tether::Tether;
use crate::{Exposure, Problem, Running};

/// How long Tailscale may take to publish.
const START_TIMEOUT: Duration = Duration::from_secs(20);

/// Gives a non-root user on Linux the right to publish, once.
const OPERATOR: &str = "sudo tailscale set --operator=$USER";

/// Why publishing on one port did not work.
pub(super) enum Start {
    /// Something else already uses the port; another may be free.
    PortTaken,
    Problem(Problem),
}

/// What one line Tailscale printed means.
#[derive(Debug, PartialEq, Eq)]
enum Line {
    /// The published address: Tailscale publishes now.
    Published,
    /// Something else is published on the port.
    PortTaken,
    /// This user may not change what Tailscale publishes.
    Denied,
    /// Tailscale asks for the feature to be turned on at this address.
    TurnOn(String),
    Other,
}

fn classify(line: &str, url: &str) -> Line {
    let line = line.trim();
    if line
        .trim_end_matches('/')
        .eq_ignore_ascii_case(url.trim_end_matches('/'))
    {
        Line::Published
    } else if let Some(host) = https_host(line)
        && https_host(url).is_some_and(|ours| !ours.eq_ignore_ascii_case(host))
    {
        // An address elsewhere: the page of the control server that turns the feature on.
        Line::TurnOn(line.to_owned())
    } else if line.contains("already exists for port") || line.contains("is already serving") {
        Line::PortTaken
    } else if line.contains("serve config denied") || line.contains("Access denied") {
        Line::Denied
    } else {
        Line::Other
    }
}

/// The host of an `https://` address that is a whole line.
fn https_host(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("https://")?;
    if rest.contains(char::is_whitespace) {
        return None;
    }
    rest.split(['/', ':', '?', '#'])
        .next()
        .filter(|host| !host.is_empty())
}

/// Runs `tailscale serve` (private) or `tailscale funnel` (public) for `https://<host>:<public>`
/// to `http://127.0.0.1:<port>`, and waits until Tailscale prints `url`.
pub(super) async fn start(
    program: &Path,
    exposure: Exposure,
    public: u16,
    port: u16,
    url: &str,
) -> Result<Serving, Start> {
    let command = match exposure {
        Exposure::Private => "serve",
        Exposure::Public => "funnel",
    };
    let mut child = crate::command::quiet(program)
        .arg(command)
        .arg(format!("--https={public}"))
        .arg(format!("http://127.0.0.1:{port}"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| {
            Start::Problem(match err.kind() {
                std::io::ErrorKind::NotFound => Problem::NotInstalled,
                _ => Problem::Failed {
                    message: err.to_string(),
                },
            })
        })?;
    let tether = Tether::tie(&child);
    let mut lines = output_lines(&mut child);
    match tokio::time::timeout(START_TIMEOUT, until_published(&mut lines, url)).await {
        Ok(Ok(())) => {
            // Keep reading, so Tailscale never waits on a full pipe.
            tokio::spawn(async move {
                while let Some(line) = lines.recv().await {
                    tracing::debug!(line, "tailscale");
                }
            });
            Ok(Serving { child, tether })
        }
        Ok(Err(start)) => Err(start),
        Err(_) => Err(Start::Problem(Problem::Failed {
            message: format!("tailscale {command} did not answer in time"),
        })),
    }
}

/// Reads lines until Tailscale publishes, or says why it does not.
async fn until_published(lines: &mut mpsc::Receiver<String>, url: &str) -> Result<(), Start> {
    let mut said = Vec::new();
    while let Some(line) = lines.recv().await {
        match classify(&line, url) {
            Line::Published => return Ok(()),
            Line::PortTaken => return Err(Start::PortTaken),
            Line::Denied => {
                return Err(Start::Problem(Problem::NeedsPermission {
                    command: OPERATOR.into(),
                }));
            }
            Line::TurnOn(url) => return Err(Start::Problem(Problem::NeedsApproval { url })),
            Line::Other if !line.trim().is_empty() => said.push(line.trim().to_owned()),
            Line::Other => {}
        }
    }
    // Tailscale ended without publishing.
    let message = if said.is_empty() {
        "tailscale ended without publishing".to_owned()
    } else {
        said.join(" ")
    };
    Err(Start::Problem(Problem::Failed { message }))
}

/// The lines Tailscale prints on stdout and stderr, as they come. The channel closes once
/// both end.
fn output_lines(child: &mut Child) -> mpsc::Receiver<String> {
    let (sender, receiver) = mpsc::channel(64);
    if let Some(stdout) = child.stdout.take() {
        tokio::spawn(forward(stdout, sender.clone()));
    }
    if let Some(stderr) = child.stderr.take() {
        tokio::spawn(forward(stderr, sender));
    }
    receiver
}

async fn forward(stream: impl AsyncRead + Unpin, sender: mpsc::Sender<String>) {
    let mut lines = BufReader::new(stream).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        if sender.send(line).await.is_err() {
            break;
        }
    }
}

/// Tailscale publishing Kubri. The address goes down when the child ends, which it does with
/// Kubri.
pub(super) struct Serving {
    child: Child,
    tether: Tether,
}

impl Running for Serving {
    fn ended(&mut self) -> Option<String> {
        let ended = match self.child.try_wait() {
            Ok(Some(status)) => Some(format!("tailscale stopped publishing ({status})")),
            Ok(None) => None,
            Err(err) => Some(err.to_string()),
        };
        if ended.is_some() {
            self.tether.release();
        }
        ended
    }

    fn stop(mut self: Box<Self>) -> BoxFuture<'static, ()> {
        async move {
            if let Err(err) = self.child.start_kill() {
                tracing::warn!(%err, "could not stop tailscale");
            }
            // Before the child is reaped and its ID can go to another process.
            self.tether.release();
            if let Err(err) = self.child.wait().await {
                tracing::warn!(%err, "could not stop tailscale");
            }
        }
        .boxed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_tailscale_prints() {
        let url = "https://pc.example.ts.net/";
        assert_eq!(classify("https://pc.example.ts.net/", url), Line::Published);
        assert_eq!(classify("  https://PC.example.ts.net  ", url), Line::Published);
        assert_eq!(classify("Available within your tailnet:", url), Line::Other);
        assert_eq!(classify("|-- proxy http://127.0.0.1:7878", url), Line::Other);
        assert_eq!(
            classify("error: listener already exists for port 443", url),
            Line::PortTaken
        );
        assert_eq!(
            classify(
                r#"want to serve "https", but port 443 is already serving "tcp""#,
                url
            ),
            Line::PortTaken
        );
        assert_eq!(classify("Access denied: serve config denied", url), Line::Denied);
        assert_eq!(
            classify("         https://login.tailscale.com/f/serve?node=nX1", url),
            Line::TurnOn("https://login.tailscale.com/f/serve?node=nX1".into())
        );
        // Another port of this computer is not a page to turn something on.
        assert_eq!(classify("https://pc.example.ts.net:8443/", url), Line::Other);
        assert_eq!(classify("see https://example.com for more", url), Line::Other);
    }
}
