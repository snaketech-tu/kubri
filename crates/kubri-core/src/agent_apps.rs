//! Setting up AI agents on this computer: finding Claude Code, Codex and the other apps, and
//! adding Kubri to their MCP configuration, or taking it out again.
//!
//! Kubri changes only its own entry, `kubri`, and leaves the rest of a file as it was: the
//! order of its keys, other servers, and in TOML its comments. Before writing, it keeps the old
//! file next to it as `<name>.kubri-backup`. Claude Code is changed through its own `claude mcp`
//! commands, since it keeps its settings in a file it rewrites itself.

use std::path::{Path, PathBuf};

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use serde_json::value::RawValue;

use crate::{Error, Kubri, Result};

/// The name Kubri's entry has in an app's configuration.
const ENTRY: &str = "kubri";

/// Why a Kubri shared by a team does not set up agents.
const NO_TEAMS: &str = "A Kubri shared by a team cannot set up AI agents: they would run on the server.";
/// Why a web server does not set up agents unless it runs on the user's own computer.
const NO_SERVER: &str = "AI agents would be set up on the server here. Start the server with KUBRI_LOCAL_TERMINAL=true to allow it.";

/// An app that can use Kubri as an MCP server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum AgentApp {
    ClaudeCode,
    Codex,
    GeminiCli,
    Antigravity,
    Cursor,
    ClaudeDesktop,
    VsCode,
}

impl AgentApp {
    pub const ALL: [AgentApp; 7] = [
        Self::ClaudeCode,
        Self::Codex,
        Self::GeminiCli,
        Self::Antigravity,
        Self::Cursor,
        Self::ClaudeDesktop,
        Self::VsCode,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
            Self::GeminiCli => "Gemini CLI",
            Self::Antigravity => "Antigravity",
            Self::Cursor => "Cursor",
            Self::ClaudeDesktop => "Claude Desktop",
            Self::VsCode => "VS Code",
        }
    }

    /// The command-line program that shows the app is installed, if it has one.
    fn program(self) -> Option<&'static str> {
        match self {
            Self::ClaudeCode => Some("claude"),
            Self::Codex => Some("codex"),
            Self::GeminiCli => Some("gemini"),
            Self::Antigravity => Some("antigravity"),
            Self::Cursor => Some("cursor"),
            Self::VsCode => Some("code"),
            Self::ClaudeDesktop => None,
        }
    }

    /// How the app keeps its MCP servers.
    fn format(self) -> Format {
        match self {
            Self::ClaudeCode => Format::ClaudeCli,
            Self::Codex => Format::Toml,
            Self::GeminiCli => Format::Json(JsonFormat::MCP_SERVERS.http_key("httpUrl")),
            Self::Antigravity => Format::Json(JsonFormat::MCP_SERVERS.http_key("serverUrl")),
            Self::Cursor => Format::Json(JsonFormat::MCP_SERVERS),
            Self::ClaudeDesktop => Format::Json(JsonFormat::MCP_SERVERS.stdio_only()),
            Self::VsCode => Format::Json(JsonFormat {
                servers: "servers",
                http_url: "url",
                typed: true,
                http: true,
            }),
        }
    }

    /// The file the app keeps its MCP servers in, under the home folder `home` and the
    /// system's config folder `config` (such as `~/.config` or `%APPDATA%`).
    fn file(self, home: &Path, config: Option<&Path>) -> Option<PathBuf> {
        Some(match self {
            Self::ClaudeCode => home.join(".claude.json"),
            Self::Codex => home.join(".codex").join("config.toml"),
            Self::GeminiCli => home.join(".gemini").join("settings.json"),
            Self::Antigravity => home.join(".gemini").join("config").join("mcp_config.json"),
            Self::Cursor => home.join(".cursor").join("mcp.json"),
            Self::ClaudeDesktop => config?.join("Claude").join("claude_desktop_config.json"),
            Self::VsCode => config?.join("Code").join("User").join("mcp.json"),
        })
    }

    /// Whether the folder of the app's file shows it is installed. Not for Claude Code, whose
    /// file is in the home folder, nor for the Gemini CLI, whose folder Antigravity makes too.
    fn has_own_folder(self) -> bool {
        !matches!(self, Self::ClaudeCode | Self::GeminiCli)
    }

    /// Whether only agents started by the app itself work, which then only read.
    fn stdio_only(self) -> bool {
        matches!(self.format(), Format::Json(JsonFormat { http: false, .. }))
    }
}

