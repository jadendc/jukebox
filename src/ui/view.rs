//! Which rows of a list show, and in what order. Sort and filter are not done yet.

// Stubs, until they do something with `self`.
#![allow(clippy::unused_self, clippy::needless_pass_by_ref_mut)]

use super::{Mode, Screen, Spotify};
use crate::state::Listing;
use rexkit_block::KeyEvent;
use serde::{Deserialize, Serialize};

/// What the rows are sorted by.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Sort {
    /// As Spotify gave them.
    #[default]
    List,
    Title,
    By,
    Time,
    Year,
}

impl Screen {
    /// Whether rows may show out of their places, so that they can't be moved.
    pub(super) fn reordered(&self) -> bool {
        self.sort != Sort::List || self.reverse || !self.filter.text().is_empty()
    }
}

/// The index in `listing.rows` of each row that shows, from the top.
pub(super) fn visible(listing: &Listing, _screen: &Screen) -> Vec<usize> {
    (0..listing.rows.len()).collect()
}

impl Spotify {
    /// Takes the list keys for sort and filter. `false` if it isn't one, and then does nothing.
    pub(super) const fn view_key(&mut self, _event: &KeyEvent) -> bool {
        false
    }

    /// Keys while the filter is typed.
    pub(super) fn filter_key(&mut self, _event: &KeyEvent) {
        self.screen.mode = Mode::Browse;
    }
}
