//! The last searches, on the search page before anything is found. Not built yet.

// Filled in by the recent searches; nothing is used here until then.
#![allow(clippy::unused_self, clippy::missing_const_for_fn)]
#![allow(clippy::needless_pass_by_ref_mut)]

use super::Spotify;
use rexkit_block::{Frame, KeyEvent, MouseEvent};

/// Keeps a search that was entered.
pub(super) fn keep(_query: &str) {}

impl Spotify {
    /// Draws them from row `top`, where no list was asked for.
    pub(super) fn draw_recent(&self, _frame: &mut Frame, _top: u16) {}

    /// `true` if the key was for them. Called for every key of a list.
    pub(super) fn recent_key(&mut self, _event: &KeyEvent) -> bool {
        false
    }

    /// `true` if the event was on one of them. Called for every event of a list.
    pub(super) fn recent_mouse(&mut self, _event: &MouseEvent) -> bool {
        false
    }
}
