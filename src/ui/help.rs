//! The help screen. Its text is not written yet.

// The text will come from `self`.
#![allow(clippy::unused_self)]

use super::{line, Spotify};
use rexkit_block::{Frame, KeyEvent, Style};

impl Spotify {
    pub(super) fn draw_help(&self, frame: &mut Frame) {
        line(frame, 3, 1, "Help", Style::plain().bold());
        line(frame, 3, 3, "? or esc goes back", Style::plain().dim());
    }

    pub(super) fn help_key(&mut self, event: &KeyEvent) {
        if matches!(event.key.as_str(), "?" | "Esc") {
            self.screen.help = false;
        }
    }
}