#[derive(Debug, Clone, Copy)]
enum Format {
    /// Through `claude mcp add` and `claude mcp remove`.
    ClaudeCli,
    /// `[mcp_servers.kubri]` in TOML, as Codex has it.
    Toml,
    Json(JsonFormat),
}

/// Where a JSON configuration keeps its servers, and how it names their fields.
#[derive(Debug, Clone, Copy)]
struct JsonFormat {
    /// The object with the servers, by name.
    servers: &'static str,
    /// The field with an HTTP server's address.
    http_url: &'static str,
    /// Each server says its `type`: `stdio` or `http`.
    typed: bool,
    /// The app reaches HTTP servers.
    http: bool,
}

impl JsonFormat {
    const MCP_SERVERS: Self = Self {
        servers: "mcpServers",
        http_url: "url",
        typed: false,
        http: true,
    };

    const fn http_key(self, http_url: &'static str) -> Self {
        Self { http_url, ..self }
    }

    const fn stdio_only(self) -> Self {
        Self { http: false, ..self }
    }
}

/// An app that can use Kubri, as the settings and the setup show it.
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AgentAppInfo {
    pub app: AgentApp,
    pub name: String,
    /// Where Kubri found the app: its program or its configuration.
    pub found: Option<String>,
    /// The file Kubri changes, or for Claude Code the file it reads.
    pub file: Option<String>,
    /// Kubri is set up in the app.
    pub set_up: bool,
    /// The named agent the app's entry acts as, when Kubri can tell.
    pub agent: Option<String>,
    /// The entry connects to the running Kubri, so the agent may change things; otherwise the
    /// app starts Kubri itself and it only reads.
    pub connects: bool,
    /// The app only starts servers itself, so it only reads.
    pub stdio_only: bool,
    /// Why Kubri cannot read the app's configuration, if it cannot.
    pub problem: Option<String>,
}

/// What Kubri's entry in an app should do: start Kubri as the named agent, or connect to the
/// running Kubri at `url` with the agent's token.
#[derive(Debug, Clone, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, optional_fields = nullable)]
pub struct AgentLink {
    /// The id of a named agent in the settings.
    pub agent: String,
    /// The MCP endpoint of this Kubri, such as `http://127.0.0.1:7879/mcp`, for an agent that
    /// may change things. Without it, the app starts Kubri itself and it only reads.
    pub url: Option<String>,
}

/// What setting up or removing Kubri in an app changes, shown before it does.
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AgentAppChange {
    pub app: AgentApp,
    /// The file that changes, if a file does.
    pub file: Option<String>,
    /// The command Kubri runs instead, for Claude Code.
    pub command: Option<Vec<String>>,
    /// Kubri's entry as it will be written, or empty when it is taken out.
    pub lines: Vec<String>,
    /// Where the old file is kept.
    pub backup: Option<String>,
}

/// The entry Kubri writes: what it runs or where it connects.
#[derive(Debug, Clone, PartialEq)]
enum Entry {
    Stdio { command: String, args: Vec<String> },
    Http { url: String, token: String },
}

impl Entry {
    /// The entry as a preview shows it, without the token.
    fn hidden(self) -> Self {
        match self {
            Self::Http { url, .. } => Self::Http {
                url,
                token: "•".repeat(8),
            },
            stdio @ Self::Stdio { .. } => stdio,
        }
    }
}

/// The folders the apps' files are in.
struct Places {
    home: PathBuf,
    config: Option<PathBuf>,
    /// Where the named agents' tokens are, to tell which agent an entry acts as.
    tokens: Option<PathBuf>,
}

impl Places {
    fn here() -> Result<Self> {
        let home = dirs::home_dir().ok_or_else(|| Error::Unsupported("there is no home folder".into()))?;
        Ok(Self {
            home,
            config: dirs::config_dir(),
            tokens: crate::config_dir().map(|d| d.join("mcp-tokens")),
        })
    }

    fn file(&self, app: AgentApp) -> Option<PathBuf> {
        app.file(&self.home, self.config.as_deref())
    }
}

