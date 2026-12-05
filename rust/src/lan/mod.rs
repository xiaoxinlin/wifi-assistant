//! LAN device discovery: one sweep finds every reachable device, then works
//! out what each one is.
//!
//! A sweep has three overlapping phases:
//!   1. ICMP echo to every address of the active subnet(s) (fast, bounded
//!      concurrency);
//!   2. the kernel neighbour cache, read right after the sweep: the pings made
//!      the kernel ARP every target, so an address whose row came back
//!      `Reachable` is present even when it drops ICMP;
//!   3. enrichment: hostnames (reverse DNS, LLMNR, NetBIOS), a TCP port
//!      fingerprint, and SSDP/mDNS advertisements, all with short timeouts.
//!
//! The scan is platform-neutral; everything native lives in [`crate::sys`].

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::net::Ipv4Addr;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use futures_util::{stream, StreamExt};
use tokio_util::sync::CancellationToken;

use crate::api::model::{DeviceType, LanDevice, LanEvent, LanEventKind, NetInterface, ScanSummary};
use crate::lan::classify::{classify, Evidence};
use crate::lan::ports::FINGERPRINT_PORTS;
use crate::lan::resolver::Hostnames;
use crate::store::Store;
use crate::sys::{self, format_mac, is_multicast_mac, is_randomized_mac, LocalNet, NeighborState};

use discovery::Discovered;

pub mod classify;
mod discovery;
pub mod dns;
mod mdns;
mod oui;
pub mod ports;
pub mod presence;
mod probe;
mod resolver;
pub mod ssdp;
mod subnet;

/// Tunables of a sweep, with the defaults that feel instant on a /24.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanConfig {
    pub ping_timeout_ms: u32,
    pub ping_concurrency: usize,
    /// How long SSDP/mDNS are listened to.
    pub discovery_ms: u64,
    pub port_timeout_ms: u64,
    pub enrich_concurrency: usize,
}

