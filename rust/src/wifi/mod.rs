//! Wi-Fi information: the current connection, the surrounding networks and
//! the saved profiles. Channel numbering and profile parsing are
//! platform-neutral; the WLAN API calls live in the platform module.

pub mod channels;
pub mod profile;

#[cfg(windows)]
mod win;
#[cfg(windows)]
use win as platform;

#[cfg(not(windows))]
mod stub;
#[cfg(not(windows))]
use stub as platform;

pub use channels::{channel_from_khz, channel_to_khz, quality_from_rssi, rssi_from_quality};
pub use platform::{connection, forget, join, sample, saved_profiles, scan};
