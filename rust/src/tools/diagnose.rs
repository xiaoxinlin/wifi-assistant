//! The diagnosis wizard: a fixed sequence of checks, each with a verdict
//! and, when something is wrong, what to do about it.

use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

use tokio_util::sync::CancellationToken;

use crate::api::model::{DiagnoseCheck, DiagnoseEvent, PingStats};
use crate::lan::dns;
use crate::sys::LocalNet;
use crate::tools::{dnsx, httpx, ping};

/// A public address that answers ICMP, used to tell "no route out" from
/// "DNS is broken".
pub const INTERNET_PROBE: Ipv4Addr = Ipv4Addr::new(223, 5, 5, 5);

/// A page that is reachable from mainland China without a proxy.
pub const WEB_PROBE: &str = "https://www.baidu.com";

/// A name every working resolver knows.
pub const NAME_PROBE: &str = "www.baidu.com";

const PROBES: u32 = 4;

pub const OK: &str = "ok";
pub const WARN: &str = "warn";
pub const FAIL: &str = "fail";

/// The adapter the outside world is reached through: the one with a default
/// gateway, else the first one.
pub fn primary_net(nets: &[LocalNet]) -> Option<&LocalNet> {
    nets.iter()
        .find(|net| net.gateway.is_some())
        .or_else(|| nets.first())
}

/// `169.254.x.x`: the adapter asked for an address and never got one.
pub fn is_automatic_private(ip: Ipv4Addr) -> bool {
    ip.octets()[0] == 169 && ip.octets()[1] == 254
}

/// Milliseconds as people read them: a bare "0" looks like nothing was
/// measured, where it means "under a millisecond".
fn ms(avg_ms: u32) -> String {
    if avg_ms == 0 {
        "<1".to_owned()
    } else {
        avg_ms.to_string()
    }
}

fn check(id: &str, title: &str, status: &str, detail: String, advice: &str) -> DiagnoseCheck {
    DiagnoseCheck {
        id: id.to_owned(),
        title: title.to_owned(),
        status: status.to_owned(),
        detail,
        advice: advice.to_owned(),
    }
}

/// The network check needs no probing.
pub fn network_check(net: Option<&LocalNet>) -> DiagnoseCheck {
    match net {
        None => check(
            "network",
            "网络连接",
            FAIL,
            "没有可用的 IPv4 网络".to_owned(),
            "连接 Wi-Fi 或插上网线后重新诊断。",
        ),
        Some(net) if is_automatic_private(net.ipv4) => check(
            "network",
            "网络连接",
            FAIL,
            format!("{} 没有从路由器拿到地址（{}）", net.name, net.ipv4),
            "在路由器上确认 DHCP 已开启；或忘记此 Wi-Fi 后重新连接，或重新插拔网线。",
        ),
        Some(net) => check(
            "network",
            "网络连接",
            OK,
            format!(
                "已连接 {}，地址 {}/{prefix}",
                net.name,
                net.ipv4,
                prefix = net.prefix
            ),
            "",
        ),
    }
}

