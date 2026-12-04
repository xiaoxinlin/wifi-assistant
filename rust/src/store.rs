//! Persisted app data: device aliases and groups, presence history, settings.
//!
//! Everything lives in a single JSON file inside the app-private directory.
//! Writes go to a temporary file first and are renamed into place, so a crash
//! mid-write leaves the previous contents intact.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use serde::{Deserialize, Serialize};

const FILE_NAME: &str = "store.json";
const TMP_NAME: &str = "store.json.tmp";

/// User-supplied facts about one device, keyed by its stable identity.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceMeta {
    /// User-facing name; empty means "use the discovered hostname".
    pub alias: String,
    /// Icon key such as "phone" or "laptop"; empty means "infer from the
    /// discovered fingerprints".
    pub icon: String,
    /// Group name; empty means no group.
    pub group: String,
    /// Marked by the user as a trusted ("mine") device.
    pub known: bool,
    /// Free-form note.
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Whether periodic LAN sweeps run while the app is open.
    pub monitor_enabled: bool,
    /// Seconds between two sweeps.
    pub monitor_interval_secs: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            monitor_enabled: false,
            monitor_interval_secs: 60,
        }
    }
}

/// The whole persisted document. `#[serde(default)]` lets newer builds read
/// files written by older ones.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StoreData {
    pub devices: BTreeMap<String, DeviceMeta>,
    pub settings: Settings,
}

impl StoreData {
    /// Metadata for a device, or the default when the user never touched it.
    pub fn meta(&self, id: &str) -> DeviceMeta {
        self.devices.get(id).cloned().unwrap_or_default()
    }
}

pub struct Store {
    path: PathBuf,
    data: RwLock<StoreData>,
}

impl Store {
    /// Loads `store.json` from `dir`, creating the directory and an empty
    /// document when they do not exist yet.
    pub fn open(dir: &str) -> Result<Self, String> {
        Self::open_at(Path::new(dir))
    }

    fn open_at(dir: &Path) -> Result<Self, String> {
        fs::create_dir_all(dir)
            .map_err(|e| format!("无法创建数据目录 {}: {e}", dir.display()))?;
        let path = dir.join(FILE_NAME);
        let data = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|e| format!("数据文件 {} 已损坏: {e}", path.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => StoreData::default(),
            Err(e) => return Err(format!("无法读取 {}: {e}", path.display())),
        };
        Ok(Self {
            path,
            data: RwLock::new(data),
        })
    }

    /// A snapshot of the current document.
    pub fn data(&self) -> StoreData {
        self.data.read().expect("store lock poisoned").clone()
    }

    /// Applies `edit`, then persists the result. A failed write still leaves
    /// the in-memory document edited; the caller sees the error.
    pub fn update(&self, edit: impl FnOnce(&mut StoreData)) -> Result<(), String> {
        let snapshot = {
            let mut guard = self.data.write().expect("store lock poisoned");
            edit(&mut guard);
            guard.clone()
        };
        self.persist(&snapshot)?;
        Ok(())
    }

    fn persist(&self, data: &StoreData) -> Result<(), String> {
        let dir = self.path.parent().unwrap_or_else(|| Path::new("."));
        let tmp = dir.join(TMP_NAME);
        let bytes = serde_json::to_vec_pretty(data).map_err(|e| e.to_string())?;
        fs::write(&tmp, bytes).map_err(|e| format!("无法写入 {}: {e}", tmp.display()))?;
        fs::rename(&tmp, &self.path).map_err(|e| format!("无法保存 {}: {e}", self.path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wifi_core_store_{tag}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn opens_empty_when_missing() {
        let dir = temp_dir("empty");
        let store = Store::open_at(&dir).unwrap();
        assert_eq!(store.data(), StoreData::default());
        assert!(!dir.join(FILE_NAME).exists());
    }

    #[test]
    fn update_round_trips_through_disk() {
        let dir = temp_dir("roundtrip");
        let store = Store::open_at(&dir).unwrap();
        store
            .update(|d| {
                d.devices.insert(
                    "AA:BB:CC:DD:EE:FF".into(),
                    DeviceMeta {
                        alias: "客厅电视".into(),
                        known: true,
                        ..DeviceMeta::default()
                    },
                );
                d.settings.monitor_interval_secs = 120;
            })
            .unwrap();

        let reloaded = Store::open_at(&dir).unwrap();
        assert_eq!(reloaded.data(), store.data());
        assert_eq!(reloaded.data().settings.monitor_interval_secs, 120);
        assert_eq!(reloaded.data().meta("AA:BB:CC:DD:EE:FF").alias, "客厅电视");
        assert!(!dir.join(TMP_NAME).exists());
    }

    #[test]
    fn missing_fields_in_old_files_default() {
        let dir = temp_dir("legacy");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(FILE_NAME), br#"{"devices":{}}"#).unwrap();
        let store = Store::open_at(&dir).unwrap();
        assert_eq!(store.data(), StoreData::default());
    }

    #[test]
    fn corrupt_file_is_an_error_not_silent_reset() {
        let dir = temp_dir("corrupt");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(FILE_NAME), b"{not json").unwrap();
        assert!(Store::open_at(&dir).is_err());
    }
}
