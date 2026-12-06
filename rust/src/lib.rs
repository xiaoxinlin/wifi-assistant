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
//   lan      - device discovery: sweep, neighbour cache, OUI, hostnames,
//              port fingerprints, SSDP/mDNS, type inference
//   sys      - native hooks per platform (IP Helper API on Windows)
//   wifi     - the current connection, surrounding networks, saved profiles
//   tools    - ping, traceroute, port scan, DNS, speed test, diagnosis
//   store    - persisted aliases, groups, last-seen times, settings
//   transfer - LAN file sharing (a small web server with a secret link)
//   qr       - reading QR codes out of pictures
//   pick     - the platform's file dialogs

pub mod api;
pub mod lan;
pub mod pick;
pub mod qr;
pub mod store;
pub mod sys;
pub mod tools;
pub mod transfer;
pub mod tray;
pub mod wifi;

mod frb_generated;
