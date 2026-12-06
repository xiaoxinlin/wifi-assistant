//! Platform hooks for Android, and for Linux, which has the same interfaces.
//! Everything here is what an ordinary app may do. Interfaces come from
//! `getifaddrs`; the default routes and the neighbour table over netlink,
//! with `/proc/net` as the fallback. Echo requests go out through an ICMP
//! datagram socket (the kind the system's own `ping` uses, which needs no
//! privilege), else a raw one, else through the `ping` command itself.

use std::ffi::CStr;
use std::io;
use std::net::Ipv4Addr;
use std::process::{Command, Stdio};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Condvar, LazyLock, Mutex};
use std::time::{Duration, Instant};

use libc::{c_int, c_void, sockaddr, sockaddr_in, sockaddr_ll};

use super::{icmp, netlink, procfs, EchoReply, LocalNet, Neighbor, Probe};

/// The system's `ping`.
#[cfg(target_os = "android")]
const PING: &str = "/system/bin/ping";
#[cfg(not(target_os = "android"))]
const PING: &str = "ping";

/// How long to wait for a neighbour to answer, when only ARP can find it.
const RESOLVE: Duration = Duration::from_millis(800);

/// An open descriptor, closed when it is dropped.
struct Fd(c_int);

impl Drop for Fd {
    fn drop(&mut self) {
        // SAFETY: the descriptor is open for as long as this lives, and is
        // closed exactly here.
        unsafe {
            libc::close(self.0);
        }
    }
}

/// The error of a call that returned `-1`.
fn failed() -> io::Error {
    io::Error::last_os_error()
}

/// `Err` when a call returned `-1`.
fn closed(result: libc::ssize_t) -> io::Result<libc::ssize_t> {
    if result == -1 {
        Err(failed())
    } else {
        Ok(result)
    }
}

/// A size as the system's calls take it: an unsigned `int` everywhere but
/// 32-bit Android, where it is a signed one.
fn bytes_of<T>() -> libc::socklen_t {
    std::mem::size_of::<T>() as libc::socklen_t
}

/// One interface, as far as `getifaddrs` describes it.
struct Interface {
    name: String,
    up: bool,
    ipv4: Option<(Ipv4Addr, u8)>,
    mac: Option<[u8; 6]>,
    is_wifi: bool,
    if_index: u32,
}

/// Every interface with an address, whatever address family it is in.
fn interfaces() -> Result<Vec<Interface>, String> {
    struct List(*mut libc::ifaddrs);

    impl Drop for List {
        fn drop(&mut self) {
            // SAFETY: the pointer is what `getifaddrs` handed out.
            unsafe {
                libc::freeifaddrs(self.0);
            }
        }
    }

    let mut head: *mut libc::ifaddrs = null_mut();
    // SAFETY: `head` is a valid place for the list.
    if unsafe { libc::getifaddrs(&mut head) } != 0 {
        return Err(format!("读不到网卡列表：{}", failed()));
    }
    let _list = List(head);
    let mut out: Vec<Interface> = Vec::new();
    let mut row = head;
    while !row.is_null() {
        // SAFETY: the list stays valid until the guard frees it, and `row`
        // is either its head or the next pointer of an entry in it.
        let entry = unsafe { &*row };
        row = entry.ifa_next;
        // SAFETY: an entry's name is a C string.
        let name = unsafe { CStr::from_ptr(entry.ifa_name) }
            .to_string_lossy()
            .into_owned();
        let known = out.iter().position(|interface| interface.name == name);
        let index = known.unwrap_or_else(|| {
            out.push(Interface {
                name,
                up: entry.ifa_flags & libc::IFF_UP as libc::c_uint != 0,
                ipv4: None,
                mac: None,
                is_wifi: false,
                if_index: 0,
            });
            out.len() - 1
        });
        let interface = &mut out[index];
        // SAFETY: every pointer read below is either null (and skipped by
        // `as_ref`) or the address of the family that the family read right
        // before it established.
        let family =
            unsafe { entry.ifa_addr.as_ref() }.map_or(0, |address| i32::from(address.sa_family));
        if family == libc::AF_INET {
            // SAFETY: as above.
            let (address, prefix) = unsafe {
                let address = &*entry.ifa_addr.cast::<sockaddr_in>();
                let prefix = if entry.ifa_netmask.is_null() {
                    0
                } else {
                    let mask = &*entry.ifa_netmask.cast::<sockaddr_in>();
                    u8::try_from(u32::from_be(mask.sin_addr.s_addr).count_ones()).unwrap_or(0)
                };
                (
                    Ipv4Addr::from(u32::from_be(address.sin_addr.s_addr)),
                    prefix,
                )
            };
            interface.ipv4 = Some((address, prefix));
        } else if family == libc::AF_PACKET {
            // SAFETY: as above.
            let link = unsafe { &*entry.ifa_addr.cast::<sockaddr_ll>() };
            interface.if_index = u32::try_from(link.sll_ifindex).unwrap_or(0);
            if link.sll_halen == 6 {
                interface.mac = Some([
                    link.sll_addr[0],
                    link.sll_addr[1],
                    link.sll_addr[2],
                    link.sll_addr[3],
                    link.sll_addr[4],
                    link.sll_addr[5],
                ]);
            }
            // ARPHRD_IEEE80211 and the formats that wrap its frames.
            interface.is_wifi = matches!(link.sll_hatype, 801..=804);
        }
    }
    Ok(out)
}

