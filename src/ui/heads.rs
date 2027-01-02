//! The names of the columns above a list of songs or albums. A click sorts by one, the next turns
//! it round, and the third shows the list as it was.

use super::{columns, table, view::Sort, Spotify};
use crate::{api::Source, state::Listing};
use rexkit_block::{
    widgets::{width, List},
    Frame, MouseEvent, MouseKind, Style,
};

impl Spotify {
    /// The names that go above the rows of `listing`, each with its column, on a pane this wide.
    /// None where they would be in the way or there is nothing to sort.
    fn heads(&self, listing: &Listing, pane: u16) -> Vec<(u16, &'static str, Sort)> {
        let table = table::on();
        // The queue has names over its columns too, but can't be sorted.
        let queue = listing.source == Some(Source::Queue);
        let named = !matches!(
            listing.source,
            None | Some(
                Source::Search { .. }
                    | Source::Library
                    | Source::Devices
                    | Source::Stations
                    | Source::Recap
                    | Source::RecapOf { .. }
                    | Source::AddTo { .. }
            )
        ) && (table || !queue);
        let songs = listing
            .rows
            .iter()
            .any(|row| matches!(row.kind.as_str(), "song" | "episode" | "album"));
        // The chips of the library take the line that the names would.
        let least = if table {
            columns::NARROW
        } else {
            columns::MEDIUM
        };
        if !named || !songs || pane < least || self.chipped() {
            return Vec::new();
        }
        if table {
            let x = if self.row_height() > 1 {
                super::list::TEXT_X + self.indent(listing)
            } else {
                3
            };
            let mut heads = table::heads(&self.plan(listing, pane), x);
            without_album(listing, &mut heads);
            if queue {
                for head in &mut heads {
                    head.2 = Sort::List;
                }
            }
            return heads;
        }
        let added = listing.rows.iter().any(|row| !row.added.is_empty());
        let released = listing.rows.iter().any(|row| !row.released.is_empty());
        // The tall rows say when an episode came out under its title.
        let tall = self.row_height() > 1;
        let dated = added || released && !tall;
        let mut heads = columns::heads(pane, tall, dated);
        if !added {
            for head in heads.iter_mut().filter(|head| head.2 == Sort::Added) {
                (head.1, head.2) = ("Released", Sort::List);
            }
        }
        without_album(listing, &mut heads);
        heads
    }

    /// Whether the line above the rows is free for the names. It is the status line unless a
    /// playlist has its header, which ends in an empty line.
    fn heads_show(&self, listing: &Listing) -> bool {
        if self.header_rows() > 0 {
            return true;
        }
        let capped = listing.next.is_some() && listing.rows.len() >= listing.most();
        !listing.loading
            && listing.problem.is_none()
            && listing.note.is_none()
            && self.screen.marked.is_empty()
            && matches!(self.screen.mode, super::Mode::Browse)
            && self.screen.filter.is_empty()
            && !(capped && self.screen.reordered())
    }

    /// Draws them in row `y`. `false` if it is left for the status.
    pub(super) fn draw_heads(&self, frame: &mut Frame, listing: &Listing, y: u16) -> bool {
        let heads = self.heads(listing, frame.width);
        if heads.is_empty() || !self.heads_show(listing) {
            return false;
        }
        for (x, name, sort) in heads {
            let on = sort != Sort::List && self.screen.sort == sort;
            let arrow = match (on, self.screen.reverse) {
                (false, _) => "",
                (true, false) => " ↑",
                (true, true) => " ↓",
            };
            let style = if on {
                Style::plain().bold()
            } else {
                Style::plain().dim()
            };
            // The last column is at the right edge, so its arrow goes before it.
            if sort == Sort::Time && on {
                let x = x.saturating_sub(super::cells(arrow));
                frame.print_styled(x, y, format!("{}{name}", arrow.trim_start()), style);
            } else {
                frame.print_styled(x, y, format!("{name}{arrow}"), style);
            }
        }
        true
    }

