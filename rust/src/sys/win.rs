//! Windows platform hooks over the IP Helper API. Everything here works for a
//! standard user; nothing needs elevation.

use std::ffi::c_void;
use std::net::Ipv4Addr;
use std::ptr::null_mut;

use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, WIN32_ERROR};
use windows::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetAdaptersAddresses, GetIpForwardTable2, GetIpNetTable2, IcmpCloseHandle,
    IcmpCreateFile, IcmpSendEcho, SendARP, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_MULTICAST,
    ICMP_ECHO_REPLY, IP_ADAPTER_ADDRESSES_LH, IP_DEST_HOST_UNREACHABLE, IP_DEST_NET_UNREACHABLE,
    IP_DEST_PORT_UNREACHABLE, IP_DEST_PROT_UNREACHABLE, IP_OPTION_INFORMATION, IP_SUCCESS,
    IP_TTL_EXPIRED_REASSEM, IP_TTL_EXPIRED_TRANSIT, MIB_IPFORWARD_TABLE2, MIB_IPNET_TABLE2,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::{AF_INET, AF_UNSPEC, SOCKADDR, SOCKADDR_IN};

use super::{EchoReply, LocalNet, Neighbor, NeighborState, Probe};

// IANA ifType values; the windows crate does not name them.
const IF_TYPE_IEEE80211: u32 = 71;
const IF_TYPE_SOFTWARE_LOOPBACK: u32 = 24;
const IF_TYPE_TUNNEL: u32 = 131;

fn sockaddr_ipv4(sa: *const SOCKADDR) -> Option<Ipv4Addr> {
    if sa.is_null() || unsafe { (*sa).sa_family } != AF_INET {
        return None;
    }
    let sin = unsafe { &*(sa as *const SOCKADDR_IN) };
    let s_addr = unsafe { sin.sin_addr.S_un.S_addr };
    Some(Ipv4Addr::from(s_addr.to_ne_bytes()))
}

/// Network-order `IPAddr` value the IP Helper API expects for `Ipv4Addr`.
fn ipaddr_u32(ip: Ipv4Addr) -> u32 {
    u32::from_ne_bytes(ip.octets())
}

/// Calls `GetAdaptersAddresses` with a buffer grown until it fits, and lends
/// each adapter row to `visit` before the buffer is freed. Returns the Win32
/// error code when the call keeps failing.
unsafe fn with_adapters(mut visit: impl FnMut(&IP_ADAPTER_ADDRESSES_LH)) -> Result<(), u32> {
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST;
    let mut size: u32 = 0;
    let mut err: u32 = GetAdaptersAddresses(AF_UNSPEC.0 as u32, flags, None, None, &mut size);
    for _ in 0..3 {
        if err != ERROR_BUFFER_OVERFLOW.0 {
            break;
        }
        let mut buf = vec![0u8; size as usize + 1024];
        let head = buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH;
        err = GetAdaptersAddresses(AF_UNSPEC.0 as u32, flags, None, Some(head), &mut size);
        if err == 0 {
            let mut cur = head;
            while !cur.is_null() {
                visit(&*cur);
                cur = (*cur).Next;
            }
            return Ok(());
        }
    }
    Err(err)
}

/// `(if index, next hop)` of every IPv4 default route.
unsafe fn default_routes() -> Vec<(u32, Ipv4Addr)> {
    let mut table: *mut MIB_IPFORWARD_TABLE2 = null_mut();
    let err: WIN32_ERROR = GetIpForwardTable2(AF_INET, &mut table);
    if err.is_err() || table.is_null() {
        return Vec::new();
    }
    let t = &*table;
    let rows = t.Table.as_ptr();
    let mut out = Vec::new();
    for i in 0..t.NumEntries as usize {
        let row = &*rows.add(i);
        let dest = Ipv4Addr::from(
            row.DestinationPrefix
                .Prefix
                .Ipv4
                .sin_addr
                .S_un
                .S_addr
                .to_ne_bytes(),
        );
        let hop = Ipv4Addr::from(row.NextHop.Ipv4.sin_addr.S_un.S_addr.to_ne_bytes());
        if dest.is_unspecified() && row.DestinationPrefix.PrefixLength == 0 && !hop.is_unspecified()
        {
            out.push((row.InterfaceIndex, hop));
        }
    }
    FreeMibTable(table as *const c_void);
    out
}

