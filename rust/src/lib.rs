// wifi_core - the Rust native core for WiFi 助手 (Flutter + flutter_rust_bridge).
//
// NOTE: flutter_rust_bridge must be able to find its generated module
// declaration in this file; it is declared explicitly below so code generation
// is a no-op on lib.rs. Keep this file free of inner (`//!`) crate docs: the
// generator inserts its declaration as the first line, and an inner doc comment
// after an item is a compile error (E0753).
//
// Layering:
//   api      - flutter_rust_bridge surface (the only module Dart talks to)
//   lan      - interfaces, host discovery, neighbor table, OUI, hostnames
//   wifi_win - native WLAN API (Windows only)
//   diag     - ping / traceroute / port scan
//   dns      - DNS query tool
//   speed    - throughput / latency / jitter test
//   monitor  - periodic LAN sweeps and device alerts
//   share    - LAN file/text transfer server
//   store    - persisted aliases, groups, history and settings
//   tray_win - system tray icon and balloon notifications (Windows only)

pub mod api;
pub mod store;

mod frb_generated;