    /// `true` if the event was a click on one of them.
    pub(super) fn heads_mouse(&mut self, event: &MouseEvent) -> bool {
        if event.kind != MouseKind::Down || event.y + 1 != self.rows_from() {
            return false;
        }
        let listing = self.listing();
        let heads = self.heads(&listing, self.body().0);
        if !self.heads_show(&listing) {
            return false;
        }
        // Its arrow and a space after it count too.
        let hit = heads.into_iter().find(|&(x, name, sort)| {
            if sort == Sort::List {
                return false;
            }
            let end = usize::from(x) + width(name) + 2;
            (usize::from(x)..end).contains(&usize::from(event.x))
        });
        let Some((_, _, sort)) = hit else {
            return false;
        };
        if self.screen.sort != sort {
            (self.screen.sort, self.screen.reverse) = (sort, false);
        } else if self.screen.reverse {
            (self.screen.sort, self.screen.reverse) = (Sort::List, false);
        } else {
            self.screen.reverse = true;
        }
        self.screen.list = List::default();
        self.load_all();
        true
    }
}

/// An artist's releases are albums themselves, so no name goes over an empty column.
fn without_album(listing: &Listing, heads: &mut Vec<(u16, &'static str, Sort)>) {
    if matches!(listing.source, Some(Source::Artist { .. })) {
        heads.retain(|head| head.1 != "Album");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{api::Found, testing, ui::view::visible};
    use rexkit_block::RexBlock;

    fn pane(source: Source, columns: u16) -> Spotify {
        let mut pane = testing::pane();
        pane.on_resize(columns, 30);
        pane.open(source);
        let row = |name: &str, added: &str| Found {
            kind: "song".to_owned(),
            name: name.to_owned(),
            uri: format!("spotify:track:{name}"),
            added: added.to_owned(),
            ..Found::default()
        };
        Listing::update(|listing| {
            listing.loading = false;
            listing.rows = vec![row("b", "2024-02-01"), row("a", "2023-01-01")];
        });
        pane
    }

    fn click(pane: &mut Spotify, name: &str) {
        let mut frame = Frame::new(pane.size.0, pane.size.1);
        pane.render(&mut frame);
        let y = pane.rows_from() - 1;
        let at = frame.ops.iter().find(|op| {
            op.y == y
                && op
                    .spans
                    .iter()
                    .any(|span| span.text.ends_with(name) || span.text.starts_with(name))
        });
        let x = at.map_or(0, |op| op.x);
        pane.on_mouse(testing::mouse(MouseKind::Down, x + 1, y));
    }

    fn first(pane: &Spotify) -> String {
        let listing = pane.listing();
        let shown = visible(&listing, &pane.screen);
        listing.rows[shown[0]].name.clone()
    }

    #[test]
    fn the_chips_of_the_library_keep_their_line() {
        let shown = testing::screen(&pane(Source::SavedAlbums, 80));
        assert!(shown.contains(" Albums "), "{shown}");
        assert!(!shown.contains("Title"), "{shown}");
    }

    #[test]
    fn a_click_sorts_turns_round_and_goes_back() {
        for columns in [80, 130] {
            let mut pane = pane(Source::Liked, columns);
            for (order, shows) in [("a", "Title ↑"), ("b", "Title ↓"), ("b", "Title")] {
                click(&mut pane, "Title");
                assert_eq!(first(&pane), order, "{columns}");
                assert!(testing::screen_of(&pane, columns, 30).contains(shows));
            }
            if columns >= 100 {
                click(&mut pane, "Added");
                assert_eq!(pane.screen.sort, Sort::Added);
                assert_eq!(first(&pane), "a");
            }
            click(&mut pane, "Time");
            assert_eq!(pane.screen.sort, Sort::Time);
            assert!(testing::screen_of(&pane, columns, 30).contains("↑Time"));
        }
    }

    #[test]
    fn the_date_shows_when_wide() {
        let wide = pane(Source::Liked, 130);
        assert!(testing::screen_of(&wide, 130, 30).contains("2024-02-01"));
        assert!(!testing::screen_of(&wide, 80, 30).contains("2024-02-01"));
    }

    #[test]
    fn a_narrow_pane_and_other_lists_have_none() {
        for (source, columns) in [(Source::Liked, 50), (Source::Queue, 80)] {
            let pane = pane(source, columns);
            assert_eq!(pane.heads(&pane.listing(), columns).len(), 0);
        }
        // The line is the filter's while there is one.
        let mut pane = pane(Source::Liked, 80);
        pane.on_key(testing::key("v"));
        assert!(!pane.heads_show(&pane.listing()));
    }
}
