//! Persisted app data: device aliases and groups, when each device was last
//! seen, settings.
//!
//! Everything lives in a single JSON file inside the app-private directory.
//! Writes go to a temporary file first and are renamed into place, so a crash
//! mid-write leaves the previous contents intact.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use serde::{Deserialize, Serialize};

use crate::api::model::{DeviceMeta, DeviceType, KnownDevice, LanDevice, PresenceEvent};

const FILE_NAME: &str = "store.json";
const TMP_NAME: &str = "store.json.tmp";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Whether periodic LAN sweeps run while the app is open.
    pub monitor_enabled: bool,
    /// Seconds between two sweeps.
    pub monitor_interval_secs: u64,
    /// Notify when a device is seen for the first time.
    pub notify_new_device: bool,
    /// Notify when a device the user marked as theirs goes online or
    /// offline.
    pub notify_presence: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            monitor_enabled: false,
            monitor_interval_secs: 60,
            notify_new_device: true,
            notify_presence: true,
        }
    }
}

/// How many presence events are kept. A sweep a minute on a busy LAN writes
/// a handful of lines a day, so this covers months.
pub const MAX_EVENTS: usize = 2000;

/// The whole persisted document, keyed by device id. `#[serde(default)]` lets
/// newer builds read files written by older ones.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StoreData {
    pub devices: BTreeMap<String, KnownDevice>,
    /// Presence history, oldest first.
    pub events: Vec<PresenceEvent>,
    pub settings: Settings,
}

impl StoreData {
    /// User labels for a device, or the defaults when the user never touched
    /// it.
    pub fn meta(&self, id: &str) -> DeviceMeta {
        self.devices
            .get(id)
            .map(|k| k.meta.clone())
            .unwrap_or_default()
    }

    /// Records what the latest sweep learned, keeping the user's labels.
    pub fn record_seen(&mut self, d: &LanDevice) {
        let entry = self
            .devices
            .entry(d.id.clone())
            .or_insert_with(|| KnownDevice {
                id: d.id.clone(),
                first_seen_ms: d.seen_at_ms,
                ..KnownDevice::default()
            });
        entry.ipv4 = d.ipv4.clone();
        entry.mac = d.mac.clone();
        entry.hostname = d.hostname.clone();
        entry.vendor = d.vendor.clone();
        entry.device_type = d.device_type.key().to_owned();
        entry.last_seen_ms = d.seen_at_ms;
    }

    /// Appends presence events, dropping the oldest past [`MAX_EVENTS`].
    pub fn record_events(&mut self, events: &[PresenceEvent]) {
        self.events.extend(events.iter().cloned());
        if self.events.len() > MAX_EVENTS {
            let excess = self.events.len() - MAX_EVENTS;
            self.events.drain(..excess);
        }
    }

    /// The presence history of one device, newest first.
    pub fn events_of(&self, id: &str) -> Vec<PresenceEvent> {
        self.events
            .iter()
            .filter(|e| e.id == id)
            .rev()
            .cloned()
            .collect()
    }

    /// Replaces the user labels of a known device. Returns `false` when the
    /// device has never been seen.
    pub fn set_meta(&mut self, id: &str, meta: DeviceMeta) -> bool {
        match self.devices.get_mut(id) {
            Some(k) => {
                k.meta = meta;
                true
            }
            None => false,
        }
    }

    /// Removes a device and its labels. Returns `false` when it was unknown.
    pub fn forget(&mut self, id: &str) -> bool {
        self.devices.remove(id).is_some()
    }

