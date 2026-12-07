//! Reads the k9s configuration: aliases, hotkeys, plugins, skins, jumps and the settings of
//! `config.yaml` Kubri follows, from the same files k9s uses, so a k9s setup works in Kubri as
//! it is.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use serde::de::{self, Deserializer};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Error, Kubri, Result};

/// Everything Kubri takes from the k9s configuration, for one context.
#[derive(Debug, Clone, Default, PartialEq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct K9sConfig {
    /// Where the files were looked for: the config directory, then the data directory.
    pub dirs: Vec<String>,
    /// The files that were read, and why one could not be.
    pub files: Vec<ConfigFile>,
    /// Sorted by name.
    pub aliases: Vec<Alias>,
    pub hotkeys: Vec<Hotkey>,
    pub plugins: Vec<Plugin>,
    /// Skins in the skins directories, by name.
    pub skins: Vec<String>,
    /// The skin k9s uses for the context: `K9S_SKIN`, the context's, or the default one.
    pub skin: Option<String>,
    /// `readOnly` in the context's `config.yaml`, or else the global one: nothing in the
    /// cluster may be changed. Also set when Kubri itself was started read-only.
    pub read_only: bool,
    /// `defaultView`: the command to open after connecting, such as `pods`.
    pub default_view: Option<String>,
    /// `thresholds`: the %CPU and %MEM levels that show as a warning and as critical.
    pub thresholds: Thresholds,
    /// `logger`: how logs start.
    pub logger: Logger,
    /// `K9S_DEFAULT_PF_ADDRESS`, or `portForwardAddress`: where port-forwards listen.
    pub port_forward_address: Option<String>,
    /// `jumps.yaml`: where Enter leads from a resource, instead of Kubri's own drill-down.
    pub jumps: Vec<Jump>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(default)]
#[ts(export)]
pub struct Thresholds {
    pub cpu: Threshold,
    pub memory: Threshold,
}

/// Percentages; k9s ignores values outside 1 to 100 and keeps its defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(default)]
#[ts(export)]
pub struct Threshold {
    pub warn: u32,
    pub critical: u32,
}

impl Default for Threshold {
    fn default() -> Self {
        Self {
            warn: 70,
            critical: 90,
        }
    }
}

