//! No native Wi-Fi interface: Android gets the same facts from the Kotlin
//! platform layer instead, and other systems have none.

use crate::api::model::{SavedProfile, ScanResult, SignalSample, WifiConnection};
use crate::lan::now_ms;

pub fn connection() -> Result<WifiConnection, String> {
    Err("此平台由平台层提供 Wi-Fi 信息".to_owned())
}

pub fn sample() -> SignalSample {
    SignalSample {
        at_ms: now_ms(),
        connected: false,
        signal: 0,
        rssi: 0,
        rx_rate_kbps: 0,
        tx_rate_kbps: 0,
    }
}

pub fn scan() -> Result<ScanResult, String> {
    Err("此平台由平台层提供 Wi-Fi 信息".to_owned())
}

pub fn saved_profiles() -> Result<Vec<SavedProfile>, String> {
    Err("此系统不向应用开放已保存的网络".to_owned())
}

pub fn join(_ssid: &str, _password: &str, _hidden: bool) -> Result<(), String> {
    Err("此平台的联网由平台层提供".to_owned())
}

pub fn forget(_ssid: &str) -> Result<(), String> {
    Err("此平台的联网由平台层提供".to_owned())
}
