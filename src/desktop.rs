//! The Spotify app and the clipboard of this computer. Not done yet: each function does nothing.

// Clippy wants `pub`, which `unreachable_pub` rejects. Nothing calls some of these yet.
#![allow(clippy::redundant_pub_crate, dead_code)]

use std::io;

/// Looks for the Spotify app, and writes `app.json`. Runs in the background.
pub(crate) const fn detect() {}

/// Whether the app was found.
pub(crate) const fn installed() -> bool {
    false
}

/// The label of the link to Spotify.
pub(crate) const fn label() -> &'static str {
    "GET SPOTIFY FREE"
}

/// The `https://open.spotify.com/...` link for a `spotify:kind:id` URI.
pub(crate) const fn link(_uri: &str) -> Option<String> {
    None
}

/// Opens `uri` in the app, or else on the web.
#[allow(clippy::unnecessary_wraps)]
pub(crate) const fn open(_uri: &str) -> io::Result<()> {
    Ok(())
}

/// Puts `url` on the clipboard. Runs in the background.
pub(crate) const fn copy(_url: &str) {}