impl Threshold {
    fn validated(self) -> Self {
        let valid = |v: u32| (1..=100).contains(&v);
        let defaults = Self::default();
        Self {
            warn: if valid(self.warn) {
                self.warn
            } else {
                defaults.warn
            },
            critical: if valid(self.critical) {
                self.critical
            } else {
                defaults.critical
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export, rename = "LoggerSettings")]
pub struct Logger {
    /// Lines to start with.
    pub tail: i64,
    /// How far back to start, in seconds; -1 for the tail only.
    pub since_seconds: i64,
    pub text_wrap: bool,
    pub show_time: bool,
    pub disable_autoscroll: bool,
}

impl Default for Logger {
    fn default() -> Self {
        Self {
            tail: 100,
            since_seconds: -1,
            text_wrap: false,
            show_time: false,
            disable_autoscroll: false,
        }
    }
}

impl Logger {
    /// The limits k9s applies.
    fn validated(self) -> Self {
        Self {
            tail: if self.tail <= 0 { 100 } else { self.tail.min(5000) },
            since_seconds: if self.since_seconds == 0 {
                -1
            } else {
                self.since_seconds
            },
            ..self
        }
    }
}

/// A rule of `jumps.yaml`. Selectors and the namespace may use Go template fields of the
/// source object, like `app={{.metadata.labels.app}}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Jump {
    /// The source resource, as `group/version/resource` or `v1/pods`.
    #[serde(skip_deserializing)]
    pub source: String,
    #[serde(rename = "targetGVR")]
    pub target: String,
    #[serde(default)]
    pub label_selector: String,
    #[serde(default)]
    pub field_selector: String,
    /// Empty for the source's namespace, `all`, a name, or a template.
    #[serde(default)]
    pub target_namespace: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ConfigFile {
    pub path: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Alias {
    pub name: String,
    /// What it stands for, such as `v1/pods` or `pod kube-system app=dns`.
    pub command: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Hotkey {
    #[serde(skip_deserializing)]
    pub name: String,
    #[serde(default)]
    pub short_cut: String,
    #[serde(default)]
    pub description: String,
    /// A command as typed after `:`, which may use the plugin variables.
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub keep_history: bool,
    /// Takes the key even where Kubri uses it.
    #[serde(default, rename = "override")]
    pub override_: bool,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "the fields of a plugin in k9s' own format"
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Plugin {
    #[serde(skip_deserializing)]
    pub name: String,
    #[serde(default)]
    pub short_cut: String,
    #[serde(default)]
    pub description: String,
    /// Resource names the plugin is offered for, or `all`.
    #[serde(default, deserialize_with = "strings")]
    pub scopes: Vec<String>,
    #[serde(default)]
    pub command: String,
    #[serde(default, deserialize_with = "strings")]
    pub args: Vec<String>,
    /// Runs without a terminal, and Kubri does not wait for it.
    #[serde(default)]
    pub background: bool,
    /// Shows the command and asks before running it.
    #[serde(default)]
    pub confirm: bool,
    #[serde(default)]
    pub dangerous: bool,
    #[serde(default, rename = "override")]
    pub override_: bool,
    /// Values asked for before the plugin runs, as `$INPUT_<NAME>`.
    #[serde(default)]
    pub inputs: Vec<PluginInput>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PluginInput {
    pub name: String,
    #[serde(default)]
    pub label: String,
    /// `string`, `number`, `bool` or `dropdown`.
    #[serde(default = "string_type", rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default, deserialize_with = "scalar")]
    pub default: String,
    #[serde(default, deserialize_with = "strings")]
    pub options: Vec<String>,
}

fn string_type() -> String {
    "string".into()
}

/// k9s allows at most five inputs per plugin.
pub(crate) const MAX_INPUTS: usize = 5;

/// A scalar as a string, like [`strings`] does for lists.
fn scalar<'de, D: Deserializer<'de>>(deserializer: D) -> std::result::Result<String, D::Error> {
    match Option::<Value>::deserialize(deserializer)? {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(s)) => Ok(s),
        Some(Value::Number(n)) => Ok(n.to_string()),
        Some(Value::Bool(b)) => Ok(b.to_string()),
        Some(other) => Err(de::Error::custom(format!("expected a string, got {other}"))),
    }
}

/// Scalars as strings: YAML has `- 8080` as a number, but it is an argument like any other.
fn strings<'de, D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Vec<String>, D::Error> {
    let values = Option::<Vec<Value>>::deserialize(deserializer)?.unwrap_or_default();
    values
        .into_iter()
        .map(|v| match v {
            Value::String(s) => Ok(s),
            Value::Number(n) => Ok(n.to_string()),
            Value::Bool(b) => Ok(b.to_string()),
            other => Err(de::Error::custom(format!("expected a string, got {other}"))),
        })
        .collect()
}

/// Where k9s keeps its files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Dirs {
    pub config: PathBuf,
    pub data: PathBuf,
}

impl Dirs {
    /// The directories k9s uses: `K9S_CONFIG_DIR` for both, or the XDG config and data
    /// directories (`~/.config/k9s` and `~/.local/share/k9s` on Linux, `~/Library/Application
    /// Support/k9s` on macOS, `%LOCALAPPDATA%\k9s` on Windows).
    pub fn from_env() -> Option<Self> {
        let var = |name: &str| {
            std::env::var_os(name)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        if let Some(dir) = var("K9S_CONFIG_DIR") {
            return Some(Self {
                config: dir.clone(),
                data: dir,
            });
        }
        let config = var("XDG_CONFIG_HOME")
            .or_else(dirs::config_local_dir)?
            .join("k9s");
        let data = var("XDG_DATA_HOME").or_else(dirs::data_local_dir)?.join("k9s");
        Some(Self { config, data })
    }

    /// Lowest priority first, so later entries override earlier ones.
    fn roots(&self) -> Vec<&Path> {
        if self.data == self.config {
            vec![&self.config]
        } else {
            vec![&self.data, &self.config]
        }
    }

    fn context_dir(&self, context: &ContextKey) -> Option<PathBuf> {
        let cluster = path_component(&context.cluster)?;
        let name = path_component(&context.context)?;
        Some(self.data.join("clusters").join(cluster).join(name))
    }
}

/// The context k9s keeps per-context files for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ContextKey {
    pub cluster: String,
    pub context: String,
}

/// A cluster or context name as k9s puts it in a path: each run of `:` and `/` becomes one
/// `-`. Names that would leave the directory are refused.
fn path_component(name: &str) -> Option<String> {
    let mut out = String::with_capacity(name.len());
    let mut in_run = false;
    for c in name.chars() {
        let separator = matches!(c, ':' | '/' | '\\');
        if !separator {
            out.push(c);
        } else if !in_run {
            out.push('-');
        }
        in_run = separator;
    }
    (!out.is_empty() && out != "." && out != "..").then_some(out)
}

/// Collects the files that were read and their errors.
#[derive(Default)]
struct Reader {
    files: Vec<ConfigFile>,
}

impl Reader {
    /// Parses a YAML file, or `None` if it does not exist or is broken (which is recorded).
    fn read<T: de::DeserializeOwned>(&mut self, path: &Path) -> Option<T> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return None,
            Err(err) => {
                self.note(path, Some(err.to_string()));
                return None;
            }
        };
        match parse(&text) {
            Ok(value) => {
                self.note(path, None);
                Some(value)
            }
            Err(err) => {
                self.note(path, Some(err));
                None
            }
        }
    }

    fn note(&mut self, path: &Path, error: Option<String>) {
        self.files.push(ConfigFile {
            path: path.display().to_string(),
            error,
        });
    }
}

fn parse<T: de::DeserializeOwned>(text: &str) -> std::result::Result<T, String> {
    if text.trim().is_empty() {
        // An empty file is a file with nothing in it, not an error.
        return serde_json::from_value(Value::Object(Default::default())).map_err(|e| e.to_string());
    }
    serde_saphyr::from_str(text).map_err(|e| e.to_string())
}

#[derive(Deserialize, Default)]
struct AliasFile {
    #[serde(default)]
    aliases: BTreeMap<String, String>,
}

#[derive(Deserialize, Default)]
struct HotkeyFile {
    #[serde(default, rename = "hotKeys")]
    hot_keys: BTreeMap<String, Hotkey>,
}

#[derive(Deserialize, Default)]
struct PluginFile {
    #[serde(default)]
    plugins: Option<BTreeMap<String, Plugin>>,
    /// Files in the plugins directory may also hold plugins at the top level.
    #[serde(flatten)]
    rest: BTreeMap<String, Value>,
}

impl PluginFile {
    fn into_plugins(self) -> std::result::Result<BTreeMap<String, Plugin>, String> {
        if let Some(plugins) = self.plugins {
            return Ok(plugins);
        }
        self.rest
            .into_iter()
            .map(|(name, value)| {
                serde_json::from_value(value)
                    .map(|p| (name.clone(), p))
                    .map_err(|e| format!("plugin {name}: {e}"))
            })
            .collect()
    }
}

#[derive(Deserialize, Default)]
struct RootConfig {
    #[serde(default)]
    k9s: RootK9s,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct RootK9s {
    #[serde(default)]
    ui: RootUi,
    #[serde(default)]
    read_only: bool,
    #[serde(default)]
    default_view: Option<String>,
    #[serde(default)]
    thresholds: Thresholds,
    #[serde(default)]
    logger: Logger,
    #[serde(default)]
    port_forward_address: Option<String>,
}

#[derive(Deserialize, Default)]
struct RootUi {
    #[serde(default)]
    skin: Option<String>,
}

#[derive(Deserialize, Default)]
struct ContextConfig {
    #[serde(default)]
    k9s: ContextK9s,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct ContextK9s {
    #[serde(default)]
    skin: Option<String>,
    /// Wins over the global setting when set.
    #[serde(default)]
    read_only: Option<bool>,
}

#[derive(Deserialize, Default)]
struct JumpFile {
    #[serde(default)]
    jumps: BTreeMap<String, Jump>,
}

/// What the environment adds to the files.
#[derive(Debug, Clone, Default)]
pub(crate) struct Env {
    /// `K9S_SKIN`.
    pub skin: Option<String>,
    /// `K9S_DEFAULT_PF_ADDRESS`.
    pub port_forward_address: Option<String>,
}

impl Env {
    pub fn read() -> Self {
        let var = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
        Self {
            skin: var("K9S_SKIN"),
            port_forward_address: var("K9S_DEFAULT_PF_ADDRESS"),
        }
    }
}

/// The aliases k9s puts in the `aliases.yaml` it creates.
const DEFAULT_ALIASES: [(&str, &str); 8] = [
    ("dp", "deployments"),
    ("sec", "v1/secrets"),
    ("jo", "jobs"),
    ("cr", "clusterroles"),
    ("crb", "clusterrolebindings"),
    ("ro", "roles"),
    ("rb", "rolebindings"),
    ("np", "networkpolicies"),
];

/// Reads the k9s configuration for `context`. Missing files are fine; broken ones are listed
/// with their error in [`K9sConfig::files`].
pub(crate) fn load(dirs: &Dirs, context: Option<&ContextKey>, env: &Env) -> K9sConfig {
    let mut reader = Reader::default();
    let roots = dirs.roots();
    let context_dir = context.and_then(|c| dirs.context_dir(c));
    // Global files first, the context's last, so it wins.
    let mut places: Vec<PathBuf> = roots.iter().map(|r| r.to_path_buf()).collect();
    places.extend(context_dir.clone());

    let mut aliases = BTreeMap::new();
    // Without an aliases file, k9s writes one with these, so they work in k9s from the start.
    if !roots.iter().any(|r| r.join("aliases.yaml").exists()) {
        aliases.extend(
            DEFAULT_ALIASES
                .iter()
                .map(|(a, c)| (a.to_string(), c.to_string())),
        );
    }
    let mut hotkeys = BTreeMap::new();
    let mut plugins = BTreeMap::new();
    for (i, place) in places.iter().enumerate() {
        if let Some(file) = reader.read::<AliasFile>(&place.join("aliases.yaml")) {
            aliases.extend(file.aliases);
        }
        if let Some(file) = reader.read::<HotkeyFile>(&place.join("hotkeys.yaml")) {
            hotkeys.extend(file.hot_keys);
        }
        let mut plugin_files = vec![place.join("plugins.yaml")];
        // The plugins directory holds one or more plugins per file; not per context.
        if i < roots.len() {
            plugin_files.extend(yaml_files(&place.join("plugins")));
        }
        for path in plugin_files {
            if let Some(file) = reader.read::<PluginFile>(&path) {
                match file.into_plugins() {
                    Ok(found) => plugins.extend(found),
                    Err(err) => {
                        if let Some(last) = reader.files.last_mut() {
                            last.error = Some(err);
                        }
                    }
                }
            }
        }
    }

    let global = reader
        .read::<RootConfig>(&dirs.config.join("config.yaml"))
        .unwrap_or_default()
        .k9s;
    let local = context_dir
        .as_ref()
        .and_then(|dir| reader.read::<ContextConfig>(&dir.join("config.yaml")))
        .unwrap_or_default()
        .k9s;
    let skin = [env.skin.clone(), local.skin, global.ui.skin]
        .into_iter()
        .flatten()
        .map(|s| s.trim().to_owned())
        .find(|s| !s.is_empty());
    let nonempty = |s: Option<String>| s.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());

