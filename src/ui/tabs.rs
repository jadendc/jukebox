//! The type tabs above search results. Not done yet.

// Stubs, until they do something with `self`.
#![allow(clippy::unused_self, clippy::needless_pass_by_ref_mut)]

use super::Spotify;
use rexkit_block::KeyEvent;

impl Spotify {
    /// Takes the keys that change tabs, also while a search is typed. `false` if it isn't one, and
    /// then does nothing.
    pub(super) const fn tab_key(&mut self, _event: &KeyEvent) -> bool {
        false
    }
}