/// Interfaces that never carry the LAN that is looked for: the loopback,
/// virtual cables and tunnels, and mobile data.
fn is_background(name: &str) -> bool {
    const PREFIXES: [&str; 16] = [
        "lo", "dummy", "ifb", "tun", "tap", "ppp", "ipsec", "wg", "veth", "docker", "virbr",
        "rmnet", "ccmni", "seth_", "v4-", "v6-",
    ];
    PREFIXES.iter().any(|prefix| name.starts_with(prefix))
}

/// The DNS servers in use. Android keeps them out of every file an app may
/// read, so its platform layer reports them; see [set_dns].
static DNS: LazyLock<Mutex<Vec<Ipv4Addr>>> = LazyLock::new(|| Mutex::new(Vec::new()));

/// Remembers the DNS servers of the active network.
pub fn set_dns(servers: Vec<Ipv4Addr>) {
    if let Ok(mut dns) = DNS.lock() {
        *dns = servers;
    }
}

pub fn local_nets() -> Result<Vec<LocalNet>, String> {
    let interfaces = interfaces()?;
    let dns = DNS.lock().map(|dns| dns.clone()).unwrap_or_default();
    let routes = default_routes(&interfaces);
    let mut nets = Vec::new();
    for interface in interfaces {
        let Some((ipv4, prefix)) = interface.ipv4 else {
            continue;
        };
        if !interface.up
            || ipv4.is_loopback()
            || ipv4.is_link_local()
            || is_background(&interface.name)
        {
            continue;
        }
        nets.push(LocalNet {
            name: if interface.is_wifi {
                "Wi-Fi".to_owned()
            } else {
                interface.name
            },
            ipv4,
            prefix: prefix.min(32),
            gateway: routes
                .iter()
                .find(|route| route.if_index == interface.if_index)
                .map(|route| route.gateway),
            is_wifi: interface.is_wifi,
            if_index: interface.if_index,
            dns: dns.clone(),
            mac: interface.mac,
        });
    }
    // Networks with a default route first: they are the ones with a real
    // gateway to report.
    nets.sort_by_key(|net| net.gateway.is_none());
    Ok(nets)
}

/// The default routes, the most preferred first. Netlink knows every routing
/// table, which matters on Android: the default route lives in a table of
/// its own there, and `/proc/net/route` shows only the main one.
fn default_routes(interfaces: &[Interface]) -> Vec<netlink::DefaultRoute> {
    if let Ok(answer) = ask(netlink::GET_ROUTE, &netlink::route_header()) {
        let routes = netlink::default_routes(&netlink::split(&answer));
        if !routes.is_empty() {
            return routes;
        }
    }
    let table = std::fs::read_to_string("/proc/net/route").unwrap_or_default();
    procfs::default_routes(&table)
        .into_iter()
        .filter_map(|(name, gateway)| {
            let index = interfaces.iter().find(|interface| interface.name == name)?;
            Some(netlink::DefaultRoute {
                if_index: index.if_index,
                gateway,
                priority: 0,
            })
        })
        .collect()
}

pub fn neighbors() -> Vec<Neighbor> {
    if let Ok(answer) = ask(netlink::GET_NEIGHBOR, &netlink::neighbor_header()) {
        return netlink::neighbors(&netlink::split(&answer))
            .into_iter()
            .map(|row| Neighbor {
                ip: row.ip,
                mac: row.mac,
                state: row.state,
                if_index: row.if_index,
            })
            .collect();
    }
    let table = std::fs::read_to_string("/proc/net/arp").unwrap_or_default();
    procfs::arp(&table)
        .into_iter()
        .map(|row| Neighbor {
            ip: row.ip,
            mac: row.mac,
            state: row.state,
            if_index: 0,
        })
        .collect()
}

