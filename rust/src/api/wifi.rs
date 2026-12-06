//! Wi-Fi information entry points.

use std::sync::LazyLock;
use std::time::Duration;

use tokio_util::sync::CancellationToken;

use crate::api::model::{
    ChannelPlan, SavedProfile, ScanResult, SignalSample, WifiConnection, WlanNetwork,
};
use crate::frb_generated::StreamSink;
use crate::wifi;

/// The channel a frequency carries. For a platform layer that brings raw
/// numbers (Android's does); the core's own Wi-Fi side uses these privately.
pub fn wifi_channel_from_khz(frequency_khz: u32) -> u32 {
    wifi::channel_from_khz(frequency_khz)
}

/// The band a frequency is in: "2.4G", "5G" or "6G".
pub fn wifi_band_from_khz(frequency_khz: u32) -> String {
    wifi::channels::band_of_khz(frequency_khz).to_owned()
}

/// The signal quality, 0 to 100, that a strength in dBm reads as.
pub fn wifi_quality_from_rssi(rssi: i32) -> u32 {
    wifi::quality_from_rssi(rssi)
}

/// Which channels are busy and which to prefer, for the surrounding networks
/// another platform layer listed.
pub fn wifi_channel_plans(networks: Vec<WlanNetwork>) -> Vec<ChannelPlan> {
    wifi::channels::plan(&networks)
}

/// Token of the sampling loop that is running. Starting a new one stops the
/// previous.
static SAMPLING: LazyLock<tokio::sync::Mutex<Option<CancellationToken>>> =
    LazyLock::new(|| tokio::sync::Mutex::new(None));

/// The network the Wi-Fi adapter is connected to.
pub fn wifi_connection() -> Result<WifiConnection, String> {
    wifi::connection()
}

/// Joins a network: saves its key the way the system does when the password
/// is typed in, then connects. Returns the connection once it is up, or says
/// why not. Takes a few seconds.
pub async fn wifi_join(
    ssid: String,
    password: String,
    hidden: bool,
) -> Result<WifiConnection, String> {
    tokio::task::spawn_blocking(move || {
        wifi::join(&ssid, &password, hidden)?;
        wifi::connection()
    })
    .await
    .map_err(|e| e.to_string())?
}

/// `WIFI:` text for a QR code that joins a network, made from a name and a
/// password rather than read off a saved profile. `Err` says what is wrong
/// with the pair.
pub fn wifi_qr_payload(ssid: String, password: String, hidden: bool) -> Result<String, String> {
    wifi::profile::check_join(&ssid, &password)?;
    let auth = if password.is_empty() {
        "open"
    } else {
        "WPA2PSK"
    };
    wifi::profile::qr_payload(&ssid, Some(password.as_str()), auth, hidden)
        .ok_or_else(|| "这个网络做不成二维码".to_owned())
}

/// Looks for access points on every band. Takes a few seconds.
pub async fn wifi_scan() -> Result<ScanResult, String> {
    tokio::task::spawn_blocking(wifi::scan)
        .await
        .map_err(|e| e.to_string())?
}

/// The networks the system remembers, with their keys where readable.
pub async fn wifi_saved_profiles() -> Result<Vec<SavedProfile>, String> {
    tokio::task::spawn_blocking(wifi::saved_profiles)
        .await
        .map_err(|e| e.to_string())?
}

/// Reports the signal of the current connection once a second until
/// [wifi_signal_stop] is called or the Dart side stops listening.
pub async fn wifi_signal_stream(sink: StreamSink<SignalSample>) {
    let token = CancellationToken::new();
    {
        let mut current = SAMPLING.lock().await;
        if let Some(previous) = current.replace(token.clone()) {
            previous.cancel();
        }
    }
    let disconnected = SignalSample {
        at_ms: 0,
        connected: false,
        signal: 0,
        rssi: 0,
        rx_rate_kbps: 0,
        tx_rate_kbps: 0,
    };
    loop {
        let sample = tokio::task::spawn_blocking(wifi::sample)
            .await
            .unwrap_or(disconnected);
        if sink.add(sample).is_err() {
            break;
        }
        tokio::select! {
            _ = token.cancelled() => break,
            _ = tokio::time::sleep(Duration::from_secs(1)) => {}
        }
    }
}

/// Stops the running sampling loop, if any.
pub fn wifi_signal_stop() {
    let token = SAMPLING.try_lock().ok().and_then(|guard| guard.clone());
    if let Some(token) = token {
        token.cancel();
    }
}
