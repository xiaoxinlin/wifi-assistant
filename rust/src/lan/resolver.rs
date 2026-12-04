//! Hostname discovery for a LAN address, by the three mechanisms that work
//! without any agent on the other side: reverse DNS, LLMNR and the NetBIOS
//! node-status query.

use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use tokio::net::UdpSocket;
use tokio::time::timeout;

use crate::lan::dns;
use crate::sys::LocalNet;

const LLMNR_GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 252);
const LLMNR_PORT: u16 = 5355;
const NETBIOS_NAME_SERVER: u16 = 137;

/// Names found for one address. Every field is optional.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hostnames {
    /// PTR record from the network's DNS servers (usually the router, which
    /// learns DHCP hostnames).
    pub ptr: Option<String>,
    /// LLMNR answer: Windows PCs and some NAS answer these.
    pub llmnr: Option<String>,
    /// NetBIOS computer name (`NAME<00>` unique).
    pub netbios: Option<String>,
    /// DNS hostname prefix announced through the `IS~` NetBIOS alias.
    pub dns_hint: Option<String>,
    /// NetBIOS workgroup / domain (`WORKGROUP<00>` group).
    pub workgroup: Option<String>,
}

impl Hostnames {
    /// Best display hostname, most specific source first.
    pub fn best(&self) -> Option<&str> {
        self.dns_hint
            .as_deref()
            .or(self.netbios.as_deref())
            .or(self.llmnr.as_deref())
            .or(self.ptr.as_deref())
    }
}

fn ptr_name(ip: Ipv4Addr) -> String {
    let [a, b, c, d] = ip.octets();
    format!("{d}.{c}.{b}.{a}.in-addr.arpa")
}

fn clean(name: &str) -> String {
    name.trim_end_matches('.').trim().to_owned()
}

async fn reverse_dns(ip: Ipv4Addr, nets: &[LocalNet]) -> Option<String> {
    let mut servers: Vec<Ipv4Addr> = Vec::new();
    for s in nets.iter().flat_map(|n| n.dns.iter().copied()) {
        if !servers.contains(&s) {
            servers.push(s);
        }
        if servers.len() == 2 {
            break;
        }
    }
    let name = ptr_name(ip);
    let replies = futures_util::future::join_all(servers.into_iter().map(|s| {
        dns::udp_query(
            SocketAddr::new(s.into(), 53),
            None,
            &name,
            dns::TYPE_PTR,
            400,
        )
    }))
    .await;
    for reply in replies.into_iter().flatten() {
        for answer in reply {
            if answer.rtype == dns::TYPE_PTR && !answer.data.is_empty() {
                return Some(clean(&answer.data));
            }
        }
    }
    None
}

async fn llmnr(ip: Ipv4Addr, nets: &[LocalNet]) -> Option<String> {
    let name = ptr_name(ip);
    let replies = futures_util::future::join_all(nets.iter().map(|net| async {
        let Ok(socket) = UdpSocket::bind((net.ipv4, 0)).await else {
            return None;
        };
        let id = dns::random_id();
        socket
            .send_to(
                &dns::encode_query(id, &name, dns::TYPE_PTR),
                (LLMNR_GROUP, LLMNR_PORT),
            )
            .await
            .ok()?;
        let mut buf = vec![0u8; 1500];
        let Ok(Ok((n, _))) = timeout(Duration::from_millis(600), socket.recv_from(&mut buf)).await
        else {
            return None;
        };
        let answers = dns::decode_answers(&buf[..n], id).ok()?;
        answers
            .into_iter()
            .find(|a| a.rtype == dns::TYPE_PTR && !a.data.is_empty())
            .map(|a| clean(&a.data))
    }))
    .await;
    replies.into_iter().flatten().next()
}

