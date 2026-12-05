//! TCP connect scan: which of the chosen ports accept a connection.

use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

use futures_util::{stream, StreamExt};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use crate::api::model::{PortEvent, PortEventKind};

/// The ports a quick look at a device is most likely to find open.
pub const TOP_PORTS: &[u16] = &[
    22, 23, 25, 53, 80, 110, 135, 139, 143, 443, 445, 587, 993, 995, 1433, 1723, 3306, 3389, 5432,
    5900, 6379, 8080, 8443, 8888, 9100, 5000, 7000, 7547, 27017, 49152,
];

fn parse_port(text: &str) -> Result<u16, String> {
    text.trim()
        .parse::<u16>()
        .map_err(|_| format!("「{text}」不是有效的端口"))
}

/// Reads `80`, `22,80,443`, `1-1024`, `top`, or any mix of those. The ports
/// come back sorted and without duplicates.
pub fn parse_ports(spec: &str) -> Result<Vec<u16>, String> {
    let mut ports = Vec::new();
    for part in spec.split([',', ' ', ';', '，']) {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if part.eq_ignore_ascii_case("top") {
            ports.extend_from_slice(TOP_PORTS);
            continue;
        }
        match part.split_once('-') {
            Some((from, to)) => {
                let (from, to) = (parse_port(from)?, parse_port(to)?);
                if to < from {
                    return Err(format!("范围 {part} 的起点大于终点"));
                }
                ports.extend(from..=to);
            }
            None => ports.push(parse_port(part)?),
        }
    }
    ports.sort_unstable();
    ports.dedup();
    if ports.is_empty() {
        return Err("请输入端口，例如 80、22-1024 或 top".to_owned());
    }
    Ok(ports)
}

/// Connects to every port, at most `concurrency` at a time, and reports the
/// ones that accept.
pub async fn run(
    ip: IpAddr,
    ports: &[u16],
    concurrency: usize,
    timeout_ms: u64,
    token: CancellationToken,
    mut sink: impl FnMut(PortEvent),
) -> Result<(), String> {
    let started = Instant::now();
    let total = u32::try_from(ports.len()).unwrap_or(u32::MAX);
    let elapsed = || u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let probes = stream::iter(ports.iter().copied())
        .map(|port| {
            let token = token.clone();
            async move {
                if token.is_cancelled() {
                    return (port, false);
                }
                let connect = TcpStream::connect(SocketAddr::new(ip, port));
                let open = matches!(
                    timeout(Duration::from_millis(timeout_ms), connect).await,
                    Ok(Ok(_))
                );
                (port, open)
            }
        })
        .buffer_unordered(concurrency);
    futures_util::pin_mut!(probes);
    let mut scanned = 0u32;
    while let Some((port, open)) = probes.next().await {
        if token.is_cancelled() {
            return Ok(());
        }
        scanned += 1;
        if open {
            sink(PortEvent {
                kind: PortEventKind::Open,
                port,
                scanned,
                total,
                duration_ms: elapsed(),
            });
        } else if scanned.is_multiple_of(128) {
            sink(PortEvent {
                kind: PortEventKind::Progress,
                port: 0,
                scanned,
                total,
                duration_ms: elapsed(),
            });
        }
    }
    sink(PortEvent {
        kind: PortEventKind::Done,
        port: 0,
        scanned,
        total,
        duration_ms: elapsed(),
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    #[test]
    fn port_specs_are_read_generously() {
        assert_eq!(parse_ports("80").unwrap(), vec![80]);
        assert_eq!(
            parse_ports("22, 80;443 8080").unwrap(),
            vec![22, 80, 443, 8080]
        );
        assert_eq!(parse_ports("79-81").unwrap(), vec![79, 80, 81]);
        assert_eq!(parse_ports("80,80").unwrap(), vec![80]);
        let top = parse_ports("top").unwrap();
        assert_eq!(top.len(), TOP_PORTS.len());
        assert!(top.windows(2).all(|w| w[0] < w[1]), "sorted and unique");
        assert_eq!(
            parse_ports("80,top,22").unwrap(),
            top,
            "80 and 22 are already in the top list"
        );
        assert!(parse_ports("").unwrap_err().contains("请输入"));
        assert!(parse_ports("abc").unwrap_err().contains("abc"));
        assert!(parse_ports("70000").is_err());
        assert!(parse_ports("90-80").unwrap_err().contains("起点大于终点"));
    }

    #[tokio::test]
    async fn finds_the_port_that_listens() {
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let open_port = listener.local_addr().unwrap().port();
        let closed_port = {
            let probe = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
                .await
                .unwrap();
            let port = probe.local_addr().unwrap().port();
            drop(probe);
            port
        };
        let accept = tokio::spawn(async move { while listener.accept().await.is_ok() {} });

        let mut events = Vec::new();
        run(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            &[closed_port, open_port],
            8,
            800,
            CancellationToken::new(),
            |event| events.push(event),
        )
        .await
        .unwrap();
        accept.abort();

        let open: Vec<u16> = events
            .iter()
            .filter(|e| e.kind == PortEventKind::Open)
            .map(|e| e.port)
            .collect();
        assert_eq!(open, vec![open_port]);
        let done = events.last().unwrap();
        assert_eq!(done.kind, PortEventKind::Done);
        assert_eq!((done.scanned, done.total), (2, 2));
    }
}