    /// Device type remembered for a device, when it was ever classified.
    pub fn device_type_of(&self, id: &str) -> Option<DeviceType> {
        self.devices
            .get(id)
            .map(|k| DeviceType::from_key(&k.device_type))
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
        fs::create_dir_all(dir).map_err(|e| format!("无法创建数据目录 {}: {e}", dir.display()))?;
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
        let dir =
            std::env::temp_dir().join(format!("wifi_core_store_{tag}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn device(id: &str, ip: &str, seen: u64) -> LanDevice {
        LanDevice {
            id: id.to_owned(),
            ipv4: ip.to_owned(),
            mac: Some(id.to_owned()),
            mac_randomized: false,
            vendor: Some("Example Corp".to_owned()),
            hostname: Some("pc".to_owned()),
            model: None,
            device_type: DeviceType::Computer,
            services: vec![],
            open_ports: vec![445],
            rtt_ms: Some(2),
            is_self: false,
            is_gateway: false,
            via: "icmp".to_owned(),
            seen_at_ms: seen,
        }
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
                d.record_seen(&device("AA:BB:CC:DD:EE:FF", "192.168.1.20", 1_000));
                d.set_meta(
                    "AA:BB:CC:DD:EE:FF",
                    DeviceMeta {
                        alias: "客厅电脑".into(),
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
        assert_eq!(reloaded.data().meta("AA:BB:CC:DD:EE:FF").alias, "客厅电脑");
        assert_eq!(
            reloaded.data().device_type_of("AA:BB:CC:DD:EE:FF"),
            Some(DeviceType::Computer)
        );
        assert!(!dir.join(TMP_NAME).exists());
    }

    #[test]
    fn seeing_a_device_again_keeps_labels_and_first_seen() {
        let mut data = StoreData::default();
        data.record_seen(&device("AA:BB:CC:DD:EE:FF", "192.168.1.20", 1_000));
        data.set_meta(
            "AA:BB:CC:DD:EE:FF",
            DeviceMeta {
                alias: "我的电脑".into(),
                ..DeviceMeta::default()
            },
        );
        let mut again = device("AA:BB:CC:DD:EE:FF", "192.168.1.77", 9_000);
        again.hostname = Some("renamed".to_owned());
        data.record_seen(&again);

        let k = &data.devices["AA:BB:CC:DD:EE:FF"];
        assert_eq!(k.meta.alias, "我的电脑", "labels survive");
        assert_eq!(k.first_seen_ms, 1_000);
        assert_eq!(k.last_seen_ms, 9_000);
        assert_eq!(k.ipv4, "192.168.1.77", "latest address wins");
        assert_eq!(k.hostname.as_deref(), Some("renamed"));
    }

    #[test]
    fn unknown_devices_cannot_be_labelled_but_can_be_forgotten_only_once() {
        let mut data = StoreData::default();
        assert!(!data.set_meta("nope", DeviceMeta::default()));
        assert!(!data.forget("nope"));
        data.record_seen(&device("ip:192.168.1.5", "192.168.1.5", 5));
        assert!(data.forget("ip:192.168.1.5"));
        assert!(data.devices.is_empty());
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

    fn event(id: &str, at_ms: u64) -> PresenceEvent {
        PresenceEvent {
            id: id.to_owned(),
            name: "pc".to_owned(),
            ipv4: "192.168.1.20".to_owned(),
            kind: crate::api::model::PresenceKind::Online,
            first_time: at_ms == 0,
            at_ms,
        }
    }

    #[test]
    fn history_is_kept_per_device_newest_first_and_capped() {
        let mut data = StoreData::default();
        for i in 0..(MAX_EVENTS + 5) {
            data.record_events(&[event(if i % 2 == 0 { "a" } else { "b" }, i as u64)]);
        }
        assert_eq!(data.events.len(), MAX_EVENTS, "the oldest fall off");
        assert_eq!(data.events[0].at_ms, 5, "the first five were dropped");

        let of_a = data.events_of("a");
        assert_eq!(of_a.len(), MAX_EVENTS / 2);
        assert!(of_a[0].at_ms > of_a[1].at_ms, "newest first");
        assert!(of_a.iter().all(|e| e.id == "a"));
        assert!(data.events_of("nobody").is_empty());
    }

    #[test]
    fn a_file_from_before_the_history_still_loads() {
        let dir = temp_dir("no_history");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join(FILE_NAME),
            br#"{"devices":{},"settings":{"monitor_enabled":true,"monitor_interval_secs":30}}"#,
        )
        .unwrap();
        let data = Store::open_at(&dir).unwrap().data();
        assert!(data.events.is_empty());
        assert!(data.settings.monitor_enabled);
        assert_eq!(data.settings.monitor_interval_secs, 30);
        assert!(data.settings.notify_new_device, "the new flags default on");
    }

    #[test]
    fn history_survives_a_reload() {
        let dir = temp_dir("history");
        let store = Store::open_at(&dir).unwrap();
        store
            .update(|d| {
                d.record_events(&[event("a", 10), event("a", 20)]);
            })
            .unwrap();
        let reloaded = Store::open_at(&dir).unwrap().data();
        assert_eq!(reloaded.events_of("a").len(), 2);
        assert_eq!(reloaded.events_of("a")[0].at_ms, 20);
    }
}
