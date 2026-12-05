//! Minimal DNS wire codec: enough to send a query and read the answers of a
//! few record types. The DNS tool (later milestone) builds on this.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use tokio::net::UdpSocket;
use tokio::time::timeout;

pub const TYPE_A: u16 = 1;
pub const TYPE_CNAME: u16 = 5;
pub const TYPE_PTR: u16 = 12;
pub const TYPE_MX: u16 = 15;
pub const TYPE_TXT: u16 = 16;
pub const TYPE_AAAA: u16 = 28;
pub const TYPE_SRV: u16 = 33;
const CLASS_IN: u16 = 1;

const MAX_JUMPS: usize = 32;
const MAX_LABEL: usize = 63;

/// A random transaction id per query, so unsolicited replies do not match.
pub fn random_id() -> u16 {
    RandomState::new().build_hasher().finish() as u16
}

/// Appends a dotted name as a sequence of length-prefixed labels.
pub fn encode_name(name: &str, out: &mut Vec<u8>) {
    for label in name.trim_end_matches('.').split('.') {
        let bytes = label.as_bytes();
        if bytes.is_empty() {
            continue;
        }
        out.push(bytes.len().min(MAX_LABEL) as u8);
        out.extend_from_slice(&bytes[..bytes.len().min(MAX_LABEL)]);
    }
    out.push(0);
}

/// Standard query header with one question.
pub fn encode_query(id: u16, name: &str, qtype: u16) -> Vec<u8> {
    let mut out = Vec::with_capacity(name.len() + 18);
    out.extend_from_slice(&id.to_be_bytes());
    out.extend_from_slice(&[0, 0]); // flags: recursion not desired
    out.extend_from_slice(&[0, 1]); // questions
    out.extend_from_slice(&[0, 0, 0, 0, 0, 0]); // answers, authority, additional
    encode_name(name, &mut out);
    out.extend_from_slice(&qtype.to_be_bytes());
    out.extend_from_slice(&CLASS_IN.to_be_bytes());
    out
}

/// Reads a (possibly compressed) name. Returns the name and the offset just
/// past the name in the original stream.
pub fn decode_name(buf: &[u8], start: usize) -> Result<(String, usize), &'static str> {
    let mut labels: Vec<String> = Vec::new();
    let mut pos = start;
    let mut end: Option<usize> = None;
    let mut jumps = 0;
    loop {
        let len = *buf.get(pos).ok_or("name out of bounds")? as usize;
        if len == 0 {
            return Ok((labels.join("."), end.unwrap_or(pos + 1)));
        }
        if len & 0xC0 == 0xC0 {
            let low = *buf.get(pos + 1).ok_or("truncated pointer")? as usize;
            if end.is_none() {
                end = Some(pos + 2);
            }
            pos = ((len & 0x3F) << 8) | low;
            jumps += 1;
            if jumps > MAX_JUMPS {
                return Err("pointer loop");
            }
            continue;
        }
        if len > MAX_LABEL {
            return Err("bad label length");
        }
        let label = buf
            .get(pos + 1..pos + 1 + len)
            .ok_or("label out of bounds")?;
        labels.push(String::from_utf8_lossy(label).into_owned());
        pos += 1 + len;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    /// Owner name of the record.
    pub name: String,
    pub rtype: u16,
    /// Seconds the record may be cached.
    pub ttl: u32,
    /// Record data rendered as text: a name, an address, or TXT content.
    pub data: String,
}

/// Renders one record's RDATA for the types this app cares about.
fn render_rdata(rtype: u16, buf: &[u8], rdata: &[u8]) -> Result<String, &'static str> {
    Ok(match rtype {
        TYPE_PTR | TYPE_CNAME => {
            decode_name(buf, rdata.as_ptr() as usize - buf.as_ptr() as usize)?.0
        }
        TYPE_A => match rdata {
            [a, b, c, d] => Ipv4Addr::new(*a, *b, *c, *d).to_string(),
            _ => return Err("bad A record"),
        },
        TYPE_AAAA => match <[u8; 16]>::try_from(rdata) {
            Ok(bytes) => std::net::Ipv6Addr::from(bytes).to_string(),
            Err(_) => return Err("bad AAAA record"),
        },
        TYPE_TXT => {
            // Character-strings: one length byte followed by that many bytes.
            let mut text = String::new();
            let mut off = 0;
            while off < rdata.len() {
                let end = (off + 1 + usize::from(rdata[off])).min(rdata.len());
                text.push_str(&String::from_utf8_lossy(&rdata[(off + 1).min(end)..end]));
                off = end.max(off + 1);
            }
            text
        }
        TYPE_MX => {
            if rdata.len() < 3 {
                return Err("bad MX record");
            }
            let name = decode_name(buf, rdata.as_ptr() as usize - buf.as_ptr() as usize + 2)?.0;
            format!("{} {}", u16::from_be_bytes([rdata[0], rdata[1]]), name)
        }
        TYPE_SRV => {
            if rdata.len() < 7 {
                return Err("bad SRV record");
            }
            let base = rdata.as_ptr() as usize - buf.as_ptr() as usize;
            let port = u16::from_be_bytes([rdata[4], rdata[5]]);
            format!("{port} {}", decode_name(buf, base + 6)?.0)
        }
        _ => rdata.iter().map(|b| format!("{b:02x}")).collect(),
    })
}