impl Kubri {
    fn agent_apps_refusal(&self) -> Result<()> {
        self.ensure_local(NO_TEAMS)?;
        if !self.local_terminal.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(Error::Unsupported(NO_SERVER.into()));
        }
        Ok(())
    }

    /// The apps that can use Kubri, whether they are on this computer and whether Kubri is
    /// set up in them.
    pub async fn agent_apps(&self) -> Result<Vec<AgentAppInfo>> {
        self.agent_apps_refusal()?;
        tokio::task::spawn_blocking(|| {
            let places = Places::here()?;
            Ok(AgentApp::ALL.iter().map(|app| info(*app, &places)).collect())
        })
        .await
        .map_err(|e| Error::Unsupported(e.to_string()))?
    }

    /// What setting Kubri up in `app` as `link`, or taking it out without a link, would change.
    pub fn preview_agent_app(&self, app: AgentApp, link: Option<&AgentLink>) -> Result<AgentAppChange> {
        self.agent_apps_refusal()?;
        let places = Places::here()?;
        let entry = link.map(|link| self.entry(app, link)).transpose()?;
        Ok(change(app, &places, entry.map(Entry::hidden).as_ref()))
    }

    /// Sets Kubri up in `app` as `link`, replacing an entry it had there.
    pub async fn set_up_agent_app(&self, app: AgentApp, link: AgentLink) -> Result<AgentAppInfo> {
        self.agent_apps_refusal()?;
        let entry = self.entry(app, &link)?;
        let places = Places::here()?;
        write(app, &places, Some(&entry)).await?;
        Ok(info(app, &places))
    }

    /// Takes Kubri out of `app`.
    pub async fn remove_agent_app(&self, app: AgentApp) -> Result<AgentAppInfo> {
        self.agent_apps_refusal()?;
        let places = Places::here()?;
        write(app, &places, None).await?;
        Ok(info(app, &places))
    }

    /// The entry for `link`, checked: the agent must be in the settings, and an HTTP entry
    /// connects only to this computer, with the agent's own token.
    fn entry(&self, app: AgentApp, link: &AgentLink) -> Result<Entry> {
        if self.settings().agents.agent(&link.agent).is_none() {
            return Err(Error::Unsupported(format!(
                "there is no agent with the id `{}`; add it in Settings → AI agents first",
                link.agent
            )));
        }
        let Some(url) = &link.url else {
            return Ok(Entry::Stdio {
                command: crate::this_program().display().to_string(),
                args: vec!["--mcp".into(), "--agent".into(), link.agent.clone()],
            });
        };
        if app.stdio_only() {
            return Err(Error::Unsupported(format!(
                "{} only starts servers itself, so it can only read",
                app.name()
            )));
        }
        if !local_url(url) {
            return Err(Error::Unsupported(
                "an agent connects only to Kubri on this computer, such as http://127.0.0.1:7879/mcp".into(),
            ));
        }
        let token = Places::here()?
            .tokens
            .map(|dir| dir.join(&link.agent))
            .and_then(|path| std::fs::read_to_string(path).ok())
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty())
            .ok_or_else(|| {
                Error::Unsupported(
                    "this agent has no token yet; open its setup in Settings → AI agents".into(),
                )
            })?;
        Ok(Entry::Http {
            url: url.clone(),
            token,
        })
    }
}

/// Whether `url` is an MCP endpoint on this computer.
fn local_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or_default();
    let host = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => host.split(':').next().unwrap_or_default(),
    };
    matches!(host, "127.0.0.1" | "localhost" | "::1") && rest.ends_with("/mcp")
}

fn info(app: AgentApp, places: &Places) -> AgentAppInfo {
    let file = places.file(app);
    let folder = file.as_ref().filter(|f| f.exists()).cloned().or_else(|| {
        let dir = file.as_ref()?.parent()?;
        (app.has_own_folder() && dir.is_dir()).then(|| dir.to_path_buf())
    });
    let found = app
        .program()
        .and_then(crate::explain_cli::find_cli)
        .or(folder)
        .map(|p| p.display().to_string());
    let (entry, problem) = match file.as_ref().map(|f| read_entry(app, f)) {
        Some(Ok(entry)) => (entry, None),
        Some(Err(err)) => (None, Some(err.to_string())),
        None => (None, None),
    };
    AgentAppInfo {
        app,
        name: app.name().into(),
        found,
        file: file.map(|f| f.display().to_string()),
        set_up: entry.is_some(),
        connects: matches!(entry, Some(Entry::Http { .. })),
        agent: entry.and_then(|e| agent_of(&e, places.tokens.as_deref())),
        stdio_only: app.stdio_only(),
        problem,
    }
}

