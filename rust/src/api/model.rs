//! Data types that cross the bridge. Plain structs on purpose: every field is
//! a String / number / Vec / Option / unit enum so the generated Dart stays
//! simple.

use flutter_rust_bridge::frb;
use serde::{Deserialize, Serialize};

/// What the running platform lets the Rust core do by itself. The UI hides or
/// re-routes features the platform cannot deliver.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatformCaps {
    /// `std::env::consts::OS` of the running system ("windows", "android", ...).
    pub os: String,
    /// Rust drives the native Wi-Fi stack directly (WLAN API on Windows). On
    /// Android the Kotlin platform layer supplies the same data instead.
    pub wifi_native: bool,
    /// The process may open its own ICMP sockets. Android forbids this for
    /// untrusted apps, so it borrows the system `ping` binary instead.
    pub raw_icmp: bool,
    /// Saved network profiles and their keys can be read (Windows only; the
    /// Android system never exposes keys to third-party apps).
    pub saved_profiles: bool,
    /// A system tray icon can be hosted (Windows only).
    pub tray: bool,
}

/// Coarse kind of a discovered device, inferred from services, open ports,
/// hostname and vendor. A user override lives in [`DeviceMeta::icon`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum DeviceType {
    #[default]
    Unknown,
    Router,
    Phone,
    Computer,
    Tv,
    Speaker,
    Printer,
    Camera,
    Nas,
    Console,
    IoT,
}

/// Labels and icons live on the UI side; these helpers only serve the store
/// and the command-line examples, so they stay out of the bridge.
impl DeviceType {
    /// Stable key used in the persisted store and by the UI icon map.
    #[frb(ignore)]
    pub fn key(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Router => "router",
            Self::Phone => "phone",
            Self::Computer => "computer",
            Self::Tv => "tv",
            Self::Speaker => "speaker",
            Self::Printer => "printer",
            Self::Camera => "camera",
            Self::Nas => "nas",
            Self::Console => "console",
            Self::IoT => "iot",
        }
    }

    #[frb(ignore)]
    pub fn from_key(key: &str) -> Self {
        match key {
            "router" => Self::Router,
            "phone" => Self::Phone,
            "computer" => Self::Computer,
            "tv" => Self::Tv,
            "speaker" => Self::Speaker,
            "printer" => Self::Printer,
            "camera" => Self::Camera,
            "nas" => Self::Nas,
            "console" => Self::Console,
            "iot" => Self::IoT,
            _ => Self::Unknown,
        }
    }

    /// Chinese label, for the command-line examples.
    #[frb(ignore)]
    pub fn label(self) -> &'static str {
        match self {
            Self::Unknown => "未知设备",
            Self::Router => "路由器",
            Self::Phone => "手机 / 平板",
            Self::Computer => "电脑",
            Self::Tv => "电视 / 投屏设备",
            Self::Speaker => "音箱",
            Self::Printer => "打印机",
            Self::Camera => "摄像头",
            Self::Nas => "NAS",
            Self::Console => "游戏主机",
            Self::IoT => "智能设备",
        }
    }
}

/// User-supplied facts about one device.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceMeta {
    /// User-facing name; empty means "derive it from what was discovered".
    pub alias: String,
    /// Icon key such as "phone" or "laptop"; empty means "use the inferred
    /// [`DeviceType`]".
    pub icon: String,
    /// Group name; empty means no group.
    pub group: String,
    /// Marked by the user as a trusted ("mine") device.
    pub known: bool,
    /// Free-form note.
    pub note: String,
}

/// One active IPv4 network of this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetInterface {
    /// Adapter friendly name, e.g. "WLAN" or "以太网".
    pub name: String,
    pub ipv4: String,
    pub prefix: u8,
    /// Gateway IPv4 as text; `None` when the network has no default route.
    pub gateway: Option<String>,
    pub is_wifi: bool,
    pub mac: String,
}

/// A device found on the LAN during one sweep.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanDevice {
    /// Stable identity: the MAC when known, otherwise `ip:<ipv4>`.
    pub id: String,
    pub ipv4: String,
    /// Normalised `AA:BB:CC:DD:EE:FF`, when the neighbour table had it.
    pub mac: Option<String>,
    /// Locally administered address: phones randomise their MAC per network,
    /// so the vendor cannot be derived from it.
    pub mac_randomized: bool,
    /// Organisation from the IEEE OUI registry.
    pub vendor: Option<String>,
    /// Best hostname found (mDNS > NetBIOS > LLMNR > reverse DNS).
    pub hostname: Option<String>,
    /// Model or friendly name advertised by the device itself (UPnP, mDNS).
    pub model: Option<String>,
    pub device_type: DeviceType,
    /// Service labels such as "AirPlay", "SMB", "SSH".
    pub services: Vec<String>,
    /// Open TCP ports found by the quick fingerprint scan.
    pub open_ports: Vec<u16>,
    /// Round-trip time of the ICMP echo reply in milliseconds.
    pub rtt_ms: Option<u32>,
    pub is_self: bool,
    pub is_gateway: bool,
    /// How presence was established: "icmp", "arp", "self" (later "tcp").
    pub via: String,
    /// Unix time in milliseconds at which the device was seen.
    pub seen_at_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LanEventKind {
    Started,
    Progress,
    Device,
    Finished,
    /// The sweep stopped without a result (no network, cancelled); see
    /// [`LanEvent::message`].
    Failed,
}

