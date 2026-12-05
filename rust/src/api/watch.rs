//! The background watch: sweeps the LAN every so often, remembers who came
//! and left, and tells the UI (and the tray) about it.
//!
//! Separate from the Devices page's own scan: a manual scan updates the page,
//! the watch only keeps the history and raises notifications. Both may run at
//! once; the watch has its own cancellation token, so cancelling a manual
//! scan never touches it.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use crate::api::model::{LanDevice, PresenceEvent, PresenceKind, WatchEvent, WatchSettings};
use crate::api::STORE;
use crate::frb_generated::StreamSink;
use crate::lan::{self, presence::Tracker, ScanConfig};
use crate::store::{Settings, Store, StoreData};

/// The running watch: what stops it.
struct Running {
    token: CancellationToken,
    /// Identifies this run; a loop only clears the slot while it is its own.
    id: u64,
    /// Set once the loop has ended, so a replacement can wait for it.
    finished: Arc<AtomicBool>,
}

static WATCH: LazyLock<Mutex<Option<Running>>> = LazyLock::new(|| Mutex::new(None));
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Clones the store handle without holding the global mutex afterwards.
async fn open() -> Result<Arc<Store>, String> {
    let guard = STORE.lock().await;
    guard
        .as_ref()
        .map(Arc::clone)
        .ok_or_else(|| "核心尚未初始化".to_owned())
}

impl From<Settings> for WatchSettings {
    fn from(s: Settings) -> Self {
        Self {
            enabled: s.monitor_enabled,
            interval_secs: s.monitor_interval_secs,
            notify_new: s.notify_new_device,
            notify_state: s.notify_presence,
        }
    }
}

/// The watch settings as stored.
pub async fn watch_settings() -> Result<WatchSettings, String> {
    Ok(open().await?.data().settings.into())
}

/// Stores the settings. The interval is kept between 15 seconds and an hour.
/// A running watch reads the settings before every sweep, so a change applies
/// from the next round on.
pub async fn watch_set_settings(settings: WatchSettings) -> Result<(), String> {
    open().await?.update(|data| {
        data.settings.monitor_enabled = settings.enabled;
        data.settings.monitor_interval_secs = settings.interval_secs.clamp(15, 3600);
        data.settings.notify_new_device = settings.notify_new;
        data.settings.notify_presence = settings.notify_state;
    })
}

/// The presence history, newest first; at most `limit` lines. With a device
/// id only that device's lines; without, everything.
pub async fn presence_history(
    device_id: Option<String>,
    limit: u32,
) -> Result<Vec<PresenceEvent>, String> {
    let data = open().await?.data();
    let lines = match device_id {
        Some(id) => data.events_of(&id),
        None => data.events.iter().rev().cloned().collect(),
    };
    Ok(lines.into_iter().take(limit as usize).collect())
}

/// Whether a change is worth a notification under `settings`. A muted device
/// (`meta.muted`) never notifies.
fn worth_telling(change: &PresenceEvent, settings: &Settings, data: &StoreData) -> bool {
    if data.meta(&change.id).muted {
        return false;
    }
    if change.first_time {
        settings.notify_new_device
    } else {
        settings.notify_presence
    }
}