/// The named agent an entry acts as: the id after `--agent`, or whose token it sends.
fn agent_of(entry: &Entry, tokens: Option<&Path>) -> Option<String> {
    match entry {
        Entry::Stdio { args, .. } => {
            let at = args.iter().position(|a| a == "--agent")?;
            args.get(at + 1).cloned()
        }
        Entry::Http { token, .. } => std::fs::read_dir(tokens?).ok()?.flatten().find_map(|file| {
            let kept = std::fs::read_to_string(file.path()).ok()?;
            (kept.trim() == token).then(|| file.file_name().to_string_lossy().into_owned())
        }),
    }
}

/// Kubri's entry in the app's file, if it has one.
fn read_entry(app: AgentApp, file: &Path) -> Result<Option<Entry>> {
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
    };
    match app.format() {
        Format::Toml => toml::read(&text),
        Format::ClaudeCli => json::read(&text, JsonFormat::MCP_SERVERS),
        Format::Json(format) => json::read(&text, format),
    }
    .map_err(|err| unreadable(file, &err))
}

fn unreadable(file: &Path, err: &str) -> Error {
    Error::Unsupported(format!(
        "cannot read {}: {err}; Kubri changes only plain files, so add the lines by hand",
        file.display()
    ))
}

/// What writing `entry` (or taking Kubri out) changes in `app`.
fn change(app: AgentApp, places: &Places, entry: Option<&Entry>) -> AgentAppChange {
    let file = places.file(app);
    let lines = match (app.format(), entry) {
        (_, None) => Vec::new(),
        (Format::Toml, Some(entry)) => toml::lines(entry),
        (Format::ClaudeCli, Some(entry)) => json::lines(entry, JsonFormat::MCP_SERVERS),
        (Format::Json(format), Some(entry)) => json::lines(entry, format),
    };
    let command = matches!(app.format(), Format::ClaudeCli).then(|| claude_command(entry));
    AgentAppChange {
        app,
        backup: file
            .as_ref()
            .filter(|_| command.is_none())
            .filter(|f| f.exists())
            .map(|f| backup_path(f).display().to_string()),
        file: file
            .filter(|_| command.is_none())
            .map(|f| f.display().to_string()),
        command,
        lines,
    }
}

/// The `claude mcp` command that adds `entry` for the user, or removes Kubri without one.
fn claude_command(entry: Option<&Entry>) -> Vec<String> {
    let mut command: Vec<String> = ["claude", "mcp"].map(String::from).to_vec();
    match entry {
        None => command.extend(["remove", "--scope", "user", ENTRY].map(String::from)),
        Some(Entry::Stdio {
            command: program,
            args,
        }) => {
            command.extend(["add", "--scope", "user", ENTRY, "--"].map(String::from));
            command.push(program.clone());
            command.extend(args.iter().cloned());
        }
        Some(Entry::Http { url, token }) => {
            command.extend(["add", "--scope", "user", "--transport", "http", ENTRY].map(String::from));
            command.push(url.clone());
            command.push("--header".into());
            command.push(format!("Authorization: Bearer {token}"));
        }
    }
    command
}

fn backup_path(file: &Path) -> PathBuf {
    let mut name = file.file_name().unwrap_or_default().to_os_string();
    name.push(".kubri-backup");
    file.with_file_name(name)
}

/// Writes `entry` into the app's configuration, or takes Kubri out without one.
async fn write(app: AgentApp, places: &Places, entry: Option<&Entry>) -> Result<()> {
    let file = places.file(app).ok_or_else(|| {
        Error::Unsupported(format!(
            "Kubri does not know where {} keeps its settings",
            app.name()
        ))
    })?;
    let format = match app.format() {
        Format::ClaudeCli => return run_claude(entry).await,
        format => format,
    };
    let old = match std::fs::read_to_string(&file) {
        Ok(text) => Some(text),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => return Err(err.into()),
    };
    if old.is_none() && entry.is_none() {
        return Ok(());
    }
    let text = old.as_deref().unwrap_or_default();
    let new = match format {
        Format::Toml => toml::edit(text, entry),
        Format::Json(format) => json::edit(text, format, entry),
        Format::ClaudeCli => return Ok(()),
    }
    .map_err(|err| unreadable(&file, &err))?;
    if old.is_some() {
        // A copy keeps the file's permissions, since it may hold tokens.
        std::fs::copy(&file, backup_path(&file))?;
    }
    replace(&file, &new)
}

