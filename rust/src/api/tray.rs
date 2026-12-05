//! Tray and window control entry points.
//!
//! The tray thread knows nothing about Flutter, so what the user does on the
//! tray is handed to Dart through a stream: `tray_events`. Hiding, showing
//! and closing the window go the other way, as plain calls.

use std::sync::{Arc, LazyLock};

use tokio::sync::mpsc;

use crate::api::model::TrayEvent;
use crate::frb_generated::StreamSink;
use crate::tray::{self, Tray, TrayAction};

/// The tray icon, when one exists.
static TRAY: LazyLock<std::sync::Mutex<Option<Arc<Tray>>>> =
    LazyLock::new(|| std::sync::Mutex::new(None));

/// Where tray actions are forwarded while a listener is attached.
static FORWARDER: LazyLock<std::sync::Mutex<Option<mpsc::UnboundedSender<TrayEvent>>>> =
    LazyLock::new(|| std::sync::Mutex::new(None));

/// Shows the tray icon, if the platform has one and it is not there yet.
pub fn tray_create() -> Result<(), String> {
    let mut guard = TRAY.lock().map_err(|_| "托盘状态被占用")?;
    if guard.is_some() {
        return Ok(());
    }
    let tray = Tray::new("WiFi 助手", forward)?;
    *guard = Some(Arc::new(tray));
    Ok(())
}

fn forward(action: TrayAction) {
    let event = match action {
        TrayAction::Show => TrayEvent::ShowRequested,
        TrayAction::Quit => TrayEvent::QuitRequested,
    };
    if let Ok(guard) = FORWARDER.lock() {
        if let Some(sender) = guard.as_ref() {
            let _ = sender.send(event);
        }
    }
}

/// Removes the tray icon.
pub fn tray_remove() {
    if let Ok(mut guard) = TRAY.lock() {
        *guard = None;
    }
}

/// Changes the icon's hover text.
pub fn tray_set_tooltip(tooltip: String) {
    if let Ok(guard) = TRAY.lock() {
        if let Some(tray) = guard.as_ref() {
            tray.set_tooltip(&tooltip);
        }
    }
}

/// Shows a balloon next to the icon. `warning` picks the icon's severity.
pub fn tray_notify(title: String, body: String, warning: bool) {
    if let Ok(guard) = TRAY.lock() {
        if let Some(tray) = guard.as_ref() {
            tray.balloon(&title, &body, warning);
        }
    }
}

/// Tray actions, for as long as the stream is listened to.
pub async fn tray_events(sink: StreamSink<TrayEvent>) {
    let (sender, mut receiver) = mpsc::unbounded_channel::<TrayEvent>();
    *FORWARDER.lock().unwrap() = Some(sender);
    // A stream Dart no longer listens to fails on the next add, which ends
    // this loop and unregisters the forwarder.
    while let Some(event) = receiver.recv().await {
        if sink.add(event).is_err() {
            break;
        }
    }
    *FORWARDER.lock().unwrap() = None;
}

/// Hides the window; the app keeps running in the tray.
pub fn window_hide() {
    tray::hide_main_window();
}

/// Brings the window back.
pub fn window_show() {
    tray::show_main_window();
}

/// Closes the window and ends the app, bypassing "close = hide".
pub fn window_close() {
    tray::close_main_window();
}

/// Whether the window is on screen.
pub fn window_visible() -> bool {
    tray::main_window_visible()
}
