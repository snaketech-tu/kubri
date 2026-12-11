//! Whether a newer Kubri is out, from the latest release on GitHub (or, on the beta channel, the
//! newest beta), and what changed since the version running, from the changelog of that release.

use crate::Locked;
use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use semver::Version;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::{Error, Result};

const REPO: &str = "snaketech-tu/kubri";
const LATEST: &str = "https://api.github.com/repos/snaketech-tu/kubri/releases/latest";
/// The newest releases, betas included; a beta is a pre-release, which `LATEST` leaves out.
const RELEASES: &str = "https://api.github.com/repos/snaketech-tu/kubri/releases?per_page=30";
/// GitHub is asked at most this often; the answer in between is the last one.
const KEEP: Duration = Duration::from_secs(6 * 60 * 60);

/// The version running, like `1.16.0` or `1.16.0-beta.2`. A beta is built with `KUBRI_VERSION`
/// set to its version; other builds have the version in `Cargo.toml`.
pub const VERSION: &str = match option_env!("KUBRI_VERSION") {
    Some(version) if !version.is_empty() => version,
    _ => env!("CARGO_PKG_VERSION"),
};

/// Which releases Kubri offers: only releases, or also the betas that come before them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Channel {
    #[default]
    Stable,
    Beta,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LatestRelease {
    /// Like `1.0.0`, or `1.1.0-beta.1` for a beta.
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

impl LatestRelease {
    /// Where `file`, like `latest.json`, of this release is downloaded from.
    pub fn download(&self, file: &str) -> String {
        format!(
            "https://github.com/{REPO}/releases/download/v{}/{file}",
            self.version
        )
    }
}

#[derive(Deserialize)]
struct GitHubRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
}

static CLIENT: LazyLock<std::result::Result<reqwest::Client, String>> = LazyLock::new(|| {
    crate::tls::install_provider();
    reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        // GitHub refuses requests without one.
        .user_agent(format!("kubri/{VERSION}"))
        .build()
        .map_err(|e| e.to_string())
});

static LAST: Mutex<BTreeMap<Channel, (Instant, LatestRelease)>> = Mutex::new(BTreeMap::new());

/// The latest release of Kubri on `channel`, and whether it is newer than this one. Only this
/// asks GitHub, and only when the app asks, which it does once a start unless turned off in the
/// settings. The beta channel offers the newest beta or release, whichever is newer.
pub async fn latest_release(channel: Channel) -> Result<LatestRelease> {
    if let Some((at, release)) = LAST.locked().get(&channel).cloned()
        && at.elapsed() < KEEP
    {
        return Ok(release);
    }
    let client = CLIENT.as_ref().map_err(|e| Error::Unsupported(e.clone()))?;
    let found = match channel {
        Channel::Stable => ask(client, LATEST).await?,
        Channel::Beta => newest(ask(client, RELEASES).await?)
            .ok_or_else(|| Error::Unsupported("GitHub lists no release of Kubri".into()))?,
    };
    let mut release = compare(&found.tag_name, &found.html_url, VERSION);
    if release.newer {
        release.changes = changes_since(client, &found.tag_name, &release.current).await;
    }
    LAST.locked().insert(channel, (Instant::now(), release.clone()));
    Ok(release)
}

async fn ask<T: DeserializeOwned>(client: &reqwest::Client, url: &str) -> Result<T> {
    let fail =
        |e: reqwest::Error| Error::Unsupported(format!("Could not ask GitHub for the latest release: {e}"));
    client
        .get(url)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(fail)?
        .json()
        .await
        .map_err(fail)
}

/// The published release with the highest version, a beta or not.
fn newest(releases: Vec<GitHubRelease>) -> Option<GitHubRelease> {
    releases
        .into_iter()
        .filter(|r| !r.draft)
        .filter_map(|r| Some((parse(&r.tag_name)?, r)))
        .max_by(|(a, _), (b, _)| a.cmp(b))
        .map(|(_, r)| r)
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
/// versions after `current` up to the release `tag`, newest first as in the file. A beta's tag,
/// like `v1.3.0-beta.2`, reaches up to the entry of its release, `1.3.0`.
fn parse_changelog(text: &str, tag: &str, current: &str) -> Vec<ReleaseChanges> {
    let (Some(latest), Some(running)) = (parse(tag), parse(current)) else {
        return Vec::new();
    };
    let latest = Version::new(latest.major, latest.minor, latest.patch);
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

/// A version like `1.2.3` or a tag like `v1.3.0-beta.2`. A beta comes before its release and
/// after the betas with lower numbers.
fn parse(version: &str) -> Option<Version> {
    Version::parse(version.trim_start_matches('v')).ok()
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

    #[test]
    fn a_beta_comes_between_the_release_before_and_its_own() {
        let url = "https://github.com/snaketech-tu/kubri/releases/tag/v1.16.0-beta.1";
        assert!(compare("v1.16.0-beta.1", url, "1.15.0").newer);
        assert!(compare("v1.16.0-beta.10", url, "1.16.0-beta.9").newer);
        assert!(compare("v1.16.0", url, "1.16.0-beta.2").newer);
        assert!(!compare("v1.16.0-beta.2", url, "1.16.0").newer);
        assert!(!compare("v1.15.0", url, "1.16.0-beta.1").newer);
    }

    #[test]
    fn the_beta_channel_offers_the_newest_beta_or_release() {
        let release = |tag: &str, draft| GitHubRelease {
            tag_name: tag.into(),
            html_url: String::new(),
            draft,
        };
        let tags = |list| newest(list).map(|r| r.tag_name);
        let list = vec![
            release("v1.15.0", false),
            release("v1.16.0-beta.2", false),
            release("v1.16.0-beta.3", true),
        ];
        assert_eq!(tags(list).as_deref(), Some("v1.16.0-beta.2"));
        let list = vec![
            release("v1.16.0-beta.2", false),
            release("v1.16.0", false),
            release("nightly", false),
        ];
        assert_eq!(tags(list).as_deref(), Some("v1.16.0"));
        assert_eq!(tags(Vec::new()), None);
    }

    #[test]
    fn downloads_come_from_the_release_found() {
        let release = compare("v1.16.0-beta.1", "", "1.15.0");
        assert_eq!(
            release.download("latest.json"),
            "https://github.com/snaketech-tu/kubri/releases/download/v1.16.0-beta.1/latest.json"
        );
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

    #[test]
    fn a_beta_shows_the_entry_of_its_release() {
        let versions = |tag, current| {
            parse_changelog(CHANGELOG, tag, current)
                .into_iter()
                .map(|c| c.version)
                .collect::<Vec<_>>()
        };
        assert_eq!(versions("v1.3.0-beta.1", "1.2.1"), ["1.3.0"]);
        assert_eq!(versions("v1.3.0-beta.2", "1.3.0-beta.1"), ["1.3.0"]);
        assert_eq!(versions("v1.3.0", "1.3.0-beta.2"), ["1.3.0"]);
        assert!(versions("v1.3.0", "1.3.0").is_empty());
    }
}
