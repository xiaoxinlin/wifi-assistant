//! Turning what the user typed into an address to probe.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs};

/// The IPv4 address to probe for a host: an address literal, or the first
/// IPv4 address the name resolves to. IPv6 is refused with a clear message,
/// because the ICMP path only speaks IPv4.
pub fn resolve_ipv4(host: &str) -> Result<Ipv4Addr, String> {
    match resolve_ip(host)? {
        IpAddr::V4(v4) => Ok(v4),
        IpAddr::V6(_) => Err("暂不支持 IPv6 地址".to_owned()),
    }
}

/// An address literal (bracketed IPv6 included), or the first address the
/// name resolves to, IPv4 preferred.
pub fn resolve_ip(host: &str) -> Result<IpAddr, String> {
    let host = host.trim();
    if host.is_empty() {
        return Err("请输入主机名或 IP 地址".to_owned());
    }
    let unbracketed = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = unbracketed.parse::<IpAddr>() {
        return Ok(ip);
    }
    let addrs: Vec<SocketAddr> = (host, 0)
        .to_socket_addrs()
        .map_err(|_| format!("无法解析主机名 {host}"))?
        .collect();
    let v4 = addrs
        .iter()
        .map(|a| a.ip())
        .find(|ip| matches!(ip, IpAddr::V4(_)));
    v4.or_else(|| addrs.first().map(|a| a.ip()))
        .ok_or_else(|| format!("{host} 没有解析到任何地址"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv6Addr;

    #[test]
    fn literals_go_through_as_typed() {
        assert_eq!(
            resolve_ip("192.168.1.1"),
            Ok(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 1)))
        );
        assert_eq!(
            resolve_ip(" 192.168.1.1 "),
            Ok(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 1)))
        );
        assert_eq!(
            resolve_ipv4("192.168.1.1"),
            Ok(Ipv4Addr::new(192, 168, 1, 1))
        );
        let v6 = IpAddr::V6(Ipv6Addr::LOCALHOST);
        assert_eq!(resolve_ip("[::1]"), Ok(v6));
        assert_eq!(resolve_ipv4("::1"), Err("暂不支持 IPv6 地址".to_owned()));
    }

    #[test]
    fn bad_input_is_an_error_not_a_panic() {
        assert!(resolve_ip("").unwrap_err().contains("请输入"));
        assert!(resolve_ipv4("").is_err());
        // `.invalid` can never resolve.
        assert!(resolve_ipv4("no-such-host.invalid")
            .unwrap_err()
            .contains("无法解析"));
    }
}
