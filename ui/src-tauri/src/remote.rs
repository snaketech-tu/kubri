//! Remote access: the user's approved devices, such as a phone, use the Kubri in this window
//! through a provider such as Tailscale. The server for the devices and the provider's
//! publication live in kubri-server's `remote` module; here are the commands of the dialogs at
//! this computer. A device's Kubri shares this window's kubeconfig and settings.

use std::borrow::Cow;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use kubri_core::Kubri;
use kubri_remote::{Blocked, Exposure, ProviderKind};
use kubri_server::api::Keys;
use kubri_server::audit::{AuditLog, Entry};
use kubri_server::caller::Caller;
use kubri_server::remote::{
    Access, AccessState, Approval, Asset, Assets, DirAssets, Options, PairingOffer, Readiness, Remote, mime,
};
use tauri::{AssetResolver, State, Wry};

type CommandResult<T> = Result<T, String>;

/// Remote access of this window.
pub struct RemoteAccess {
    access: Arc<Access>,
    audit: Arc<AuditLog>,
}

impl RemoteAccess {
    /// Remote access to `kubri`, serving the UI from `assets`. Nothing listens or is published
    /// until the user starts it.
    pub fn new(kubri: Arc<Kubri>, assets: Arc<dyn Assets>) -> Arc<Self> {
        let audit = Arc::new(audit_log());
        let remote = Remote::new(Options {
            base: kubri,
            audit: Arc::clone(&audit),
            assets,
            // The keychain may take a moment; other requests go on meanwhile.
            keys: Keys(Arc::new(|provider| {
                tokio::task::block_in_place(|| crate::explain::stored_key(provider))
            })),
            store: Remote::default_store(),
        });
        let access = Access::new(remote, Access::installed());
        tauri::async_runtime::spawn(Arc::clone(&access).watch());
        Arc::new(Self { access, audit })
    }

    /// Takes the address down, as when Kubri quits.
    pub fn stop(&self) {
        tauri::async_runtime::block_on(self.access.stop());
    }
}

/// What devices did, in `remote-activity.log` in Kubri's config folder, which only the user
/// reads; only in memory when there is no such folder.
fn audit_log() -> AuditLog {
    let file = kubri_core::config_dir().and_then(|dir| {
        std::fs::create_dir_all(&dir).ok()?;
        dir.join("remote-activity.log").to_str().map(str::to_owned)
    });
    AuditLog::open(file.as_deref(), Vec::new()).unwrap_or_else(|err| {
        tracing::warn!("{err}; devices' activity is kept only while Kubri runs");
        AuditLog::in_memory()
    })
}

/// The UI's files built into the app. Only files that are there: Tauri's own lookup falls back
/// to `index.html`, and in development reads paths as they come.
struct BuiltIn {
    resolver: AssetResolver<Wry>,
    files: HashSet<String>,
}

impl Assets for BuiltIn {
    fn get(&self, path: &str) -> Option<Asset> {
        if !self.files.contains(path) {
            return None;
        }
        let asset = self.resolver.get(path.to_owned())?;
        Some(Asset {
            bytes: Cow::Owned(asset.bytes),
            mime: mime(Path::new(path)).to_owned(),
        })
    }
}

/// The UI's files: built into the app, or in `ui/build` while developing, when the app has none
/// built in.
pub fn assets(resolver: AssetResolver<Wry>) -> Arc<dyn Assets> {
    let files: HashSet<String> = resolver
        .iter()
        .map(|(key, _)| key.trim_start_matches('/').to_owned())
        .collect();
    if files.is_empty() {
        let build = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("build");
        return Arc::new(DirAssets(build));
    }
    Arc::new(BuiltIn { resolver, files })
}

#[tauri::command]
pub fn remote_state(remote: State<'_, Arc<RemoteAccess>>) -> AccessState {
    remote.access.state()
}

#[tauri::command]
pub async fn remote_check(
    remote: State<'_, Arc<RemoteAccess>>,
    provider: ProviderKind,
    exposure: Exposure,
) -> CommandResult<Readiness> {
    Ok(remote.access.check(provider, exposure).await)
}

/// Publishes Kubri; what keeps it from being published, or nothing.
#[tauri::command]
pub async fn remote_start(
    remote: State<'_, Arc<RemoteAccess>>,
    provider: ProviderKind,
    exposure: Exposure,
) -> CommandResult<Option<Blocked>> {
    Ok(remote.access.start(provider, exposure).await.err())
}

#[tauri::command]
pub async fn remote_stop(remote: State<'_, Arc<RemoteAccess>>) -> CommandResult<()> {
    remote.access.stop().await;
    Ok(())
}

#[tauri::command]
pub fn remote_offer(remote: State<'_, Arc<RemoteAccess>>) -> CommandResult<PairingOffer> {
    remote.access.remote().offer_pairing()
}

/// The user's answer to a device that asks to be added: what it may do, or nothing to turn
/// it away.
#[tauri::command]
pub fn remote_answer(
    remote: State<'_, Arc<RemoteAccess>>,
    id: String,
    approval: Option<Approval>,
) -> CommandResult<()> {
    remote.access.remote().answer_pairing(&id, approval)
}

#[tauri::command]
pub fn remote_remove(remote: State<'_, Arc<RemoteAccess>>, id: String) -> CommandResult<()> {
    remote.access.remote().remove_device(&id)
}

#[tauri::command]
pub fn remote_extend(remote: State<'_, Arc<RemoteAccess>>, id: String) -> CommandResult<()> {
    remote.access.remote().extend_device(&id)
}

/// What devices did since Kubri started, newest first.
#[tauri::command]
pub fn remote_activity(remote: State<'_, Arc<RemoteAccess>>) -> Vec<Entry> {
    remote.audit.visible_to(&Caller::default())
}
