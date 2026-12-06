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
    /// Presence changes of this device raise a notification. On by default,
    /// so the flag is stored inverted: only devices the user muted have it
    /// set.
    pub muted: bool,
}

/// A device came online or went offline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PresenceKind {
    Online,
    Offline,
}

/// One line of the presence history: a device was seen for the first time,
/// came online, or went away.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresenceEvent {
    /// `AA:BB:...` or `ip:...`, as in [`LanDevice::id`].
    pub id: String,
    /// What was learned about the device at that moment; enough to show the
    /// row without looking the device up.
    pub name: String,
    pub ipv4: String,
    pub kind: PresenceKind,
    /// `true` on the very first sighting, which is also reported as a new
    /// device.
    pub first_time: bool,
    pub at_ms: u64,
}

/// Something changed while watching the LAN: a device arrived or left, or
/// a sweep finished. Sent to the UI, which turns the arrivals it is told to
/// into notifications.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchEvent {
    pub change: Option<PresenceEvent>,
    /// Sweeps completed so far, and the devices the last one found.
    pub sweeps: u32,
    pub online: u32,
    /// What the sweep that caused this event came back with, so a device
    /// list can follow the watch between manual scans. The two scan alike,
    /// so the newest result is the better picture.
    pub summary: ScanSummary,
    pub devices: Vec<LanDevice>,
    /// The settings say this change deserves a notification (as opposed to
    /// only a line in the history).
    pub notify: bool,
}

/// What the user asked for through the tray icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    /// Bring the window back.
    ShowRequested,
    /// End the app, even though closing the window would only hide it.
    QuitRequested,
}

/// Settings of the background watch, as the UI reads and writes them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchSettings {
    pub enabled: bool,
    pub interval_secs: u64,
    /// Notify when a device is seen for the first time.
    pub notify_new: bool,
    /// Notify when a known device comes online or goes offline.
    pub notify_state: bool,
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

/// Statistics of a finished (or interrupted) ping run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PingStats {
    pub sent: u32,
    pub received: u32,
    /// Lost replies in percent, rounded down.
    pub loss_percent: u32,
    pub min_ms: u32,
    pub avg_ms: u32,
    pub max_ms: u32,
}

/// One reply (or timeout) of a ping run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PingReply {
    /// 1-based.
    pub seq: u32,
    /// Unix time in milliseconds.
    pub at_ms: u64,
    /// `None` when the reply did not arrive in time.
    pub rtt_ms: Option<u32>,
    pub ttl: u8,
    /// The address the host resolved to.
    pub address: String,
    /// Set on the last reply of a run that was not interrupted.
    pub stats: Option<PingStats>,
}

/// One hop of a traceroute.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceHop {
    /// 1-based.
    pub hop: u8,
    /// Addresses that answered for this hop, usually one; empty when none
    /// did.
    pub addresses: Vec<String>,
    /// Round-trip time of each probe; `None` for a probe that timed out.
    pub rtts_ms: Vec<Option<u32>>,
    /// The trace reached its destination on this hop.
    pub reached: bool,
    /// Last hop of the run.
    pub done: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortEventKind {
    /// A port that accepted a connection.
    Open,
    Progress,
    Done,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortEvent {
    pub kind: PortEventKind,
    pub port: u16,
    pub scanned: u32,
    pub total: u32,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DnsRecord {
    pub name: String,
    /// "A", "AAAA", "CNAME", "MX", "TXT", "PTR" or "SRV".
    pub rtype: String,
    pub ttl: u32,
    pub data: String,
}

/// What one DNS server answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DnsResult {
    /// The server that was asked: an address, or "系统".
    pub server: String,
    pub rtt_ms: Option<u32>,
    pub records: Vec<DnsRecord>,
    /// Why nothing came back, when it did not.
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeedNode {
    pub name: String,
    pub download_url: String,
    pub upload_url: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpeedEvent {
    /// "ping", "download", "upload" or "done".
    pub phase: String,
    /// Speed over the last half second, in Mbit/s.
    pub mbps: f64,
    /// Progress of the whole test, 0–1.
    pub progress: f64,
    /// The outcome, on the "done" event only.
    pub result: Option<SpeedResult>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpeedResult {
    pub node: String,
    pub ping_ms: u32,
    pub download_mbps: f64,
    pub upload_mbps: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnoseCheck {
    pub id: String,
    pub title: String,
    /// "ok", "warn" or "fail".
    pub status: String,
    pub detail: String,
    /// What to do about it; empty when all is well.
    pub advice: String,
}

/// What a `WIFI:` QR code says about joining a network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiQr {
    pub ssid: String,
    /// As the code spells it: "WPA", "WEP", "nopass", ...
    pub auth: String,
    /// Empty for open networks.
    pub password: String,
    pub hidden: bool,
}

/// One QR code read from a picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QrReading {
    pub payload: String,
    /// Set when the code is a `WIFI:` one.
    pub wifi: Option<WifiQr>,
}

/// A file offered in the LAN share.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferFile {
    /// Tells files apart while the share runs; not reused.
    pub id: u32,
    pub path: String,
    pub name: String,
    pub size: u64,
}

/// The LAN share as it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferInfo {
    /// What phones open: `http://<LAN address>:<port>/s/<secret>`.
    pub url: String,
    pub receive_dir: String,
    pub files: Vec<TransferFile>,
}

/// What became of files offered to the share.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferAdd {
    pub added: Vec<TransferFile>,
    /// Paths that could not be offered, each with its reason.
    pub rejected: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferDirection {
    /// This machine sends.
    Send,
    /// This machine receives.
    Receive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferKind {
    Started,
    Progress,
    Done,
    Failed,
    /// Not a file: the other side sent a piece of text.
    Note,
}

/// A file is moving, or has stopped moving; or text arrived.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferEvent {
    pub direction: TransferDirection,
    pub kind: TransferKind,
    /// The file's name; for [TransferKind::Note], the text itself.
    pub name: String,
    /// Bytes moved so far.
    pub bytes: u64,
    /// The file's size; `0` for an upload whose size is not known.
    pub total: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnoseEvent {
    /// The check that just finished; `None` when the run only reports that
    /// it ended.
    pub check: Option<DiagnoseCheck>,
    pub done: bool,
    /// One line verdict, set together with `done`.
    pub summary: String,
}