/// NetBIOS node-status request for the wildcard name (`*`), the packet
/// `nbtstat -A` sends.
fn nbstat_request(id: u16) -> Vec<u8> {
    let mut out = Vec::with_capacity(50);
    out.extend_from_slice(&id.to_be_bytes());
    out.extend_from_slice(&[0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
    // First-level encoded "*\0\0\0\0\0\0\0\0\0": nibbles shifted into letters.
    out.push(0x20);
    out.extend_from_slice(b"CKAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA");
    out.push(0x00);
    out.extend_from_slice(&[0x00, 0x21]); // NBSTAT
    out.extend_from_slice(&[0x00, 0x01]); // IN
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NbName {
    pub name: String,
    pub suffix: u8,
    pub group: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NbstatReply {
    pub names: Vec<NbName>,
    pub mac: [u8; 6],
}

/// Parses the answer section of a node-status reply.
pub fn parse_nbstat(buf: &[u8], want_id: u16) -> Result<NbstatReply, &'static str> {
    if buf.len() < 12 {
        return Err("short header");
    }
    if u16::from_be_bytes([buf[0], buf[1]]) != want_id {
        return Err("id mismatch");
    }
    if buf[2] & 0x80 == 0 {
        return Err("not a response");
    }
    if u16::from_be_bytes([buf[6], buf[7]]) == 0 {
        return Err("no names");
    }
    let mut pos = 12;
    // Question: 1 length byte, 32 encoded chars, terminator, type, class.
    if buf.get(pos) != Some(&0x20) {
        return Err("unexpected question");
    }
    pos += 1 + 32 + 1 + 4;
    // Answer name (same shape), type, class, ttl.
    if buf.get(pos) != Some(&0x20) {
        return Err("unexpected answer name");
    }
    pos += 1 + 32 + 1 + 2 + 2 + 4;
    let rdlen = usize::from(u16::from_be_bytes([
        *buf.get(pos).ok_or("truncated")?,
        *buf.get(pos + 1).ok_or("truncated")?,
    ]));
    pos += 2;
    let rdata = buf.get(pos..pos + rdlen).ok_or("truncated rdata")?;
    let count = *rdata.first().ok_or("empty rdata")? as usize;
    let mut names = Vec::with_capacity(count);
    let mut off = 1;
    for _ in 0..count {
        let entry = rdata.get(off..off + 18).ok_or("truncated name entry")?;
        let raw = &entry[..15];
        let end = raw.iter().position(|&b| b == 0 || b == b' ').unwrap_or(15);
        let flags = u16::from_be_bytes([entry[16], entry[17]]);
        names.push(NbName {
            name: String::from_utf8_lossy(&raw[..end]).into_owned(),
            suffix: entry[15],
            group: flags & 0x8000 != 0,
        });
        off += 18;
    }
    let mut mac = [0u8; 6];
    mac.copy_from_slice(rdata.get(off..off + 6).ok_or("truncated mac")?);
    Ok(NbstatReply { names, mac })
}

/// `(computer, dns_hint, workgroup)` extracted from a name table.
pub fn pick_names(reply: &NbstatReply) -> (Option<String>, Option<String>, Option<String>) {
    let mut computer = None;
    let mut dns_hint = None;
    let mut workgroup = None;
    for n in &reply.names {
        match (n.group, n.suffix, n.name.strip_prefix("IS~")) {
            (false, 0x00, Some(rest)) => dns_hint = dns_hint.or_else(|| Some(rest.to_owned())),
            (false, 0x00, None) => computer = computer.or_else(|| Some(n.name.clone())),
            (true, 0x00, None) if n.name != "__MSBROWSE__" => {
                workgroup = workgroup.or_else(|| Some(n.name.clone()))
            }
            _ => {}
        }
    }
    (computer, dns_hint, workgroup)
}

async fn netbios(ip: Ipv4Addr) -> Option<NbstatReply> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await.ok()?;
    let id = dns::random_id();
    socket
        .send_to(&nbstat_request(id), (ip, NETBIOS_NAME_SERVER))
        .await
        .ok()?;
    let mut buf = vec![0u8; 1500];
    let deadline = Duration::from_millis(700);
    loop {
        let Ok(Ok((n, from))) = timeout(deadline, socket.recv_from(&mut buf)).await else {
            return None;
        };
        if from.ip() != std::net::IpAddr::V4(ip) {
            continue;
        }
        return parse_nbstat(&buf[..n], id).ok();
    }
}

/// Runs all three lookups in parallel and merges the results.
pub async fn resolve(ip: Ipv4Addr, nets: &[LocalNet]) -> Hostnames {
    let (ptr, llmnr, nb) = tokio::join!(reverse_dns(ip, nets), llmnr(ip, nets), netbios(ip));
    let mut out = Hostnames {
        ptr,
        llmnr,
        ..Hostnames::default()
    };
    if let Some(reply) = nb {
        let (computer, dns_hint, workgroup) = pick_names(&reply);
        out.netbios = computer;
        out.dns_hint = dns_hint;
        out.workgroup = workgroup;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, suffix: u8, group: bool) -> [u8; 18] {
        let mut e = [b' '; 18];
        let bytes = name.as_bytes();
        e[..bytes.len().min(15)].copy_from_slice(&bytes[..bytes.len().min(15)]);
        e[15] = suffix;
        let flags: u16 = if group { 0x8000 } else { 0x0000 };
        e[16..].copy_from_slice(&flags.to_be_bytes());
        e
    }

    fn response(id: u16) -> Vec<u8> {
        let mut buf = nbstat_request(id);
        buf[2] = 0x80;
        buf[7] = 1;
        // answer name, type, class, ttl
        buf.extend_from_slice(&[0x20]);
        buf.extend_from_slice(b"CKAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA");
        buf.extend_from_slice(&[0x00, 0x00, 0x21, 0x00, 0x01, 0, 0, 0, 0]);
        let mut rdata = vec![4u8];
        rdata.extend_from_slice(&entry("DESKTOP-ABC123", 0x00, false));
        rdata.extend_from_slice(&entry("IS~DESKTOP-ABC12345", 0x00, false));
        rdata.extend_from_slice(&entry("WORKGROUP", 0x00, true));
        rdata.extend_from_slice(&entry("__MSBROWSE__", 0x01, true));
        rdata.extend_from_slice(&[0x74, 0x05, 0xA5, 0xD7, 0x91, 0xEC]);
        buf.extend_from_slice(&(rdata.len() as u16).to_be_bytes());
        buf.extend_from_slice(&rdata);
        buf
    }

    #[test]
    fn node_status_request_shape() {
        let packet = nbstat_request(0x0102);
        assert_eq!(&packet[..12], &[0x01, 0x02, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
        assert_eq!(packet[12], 0x20);
        assert_eq!(&packet[13..45], b"CKAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA");
        assert_eq!(&packet[45..], &[0x00, 0x00, 0x21, 0x00, 0x01]);
    }

    #[test]
    fn parses_name_table() {
        let reply = parse_nbstat(&response(9), 9).unwrap();
        assert_eq!(reply.mac, [0x74, 0x05, 0xA5, 0xD7, 0x91, 0xEC]);
        assert_eq!(reply.names.len(), 4);
        assert!(reply.names[0].name == "DESKTOP-ABC123" && !reply.names[0].group);
        let (computer, dns_hint, workgroup) = pick_names(&reply);
        assert_eq!(computer.as_deref(), Some("DESKTOP-ABC123"));
        // The name field holds 15 characters: "IS~" plus the first 12 of the host.
        assert_eq!(dns_hint.as_deref(), Some("DESKTOP-ABC1"));
        assert_eq!(workgroup.as_deref(), Some("WORKGROUP"));
    }

    #[test]
    fn rejects_other_transactions() {
        assert!(parse_nbstat(&response(9), 10).is_err());
    }

    #[test]
    fn best_prefers_specific_sources() {
        let h = Hostnames {
            ptr: Some("pc.lan".into()),
            llmnr: Some("pc".into()),
            netbios: Some("PC".into()),
            dns_hint: None,
            workgroup: None,
        };
        assert_eq!(h.best(), Some("PC"));
        assert_eq!(Hostnames::default().best(), None);
    }
}
