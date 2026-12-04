//! Liveness probes, asynchronous wrappers over the blocking platform hooks.

use std::net::Ipv4Addr;

use crate::sys;

/// ICMP echo; `Some(rtt_ms)` when the host answered.
pub async fn ping(ip: Ipv4Addr, timeout_ms: u32) -> Option<u32> {
    tokio::task::spawn_blocking(move || sys::ping_blocking(ip, timeout_ms))
        .await
        .ok()
        .flatten()
}

/// ARP resolution for a single address.
pub async fn arp(ip: Ipv4Addr) -> Option<[u8; 6]> {
    tokio::task::spawn_blocking(move || sys::arp_blocking(ip))
        .await
        .ok()
        .flatten()
}
