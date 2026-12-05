//! DNS lookups against several servers at once, over UDP and over HTTPS.

use std::error::Error;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use crate::api::model::{DnsRecord, DnsResult};
use crate::lan::dns;

/// Record types the UI offers, with their numbers.
pub const TYPES: [(&str, u16); 7] = [
    ("A", dns::TYPE_A),
    ("AAAA", dns::TYPE_AAAA),
    ("CNAME", dns::TYPE_CNAME),
    ("MX", dns::TYPE_MX),
    ("TXT", dns::TYPE_TXT),
    ("PTR", dns::TYPE_PTR),
    ("SRV", dns::TYPE_SRV),
];

/// Well-known public resolvers, for the server picker.
pub const PUBLIC_SERVERS: [(&str, &str); 5] = [
    ("阿里 DNS", "223.5.5.5"),
    ("腾讯 DNSPod", "119.29.29.29"),
    ("114DNS", "114.114.114.114"),
    ("Google", "8.8.8.8"),
    ("Cloudflare", "1.1.1.1"),
];

/// DNS-over-HTTPS resolvers that answer the same JSON API.
pub const DOH_SERVERS: [(&str, &str); 2] = [
    ("阿里 DoH", "https://dns.alidns.com/resolve"),
    ("Google DoH", "https://dns.google/resolve"),
];

/// How long to wait for one UDP server.
pub const TIMEOUT_MS: u64 = 2000;

/// How long one HTTPS request to a DoH resolver may take.
const DOH_TIMEOUT_MS: u64 = 5000;

/// Reads a record type name ("a", "TXT", or a number).
pub fn record_type(name: &str) -> Result<(String, u16), String> {
    for (label, number) in TYPES {
        if name.trim().eq_ignore_ascii_case(label) {
            return Ok((label.to_owned(), number));
        }
    }
    let number: u16 = name.trim().parse().map_err(|_| {
        format!("不支持的记录类型「{name}」，可用：A、AAAA、CNAME、MX、TXT、PTR、SRV")
    })?;
    Ok((format!("TYPE{number}"), number))
}

/// `8.8.8.8` becomes `8.8.8.8.in-addr.arpa`, the name a PTR lookup needs.
pub fn ptr_name(text: &str) -> String {
    let text = text.trim();
    if text.ends_with(".in-addr.arpa") {
        return text.to_owned();
    }
    match text.parse::<Ipv4Addr>() {
        Ok(ip) => format!(
            "{}.in-addr.arpa",
            ip.octets()
                .iter()
                .rev()
                .map(u8::to_string)
                .collect::<Vec<_>>()
                .join(".")
        ),
        Err(_) => text.to_owned(),
    }
}

/// The DNS servers the active adapters were configured with, without
/// duplicates.
pub fn system_servers() -> Vec<Ipv4Addr> {
    let mut out: Vec<Ipv4Addr> = Vec::new();
    for net in crate::sys::local_nets().unwrap_or_default() {
        for server in net.dns {
            if !out.contains(&server) {
                out.push(server);
            }
        }
    }
    out
}

fn label(rtype: u16) -> String {
    TYPES
        .iter()
        .find(|(_, number)| *number == rtype)
        .map_or_else(|| format!("TYPE{rtype}"), |(label, _)| (*label).to_owned())
}

/// A server to ask: the adapters' own servers, a UDP resolver, or a
/// DNS-over-HTTPS endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    System,
    Udp(SocketAddr),
    Doh(String),
}

impl Target {
    /// Reads "system" (or nothing), an IPv4 address, or an `https://` URL.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.is_empty() || text == "system" {
            return Some(Self::System);
        }
        if let Some(rest) = text.strip_prefix("https://") {
            return Some(Self::Doh(format!("https://{}", rest.trim_end_matches('/'))));
        }
        text.parse::<Ipv4Addr>()
            .ok()
            .map(|ip| Self::Udp(SocketAddr::new(IpAddr::V4(ip), 53)))
    }

    fn label(&self) -> String {
        match self {
            Self::System => "系统".to_owned(),
            Self::Udp(addr) => addr.ip().to_string(),
            Self::Doh(url) => url.clone(),
        }
    }
}

