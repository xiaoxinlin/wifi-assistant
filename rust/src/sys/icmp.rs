//! ICMP echo requests, and what comes back to them, as bytes: what goes out
//! is built here and what comes in is read here. The socket that carries
//! them is the platform's (`linux` for Android); the reading is tested
//! everywhere.

use std::net::Ipv4Addr;

/// What every request carries, 32 bytes like the ping of Windows.
const DATA: [u8; 32] = [0xAB; 32];

/// An echo request, ready to send. `id` and `seq` tell its replies apart
/// from those of other requests.
pub fn request(id: u16, seq: u16) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + DATA.len());
    // Type 8 is "echo request".
    out.extend_from_slice(&[8, 0, 0, 0]);
    out.extend_from_slice(&id.to_be_bytes());
    out.extend_from_slice(&seq.to_be_bytes());
    out.extend_from_slice(&DATA);
    let checksum = checksum(&out).to_be_bytes();
    out[2..4].copy_from_slice(&checksum);
    out
}

/// The Internet checksum of `bytes`, as an ICMP header carries it.
pub fn checksum(bytes: &[u8]) -> u16 {
    let mut sum = 0u32;
    for pair in bytes.chunks(2) {
        let high = u32::from(pair[0]) << 8;
        let low = pair.get(1).map_or(0, |&byte| u32::from(byte));
        sum += high | low;
    }
    while sum >> 16 != 0 {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    !(sum as u16)
}

/// What a datagram received for a request says.
#[derive(Debug, PartialEq, Eq)]
pub struct Answer {
    /// The node that sent it.
    pub from: Ipv4Addr,
    /// The destination itself answered the echo. `false` for a router's
    /// report on the way: that the request ran out of time to live, or that
    /// nobody answers at the destination.
    pub reached: bool,
}

/// Reads a datagram of a raw socket, which starts with the IPv4 header, that
/// came back for the echo request sent to `target` with `id` and `seq`: the
/// socket hands over every ICMP message that arrives. `None` when the
/// datagram is about anything else.
pub fn headed(datagram: &[u8], target: Ipv4Addr, id: u16, seq: u16) -> Option<Answer> {
    let outer = ip(datagram)?;
    if outer.protocol != 1 {
        return None;
    }
    about(outer.rest, target, Some(id), seq).map(|reached| Answer {
        from: outer.source,
        reached,
    })
}

/// Reads a datagram of an ICMP datagram socket, which starts with the ICMP
/// message and is known to belong to the socket, so its id is the kernel's
/// own and is not compared. `source` is who the socket says sent it.
pub fn bare(message: &[u8], source: Ipv4Addr, target: Ipv4Addr, seq: u16) -> Option<Answer> {
    about(message, target, None, seq).map(|reached| Answer {
        from: source,
        reached,
    })
}

/// What an ICMP `message` says about the echo request number `seq` that went
/// to `target`: whether the destination answered. `id` is compared when
/// given. `None` when the message is about something else.
fn about(message: &[u8], target: Ipv4Addr, id: Option<u16>, seq: u16) -> Option<bool> {
    let mine = |echo: &[u8]| {
        echo.len() >= 8
            && u16::from_be_bytes([echo[6], echo[7]]) == seq
            && id.is_none_or(|id| u16::from_be_bytes([echo[4], echo[5]]) == id)
    };
    match message.first()? {
        // Echo reply.
        0 if mine(message) => Some(true),
        // A report about a datagram on its way: it carries the start of the
        // datagram it is about, the IP header and 8 bytes after it.
        3 | 4 | 5 | 11 => {
            let inner = ip(message.get(8..)?)?;
            (inner.destination == target && inner.protocol == 1 && mine(inner.rest))
                .then_some(false)
        }
        _ => None,
    }
}

/// The start of a datagram: its IPv4 header read, and what follows it.
struct Start<'a> {
    source: Ipv4Addr,
    destination: Ipv4Addr,
    protocol: u8,
    rest: &'a [u8],
}

