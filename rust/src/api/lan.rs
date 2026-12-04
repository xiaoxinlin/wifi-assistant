//! LAN device discovery entry points.

use std::sync::LazyLock;

use tokio_util::sync::CancellationToken;

use crate::api::model::{LanEvent, LanEventKind, NetInterface};
use crate::frb_generated::StreamSink;
use crate::lan::{self, ScanConfig};

/// Token of the scan that currently owns the pipeline. Starting a new scan
/// cancels the previous one.
static CURRENT: LazyLock<tokio::sync::Mutex<Option<CancellationToken>>> =
    LazyLock::new(|| tokio::sync::Mutex::new(None));

/// Active IPv4 networks of this machine.
pub fn lan_interfaces() -> Result<Vec<NetInterface>, String> {
    lan::interfaces()
}

/// Sweeps the LAN once and reports through `sink`: `Started` and `Progress`
/// while pinging, one `Device` per device as soon as it answers and again
/// once identified, then `Finished`.
///
/// A sweep that stops early (no network, cancelled) ends with a single
/// `Failed` event instead of a `Result::Err`: the generated Dart code
/// discards the return value of a stream function, so an `Err` here would
/// surface as an unhandled error rather than reach the caller.
///
/// A scan started while another one is running cancels that older scan.
pub async fn lan_scan(sink: StreamSink<LanEvent>) {
    let token = CancellationToken::new();
    {
        let mut current = CURRENT.lock().await;
        if let Some(previous) = current.replace(token.clone()) {
            previous.cancel();
        }
    }
    let store = {
        let guard = crate::api::STORE.lock().await;
        guard.as_ref().cloned()
    };
    let outcome = lan::scan(
        &ScanConfig::default(),
        |event| {
            let _ = sink.add(event);
        },
        token,
        store.as_deref(),
    )
    .await;
    if let Err(message) = outcome {
        let _ = sink.add(LanEvent {
            kind: LanEventKind::Failed,
            total: 0,
            done: 0,
            device: None,
            summary: None,
            message: Some(message),
        });
    }
}

/// Cancels the running scan, if any.
pub fn lan_cancel() {
    let token = CURRENT.try_lock().ok().and_then(|guard| guard.clone());
    if let Some(token) = token {
        token.cancel();
    }
}