/// Writes `text` to `file` through a file beside it, so a crash leaves the old one whole.
fn replace(file: &Path, text: &str) -> Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut name = file.file_name().unwrap_or_default().to_os_string();
    name.push(".kubri-new");
    let new = file.with_file_name(name);
    let _ = std::fs::remove_file(&new);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    std::io::Write::write_all(&mut options.open(&new)?, text.as_bytes())?;
    // The file keeps the permissions it had; a new one is for the user alone, as it may hold a
    // token.
    if let Ok(old) = std::fs::metadata(file) {
        std::fs::set_permissions(&new, old.permissions())?;
    }
    std::fs::rename(&new, file)?;
    Ok(())
}

/// Runs `claude mcp`: removes Kubri's entry, then adds `entry` if there is one.
async fn run_claude(entry: Option<&Entry>) -> Result<()> {
    let program = crate::explain_cli::find_cli("claude").ok_or_else(|| {
        Error::Unsupported("Claude Code is not installed: Kubri found no `claude` program".into())
    })?;
    let run = |args: Vec<String>| {
        let program = program.clone();
        async move {
            let output = crate::explain_cli::quiet(&program)
                .args(&args[1..])
                .output()
                .await?;
            Ok::<_, Error>((
                output.status.success(),
                String::from_utf8_lossy(&output.stderr).trim().to_owned(),
            ))
        }
    };
    let (removed, why) = run(claude_command(None)).await?;
    let Some(entry) = entry else {
        if removed || why.contains("No MCP server") || why.contains("not found") {
            return Ok(());
        }
        return Err(Error::Unsupported(format!("claude mcp remove failed: {why}")));
    };
    let (added, why) = run(claude_command(Some(entry))).await?;
    if !added {
        return Err(Error::Unsupported(format!("claude mcp add failed: {why}")));
    }
    Ok(())
}

/// The servers of JSON configurations, keeping the order of keys and every other server as
/// it was written.
mod json {
    use super::*;

    /// A value to write: kept as it was read, or new.
    #[derive(Serialize)]
    #[serde(untagged)]
    enum Node {
        Raw(Box<RawValue>),
        Map(IndexMap<String, Node>),
        New(IndexMap<&'static str, Value>),
    }

    type RawMap = IndexMap<String, Box<RawValue>>;

    fn parse(text: &str) -> Result<RawMap, String> {
        if text.trim().is_empty() {
            return Ok(RawMap::new());
        }
        serde_json::from_str(text).map_err(|e| format!("not plain JSON ({e})"))
    }

    fn servers(top: &RawMap, format: JsonFormat) -> Result<RawMap, String> {
        match top.get(format.servers) {
            None => Ok(RawMap::new()),
            Some(raw) => {
                serde_json::from_str(raw.get()).map_err(|_| format!("`{}` is not an object", format.servers))
            }
        }
    }

    /// The entry's fields, in the order the apps' own documentation writes them.
    pub(super) fn value(entry: &Entry, format: JsonFormat) -> IndexMap<&'static str, Value> {
        let mut value = IndexMap::new();
        match entry {
            Entry::Stdio { command, args } => {
                if format.typed {
                    value.insert("type", "stdio".into());
                }
                value.insert("command", command.clone().into());
                value.insert("args", args.clone().into());
            }
            Entry::Http { url, token } => {
                if format.typed {
                    value.insert("type", "http".into());
                }
                value.insert(format.http_url, url.clone().into());
                value.insert(
                    "headers",
                    serde_json::json!({ "Authorization": format!("Bearer {token}") }),
                );
            }
        }
        value
    }

    pub(super) fn lines(entry: &Entry, format: JsonFormat) -> Vec<String> {
        let entry = IndexMap::from([(ENTRY, value(entry, format))]);
        let text = serde_json::to_string_pretty(&entry).unwrap_or_default();
        let lines: Vec<&str> = text.lines().collect();
        // Without the outer braces: the lines that go into the servers object.
        lines[1..lines.len().saturating_sub(1)]
            .iter()
            .map(|l| l.strip_prefix("  ").unwrap_or(l).to_owned())
            .collect()
    }

