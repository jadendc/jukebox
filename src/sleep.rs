//! The sleep timer. Not done yet: each function does nothing.

// Clippy wants `pub`, which `unreachable_pub` rejects. Nothing calls some of these yet.
#![allow(clippy::redundant_pub_crate, dead_code)]

/// Goes to the next of off, 15, 30, 45 and 60 minutes, and writes `sleep.json`. Returns when to
/// pause, or `None` for off.
pub(crate) const fn cycle() -> Option<u64> {
    None
}

/// Whole minutes until the pause, if the timer is on.
pub(crate) const fn minutes_left(_now_ms: u64) -> Option<u64> {
    None
}

/// Waits and then pauses. Runs in the background, and ends if `sleep.json` changes.
pub(crate) const fn run() {}
