//! A download/upload speed test: several HTTP connections run for a fixed
//! time and the bytes that went through are counted.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use bytes::Bytes;
use futures_util::{Stream, StreamExt};
use tokio_util::sync::CancellationToken;

use crate::api::model::{SpeedEvent, SpeedNode, SpeedResult};

/// Seconds each phase lasts.
pub const PHASE: Duration = Duration::from_secs(10);

/// Connections opened at once.
pub const CONNECTIONS: usize = 4;

const REPORT_EVERY: Duration = Duration::from_millis(500);
const CHUNK: usize = 64 * 1024;

/// The endpoints the test can run against.
pub fn nodes() -> Vec<SpeedNode> {
    vec![SpeedNode {
        name: "Cloudflare".to_owned(),
        // One response is capped in size by the server; a larger request
        // is refused, so the download asks again until its time is up.
        download_url: "https://speed.cloudflare.com/__down?bytes=25000000".to_owned(),
        upload_url: "https://speed.cloudflare.com/__up".to_owned(),
    }]
}

/// Mbit/s for `bytes` moved in `duration`.
pub fn mbps(bytes: u64, duration: Duration) -> f64 {
    if duration.is_zero() {
        return 0.0;
    }
    bytes as f64 * 8.0 / duration.as_secs_f64() / 1e6
}

/// Host and port of an HTTP(S) URL, for the latency probe.
pub fn endpoint(url: &str) -> Option<(String, u16)> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let default_port = if scheme == "https" { 443 } else { 80 };
    // "[::1]:8080" keeps its colons to itself.
    if let Some(bracketed) = authority.strip_prefix('[') {
        let (host, tail) = bracketed.split_once(']')?;
        let port = match tail.strip_prefix(':') {
            Some(port) => port.parse().ok()?,
            None => default_port,
        };
        return Some((host.to_owned(), port));
    }
    match authority.rsplit_once(':') {
        Some((host, port)) => port.parse::<u16>().ok().map(|port| (host.to_owned(), port)),
        None => Some((authority.to_owned(), default_port)),
    }
}

/// Rounds to one decimal, and never shows a bogus negative.
fn round(value: f64) -> f64 {
    (value.max(0.0) * 10.0).round() / 10.0
}

/// Shortest of three TCP handshakes to the download endpoint.
pub async fn tcp_ping(url: &str) -> u32 {
    let Some((host, port)) = endpoint(url) else {
        return 0;
    };
    let mut best = u32::MAX;
    for _ in 0..3 {
        let started = Instant::now();
        let Ok(addrs) = tokio::net::lookup_host((host.as_str(), port)).await else {
            return 0;
        };
        let Some(addr) = addrs.into_iter().next() else {
            return 0;
        };
        if tokio::time::timeout(Duration::from_secs(2), tokio::net::TcpStream::connect(addr))
            .await
            .is_ok_and(|result| result.is_ok())
        {
            best = best.min(u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX));
        }
    }
    if best == u32::MAX {
        0
    } else {
        best
    }
}

type Counter = Arc<AtomicU64>;

/// Reads from `url` until `deadline`, asking again whenever a response
/// runs out.
async fn download(
    client: &reqwest::Client,
    url: &str,
    deadline: tokio::time::Instant,
    counter: &Counter,
) -> Result<(), String> {
    while tokio::time::Instant::now() < deadline {
        let response = client
            .get(url)
            .timeout(deadline - tokio::time::Instant::now() + Duration::from_secs(5))
            .send()
            .await
            .map_err(|e| e.without_url().to_string())?;
        if !response.status().is_success() {
            return Err(format!("HTTP {}", response.status().as_u16()));
        }
        let mut body = response.bytes_stream();
        loop {
            match tokio::time::timeout_at(deadline, body.next()).await {
                Err(_) | Ok(None) => break,
                Ok(Some(Err(e))) => return Err(e.without_url().to_string()),
                Ok(Some(Ok(chunk))) => {
                    counter.fetch_add(chunk.len() as u64, Ordering::Relaxed);
                }
            }
        }
    }
    Ok(())
}

/// An endless stream of zero-filled chunks; it ends at the deadline.
fn zero_stream(
    deadline: tokio::time::Instant,
    counter: Counter,
    token: CancellationToken,
) -> impl Stream<Item = Result<Bytes, std::io::Error>> {
    futures_util::stream::unfold((), move |()| {
        let counter = counter.clone();
        let token = token.clone();
        async move {
            if tokio::time::Instant::now() >= deadline || token.is_cancelled() {
                return None;
            }
            counter.fetch_add(CHUNK as u64, Ordering::Relaxed);
            Some((Ok(zero_chunk()), ()))
        }
    })
}