/// Asks the kernel for a whole table and returns everything it read.
fn ask(kind: u16, header: &[u8]) -> io::Result<Vec<u8>> {
    // SAFETY: every call below has its arguments made ready by the lines
    // that precede it, and each descriptor is closed by the guard.
    unsafe {
        let fd = libc::socket(
            libc::AF_NETLINK,
            libc::SOCK_RAW | libc::SOCK_CLOEXEC,
            libc::NETLINK_ROUTE,
        );
        if fd < 0 {
            return Err(failed());
        }
        let fd = Fd(fd);
        let wait = libc::timeval {
            tv_sec: 2,
            tv_usec: 0,
        };
        libc::setsockopt(
            fd.0,
            libc::SOL_SOCKET,
            libc::SO_RCVTIMEO,
            &wait as *const _ as *const c_void,
            bytes_of::<libc::timeval>(),
        );
        // The kernel's address is all zeros; the local one is the same,
        // letting the kernel pick the port.
        // SAFETY: an all-zero netlink address is a valid one.
        let mut local: libc::sockaddr_nl = std::mem::zeroed();
        local.nl_family = libc::AF_NETLINK as libc::sa_family_t;
        // SAFETY: as above.
        let kernel: libc::sockaddr_nl = std::mem::zeroed();
        let length = bytes_of::<libc::sockaddr_nl>();
        if libc::bind(fd.0, &local as *const _ as *const sockaddr, length) < 0 {
            return Err(failed());
        }
        let request = netlink::dump_request(kind, header);
        closed(libc::sendto(
            fd.0,
            request.as_ptr().cast(),
            request.len(),
            0,
            &kernel as *const _ as *const sockaddr,
            length,
        ))?;
        let mut out = Vec::new();
        let mut buffer = vec![0u8; 64 * 1024];
        loop {
            let read = closed(libc::recv(
                fd.0,
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                0,
            ))?;
            if read == 0 {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "内核没有答完"));
            }
            let read = &buffer[..read as usize];
            if let Some(code) = netlink::refusal(read) {
                return Err(io::Error::from_raw_os_error(-code));
            }
            let last = netlink::is_last(read);
            out.extend_from_slice(read);
            if last {
                return Ok(out);
            }
        }
    }
}

/// The kind of socket that carries echo requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// `SOCK_DGRAM` with `IPPROTO_ICMP`: the kernel picks the id, and hands
    /// over only what belongs to this socket, without the IP header.
    Datagram,
    /// `SOCK_RAW`: everything ICMP that arrives, with its IP header.
    Raw,
}

/// Control data of a receive, aligned as the records in it need.
#[repr(align(8))]
struct Control([u8; 128]);

/// A socket that sends echo requests and receives what comes back for them.
struct Echo {
    fd: Fd,
    kind: Kind,
}

impl Echo {
    /// Opens whichever kind this process is allowed to have, waiting at most
    /// `timeout` for a reply.
    fn open(timeout: Duration) -> Option<Self> {
        for (kind, flags) in [
            (Kind::Datagram, libc::SOCK_DGRAM),
            (Kind::Raw, libc::SOCK_RAW),
        ] {
            // SAFETY: a socket call has no preconditions; the descriptor is
            // closed by the guard.
            let fd = unsafe {
                libc::socket(
                    libc::AF_INET,
                    flags | libc::SOCK_CLOEXEC,
                    libc::IPPROTO_ICMP,
                )
            };
            if fd < 0 {
                continue;
            }
            let fd = Fd(fd);
            // SAFETY: the descriptor is open, and each option gets the value
            // and the size it takes.
            unsafe {
                let wait = libc::timeval {
                    tv_sec: timeout.as_secs() as libc::time_t,
                    tv_usec: timeout.subsec_micros() as libc::suseconds_t,
                };
                libc::setsockopt(
                    fd.0,
                    libc::SOL_SOCKET,
                    libc::SO_RCVTIMEO,
                    &wait as *const _ as *const c_void,
                    bytes_of::<libc::timeval>(),
                );
                // The time to live of what comes back is only in the control
                // data of the receive.
                let on: c_int = 1;
                libc::setsockopt(
                    fd.0,
                    libc::IPPROTO_IP,
                    libc::IP_RECVTTL,
                    &on as *const _ as *const c_void,
                    bytes_of::<c_int>(),
                );
            }
            return Some(Self { fd, kind });
        }
        None
    }

