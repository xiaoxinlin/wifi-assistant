//! The system tray: an icon with a menu and balloon notifications, plus
//! control over the main window (hide to tray, bring back, quit).

#[cfg(windows)]
pub mod win;

#[cfg(not(windows))]
mod stub;

#[cfg(windows)]
pub(crate) use win::main_window;
#[cfg(windows)]
pub use win::{
    close_main_window, hide_main_window, main_window_visible, show_main_window, Tray, TrayAction,
};

#[cfg(not(windows))]
pub use stub::{
    close_main_window, hide_main_window, main_window_visible, show_main_window, Tray, TrayAction,
};

/// Whether this platform can host a tray icon.
pub const SUPPORTED: bool = cfg!(windows);