    let jumps = reader
        .read::<JumpFile>(&dirs.config.join("jumps.yaml"))
        .unwrap_or_default()
        .jumps
        .into_iter()
        .map(|(source, jump)| Jump { source, ..jump })
        .collect();

    let mut skins: Vec<String> = roots
        .iter()
        .flat_map(|r| yaml_files(&r.join("skins")))
        .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .collect();
    skins.sort();
    skins.dedup();

    K9sConfig {
        dirs: roots.iter().rev().map(|r| r.display().to_string()).collect(),
        files: reader.files,
        aliases: aliases
            .into_iter()
            .map(|(name, command)| Alias { name, command })
            .collect(),
        hotkeys: hotkeys
            .into_iter()
            .map(|(name, hotkey)| Hotkey { name, ..hotkey })
            .collect(),
        plugins: plugins
            .into_iter()
            .map(|(name, mut plugin)| {
                plugin.inputs.truncate(MAX_INPUTS);
                Plugin { name, ..plugin }
            })
            .collect(),
        skins,
        skin,
        read_only: local.read_only.unwrap_or(global.read_only),
        default_view: nonempty(global.default_view),
        thresholds: Thresholds {
            cpu: global.thresholds.cpu.validated(),
            memory: global.thresholds.memory.validated(),
        },
        logger: global.logger.validated(),
        port_forward_address: nonempty(env.port_forward_address.clone())
            .or(nonempty(global.port_forward_address)),
        jumps,
    }
}

/// The `.yaml` and `.yml` files of a directory, by name.
fn yaml_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("yaml") || e.eq_ignore_ascii_case("yml"))
        })
        .collect();
    files.sort();
    files
}

