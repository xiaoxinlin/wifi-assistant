//! Messages of the kernel's netlink route interface: the neighbour table
//! and the routing tables. Everything here reads buffers that were received
//! or builds buffers to send; the socket itself is in the platform module,
//! so the reading is tested everywhere.

use std::net::Ipv4Addr;

use super::NeighborState;

/// Linux's address family number for IPv4.
pub const AF_INET: u8 = 2;

/// Kinds of message the kernel answers with.
pub const ERROR: u16 = 2;
pub const DONE: u16 = 3;
pub const NEW_ROUTE: u16 = 24;
pub const NEW_NEIGHBOR: u16 = 28;

/// Kinds of message that ask for a table.
pub const GET_ROUTE: u16 = 26;
pub const GET_NEIGHBOR: u16 = 30;

/// "Answer this" and "with everything you have".
const REQUEST: u16 = 0x01;
const DUMP: u16 = 0x300;

/// Attribute types, as far as they are read. A neighbour's destination and a
/// route's are the same number; so are a neighbour's hardware address and
/// whatever a route keeps under that number, which is why they are named
/// apart.
const ADDRESS: u16 = 1;
const HARDWARE_ADDRESS: u16 = 2;
const OUTPUT_INTERFACE: u16 = 4;
const GATEWAY: u16 = 5;
const PRIORITY: u16 = 6;

/// One message of a netlink read: its kind and what follows the header.
#[derive(Debug, PartialEq, Eq)]
pub struct Message<'a> {
    pub kind: u16,
    pub body: &'a [u8],
}

/// The messages of one read, without their headers. A message that is cut
/// off ends the read there: nothing can be read past it.
pub fn split(read: &[u8]) -> Vec<Message<'_>> {
    let mut out = Vec::new();
    let mut rest = read;
    while rest.len() >= 16 {
        let len = u32::from_ne_bytes(rest[..4].try_into().unwrap()) as usize;
        if len < 16 || len > rest.len() {
            break;
        }
        let kind = u16::from_ne_bytes(rest[4..6].try_into().unwrap());
        out.push(Message {
            kind,
            body: &rest[16..len],
        });
        rest = &rest[len..];
    }
    out
}

/// The attributes after a message's fixed header of `skip` bytes.
fn attributes(body: &[u8], skip: usize) -> Vec<(u16, &[u8])> {
    let mut out = Vec::new();
    let mut rest = body.get(skip..).unwrap_or(&[]);
    while rest.len() >= 4 {
        let len = u16::from_ne_bytes([rest[0], rest[1]]) as usize;
        let kind = u16::from_ne_bytes([rest[2], rest[3]]);
        if len < 4 {
            break;
        }
        let end = len.min(rest.len());
        out.push((kind, &rest[4..end]));
        // Every attribute is padded to four bytes.
        rest = rest.get((len + 3) & !3..).unwrap_or(&[]);
    }
    out
}

/// A neighbour-table row.
#[derive(Debug, PartialEq, Eq)]
pub struct NeighborRow {
    pub ip: Ipv4Addr,
    pub mac: [u8; 6],
    pub state: NeighborState,
    pub if_index: u32,
}