/// Starts the watch; events go to `sink`. Starting again stops the previous
/// watch and begins afresh, so the new listener gets its own baseline.
pub async fn watch_start(sink: StreamSink<WatchEvent>) {
    let store = match open().await {
        Ok(store) => store,
        Err(error) => {
            let _ = sink.add_error(error);
            return;
        }
    };
    let token = CancellationToken::new();
    let finished = Arc::new(AtomicBool::new(false));
    let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
    let previous = WATCH.lock().await.replace(Running {
        token: token.clone(),
        id,
        finished: Arc::clone(&finished),
    });
    if let Some(previous) = previous {
        previous.token.cancel();
        // Wait for the old loop to leave, so the two never sweep at once
        // and the old tracker cannot write events after the new one started.
        while !previous.finished.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    let mut tracker = Tracker::default();
    // What a device list listening to this watch is to show.
    let mut listed: Vec<LanDevice> = Vec::new();
    let mut round = 0u32;
    loop {
        if token.is_cancelled() {
            break;
        }
        match sweep(&store, &mut tracker, &mut listed, round, &sink).await {
            Ok(true) => {}
            // Dart stopped listening; nothing is left to report to.
            Ok(false) => break,
            Err(error) => {
                let _ = sink.add_error(error);
            }
        }
        round += 1;
        let interval = store.data().settings.monitor_interval_secs.max(1);
        tokio::select! {
            _ = token.cancelled() => break,
            _ = tokio::time::sleep(Duration::from_secs(interval)) => {}
        }
    }
    finished.store(true, Ordering::SeqCst);
    let mut running = WATCH.lock().await;
    if running.as_ref().is_some_and(|r| r.id == id) {
        *running = None;
    }
}

/// Stops the watch. Its stream ends once the sweep in progress is over.
pub async fn watch_stop() {
    let token = WATCH.lock().await.as_ref().map(|r| r.token.clone());
    if let Some(token) = token {
        token.cancel();
    }
}

/// One round: sweep, compare with what was seen before, record and report
/// the difference. `Ok(false)` means nobody listens to `sink` any more.
///
/// The sweep itself is not cancelled by the watch's token on purpose: it is
/// short, and letting it finish keeps the tracker's picture whole.
async fn sweep(
    store: &Arc<Store>,
    tracker: &mut Tracker,
    listed: &mut Vec<LanDevice>,
    round: u32,
    sink: &StreamSink<WatchEvent>,
) -> Result<bool, String> {
    // Taken before the sweep, which itself teaches the store what it finds.
    let remembered: std::collections::HashSet<String> =
        store.data().devices.keys().cloned().collect();
    let outcome = lan::scan(
        &ScanConfig::default(),
        |_| {},
        CancellationToken::new(),
        Some(store),
    )
    .await;
    let lan::Sweep {
        mut summary,
        devices,
    } = match outcome {
        Ok(sweep) => sweep,
        // No usable network: not worth interrupting anyone; the next round
        // simply tries again.
        Err(_) => return Ok(true),
    };
    let changes = tracker.sweep(&devices, lan::now_ms(), |id| remembered.contains(id));
    store.update(|data| data.record_events(&changes))?;
    let data = store.data();
    keep_listed(listed, &devices, &changes);
    let online = u32::try_from(listed.len()).unwrap_or(u32::MAX);
    // The summary describes what is listed, as the count does.
    summary.found = online;
    // Every event carries what the list is to show, so a device list that
    // listens is never a sweep behind.
    let event = |change, notify| WatchEvent {
        change,
        sweeps: round + 1,
        online,
        summary: summary.clone(),
        devices: listed.clone(),
        notify,
    };
    if changes.is_empty() {
        // The "nothing changed" event still carries the sweep count, which is
        // what tells the UI the watch is alive.
        if sink.add(event(None, false)).is_err() {
            return Ok(false);
        }
    } else {
        for change in &changes {
            let notify = worth_telling(change, &data.settings, &data);
            if sink.add(event(Some(change.clone()), notify)).is_err() {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// Updates what the device list is to show: what this sweep found, and
/// what earlier sweeps found that was not reported gone since. A device
/// that slept through this sweep keeps its place, so the list does not
/// blink while the history stays quiet; what no longer holds for it (its
/// reply time, how it was found) is dropped.
fn keep_listed(listed: &mut Vec<LanDevice>, found: &[LanDevice], changes: &[PresenceEvent]) {
    for d in found {
        match listed.iter_mut().find(|l| l.id == d.id) {
            Some(slot) => *slot = d.clone(),
            None => listed.push(d.clone()),
        }
    }
    listed.retain(|l| {
        !changes
            .iter()
            .any(|c| c.id == l.id && c.kind == PresenceKind::Offline)
    });
    for l in listed.iter_mut() {
        if !found.iter().any(|d| d.id == l.id) {
            l.rtt_ms = None;
            l.via = String::new();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::model::DeviceType;

    fn device(id: &str) -> LanDevice {
        LanDevice {
            id: id.to_owned(),
            ipv4: "192.168.1.2".to_owned(),
            mac: Some(id.to_owned()),
            mac_randomized: false,
            vendor: None,
            hostname: None,
            model: None,
            device_type: DeviceType::Computer,
            services: vec![],
            open_ports: vec![],
            rtt_ms: Some(3),
            is_self: false,
            is_gateway: false,
            via: "icmp".to_owned(),
            seen_at_ms: 0,
        }
    }

    fn ids(listed: &[LanDevice]) -> Vec<&str> {
        listed.iter().map(|l| l.id.as_str()).collect()
    }

    #[test]
    fn a_device_that_slept_through_a_sweep_keeps_its_place() {
        let mut listed = Vec::new();
        keep_listed(&mut listed, &[device("a"), device("b")], &[]);
        assert_eq!(ids(&listed), ["a", "b"]);

        // Only "a" answers this time; nobody is reported gone.
        keep_listed(&mut listed, &[device("a")], &[]);
        assert_eq!(ids(&listed), ["a", "b"]);
        let b = &listed[1];
        assert_eq!(b.rtt_ms, None, "the old reply time no longer holds");
        assert!(b.via.is_empty());
        assert_eq!(listed[0].rtt_ms, Some(3));
    }

    #[test]
    fn a_reported_departure_leaves_the_list() {
        let mut listed = Vec::new();
        keep_listed(&mut listed, &[device("a"), device("b")], &[]);
        keep_listed(
            &mut listed,
            &[device("a")],
            &[PresenceEvent {
                id: "b".to_owned(),
                name: String::new(),
                ipv4: String::new(),
                kind: PresenceKind::Offline,
                first_time: false,
                at_ms: 0,
            }],
        );
        assert_eq!(ids(&listed), ["a"]);
    }

    #[test]
    fn a_newcomer_joins_in_sweep_order() {
        let mut listed = Vec::new();
        keep_listed(&mut listed, &[device("a")], &[]);
        keep_listed(&mut listed, &[device("c"), device("a")], &[]);
        // Those seen keep their place; the newcomer is appended.
        assert_eq!(ids(&listed), ["a", "c"]);
    }

    fn change(first_time: bool) -> PresenceEvent {
        PresenceEvent {
            id: "a".to_owned(),
            name: "a".to_owned(),
            ipv4: "192.168.1.2".to_owned(),
            kind: crate::api::model::PresenceKind::Online,
            first_time,
            at_ms: 0,
        }
    }

    #[test]
    fn notifications_follow_the_settings() {
        let mut settings = Settings::default();
        let data = StoreData::default();
        assert!(worth_telling(&change(true), &settings, &data));
        assert!(worth_telling(&change(false), &settings, &data));
        settings.notify_new_device = false;
        assert!(!worth_telling(&change(true), &settings, &data));
        assert!(worth_telling(&change(false), &settings, &data));
        settings.notify_presence = false;
        assert!(!worth_telling(&change(false), &settings, &data));
    }

    #[test]
    fn a_muted_device_never_notifies() {
        let settings = Settings::default();
        let mut data = StoreData::default();
        data.devices
            .insert("a".to_owned(), crate::api::model::KnownDevice::default());
        assert!(data.set_meta(
            "a",
            crate::api::model::DeviceMeta {
                muted: true,
                ..Default::default()
            }
        ));
        assert!(!worth_telling(&change(true), &settings, &data));
        assert!(!worth_telling(&change(false), &settings, &data));
    }

    #[test]
    fn settings_map_onto_the_stored_fields() {
        let s = Settings {
            monitor_enabled: true,
            monitor_interval_secs: 120,
            notify_new_device: false,
            notify_presence: true,
        };
        let w = WatchSettings::from(s.clone());
        assert!(w.enabled && !w.notify_new && w.notify_state);
        assert_eq!(w.interval_secs, 120);
    }
}