/// A skin file as JSON, with YAML anchors resolved. The UI turns its colors into a theme.
pub(crate) fn skin(dirs: &Dirs, name: &str) -> Result<Value> {
    let valid = !name.is_empty()
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if !valid {
        return Err(Error::Unsupported(format!("`{name}` is not a skin name")));
    }
    let candidates = dirs
        .roots()
        .into_iter()
        .rev()
        .flat_map(|root| ["yaml", "yml"].map(|ext| root.join("skins").join(format!("{name}.{ext}"))));
    for path in candidates {
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                return parse::<Value>(&text)
                    .map_err(|e| Error::Unsupported(format!("cannot read {}: {e}", path.display())));
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => return Err(Error::Io(err)),
        }
    }
    Err(Error::NotFound(format!("skin {name}")))
}

impl Kubri {
    /// The k9s aliases, hotkeys, plugins, skins and settings, with those of the connected
    /// context. [`K9sConfig::read_only`] is also set when Kubri was started read-only.
    pub async fn k9s_config(&self) -> K9sConfig {
        let mut config = self.k9s_files().await;
        config.read_only |= self.read_only.load(Ordering::Relaxed);
        if self.act_as.is_some() {
            config.plugins.clear();
            return config;
        }
        // Views' actions run as plugins of their kind.
        if let Ok(session) = self.session().await {
            for view in self.views().await.views {
                let found = session
                    .resources
                    .iter()
                    .find(|r| view.is_for(&r.reference.group, &r.kind));
                if let Some(resource) = found {
                    config.plugins.extend(view.plugins(&resource.reference.plural));
                }
            }
        }
        config
    }