/// Parses the answer section of a response with the expected id.
pub fn decode_answers(buf: &[u8], want_id: u16) -> Result<Vec<Answer>, &'static str> {
    if buf.len() < 12 {
        return Err("short header");
    }
    let id = u16::from_be_bytes([buf[0], buf[1]]);
    if id != want_id {
        return Err("id mismatch");
    }
    let flags = u16::from_be_bytes([buf[2], buf[3]]);
    if flags & 0x8000 == 0 {
        return Err("not a response");
    }
    let questions = usize::from(u16::from_be_bytes([buf[4], buf[5]]));
    let answers = usize::from(u16::from_be_bytes([buf[6], buf[7]]));
    let mut pos = 12;
    for _ in 0..questions {
        let (_, next) = decode_name(buf, pos)?;
        pos = next + 4;
    }
    let mut out = Vec::with_capacity(answers);
    for _ in 0..answers {
        let (name, next) = decode_name(buf, pos)?;
        pos = next;
        let header = buf.get(pos..pos + 10).ok_or("truncated record")?;
        let rtype = u16::from_be_bytes([header[0], header[1]]);
        let ttl = u32::from_be_bytes([header[4], header[5], header[6], header[7]]);
        let rdlen = usize::from(u16::from_be_bytes([header[8], header[9]]));
        pos += 10;
        let rdata = buf.get(pos..pos + rdlen).ok_or("truncated rdata")?;
        out.push(Answer {
            name,
            rtype,
            ttl,
            data: render_rdata(rtype, buf, rdata)?,
        });
        pos += rdlen;
    }
    Ok(out)
}

/// Sends one UDP query and waits for the matching reply.
pub async fn udp_query(
    server: SocketAddr,
    local: Option<IpAddr>,
    name: &str,
    qtype: u16,
    timeout_ms: u64,
) -> Option<Vec<Answer>> {
    let bind = SocketAddr::new(local.unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED)), 0);
    let socket = UdpSocket::bind(bind).await.ok()?;
    let id = random_id();
    socket
        .send_to(&encode_query(id, name, qtype), server)
        .await
        .ok()?;
    let mut buf = vec![0u8; 4096];
    let deadline = Duration::from_millis(timeout_ms);
    loop {
        let Ok(Ok((n, _from))) = timeout(deadline, socket.recv_from(&mut buf)).await else {
            return None;
        };
        // Ignore unrelated datagrams and keep waiting until the deadline.
        if let Ok(answers) = decode_answers(&buf[..n], id) {
            return Some(answers);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_encoding() {
        let packet = encode_query(0x1234, "1.1.168.192.in-addr.arpa", TYPE_PTR);
        assert_eq!(&packet[..12], &[0x12, 0x34, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
        let mut name = Vec::new();
        encode_name("1.1.168.192.in-addr.arpa", &mut name);
        assert_eq!(&packet[12..12 + name.len()], &name[..]);
        assert_eq!(&packet[12 + name.len()..], &[0, 0x0C, 0, 1]);
    }

    #[test]
    fn trailing_dot_is_ignored() {
        let mut a = Vec::new();
        let mut b = Vec::new();
        encode_name("example.com", &mut a);
        encode_name("example.com.", &mut b);
        assert_eq!(a, b);
    }

    /// Builds a response by hand: a question and one PTR answer whose name
    /// points back into the question (compression).
    fn ptr_response(id: u16) -> Vec<u8> {
        let mut buf = encode_query(id, "4.3.2.1.in-addr.arpa", TYPE_PTR);
        let qname_start = 12;
        buf[2] = 0x80; // response
        buf[7] = 1; // one answer
        buf.extend_from_slice(&[0xC0, qname_start as u8]);
        buf.extend_from_slice(&TYPE_PTR.to_be_bytes());
        buf.extend_from_slice(&CLASS_IN.to_be_bytes());
        buf.extend_from_slice(&[0, 0, 0x01, 0x2C]); // ttl 300
        let mut target = Vec::new();
        encode_name("host.example", &mut target);
        buf.extend_from_slice(&(target.len() as u16).to_be_bytes());
        buf.extend_from_slice(&target);
        buf
    }

    #[test]
    fn decodes_ptr_answer_with_compressed_name() {
        let buf = ptr_response(0xBEEF);
        let answers = decode_answers(&buf, 0xBEEF).unwrap();
        let answer = &answers[0];
        assert_eq!(answer.rtype, TYPE_PTR);
        assert_eq!(answer.data, "host.example");
    }

    #[test]
    fn rejects_wrong_id_and_non_response() {
        assert_eq!(decode_answers(&ptr_response(1), 2), Err("id mismatch"));
        let mut buf = ptr_response(1);
        buf[2] = 0;
        assert_eq!(decode_answers(&buf, 1), Err("not a response"));
    }

    #[test]
    fn pointer_loop_is_detected() {
        let buf = vec![0xC0, 0];
        assert!(decode_name(&buf, 0).is_err());
    }

    #[test]
    fn renders_a_and_txt() {
        let mut buf = encode_query(7, "x.example", TYPE_A);
        buf[2] = 0x80;
        buf[7] = 2;
        for (rtype, rdata) in [
            (TYPE_A, vec![192u8, 168, 1, 10]),
            (TYPE_TXT, vec![5u8, b'h', b'e', b'l', b'l', b'o']),
        ] {
            buf.extend_from_slice(&[0xC0, 12]);
            buf.extend_from_slice(&rtype.to_be_bytes());
            buf.extend_from_slice(&CLASS_IN.to_be_bytes());
            buf.extend_from_slice(&[0, 0, 0, 60]);
            buf.extend_from_slice(&(rdata.len() as u16).to_be_bytes());
            buf.extend_from_slice(&rdata);
        }
        let answers = decode_answers(&buf, 7).unwrap();
        assert_eq!(answers[0].data, "192.168.1.10");
        assert_eq!(answers[1].data, "hello");
        assert_eq!(
            answers[0].name, "x.example",
            "owner name follows the pointer"
        );
        assert_eq!(answers[0].ttl, 60);
    }
}
