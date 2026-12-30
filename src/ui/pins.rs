//! Marks before rows, and the playlists that are kept at the top of the library. Only the song that
//! plays is marked so far.

// Filled in by the pins; little is used here until then.
#![allow(clippy::unused_self, clippy::missing_const_for_fn)]
#![allow(clippy::needless_pass_by_ref_mut)]

use super::Spotify;
use crate::{api::Found, state::Listing};
use rexkit_block::KeyEvent;

/// Puts the rows that show, given by their place in the listing, in the order that they show in.
pub(super) fn arrange(_listing: &Listing, _rows: &mut [usize]) {}

impl Spotify {
    /// What goes before a row, which then has the accent color. `playing` is the song's address.
    pub(super) fn row_mark(&self, found: &Found, playing: &str) -> Option<&'static str> {
        (!playing.is_empty() && found.uri == playing).then_some("▸")
    }

    /// `true` if the key pins or unpins, while a list is browsed.
    pub(super) fn pin_key(&mut self, _event: &KeyEvent) -> bool {
        false
    }
}
