//! Placeholder platform hooks for systems whose native layer is not wired
//! up (neither Windows nor Android and its like).

use std::net::Ipv4Addr;

use super::{EchoReply, LocalNet, Neighbor, Probe};

pub fn local_nets() -> Result<Vec<LocalNet>, String> {
    Err("此平台尚未实现网卡枚举".to_owned())
}

pub fn neighbors() -> Vec<Neighbor> {
    Vec::new()
}

pub fn own_echo() -> bool {
    false
}

pub fn set_dns(_servers: Vec<Ipv4Addr>) {}

pub fn ping_blocking(_ip: Ipv4Addr, _timeout_ms: u32) -> Option<u32> {
    None
}

pub fn echo_blocking(_ip: Ipv4Addr, _timeout_ms: u32, _ttl: u8) -> Option<EchoReply> {
    None
}

pub fn probe_blocking(_ip: Ipv4Addr, _timeout_ms: u32, _ttl: u8) -> Option<Probe> {
    None
}

pub fn arp_blocking(_ip: Ipv4Addr) -> Option<[u8; 6]> {
    None
}