pub fn local_nets() -> Result<Vec<LocalNet>, String> {
    unsafe {
        let routes = default_routes();
        let mut nets = Vec::new();
        with_adapters(|a| {
            if a.OperStatus != IfOperStatusUp {
                return;
            }
            // Loopback and tunnels never carry the LAN we want to scan.
            if a.IfType == IF_TYPE_SOFTWARE_LOOPBACK || a.IfType == IF_TYPE_TUNNEL {
                return;
            }
            let mut dns = Vec::new();
            let mut da = a.FirstDnsServerAddress;
            while !da.is_null() {
                let d = &*da;
                if let Some(ip) = sockaddr_ipv4(d.Address.lpSockaddr) {
                    dns.push(ip);
                }
                da = d.Next;
            }
            // First global IPv4 address of the adapter.
            let mut address = None;
            let mut ua = a.FirstUnicastAddress;
            while !ua.is_null() && address.is_none() {
                let u = &*ua;
                if let Some(ip) = sockaddr_ipv4(u.Address.lpSockaddr) {
                    if !ip.is_loopback() && !ip.is_link_local() {
                        address = Some((ip, u.OnLinkPrefixLength));
                    }
                }
                ua = u.Next;
            }
            let Some((ipv4, prefix)) = address else {
                return;
            };
            let if_index = a.Anonymous1.Anonymous.IfIndex;
            let mut mac = None;
            if a.PhysicalAddressLength == 6 {
                let mut m = [0u8; 6];
                m.copy_from_slice(&a.PhysicalAddress[..6]);
                mac = Some(m);
            }
            nets.push(LocalNet {
                name: a.FriendlyName.to_string().unwrap_or_default(),
                ipv4,
                prefix: prefix.min(32),
                gateway: routes
                    .iter()
                    .find(|(idx, _)| *idx == if_index)
                    .map(|(_, hop)| *hop),
                is_wifi: a.IfType == IF_TYPE_IEEE80211,
                if_index,
                dns,
                mac,
            });
        })
        .map_err(|err| format!("GetAdaptersAddresses 失败，错误码 {err}"))?;
        // Networks with a default route first: they are the ones with a real
        // gateway to report.
        nets.sort_by_key(|n| n.gateway.is_none());
        Ok(nets)
    }
}

fn neighbor_state(raw: i32) -> NeighborState {
    match raw {
        0 => NeighborState::Unreachable,
        1 => NeighborState::Incomplete,
        2 => NeighborState::Probe,
        3 => NeighborState::Delay,
        4 => NeighborState::Stale,
        5 => NeighborState::Reachable,
        6 => NeighborState::Permanent,
        _ => NeighborState::Other,
    }
}

pub fn neighbors() -> Vec<Neighbor> {
    unsafe {
        let mut table: *mut MIB_IPNET_TABLE2 = null_mut();
        if GetIpNetTable2(AF_INET, &mut table).is_err() || table.is_null() {
            return Vec::new();
        }
        let t = &*table;
        let rows = t.Table.as_ptr();
        let mut out = Vec::new();
        for i in 0..t.NumEntries as usize {
            let row = &*rows.add(i);
            if row.PhysicalAddressLength != 6 {
                continue;
            }
            let mut mac = [0u8; 6];
            mac.copy_from_slice(&row.PhysicalAddress[..6]);
            out.push(Neighbor {
                ip: Ipv4Addr::from(row.Address.Ipv4.sin_addr.S_un.S_addr.to_ne_bytes()),
                mac,
                state: neighbor_state(row.State.0),
                if_index: row.InterfaceIndex,
            });
        }
        FreeMibTable(table as *const c_void);
        out
    }
}