    pub(super) fn read(text: &str, format: JsonFormat) -> Result<Option<Entry>, String> {
        let servers = servers(&parse(text)?, format)?;
        let Some(raw) = servers.get(ENTRY) else {
            return Ok(None);
        };
        let value: Value = serde_json::from_str(raw.get()).map_err(|e| e.to_string())?;
        Ok(Some(entry(&value, format)))
    }

    fn entry(value: &Value, format: JsonFormat) -> Entry {
        let text = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        let url = value.get(format.http_url).or_else(|| value.get("url"));
        match url.and_then(Value::as_str) {
            Some(url) => Entry::Http {
                url: url.to_owned(),
                token: value
                    .pointer("/headers/Authorization")
                    .and_then(Value::as_str)
                    .and_then(|h| h.strip_prefix("Bearer "))
                    .unwrap_or_default()
                    .to_owned(),
            },
            None => Entry::Stdio {
                command: text("command"),
                args: value
                    .get("args")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
                    .unwrap_or_default(),
            },
        }
    }

    pub(super) fn edit(text: &str, format: JsonFormat, entry: Option<&Entry>) -> Result<String, String> {
        let top = parse(text)?;
        let mut servers: IndexMap<String, Node> = servers(&top, format)?
            .into_iter()
            .map(|(k, v)| (k, Node::Raw(v)))
            .collect();
        match entry {
            Some(entry) => {
                servers.insert(ENTRY.into(), Node::New(value(entry, format)));
            }
            None => {
                servers.shift_remove(ENTRY);
            }
        }
        let mut out: IndexMap<String, Node> = top.into_iter().map(|(k, v)| (k, Node::Raw(v))).collect();
        out.insert(format.servers.into(), Node::Map(servers));
        let mut text = serde_json::to_string_pretty(&out).map_err(|e| e.to_string())?;
        text.push('\n');
        Ok(text)
    }
}

/// Codex's `config.toml`, changed with its comments and layout kept.
mod toml {
    use super::*;
    use toml_edit::{Array, DocumentMut, InlineTable, Item, Table, value};

    fn parse(text: &str) -> Result<DocumentMut, String> {
        text.parse::<DocumentMut>()
            .map_err(|e| format!("not valid TOML ({})", e.message()))
    }

    fn table(entry: &Entry) -> Table {
        let mut table = Table::new();
        match entry {
            Entry::Stdio { command, args } => {
                table["command"] = value(command.as_str());
                table["args"] = value(args.iter().map(String::as_str).collect::<Array>());
            }
            Entry::Http { url, token } => {
                table["url"] = value(url.as_str());
                let mut headers = InlineTable::new();
                headers.insert("Authorization", format!("Bearer {token}").into());
                table["http_headers"] = value(headers);
            }
        }
        table
    }

    pub(super) fn lines(entry: &Entry) -> Vec<String> {
        edit("", Some(entry))
            .unwrap_or_default()
            .lines()
            .map(String::from)
            .collect()
    }

