//! SSDP (UPnP) discovery: who answers an M-SEARCH, and what its device
//! description says it is.

use futures_util::FutureExt;
use std::net::Ipv4Addr;
use std::time::Duration;

use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, UdpSocket};
use tokio::time::{timeout, timeout_at};

const SSDP_GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
const SSDP_PORT: u16 = 1900;
const MAX_DESCRIPTION: usize = 256 * 1024;

pub const M_SEARCH: &str = "M-SEARCH * HTTP/1.1\r\n\
HOST: 239.255.255.250:1900\r\n\
MAN: \"ssdp:discover\"\r\n\
MX: 1\r\n\
ST: ssdp:all\r\n\
\r\n";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SsdpResponse {
    /// URL of the device description XML.
    pub location: String,
    pub server: String,
    /// Search target the device matched, e.g. `urn:schemas-upnp-org:device:MediaRenderer:1`.
    pub st: String,
}

/// Parses one M-SEARCH answer (HTTP/1.1 200 OK plus headers).
pub fn parse_response(text: &str) -> Option<SsdpResponse> {
    let mut location = None;
    let mut server = String::new();
    let mut st = String::new();
    for line in text.split("\r\n").skip(1) {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match key.to_ascii_uppercase().as_str() {
            "LOCATION" => location = Some(value.to_owned()),
            "SERVER" => server = value.to_owned(),
            "ST" => st = value.to_owned(),
            _ => {}
        }
    }
    location.map(|location| SsdpResponse {
        location,
        server,
        st,
    })
}

/// Listens on one local address: sends M-SEARCH and collects answers until
/// the deadline, or until `quiesce` has passed without a new answer. `None`
/// when the address cannot join the group.
async fn listen_on(
    ip: Ipv4Addr,
    deadline: tokio::time::Instant,
    quiesce: Duration,
) -> Option<Vec<(Ipv4Addr, SsdpResponse)>> {
    // socket2 is needed for the multicast interface option; tokio's UdpSocket
    // does not expose it.
    let raw = socket2::Socket::new(
        socket2::Domain::IPV4,
        socket2::Type::DGRAM,
        Some(socket2::Protocol::UDP),
    )
    .ok()?;
    raw.set_nonblocking(true).ok()?;
    raw.bind(&socket2::SockAddr::from(std::net::SocketAddr::from((
        ip, 0,
    ))))
    .ok()?;
    // Receive the group on this interface and send through it too.
    raw.join_multicast_v4(&SSDP_GROUP, &ip).ok()?;
    let _ = raw.set_multicast_if_v4(&ip);
    let _ = raw.set_multicast_ttl_v4(2);
    let socket = UdpSocket::from_std(raw.into()).ok()?;
    socket
        .send_to(M_SEARCH.as_bytes(), (SSDP_GROUP, SSDP_PORT))
        .await
        .ok()?;
    let mut out = Vec::new();
    let mut buf = vec![0u8; 2048];
    let mut last_hit = tokio::time::Instant::now();
    loop {
        let wait_until = deadline.min(last_hit + quiesce);
        let Ok(Ok((n, from))) = timeout_at(wait_until, socket.recv_from(&mut buf)).await else {
            break;
        };
        last_hit = tokio::time::Instant::now();
        let Ok(text) = std::str::from_utf8(&buf[..n]) else {
            continue;
        };
        let std::net::IpAddr::V4(from_v4) = from.ip() else {
            continue;
        };
        if let Some(resp) = parse_response(text) {
            out.push((from_v4, resp));
        }
    }
    Some(out)
}

/// Stops listening when no new answer has arrived for this long.
const QUIESCE: Duration = Duration::from_millis(800);

