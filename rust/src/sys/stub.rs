//! Placeholder platform hooks for systems whose native layer is not wired up
//! yet. The Android build fills these in (system `ping`, netlink neighbours).

use std::net::Ipv4Addr;

use super::{LocalNet, Neighbor};

pub fn local_nets() -> Result<Vec<LocalNet>, String> {
    Err("此平台尚未实现网卡枚举".to_owned())
}

pub fn neighbors() -> Vec<Neighbor> {
    Vec::new()
}

pub fn ping_blocking(_ip: Ipv4Addr, _timeout_ms: u32) -> Option<u32> {
    None
}

pub fn arp_blocking(_ip: Ipv4Addr) -> Option<[u8; 6]> {
    None
}
