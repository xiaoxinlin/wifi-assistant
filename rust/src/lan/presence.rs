//! Telling what changed between two sweeps: which devices arrived, which
//! left, and which were seen for the very first time.
//!
//! The rule itself is pure, so it is tested without a network. One subtlety:
//! a device that misses a single sweep is not "offline" — phones sleep, and a
//! weak Wi-Fi link drops packets. So a device is only reported as gone after
//! it has been absent from several sweeps in a row.

use std::collections::HashMap;

use crate::api::model::{LanDevice, PresenceEvent, PresenceKind};

/// Sweeps a device may miss in a row before it counts as offline.
pub const ABSENT_SWEEPS_BEFORE_OFFLINE: u32 = 2;

/// The name a notification shows: hostname, else vendor, else the address.
pub fn display_name(d: &LanDevice) -> String {
    if let Some(host) = d.hostname.as_deref().filter(|h| !h.is_empty()) {
        return host.to_owned();
    }
    if let Some(vendor) = d.vendor.as_deref().filter(|v| !v.is_empty()) {
        return vendor.to_owned();
    }
    d.ipv4.clone()
}

/// What a device looked like the last time it answered.
#[derive(Debug, Clone)]
struct LastSeen {
    name: String,
    ipv4: String,
}

/// Memory of the watcher between sweeps.
#[derive(Debug, Default)]
pub struct Tracker {
    /// Every device ever seen by this watcher, and how many sweeps in a row
    /// it has been absent (`0` = present in the last sweep).
    devices: HashMap<String, u32>,
    /// For saying who left, once they cannot be asked any more.
    last_seen: HashMap<String, LastSeen>,
    /// Whether a sweep has been processed. The first one only establishes
    /// the baseline: everything is "new" then, which is not news.
    started: bool,
}

impl Tracker {
    /// Feeds the result of one sweep. Returns the changes worth recording:
    /// arrivals first, then departures.
    ///
    /// `remembered` tells whether the store knew a device before this watcher
    /// started. A device this watcher meets for the first time is news either
    /// way, but only one nobody ever saw is a *new* device; the other just
    /// came back (a device that sleeps through every other sweep would else
    /// be announced as new on each launch).
    pub fn sweep(
        &mut self,
        found: &[LanDevice],
        at_ms: u64,
        remembered: impl Fn(&str) -> bool,
    ) -> Vec<PresenceEvent> {
        let mut events = Vec::new();
        for d in found {
            let seen = LastSeen {
                name: display_name(d),
                ipv4: d.ipv4.clone(),
            };
            match self.devices.get(&d.id).copied() {
                // First time this watcher sees it. Not news on the baseline
                // sweep.
                None if self.started => events.push(PresenceEvent {
                    id: d.id.clone(),
                    first_time: !remembered(&d.id),
                    kind: PresenceKind::Online,
                    at_ms,
                    name: seen.name.clone(),
                    ipv4: seen.ipv4.clone(),
                }),
                // Was reported offline: it is back.
                Some(missing) if missing >= ABSENT_SWEEPS_BEFORE_OFFLINE => {
                    events.push(PresenceEvent {
                        id: d.id.clone(),
                        first_time: false,
                        kind: PresenceKind::Online,
                        at_ms,
                        name: seen.name.clone(),
                        ipv4: seen.ipv4.clone(),
                    });
                }
                // The baseline sweep, or a device that missed a sweep or two
                // without being reported away: nothing to say.
                _ => {}
            }
            self.devices.insert(d.id.clone(), 0);
            self.last_seen.insert(d.id.clone(), seen);
        }

        let present: Vec<String> = found.iter().map(|d| d.id.clone()).collect();
        for (id, missing) in self.devices.iter_mut() {
            if present.contains(id) {
                continue;
            }
            *missing = missing.saturating_add(1);
            if self.started && *missing == ABSENT_SWEEPS_BEFORE_OFFLINE {
                let seen = self.last_seen.get(id).cloned().unwrap_or(LastSeen {
                    name: String::new(),
                    ipv4: String::new(),
                });
                events.push(PresenceEvent {
                    id: id.clone(),
                    name: seen.name,
                    ipv4: seen.ipv4,
                    kind: PresenceKind::Offline,
                    first_time: false,
                    at_ms,
                });
            }
        }
        self.started = true;
        events
    }

