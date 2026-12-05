//! Runs every network tool once on this machine and prints what came back.
//!
//!     cargo run --example net_tools -- ping 192.168.1.1
//!     cargo run --example net_tools -- trace 223.5.5.5
//!     cargo run --example net_tools -- ports 192.168.1.1 22,80,443
//!     cargo run --example net_tools -- dns www.baidu.com A
//!     cargo run --example net_tools -- dns www.baidu.com A 223.5.5.5 https://dns.alidns.com/resolve
//!     cargo run --example net_tools -- diagnose
//!     cargo run --example net_tools -- speed
//!
//! Needs a live network; nothing here is part of the app.

use std::time::Duration;

use tokio_util::sync::CancellationToken;
use wifi_core::tools::{diagnose, dnsx, ping, portscan, speed, trace};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let started = std::time::Instant::now();
    let elapsed = || format!("{} ms", started.elapsed().as_millis());
    match args.first().map(String::as_str) {
        Some("ping") => {
            let host = args.get(1).expect("host").clone();
            ping::run(
                host,
                4,
                Duration::from_secs(1),
                CancellationToken::new(),
                |reply| {
                    println!(
                        "seq={} rtt={:?} ttl={} {}",
                        reply.seq,
                        reply.rtt_ms,
                        reply.ttl,
                        reply
                            .stats
                            .map(|s| format!(
                                "sent={} recv={} loss={}% avg={}ms",
                                s.sent, s.received, s.loss_percent, s.avg_ms
                            ))
                            .unwrap_or_default()
                    );
                },
            )
            .await
            .unwrap();
        }
        Some("trace") => {
            let host = args.get(1).expect("host");
            let target = wifi_core::tools::resolve_ipv4(host).unwrap();
            let started = std::time::Instant::now();
            trace::run(target, 12, CancellationToken::new(), |hop| {
                println!(
                    "{:>2} {:<16} {:?} reached={} done={}",
                    hop.hop,
                    hop.addresses.join(","),
                    hop.rtts_ms,
                    hop.reached,
                    hop.done
                );
            })
            .await
            .unwrap();
            println!("in {} ms", started.elapsed().as_millis());
        }
        Some("ttl-probe") => {
            let target = wifi_core::tools::resolve_ipv4(args.get(1).expect("host")).unwrap();
            let ttl: u8 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
            let started = std::time::Instant::now();
            let probe = wifi_core::sys::probe_blocking(target, 1500, ttl);
            println!(
                "ttl={ttl} -> {:?} in {} ms",
                probe.map(|p| (p.from.to_string(), p.rtt_ms, p.reached)),
                started.elapsed().as_millis()
            );
        }
        #[cfg(windows)]
        Some("trace-dump") => {
            dump_tracert(args.get(1).expect("host"));
        }
        Some("ports") => {
            let ip = wifi_core::tools::resolve_ip(args.get(1).expect("host")).unwrap();
            let ports = portscan::parse_ports(args.get(2).map_or("top", |s| s)).unwrap();
            let total = ports.len();
            portscan::run(ip, &ports, 256, 400, CancellationToken::new(), |event| {
                use wifi_core::api::model::PortEventKind;
                if event.kind != PortEventKind::Progress {
                    println!(
                        "{:?} port={} {}/{} {}",
                        event.kind,
                        event.port,
                        event.scanned,
                        total,
                        elapsed()
                    );
                }
            })
            .await
            .unwrap();
        }
        Some("dns") => {
            let name = args.get(1).expect("name");
            let (_, qtype) = dnsx::record_type(args.get(2).map_or("A", |s| s)).unwrap();
            let targets: Vec<dnsx::Target> = args
                .iter()
                .skip(3)
                .filter_map(|s| dnsx::Target::parse(s))
                .collect();
            let targets = if targets.is_empty() {
                vec![dnsx::Target::System]
            } else {
                targets
            };
            for result in dnsx::query(&targets, name, qtype).await {
                println!(
                    "{} rtt={:?} error={:?} records={}",
                    result.server,
                    result.rtt_ms,
                    result.error,
                    result.records.len()
                );
                for record in result.records {
                    println!(
                        "    {} {} ttl={} {}",
                        record.name, record.rtype, record.ttl, record.data
                    );
                }
            }
        }
        Some("diagnose") => {
            let client = wifi_core::tools::httpx::client().unwrap();
            diagnose::run(&client, CancellationToken::new(), |event| {
                if let Some(check) = event.check {
                    println!(
                        "[{:>4}] {:<6} {} | {} {}",
                        check.status, check.id, check.title, check.detail, check.advice
                    );
                }
                if event.done {
                    println!("==> {}", event.summary);
                }
            })
            .await
            .unwrap();
        }
        Some("speed") => {
            let client = wifi_core::tools::httpx::client().unwrap();
            let node = speed::nodes().remove(0);
            let duration = std::env::args()
                .find(|a| a.starts_with("--seconds="))
                .and_then(|a| a.split('=').next_back()?.parse().ok())
                .map_or(speed::PHASE, Duration::from_secs);
            let result = speed::measure(
                &client,
                &node,
                duration,
                speed::CONNECTIONS,
                CancellationToken::new(),
                |event| {
                    println!(
                        "{:<8} {:>8.1} Mbit/s {:>3.0}%",
                        event.phase,
                        event.mbps,
                        event.progress * 100.0
                    );
                },
            )
            .await;
            println!("{result:?}");
        }
        _ => eprintln!("usage: net_tools <ping|trace|ports|dns|diagnose|speed> …"),
    }
}

/// Prints what `tracert` writes when its output is piped, line by line.
#[cfg(windows)]
fn dump_tracert(target: &str) {
    use std::io::{BufRead, BufReader};
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    let command = format!("chcp 65001 >nul & tracert -d -h 3 -w 600 {target}");
    let mut child = Command::new("cmd")
        .args(["/c", &command])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000)
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    for line in BufReader::new(stdout).lines() {
        println!("{:?}", line.unwrap());
    }
    child.wait().unwrap();
}
