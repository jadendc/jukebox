//! The search box at the top of every screen of the view, in the layouts that aren't Classic. A
//! click on it or `/` opens the search, whose own line takes the typing.

use super::{
    cells,
    chrome::{after_tabs, corner, quiet_fill, TAB_ROW},
    table, Mode, Spotify, View,
};
use crate::api::Source;
use rexkit_block::{Frame, KeyEvent, MouseEvent, MouseKind};

const WIDEST: u16 = 30;
const NARROWEST: u16 = 10;
const SAYS: &str = " / Search";

/// The column and width of the box in a view this wide: between the tabs and the buttons.
pub(super) fn place(pane: u16) -> Option<(u16, u16)> {
    let end = corner(pane).first().map_or(pane, |button| button.0) - 1;
    let width = end.saturating_sub(after_tabs(pane)).min(WIDEST);
    (table::on() && width >= NARROWEST).then(|| (end - width, width))
}

pub(super) fn draw(frame: &mut Frame) {
    if let Some((x, width)) = place(frame.width) {
        let room = usize::from(width - cells(SAYS));
        let text = format!("{SAYS}{:room$}", "");
        frame.print_styled(x, TAB_ROW, text, quiet_fill());
    }
}

impl Spotify {
    /// Whether the search screen shows, whose own line is the box.
    pub(super) fn searching(&self) -> bool {
        let screen = &self.screen;
        screen.view == View::List
            && !matches!(screen.mode, Mode::Edit(_))
            && !screen.help
            && screen.menu.is_none()
            && matches!(screen.trail.last(), None | Some(Source::Search { .. }))
    }

    fn open_box(&mut self) {
        self.screen.help = false;
        self.screen.menu = None;
        self.search();
    }

    /// `/` searches from every screen where nothing is typed.
    pub(super) fn box_key(&mut self, event: &KeyEvent) -> bool {
        let typing = self.screen.view == View::List && !matches!(self.screen.mode, Mode::Browse);
        let takes = event.key == "/" && !event.ctrl && !event.alt && table::on();
        if !takes || typing || self.view_hidden() {
            return false;
        }
        self.open_box();
        true
    }

    /// `true` if the event was a click on the box, or on the line of the search screen.
    pub(super) fn box_mouse(&mut self, event: &MouseEvent) -> bool {
        if event.kind != MouseKind::Down || !table::on() || self.view_hidden() {
            return false;
        }
        // The line under the tabs, which says what was searched for.
        if self.searching() {
            let line = event.y == TAB_ROW + 1;
            if line {
                self.screen.mode = Mode::Search;
            }
            return line;
        }
        let over = place(self.body().0)
            .is_some_and(|(x, width)| event.y == TAB_ROW && (x..x + width).contains(&event.x));
        if over && !self.has_topbar() {
            self.open_box();
        }
        over
    }
}

#[cfg(test)]
#[path = "searchbox_tests.rs"]
mod tests;
