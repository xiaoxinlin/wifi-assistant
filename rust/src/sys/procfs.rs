//! The network tables the kernel shows under `/proc/net`: the routing table
//! and the ARP cache. Linux and Android have the same files; the netlink
//! route gives the same facts in a finer form, so these are the fallback.
//! Nothing here touches the system, so it is tested everywhere.

use std::net::Ipv4Addr;

use super::NeighborState;

/// `(interface, gateway)` of the IPv4 default routes, by increasing metric.
/// Rows of a default route without a gateway ("default dev wlan0") are left
/// out: there is nobody there to report.
pub fn default_routes(text: &str) -> Vec<(String, Ipv4Addr)> {
    // Iface Destination Gateway Flags RefCnt Use Metric Mask MTU Window IRTT
    let mut rows = Vec::new();
    for (_line, fields) in rows_of(text, 8).skip(1) {
        if fields[1] != "00000000" {
            continue;
        }
        let Some(gateway) = address_written_backwards(fields[2]) else {
            continue;
        };
        if gateway.is_unspecified() {
            continue;
        }
        let metric: u32 = fields[6].parse().unwrap_or(u32::MAX);
        rows.push((fields[0].to_owned(), gateway, metric));
    }
    rows.sort_by_key(|(_, _, metric)| *metric);
    rows.into_iter()
        .map(|(interface, gateway, _)| (interface, gateway))
        .collect()
}

/// `0101A8C0`: the bytes of an address with the last one first, the way
/// `/proc/net/route` writes them.
pub fn address_written_backwards(text: &str) -> Option<Ipv4Addr> {
    if text.len() != 8 {
        return None;
    }
    let mut bytes = [0u8; 4];
    for (i, slot) in bytes.iter_mut().enumerate() {
        let at = 6 - 2 * i;
        *slot = u8::from_str_radix(&text[at..at + 2], 16).ok()?;
    }
    Some(Ipv4Addr::from(bytes))
}

/// A device in the ARP cache.
pub struct ArpRow {
    pub ip: Ipv4Addr,
    pub mac: [u8; 6],
    pub state: NeighborState,
    pub interface: String,
}

/// The ARP cache as `/proc/net/arp` shows it, without the rows that are
/// still waiting for an answer. The file does not tell a fresh entry from a
/// stale one, so every completed row counts as `Reachable`.
pub fn arp(text: &str) -> Vec<ArpRow> {
    // IP address HW type Flags HW address Mask Device
    let mut out = Vec::new();
    for (_, fields) in rows_of(text, 6).skip(1) {
        let Ok(ip) = fields[0].parse::<Ipv4Addr>() else {
            continue;
        };
        // 0x2: ATF_COM, the hardware address is known.
        if fields[2] != "0x2" {
            continue;
        }
        let Some(mac) = super::parse_mac(fields[3]) else {
            continue;
        };
        if mac == [0u8; 6] {
            continue;
        }
        out.push(ArpRow {
            ip,
            mac,
            state: NeighborState::Reachable,
            interface: fields[5].to_owned(),
        });
    }
    out
}

/// Every line split into at least `least` fields, with the line's position.
fn rows_of(text: &str, least: usize) -> impl Iterator<Item = (usize, Vec<&str>)> {
    text.lines()
        .enumerate()
        .map(|(i, line)| (i, line.split_whitespace().collect::<Vec<_>>()))
        .filter(move |(_, fields)| fields.len() >= least)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROUTE: &str =
        "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\n\
                         wlan0\t0001A8C0\t00000000\t0001\t0\t0\t0\t00FFFFFF\t0\t0\t0\n\
                         wlan0\t00000000\t0101A8C0\t0003\t0\t0\t1000\t00000000\t0\t0\t0\n\
                         dummy0\t00000000\t0A0A0A0A\t0003\t0\t0\t600\t00000000\t0\t0\t0\n\
                         rmnet_data0\t00000000\t00000000\t0001\t0\t0\t0\t00000000\t0\t0\t0\n";

    const ARP: &str = "IP address       HW type     Flags       HW address            Mask     Device\n\
                       192.168.1.1      0x1         0x2         74:05:a5:d7:91:ec     *        wlan0\n\
                       192.168.1.5      0x1         0x0         00:00:00:00:00:00     *        wlan0\n\
                       192.168.1.9      0x1         0x2         aa:00:00:00:00:09     *        wlan0\n";

    #[test]
    fn default_routes_come_by_metric_and_skip_the_gatewayless() {
        let routes = default_routes(ROUTE);
        assert_eq!(
            routes,
            [
                ("dummy0".to_owned(), Ipv4Addr::new(10, 10, 10, 10)),
                ("wlan0".to_owned(), Ipv4Addr::new(192, 168, 1, 1)),
            ]
        );
        assert!(default_routes("").is_empty());
    }

    #[test]
    fn an_address_is_read_backwards() {
        assert_eq!(
            address_written_backwards("0101A8C0"),
            Some(Ipv4Addr::new(192, 168, 1, 1))
        );
        assert_eq!(address_written_backwards("0101A8"), None);
        assert_eq!(address_written_backwards("0101A8GG"), None);
    }

    #[test]
    fn the_arp_cache_keeps_what_has_an_address() {
        let rows = arp(ARP);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].ip, Ipv4Addr::new(192, 168, 1, 1));
        assert_eq!(rows[0].mac, [0x74, 0x05, 0xA5, 0xD7, 0x91, 0xEC]);
        assert_eq!(rows[0].state, NeighborState::Reachable);
        assert_eq!(rows[0].interface, "wlan0");
        assert_eq!(rows[1].ip, Ipv4Addr::new(192, 168, 1, 9));
    }
}
