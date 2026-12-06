//! The page phones open: one file, no external resources, so it works
//! offline and loads as fast as the link is scanned.

/// Served at `/s/<token>`; the script reads the token off its own address.
pub const PAGE: &str = include_str!("page.html");