/// Sends M-SEARCH from every local address and collects answers until the
/// line goes quiet or `duration_ms` have passed. Returns `(responder,
/// response)` pairs; duplicates across several interfaces are expected and
/// removed by the caller.
pub async fn discover(local_ips: &[Ipv4Addr], duration_ms: u64) -> Vec<(Ipv4Addr, SsdpResponse)> {
    let deadline = tokio::time::Instant::now() + Duration::from_millis(duration_ms);
    let per_socket = futures_util::future::join_all(
        local_ips
            .iter()
            .map(|&ip| listen_on(ip, deadline, QUIESCE).map(|hits| hits.unwrap_or_default())),
    )
    .await;
    per_socket.into_iter().flatten().collect()
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Description {
    /// UPnP device type, e.g. `urn:schemas-upnp-org:device:MediaRenderer:1`.
    pub device_type: Option<String>,
    pub friendly_name: Option<String>,
    pub manufacturer: Option<String>,
    pub model_name: Option<String>,
    pub model_number: Option<String>,
}

#[derive(Deserialize)]
struct Root {
    device: DeviceNode,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DeviceNode {
    device_type: Option<String>,
    friendly_name: Option<String>,
    manufacturer: Option<String>,
    model_name: Option<String>,
    model_number: Option<String>,
}

/// Reads the root device of a description document.
pub fn parse_description(xml: &str) -> Option<Description> {
    let root: Root = quick_xml::de::from_str(xml.trim_start_matches('\u{feff}').trim()).ok()?;
    Some(Description {
        device_type: root.device.device_type,
        friendly_name: root.device.friendly_name,
        manufacturer: root.device.manufacturer,
        model_name: root.device.model_name,
        model_number: root.device.model_number,
    })
}

/// Splits `http://host:port/path` into `(host:port, path)`.
fn split_location(location: &str) -> Option<(String, String)> {
    let rest = location.strip_prefix("http://")?;
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let authority = authority.to_ascii_lowercase();
    let authority = if authority.contains(':') {
        authority
    } else {
        format!("{authority}:80")
    };
    Some((authority, path.to_owned()))
}

/// GETs the description behind a LOCATION header with a plain HTTP/1.0 request
/// (descriptions are tiny and never TLS).
pub async fn fetch_description(location: &str, timeout_ms: u64) -> Option<Description> {
    let (authority, path) = split_location(location)?;
    let mut stream = timeout(
        Duration::from_millis(timeout_ms),
        TcpStream::connect(authority.as_str()),
    )
    .await
    .ok()?
    .ok()?;
    let request = format!("GET {path} HTTP/1.0\r\nHOST: {authority}\r\nCONNECTION: close\r\n\r\n");
    timeout(
        Duration::from_millis(timeout_ms),
        stream.write_all(request.as_bytes()),
    )
    .await
    .ok()?
    .ok()?;
    let mut raw = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let n = timeout(Duration::from_millis(timeout_ms), stream.read(&mut chunk))
            .await
            .ok()?
            .ok()?;
        if n == 0 || raw.len() >= MAX_DESCRIPTION {
            break;
        }
        raw.extend_from_slice(&chunk[..n]);
    }
    let text = String::from_utf8_lossy(&raw);
    let body = text.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or(&text);
    parse_description(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_search_answers() {
        let resp = parse_response(
            "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age=1800\r\nEXT:\r\n\
             LOCATION: http://192.168.1.1:5000/rootDesc.xml\r\nSERVER: Linux UPnP/1.0\r\n\
             ST: urn:schemas-upnp-org:device:InternetGatewayDevice:1\r\n\r\n",
        )
        .unwrap();
        assert_eq!(resp.location, "http://192.168.1.1:5000/rootDesc.xml");
        assert_eq!(resp.server, "Linux UPnP/1.0");
        assert_eq!(
            resp.st,
            "urn:schemas-upnp-org:device:InternetGatewayDevice:1"
        );
        assert!(parse_response("HTTP/1.1 200 OK\r\nST: ssdp:all\r\n\r\n").is_none());
    }

    #[test]
    fn parses_description_root_device() {
        let xml = r#"<?xml version="1.0"?>
<root xmlns="urn:schemas-upnp-org:device-1-0">
  <device>
    <deviceType>urn:schemas-upnp-org:device:MediaRenderer:1</deviceType>
    <friendlyName>客厅的小米电视</friendlyName>
    <manufacturer>Xiaomi</manufacturer>
    <modelName>Mi TV</modelName>
    <deviceList><device><friendlyName>ignored nested</friendlyName></device></deviceList>
  </device>
</root>"#;
        let d = parse_description(xml).unwrap();
        assert_eq!(
            d.device_type.as_deref(),
            Some("urn:schemas-upnp-org:device:MediaRenderer:1")
        );
        assert_eq!(d.friendly_name.as_deref(), Some("客厅的小米电视"));
        assert_eq!(d.model_name.as_deref(), Some("Mi TV"));
        assert!(parse_description("<root><device><friendlyName>no model").is_none());
    }

    #[test]
    fn splits_locations() {
        assert_eq!(
            split_location("http://192.168.1.1:2869/upnphost/udhisapi.dll?content=uuid"),
            Some((
                "192.168.1.1:2869".to_owned(),
                "/upnphost/udhisapi.dll?content=uuid".to_owned()
            ))
        );
        assert_eq!(
            split_location("http://192.168.1.5/desc.xml"),
            Some(("192.168.1.5:80".to_owned(), "/desc.xml".to_owned()))
        );
        assert_eq!(split_location("https://x/desc.xml"), None);
    }

    #[tokio::test]
    async fn fetches_description_over_http() {
        use tokio::net::TcpListener;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let body = "<root><device><deviceType>urn:x</deviceType><friendlyName>Box</friendlyName></device></root>";
        let len = body.len();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let mut req = vec![0u8; 1024];
                let _ = tokio::io::AsyncReadExt::read(&mut sock, &mut req).await;
                let resp = format!("HTTP/1.0 200 OK\r\nContent-Type: text/xml\r\nContent-Length: {len}\r\n\r\n{body}");
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });
        let d = fetch_description(&format!("http://127.0.0.1:{port}/desc.xml"), 1500).await;
        assert_eq!(d.unwrap().friendly_name.as_deref(), Some("Box"));
    }
}