fn to_records(answers: Vec<dns::Answer>) -> Vec<DnsRecord> {
    answers
        .into_iter()
        .map(|a| DnsRecord {
            name: a.name,
            rtype: label(a.rtype),
            ttl: a.ttl,
            data: a.data,
        })
        .collect()
}

fn result(server: String, started: Instant, outcome: Result<Vec<DnsRecord>, String>) -> DnsResult {
    let rtt_ms = u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX);
    let answered = outcome.is_ok();
    let error = outcome.as_ref().err().cloned();
    DnsResult {
        server,
        rtt_ms: answered.then_some(rtt_ms),
        records: outcome.unwrap_or_default(),
        error,
    }
}

async fn ask(target: &Target, name: &str, qtype: u16) -> DnsResult {
    match target {
        Target::System => {
            let started = Instant::now();
            let outcome = match system_servers().first().copied() {
                Some(server) => udp_lookup(IpAddr::V4(server), name, qtype).await,
                None => Err("没有配置 DNS 服务器".to_owned()),
            };
            result("系统".to_owned(), started, outcome)
        }
        Target::Udp(server) => {
            let started = Instant::now();
            let outcome = udp_lookup(server.ip().to_canonical(), name, qtype).await;
            result(server.ip().to_string(), started, outcome)
        }
        Target::Doh(url) => {
            let client = match super::httpx::client() {
                Ok(client) => client,
                Err(error) => return result(url.clone(), Instant::now(), Err(error)),
            };
            // Connect before the clock starts: the handshake is not the
            // server's doing, and real clients reuse the connection.
            let _ = client
                .head(url)
                .timeout(Duration::from_millis(DOH_TIMEOUT_MS))
                .send()
                .await;
            let started = Instant::now();
            let outcome = doh_lookup(&client, url, name, qtype).await;
            result(url.clone(), started, outcome)
        }
    }
}

async fn udp_lookup(server: IpAddr, name: &str, qtype: u16) -> Result<Vec<DnsRecord>, String> {
    let port = 53u16;
    let answer = dns::udp_query(SocketAddr::new(server, port), None, name, qtype, TIMEOUT_MS).await;
    answer
        .map(to_records)
        .ok_or_else(|| format!("{TIMEOUT_MS} 毫秒内没有应答"))
}

/// Asks every server at once; the results come back in the same order.
pub async fn query(targets: &[Target], name: &str, qtype: u16) -> Vec<DnsResult> {
    let name = if qtype == dns::TYPE_PTR {
        ptr_name(name)
    } else {
        name.trim().to_owned()
    };
    let asks = targets.iter().map(|target| ask(target, &name, qtype));
    futures_util::future::join_all(asks)
        .await
        .into_iter()
        .zip(targets)
        .map(|(mut outcome, target)| {
            outcome.server = target.label();
            outcome
        })
        .collect()
}

#[derive(serde::Deserialize)]
struct JsonAnswer {
    name: String,
    #[serde(rename = "type", alias = "Type")]
    rtype: u16,
    #[serde(default, alias = "ttl", alias = "TTL")]
    ttl: u32,
    data: String,
}

#[derive(serde::Deserialize)]
struct JsonReply {
    #[serde(default, alias = "Status")]
    status: i32,
    #[serde(default, alias = "answer", alias = "Answer")]
    answers: Vec<JsonAnswer>,
}

