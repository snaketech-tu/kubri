//! Whether a newer Kubri is out, from the latest release on GitHub, and what changed since the
//! version running, from the changelog of that release.

use crate::Locked;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::{Error, Result};

const REPO: &str = "snaketech-tu/kubri";
const LATEST: &str = "https://api.github.com/repos/snaketech-tu/kubri/releases/latest";
/// GitHub is asked at most this often; the answer in between is the last one.
const KEEP: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LatestRelease {
    /// Like `1.0.0`.
    pub version: String,
    /// The release page with its notes and downloads.
    pub url: String,
    /// The version running.
    pub current: String,
    /// The release is newer than the version running.
    pub newer: bool,
    /// What changed in each version after the one running, newest first, when the release is
    /// newer and its changelog could be read.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<ReleaseChanges>>", optional)]
    pub changes: Vec<ReleaseChanges>,
}

/// One version's entry of the changelog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct ReleaseChanges {
    /// Like `1.0.0`.
    pub version: String,
    /// The day it was released, like `2026-12-04`, when the changelog says.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub date: Option<String>,
    /// The entry in Markdown, with links that work outside the repository.
    pub notes: String,
}

#[derive(Deserialize)]
struct GitHubRelease {
    tag_name: String,
    html_url: String,
}

static CLIENT: LazyLock<std::result::Result<reqwest::Client, String>> = LazyLock::new(|| {
    // kube brings ring; reqwest uses whatever provider the process has.
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        // GitHub refuses requests without one.
        .user_agent(concat!("kubri/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())
});

static LAST: Mutex<Option<(Instant, LatestRelease)>> = Mutex::new(None);

/// The latest release of Kubri, and whether it is newer than this one. Only this asks GitHub,
/// and only when the app asks, which it does once a start unless turned off in the settings.
pub async fn latest_release() -> Result<LatestRelease> {
    if let Some((at, release)) = LAST.locked().clone()
        && at.elapsed() < KEEP
    {
        return Ok(release);
    }
    let fail =
        |e: reqwest::Error| Error::Unsupported(format!("Could not ask GitHub for the latest release: {e}"));
    let client = CLIENT.as_ref().map_err(|e| Error::Unsupported(e.clone()))?;
    let found: GitHubRelease = client
        .get(LATEST)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(fail)?
        .json()
        .await
        .map_err(fail)?;
    let mut release = compare(&found.tag_name, &found.html_url, env!("CARGO_PKG_VERSION"));
    if release.newer {
        release.changes = changes_since(client, &found.tag_name, &release.current).await;
    }
    *LAST.locked() = Some((Instant::now(), release.clone()));
    Ok(release)
}

/// The changelog entries after `current`, from `CHANGELOG.md` at the release's tag. Without
/// them, the update dialog still links the release page, so a failure is only logged.
async fn changes_since(client: &reqwest::Client, tag: &str, current: &str) -> Vec<ReleaseChanges> {
    let url = format!("https://api.github.com/repos/{REPO}/contents/CHANGELOG.md?ref={tag}");
    let text = async {
        client
            .get(&url)
            .header(reqwest::header::ACCEPT, "application/vnd.github.raw")
            .send()
            .await?
            .error_for_status()?
            .text()
            .await
    };
    match text.await {
        Ok(text) => parse_changelog(&text, tag, current),
        Err(e) => {
            tracing::info!("cannot read the changelog of Kubri {tag}: {e}");
            Vec::new()
        }
    }
}

/// The entries of a changelog with a `## 1.2.3 — 2026-12-04` heading per version, for the
/// versions after `current` up to the release `tag`, newest first as in the file.
fn parse_changelog(text: &str, tag: &str, current: &str) -> Vec<ReleaseChanges> {
    let (Some(latest), Some(running)) = (parse(tag.trim_start_matches('v')), parse(current)) else {
        return Vec::new();
    };
    let mut entries: Vec<(String, Option<String>, Vec<&str>)> = Vec::new();
    for line in text.lines() {
        if let Some(heading) = line.strip_prefix("## ") {
            let (version, date) = heading.split_once(['—', '–']).unwrap_or((heading, ""));
            let date = date.trim();
            entries.push((
                version.trim().to_owned(),
                (!date.is_empty()).then(|| date.to_owned()),
                Vec::new(),
            ));
        } else if let Some((_, _, lines)) = entries.last_mut() {
            lines.push(line);
        }
    }
    entries
        .into_iter()
        .filter(|(version, ..)| parse(version).is_some_and(|v| v > running && v <= latest))
        .map(|(version, date, lines)| ReleaseChanges {
            version,
            date,
            notes: plain_markdown(lines.join("\n").trim(), tag),
        })
        .collect()
}

static KBD: LazyLock<regex::Regex> = LazyLock::new(|| {
    #[expect(clippy::unwrap_used, reason = "a fixed pattern")]
    regex::Regex::new(r"<kbd>([^<]*)</kbd>").unwrap()
});
static RELATIVE_LINK: LazyLock<regex::Regex> = LazyLock::new(|| {
    #[expect(clippy::unwrap_used, reason = "a fixed pattern")]
    regex::Regex::new(r"\]\(([^)\s:]+)\)").unwrap()
});

/// Markdown the app can show: keys as code instead of `<kbd>`, and links into the repository,
/// like `docs/K9S.md#plugins`, to the file on GitHub as it was in the release.
fn plain_markdown(notes: &str, tag: &str) -> String {
    let notes = KBD.replace_all(notes, "`$1`");
    RELATIVE_LINK
        .replace_all(&notes, |c: &regex::Captures<'_>| {
            let path = c[1].trim_start_matches("./");
            let file = if path.starts_with('#') { "CHANGELOG.md" } else { "" };
            format!("](https://github.com/{REPO}/blob/{tag}/{file}{path})")
        })
        .into_owned()
}

fn compare(tag: &str, url: &str, current: &str) -> LatestRelease {
    let version = tag.trim_start_matches('v').to_owned();
    let newer =
        matches!((parse(&version), parse(current)), (Some(latest), Some(running)) if latest > running);
    LatestRelease {
        version,
        url: url.to_owned(),
        current: current.to_owned(),
        newer,
        changes: Vec::new(),
    }
}

/// `1.2.3` as numbers; anything after the patch number, like `-rc.1`, is ignored.
fn parse(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.splitn(3, '.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?;
    let digits = patch.find(|c: char| !c.is_ascii_digit()).unwrap_or(patch.len());
    Some((major, minor, patch[..digits].parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions_by_number() {
        let url = "https://github.com/snaketech-tu/kubri/releases/tag/v1.0.0";
        let release = compare("v1.0.0", url, "0.9.0");
        assert_eq!(release.version, "1.0.0");
        assert_eq!(release.current, "0.9.0");
        assert!(release.newer);
        assert!(compare("v0.10.0", url, "0.9.2").newer);
        assert!(!compare("v0.9.0", url, "0.9.0").newer);
        assert!(!compare("v0.8.5", url, "0.9.0").newer);
        assert!(compare("v1.0.1-rc.1", url, "1.0.0").newer);
        assert!(!compare("nightly", url, "1.0.0").newer);
    }

    const CHANGELOG: &str = "# Changelog

## 1.3.0 — 2026-12-08

- **Keys.** <kbd>Shift</kbd>+<kbd>F</kbd> starts one. See [Plugins](docs/K9S.md#plugins), [above](#120) and [GitHub](https://github.com).

## 1.2.1 — 2026-12-01

- A fix.

## 1.2.0

- Something new.

## 1.1.0 — 2026-11-01

- Older.
";

    #[test]
    fn reads_the_entries_after_the_running_version() {
        let changes = parse_changelog(CHANGELOG, "v1.3.0", "1.1.0");
        let versions: Vec<_> = changes.iter().map(|c| c.version.as_str()).collect();
        assert_eq!(versions, ["1.3.0", "1.2.1", "1.2.0"]);
        assert_eq!(changes[0].date.as_deref(), Some("2026-12-08"));
        assert_eq!(changes[2].date, None);
        assert_eq!(changes[1].notes, "- A fix.");
        assert_eq!(
            changes[0].notes,
            "- **Keys.** `Shift`+`F` starts one. See \
             [Plugins](https://github.com/snaketech-tu/kubri/blob/v1.3.0/docs/K9S.md#plugins), \
             [above](https://github.com/snaketech-tu/kubri/blob/v1.3.0/CHANGELOG.md#120) and \
             [GitHub](https://github.com)."
        );
    }

    #[test]
    fn leaves_out_entries_not_between_the_versions() {
        assert!(parse_changelog(CHANGELOG, "v1.3.0", "1.3.0").is_empty());
        let changes = parse_changelog(CHANGELOG, "v1.2.1", "1.2.0");
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].version, "1.2.1");
        assert!(parse_changelog("no headings", "v1.3.0", "1.0.0").is_empty());
        assert!(parse_changelog(CHANGELOG, "nightly", "1.0.0").is_empty());
    }
}
