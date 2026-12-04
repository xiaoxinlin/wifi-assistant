//! flutter_rust_bridge surface: every `pub` item in this module tree becomes
//! part of the Dart API. Keep it thin - the work happens in the crate modules
//! behind it.

use std::sync::LazyLock;

use tokio::sync::Mutex;

use crate::store::Store;

/// What the running platform lets the Rust core do by itself. The UI hides or
/// re-routes features the platform cannot deliver.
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

/// Version of the Rust core, shown in the About box and used by the bootstrap
/// self-check to prove the FFI link works.
pub fn version() -> String {
    format!("wifi_core {}", env!("CARGO_PKG_VERSION"))
}

/// Reports which native capabilities exist on the current platform.
pub fn platform_caps() -> PlatformCaps {
    #[cfg(windows)]
    {
        PlatformCaps {
            os: std::env::consts::OS.to_owned(),
            wifi_native: true,
            raw_icmp: true,
            saved_profiles: true,
            tray: true,
        }
    }
    #[cfg(not(windows))]
    {
        PlatformCaps {
            os: std::env::consts::OS.to_owned(),
            wifi_native: false,
            raw_icmp: false,
            saved_profiles: false,
            tray: false,
        }
    }
}

static STORE: LazyLock<Mutex<Option<Store>>> = LazyLock::new(|| Mutex::new(None));

/// Initializes the core. Must run once before any other call.
///
/// `data_dir` is an app-private directory (provided by the Dart side through
/// `path_provider`) where aliases, history and settings are persisted as JSON.
pub async fn core_init(data_dir: String) -> Result<(), String> {
    let mut guard = STORE.lock().await;
    if guard.is_none() {
        *guard = Some(Store::open(&data_dir)?);
    }
    Ok(())
}