/// Event of a running scan. One struct instead of an enum with payloads so the
/// Dart side switches on a single small enum.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanEvent {
    pub kind: LanEventKind,
    /// Number of addresses to probe (set on Started).
    pub total: u32,
    /// Number of addresses probed so far (set on Progress).
    pub done: u32,
    /// Upsert by [`LanDevice::id`] (set on Device).
    pub device: Option<LanDevice>,
    pub summary: Option<ScanSummary>,
    /// Why the sweep failed (set on Failed).
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanSummary {
    /// Interface the sweep ran on (name of the first active network).
    pub interface: String,
    /// CIDR of the scanned subnet.
    pub subnet: String,
    pub scanned: u32,
    pub found: u32,
    pub duration_ms: u64,
}

/// A device as remembered between scans: what was discovered last time plus
/// the user's own labels. Devices absent from the latest sweep are "offline".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KnownDevice {
    pub id: String,
    pub meta: DeviceMeta,
    pub ipv4: String,
    pub mac: Option<String>,
    pub hostname: Option<String>,
    pub vendor: Option<String>,
    pub device_type: String,
    pub first_seen_ms: u64,
    pub last_seen_ms: u64,
}

impl Default for KnownDevice {
    fn default() -> Self {
        Self {
            id: String::new(),
            meta: DeviceMeta::default(),
            ipv4: String::new(),
            mac: None,
            hostname: None,
            vendor: None,
            device_type: DeviceType::Unknown.key().to_owned(),
            first_seen_ms: 0,
            last_seen_ms: 0,
        }
    }
}

/// One reading of the signal of the current Wi-Fi connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SignalSample {
    /// Unix time in milliseconds.
    pub at_ms: u64,
    /// False when the adapter is not connected.
    pub connected: bool,
    /// Signal quality in percent (0–100).
    pub signal: u32,
    /// Receive signal strength in dBm, e.g. -57.
    pub rssi: i32,
    /// Link rates in kbit/s.
    pub rx_rate_kbps: u32,
    pub tx_rate_kbps: u32,
}

/// The network the Wi-Fi adapter is connected to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiConnection {
    /// Description of the adapter, e.g. "Intel(R) Wi-Fi 6 AX201 160MHz".
    pub interface_name: String,
    pub ssid: String,
    pub bssid: String,
    /// Signal quality in percent (0–100).
    pub signal: u32,
    /// Receive signal strength in dBm.
    pub rssi: i32,
    pub channel: u32,
    pub frequency_khz: u32,
    /// "2.4G", "5G" or "6G".
    pub band: String,
    /// "a", "b", "g", "n", "ac", "ax" or "be".
    pub phy: String,
    pub rx_rate_kbps: u32,
    pub tx_rate_kbps: u32,
    /// E.g. "WPA2-Personal".
    pub auth: String,
    /// E.g. "AES".
    pub cipher: String,
    /// Name of the saved profile the connection used; empty otherwise.
    pub profile: String,
}

/// One access point a scan saw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WlanNetwork {
    /// Empty for a hidden network.
    pub ssid: String,
    pub bssid: String,
    /// Signal quality in percent (0–100).
    pub signal: u32,
    pub rssi: i32,
    pub channel: u32,
    pub frequency_khz: u32,
    /// "2.4G", "5G" or "6G".
    pub band: String,
    /// "a", "b", "g", "n", "ac", "ax" or "be".
    pub phy: String,
    /// E.g. "WPA2-Personal"; empty when the scan did not learn it.
    pub auth: String,
    /// E.g. "AES"; empty when the scan did not learn it.
    pub cipher: String,
    pub secured: bool,
    /// A saved profile exists for this network.
    pub has_profile: bool,
}

/// How crowded one channel is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelLoad {
    pub channel: u32,
    pub band: String,
    /// Access points on (or overlapping) the channel.
    pub networks: u32,
    /// 0–100, weighing strong networks more than distant ones.
    pub load: u32,
}

/// The channels of one band and the least crowded of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelPlan {
    pub band: String,
    pub loads: Vec<ChannelLoad>,
    /// The usual channel with the least load; 0 when the band has none.
    pub recommended: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanResult {
    /// Strongest first.
    pub networks: Vec<WlanNetwork>,
    pub plans: Vec<ChannelPlan>,
    pub duration_ms: u64,
}

/// A network the system remembers, with its key when it can be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedProfile {
    pub ssid: String,
    /// E.g. "WPA2-Personal".
    pub auth: String,
    /// E.g. "AES".
    pub cipher: String,
    /// No key is needed.
    pub open: bool,
    /// The network does not broadcast its name.
    pub hidden: bool,
    /// Plaintext key; `None` for open networks, 802.1X networks, or when the
    /// system did not hand it out.
    pub key: Option<String>,
    /// `WIFI:` text for a QR code that joins the network.
    pub qr_payload: Option<String>,
}