    fn set_ttl(&self, ttl: u8) -> io::Result<()> {
        let ttl = c_int::from(ttl);
        // SAFETY: the descriptor is open and the option takes an `int`.
        if unsafe {
            libc::setsockopt(
                self.fd.0,
                libc::IPPROTO_IP,
                libc::IP_TTL,
                &ttl as *const _ as *const c_void,
                bytes_of::<c_int>(),
            )
        } < 0
        {
            return Err(failed());
        }
        Ok(())
    }

    fn send(&self, ip: Ipv4Addr, packet: &[u8]) -> io::Result<()> {
        let to = sockaddr_in {
            sin_family: libc::AF_INET as libc::sa_family_t,
            sin_port: 0,
            sin_addr: libc::in_addr {
                s_addr: u32::from(ip).to_be(),
            },
            sin_zero: [0; 8],
        };
        // SAFETY: the descriptor is open, and the address and the packet are
        // valid for as long as the call runs.
        closed(unsafe {
            libc::sendto(
                self.fd.0,
                packet.as_ptr().cast(),
                packet.len(),
                0,
                &to as *const _ as *const sockaddr,
                bytes_of::<sockaddr_in>(),
            )
        })?;
        Ok(())
    }

    /// Waits for what comes back about the request number `seq` to `target`,
    /// until `deadline`: who answered, and with what time to live.
    fn receive(
        &self,
        target: Ipv4Addr,
        id: u16,
        seq: u16,
        deadline: Instant,
    ) -> Option<(icmp::Answer, u8)> {
        let mut buffer = [0u8; 512];
        let mut control = Control([0u8; 128]);
        loop {
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            let left = deadline - now;
            // SAFETY: the descriptor is open and the option takes the value.
            unsafe {
                let wait = libc::timeval {
                    tv_sec: left.as_secs() as libc::time_t,
                    tv_usec: left.subsec_micros() as libc::suseconds_t,
                };
                libc::setsockopt(
                    self.fd.0,
                    libc::SOL_SOCKET,
                    libc::SO_RCVTIMEO,
                    &wait as *const _ as *const c_void,
                    bytes_of::<libc::timeval>(),
                );
            }
            let mut vector = libc::iovec {
                iov_base: buffer.as_mut_ptr().cast(),
                iov_len: buffer.len(),
            };
            // SAFETY: an all-zero address and header are empty ones, and
            // every field set below points at storage that outlives the call.
            let (mut source, mut header): (sockaddr_in, libc::msghdr) =
                unsafe { (std::mem::zeroed(), std::mem::zeroed()) };
            header.msg_name = (&mut source as *mut sockaddr_in).cast();
            header.msg_namelen = bytes_of::<sockaddr_in>();
            header.msg_iov = &mut vector;
            header.msg_iovlen = 1;
            header.msg_control = control.0.as_mut_ptr().cast();
            header.msg_controllen = control.0.len();
            let read = unsafe { libc::recvmsg(self.fd.0, &mut header, 0) };
            // Nothing more is coming: the wait ran out.
            if read <= 0 {
                return None;
            }
            let datagram = &buffer[..read as usize];
            let answer = match self.kind {
                Kind::Raw => icmp::headed(datagram, target, id, seq),
                Kind::Datagram => {
                    let source = Ipv4Addr::from(u32::from_be(source.sin_addr.s_addr));
                    icmp::bare(datagram, source, target, seq)
                }
            };
            if let Some(answer) = answer {
                let used = header.msg_controllen.min(control.0.len());
                return Some((answer, time_to_live(&control.0[..used])));
            }
            // Something else arrived: keep waiting.
        }
    }
}

