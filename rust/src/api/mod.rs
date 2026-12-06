//! flutter_rust_bridge surface: every `pub` item in this module tree becomes
//! part of the Dart API. Keep it thin - the work happens in the crate modules
//! behind it.

use std::sync::{Arc, LazyLock};

use tokio::sync::Mutex;

use crate::store::Store;

pub mod lan;
pub mod model;
pub mod pick;
pub mod qr;
pub mod store;
pub mod tools;
pub mod transfer;
pub mod tray;
pub mod watch;
pub mod wifi;

/// Core version, shown in the About box and used by the bootstrap self-check
/// to prove the FFI link works.
pub fn version() -> String {
    format!("wifi_core {}", env!("CARGO_PKG_VERSION"))
}

/// Reports which native capabilities exist on the current platform.
pub fn platform_caps() -> model::PlatformCaps {
    // Only Windows does everything from the core; Android's Wi-Fi side is
    // its platform layer's, and echo requests depend on what the system lets
    // this process send.
    let here = cfg!(windows);
    model::PlatformCaps {
        os: std::env::consts::OS.to_owned(),
        wifi_native: here,
        raw_icmp: here || crate::sys::own_echo(),
        saved_profiles: here,
        tray: here,
    }
}

/// Tells the core which DNS servers the active network uses. Android keeps
/// them out of every file an app may read, so its platform layer reports them
/// here; elsewhere the system tells by itself and the call does nothing.
pub fn core_set_dns(servers: Vec<String>) {
    crate::sys::set_dns(
        servers
            .iter()
            .filter_map(|server| server.parse().ok())
            .collect(),
    );
}

/// Initializes the core. Must run once before any other call.
///
/// `data_dir` is an app-private directory (provided by the Dart side through
/// `path_provider`) where device labels and settings are persisted as JSON.
pub async fn core_init(data_dir: String) -> Result<(), String> {
    let mut guard = STORE.lock().await;
    if guard.is_none() {
        *guard = Some(Arc::new(Store::open(&data_dir)?));
    }
    Ok(())
}

/// Handle to the persisted document, when the core is initialized. Calls clone
/// the handle and drop the mutex at once; the store has its own locking, so a
/// running scan never blocks edits to device labels.
pub(crate) static STORE: LazyLock<Mutex<Option<Arc<Store>>>> = LazyLock::new(|| Mutex::new(None));
