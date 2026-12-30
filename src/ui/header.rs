//! What goes above the rows of a playlist: its cover, name and buttons. Not built yet.

// Filled in by the header; nothing is used here until then.
#![allow(clippy::unused_self, clippy::missing_const_for_fn)]
#![allow(clippy::needless_pass_by_ref_mut)]

use super::Spotify;
use crate::state::Listing;
use rexkit_block::{Frame, MouseEvent};

impl Spotify {
    /// The rows that the header takes above the list. None without one.
    pub(super) fn header_rows(&self) -> u16 {
        0
    }

    /// Draws it from row `top`, when `header_rows` isn't 0.
    pub(super) fn draw_header(&self, _frame: &mut Frame, _listing: &Listing, _top: u16) {}

    /// `true` if the event was for one of its buttons.
    pub(super) fn header_mouse(&mut self, _event: &MouseEvent) -> bool {
        false
    }

    /// The address of its cover, to have it downloaded.
    pub(super) fn header_cover<'a>(&self, _listing: &'a Listing) -> Option<&'a str> {
        None
    }
}