async fn upload(
    client: &reqwest::Client,
    url: &str,
    deadline: tokio::time::Instant,
    counter: &Counter,
    token: &CancellationToken,
) -> Result<(), String> {
    let body =
        reqwest::Body::wrap_stream(zero_stream(deadline, Arc::clone(counter), token.clone()));
    let response = client
        .post(url)
        .header("content-type", "application/octet-stream")
        .timeout(deadline - tokio::time::Instant::now() + Duration::from_secs(5))
        .body(body)
        .send()
        .await
        .map_err(|e| e.without_url().to_string())?;
    if response.status().is_success() {
        Ok(())
    } else {
        Err(format!("HTTP {}", response.status().as_u16()))
    }
}

/// Which way the bytes go, and through which URL.
#[derive(Clone)]
enum Direction {
    Download(String),
    Upload(String),
}

impl Direction {
    fn name(&self) -> &'static str {
        match self {
            Self::Download(_) => "download",
            Self::Upload(_) => "upload",
        }
    }
}

/// Runs `connections` transfers for `duration`, reporting the speed every
/// half second. Returns the bytes that went through.
async fn transfer(
    client: &reqwest::Client,
    direction: Direction,
    duration: Duration,
    connections: usize,
    token: &CancellationToken,
    on_event: &mut impl FnMut(SpeedEvent),
) -> Result<u64, String> {
    let counter = Arc::new(AtomicU64::new(0));
    let deadline = tokio::time::Instant::now() + duration;
    let mut workers = Vec::with_capacity(connections);
    for _ in 0..connections {
        let client = client.clone();
        let direction = direction.clone();
        let counter = Arc::clone(&counter);
        let token = token.clone();
        workers.push(tokio::spawn(async move {
            match &direction {
                Direction::Download(url) => download(&client, url, deadline, &counter).await,
                Direction::Upload(url) => upload(&client, url, deadline, &counter, &token).await,
            }
        }));
    }
    let started = Instant::now();
    let mut reported = 0u64;
    loop {
        if token.is_cancelled() {
            for worker in &workers {
                worker.abort();
            }
            return Err("已取消".to_owned());
        }
        tokio::select! {
            _ = token.cancelled() => {}
            _ = tokio::time::sleep(REPORT_EVERY) => {}
        }
        let total = counter.load(Ordering::Relaxed);
        let progress = (started.elapsed().as_secs_f64() / duration.as_secs_f64()).min(1.0);
        on_event(SpeedEvent {
            phase: direction.name().to_owned(),
            mbps: round(mbps(total - reported, REPORT_EVERY)),
            progress,
            result: None,
        });
        reported = total;
        if Instant::now() >= started + duration {
            break;
        }
    }
    let mut first_error = None;
    for worker in workers {
        match worker.await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                first_error.get_or_insert(e);
            }
            Err(e) => {
                first_error.get_or_insert(e.to_string());
            }
        }
    }
    let total = counter.load(Ordering::Relaxed);
    if total == 0 {
        return Err(first_error.unwrap_or_else(|| "没有传输任何数据".to_owned()));
    }
    Ok(total)
}

/// A shared zero-filled chunk: uploading allocates nothing per chunk.
fn zero_chunk() -> Bytes {
    static ZERO: OnceLock<Bytes> = OnceLock::new();
    ZERO.get_or_init(|| Bytes::from(vec![0u8; CHUNK])).clone()
}

/// Places a phase event, whose progress runs from 0 to 1, on the scale of
/// the whole test: download is the first half, upload the second.
fn scaled(event: SpeedEvent, offset: f64) -> SpeedEvent {
    SpeedEvent {
        progress: offset + event.progress * 0.5,
        ..event
    }
}

