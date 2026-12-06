//! Choosing files and folders with the platform's own dialog.
//!
//! The dialogs block until they are closed, so the calls are plain `fn`s:
//! flutter_rust_bridge runs those on its worker thread, not the UI thread.

#[cfg(windows)]
mod win;

#[cfg(not(windows))]
mod stub;

/// Whether this platform can show the dialogs itself.
pub const SUPPORTED: bool = cfg!(windows);

#[cfg(windows)]
pub use win::{file, files, folder};

#[cfg(not(windows))]
pub use stub::{file, files, folder};
