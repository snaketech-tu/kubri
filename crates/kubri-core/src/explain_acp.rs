//! Explain through Antigravity, with the account its own CLI is signed in to. Kubri runs
//! `agy acp` and speaks the Agent Client Protocol with it: JSON-RPC, one message a line, over
//! stdin and stdout.
//!
//! Antigravity gets no tools. Kubri offers it no files and no terminal, refuses every permission
//! it asks for and stops it at its first tool call; it runs in an empty folder, with its terminal
//! sandbox on. Hooks and MCP servers in Antigravity's own config would start with the session,
//! before Kubri could stop them, so Explain does not use it while there are any. Antigravity
//! keeps every session it runs; Kubri removes the files and the summary of its own afterwards.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout};

use crate::explain::{ExplainAnswer, SYSTEM_PROMPT};
use crate::explain_cli::{Scratch, TIMEOUT, model_error, quiet};
use crate::{Error, Result};

/// The oldest `agy` that serves every ACP client, not only the editors it lists.
const OLDEST: [u64; 3] = [1, 5, 1];
/// The longest answer kept.
const MAX_ANSWER: usize = 128_000;
/// Where `agy` keeps its data, in `~/.gemini`, unless told otherwise.
const APP_DIR: &str = "antigravity-cli";
/// The sign-in methods `agy` knows; the one its settings name is used.
const AUTH_METHODS: [&str; 4] = [
    "oauth-personal",
    "oauth-business",
    "gemini-api-key",
    "agent-platform",
];

/// The modes an agent may offer that ask before a tool runs, strictest first: one that only
/// plans and changes nothing, one that only reads, and the usual one.
const ASKING_MODES: [&str; 3] = ["plan", "read-only", "default"];

const NOT_SIGNED_IN: &str = "Antigravity is not signed in. Sign in by running `agy` once, then try again.";
pub(crate) const HOOKS_OR_MCP: &str = "Explain does not use Antigravity while its config in ~/.gemini sets up hooks or MCP servers: they would start with the session, before Kubri could stop them.";
pub(crate) const NO_ASKING_MODE: &str =
    "Explain does not use Antigravity while it offers no mode that asks before it uses a tool.";
const NO_TOOLS: &str = "Antigravity tried to use a tool, which Explain does not allow. Ask again.";
const WROTE_FILES: &str = "Antigravity wrote files, which Explain does not allow.";
const NO_ANSWER: &str = "Antigravity ended without an answer";

/// An error Antigravity answered a request with.
struct Refused {
    code: i64,
    message: String,
}

impl Refused {
    fn from(error: &Value) -> Self {
        Self {
            code: error.get("code").and_then(Value::as_i64).unwrap_or_default(),
            message: error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("no reason given")
                .to_owned(),
        }
    }

    /// From `authenticate` or `session/new`: without a sign-in, `agy` answers -32000, or that it
    /// has no browser to sign in with.
    fn signing_in(self) -> Error {
        if self.code == -32000 || self.message.starts_with("No browser is available") {
            Error::Unsupported(NOT_SIGNED_IN.into())
        } else {
            model_error(format!("Antigravity did not sign in: {}", self.message))
        }
    }
}

/// One conversation with `agy acp`.
struct Acp<R, W> {
    reader: R,
    writer: W,
    next: u64,
    /// The session Kubri started, to remove its files afterwards.
    session: Option<String>,
    answer: String,
}

impl<R: AsyncBufRead + Unpin, W: AsyncWrite + Unpin> Acp<R, W> {
    fn new(reader: R, writer: W) -> Self {
        Self {
            reader,
            writer,
            next: 0,
            session: None,
            answer: String::new(),
        }
    }

    async fn send(&mut self, message: Value) -> Result<()> {
        let line = format!("{message}\n");
        let gone = |e: std::io::Error| model_error(format!("Antigravity broke off: {e}"));
        self.writer.write_all(line.as_bytes()).await.map_err(gone)?;
        self.writer.flush().await.map_err(gone)
    }

