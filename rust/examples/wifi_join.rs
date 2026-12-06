//! Tries the join path of the Wi-Fi module on this machine, as the user
//! who runs it (no elevation).
//!
//!     cargo run --example wifi_join -- probe
//!         Saves a profile for a network that is not there, keeps it on a
//!         second join, overwrites it for another key, and forgets it: what
//!         the WLAN service lets this user do.
//!
//!     cargo run --example wifi_join -- rejoin
//!         Joins the network the adapter is on, with the key the system
//!         already keeps for it. The key is never printed.
//!
//! Needs the WLAN service; nothing here is part of the app.

#[cfg(windows)]
fn main() {
    let mode = std::env::args().nth(1).unwrap_or_default();
    match mode.as_str() {
        "probe" => probe(),
        "rejoin" => rejoin(),
        other => eprintln!("usage: wifi_join <probe|rejoin>, not {other:?}"),
    }
}

#[cfg(windows)]
fn probe() {
    use std::time::Instant;
    use wifi_core::wifi;

    const NAME: &str = "wifi-assistant-probe";
    let saved = |name: &str| {
        wifi::saved_profiles()
            .unwrap_or_default()
            .into_iter()
            .find(|p| p.ssid == name)
    };

    // The network is not there, so joining cannot succeed; what matters is
    // how far it gets. A refusal of the profile says so at once.
    let started = Instant::now();
    let outcome = wifi::join(NAME, "probe-pass-123", false);
    let took = started.elapsed().as_millis();
    println!("join of an absent network: {outcome:?} after {took} ms");
    println!("profile saved: {}", saved(NAME).is_some());

    // The same key again keeps the saved profile; another key rewrites it.
    let first = saved(NAME);
    let _ = wifi::join(NAME, "probe-pass-123", false);
    println!("same key keeps the profile: {:?}", first == saved(NAME));
    let outcome = wifi::join(NAME, "another-pass-456", false);
    println!("join after another key: {outcome:?}");
    println!(
        "the key was rewritten: {:?}",
        saved(NAME).and_then(|p| p.key).as_deref() == Some("another-pass-456")
    );

    println!("forget: {:?}", wifi::forget(NAME));
    println!("gone: {}", saved(NAME).is_none());
}

#[cfg(windows)]
fn rejoin() {
    use std::time::Instant;
    use wifi_core::wifi;

    let current = wifi::connection().expect("the adapter is on a network");
    let key = wifi::saved_profiles()
        .unwrap_or_default()
        .into_iter()
        .find(|p| p.ssid == current.ssid)
        .and_then(|p| p.key)
        .expect("the saved profile of the current network, key readable");
    let started = Instant::now();
    let outcome = wifi::join(&current.ssid, &key, false);
    println!(
        "rejoin {}: {outcome:?} in {} ms",
        current.ssid,
        started.elapsed().as_millis()
    );
}

#[cfg(not(windows))]
fn main() {}
