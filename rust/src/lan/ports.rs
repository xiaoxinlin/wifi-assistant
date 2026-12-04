//! TCP connect scan of a fixed port set, used as a device fingerprint.

use std::net::Ipv4Addr;
use std::time::Duration;

use tokio::net::TcpStream;
use tokio::time::timeout;

/// Ports that say something about what a device is. Kept small so the whole
/// LAN is fingerprinted in about one timeout.
pub const FINGERPRINT_PORTS: &[u16] = &[
    22, 23, 80, 135, 139, 443, 445, 554, 1400, 1883, 2323, 3389, 5000, 5555, 62078, 631, 7000,
    7547, 8009, 8080, 8443, 8888, 9100, 49152,
];

/// Ports that accepted a connection, in ascending order.
pub async fn open(ip: Ipv4Addr, ports: &[u16], timeout_ms: u64) -> Vec<u16> {
    let mut sorted: Vec<u16> = ports.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let checks = sorted.iter().map(|&port| async move {
        let connected = matches!(
            timeout(
                Duration::from_millis(timeout_ms),
                TcpStream::connect((ip, port))
            )
            .await,
            Ok(Ok(_))
        );
        (port, connected)
    });
    futures_util::future::join_all(checks)
        .await
        .into_iter()
        .filter(|(_, connected)| *connected)
        .map(|(port, _)| port)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncWriteExt;
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn reports_only_listening_ports() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let open_port = listener.local_addr().unwrap().port();
        // A port that was free a moment ago and is closed again; neighbours
        // of the open port may belong to tests running in parallel.
        let closed_port = {
            let probe = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
            let port = probe.local_addr().unwrap().port();
            drop(probe);
            port
        };

        // Keep the listener alive until the probe finished.
        let accept = tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let _ = sock.shutdown().await;
            }
        });
        let found = open(
            Ipv4Addr::LOCALHOST,
            &[closed_port, open_port, open_port],
            400,
        )
        .await;
        accept.abort();

        assert_eq!(found, vec![open_port]);
    }
}