/// An IPv4 header with at least the first 8 bytes of what follows it.
fn ip(datagram: &[u8]) -> Option<Start<'_>> {
    if datagram.len() < 28 || datagram[0] >> 4 != 4 {
        return None;
    }
    let header = usize::from(datagram[0] & 0x0F) * 4;
    if header < 20 || header + 8 > datagram.len() {
        return None;
    }
    Some(Start {
        source: Ipv4Addr::new(datagram[12], datagram[13], datagram[14], datagram[15]),
        destination: Ipv4Addr::new(datagram[16], datagram[17], datagram[18], datagram[19]),
        protocol: datagram[9],
        rest: &datagram[header..],
    })
}

/// One line of the system `ping`'s output that reports a datagram: who sent
/// it, the time to live it had, and the milliseconds it took. `None` for
/// every other line of the output.
pub fn ping_line(line: &str) -> Option<(Ipv4Addr, u8, u32)> {
    // "64 bytes from 192.168.1.1: icmp_seq=1 ttl=64 time=2 ms"
    let words: Vec<&str> = line.split_whitespace().collect();
    let at = words.iter().position(|word| *word == "from")?;
    let from = words.get(at + 1)?.trim_end_matches(':').parse().ok()?;
    let ttl: u8 = field(&words, "ttl=").unwrap_or(0);
    let time: f64 = field(&words, "time=").unwrap_or(0.0);
    Some((from, ttl, time.round() as u32))
}