impl Default for ScanConfig {
    fn default() -> Self {
        Self {
            ping_timeout_ms: 800,
            ping_concurrency: 128,
            discovery_ms: 3000,
            port_timeout_ms: 350,
            enrich_concurrency: 16,
        }
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Active IPv4 networks, for the UI header.
pub fn interfaces() -> Result<Vec<NetInterface>, String> {
    let nets = sys::local_nets()?;
    Ok(nets
        .iter()
        .map(|n| NetInterface {
            name: n.name.clone(),
            ipv4: n.ipv4.to_string(),
            prefix: n.prefix,
            gateway: n.gateway.map(|g| g.to_string()),
            is_wifi: n.is_wifi,
            mac: n.mac.map(|m| format_mac(&m)).unwrap_or_default(),
        })
        .collect())
}

/// A device as the sweep found it, before enrichment.
#[derive(Debug, Clone, Copy)]
struct Found {
    ip: Ipv4Addr,
    rtt_ms: Option<u32>,
    via: &'static str,
    mac: Option<[u8; 6]>,
}

/// Ranking of neighbour states by how certainly they prove presence.
fn state_rank(state: NeighborState) -> u8 {
    match state {
        NeighborState::Reachable => 3,
        NeighborState::Delay | NeighborState::Probe => 2,
        NeighborState::Stale | NeighborState::Permanent => 1,
        NeighborState::Unreachable | NeighborState::Incomplete | NeighborState::Other => 0,
    }
}

/// Best `(mac, state)` per address from the neighbour cache.
fn best_neighbors() -> HashMap<Ipv4Addr, ([u8; 6], NeighborState)> {
    let mut best: HashMap<Ipv4Addr, ([u8; 6], NeighborState)> = HashMap::new();
    for n in sys::neighbors() {
        if is_multicast_mac(n.mac) || n.mac == [0u8; 6] {
            continue;
        }
        match best.entry(n.ip) {
            std::collections::hash_map::Entry::Occupied(mut e) => {
                if state_rank(n.state) > state_rank(e.get().1) {
                    e.insert((n.mac, n.state));
                }
            }
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert((n.mac, n.state));
            }
        }
    }
    best
}

fn device_id(mac: Option<[u8; 6]>, ip: Ipv4Addr) -> String {
    mac.map(|m| format_mac(&m))
        .unwrap_or_else(|| format!("ip:{ip}"))
}

fn device_from(f: &Found, gateways: &HashSet<Ipv4Addr>, self_ips: &HashSet<Ipv4Addr>) -> LanDevice {
    let vendor = f.mac.and_then(oui::vendor).map(str::to_owned);
    LanDevice {
        id: device_id(f.mac, f.ip),
        ipv4: f.ip.to_string(),
        mac: f.mac.map(|m| format_mac(&m)),
        mac_randomized: f.mac.is_some_and(is_randomized_mac),
        vendor,
        hostname: None,
        model: None,
        device_type: DeviceType::Unknown,
        services: Vec::new(),
        open_ports: Vec::new(),
        rtt_ms: f.rtt_ms,
        is_self: self_ips.contains(&f.ip),
        is_gateway: gateways.contains(&f.ip),
        via: f.via.to_owned(),
        seen_at_ms: now_ms(),
    }
}

/// Everything learned about one device after enrichment.
struct Enriched {
    found: Found,
    hostnames: Hostnames,
    ports: Vec<u16>,
}

async fn enrich(found: Found, nets: &[LocalNet], cfg: &ScanConfig) -> Enriched {
    if found.via == "self" {
        return Enriched {
            found,
            hostnames: Hostnames::default(),
            ports: Vec::new(),
        };
    }
    let (hostnames, ports) = tokio::join!(
        resolver::resolve(found.ip, nets),
        ports::open(found.ip, FINGERPRINT_PORTS, cfg.port_timeout_ms),
    );
    Enriched {
        found,
        hostnames,
        ports,
    }
}

fn final_device(e: &Enriched, disc: Option<&Discovered>, ctx: &ScanContext) -> LanDevice {
    let mut d = device_from(&e.found, &ctx.gateways, &ctx.self_ips);
    d.hostname = if e.found.via == "self" {
        ctx.local_host.clone()
    } else {
        e.hostnames
            .best()
            .map(str::to_owned)
            .or_else(|| disc.and_then(|x| x.hostnames.first().cloned()))
    };
    d.model = disc.and_then(|x| x.model.clone());
    d.services = disc.map(|x| x.labels.clone()).unwrap_or_default();
    d.open_ports = e.ports.clone();
    d.device_type = if e.found.via == "self" {
        DeviceType::Computer
    } else {
        classify(&Evidence {
            is_gateway: d.is_gateway,
            vendor: d.vendor.as_deref(),
            hostname: d.hostname.as_deref(),
            model: d.model.as_deref(),
            manufacturer: disc.and_then(|x| x.manufacturer.as_deref()),
            labels: &d.services,
            upnp_types: disc.map(|x| x.upnp_types.as_slice()).unwrap_or(&[]),
            advertised_models: disc.map(|x| x.advertised_models.as_slice()).unwrap_or(&[]),
            ports: &e.ports,
        })
    };
    d
}

struct ScanContext {
    gateways: HashSet<Ipv4Addr>,
    self_ips: HashSet<Ipv4Addr>,
    /// Name of this computer, shown for the "self" row.
    local_host: Option<String>,
}

/// The SSDP/mDNS listening task of one sweep. Dropping it stops the listeners,
/// so a sweep that ends early never leaves them running.
struct Discovery<T>(tokio::task::JoinHandle<T>);

impl Discovery<HashMap<Ipv4Addr, Discovered>> {
    fn spawn(nets: Vec<LocalNet>, duration_ms: u64) -> Self {
        Self(tokio::spawn(async move {
            discovery::run(&nets, duration_ms).await
        }))
    }

    /// Waits for the listeners and returns what they heard.
    async fn finish(&mut self) -> Result<HashMap<Ipv4Addr, Discovered>, String> {
        (&mut self.0).await.map_err(|e| e.to_string())
    }
}

impl<T> Drop for Discovery<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Awaits `work`, unless the scan is cancelled first.
async fn unless_cancelled<T>(
    token: &CancellationToken,
    work: impl Future<Output = T>,
) -> Result<T, String> {
    tokio::select! {
        output = work => Ok(output),
        _ = token.cancelled() => Err("扫描已取消".to_owned()),
    }
}

/// What one sweep came back with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sweep {
    pub summary: ScanSummary,
    /// Every device as identified: the same ones the sink saw last.
    pub devices: Vec<LanDevice>,
}

