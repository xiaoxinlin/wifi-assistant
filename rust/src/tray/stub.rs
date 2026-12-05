//! Placeholder for platforms without a tray (Android). Everything reports
//! "not available", so callers need not branch.

/// What the user did on the tray.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Show,
    Quit,
}

/// A tray that cannot exist; creating it fails.
pub struct Tray;

impl Tray {
    pub fn new(
        _tooltip: &str,
        _on_action: impl Fn(TrayAction) + Send + 'static,
    ) -> Result<Self, String> {
        Err("此平台没有系统托盘".to_owned())
    }

    pub fn set_tooltip(&self, _text: &str) {}

    pub fn balloon(&self, _title: &str, _body: &str, _warning: bool) {}
}

pub fn show_main_window() -> bool {
    false
}

pub fn hide_main_window() -> bool {
    false
}

pub fn main_window_visible() -> bool {
    true
}

pub fn close_main_window() {}
