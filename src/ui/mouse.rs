//! What the mouse does in the layouts that aren't Classic: a double click plays a song, a drag
//! moves it in its playlist, and the right button opens menus.

use super::{table, Mode, Spotify};
use crate::{api::Source, state::Listing, store::now_ms};
use rexkit_block::{MouseEvent, MouseKind};
use serde::{Deserialize, Serialize};

/// The most time between the two clicks of a double click.
const DOUBLE_MS: u64 = 400;

/// A song of a playlist that is held by the mouse.
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct Drag {
    /// Its row, and the row where it would land.
    pub(super) from: usize,
    pub(super) to: usize,
    uri: String,
}

impl Spotify {
    /// Whether this click on a song is the second in a short while. The first only selects.
    pub(super) fn second_click(&mut self, song: String) -> bool {
        let now = now_ms();
        let again = self
            .screen
            .click
            .take()
            .is_some_and(|(last, at)| last == song && now.saturating_sub(at) <= DOUBLE_MS);
        if !again {
            self.screen.click = Some((song, now));
        }
        again
    }

    /// Whether the click on the selected row does what Enter does. Not the first one on a song,
    /// which only selects it, and may begin a drag.
    pub(super) fn click_opens(&mut self, listing: &Listing, rows: &[usize]) -> bool {
        let at = self.screen.list.selected;
        let adds = matches!(self.screen.trail.last(), Some(Source::AddTo { .. }));
        let song = rows.get(at).map(|&row| &listing.rows[row]);
        let song = song.filter(|row| matches!(row.kind.as_str(), "song" | "episode" | "chapter"));
        let Some(song) = song.filter(|_| table::on() && !adds) else {
            return true;
        };
        // A bar only shows the selection outside the search box.
        if matches!(self.screen.mode, Mode::Search) {
            self.leave_box();
        }
        self.screen.shelf = None;
        let movable = matches!(self.screen.trail.last(), Some(Source::Playlist { .. }))
            && matches!(self.screen.mode, Mode::Browse)
            && !self.screen.reordered();
        if movable {
            self.screen.drag = Some(Drag {
                from: at,
                to: at,
                uri: song.uri.clone(),
            });
        }
        self.second_click(format!("{at} {}", song.uri))
    }

    /// Carries a held song to the row under the mouse, and moves it there when it is let go.
    /// `false` if the event is not for that.
    pub(super) fn drag_mouse(
        &mut self,
        event: &MouseEvent,
        listing: &Listing,
        rows: &[usize],
        page: usize,
    ) -> bool {
        let Some(mut drag) = self.screen.drag.take() else {
            return false;
        };
        match event.kind {
            MouseKind::Drag => {
                let shown = self.screen.list.visible(rows.len(), page);
                // Past the rows that show, the list scrolls by one.
                drag.to = if event.y < self.rows_from() {
                    shown.start.saturating_sub(1)
                } else {
                    let hit = self.row_at(listing, rows, page, event.y);
                    hit.map_or(shown.end, |hit| hit.1)
                }
                .min(rows.len().saturating_sub(1));
                self.screen.list.selected = drag.to;
                self.screen.list.settle(rows.len(), page);
                self.screen.drag = Some(drag);
            }
            MouseKind::Up => {
                let same = listing.rows.get(drag.from);
                if drag.to != drag.from && same.is_some_and(|row| row.uri == drag.uri) {
                    self.screen.click = None;
                    self.screen.list.selected = drag.from;
                    self.move_row(drag.from, drag.to);
                }
            }
            // The wheel and another press let go of it.
            _ => return false,
        }
        true
    }

    /// The menu of what is under the right button on Home.
    pub(super) fn home_menu(&mut self, event: &MouseEvent) {
        if let Some(row) = self.home_tile(event.x, event.y) {
            self.menu_of(row, String::new());
        }
    }
}

#[cfg(test)]
#[path = "mouse_tests.rs"]
mod tests;