/// Runs one sweep and reports through `sink`. Returns what was found, or an
/// error when no usable network exists or the scan was cancelled through
/// `token`.
pub async fn scan(
    cfg: &ScanConfig,
    mut sink: impl FnMut(LanEvent),
    token: CancellationToken,
    store: Option<&Store>,
) -> Result<Sweep, String> {
    let started = Instant::now();
    let nets = sys::local_nets()?;
    if nets.is_empty() {
        return Err("没有可用的 IPv4 网络，请先连接到网络".to_owned());
    }
    let ctx = ScanContext {
        gateways: nets.iter().filter_map(|n| n.gateway).collect(),
        self_ips: nets.iter().map(|n| n.ipv4).collect(),
        local_host: local_hostname(),
    };
    let (targets, subnet) = subnet::collect_targets(&nets, &ctx.self_ips);
    let scanned = u32::try_from(targets.len()).unwrap_or(u32::MAX);
    sink(progress(LanEventKind::Started, scanned, 0));

    // SSDP/mDNS listening overlaps with the sweep.
    let mut discovery = Discovery::spawn(nets.clone(), cfg.discovery_ms);

    // Phase 1: ICMP sweep.
    let mut alive: Vec<(Ipv4Addr, u32)> = Vec::new();
    let mut done = 0u32;
    let mut pings = stream::iter(targets.iter().copied())
        .map(|ip| {
            let token = token.clone();
            let cfg = *cfg;
            async move {
                if token.is_cancelled() {
                    (ip, None)
                } else {
                    (ip, probe::ping(ip, cfg.ping_timeout_ms).await)
                }
            }
        })
        .buffered(cfg.ping_concurrency);
    while let Some((ip, rtt)) = pings.next().await {
        if token.is_cancelled() {
            return Err("扫描已取消".to_owned());
        }
        done += 1;
        if let Some(rtt) = rtt {
            alive.push((ip, rtt));
        }
        if done.is_multiple_of(64) {
            sink(progress(LanEventKind::Progress, scanned, done));
        }
    }
    sink(progress(LanEventKind::Progress, scanned, scanned));

    // Phase 2: neighbour cache.
    let neighbors = best_neighbors();
    let alive_set: HashSet<Ipv4Addr> = alive.iter().map(|(ip, _)| *ip).collect();
    let target_set: HashSet<Ipv4Addr> = targets.iter().copied().collect();
    let mut found: Vec<Found> = alive
        .iter()
        .map(|&(ip, rtt)| Found {
            ip,
            rtt_ms: Some(rtt),
            via: "icmp",
            mac: neighbors.get(&ip).map(|(mac, _)| *mac),
        })
        .collect();
    for (&ip, &(mac, state)) in &neighbors {
        if !alive_set.contains(&ip) && target_set.contains(&ip) && state == NeighborState::Reachable
        {
            found.push(Found {
                ip,
                rtt_ms: None,
                via: "arp",
                mac: Some(mac),
            });
        }
    }
    // One row for this machine, on the interface that owns the default route.
    if let Some(primary) = nets
        .iter()
        .find(|n| n.gateway.is_some())
        .or_else(|| nets.first())
    {
        found.push(Found {
            ip: primary.ipv4,
            rtt_ms: None,
            via: "self",
            mac: primary.mac,
        });
    }
    found.sort_by_key(|f| f.ip);
    found.dedup_by_key(|f| f.ip);

    // A device that answered but has no cache row yet: ask ARP directly.
    let arp = stream::iter(found)
        .map(|f| async move {
            if f.mac.is_none() && f.via == "icmp" {
                let mac = probe::arp(f.ip).await;
                Found { mac, ..f }
            } else {
                f
            }
        })
        .buffered(16)
        .collect();
    let found: Vec<Found> = unless_cancelled(&token, arp).await?;

    let seen_at = now_ms();
    for f in &found {
        let mut d = device_from(f, &ctx.gateways, &ctx.self_ips);
        d.seen_at_ms = seen_at;
        sink(LanEvent {
            device: Some(d),
            ..progress(LanEventKind::Device, scanned, scanned)
        });
    }

    // Phase 3: enrichment.
    let identify = stream::iter(found)
        .map(|f| enrich(f, &nets, cfg))
        .buffered(cfg.enrich_concurrency)
        .collect();
    let enriched: Vec<Enriched> = unless_cancelled(&token, identify).await?;
    let discovered = unless_cancelled(&token, discovery.finish()).await??;

    let mut finals: Vec<LanDevice> = Vec::with_capacity(enriched.len());
    for e in &enriched {
        let mut d = final_device(e, discovered.get(&e.found.ip), &ctx);
        d.seen_at_ms = seen_at;
        finals.push(d);
    }
    if let Some(store) = store {
        store
            .update(|data| {
                for d in &finals {
                    data.record_seen(d);
                }
            })
            .map_err(|e| format!("无法保存设备记录: {e}"))?;
    }
    for d in &finals {
        sink(LanEvent {
            device: Some(d.clone()),
            ..progress(LanEventKind::Device, scanned, scanned)
        });
    }

    let summary = ScanSummary {
        interface: nets[0].name.clone(),
        subnet,
        scanned,
        found: u32::try_from(finals.len()).unwrap_or(u32::MAX),
        duration_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
    };
    sink(LanEvent {
        summary: Some(summary.clone()),
        ..progress(LanEventKind::Finished, scanned, scanned)
    });
    Ok(Sweep {
        summary,
        devices: finals,
    })
}