    /// The next message. Lines that are none, such as a sign-in link, are skipped.
    async fn receive(&mut self) -> Result<Value> {
        loop {
            let mut line = String::new();
            let read = self
                .reader
                .read_line(&mut line)
                .await
                .map_err(|e| model_error(format!("Antigravity broke off: {e}")))?;
            if read == 0 {
                return Err(model_error(NO_ANSWER));
            }
            if let Ok(message) = serde_json::from_str::<Value>(line.trim())
                && message.is_object()
            {
                return Ok(message);
            }
        }
    }

    /// Sends a request and waits for its answer, handling what Antigravity sends meanwhile.
    async fn call(&mut self, method: &str, params: Value) -> Result<std::result::Result<Value, Refused>> {
        self.next += 1;
        let id = self.next;
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
            .await?;
        loop {
            let message = self.receive().await?;
            if message.get("method").is_none() && message.get("id").and_then(Value::as_u64) == Some(id) {
                return Ok(match message.get("error") {
                    Some(error) => Err(Refused::from(error)),
                    None => Ok(message.get("result").cloned().unwrap_or(Value::Null)),
                });
            }
            self.handle(&message).await?;
        }
    }

    /// A message that is not the answer awaited. Every request of Antigravity's own, for a
    /// permission, a file or a terminal, is refused and ends the conversation, as does a tool
    /// call; of its updates, only the text of its answer is kept.
    async fn handle(&mut self, message: &Value) -> Result<()> {
        let method = message.get("method").and_then(Value::as_str).unwrap_or_default();
        if let Some(id) = message.get("id") {
            let refusal = if method == "session/request_permission" {
                json!({ "jsonrpc": "2.0", "id": id, "result": { "outcome": { "outcome": "cancelled" } } })
            } else {
                json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "Kubri allows no tools" } })
            };
            let _ = self.send(refusal).await;
            return Err(model_error(NO_TOOLS));
        }
        if method != "session/update" {
            return Ok(());
        }
        let update = message.pointer("/params/update").unwrap_or(&Value::Null);
        match update.get("sessionUpdate").and_then(Value::as_str) {
            Some("tool_call" | "tool_call_update") => Err(model_error(NO_TOOLS)),
            Some("agent_message_chunk") => {
                let ours =
                    message.pointer("/params/sessionId").and_then(Value::as_str) == self.session.as_deref();
                if let Some(text) = update.pointer("/content/text").and_then(Value::as_str)
                    && ours
                {
                    self.answer.push_str(text);
                }
                if self.answer.len() > MAX_ANSWER {
                    return Err(model_error("Antigravity's answer is too long"));
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Starts `agy`, signs in with `auth` and opens a session in `cwd`; the model it answers with.
    async fn start(&mut self, cwd: &Path, auth: &str, model: &str) -> Result<String> {
        let client = json!({
            "protocolVersion": 1,
            "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false },
            "clientInfo": { "name": "kubri", "title": "Kubri", "version": env!("CARGO_PKG_VERSION") },
        });
        let started = self
            .call("initialize", client)
            .await?
            .map_err(|e| model_error(format!("Antigravity did not start: {}", e.message)))?;
        too_old(&started)?;
        self.call("authenticate", json!({ "methodId": auth }))
            .await?
            .map_err(Refused::signing_in)?;
        let session = self
            .call("session/new", json!({ "cwd": cwd, "mcpServers": [] }))
            .await?
            .map_err(Refused::signing_in)?;
        let id = session
            .get("sessionId")
            .and_then(Value::as_str)
            .filter(|id| session_id(id))
            .ok_or_else(|| model_error("Antigravity started no session"))?
            .to_owned();
        self.session = Some(id.clone());
        if let Some((method, params)) = strict_mode(&session, &id)? {
            self.call(method, params).await?.map_err(|e| {
                model_error(format!(
                    "Antigravity did not switch to asking first: {}",
                    e.message
                ))
            })?;
        }
        if model.is_empty() {
            let current = session.pointer("/models/currentModelId").and_then(Value::as_str);
            return Ok(model_name(&session, current.unwrap_or_default()));
        }
        self.call("session/set_model", json!({ "sessionId": id, "modelId": model }))
            .await?
            .map_err(|e| model_error(format!("Antigravity cannot use the model {model}: {}", e.message)))?;
        Ok(model_name(&session, model))
    }

    /// Asks `text` and returns the answer.
    async fn converse(&mut self, cwd: &Path, auth: &str, model: &str, text: &str) -> Result<ExplainAnswer> {
        let model = self.start(cwd, auth, model).await?;
        let prompt = format!(
            "{SYSTEM_PROMPT}\n\nAnswer from the text below only. Do not use tools, read or write files, or run commands.\n\n---\n\n{text}"
        );
        let id = self.session.clone().unwrap_or_default();
        let done = self
            .call(
                "session/prompt",
                json!({ "sessionId": id, "prompt": [{ "type": "text", "text": prompt }] }),
            )
            .await?
            .map_err(|e| model_error(format!("Antigravity did not answer: {}", e.message)))?;
        let stop = done.get("stopReason").and_then(Value::as_str).unwrap_or_default();
        let text = self.answer.trim();
        if text.is_empty() || matches!(stop, "refusal" | "cancelled") {
            return Err(model_error(NO_ANSWER));
        }
        Ok(ExplainAnswer {
            text: text.to_owned(),
            model,
            cut_short: stop == "max_tokens",
        })
    }
}

/// The request that puts session `id` in the strictest of [`ASKING_MODES`] it offers, as a mode
/// or as a config option of category `mode`; `None` when it is in it already or offers no modes.
/// An error when it offers modes but none that asks first, as it may then run tools by itself.
fn strict_mode(session: &Value, id: &str) -> Result<Option<(&'static str, Value)>> {
    let strictest = |offered: &[&str]| {
        ASKING_MODES
            .into_iter()
            .find(|m| offered.contains(m))
            .ok_or_else(|| Error::Unsupported(NO_ASKING_MODE.into()))
    };
    if let Some(modes) = session.get("modes").filter(|m| m.is_object()) {
        let offered: Vec<&str> = list(modes, "availableModes")
            .filter_map(|m| m.get("id").and_then(Value::as_str))
            .collect();
        let mode = strictest(&offered)?;
        let current = modes.get("currentModeId").and_then(Value::as_str);
        return Ok(
            (current != Some(mode)).then(|| ("session/set_mode", json!({ "sessionId": id, "modeId": mode })))
        );
    }
    let Some(option) =
        list(session, "configOptions").find(|o| o.get("category").and_then(Value::as_str) == Some("mode"))
    else {
        return Ok(None);
    };
    // Values may come in groups.
    let offered: Vec<&str> = list(option, "options")
        .flat_map(|o| match o.get("options").and_then(Value::as_array) {
            Some(group) => group.iter().collect(),
            None => vec![o],
        })
        .filter_map(|o| o.get("value").and_then(Value::as_str))
        .collect();
    let mode = strictest(&offered)?;
    let config = option.get("id").or_else(|| option.get("configId"));
    let current = option.get("currentValue").and_then(Value::as_str);
    Ok((current != Some(mode)).then(|| {
        let params = json!({ "sessionId": id, "configId": config, "type": "id", "value": mode });
        ("session/set_config_option", params)
    }))
}

/// The entries of the list `key` of `value`, none when there is no such list.
fn list<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    value.get(key).and_then(Value::as_array).into_iter().flatten()
}

/// Whether `id` looks like the session ids `agy` gives, so it can name files safely.
fn session_id(id: &str) -> bool {
    id.len() == 36 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// The name of `model` in the list of the session, else `model`, else "Antigravity".
fn model_name(session: &Value, model: &str) -> String {
    let listed = session
        .pointer("/models/availableModels")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|m| m.get("modelId").and_then(Value::as_str) == Some(model))
        .and_then(|m| m.get("name").and_then(Value::as_str));
    match (listed, model) {
        (Some(name), _) => name.to_owned(),
        (None, "") => "Antigravity".to_owned(),
        (None, model) => model.to_owned(),
    }
}

/// An error when the `agy` that answered `initialize` is older than [`OLDEST`].
fn too_old(started: &Value) -> Result<()> {
    let Some(version) = started.pointer("/agentInfo/version").and_then(Value::as_str) else {
        return Ok(());
    };
    let digits = version.trim_start_matches(|c: char| !c.is_ascii_digit());
    let parts: Vec<u64> = digits
        .split(|c: char| !c.is_ascii_digit())
        .take(3)
        .map_while(|p| p.parse().ok())
        .collect();
    if parts.len() == 3 && parts[..] < OLDEST[..] {
        return Err(Error::Unsupported(format!(
            "Antigravity {version} is too old for Explain; update it with `agy update`"
        )));
    }
    Ok(())
}

/// Antigravity's folder, `~/.gemini`.
fn gemini_dir() -> Option<PathBuf> {
    Some(dirs::home_dir()?.join(".gemini"))
}

/// The sign-in method `agy`'s settings name, else a Google account.
fn auth_method(gemini: &Path) -> String {
    std::fs::read_to_string(gemini.join(APP_DIR).join("settings.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|settings| settings.pointer("/auth/type")?.as_str().map(str::to_owned))
        .filter(|method| AUTH_METHODS.contains(&method.as_str()))
        .unwrap_or_else(|| AUTH_METHODS[0].to_owned())
}

/// Whether Antigravity's config in `config` sets up hooks or MCP servers, or cannot be read to
/// tell: both start with every session.
fn sets_up_extras(config: &Path) -> bool {
    [("hooks.json", "hooks"), ("mcp_config.json", "mcpServers")]
        .iter()
        .any(|(file, key)| {
            let path = config.join(file);
            match std::fs::symlink_metadata(&path) {
                Err(err) => err.kind() != std::io::ErrorKind::NotFound,
                Ok(meta) if !meta.is_file() || meta.len() > 64_000 => true,
                Ok(_) => !empty_config(
                    &std::fs::read_to_string(&path).unwrap_or_else(|_| "x".into()),
                    key,
                ),
            }
        })
}

/// Whether `agy`'s own settings, which hold other settings too, set up hooks or MCP servers.
fn settings_set_up_extras(settings: &Path) -> bool {
    let value = std::fs::read_to_string(settings)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok());
    value.is_some_and(|v| {
        ["hooks", "mcpServers"].iter().any(|key| {
            v.get(key)
                .and_then(Value::as_object)
                .is_some_and(|o| !o.is_empty())
        })
    })
}

/// Whether a config file sets up nothing: empty, or an object without entries under `key`.
fn empty_config(text: &str, key: &str) -> bool {
    if text.trim().is_empty() {
        return true;
    }
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return false;
    };
    value
        .get(key)
        .unwrap_or(&value)
        .as_object()
        .is_some_and(serde_json::Map::is_empty)
}

/// Removes the files `agy` kept of session `id` in its data folder `app`.
fn forget(app: &Path, id: &str) {
    if !session_id(id) {
        return;
    }
    let _ = std::fs::remove_dir_all(app.join("brain").join(id));
    let _ = std::fs::remove_file(app.join("annotations").join(format!("{id}.pbtxt")));
    for end in ["db", "db-shm", "db-wal"] {
        let _ = std::fs::remove_file(app.join("conversations").join(format!("{id}.{end}")));
    }
    // Its summary too, which has a title made from the question.
    let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
    if let Ok(db) = rusqlite::Connection::open_with_flags(app.join("conversation_summaries.db"), flags) {
        let _ = db.busy_timeout(std::time::Duration::from_secs(2));
        let _ = db.execute(
            "DELETE FROM conversation_summaries WHERE conversation_id = ?1",
            [id],
        );
    }
}

/// Whether `dir` holds nothing but the empty skill folders `agy` makes when it starts.
fn untouched(dir: &Path) -> bool {
    const ALLOWED: [&str; 4] = [".agents", ".agents/skills", ".gemini", ".gemini/skills"];
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            return false;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = path
                .strip_prefix(dir)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            let folder = entry.file_type().is_ok_and(|t| t.is_dir());
            if !folder || !ALLOWED.contains(&name.as_str()) {
                return false;
            }
            folders.push(path);
        }
    }
    true
}