/// The time to live of the datagram just received, from the control data of
/// the receive, which is a row of records.
fn time_to_live(control: &[u8]) -> u8 {
    let unit = std::mem::size_of::<usize>();
    let up = |n: usize| n.div_ceil(unit) * unit;
    let length_at = std::mem::offset_of!(libc::cmsghdr, cmsg_len);
    let level_at = std::mem::offset_of!(libc::cmsghdr, cmsg_level);
    let kind_at = std::mem::offset_of!(libc::cmsghdr, cmsg_type);
    let record = std::mem::size_of::<libc::cmsghdr>();
    let mut rest = control;
    while rest.len() > record {
        let mut wide = [0u8; std::mem::size_of::<usize>()];
        wide[..level_at - length_at].copy_from_slice(&rest[length_at..level_at]);
        let length = usize::from_ne_bytes(wide);
        let level = i32::from_ne_bytes(rest[level_at..kind_at].try_into().unwrap());
        let kind = i32::from_ne_bytes(rest[kind_at..record].try_into().unwrap());
        if level == libc::IPPROTO_IP && kind == libc::IP_TTL {
            return rest[up(record)];
        }
        if length < record || up(length) >= rest.len() {
            break;
        }
        rest = &rest[up(length)..];
    }
    0
}

/// Ids of the requests of this process, so that none is that of another.
static NEXT_ID: LazyLock<AtomicU16> = LazyLock::new(|| {
    let mut bytes = [0u8; 2];
    let _ = getrandom::getrandom(&mut bytes);
    AtomicU16::new(u16::from_ne_bytes(bytes))
});

/// Asks `ip` once with the given time to live, waiting at most `timeout`:
/// who answered, the time to live of the answer, and the milliseconds it
/// took. `None` when this process may not send echo requests, or when
/// nothing came back in time.
fn exchange(ip: Ipv4Addr, timeout: Duration, ttl: u8) -> Option<(icmp::Answer, u8, u32)> {
    let socket = Echo::open(timeout)?;
    socket.set_ttl(ttl).ok()?;
    let id = NEXT_ID.fetch_add(0x9E37, Ordering::Relaxed);
    let started = Instant::now();
    socket.send(ip, &icmp::request(id, 1)).ok()?;
    let (answer, ttl) = socket.receive(ip, id, 1, started + timeout)?;
    Some((answer, ttl, elapsed_ms(started)))
}

fn elapsed_ms(started: Instant) -> u32 {
    u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX)
}

/// Lets a few `ping` processes run at a time: each one is a whole process.
static SLOTS: Semaphore = Semaphore::new(8);

struct Semaphore {
    free: Mutex<usize>,
    changed: Condvar,
}

/// A slot taken from a [Semaphore], given back when it is dropped.
struct Slot<'a>(&'a Semaphore);

impl Semaphore {
    const fn new(count: usize) -> Self {
        Self {
            free: Mutex::new(count),
            changed: Condvar::new(),
        }
    }

    fn enter(&self) -> Slot<'_> {
        let mut free = self
            .free
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        while *free == 0 {
            free = self
                .changed
                .wait(free)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
        *free -= 1;
        Slot(self)
    }
}

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        if let Ok(mut free) = self.0.free.lock() {
            *free += 1;
            self.0.changed.notify_one();
        }
    }
}

/// The system's own `ping`: one request to `ip`, waiting about `timeout`,
/// with `ttl` when one is given.
fn system_ping(
    ip: Ipv4Addr,
    timeout: Duration,
    ttl: Option<u8>,
) -> Option<(icmp::Answer, u8, u32)> {
    let _slot = SLOTS.enter();
    let seconds = u64::try_from(timeout.as_millis())
        .unwrap_or(u64::MAX)
        .div_ceil(1000)
        .max(1);
    let mut command = Command::new(PING);
    command
        .args(["-c", "1", "-W", &seconds.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(ttl) = ttl {
        command.args(["-t", &ttl.to_string()]);
    }
    let output = command.arg(ip.to_string()).output().ok()?;
    // "64 bytes from 10.0.0.1: icmp_seq=0 ttl=255 time=3 ms": a router on the
    // way reads the same way as the destination, so the sender decides.
    let text = String::from_utf8_lossy(&output.stdout);
    let (from, ttl, rtt_ms) = text.lines().find_map(icmp::ping_line)?;
    Some((
        icmp::Answer {
            from,
            reached: from == ip,
        },
        ttl,
        rtt_ms,
    ))
}

/// How this process can send ICMP echo requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// From a socket of its own.
    Own,
    /// Only through the system's `ping`.
    System,
    /// Not at all; only ARP can find a device then.
    None,
}

static WAY: LazyLock<Mutex<Option<Way>>> = LazyLock::new(|| Mutex::new(None));

/// How this process can send echo requests, found out once.
fn way() -> Way {
    let Ok(mut way) = WAY.lock() else {
        return Way::None;
    };
    *way.get_or_insert_with(|| {
        if Echo::open(Duration::from_millis(100)).is_some() {
            Way::Own
        } else if std::path::Path::new(PING).is_file() {
            Way::System
        } else {
            Way::None
        }
    })
}

/// Whether this process sends ICMP echo from a socket of its own.
pub fn own_echo() -> bool {
    way() == Way::Own
}

/// Makes the kernel ask for `ip`'s hardware address, the way a datagram to
/// it does. The port is one nobody listens on, so nothing comes of it but
/// the question.
fn knock(ip: Ipv4Addr) {
    let Ok(socket) = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) else {
        return;
    };
    let _ = socket.send_to(&[0u8; 1], (ip, 9));
}