/// A scan event without a device, summary or failure text.
fn progress(kind: LanEventKind, total: u32, done: u32) -> LanEvent {
    LanEvent {
        kind,
        total,
        done,
        device: None,
        summary: None,
        message: None,
    }
}

fn local_hostname() -> Option<String> {
    std::env::var("COMPUTERNAME").ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(ip: [u8; 4], via: &'static str, mac: Option<[u8; 6]>) -> Found {
        Found {
            ip: Ipv4Addr::from(ip),
            rtt_ms: None,
            via,
            mac,
        }
    }

    fn ctx() -> ScanContext {
        ScanContext {
            gateways: [Ipv4Addr::from([192, 168, 1, 1])].into_iter().collect(),
            self_ips: [Ipv4Addr::from([192, 168, 1, 103])].into_iter().collect(),
            local_host: Some("MYPC".to_owned()),
        }
    }

    #[test]
    fn id_prefers_the_mac_over_the_ip() {
        let mac = [0x74, 0x05, 0xA5, 0xD7, 0x91, 0xEC];
        assert_eq!(
            device_id(Some(mac), Ipv4Addr::LOCALHOST),
            "74:05:A5:D7:91:EC"
        );
        assert_eq!(device_id(None, Ipv4Addr::LOCALHOST), "ip:127.0.0.1");
    }

    #[test]
    fn gateway_and_self_flags() {
        let gw = device_from(
            &found([192, 168, 1, 1], "icmp", None),
            &ctx().gateways,
            &ctx().self_ips,
        );
        assert!(gw.is_gateway && !gw.is_self);
        let me = device_from(
            &found([192, 168, 1, 103], "self", None),
            &ctx().gateways,
            &ctx().self_ips,
        );
        assert!(me.is_self && !me.is_gateway);
    }

    #[test]
    fn neighbour_states_rank_by_certainty() {
        assert!(state_rank(NeighborState::Reachable) > state_rank(NeighborState::Stale));
        assert!(state_rank(NeighborState::Stale) > state_rank(NeighborState::Incomplete));
        assert_eq!(state_rank(NeighborState::Unreachable), 0);
    }

    #[test]
    fn randomised_macs_are_flagged_and_have_no_vendor() {
        let d = device_from(
            &found([192, 168, 1, 50], "icmp", Some([0x2A, 0x82, 0xC2, 0, 0, 1])),
            &ctx().gateways,
            &ctx().self_ips,
        );
        assert!(d.mac_randomized);
        assert_eq!(d.vendor, None);
    }

    #[tokio::test]
    async fn cancelled_work_stops_at_once() {
        let token = CancellationToken::new();
        token.cancel();
        let outcome = unless_cancelled(&token, std::future::pending::<u8>()).await;
        assert_eq!(outcome, Err("扫描已取消".to_owned()));

        let token = CancellationToken::new();
        let outcome = unless_cancelled(&token, async { 7u8 }).await;
        assert_eq!(outcome, Ok(7));
    }

    #[tokio::test]
    async fn a_dropped_sweep_stops_its_listeners() {
        let task = tokio::spawn(async {
            std::future::pending::<()>().await;
            HashMap::<u8, u8>::new()
        });
        let handle = task.abort_handle();
        drop(Discovery(task));
        tokio::task::yield_now().await;
        assert!(handle.is_finished());
    }
}