    pub(super) fn read(text: &str) -> Result<Option<Entry>, String> {
        let doc = parse(text)?;
        let Some(entry) = doc.get("mcp_servers").and_then(|s| s.get(ENTRY)) else {
            return Ok(None);
        };
        let text = |key: &str| {
            entry
                .get(key)
                .and_then(Item::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        Ok(Some(match entry.get("url").and_then(Item::as_str) {
            Some(url) => Entry::Http {
                url: url.to_owned(),
                token: entry
                    .get("http_headers")
                    .and_then(|h| h.get("Authorization"))
                    .and_then(Item::as_str)
                    .and_then(|h| h.strip_prefix("Bearer "))
                    .unwrap_or_default()
                    .to_owned(),
            },
            None => Entry::Stdio {
                command: text("command"),
                args: entry
                    .get("args")
                    .and_then(Item::as_array)
                    .map(|a| a.iter().filter_map(|v| v.as_str()).map(String::from).collect())
                    .unwrap_or_default(),
            },
        }))
    }

    pub(super) fn edit(text: &str, entry: Option<&Entry>) -> Result<String, String> {
        let mut doc = parse(text)?;
        if entry.is_none() && doc.get("mcp_servers").is_none() {
            return Ok(doc.to_string());
        }
        let servers = doc.entry("mcp_servers").or_insert_with(|| {
            let mut servers = Table::new();
            servers.set_implicit(true);
            Item::Table(servers)
        });
        let servers = servers
            .as_table_mut()
            .ok_or_else(|| "`mcp_servers` is not a table".to_owned())?;
        match entry {
            Some(entry) => servers[ENTRY] = Item::Table(table(entry)),
            None => {
                servers.remove(ENTRY);
            }
        }
        Ok(doc.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stdio() -> Entry {
        Entry::Stdio {
            command: "/usr/bin/kubri".into(),
            args: vec!["--mcp".into(), "--agent".into(), "codex".into()],
        }
    }

    fn http() -> Entry {
        Entry::Http {
            url: "http://127.0.0.1:7879/mcp".into(),
            token: "abc".into(),
        }
    }

    #[test]
    fn json_keeps_the_order_and_the_other_servers() {
        let old = r#"{
  "theme": "dark",
  "mcpServers": {
    "zeta": {
      "command": "z"
    },
    "alpha": { "url": "https://a.example/mcp" }
  },
  "after": [1, 2]
}
"#;
        let format = JsonFormat::MCP_SERVERS;
        let new = json::edit(old, format, Some(&stdio())).unwrap();
        assert!(new.find("\"theme\"").unwrap() < new.find("\"mcpServers\"").unwrap());
        assert!(new.find("\"mcpServers\"").unwrap() < new.find("\"after\"").unwrap());
        assert!(new.find("\"zeta\"").unwrap() < new.find("\"alpha\"").unwrap());
        assert!(
            new.contains(r#""alpha": { "url": "https://a.example/mcp" }"#),
            "{new}"
        );
        assert_eq!(json::read(&new, format).unwrap(), Some(stdio()));

        // Writing again replaces the entry; taking it out leaves the rest as it was.
        let again = json::edit(&new, format, Some(&http())).unwrap();
        assert_eq!(json::read(&again, format).unwrap(), Some(http()));
        assert_eq!(again.matches("\"kubri\"").count(), 1);
        let removed = json::edit(&again, format, None).unwrap();
        assert_eq!(json::read(&removed, format).unwrap(), None);
        assert!(removed.contains("\"zeta\"") && removed.contains("\"after\""));
    }

    #[test]
    fn json_writes_each_apps_field_names() {
        let gemini = AgentApp::GeminiCli.format();
        let Format::Json(gemini) = gemini else { panic!() };
        let new = json::edit("", gemini, Some(&http())).unwrap();
        let value: Value = serde_json::from_str(&new).unwrap();
        assert_eq!(
            value["mcpServers"]["kubri"]["httpUrl"],
            "http://127.0.0.1:7879/mcp"
        );
        assert_eq!(
            value["mcpServers"]["kubri"]["headers"]["Authorization"],
            "Bearer abc"
        );

        let Format::Json(vscode) = AgentApp::VsCode.format() else {
            panic!()
        };
        let new = json::edit("{}", vscode, Some(&stdio())).unwrap();
        let value: Value = serde_json::from_str(&new).unwrap();
        assert_eq!(value["servers"]["kubri"]["type"], "stdio");
        assert_eq!(value["servers"]["kubri"]["args"][2], "codex");

        let Format::Json(antigravity) = AgentApp::Antigravity.format() else {
            panic!()
        };
        let new = json::edit("", antigravity, Some(&http())).unwrap();
        assert_eq!(json::read(&new, antigravity).unwrap(), Some(http()));
        assert!(new.contains("serverUrl"));
        assert!(AgentApp::ClaudeDesktop.stdio_only());
    }

    #[test]
    fn json_with_comments_is_left_alone() {
        let commented = "{\n  // mine\n  \"servers\": {}\n}\n";
        let Format::Json(vscode) = AgentApp::VsCode.format() else {
            panic!()
        };
        assert!(json::edit(commented, vscode, Some(&stdio())).is_err());
        assert!(json::edit("{\"servers\": []}", vscode, Some(&stdio())).is_err());
    }

    #[test]
    fn toml_keeps_comments() {
        let old = "# my settings\nmodel = \"o\"\n\n[mcp_servers.other]\ncommand = \"x\" # keep\n";
        let new = toml::edit(old, Some(&stdio())).unwrap();
        assert!(new.starts_with("# my settings\nmodel = \"o\"\n"), "{new}");
        assert!(new.contains("command = \"x\" # keep"));
        assert!(new.contains("[mcp_servers.kubri]"), "{new}");
        assert_eq!(toml::read(&new).unwrap(), Some(stdio()));

        let http = toml::edit(&new, Some(&http())).unwrap();
        assert!(
            http.contains("http_headers = { Authorization = \"Bearer abc\" }"),
            "{http}"
        );
        assert_eq!(toml::read(&http).unwrap(), Some(self::http()));

        let removed = toml::edit(&http, None).unwrap();
        assert_eq!(toml::read(&removed).unwrap(), None);
        assert!(removed.contains("[mcp_servers.other]"));
        assert!(toml::edit("a = [", Some(&stdio())).is_err());
    }

    #[test]
    fn claude_code_is_changed_with_its_own_commands() {
        assert_eq!(
            claude_command(Some(&stdio())).join(" "),
            "claude mcp add --scope user kubri -- /usr/bin/kubri --mcp --agent codex"
        );
        assert_eq!(
            claude_command(Some(&http())),
            [
                "claude",
                "mcp",
                "add",
                "--scope",
                "user",
                "--transport",
                "http",
                "kubri",
                "http://127.0.0.1:7879/mcp",
                "--header",
                "Authorization: Bearer abc"
            ]
        );
        assert_eq!(
            claude_command(None).join(" "),
            "claude mcp remove --scope user kubri"
        );
    }

    #[test]
    fn connects_agents_only_to_this_computer() {
        assert!(local_url("http://127.0.0.1:7879/mcp"));
        assert!(local_url("http://localhost:7878/mcp"));
        assert!(local_url("http://[::1]:7879/mcp"));
        assert!(!local_url("https://127.0.0.1:7879/mcp"));
        assert!(!local_url("http://evil.example/mcp"));
        assert!(!local_url("http://127.0.0.1.evil.example:80/mcp"));
        assert!(!local_url("http://127.0.0.1:7879/other"));
    }

    #[test]
    fn writes_files_with_a_backup_and_tells_the_agent() {
        let dir = std::env::temp_dir().join(format!("kubri-agent-apps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let tokens = dir.join("tokens");
        std::fs::create_dir_all(&tokens).unwrap();
        std::fs::write(tokens.join("cursor-work"), "abc\n").unwrap();
        let places = Places {
            home: dir.join("home"),
            config: Some(dir.join("config")),
            tokens: Some(tokens),
        };
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        rt.block_on(write(AgentApp::Cursor, &places, Some(&http())))
            .unwrap();
        let file = dir.join("home/.cursor/mcp.json");
        assert!(file.exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(
                mode & 0o777,
                0o600,
                "a new file with a token is for the user alone"
            );
        }
        assert!(!backup_path(&file).exists(), "nothing to back up the first time");
        let shown = info(AgentApp::Cursor, &places);
        assert!(shown.set_up && shown.problem.is_none());
        assert_eq!(shown.agent.as_deref(), Some("cursor-work"));
        assert!(shown.connects);

        rt.block_on(write(AgentApp::Cursor, &places, None)).unwrap();
        assert!(backup_path(&file).exists());
        assert!(!info(AgentApp::Cursor, &places).set_up);

        let preview = change(AgentApp::Codex, &places, Some(&stdio()));
        assert_eq!(preview.lines[0], "[mcp_servers.kubri]");
        assert!(preview.backup.is_none() && preview.command.is_none());
        let hidden = change(AgentApp::Cursor, &places, Some(&http().hidden()));
        assert!(
            !hidden.lines.join("\n").contains("abc"),
            "a preview never shows the token"
        );
        let preview = change(AgentApp::ClaudeCode, &places, Some(&stdio()));
        assert!(preview.file.is_none() && preview.command.is_some());

        std::fs::create_dir_all(dir.join("config/Code/User")).unwrap();
        std::fs::write(dir.join("config/Code/User/mcp.json"), "{ // c\n}").unwrap();
        assert!(info(AgentApp::VsCode, &places).problem.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