pub fn ping_blocking(ip: Ipv4Addr, timeout_ms: u32) -> Option<u32> {
    echo_blocking(ip, timeout_ms, 64).map(|reply| reply.rtt_ms)
}

/// One `IcmpSendEcho` call, blocking for at most `timeout_ms`.
fn send_echo(ip: Ipv4Addr, timeout_ms: u32, ttl: u8) -> Option<(u32, u32, u32, u8)> {
    unsafe {
        let handle = IcmpCreateFile().ok()?;
        let data = [0xABu8; 32];
        // One reply slot is sizeof(ICMP_ECHO_REPLY) + 8 bytes of ICMP data.
        let slot = std::mem::size_of::<ICMP_ECHO_REPLY>() + 8;
        let mut buf = vec![0u8; slot * 2 + data.len()];
        let options = IP_OPTION_INFORMATION {
            Ttl: ttl,
            Tos: 0,
            Flags: 0,
            OptionsSize: 0,
            OptionsData: null_mut(),
        };
        let sent = std::time::Instant::now();
        let n = IcmpSendEcho(
            handle,
            ipaddr_u32(ip),
            data.as_ptr() as *const c_void,
            data.len() as u16,
            Some(&options),
            buf.as_mut_ptr() as *mut c_void,
            buf.len() as u32,
            timeout_ms,
        );
        let _ = IcmpCloseHandle(handle);
        if n == 0 {
            return None;
        }
        let reply = &*(buf.as_ptr() as *const ICMP_ECHO_REPLY);
        // Some drivers report 0; fall back to the measured time so the value
        // is never a fake "0 ms".
        let rtt_ms = if reply.RoundTripTime == 0 {
            sent.elapsed().as_millis().min(u128::from(u32::MAX)) as u32
        } else {
            reply.RoundTripTime
        };
        Some((reply.Status, reply.Address, rtt_ms, reply.Options.Ttl))
    }
}

pub fn echo_blocking(ip: Ipv4Addr, timeout_ms: u32, ttl: u8) -> Option<EchoReply> {
    probe_blocking(ip, timeout_ms, ttl)
        .filter(|probe| probe.reached)
        .map(|probe| EchoReply {
            rtt_ms: probe.rtt_ms,
            ttl: probe.ttl,
        })
}

pub fn probe_blocking(ip: Ipv4Addr, timeout_ms: u32, ttl: u8) -> Option<Probe> {
    let (status, address, rtt_ms, ttl) = send_echo(ip, timeout_ms, ttl)?;
    let reached = status == IP_SUCCESS;
    // An unreachable report names its reporter in `Address`, like a router
    // dropping the probe for lack of TTL does.
    let answered = reached
        || matches!(
            status,
            IP_TTL_EXPIRED_TRANSIT
                | IP_TTL_EXPIRED_REASSEM
                | IP_DEST_NET_UNREACHABLE
                | IP_DEST_HOST_UNREACHABLE
                | IP_DEST_PROT_UNREACHABLE
                | IP_DEST_PORT_UNREACHABLE
        );
    answered.then(|| Probe {
        from: if reached {
            ip
        } else {
            Ipv4Addr::from(address.to_ne_bytes())
        },
        rtt_ms,
        ttl,
        reached,
    })
}

pub fn arp_blocking(ip: Ipv4Addr) -> Option<[u8; 6]> {
    unsafe {
        let mut phys = [0u8; 8];
        let mut len = phys.len() as u32;
        let rc = SendARP(
            ipaddr_u32(ip),
            0,
            phys.as_mut_ptr() as *mut c_void,
            &mut len,
        );
        if rc != 0 || len != 6 {
            return None;
        }
        let mut mac = [0u8; 6];
        mac.copy_from_slice(&phys[..6]);
        Some(mac)
    }
}

/// The IP Helper API sends echo requests for any user.
pub fn own_echo() -> bool {
    true
}

/// Every adapter says which DNS servers it uses; there is nothing to be told.
pub fn set_dns(_servers: Vec<Ipv4Addr>) {}
