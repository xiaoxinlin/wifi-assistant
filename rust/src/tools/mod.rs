//! Network tools: ping, traceroute, port scan, DNS lookups, a speed test and
//! the diagnosis wizard. Each tool reports through a callback while it runs
//! and stops when its cancellation token is cancelled.

pub mod diagnose;
pub mod dnsx;
pub mod httpx;
pub mod ping;
pub mod portscan;
mod resolve;
pub mod speed;
pub mod trace;

pub use resolve::{resolve_ip, resolve_ipv4};
