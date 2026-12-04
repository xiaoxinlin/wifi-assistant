//! Prints what the Wi-Fi module sees on this machine: the current
//! connection, a scan with its channel plan, and the saved profiles.
//!
//!     cargo run --example wifi_info
//!
//! Saved keys are never printed, only whether one was returned. Needs the
//! `lan` feature of the crate? No - only a Wi-Fi adapter. Nothing here is
//! part of the app.

use std::time::Instant;

fn main() {
    println!("== connection ==");
    match wifi_core::wifi::connection() {
        Ok(c) => println!(
            "{} bssid={} signal={}% rssi={} {} ch={} {} MHz phy={} rx={} tx={} {} {} profile={:?} if={:?}",
            c.ssid,
            c.bssid,
            c.signal,
            c.rssi,
            c.band,
            c.channel,
            c.frequency_khz,
            c.phy,
            c.rx_rate_kbps,
            c.tx_rate_kbps,
            c.auth,
            c.cipher,
            c.profile,
            c.interface_name,
        ),
        Err(e) => println!("error: {e}"),
    }

    println!("== scan ==");
    let started = Instant::now();
    match wifi_core::wifi::scan() {
        Ok(scan) => {
            println!(
                "{} networks in {} ms",
                scan.networks.len(),
                started.elapsed().as_millis()
            );
            for n in &scan.networks {
                println!(
                    "  {:<24} {:<18} {:>3}% {:>4} dBm  {} ch={:<3} phy={:<2} {} {} {}{}",
                    n.ssid,
                    n.bssid,
                    n.signal,
                    n.rssi,
                    n.band,
                    n.channel,
                    n.phy,
                    n.auth,
                    n.cipher,
                    if n.has_profile { "[已保存] " } else { "" },
                    if n.secured { "" } else { "[开放]" },
                );
            }
            for plan in &scan.plans {
                let busy: Vec<String> = plan
                    .loads
                    .iter()
                    .filter(|l| l.networks > 0)
                    .map(|l| format!("{}:{}%({})", l.channel, l.load, l.networks))
                    .collect();
                println!(
                    "  plan {}: recommended={} busy=[{}]",
                    plan.band,
                    plan.recommended,
                    busy.join(" ")
                );
            }
        }
        Err(e) => println!("error: {e}"),
    }

    println!("== saved profiles ==");
    match wifi_core::wifi::saved_profiles() {
        Ok(profiles) => {
            println!("{} profiles", profiles.len());
            for p in &profiles {
                println!(
                    "  {:<24} {} {} open={} hidden={} key_returned={} qr={}",
                    p.ssid,
                    p.auth,
                    p.cipher,
                    p.open,
                    p.hidden,
                    p.key.is_some(),
                    p.qr_payload.is_some(),
                );
            }
        }
        Err(e) => println!("error: {e}"),
    }
}
