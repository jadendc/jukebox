//! The library, left of the view in a wide pane.
//
// The stubs do nothing yet.
#![allow(
    clippy::unused_self,
    clippy::missing_const_for_fn,
    clippy::needless_pass_by_ref_mut
)]

use super::Spotify;
use rexkit_block::{Frame, MouseEvent};

impl Spotify {
    pub(super) fn draw_sidebar(&self, _frame: &mut Frame) {}

    pub(super) fn sidebar_mouse(&mut self, _event: &MouseEvent) {}
}
