//! Subnet arithmetic: which addresses a sweep has to probe.

use std::collections::HashSet;
use std::net::Ipv4Addr;

use crate::sys::LocalNet;

/// Upper bound on addresses probed in one sweep.
pub const MAX_TARGETS: usize = 4096;

pub fn mask(prefix: u8) -> u32 {
    if prefix == 0 {
        0
    } else {
        u32::MAX << (32 - u32::from(prefix.min(32)))
    }
}

/// Host addresses of `net/prefix`: everything except network and broadcast.
/// A /31 or /32 has no reserved addresses.
pub fn host_addresses(net: Ipv4Addr, prefix: u8) -> Vec<Ipv4Addr> {
    let prefix = prefix.min(32);
    let base = u32::from(net) & mask(prefix);
    let count = 1u64 << (32 - u64::from(prefix));
    let hosts: u64 = if prefix >= 31 { count } else { count - 2 };
    let first = if prefix >= 31 { 0 } else { 1 };
    (first..first + hosts)
        .filter_map(|i| u32::try_from(base as u64 + i).ok())
        .map(Ipv4Addr::from)
        .collect()
}

/// The `/22` around `ip`, used when the real subnet is too large to sweep.
fn clipped(net: Ipv4Addr) -> (Ipv4Addr, u8) {
    (Ipv4Addr::from(u32::from(net) & mask(22)), 22)
}

/// Merged, deduplicated list of addresses to probe across all active networks,
/// with this machine's own addresses removed. Returns the list and a human
/// label of what was covered.
pub fn collect_targets(nets: &[LocalNet], self_ips: &HashSet<Ipv4Addr>) -> (Vec<Ipv4Addr>, String) {
    let first = &nets[0];
    let label = format!(
        "{}/{}",
        Ipv4Addr::from(u32::from(first.ipv4) & mask(first.prefix)),
        first.prefix
    );

    let mut scopes: Vec<(Ipv4Addr, u8)> = nets.iter().map(|n| (n.ipv4, n.prefix)).collect();
    let total: usize = scopes
        .iter()
        .map(|(ip, p)| host_addresses(*ip, *p).len())
        .sum();
    let label = if total > MAX_TARGETS {
        scopes = vec![clipped(first.ipv4)];
        format!(
            "{}/22（子网过大，仅扫描这一段）",
            Ipv4Addr::from(u32::from(first.ipv4) & mask(22))
        )
    } else {
        label
    };

    let mut set: HashSet<Ipv4Addr> = HashSet::new();
    for (ip, p) in scopes {
        set.extend(host_addresses(ip, p));
    }
    set.retain(|ip| !self_ips.contains(ip));
    let mut targets: Vec<Ipv4Addr> = set.into_iter().collect();
    targets.sort();
    (targets, label)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> Ipv4Addr {
        s.parse().unwrap()
    }

    #[test]
    fn masks() {
        assert_eq!(mask(0), 0);
        assert_eq!(mask(24), 0xFFFF_FF00);
        assert_eq!(mask(32), u32::MAX);
        assert_eq!(mask(64), u32::MAX, "prefix above 32 is clamped");
    }

    #[test]
    fn class_c_has_254_hosts() {
        let hosts = host_addresses(ip("192.168.1.57"), 24);
        assert_eq!(hosts.len(), 254);
        assert_eq!(hosts[0], ip("192.168.1.1"));
        assert_eq!(hosts[253], ip("192.168.1.254"));
    }

    #[test]
    fn host_bits_are_masked_off() {
        assert_eq!(host_addresses(ip("10.1.2.200"), 30)[0], ip("10.1.2.201"));
        assert_eq!(host_addresses(ip("10.1.2.200"), 16).len(), 65_534);
    }

    #[test]
    fn point_to_point_and_host_routes_keep_both_ends() {
        assert_eq!(host_addresses(ip("10.0.0.0"), 31).len(), 2);
        assert_eq!(host_addresses(ip("10.0.0.5"), 32), vec![ip("10.0.0.5")]);
    }

    #[test]
    fn targets_are_deduplicated_and_exclude_self() {
        let nets = vec![
            LocalNet {
                name: "以太网".into(),
                ipv4: ip("192.168.1.102"),
                prefix: 24,
                gateway: Some(ip("192.168.1.1")),
                is_wifi: false,
                if_index: 8,
                dns: vec![],
                mac: None,
            },
            LocalNet {
                name: "WLAN".into(),
                ipv4: ip("192.168.1.103"),
                prefix: 24,
                gateway: Some(ip("192.168.1.1")),
                is_wifi: true,
                if_index: 18,
                dns: vec![],
                mac: None,
            },
        ];
        let self_ips: HashSet<Ipv4Addr> = nets.iter().map(|n| n.ipv4).collect();
        let (targets, label) = collect_targets(&nets, &self_ips);
        assert_eq!(label, "192.168.1.0/24");
        assert_eq!(
            targets.len(),
            252,
            "254 hosts minus the two local addresses"
        );
        assert!(!targets.contains(&ip("192.168.1.102")));
        assert!(!targets.contains(&ip("192.168.1.103")));
        assert!(targets.contains(&ip("192.168.1.1")));
        assert!(targets.windows(2).all(|w| w[0] < w[1]), "sorted");
    }

    #[test]
    fn huge_subnet_is_clipped() {
        let nets = vec![LocalNet {
            name: "eth0".into(),
            ipv4: ip("10.20.30.40"),
            prefix: 16,
            gateway: None,
            is_wifi: false,
            if_index: 1,
            dns: vec![],
            mac: None,
        }];
        let (targets, label) = collect_targets(&nets, &HashSet::new());
        assert!(label.starts_with("10.20.28.0/22"));
        assert_eq!(targets.len(), 1022, "a /22 has 1022 usable hosts");
        assert!(targets.iter().all(|ip| ip.octets()[0] == 10
            && ip.octets()[1] == 20
            && (28..=31).contains(&ip.octets()[2])));
    }
}
