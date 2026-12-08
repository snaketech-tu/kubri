//! The devices the user approved, with their passkeys, kept in a file in Kubri's config folder
//! that only the user can read. Nothing in it is secret on its own: a passkey's public key lets
//! nobody sign in, but the file says which devices may.

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kubri_core::{Device, DeviceRights};
use serde::{Deserialize, Serialize};

/// How long an approval holds. After that the device has to be approved again at this computer.
pub(crate) const APPROVED_FOR: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// A device as the user sees it at this computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RemoteDevice {
    pub id: String,
    pub name: String,
    pub rights: DeviceRights,
    /// When the user approved it, in Unix milliseconds.
    pub approved_at: u64,
    /// When the approval ends, in Unix milliseconds.
    pub expires_at: u64,
    /// When it last signed in or confirmed something, in Unix milliseconds.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_seen: Option<u64>,
    /// Whether it is signed in now.
    pub online: bool,
}

/// A device's passkey: its ID and public key, as the browser made them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Passkey {
    #[serde(with = "base64url")]
    pub id: Vec<u8>,
    /// The COSE key.
    #[serde(with = "base64url")]
    pub key: Vec<u8>,
    pub sign_count: u32,
}

/// An approved device, as kept in the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Stored {
    /// Random, and the passkey's user handle, so a passkey names the device it was made for.
    pub id: String,
    pub device: Device,
    pub passkey: Passkey,
    pub approved_at: u64,
    pub expires_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_seen: Option<u64>,
}

impl Stored {
    pub fn expired(&self, now: u64) -> bool {
        self.expires_at <= now
    }

    pub fn view(&self, online: bool) -> RemoteDevice {
        RemoteDevice {
            id: self.id.clone(),
            name: self.device.name.clone(),
            rights: self.device.rights.clone(),
            approved_at: self.approved_at,
            expires_at: self.expires_at,
            last_seen: self.last_seen,
            online,
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
struct File {
    devices: Vec<Stored>,
}

/// The approved devices, written to `path` after every change.
pub(crate) struct Devices {
    path: Option<PathBuf>,
    list: Vec<Stored>,
}

impl Devices {
    /// Reads `path`. A missing file holds no devices; one that cannot be read is left as it is
    /// until a device is approved again, so nothing is lost by a version that reads it wrong.
    pub fn load(path: Option<PathBuf>) -> Self {
        let list = match path.as_deref().map(std::fs::read_to_string) {
            None => Vec::new(),
            Some(Err(err)) if err.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Some(Err(err)) => {
                tracing::warn!("cannot read the approved devices: {err}");
                Vec::new()
            }
            Some(Ok(text)) => match serde_json::from_str::<File>(&text) {
                Ok(file) => file.devices,
                Err(err) => {
                    tracing::warn!("cannot read the approved devices: {err}");
                    Vec::new()
                }
            },
        };
        Self { path, list }
    }

    pub fn list(&self) -> &[Stored] {
        &self.list
    }

    pub fn get(&self, id: &str) -> Option<&Stored> {
        self.list.iter().find(|d| d.id == id)
    }

    pub fn by_passkey(&self, passkey: &[u8]) -> Option<&Stored> {
        self.list.iter().find(|d| d.passkey.id == passkey)
    }

    pub fn add(&mut self, device: Stored) {
        self.list
            .retain(|d| d.id != device.id && d.passkey.id != device.passkey.id);
        self.list.push(device);
        self.save();
    }

    pub fn remove(&mut self, id: &str) -> Option<Stored> {
        let at = self.list.iter().position(|d| d.id == id)?;
        let removed = self.list.remove(at);
        self.save();
        Some(removed)
    }

    /// Changes the device `id` with `change`, when there is one.
    pub fn update(&mut self, id: &str, change: impl FnOnce(&mut Stored)) -> bool {
        let Some(device) = self.list.iter_mut().find(|d| d.id == id) else {
            return false;
        };
        change(device);
        self.save();
        true
    }

    /// Writes the file whole, through a file next to it, so a crash leaves the old or the new.
    fn save(&self) {
        let Some(path) = &self.path else { return };
        let file = File {
            devices: self.list.clone(),
        };
        let result = serde_json::to_string_pretty(&file)
            .map_err(|e| e.to_string())
            .and_then(|text| {
                let next = path.with_extension("json.new");
                kubri_core::write_private(&next, &text).map_err(|e| e.to_string())?;
                std::fs::rename(&next, path).map_err(|e| e.to_string())
            });
        if let Err(err) = result {
            tracing::error!("cannot save the approved devices to {}: {err}", path.display());
        }
    }
}

/// Now, in Unix milliseconds.
pub(crate) fn now_ms() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}

/// `at` in Unix milliseconds.
pub(crate) fn unix_ms(at: SystemTime) -> u64 {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}

/// The length of `duration` in milliseconds.
pub(crate) fn ms(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// Bytes as base64url without padding, as WebAuthn writes them.
mod base64url {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&super::super::passkey::encode(bytes))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        let text = String::deserialize(deserializer)?;
        super::super::passkey::decode(&text).ok_or_else(|| serde::de::Error::custom("not base64url"))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use kubri_core::DeviceAccess;

    pub(crate) fn stored(id: &str, passkey: &[u8]) -> Stored {
        Stored {
            id: id.into(),
            device: Device {
                name: format!("phone {id}"),
                rights: DeviceRights {
                    access: DeviceAccess::Change,
                    contexts: Default::default(),
                },
            },
            passkey: Passkey {
                id: passkey.to_vec(),
                key: vec![0xa1, 1, 2],
                sign_count: 0,
            },
            approved_at: 1,
            expires_at: 2,
            last_seen: None,
        }
    }

    #[test]
    fn keeps_devices_in_a_file_only_the_user_reads() {
        let dir = std::env::temp_dir().join(format!("kubri-remote-store-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("remote-devices.json");
        let _ = std::fs::remove_file(&path);

        let mut devices = Devices::load(Some(path.clone()));
        assert!(devices.list().is_empty());
        devices.add(stored("a", b"key-a"));
        devices.add(stored("b", b"key-b"));
        assert!(devices.update("a", |d| d.passkey.sign_count = 7));
        assert!(!devices.update("nope", |_| {}));
        // A passkey belongs to one device: making it again replaces the old one.
        devices.add(stored("c", b"key-b"));

        let again = Devices::load(Some(path.clone()));
        assert_eq!(again.list().len(), 2);
        assert_eq!(again.get("a").unwrap().passkey.sign_count, 7);
        assert_eq!(again.by_passkey(b"key-b").unwrap().id, "c");
        assert!(again.get("b").is_none());
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains(r#""id": "a2V5LWE""#), "{text}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }

        let mut again = again;
        assert_eq!(again.remove("a").unwrap().id, "a");
        assert!(again.remove("a").is_none());
        assert_eq!(Devices::load(Some(path.clone())).list().len(), 1);

        // A file this version cannot read holds no devices, and stays until one is approved.
        std::fs::write(&path, "{ not json").unwrap();
        assert!(Devices::load(Some(path.clone())).list().is_empty());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_approval_ends() {
        let device = stored("a", b"k");
        assert!(!device.expired(1));
        assert!(device.expired(2));
        let view = device.view(true);
        assert_eq!(
            (view.name.as_str(), view.online, view.expires_at),
            ("phone a", true, 2)
        );
    }
}