/// Asks a resolver that speaks the JSON API over HTTPS
/// (`/resolve?name=…&type=…`).
async fn doh_lookup(
    client: &reqwest::Client,
    base: &str,
    name: &str,
    qtype: u16,
) -> Result<Vec<DnsRecord>, String> {
    let url = format!("{base}?name={}&type={qtype}", percent_encode(name));
    let response = client
        .get(&url)
        .header("accept", "application/dns-json")
        .timeout(Duration::from_millis(DOH_TIMEOUT_MS))
        .send()
        .await
        .map_err(|e| format!("HTTPS 请求失败：{}", short_error(&e)))?;
    if !response.status().is_success() {
        return Err(format!("HTTPS 状态码 {}", response.status().as_u16()));
    }
    let reply: JsonReply = response
        .json()
        .await
        .map_err(|e| format!("无法解析应答：{e}"))?;
    if reply.status != 0 {
        return Err(format!("服务器返回状态 {}", reply.status));
    }
    Ok(reply
        .answers
        .into_iter()
        .map(|a| DnsRecord {
            name: a.name,
            rtype: label(a.rtype),
            ttl: a.ttl,
            data: a.data,
        })
        .collect())
}

/// The error text without the URL (and whatever query it carried).
fn short_error(error: &reqwest::Error) -> String {
    if error.is_timeout() {
        "超时".to_owned()
    } else if let Some(source) = error.source() {
        source.to_string()
    } else {
        error.to_string()
    }
}

/// Percent-encodes everything outside the unreserved set.
fn percent_encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (byte as char).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_types_are_read_case_insensitively() {
        assert_eq!(record_type("a"), Ok(("A".to_owned(), 1)));
        assert_eq!(record_type(" Txt "), Ok(("TXT".to_owned(), 16)));
        assert_eq!(record_type("99"), Ok(("TYPE99".to_owned(), 99)));
        assert!(record_type("NOPE").unwrap_err().contains("NOPE"));
    }

    #[test]
    fn ptr_names_reverse_the_address() {
        assert_eq!(ptr_name("8.8.8.8"), "8.8.8.8.in-addr.arpa");
        assert_eq!(ptr_name("192.168.1.20"), "20.1.168.192.in-addr.arpa");
        assert_eq!(ptr_name("1.0.0.127.in-addr.arpa"), "1.0.0.127.in-addr.arpa");
        assert_eq!(ptr_name("not-an-ip"), "not-an-ip");
    }

    #[test]
    fn targets_come_in_three_kinds() {
        assert_eq!(Target::parse("system"), Some(Target::System));
        assert_eq!(Target::parse(""), Some(Target::System));
        assert_eq!(
            Target::parse("223.5.5.5"),
            Some(Target::Udp(SocketAddr::new(
                IpAddr::V4(Ipv4Addr::new(223, 5, 5, 5)),
                53
            )))
        );
        assert_eq!(
            Target::parse("https://dns.google/resolve/"),
            Some(Target::Doh("https://dns.google/resolve".to_owned()))
        );
        assert_eq!(Target::parse("example.com"), None);
        assert_eq!(
            Target::parse("https://x/resolve").unwrap().label(),
            "https://x/resolve"
        );
    }

    #[test]
    fn json_replies_of_the_public_resolvers_are_read() {
        let reply: JsonReply = serde_json::from_str(
            r#"{"Status":0,"Answer":[{"name":"example.com.","type":1,"TTL":23452,"data":"93.184.216.34"}]}"#,
        )
        .unwrap();
        assert_eq!((reply.answers[0].ttl, reply.answers[0].rtype), (23452, 1));
        let lower: JsonReply = serde_json::from_str(
            r#"{"status":0,"answer":[{"name":"example.com.","type":28,"ttl":300,"data":"2606:2800::1"}]}"#,
        )
        .unwrap();
        assert_eq!(lower.answers[0].rtype, 28);
        let failed: JsonReply = serde_json::from_str(r#"{"Status":3}"#).unwrap();
        assert_eq!((failed.status, failed.answers.len()), (3, 0));
    }

    #[test]
    fn names_are_encoded_for_a_query_string() {
        assert_eq!(percent_encode("example.com"), "example.com");
        assert_eq!(percent_encode("a b&c"), "a%20b%26c");
        assert_eq!(percent_encode("中.com"), "%E4%B8%AD.com");
    }
}