/// Latency, then a download phase and an upload phase.
pub async fn measure(
    client: &reqwest::Client,
    node: &SpeedNode,
    duration: Duration,
    connections: usize,
    token: CancellationToken,
    mut on_event: impl FnMut(SpeedEvent),
) -> Result<SpeedResult, String> {
    on_event(SpeedEvent {
        phase: "ping".to_owned(),
        mbps: 0.0,
        progress: 0.0,
        result: None,
    });
    let ping_ms = if token.is_cancelled() {
        0
    } else {
        tcp_ping(&node.download_url).await
    };
    let down = transfer(
        client,
        Direction::Download(node.download_url.clone()),
        duration,
        connections,
        &token,
        &mut |event| on_event(scaled(event, 0.0)),
    )
    .await?;
    let up = transfer(
        client,
        Direction::Upload(node.upload_url.clone()),
        duration,
        connections,
        &token,
        &mut |event| on_event(scaled(event, 0.5)),
    )
    .await?;
    let result = SpeedResult {
        node: node.name.clone(),
        ping_ms,
        download_mbps: round(mbps(down, duration)),
        upload_mbps: round(mbps(up, duration)),
    };
    on_event(SpeedEvent {
        phase: "done".to_owned(),
        mbps: 0.0,
        progress: 1.0,
        result: Some(result.clone()),
    });
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// A local endpoint that streams zeros on GET and swallows whatever is
    /// POSTed.
    async fn fake_server() -> String {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 16 * 1024];
                    let mut head: Vec<u8> = Vec::new();
                    loop {
                        let Ok(n) = socket.read(&mut buf).await else {
                            return;
                        };
                        if n == 0 {
                            return;
                        }
                        head.extend_from_slice(&buf[..n]);
                        if head.windows(4).any(|w| w == b"\r\n\r\n") {
                            break;
                        }
                    }
                    let is_post = head.starts_with(b"POST");
                    if is_post {
                        // The body is chunked: stop at the last-chunk marker.
                        let mut tail: Vec<u8> = Vec::new();
                        let mut seen = 0usize;
                        loop {
                            let Ok(n) = socket.read(&mut buf).await else {
                                return;
                            };
                            if n == 0 {
                                return;
                            }
                            seen += n;
                            tail.extend_from_slice(&buf[..n]);
                            if tail.len() > 8 {
                                tail.drain(..tail.len() - 8);
                            }
                            if tail.ends_with(b"0\r\n\r\n") || seen > 512 * 1024 * 1024 {
                                break;
                            }
                        }
                        let _ = socket
                            .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok")
                            .await;
                    } else {
                        let _ = socket
                            .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 1000000000\r\n\r\n")
                            .await;
                        let zeros = vec![0u8; CHUNK];
                        while socket.write_all(&zeros).await.is_ok() {}
                    }
                });
            }
        });
        base
    }

    #[test]
    fn rates_and_endpoints_are_read() {
        assert_eq!(mbps(1_000_000, Duration::from_secs(1)), 8.0);
        assert_eq!(mbps(1_250_000, Duration::from_millis(500)), 20.0);
        assert_eq!(mbps(10, Duration::ZERO), 0.0);
        assert_eq!(
            endpoint("https://speed.cloudflare.com/__down?bytes=1"),
            Some(("speed.cloudflare.com".to_owned(), 443))
        );
        assert_eq!(
            endpoint("http://127.0.0.1:8080/x"),
            Some(("127.0.0.1".to_owned(), 8080))
        );
        assert_eq!(endpoint("http://[::1]/"), Some(("::1".to_owned(), 80)));
        assert_eq!(
            endpoint("https://[2001:db8::1]:8443/x"),
            Some(("2001:db8::1".to_owned(), 8443))
        );
        assert_eq!(endpoint("ftp://x"), Some(("x".to_owned(), 80)));
        assert_eq!(endpoint("no scheme"), None);
    }

    #[tokio::test]
    async fn measures_against_a_local_server() {
        let base = fake_server().await;
        let node = SpeedNode {
            name: "local".to_owned(),
            download_url: format!("{base}/down"),
            upload_url: format!("{base}/up"),
        };
        let client = crate::tools::httpx::client().unwrap();
        let mut events = Vec::new();
        let result = measure(
            &client,
            &node,
            Duration::from_millis(1200),
            2,
            CancellationToken::new(),
            |event| events.push(event),
        )
        .await
        .unwrap();

        assert!(result.download_mbps > 1.0, "{result:?}");
        assert!(result.upload_mbps > 1.0, "{result:?}");
        assert_eq!(result.node, "local");
        let phases: Vec<String> = events.iter().map(|e| e.phase.clone()).collect();
        assert!(phases.contains(&"download".to_owned()));
        assert!(phases.contains(&"upload".to_owned()));
        assert_eq!(phases.last().unwrap(), "done");
    }

    #[tokio::test]
    async fn an_unreachable_endpoint_is_an_error() {
        // Bind and drop a listener: the port is closed right after.
        let probe = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let base = format!("http://{}", probe.local_addr().unwrap());
        drop(probe);
        let node = SpeedNode {
            name: "closed".to_owned(),
            download_url: format!("{base}/down"),
            upload_url: format!("{base}/up"),
        };
        let client = crate::tools::httpx::client().unwrap();
        let error = measure(
            &client,
            &node,
            Duration::from_millis(300),
            1,
            CancellationToken::new(),
            |_| {},
        )
        .await
        .unwrap_err();
        assert!(!error.is_empty());
    }
}
