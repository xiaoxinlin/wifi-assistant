//! Platform hooks. Everything that needs a native API lives in the
//! per-platform submodule; `lan` only sees the neutral types below.
//!
//! Three of the modules are neutral, so their reading is tested everywhere:
//! [icmp] (echo requests as bytes), [netlink] (the kernel's tables as
//! messages) and [procfs] (the kernel's tables as files).

pub mod icmp;
#[cfg(any(target_os = "android", target_os = "linux"))]
mod linux;
pub mod netlink;
#[cfg(any(target_os = "android", target_os = "linux"))]
use linux as platform;
pub mod procfs;
#[cfg(not(any(windows, target_os = "android", target_os = "linux")))]
mod stub;
#[cfg(not(any(windows, target_os = "android", target_os = "linux")))]
use stub as platform;
#[cfg(windows)]
mod win;
#[cfg(windows)]
use win as platform;

/// Whether echo requests go out from a socket of this process's own; the
/// system's `ping` is the way otherwise.
pub fn own_echo() -> bool {
    platform::own_echo()
}

/// Remembers the DNS servers of the active network, for the platforms where
/// only the platform layer can learn them (Android). Elsewhere it does
/// nothing: the system tells by itself.
pub fn set_dns(servers: Vec<Ipv4Addr>) {
    platform::set_dns(servers)
}

use std::net::Ipv4Addr;

/// Kernel neighbour-cache state. Only `Reachable` counts as "present" when the
/// device did not answer ICMP: a `Stale` row may outlive the device by a while.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NeighborState {
    Unreachable,
    Incomplete,
    Probe,
    Delay,
    Stale,
    Reachable,
    Permanent,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Neighbor {
    pub ip: Ipv4Addr,
    pub mac: [u8; 6],
    pub state: NeighborState,
    pub if_index: u32,
}

/// One active IPv4 network of this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalNet {
    pub name: String,
    pub ipv4: Ipv4Addr,
    pub prefix: u8,
    pub gateway: Option<Ipv4Addr>,
    pub is_wifi: bool,
    pub if_index: u32,
    /// DNS servers configured on this adapter, in order.
    pub dns: Vec<Ipv4Addr>,
    pub mac: Option<[u8; 6]>,
}

pub fn format_mac(mac: &[u8]) -> String {
    mac.iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

/// Parses `AA:BB:CC:DD:EE:FF` (any of `:` `-` or no separator, any case).
pub fn parse_mac(text: &str) -> Option<[u8; 6]> {
    let hex: String = text
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if hex.len() != 12 {
        return None;
    }
    let mut out = [0u8; 6];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

/// Locally administered (randomised) address: bit 1 of the first octet.
pub fn is_randomized_mac(mac: [u8; 6]) -> bool {
    mac[0] & 0x02 != 0
}

/// Multicast or broadcast address.
pub fn is_multicast_mac(mac: [u8; 6]) -> bool {
    mac[0] & 0x01 != 0
}

pub fn local_nets() -> Result<Vec<LocalNet>, String> {
    platform::local_nets()
}

pub fn neighbors() -> Vec<Neighbor> {
    platform::neighbors()
}

/// Blocking ICMP echo; returns the round-trip time in milliseconds.
pub fn ping_blocking(ip: Ipv4Addr, timeout_ms: u32) -> Option<u32> {
    platform::ping_blocking(ip, timeout_ms)
}

/// Result of one ICMP echo request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EchoReply {
    pub rtt_ms: u32,
    /// Time-to-live left on the reply, a hint about how far away it came
    /// from.
    pub ttl: u8,
}

/// Blocking ICMP echo with a chosen TTL; `None` when no reply came back in
/// time.
pub fn echo_blocking(ip: Ipv4Addr, timeout_ms: u32, ttl: u8) -> Option<EchoReply> {
    platform::echo_blocking(ip, timeout_ms, ttl)
}

/// What an echo request sent with a low TTL brought back: the destination
/// answered, or a router on the way reported dropping it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Probe {
    /// The node that answered.
    pub from: Ipv4Addr,
    pub rtt_ms: u32,
    pub ttl: u8,
    /// The destination itself answered.
    pub reached: bool,
}

/// Blocking ICMP echo with a chosen TTL that also accepts the routers on the
/// way as answers; `None` when nothing came back in time.
pub fn probe_blocking(ip: Ipv4Addr, timeout_ms: u32, ttl: u8) -> Option<Probe> {
    platform::probe_blocking(ip, timeout_ms, ttl)
}

/// Blocking ARP resolution for one address; returns the MAC.
pub fn arp_blocking(ip: Ipv4Addr) -> Option<[u8; 6]> {
    platform::arp_blocking(ip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mac_in_common_notations() {
        let expected = Some([0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF]);
        assert_eq!(parse_mac("AA:BB:CC:DD:EE:FF"), expected);
        assert_eq!(parse_mac("aa-bb-cc-dd-ee-ff"), expected);
        assert_eq!(parse_mac("aabbccddeeff"), expected);
        assert_eq!(parse_mac("AA:BB:CC:DD:EE"), None);
        assert_eq!(parse_mac(""), None);
        assert_eq!(parse_mac("GG:BB:CC:DD:EE:FF"), None);
    }

    #[test]
    fn format_round_trips() {
        assert_eq!(
            format_mac(&[0x74, 0x05, 0xA5, 0xD7, 0x91, 0xEC]),
            "74:05:A5:D7:91:EC"
        );
    }

    #[test]
    fn randomised_and_multicast_flags() {
        assert!(!is_randomized_mac([0x74, 0, 0, 0, 0, 0]));
        assert!(is_randomized_mac([0x2A, 0x82, 0xC2, 0, 0, 0]));
        assert!(is_randomized_mac([0xE2, 0x9D, 0, 0, 0, 0]));
        assert!(is_multicast_mac([0x01, 0x00, 0x5E, 0, 0, 0]));
        assert!(is_multicast_mac([0xFF; 6]));
        assert!(!is_multicast_mac([0x74, 0x05, 0, 0, 0, 0]));
    }
}