/// The hardware address the neighbour cache has for `ip`, when it has one.
fn hardware_address(ip: Ipv4Addr) -> Option<[u8; 6]> {
    neighbors()
        .into_iter()
        .find(|neighbor| neighbor.ip == ip && neighbor.mac != [0u8; 6])
        .map(|neighbor| neighbor.mac)
}

pub fn ping_blocking(ip: Ipv4Addr, timeout_ms: u32) -> Option<u32> {
    let timeout = Duration::from_millis(u64::from(timeout_ms));
    match way() {
        Way::Own => exchange(ip, timeout, 64)
            .filter(|(answer, _, _)| answer.reached)
            .map(|(_, _, rtt_ms)| rtt_ms),
        Way::System => system_ping(ip, timeout, None)
            .filter(|(answer, _, _)| answer.reached)
            .map(|(_, _, rtt_ms)| rtt_ms),
        // Without a way to echo, what is left is to make the kernel ask for
        // the address: the sweep then finds the device by its answer, which
        // it has to give whatever it does with ICMP.
        Way::None => {
            knock(ip);
            let deadline = Instant::now() + timeout.min(RESOLVE);
            while hardware_address(ip).is_none() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(30));
            }
            None
        }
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
    let timeout = Duration::from_millis(u64::from(timeout_ms));
    let (answer, ttl, rtt_ms) = match way() {
        Way::Own => exchange(ip, timeout, ttl)?,
        Way::System => system_ping(ip, timeout, Some(ttl))?,
        Way::None => return None,
    };
    Some(Probe {
        from: answer.from,
        rtt_ms,
        ttl,
        reached: answer.reached,
    })
}

pub fn arp_blocking(ip: Ipv4Addr) -> Option<[u8; 6]> {
    // Nothing resolves an address like a packet aimed at it.
    knock(ip);
    let deadline = Instant::now() + RESOLVE;
    loop {
        if let Some(mac) = hardware_address(ip) {
            return Some(mac);
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ordinary_name_is_no_background_interface() {
        for name in [
            "lo",
            "lo0",
            "dummy0",
            "rmnet_data0",
            "ccmni0",
            "tun0",
            "v4-rmnet_data0",
            "ppp0",
        ] {
            assert!(is_background(name), "{name}");
        }
        for name in ["wlan0", "swlan0", "ap0", "eth0", "p2p-p2p0-0"] {
            assert!(!is_background(name), "{name}");
        }
    }

    #[test]
    fn the_control_data_of_a_receive_is_read() {
        assert_eq!(time_to_live(&[]), 0);

        let unit = std::mem::size_of::<usize>();
        let length_at = std::mem::offset_of!(libc::cmsghdr, cmsg_len);
        let level_at = std::mem::offset_of!(libc::cmsghdr, cmsg_level);
        let kind_at = std::mem::offset_of!(libc::cmsghdr, cmsg_type);
        let record = std::mem::size_of::<libc::cmsghdr>();
        let data = record.div_ceil(unit) * unit;
        // One record: IP_TTL, with the value 64.
        let length = data + 1;
        let mut control = vec![0u8; data + unit];
        control[length_at..level_at].copy_from_slice(&length.to_ne_bytes()[..level_at - length_at]);
        control[level_at..kind_at].copy_from_slice(&libc::IPPROTO_IP.to_ne_bytes());
        control[kind_at..record].copy_from_slice(&libc::IP_TTL.to_ne_bytes());
        control[data] = 64;
        assert_eq!(time_to_live(&control), 64);

        // A record about something else is skipped.
        control[kind_at..record].copy_from_slice(&1i32.to_ne_bytes());
        assert_eq!(time_to_live(&control), 0);
    }
}
