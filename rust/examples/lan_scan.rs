//! Runs one real LAN sweep on this machine and prints every device it found.
//!
//!     cargo run --example lan_scan
//!     cargo run --example lan_scan -- --discovery 6000   # listen longer
//!
//! Needs a live network; nothing here is part of the app.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use tokio_util::sync::CancellationToken;
use wifi_core::api::model::{LanDevice, LanEventKind};
use wifi_core::lan::{self, ScanConfig};

#[tokio::main]
async fn main() {
    let mut cfg = ScanConfig::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--discovery" => {
                if let Some(v) = args.next().and_then(|v| v.parse().ok()) {
                    cfg.discovery_ms = v;
                }
            }
            "--ping-timeout" => {
                if let Some(v) = args.next().and_then(|v| v.parse().ok()) {
                    cfg.ping_timeout_ms = v;
                }
            }
            _ => {}
        }
    }

    for n in lan::interfaces().unwrap_or_default() {
        println!(
            "net   {} {} ({:?}) wifi={} mac={}",
            n.name, n.ipv4, n.gateway, n.is_wifi, n.mac
        );
    }

    let devices: Arc<Mutex<BTreeMap<String, LanDevice>>> = Arc::new(Mutex::new(BTreeMap::new()));
    let started = Instant::now();
    let sink_devices = Arc::clone(&devices);
    let result = lan::scan(
        &cfg,
        move |ev| match ev.kind {
            LanEventKind::Started => eprintln!(
                "[{:>5}ms] start: {} targets",
                started.elapsed().as_millis(),
                ev.total
            ),
            LanEventKind::Progress => eprintln!(
                "[{:>5}ms] pinged {}/{}",
                started.elapsed().as_millis(),
                ev.done,
                ev.total
            ),
            LanEventKind::Device => {
                if let Some(d) = ev.device {
                    sink_devices.lock().unwrap().insert(d.id.clone(), d);
                }
            }
            LanEventKind::Finished => {}
            LanEventKind::Failed => eprintln!("failed: {}", ev.message.unwrap_or_default()),
        },
        CancellationToken::new(),
        None,
    )
    .await;

    match result {
        Ok(sweep) => {
            let summary = sweep.summary;
            println!(
                "\n{} devices on {} in {} ms (pinged {})",
                devices.lock().unwrap().len(),
                summary.subnet,
                summary.duration_ms,
                summary.scanned
            );
        }
        Err(e) => {
            eprintln!("scan failed: {e}");
        }
    }
    for d in devices.lock().unwrap().values() {
        println!(
            "\n{:<15} {:<18} via={} rtt={:?} {}{}",
            d.ipv4,
            d.mac.as_deref().unwrap_or("-"),
            d.via,
            d.rtt_ms,
            if d.is_self { "[本机] " } else { "" },
            if d.is_gateway { "[网关] " } else { "" },
        );
        println!("  type={} id={}", d.device_type.label(), d.id);
        println!(
            "  vendor={:?}{}",
            d.vendor,
            if d.mac_randomized {
                " (随机 MAC)"
            } else {
                ""
            }
        );
        println!("  hostname={:?} model={:?}", d.hostname, d.model);
        println!("  services={:?}", d.services);
        println!("  ports={:?}", d.open_ports);
    }
}
