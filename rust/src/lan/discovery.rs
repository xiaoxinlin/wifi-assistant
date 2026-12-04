//! Service discovery (SSDP + mDNS), merged per address. Runs alongside the
//! sweep; nothing here probes the other devices.

use std::collections::HashMap;
use std::net::Ipv4Addr;

use crate::lan::{mdns, ssdp};
use crate::sys::LocalNet;

/// Everything the LAN volunteered about one address.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Discovered {
    /// Deduplicated service labels ("AirPlay", "SMB", "UPnP").
    pub labels: Vec<String>,
    /// Friendly name the device advertises for itself.
    pub model: Option<String>,
    pub manufacturer: Option<String>,
    /// Model identifiers from mDNS TXT records (`md`, `model`).
    pub advertised_models: Vec<String>,
    /// UPnP device types.
    pub upnp_types: Vec<String>,
    /// Host names seen in mDNS records.
    pub hostnames: Vec<String>,
}

impl Discovered {
    fn push_label(&mut self, label: &str) {
        if !self.labels.iter().any(|l| l == label) {
            self.labels.push(label.to_owned());
        }
    }
}

/// Browses SSDP and mDNS for `duration_ms` and groups the results by IPv4.
pub async fn run(nets: &[LocalNet], duration_ms: u64) -> HashMap<Ipv4Addr, Discovered> {
    let locals: Vec<Ipv4Addr> = nets.iter().map(|n| n.ipv4).collect();
    let (ssdp_hits, mdns_hits) = tokio::join!(
        ssdp::discover(&locals, duration_ms.min(2500)),
        tokio::task::spawn_blocking(move || mdns::discover_blocking(duration_ms)),
    );
    let mdns_hits = mdns_hits.unwrap_or_default();
    let mut map: HashMap<Ipv4Addr, Discovered> = HashMap::new();

    // UPnP: fetch each distinct description once (several interfaces see the
    // same device).
    let mut locations: Vec<String> = Vec::new();
    for (_, resp) in &ssdp_hits {
        if !locations.contains(&resp.location) {
            locations.push(resp.location.clone());
        }
    }
    let fetched = futures_util::future::join_all(locations.iter().map(|location| async move {
        (
            location.clone(),
            ssdp::fetch_description(location, 1500).await,
        )
    }))
    .await;
    let descriptions: HashMap<String, ssdp::Description> = fetched
        .into_iter()
        .filter_map(|(location, d)| d.map(|d| (location, d)))
        .collect();

    for (ip, resp) in ssdp_hits {
        let entry = map.entry(ip).or_default();
        entry.push_label("UPnP");
        if let Some(d) = descriptions.get(&resp.location) {
            if let Some(t) = &d.device_type {
                if !entry.upnp_types.contains(t) {
                    entry.upnp_types.push(t.clone());
                }
            }
            if entry.model.is_none() {
                entry.model = d.friendly_name.clone();
            }
            if entry.manufacturer.is_none() {
                entry.manufacturer = d.manufacturer.clone();
            }
        }
    }

    for hit in mdns_hits {
        let entry = map.entry(hit.ip).or_default();
        entry.push_label(hit.label);
        // Friendly names: a Cast device publishes `fn`; Apple devices use the
        // instance name of their AirPlay record.
        let friendly = match hit.service_type {
            "_googlecast._tcp" => hit.txt.get("fn").cloned(),
            "_airplay._tcp" | "_raop._tcp" | "_companion-link._tcp" => Some(hit.instance.clone()),
            _ => None,
        };
        if entry.model.is_none() {
            entry.model = friendly.filter(|s| !s.is_empty());
        }
        for key in ["md", "model"] {
            if let Some(m) = hit.txt.get(key) {
                if !m.is_empty() && !entry.advertised_models.contains(m) {
                    entry.advertised_models.push(m.clone());
                }
            }
        }
        if !hit.host.is_empty() && !entry.hostnames.contains(&hit.host) {
            entry.hostnames.push(hit.host.clone());
        }
    }
    map
}