    /// The k9s configuration as the files have it.
    pub(crate) async fn k9s_files(&self) -> K9sConfig {
        let Some(dirs) = Dirs::from_env() else {
            return K9sConfig::default();
        };
        let context = self.context_info().await;
        let key = context.as_ref().map(|c| ContextKey {
            cluster: c.cluster.clone().unwrap_or_default(),
            context: c.name.clone(),
        });
        let env = Env::read();
        tokio::task::spawn_blocking(move || load(&dirs, key.as_ref(), &env))
            .await
            .unwrap_or_default()
    }

    /// A k9s skin by name, as JSON.
    pub async fn k9s_skin(&self, name: &str) -> Result<Value> {
        let dirs = Dirs::from_env().ok_or_else(|| Error::NotFound("the k9s config directory".into()))?;
        let name = name.to_owned();
        tokio::task::spawn_blocking(move || skin(&dirs, &name))
            .await
            .map_err(|e| Error::Unsupported(e.to_string()))?
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A fresh directory for one test.
    pub(crate) fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kubri-k9s-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    pub(crate) fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn uses_the_aliases_k9s_writes_without_an_aliases_file() {
        let root = scratch("default-aliases");
        let dirs = Dirs {
            config: root.join("config"),
            data: root.join("data"),
        };
        let command = |config: &K9sConfig, name: &str| {
            config
                .aliases
                .iter()
                .find(|a| a.name == name)
                .map(|a| a.command.clone())
        };
        let config = load(&dirs, None, &Env::default());
        assert_eq!(command(&config, "dp").as_deref(), Some("deployments"));
        assert_eq!(command(&config, "rb").as_deref(), Some("rolebindings"));

        // An aliases file of its own replaces them, as k9s then never writes its own.
        write(&dirs.config.join("aliases.yaml"), "aliases:\n  pp: v1/pods\n");
        let config = load(&dirs, None, &Env::default());
        assert_eq!(command(&config, "dp"), None);
        assert_eq!(command(&config, "pp").as_deref(), Some("v1/pods"));
    }

    #[test]
    fn reads_aliases_hotkeys_and_plugins_with_context_overrides() {
        let root = scratch("load");
        let dirs = Dirs {
            config: root.join("config"),
            data: root.join("data"),
        };
        write(
            &dirs.config.join("aliases.yaml"),
            "aliases:\n  pp: v1/pods\n  fred: pod fred app=blee\n",
        );
        write(
            &dirs.config.join("hotkeys.yaml"),
            "hotKeys:\n  shift-0:\n    shortCut: Shift-0\n    description: Viewing pods\n    command: pods\n",
        );
        write(
            &dirs.config.join("plugins.yaml"),
            r#"plugins:
  fred:
    shortCut: Ctrl-L
    description: Pod logs
    scopes: [pods]
    command: kubectl
    args: [logs, -f, $NAME, -n, $NAMESPACE, --context, $CONTEXT]
"#,
        );
        // A plugins directory file with plugins at the top level and a numeric argument.
        write(
            &dirs.data.join("plugins").join("forward.yml"),
            "pf:\n  shortCut: Shift-P\n  scopes: [svc]\n  command: kubectl\n  background: true\n  args: [port-forward, $NAME, 8080]\n",
        );
        write(
            &dirs.config.join("config.yaml"),
            "k9s:\n  ui:\n    skin: dracula\n",
        );
        write(&dirs.config.join("skins").join("dracula.yaml"), "k9s: {}\n");
        write(&dirs.data.join("skins").join("in-the-navy.yml"), "k9s: {}\n");
        let context_dir = dirs.data.join("clusters").join("prod-eu").join("arn-aws-prod");
        write(
            &context_dir.join("aliases.yaml"),
            "aliases:\n  pp: apps/v1/deployments\n",
        );
        write(&context_dir.join("config.yaml"), "k9s:\n  skin: in-the-navy\n");
        write(&context_dir.join("hotkeys.yaml"), "hotKeys: [broken\n");

        let context = ContextKey {
            cluster: "prod-eu".into(),
            context: "arn:aws:prod".into(),
        };
        let config = load(&dirs, Some(&context), &Env::default());
        assert_eq!(
            config.aliases,
            vec![
                Alias {
                    name: "fred".into(),
                    command: "pod fred app=blee".into()
                },
                Alias {
                    name: "pp".into(),
                    command: "apps/v1/deployments".into()
                },
            ]
        );
        assert_eq!(config.hotkeys.len(), 1);
        assert_eq!(config.hotkeys[0].name, "shift-0");
        assert_eq!(config.hotkeys[0].short_cut, "Shift-0");
        let names: Vec<&str> = config.plugins.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["fred", "pf"]);
        assert_eq!(config.plugins[0].args[2], "$NAME");
        assert_eq!(config.plugins[1].args[2], "8080");
        assert!(config.plugins[1].background);
        assert_eq!(config.skins, ["dracula", "in-the-navy"]);
        assert_eq!(config.skin.as_deref(), Some("in-the-navy"));
        let broken: Vec<&ConfigFile> = config.files.iter().filter(|f| f.error.is_some()).collect();
        assert_eq!(broken.len(), 1);
        assert!(broken[0].path.ends_with("hotkeys.yaml"), "{broken:?}");

        // Without the context, the global skin; K9S_SKIN beats both.
        assert_eq!(
            load(&dirs, None, &Env::default()).skin.as_deref(),
            Some("dracula")
        );
        assert_eq!(
            load(
                &dirs,
                Some(&context),
                &Env {
                    skin: Some("blue".into()),
                    ..Env::default()
                }
            )
            .skin
            .as_deref(),
            Some("blue")
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reads_settings_jumps_and_plugin_inputs() {
        let root = scratch("settings");
        let dirs = Dirs {
            config: root.join("config"),
            data: root.join("data"),
        };
        write(
            &dirs.config.join("config.yaml"),
            "k9s:
  readOnly: true
  defaultView: deploy
  portForwardAddress: 0.0.0.0
  thresholds:
    cpu: { critical: 95, warn: 80 }
    memory: { critical: 0, warn: 101 }
  logger:
    tail: 0
    sinceSeconds: 300
    textWrap: true
",
        );
        write(
            &dirs.config.join("jumps.yaml"),
            "jumps:
  example.com/v1/patches:
    targetGVR: batch/v1/jobs
    labelSelector: patch={{.metadata.name}}
    targetNamespace: all
",
        );
        write(
            &dirs.config.join("plugins.yaml"),
            "plugins:
  tail:
    shortCut: Shift-T
    scopes: [pods]
    command: kubectl
    inputs:
      - { name: lines, type: number, default: 50, required: true }
      - { name: level, type: dropdown, options: [info, debug] }
",
        );
        let context_dir = dirs.data.join("clusters").join("c").join("dev");
        write(&context_dir.join("config.yaml"), "k9s:\n  readOnly: false\n");
        let context = ContextKey {
            cluster: "c".into(),
            context: "dev".into(),
        };

        let config = load(&dirs, None, &Env::default());
        assert!(config.read_only);
        assert_eq!(config.default_view.as_deref(), Some("deploy"));
        assert_eq!(config.port_forward_address.as_deref(), Some("0.0.0.0"));
        assert_eq!(
            config.thresholds.cpu,
            Threshold {
                warn: 80,
                critical: 95
            }
        );
        // Out of range: k9s keeps its defaults.
        assert_eq!(config.thresholds.memory, Threshold::default());
        assert_eq!((config.logger.tail, config.logger.since_seconds), (100, 300));
        assert!(config.logger.text_wrap);
        assert_eq!(config.jumps.len(), 1);
        assert_eq!(config.jumps[0].source, "example.com/v1/patches");
        assert_eq!(config.jumps[0].target, "batch/v1/jobs");
        assert_eq!(config.jumps[0].target_namespace, "all");
        let inputs = &config.plugins[0].inputs;
        assert_eq!(
            (inputs[0].kind.as_str(), inputs[0].default.as_str()),
            ("number", "50")
        );
        assert_eq!(inputs[1].kind, "dropdown");
        assert_eq!(inputs[1].options, ["info", "debug"]);

        // The context's readOnly wins, and the environment's port-forward address.
        let env = Env {
            port_forward_address: Some("::".into()),
            ..Env::default()
        };
        let config = load(&dirs, Some(&context), &env);
        assert!(!config.read_only);
        assert_eq!(config.port_forward_address.as_deref(), Some("::"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn missing_directories_are_empty() {
        let root = scratch("empty");
        let dirs = Dirs {
            config: root.join("nothing"),
            data: root.join("nothing"),
        };
        let config = load(&dirs, None, &Env::default());
        assert_eq!(config.dirs.len(), 1);
        assert!(config.files.is_empty() && config.plugins.is_empty() && config.skin.is_none());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reads_skins_with_anchors() {
        let root = scratch("skin");
        let dirs = Dirs {
            config: root.clone(),
            data: root.clone(),
        };
        write(
            &root.join("skins").join("dracula.yaml"),
            "foreground: &fg \"#f8f8f2\"\nk9s:\n  body:\n    fgColor: *fg\n",
        );
        let skin = skin(&dirs, "dracula").unwrap();
        assert_eq!(skin["k9s"]["body"]["fgColor"], "#f8f8f2");
        assert!(matches!(
            super::skin(&dirs, "../secrets"),
            Err(Error::Unsupported(_))
        ));
        assert!(matches!(super::skin(&dirs, "nope"), Err(Error::NotFound(_))));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn context_names_become_safe_path_components() {
        assert_eq!(
            path_component("arn:aws:eks:eu-west-1:1234:cluster/prod").unwrap(),
            "arn-aws-eks-eu-west-1-1234-cluster-prod"
        );
        assert_eq!(
            path_component("gke_proj_zone_name").unwrap(),
            "gke_proj_zone_name"
        );
        assert_eq!(
            path_component("https://api.example:6443").unwrap(),
            "https-api.example-6443"
        );
        assert_eq!(path_component(".."), None);
        assert_eq!(path_component(""), None);
    }
}