/// The IPv4 rows of the neighbour table, of messages that answer
/// [GET_NEIGHBOR].
pub fn neighbors(messages: &[Message<'_>]) -> Vec<NeighborRow> {
    // ndmsg: family, pad, pad, ifindex, state, flags, type
    let mut out = Vec::new();
    for body in bodies(messages, NEW_NEIGHBOR, 12) {
        if body[0] != AF_INET {
            continue;
        }
        let mut ip = None;
        let mut mac = None;
        for (kind, value) in attributes(body, 12) {
            match (kind, value.len()) {
                (ADDRESS, 4) => ip = Some(Ipv4Addr::new(value[0], value[1], value[2], value[3])),
                (HARDWARE_ADDRESS, 6) => {
                    mac = Some([value[0], value[1], value[2], value[3], value[4], value[5]]);
                }
                _ => {}
            }
        }
        if let (Some(ip), Some(mac)) = (ip, mac) {
            out.push(NeighborRow {
                ip,
                mac,
                state: state(u16::from_ne_bytes([body[8], body[9]])),
                if_index: u32::from_ne_bytes(body[4..8].try_into().unwrap()),
            });
        }
    }
    out
}

/// A neighbour's state as the kernel numbers it (`NUD_*`). The number holds
/// one state, or a failure on top of an attempt.
pub fn state(raw: u16) -> NeighborState {
    if raw & 0x02 != 0 {
        NeighborState::Reachable
    } else if raw & 0x08 != 0 {
        NeighborState::Delay
    } else if raw & 0x10 != 0 {
        NeighborState::Probe
    } else if raw & 0x04 != 0 {
        NeighborState::Stale
    } else if raw & 0x80 != 0 {
        NeighborState::Permanent
    } else if raw & 0x20 != 0 {
        NeighborState::Unreachable
    } else if raw & 0x01 != 0 {
        NeighborState::Incomplete
    } else {
        NeighborState::Other
    }
}

/// A default route: the interface it leaves by, and the gateway it goes to.
#[derive(Debug, PartialEq, Eq)]
pub struct DefaultRoute {
    pub if_index: u32,
    pub gateway: Ipv4Addr,
    /// Lower is preferred.
    pub priority: u32,
}

/// The IPv4 default routes of messages that answer [GET_ROUTE], the most
/// preferred first. Routes that lead nowhere (black holes) are left out.
pub fn default_routes(messages: &[Message<'_>]) -> Vec<DefaultRoute> {
    // rtmsg: family, dst_len, src_len, tos, table, protocol, scope, type, flags
    let mut out = Vec::new();
    for body in bodies(messages, NEW_ROUTE, 12) {
        if body[0] != AF_INET || body[1] != 0 || body[7] != 1 {
            continue;
        }
        let mut gateway = None;
        let mut if_index = 0;
        let mut priority = 0;
        for (kind, value) in attributes(body, 12) {
            match (kind, value.len()) {
                (GATEWAY, 4) => {
                    gateway = Some(Ipv4Addr::new(value[0], value[1], value[2], value[3]));
                }
                (OUTPUT_INTERFACE, 4) => if_index = u32::from_ne_bytes(value.try_into().unwrap()),
                (PRIORITY, 4) => priority = u32::from_ne_bytes(value.try_into().unwrap()),
                _ => {}
            }
        }
        if let Some(gateway) = gateway {
            out.push(DefaultRoute {
                if_index,
                gateway,
                priority,
            });
        }
    }
    out.sort_by_key(|route| route.priority);
    out
}

/// The bodies of the messages of `kind` that hold at least `least` bytes.
fn bodies<'a>(
    messages: &'a [Message<'a>],
    kind: u16,
    least: usize,
) -> impl Iterator<Item = &'a [u8]> {
    messages
        .iter()
        .filter(move |message| message.kind == kind && message.body.len() >= least)
        .map(|message| message.body)
}

/// The request that asks for every row of `kind`: after the netlink header
/// comes the fixed header of the question.
pub fn dump_request(kind: u16, header: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(16 + header.len());
    out.extend_from_slice(&u32::try_from(16 + header.len()).unwrap().to_ne_bytes());
    out.extend_from_slice(&kind.to_ne_bytes());
    out.extend_from_slice(&(REQUEST | DUMP).to_ne_bytes());
    out.extend_from_slice(&1u32.to_ne_bytes());
    // The kernel's own address: who the answer goes to is filled in.
    out.extend_from_slice(&0u32.to_ne_bytes());
    out.extend_from_slice(header);
    out
}