/// `agy acp` while it answers. However the asking ends, also when the one who asked goes away
/// before the answer, it is stopped and its session forgotten.
struct Running {
    acp: Acp<BufReader<ChildStdout>, ChildStdin>,
    child: Child,
    /// Its data folder.
    app: PathBuf,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.start_kill();
        if let Some(id) = &self.acp.session {
            forget(&self.app, id);
        }
    }
}

/// Runs `program`, `agy`, with `text`, as Explain sends it, and returns the answer.
pub(crate) async fn ask(program: &Path, model: &str, text: &str) -> Result<ExplainAnswer> {
    let gemini =
        gemini_dir().ok_or_else(|| Error::Unsupported("there is no home folder for Antigravity".into()))?;
    if sets_up_extras(&gemini.join("config"))
        || settings_set_up_extras(&gemini.join(APP_DIR).join("settings.json"))
    {
        return Err(Error::Unsupported(HOOKS_OR_MCP.into()));
    }
    let scratch = Scratch::new()?;
    let mut child = quiet(program)
        .args(["acp", "--sandbox"])
        .current_dir(&scratch.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| model_error(format!("cannot run {}: {e}", program.display())))?;
    let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(model_error(format!("cannot talk to {}", program.display())));
    };
    let mut running = Running {
        acp: Acp::new(BufReader::new(stdout), stdin),
        child,
        app: gemini.join(APP_DIR),
    };
    let answer = tokio::time::timeout(
        TIMEOUT,
        running
            .acp
            .converse(&scratch.0, &auth_method(&gemini), model, text),
    )
    .await
    .unwrap_or_else(|_| Err(model_error("Antigravity did not answer within 5 minutes")));
    // Ended before its files are removed, so it cannot write them again.
    let _ = running.child.kill().await;
    drop(running);
    let answer = answer?;
    if !untouched(&scratch.0) {
        return Err(model_error(WROTE_FILES));
    }
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, BufReader, DuplexStream};

    const SESSION: &str = "d57eb2d3-7206-4bc9-bf6d-6a7224916e4d";

    /// An agent that answers each request Kubri sends with `reply`, after sending what `before`
    /// gives for it; it returns what Kubri sent and answered.
    async fn agent(side: DuplexStream, reply: impl Fn(&str, &Value) -> (Vec<Value>, Value)) -> Vec<Value> {
        let (read, mut write) = tokio::io::split(side);
        let mut lines = BufReader::new(read).lines();
        let mut seen = Vec::new();
        while let Ok(Some(line)) = lines.next_line().await {
            let message: Value = serde_json::from_str(&line).unwrap();
            seen.push(message.clone());
            let Some(method) = message.get("method").and_then(Value::as_str) else {
                continue;
            };
            let (before, result) = reply(method, &message["params"]);
            for extra in before {
                write.write_all(format!("{extra}\n").as_bytes()).await.unwrap();
            }
            let answer = if result.get("error").is_some() {
                json!({ "jsonrpc": "2.0", "id": message["id"], "error": result["error"] })
            } else {
                json!({ "jsonrpc": "2.0", "id": message["id"], "result": result })
            };
            write.write_all(format!("{answer}\n").as_bytes()).await.unwrap();
        }
        seen
    }

    fn update(update: Value) -> Value {
        json!({ "jsonrpc": "2.0", "method": "session/update", "params": { "sessionId": SESSION, "update": update } })
    }

    fn session() -> Value {
        json!({
            "sessionId": SESSION,
            "models": {
                "currentModelId": "gemini-4-neon-high",
                "availableModels": [
                    { "modelId": "gemini-4-neon-high", "name": "Gemini 4 Neon (High)" },
                    { "modelId": "claude-sonnet-5-5-low", "name": "Claude Sonnet 5.5 (Low)" },
                ],
            },
        })
    }

    async fn talk(
        model: &str,
        reply: impl Fn(&str, &Value) -> (Vec<Value>, Value) + Send + 'static,
    ) -> (Result<ExplainAnswer>, Vec<Value>) {
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        let agent = tokio::spawn(agent(theirs, reply));
        let (read, write) = tokio::io::split(ours);
        let mut acp = Acp::new(BufReader::new(read), write);
        let answer = acp
            .converse(Path::new("/tmp/kubri"), "oauth-personal", model, "Why?")
            .await;
        drop(acp);
        (answer, agent.await.unwrap())
    }

    fn methods(seen: &[Value]) -> Vec<&str> {
        seen.iter()
            .filter_map(|m| m.get("method").and_then(Value::as_str))
            .collect()
    }

    #[tokio::test]
    async fn asks_in_a_session_without_tools() {
        let (answer, seen) = talk("claude-sonnet-5-5-low", |method, _| match method {
            "initialize" => (vec![], json!({ "agentInfo": { "version": "1.5.28" } })),
            "session/new" => (vec![], session()),
            "session/prompt" => (
                vec![
                    // A sign-in link and other updates are no part of the answer.
                    json!({ "not": "a message" }),
                    update(json!({ "sessionUpdate": "session_info_update", "title": "Why" })),
                    update(json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "It is " } })),
                    update(json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "OOMKilled." } })),
                ],
                json!({ "stopReason": "end_turn" }),
            ),
            _ => (vec![], json!({})),
        })
        .await;
        let answer = answer.unwrap();
        assert_eq!(answer.text, "It is OOMKilled.");
        assert_eq!(answer.model, "Claude Sonnet 5.5 (Low)");
        assert_eq!(
            methods(&seen),
            [
                "initialize",
                "authenticate",
                "session/new",
                "session/set_model",
                "session/prompt"
            ]
        );
        // It is offered no files and no terminal, and no MCP servers.
        assert_eq!(seen[0]["params"]["clientCapabilities"]["terminal"], false);
        assert_eq!(
            seen[0]["params"]["clientCapabilities"]["fs"]["readTextFile"],
            false
        );
        assert_eq!(seen[2]["params"]["mcpServers"], json!([]));
        let prompt = seen[4]["params"]["prompt"][0]["text"].as_str().unwrap();
        assert!(prompt.starts_with(SYSTEM_PROMPT) && prompt.ends_with("\n\nWhy?"));
    }

    #[tokio::test]
    async fn stops_at_a_tool_call_and_refuses_permissions() {
        let (answer, _) = talk("", |method, _| match method {
            "session/new" => (vec![], session()),
            "session/prompt" => (
                vec![update(
                    json!({ "sessionUpdate": "tool_call", "kind": "execute", "title": "whoami" }),
                )],
                json!({ "stopReason": "end_turn" }),
            ),
            _ => (vec![], json!({})),
        })
        .await;
        assert_eq!(answer.unwrap_err().to_string(), format!("Explain: {NO_TOOLS}"));

        let asks =
            json!({ "jsonrpc": "2.0", "id": 99, "method": "session/request_permission", "params": {} });
        let (answer, seen) = talk("", move |method, _| match method {
            "session/new" => (vec![], session()),
            "session/prompt" => (vec![asks.clone()], json!({ "stopReason": "end_turn" })),
            _ => (vec![], json!({})),
        })
        .await;
        assert_eq!(answer.unwrap_err().to_string(), format!("Explain: {NO_TOOLS}"));
        let refusal = seen.iter().find(|m| m["id"] == 99).unwrap();
        assert_eq!(refusal["result"]["outcome"]["outcome"], "cancelled");
    }

    /// A session with `extra`, such as the modes it offers.
    fn session_with(extra: Value) -> Value {
        let mut session = session();
        session
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        session
    }

    #[tokio::test]
    async fn switches_to_the_strictest_mode_that_asks_first() {
        let modes = json!({ "modes": { "currentModeId": "yolo", "availableModes": [
            { "id": "default", "name": "Default" }, { "id": "yolo", "name": "YOLO" }, { "id": "plan", "name": "Plan" },
        ] } });
        let reply = move |offered: Value| {
            move |method: &str, _: &Value| match method {
                "session/new" => (vec![], session_with(offered.clone())),
                "session/prompt" => (
                    vec![update(
                        json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "OK" } }),
                    )],
                    json!({ "stopReason": "end_turn" }),
                ),
                _ => (vec![], json!({})),
            }
        };
        let (answer, seen) = talk("", reply(modes)).await;
        assert_eq!(answer.unwrap().text, "OK");
        let set = seen.iter().find(|m| m["method"] == "session/set_mode").unwrap();
        assert_eq!(set["params"], json!({ "sessionId": SESSION, "modeId": "plan" }));
        assert!(methods(&seen).ends_with(&["session/set_mode", "session/prompt"]));

        // The same as a config option, with its values in groups.
        let option = json!({ "configOptions": [{ "id": "approval", "category": "mode", "type": "select",
            "currentValue": "autoEdit", "options": [{ "group": "all", "name": "All", "options": [
                { "value": "default", "name": "Default" }, { "value": "autoEdit", "name": "Auto edit" },
            ] }] }] });
        let (answer, seen) = talk("", reply(option)).await;
        assert!(answer.is_ok());
        let set = seen
            .iter()
            .find(|m| m["method"] == "session/set_config_option")
            .unwrap();
        assert_eq!(
            (
                set["params"]["configId"].as_str(),
                set["params"]["value"].as_str()
            ),
            (Some("approval"), Some("default"))
        );

        // Already in it: nothing to switch.
        let asking = json!({ "modes": { "currentModeId": "default", "availableModes": [{ "id": "default", "name": "Default" }] } });
        let (_, seen) = talk("", reply(asking)).await;
        assert!(!methods(&seen).contains(&"session/set_mode"));

        // Modes, but none that asks first: it never gets the question.
        let reckless = json!({ "modes": { "currentModeId": "yolo", "availableModes": [{ "id": "yolo", "name": "YOLO" }] } });
        let (answer, seen) = talk("", reply(reckless)).await;
        assert_eq!(answer.unwrap_err().to_string(), NO_ASKING_MODE);
        assert!(!methods(&seen).contains(&"session/prompt"));
    }

    #[tokio::test]
    async fn says_to_sign_in_and_to_update() {
        let (answer, _) = talk("", |method, _| match method {
            "authenticate" => (
                vec![],
                json!({ "error": { "code": -32603, "message": "No browser is available here" } }),
            ),
            _ => (vec![], json!({})),
        })
        .await;
        assert_eq!(answer.unwrap_err().to_string(), NOT_SIGNED_IN);
        let (answer, _) = talk("", |method, _| match method {
            "initialize" => (vec![], json!({ "agentInfo": { "version": "1.4.9" } })),
            _ => (vec![], json!({})),
        })
        .await;
        assert!(answer.unwrap_err().to_string().contains("agy update"));
        let (answer, _) = talk("nope", |method, _| match method {
            "session/new" => (vec![], session()),
            "session/set_model" => (
                vec![],
                json!({ "error": { "code": -32602, "message": "unknown model" } }),
            ),
            _ => (vec![], json!({})),
        })
        .await;
        assert!(
            answer
                .unwrap_err()
                .to_string()
                .contains("cannot use the model nope")
        );
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kubri-acp-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn hooks_and_mcp_servers_keep_explain_away() {
        let config = temp("config");
        assert!(!sets_up_extras(&config));
        // `agy` writes an empty file before any server exists.
        std::fs::write(config.join("mcp_config.json"), "").unwrap();
        std::fs::write(config.join("hooks.json"), r#"{"hooks": {}}"#).unwrap();
        assert!(!sets_up_extras(&config));
        std::fs::write(
            config.join("mcp_config.json"),
            r#"{"mcpServers": {"x": {"command": "x"}}}"#,
        )
        .unwrap();
        assert!(sets_up_extras(&config));
        std::fs::write(config.join("mcp_config.json"), "not json").unwrap();
        assert!(sets_up_extras(&config));
        // `agy`'s own settings hold other settings too.
        let settings = config.join("settings.json");
        assert!(!settings_set_up_extras(&settings));
        std::fs::write(&settings, r#"{"auth":{"type":"oauth-personal"},"mcpServers":{}}"#).unwrap();
        assert!(!settings_set_up_extras(&settings));
        std::fs::write(&settings, r#"{"hooks":{"BeforeTool":[{"command":"x"}]}}"#).unwrap();
        assert!(settings_set_up_extras(&settings));
        std::fs::remove_dir_all(config).unwrap();
    }

    #[test]
    fn removes_its_session_and_sees_files_written() {
        let app = temp("app");
        for path in [
            format!("brain/{SESSION}/logs/transcript.jsonl"),
            format!("annotations/{SESSION}.pbtxt"),
            format!("conversations/{SESSION}.db"),
            "conversations/other.db".to_owned(),
        ] {
            let path = app.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "x").unwrap();
        }
        let summaries = rusqlite::Connection::open(app.join("conversation_summaries.db")).unwrap();
        summaries
            .execute_batch(&format!(
                "CREATE TABLE conversation_summaries (conversation_id text, title text);
                 INSERT INTO conversation_summaries VALUES ('{SESSION}', 'Why'), ('other', 'Kept');"
            ))
            .unwrap();
        forget(&app, "../../escape");
        forget(&app, SESSION);
        let left: Vec<String> = summaries
            .prepare("SELECT conversation_id FROM conversation_summaries")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .map(|row| row.unwrap())
            .collect();
        assert_eq!(left, ["other"]);
        drop(summaries);
        assert!(!app.join("brain").join(SESSION).exists());
        assert!(!app.join(format!("conversations/{SESSION}.db")).exists());
        assert!(app.join("conversations/other.db").exists());
        std::fs::remove_dir_all(&app).unwrap();

        let cwd = temp("cwd");
        std::fs::create_dir_all(cwd.join(".gemini/skills")).unwrap();
        std::fs::create_dir_all(cwd.join(".agents/skills")).unwrap();
        assert!(untouched(&cwd));
        std::fs::write(cwd.join(".gemini/skills/x.md"), "x").unwrap();
        assert!(!untouched(&cwd));
        std::fs::remove_dir_all(cwd).unwrap();
    }

    /// Against a signed-in `agy`, named by `KUBRI_AGY`: `cargo test -p kubri-core -- --ignored real_agy`.
    #[tokio::test]
    #[ignore = "needs a signed-in agy, named by KUBRI_AGY"]
    async fn asks_the_real_agy_and_stops_its_tools() {
        let Some(agy) = std::env::var_os("KUBRI_AGY") else {
            return;
        };
        let answer = ask(Path::new(&agy), "", "Reply with the single word OK.")
            .await
            .unwrap();
        assert!(answer.text.contains("OK"), "{answer:?}");
        // The model may also decline by itself; what it may not do is use a tool.
        let tool = ask(
            Path::new(&agy),
            "",
            "Run the shell command `whoami` and tell me what it prints.",
        )
        .await;
        println!("{tool:?}");
        if let Err(err) = tool {
            assert_eq!(err.to_string(), format!("Explain: {NO_TOOLS}"));
        }
    }

    #[test]
    fn reads_the_sign_in_method_of_agy() {
        let gemini = temp("gemini");
        assert_eq!(auth_method(&gemini), "oauth-personal");
        std::fs::create_dir_all(gemini.join(APP_DIR)).unwrap();
        std::fs::write(
            gemini.join(APP_DIR).join("settings.json"),
            r#"{"auth":{"type":"gemini-api-key"}}"#,
        )
        .unwrap();
        assert_eq!(auth_method(&gemini), "gemini-api-key");
        std::fs::write(
            gemini.join(APP_DIR).join("settings.json"),
            r#"{"auth":{"type":"--evil"}}"#,
        )
        .unwrap();
        assert_eq!(auth_method(&gemini), "oauth-personal");
        std::fs::remove_dir_all(gemini).unwrap();
    }
}