    /// The devices this watcher has ever seen.
    pub fn known(&self) -> impl Iterator<Item = &str> {
        self.devices.keys().map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::model::DeviceType;

    fn device(id: &str, ip: &str, host: Option<&str>) -> LanDevice {
        LanDevice {
            id: id.to_owned(),
            ipv4: ip.to_owned(),
            mac: Some(id.to_owned()),
            mac_randomized: false,
            vendor: Some("Example Corp".to_owned()),
            hostname: host.map(str::to_owned),
            model: None,
            device_type: DeviceType::Computer,
            services: vec![],
            open_ports: vec![],
            rtt_ms: Some(1),
            is_self: false,
            is_gateway: false,
            via: "icmp".to_owned(),
            seen_at_ms: 0,
        }
    }

    /// `(id, kind, first_time)` of each event, for short assertions.
    fn kinds(events: &[PresenceEvent]) -> Vec<(String, PresenceKind, bool)> {
        events
            .iter()
            .map(|e| (e.id.clone(), e.kind, e.first_time))
            .collect()
    }

    /// A sweep where nothing was ever remembered by the store.
    fn fresh(tracker: &mut Tracker, found: &[LanDevice], at_ms: u64) -> Vec<PresenceEvent> {
        tracker.sweep(found, at_ms, |_| false)
    }

    #[test]
    fn the_first_sweep_only_establishes_a_baseline() {
        let mut tracker = Tracker::default();
        let found = [
            device("a", "192.168.1.2", Some("pc")),
            device("b", "192.168.1.3", None),
        ];
        assert!(fresh(&mut tracker, &found, 1_000).is_empty());
        assert_eq!(tracker.known().count(), 2);
    }

    #[test]
    fn a_new_device_is_reported_once() {
        let mut tracker = Tracker::default();
        fresh(&mut tracker, &[device("a", "192.168.1.2", None)], 1_000);
        let events = fresh(
            &mut tracker,
            &[
                device("a", "192.168.1.2", None),
                device("b", "192.168.1.3", Some("phone")),
            ],
            61_000,
        );
        assert_eq!(
            kinds(&events),
            vec![("b".to_owned(), PresenceKind::Online, true)]
        );
        assert_eq!(events[0].name, "phone", "the hostname is the name");
        assert_eq!(events[0].ipv4, "192.168.1.3");
        // Still there next time: no further event.
        assert!(fresh(
            &mut tracker,
            &[
                device("a", "192.168.1.2", None),
                device("b", "192.168.1.3", None)
            ],
            121_000
        )
        .is_empty());
    }

    #[test]
    fn a_device_the_store_knows_is_back_not_new() {
        // A new launch: the watcher starts over, the store does not. "old"
        // sleeps through the baseline sweep and shows up in the next one.
        let mut tracker = Tracker::default();
        fresh(&mut tracker, &[device("a", "192.168.1.2", None)], 0);
        let events = tracker.sweep(
            &[
                device("a", "192.168.1.2", None),
                device("old", "192.168.1.9", Some("tv")),
            ],
            60_000,
            |id| id == "old",
        );
        assert_eq!(
            kinds(&events),
            vec![("old".to_owned(), PresenceKind::Online, false)],
            "known to the store, so it came back rather than arrived"
        );
        assert_eq!(events[0].name, "tv");
    }

    #[test]
    fn a_device_must_miss_several_sweeps_before_it_is_offline() {
        let mut tracker = Tracker::default();
        let both = || {
            [
                device("a", "192.168.1.2", None),
                device("b", "192.168.1.3", Some("tablet")),
            ]
        };
        let only_a = || [device("a", "192.168.1.2", None)];
        fresh(&mut tracker, &both(), 0);
        // b misses one sweep: tolerated, and nothing is said when it returns.
        assert!(fresh(&mut tracker, &only_a(), 60_000).is_empty());
        assert!(fresh(&mut tracker, &both(), 120_000).is_empty());
        // Really gone now: reported on the second consecutive miss.
        assert!(fresh(&mut tracker, &only_a(), 180_000).is_empty());
        let events = fresh(&mut tracker, &only_a(), 240_000);
        assert_eq!(
            kinds(&events),
            vec![("b".to_owned(), PresenceKind::Offline, false)]
        );
        assert_eq!(events[0].name, "tablet", "remembered from when it was seen");
        assert_eq!(events[0].ipv4, "192.168.1.3", "and so is its address");
        // Reported once, not on every sweep after.
        assert!(fresh(&mut tracker, &only_a(), 300_000).is_empty());
        // Back again.
        let events = fresh(&mut tracker, &both(), 360_000);
        assert_eq!(
            kinds(&events),
            vec![("b".to_owned(), PresenceKind::Online, false)]
        );
    }

    #[test]
    fn arrivals_come_before_departures() {
        let mut tracker = Tracker::default();
        fresh(&mut tracker, &[device("old", "192.168.1.2", None)], 0);
        // Not yet the sweep that reports "old" as gone: that is the next one.
        for _ in 1..ABSENT_SWEEPS_BEFORE_OFFLINE {
            fresh(&mut tracker, &[], 60_000);
        }
        let events = fresh(&mut tracker, &[device("new", "192.168.1.4", None)], 120_000);
        assert_eq!(
            kinds(&events),
            vec![
                ("new".to_owned(), PresenceKind::Online, true),
                ("old".to_owned(), PresenceKind::Offline, false),
            ]
        );
    }

    #[test]
    fn names_fall_back_to_vendor_then_address() {
        let mut d = device("a", "192.168.1.9", None);
        assert_eq!(display_name(&d), "Example Corp");
        d.vendor = None;
        assert_eq!(display_name(&d), "192.168.1.9");
        d.hostname = Some(String::new());
        assert_eq!(display_name(&d), "192.168.1.9", "empty names are ignored");
    }
}