/// The question for the neighbour table, for IPv4.
pub fn neighbor_header() -> Vec<u8> {
    vec![AF_INET, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
}

/// The question for the routing tables, every table, for IPv4.
pub fn route_header() -> Vec<u8> {
    vec![AF_INET, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
}

/// The error the kernel reported in `read`, as a negative number; `None`
/// when nothing there is a refusal. (A zero in such a message is an
/// acknowledgement.)
pub fn refusal(read: &[u8]) -> Option<i32> {
    split(read)
        .iter()
        .find(|message| message.kind == ERROR)
        .and_then(|message| message.body.get(..4))
        .map(|bytes| i32::from_ne_bytes(bytes.try_into().unwrap()))
        .filter(|code| *code < 0)
}

/// Whether the kernel said in `read` that the table is at its end.
pub fn is_last(read: &[u8]) -> bool {
    split(read).iter().any(|message| message.kind == DONE)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A message of `kind` whose body is the attributes of `(type, value)`.
    fn message(kind: u16, fixed: &[u8], attributes: &[(u16, &[u8])]) -> Vec<u8> {
        let mut body = fixed.to_vec();
        for (ty, value) in attributes {
            body.extend_from_slice(&u16::try_from(4 + value.len()).unwrap().to_ne_bytes());
            body.extend_from_slice(&ty.to_ne_bytes());
            body.extend_from_slice(value);
            // Padding to the next attribute.
            body.extend(std::iter::repeat_n(0, (4 - value.len() % 4) % 4));
        }
        let mut out = Vec::new();
        out.extend_from_slice(&u32::try_from(16 + body.len()).unwrap().to_ne_bytes());
        out.extend_from_slice(&kind.to_ne_bytes());
        out.extend_from_slice(&0u16.to_ne_bytes());
        out.extend_from_slice(&0u32.to_ne_bytes());
        out.extend_from_slice(&0u32.to_ne_bytes());
        out.extend_from_slice(&body);
        out
    }

    #[test]
    fn a_read_is_split_into_its_messages() {
        let first = message(28, &[2, 0, 0, 0, 5, 0, 0, 0, 2, 0, 0, 0], &[]);
        let mut read = first.clone();
        read.extend_from_slice(&done());
        let messages = split(&read);
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].kind, 28);
        assert_eq!(messages[1].kind, DONE);
        assert_eq!(messages[1].body, &[0, 0, 0, 0][..]);
        // A truncated message ends the read.
        assert_eq!(split(&[0, 0]).len(), 0);
        assert!(is_last(&read));
        assert!(!is_last(&first));
        assert_eq!(refusal(&read), None);
    }

    /// The message that ends a table.
    fn done() -> Vec<u8> {
        message(DONE, &[0, 0, 0, 0], &[])
    }

    #[test]
    fn a_refusal_names_its_error() {
        let mut read = Vec::new();
        read.extend_from_slice(&u32::try_from(16 + 24).unwrap().to_ne_bytes());
        read.extend_from_slice(&ERROR.to_ne_bytes());
        read.extend_from_slice(&0u16.to_ne_bytes());
        read.extend_from_slice(&0u32.to_ne_bytes());
        read.extend_from_slice(&0u32.to_ne_bytes());
        read.extend_from_slice(&(-13i32).to_ne_bytes());
        read.extend_from_slice(&[0u8; 20]);
        assert_eq!(refusal(&read), Some(-13));
    }

    #[test]
    fn the_neighbour_table_is_read() {
        let read = [
            message(
                NEW_NEIGHBOR,
                &[2, 0, 0, 0, 8, 0, 0, 0, 2, 0, 0, 0],
                &[
                    (ADDRESS, &[192, 168, 1, 1]),
                    (HARDWARE_ADDRESS, &[0x74, 5, 0xA5, 0xD7, 0x91, 0xEC]),
                ],
            ),
            // Still being asked for: no hardware address yet.
            message(
                NEW_NEIGHBOR,
                &[2, 0, 0, 0, 8, 0, 0, 0, 1, 0, 0, 0],
                &[(ADDRESS, &[192, 168, 1, 9])],
            ),
            // Another address family.
            message(10, &[10, 0, 0, 0, 8, 0, 0, 0, 2, 0, 0, 0], &[]),
            message(3, &[], &[]),
        ]
        .concat();
        let rows = neighbors(&split(&read));
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0],
            NeighborRow {
                ip: Ipv4Addr::new(192, 168, 1, 1),
                mac: [0x74, 5, 0xA5, 0xD7, 0x91, 0xEC],
                state: NeighborState::Reachable,
                if_index: 8,
            }
        );
    }

    #[test]
    fn every_state_has_its_place() {
        for (raw, expected) in [
            (0x01, NeighborState::Incomplete),
            (0x02, NeighborState::Reachable),
            (0x04, NeighborState::Stale),
            (0x08, NeighborState::Delay),
            (0x10, NeighborState::Probe),
            (0x20, NeighborState::Unreachable),
            (0x80, NeighborState::Permanent),
            (0x40, NeighborState::Other),
            (0, NeighborState::Other),
        ] {
            assert_eq!(state(raw), expected, "state {raw:#x}");
        }
    }

    #[test]
    fn default_routes_of_every_table_come_most_preferred_first() {
        let ip = |a: u8, b: u8, c: u8, d: u8| [a, b, c, d];
        let read = [
            // A black hole is not a way out.
            message(NEW_ROUTE, &[2, 0, 0, 0, 0, 0, 0, 6, 0, 0, 0, 0], &[]),
            // The subnet route is not a default route.
            message(
                NEW_ROUTE,
                &[2, 24, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0],
                &[(GATEWAY, &ip(192, 168, 1, 1))],
            ),
            message(
                NEW_ROUTE,
                &[2, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0],
                &[
                    (PRIORITY, &1000u32.to_ne_bytes()),
                    (GATEWAY, &ip(192, 168, 1, 1)),
                    (OUTPUT_INTERFACE, &8u32.to_ne_bytes()),
                ],
            ),
            message(
                NEW_ROUTE,
                &[2, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0],
                &[
                    (GATEWAY, &ip(10, 9, 8, 7)),
                    (OUTPUT_INTERFACE, &11u32.to_ne_bytes()),
                    (PRIORITY, &900u32.to_ne_bytes()),
                ],
            ),
        ]
        .concat();
        assert_eq!(
            default_routes(&split(&read)),
            [
                DefaultRoute {
                    if_index: 11,
                    gateway: Ipv4Addr::new(10, 9, 8, 7),
                    priority: 900
                },
                DefaultRoute {
                    if_index: 8,
                    gateway: Ipv4Addr::new(192, 168, 1, 1),
                    priority: 1000
                },
            ]
        );
    }

    #[test]
    fn a_request_names_what_it_wants() {
        let request = dump_request(GET_NEIGHBOR, &neighbor_header());
        assert_eq!(u32::from_ne_bytes(request[..4].try_into().unwrap()), 28);
        assert_eq!(
            u16::from_ne_bytes(request[4..6].try_into().unwrap()),
            GET_NEIGHBOR
        );
        assert_eq!(u16::from_ne_bytes(request[6..8].try_into().unwrap()), 0x301);
        assert_eq!(&request[16..], &[2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    }
}