/// Pings an address `PROBES` times and summarises.
async fn probe(address: Ipv4Addr) -> PingStats {
    let mut tally = ping::Tally::default();
    for _ in 0..PROBES {
        let reply =
            tokio::task::spawn_blocking(move || crate::sys::echo_blocking(address, 1000, 64))
                .await
                .unwrap_or(None);
        tally.record(reply.map(|r| r.rtt_ms));
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    tally.stats(PROBES)
}

/// What the gateway numbers mean.
pub fn verdict_for_gateway(stats: &PingStats) -> (&'static str, String, &'static str) {
    let loss = stats.loss_percent;
    if stats.received == 0 {
        (
            FAIL,
            format!("网关没有回应（0/{PROBES}）"),
            "靠近路由器或重新插拔网线；仍不行就重启路由器。",
        )
    } else if loss >= 50 || stats.avg_ms > 100 {
        (
            WARN,
            format!("网关丢包 {loss}%，平均 {} ms", ms(stats.avg_ms)),
            "Wi-Fi 信号弱或有干扰：靠近路由器，或换用网线。",
        )
    } else {
        (
            OK,
            format!("网关回应正常，平均 {} ms，丢包 {loss}%", ms(stats.avg_ms)),
            "",
        )
    }
}

/// What the DNS outcome means.
pub fn verdict_for_dns(
    server: Option<Ipv4Addr>,
    answer: &Option<Vec<dns::Answer>>,
    rtt_ms: u32,
) -> DiagnoseCheck {
    let advice = "把 DNS 服务器改为 223.5.5.5（阿里）或 119.29.29.29（腾讯）。";
    match (server, answer) {
        (None, _) => check(
            "dns",
            "域名解析",
            FAIL,
            "没有配置 DNS 服务器".to_owned(),
            advice,
        ),
        (Some(_), None) => check(
            "dns",
            "域名解析",
            FAIL,
            "系统 DNS 没有应答".to_owned(),
            advice,
        ),
        (Some(server), Some(answers)) if answers.is_empty() => check(
            "dns",
            "域名解析",
            WARN,
            format!("系统 DNS {server} 应答了，但没有 {NAME_PROBE} 的记录"),
            advice,
        ),
        (Some(server), Some(answers)) => check(
            "dns",
            "域名解析",
            OK,
            format!(
                "系统 DNS {server} 解析 {NAME_PROBE} → {}，{rtt_ms} ms",
                answers[0].data
            ),
            "",
        ),
    }
}

/// Whether the outside world answers, by ping and by a web page together.
pub fn verdict_for_internet(
    ping_stats: &PingStats,
    web: &Result<(u16, u128), String>,
) -> DiagnoseCheck {
    let reachable = ping_stats.received >= 2;
    match (reachable, web) {
        (true, _) => check(
            "internet",
            "外网连通",
            OK,
            format!(
                "可以到达外网（{INTERNET_PROBE} 回应 {} 次，平均 {} ms）",
                ping_stats.received,
                ms(ping_stats.avg_ms)
            ),
            "",
        ),
        (false, Ok(_)) => check(
            "internet",
            "外网连通",
            WARN,
            format!("{INTERNET_PROBE} 不回应 ping，但网页能打开"),
            "多为运营商或防火墙屏蔽了 ping，不影响使用。",
        ),
        (false, Err(_)) => check(
            "internet",
            "外网连通",
            FAIL,
            format!("无法到达外网（{INTERNET_PROBE} 0/{PROBES}，网页也打不开）"),
            "检查光猫和路由器的指示灯，确认宽带未欠费；联系运营商。",
        ),
    }
}

fn web_check(web: &Result<(u16, u128), String>) -> DiagnoseCheck {
    match web {
        Ok((200..=399, ms)) => check(
            "http",
            "网页访问",
            OK,
            format!("{WEB_PROBE} 打开正常（{ms} ms）"),
            "",
        ),
        Ok((status, _)) => check(
            "http",
            "网页访问",
            WARN,
            format!("{WEB_PROBE} 返回了状态码 {status}"),
            "可能是网关的认证页面：打开浏览器完成登录。",
        ),
        Err(error) => check(
            "http",
            "网页访问",
            FAIL,
            format!("打不开网页：{error}"),
            "能 ping 通外网却打不开网页，多为 DNS 问题：更换 DNS 服务器。",
        ),
    }
}

fn wifi_check(net: Option<&LocalNet>) -> Option<DiagnoseCheck> {
    let net = net?;
    if !net.is_wifi {
        return None;
    }
    match crate::wifi::connection() {
        Ok(connection) if connection.signal < 35 => Some(check(
            "wifi",
            "Wi-Fi 信号",
            WARN,
            format!(
                "信号很弱（{}%，{} dBm）",
                connection.signal, connection.rssi
            ),
            "靠近路由器，或调整路由器天线的方向。",
        )),
        Ok(connection) => Some(check(
            "wifi",
            "Wi-Fi 信号",
            OK,
            format!(
                "信号 {}%（{} dBm），{} 信道 {}",
                connection.signal, connection.rssi, connection.band, connection.channel
            ),
            "",
        )),
        Err(_) => None,
    }
}

/// One line for the end of the report.
pub fn summary(checks: &[DiagnoseCheck]) -> String {
    let failures = checks.iter().filter(|c| c.status == FAIL).count();
    let warnings = checks.iter().filter(|c| c.status == WARN).count();
    match (failures, warnings) {
        (0, 0) => format!("网络正常，{} 项检查全部通过。", checks.len()),
        (0, many) => format!("基本正常，有 {many} 项需要留意。"),
        (many, _) => format!("发现 {many} 个问题，请按提示逐项处理。"),
    }
}

/// Reports the checks that were added since the last call.
fn flush(checks: &[DiagnoseCheck], reported: &mut usize, sink: &mut impl FnMut(DiagnoseEvent)) {
    for check in &checks[*reported..] {
        sink(DiagnoseEvent {
            check: Some(check.clone()),
            done: false,
            summary: String::new(),
        });
    }
    *reported = checks.len();
}

/// Runs every check in order, reporting each one as it finishes.
pub async fn run(
    client: &reqwest::Client,
    token: CancellationToken,
    mut sink: impl FnMut(DiagnoseEvent),
) -> Result<(), String> {
    let nets = crate::sys::local_nets().unwrap_or_default();
    let primary = primary_net(&nets);
    let mut checks = Vec::new();
    let mut reported = 0;

    checks.push(network_check(primary));

    // Gateway.
    if let Some(gateway) = primary.and_then(|net| net.gateway) {
        let (status, detail, advice) = verdict_for_gateway(&probe(gateway).await);
        checks.push(check("gateway", "网关", status, detail, advice));
    } else if primary.is_some() {
        checks.push(check(
            "gateway",
            "网关",
            WARN,
            "这张网卡没有设置默认网关".to_owned(),
            "只影响上网，不影响访问局域网设备。",
        ));
    }
    flush(&checks, &mut reported, &mut sink);

    // DNS.
    let server = dnsx::system_servers().first().copied();
    let started = Instant::now();
    let answer = match server {
        Some(server) => {
            dns::udp_query(
                std::net::SocketAddr::new(server.into(), 53),
                None,
                NAME_PROBE,
                dns::TYPE_A,
                2000,
            )
            .await
        }
        None => None,
    };
    let rtt_ms = u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX);
    checks.push(verdict_for_dns(server, &answer, rtt_ms));
    flush(&checks, &mut reported, &mut sink);

    if token.is_cancelled() {
        return Ok(());
    }

    // Outside world: a ping and a web page, judged together.
    let ping_stats = probe(INTERNET_PROBE).await;
    let started = Instant::now();
    let web = httpx::status(client, WEB_PROBE, 6000)
        .await
        .map(|status| (status, started.elapsed().as_millis()));
    checks.push(verdict_for_internet(&ping_stats, &web));
    checks.push(web_check(&web));
    if let Some(wifi) = wifi_check(primary) {
        checks.push(wifi);
    }
    flush(&checks, &mut reported, &mut sink);

    sink(DiagnoseEvent {
        check: None,
        done: true,
        summary: summary(&checks),
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stats(received: u32, avg_ms: u32) -> PingStats {
        PingStats {
            sent: PROBES,
            received,
            loss_percent: (PROBES - received) * 100 / PROBES,
            min_ms: 0,
            avg_ms,
            max_ms: 0,
        }
    }

    fn net(ip: [u8; 4], gateway: Option<[u8; 4]>, wifi: bool) -> LocalNet {
        LocalNet {
            name: "WLAN".to_owned(),
            ipv4: Ipv4Addr::from(ip),
            prefix: 24,
            gateway: gateway.map(Ipv4Addr::from),
            is_wifi: wifi,
            if_index: 1,
            dns: vec![Ipv4Addr::new(192, 168, 1, 1)],
            mac: None,
        }
    }

    #[test]
    fn the_default_route_wins() {
        let nets = [
            net([10, 0, 0, 5], None, false),
            net([192, 168, 1, 8], Some([192, 168, 1, 1]), true),
        ];
        assert_eq!(
            primary_net(&nets).map(|n| n.ipv4),
            Some(Ipv4Addr::from([192, 168, 1, 8]))
        );
        assert_eq!(primary_net(&[]), None);
        assert!(is_automatic_private(Ipv4Addr::new(169, 254, 3, 4)));
        assert!(!is_automatic_private(Ipv4Addr::new(192, 168, 1, 1)));
    }

    #[test]
    fn network_verdicts() {
        assert_eq!(network_check(None).status, FAIL);
        assert_eq!(
            network_check(Some(&net([169, 254, 3, 4], None, true))).status,
            FAIL
        );
        let ok = network_check(Some(&net([192, 168, 1, 8], Some([192, 168, 1, 1]), true)));
        assert_eq!(
            (ok.status.as_str(), ok.detail.as_str()),
            (OK, "已连接 WLAN，地址 192.168.1.8/24")
        );
    }

    #[test]
    fn gateway_verdicts() {
        assert_eq!(verdict_for_gateway(&stats(0, 0)).0, FAIL);
        assert_eq!(verdict_for_gateway(&stats(1, 5)).0, WARN, "75% loss");
        assert_eq!(verdict_for_gateway(&stats(4, 180)).0, WARN, "slow link");
        let (status, detail, advice) = verdict_for_gateway(&stats(4, 2));
        assert_eq!((status, advice), (OK, ""));
        assert!(detail.contains("丢包 0%"));
    }

    #[test]
    fn dns_verdicts() {
        let server = Some(Ipv4Addr::new(192, 168, 1, 1));
        assert_eq!(verdict_for_dns(None, &None, 0).status, FAIL);
        assert_eq!(verdict_for_dns(server, &None, 2000).status, FAIL);
        assert_eq!(verdict_for_dns(server, &Some(Vec::new()), 5).status, WARN);
        let answer = vec![dns::Answer {
            name: NAME_PROBE.to_owned(),
            rtype: dns::TYPE_A,
            ttl: 60,
            data: "110.242.68.3".to_owned(),
        }];
        let ok = verdict_for_dns(server, &Some(answer), 12);
        assert_eq!((ok.status.as_str(), ok.advice.as_str()), (OK, ""));
        assert!(ok.detail.contains("110.242.68.3"));
    }

    #[test]
    fn internet_needs_either_ping_or_a_page() {
        assert_eq!(
            verdict_for_internet(&stats(4, 30), &Ok((200, 50))).status,
            OK
        );
        assert_eq!(
            verdict_for_internet(&stats(0, 0), &Ok((200, 50))).status,
            WARN
        );
        let fail = verdict_for_internet(&stats(0, 0), &Err("连接超时".to_owned()));
        assert_eq!(
            (fail.status.as_str(), fail.advice.is_empty()),
            (FAIL, false)
        );
    }

    #[test]
    fn web_verdicts() {
        assert_eq!(web_check(&Ok((200, 80))).status, OK);
        assert_eq!(web_check(&Ok((302, 80))).status, OK);
        assert_eq!(web_check(&Ok((503, 80))).status, WARN);
        assert_eq!(web_check(&Err("连接超时".to_owned())).status, FAIL);
    }

    #[test]
    fn summary_counts_what_went_wrong() {
        let make = |status: &str| DiagnoseCheck {
            id: String::new(),
            title: String::new(),
            status: status.to_owned(),
            detail: String::new(),
            advice: String::new(),
        };
        assert!(summary(&[make(OK), make(OK)]).contains("全部通过"));
        assert!(summary(&[make(OK), make(WARN)]).contains("1 项需要留意"));
        assert!(summary(&[make(FAIL), make(WARN)]).contains("1 个问题"));
    }
}