/// The value of the one word that starts with `name`, when it reads as `T`.
fn field<T: std::str::FromStr>(words: &[&str], name: &str) -> Option<T> {
    words
        .iter()
        .filter_map(|word| word.strip_prefix(name))
        .next()
        .and_then(|value| value.parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An IPv4 header of `protocol` from `source` to `destination`, with
    /// `rest` after it.
    fn datagram(source: [u8; 4], destination: [u8; 4], protocol: u8, rest: &[u8]) -> Vec<u8> {
        let mut out = vec![0x45, 0, 20, 0, 0, 0, 0, 0, 64, protocol, 0, 0];
        out.extend_from_slice(&source);
        out.extend_from_slice(&destination);
        out.extend_from_slice(rest);
        out
    }

    /// An ICMP message with the id and the number, without its checksum.
    fn icmp(kind: u8, id: u16, seq: u16) -> Vec<u8> {
        let mut out = vec![kind, 0, 0, 0];
        out.extend_from_slice(&id.to_be_bytes());
        out.extend_from_slice(&seq.to_be_bytes());
        out.extend_from_slice(&[0; 4]);
        out
    }

    const TARGET: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 1);
    const ME: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 8);
    const ROUTER: Ipv4Addr = Ipv4Addr::new(10, 0, 0, 1);

    #[test]
    fn a_request_carries_a_right_checksum() {
        let packet = request(0x1234, 7);
        assert_eq!(packet.len(), 40);
        assert_eq!(&packet[..2], &[8, 0]);
        // The checksum is over the header with its field zeroed.
        let mut bare = packet.clone();
        bare[2..4].copy_from_slice(&[0, 0]);
        assert_eq!(checksum(&bare).to_be_bytes(), packet[2..4]);
        assert_eq!(checksum(&[0xFF, 0xFF]), 0);
        // An odd length ends with the byte on its own, as the high one.
        assert_eq!(checksum(&[0xFF, 0xFF, 0xFF]), 0x00FF);
    }

    #[test]
    fn an_echo_reply_is_recognised_by_its_numbers() {
        let reply = datagram(TARGET.octets(), ME.octets(), 1, &icmp(0, 0x1234, 7));
        assert_eq!(
            headed(&reply, TARGET, 0x1234, 7),
            Some(Answer {
                from: TARGET,
                reached: true
            })
        );
        // Another request's reply, on a socket that sees everything.
        assert_eq!(headed(&reply, TARGET, 0x5678, 7), None);
        assert_eq!(headed(&reply, TARGET, 0x1234, 8), None);
    }

    #[test]
    fn a_datagram_socket_hands_over_the_message_alone() {
        // The id on such a socket is the kernel's own.
        let reply = icmp(0, 0x9999, 7);
        assert_eq!(
            bare(&reply, TARGET, TARGET, 7),
            Some(Answer {
                from: TARGET,
                reached: true
            })
        );
        assert_eq!(bare(&reply, TARGET, TARGET, 8), None);

        let inner = datagram(ME.octets(), TARGET.octets(), 1, &icmp(8, 0x9999, 7));
        let mut expired = icmp(11, 0, 0)[..8].to_vec();
        expired.extend_from_slice(&inner);
        assert_eq!(
            bare(&expired, ROUTER, TARGET, 7),
            Some(Answer {
                from: ROUTER,
                reached: false
            })
        );
    }

    #[test]
    fn a_router_on_the_way_is_told_from_the_destination() {
        let inner = datagram(ME.octets(), TARGET.octets(), 1, &icmp(8, 0x1234, 7));
        let mut rest = icmp(11, 0, 0)[..8].to_vec();
        rest.extend_from_slice(&inner);
        let expired = datagram(ROUTER.octets(), ME.octets(), 1, &rest);
        assert_eq!(
            headed(&expired, TARGET, 0x1234, 7),
            Some(Answer {
                from: ROUTER,
                reached: false
            })
        );
        // A report about a request to somewhere else is not about this one.
        assert_eq!(headed(&expired, ME, 0x1234, 7), None);
        assert_eq!(headed(&expired, TARGET, 0x1234, 9), None);
        assert_eq!(headed(&expired, TARGET, 0x5678, 7), None);

        // "Destination unreachable" reads the same way.
        let mut unreachable = icmp(3, 1, 0)[..8].to_vec();
        unreachable.extend_from_slice(&inner);
        let lost = datagram(TARGET.octets(), ME.octets(), 1, &unreachable);
        assert_eq!(
            headed(&lost, TARGET, 0x1234, 7),
            Some(Answer {
                from: TARGET,
                reached: false
            })
        );
    }

    #[test]
    fn what_is_no_answer_reads_as_none() {
        assert_eq!(headed(&[], TARGET, 1, 1), None);
        assert_eq!(headed(&[0x45; 40], TARGET, 1, 1), None);
        // A UDP datagram.
        let udp = datagram(TARGET.octets(), ME.octets(), 17, &icmp(0, 1, 1));
        assert_eq!(headed(&udp, TARGET, 1, 1), None);
        assert_eq!(bare(&[], TARGET, TARGET, 1), None);
        // A message that is cut short.
        assert_eq!(bare(&[11, 0, 0, 0, 0, 0, 0, 0], ROUTER, TARGET, 1), None);
    }

    #[test]
    fn the_system_ping_says_what_came_back() {
        assert_eq!(
            ping_line("64 bytes from 192.168.1.1: icmp_seq=1 ttl=64 time=2 ms"),
            Some((TARGET, 64, 2))
        );
        assert_eq!(
            ping_line("64 bytes from 192.168.1.1: icmp_seq=1 ttl=64 time=2.55 ms"),
            Some((TARGET, 64, 3))
        );
        assert_eq!(
            ping_line("84 bytes from 10.0.0.1: icmp_seq=0 ttl=255 time=3 ms"),
            Some((ROUTER, 255, 3))
        );
        assert_eq!(
            ping_line("PING 192.168.1.1 (192.168.1.1): 56(84) bytes."),
            None
        );
        assert_eq!(
            ping_line("1 packets transmitted, 1 received, 0% packet loss"),
            None
        );
        assert_eq!(ping_line(""), None);
    }
}
