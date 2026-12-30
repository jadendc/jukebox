//! Lists of things to play, and the search box above search results.

use super::{columns, line, view::visible, Mode, Spotify, View, ACCENT};
use crate::{
    api::{Source, Tab},
    state::Listing,
};
use rexkit_block::{
    widgets::{truncate, List},
    Frame, KeyEvent, MouseEvent, Span, Style,
};

/// The first row of the list.
const ROWS_FROM: u16 = 4;

impl Spotify {
    /// How many rows fit.
    pub(super) fn page(&self) -> usize {
        usize::from(self.size.1.saturating_sub(ROWS_FROM + 1)).max(1)
    }

    /// Shows an empty search box.
    pub(super) fn search(&mut self) {
        self.show(View::List);
        self.screen.mode = Mode::Search;
        self.screen.trail.clear();
        Listing::default().save();
    }

    /// Shows `source`, and asks Spotify for its rows.
    pub(super) fn open(&mut self, source: Source) {
        self.show(View::List);
        self.screen.trail.push(source);
        self.load_top();
    }

    /// Loads the list that is last on the trail.
    fn load_top(&mut self) {
        let Some(source) = self.screen.trail.last().cloned() else {
            return;
        };
        self.screen.list = List::default();
        self.screen.added.clear();
        if let Source::Search { query, .. } = &source {
            self.screen.input.set(query.clone());
        }
        Listing {
            source: Some(source.clone()),
            ..Listing::default()
        }
        .save();
        self.load_rows(&source, 0);
    }

    fn back(&mut self) {
        self.screen.trail.pop();
        if self.screen.trail.is_empty() || matches!(self.screen.mode, Mode::Search) {
            self.screen.trail.clear();
            self.show(View::Player);
        } else {
            self.load_top();
        }
    }

    fn load_rows(&mut self, source: &Source, offset: u32) {
        // Saved first, so that a second key doesn't ask again.
        Listing::update(|listing| listing.loading = true);
        if let Ok(source) = serde_json::to_string(source) {
            self.start(&["list", &source, &offset.to_string()]);
        }
    }

    /// Asks for more rows once the last one is selected.
    fn load_more(&mut self, listing: &Listing) {
        let at_end = self.screen.list.selected + 1 >= visible(listing, &self.screen).len();
        if let (true, false, Some(source), Some(next)) =
            (at_end, listing.loading, &listing.source, listing.next)
        {
            self.load_rows(source, next);
        }
    }

    pub(super) fn draw_list(&self, frame: &mut Frame) {
        self.draw_list_under(frame, None);
    }

    /// Draws the list. A `heading` takes the place of its title and key hints.
    pub(super) fn draw_list_under(&self, frame: &mut Frame, heading: Option<(Vec<Span>, &str)>) {
        let dim = Style::plain().dim();
        let cells = usize::from(frame.width.saturating_sub(4));
        let listing = Listing::load();

        let typing = !matches!(self.screen.mode, Mode::Browse);
        let help = if matches!(self.screen.mode, Mode::Search) {
            "enter to search · esc to go back"
        } else if listing.source == Some(Source::Devices) {
            "enter plays there · esc back"
        } else {
            match listing.source {
                Some(Source::Library) => {
                    "enter opens · c new playlist · m rename · f remove · esc back"
                }
                Some(Source::Playlist { .. }) => {
                    "enter plays · i add to · x remove · [ ] move · f save"
                }
                Some(Source::AddTo { .. }) => "enter adds it there · esc back",
                _ => "enter opens · p plays · e queues · f saves · i add to · esc back",
            }
        };
        let (title, help) = heading.unwrap_or_else(|| (self.title(&listing, cells), help));
        frame.print(3, 1, title);
        line(frame, 3, 2, help, dim.clone());

        let status = match &listing {
            Listing { source: None, .. } => "",
            Listing { loading: true, .. } => "loading…",
            Listing {
                problem: Some(problem),
                ..
            } => problem,
            Listing { rows, .. } if rows.is_empty() => "Nothing here.",
            Listing {
                note: Some(note), ..
            } => note,
            _ => "from Spotify",
        };
        line(frame, 3, 3, status, dim);

        let rows = visible(&listing, &self.screen);
        let shown = self.screen.list.visible(rows.len(), self.page());
        // The list may have become shorter.
        let selected = self.screen.list.selected.min(rows.len().saturating_sub(1));
        for (row, at) in (ROWS_FROM..).zip(shown) {
            let style = if !typing && at == selected {
                Style::plain().fg("#101216").bg(ACCENT)
            } else {
                Style::plain()
            };
            let text = columns::row(&listing.rows[rows[at]]);
            frame.print_styled(3, row, truncate(&text, cells), style);
        }
    }

    /// The first line: the search box, or what the list is of.
    fn title(&self, listing: &Listing, cells: usize) -> Vec<Span> {
        let green = Style::plain().fg(ACCENT);
        let name = match &listing.source {
            Some(Source::Library) => "Your library",
            Some(Source::Liked) => "Liked Songs",
            Some(Source::SavedAlbums) => "Saved albums",
            Some(Source::FollowedArtists) => "Followed artists",
            Some(Source::Recent) => "Recently played",
            Some(Source::TopSongs) => "Your top songs",
            Some(Source::TopArtists) => "Your top artists",
            Some(Source::Episodes) => "Saved episodes",
            Some(Source::Podcasts) => "Podcasts",
            Some(Source::Audiobooks) => "Audiobooks",
            Some(Source::AddTo { .. }) => "Add to which playlist?",
            Some(Source::Queue) => "Up next",
            Some(Source::Devices) => "Devices",
            Some(
                Source::Playlist { name, .. }
                | Source::Album { name, .. }
                | Source::Artist { name, .. }
                | Source::Podcast { name, .. }
                | Source::Audiobook { name, .. },
            ) => name,
            Some(Source::Search { .. }) | None => {
                let mut title = vec![Span::styled("Search: ", green)];
                if matches!(self.screen.mode, Mode::Search) {
                    // Shows the row with the cursor, so a long search scrolls.
                    let (rows, at) = self.screen.input.rows(cells.saturating_sub(8).max(1));
                    title.extend(rows.into_iter().nth(at).unwrap_or_default());
                } else {
                    title.push(Span::raw(self.screen.input.text()));
                }
                return title;
            }
        };
        vec![Span::styled(truncate(name, cells), green)]
    }

    /// Whether `what` was asked for twice in a row. The first time, says so.
    pub(super) fn confirmed(&mut self, armed: Option<&str>, what: &str, says: &str) -> bool {
        if armed == Some(what) {
            return true;
        }
        self.screen.armed = Some(what.to_owned());
        Listing::update(|listing| listing.note = Some(says.to_owned()));
        false
    }

    /// Takes back what was armed, and its note. Also keeps the selection on a row, because the
    /// list may have become shorter.
    pub(super) fn disarm(&mut self) -> Option<String> {
        let armed = self.screen.armed.take();
        if armed.is_some() {
            Listing::update(|listing| listing.note = None);
        }
        let count = visible(&Listing::load(), &self.screen).len();
        if count > 0 {
            self.screen.list.settle(count, self.page());
        }
        armed
    }

    pub(super) fn list_key(&mut self, event: &KeyEvent) {
        // Any other key takes back what was armed.
        let armed = self.disarm();
        let searching = matches!(self.screen.mode, Mode::Search);
        match event.key.as_str() {
            "Esc" => self.back(),
            "Enter" if searching => self.submit_search(),
            "Down" if searching => self.screen.mode = Mode::Browse,
            _ if searching => {
                self.screen.input.on_key(event);
            }
            "/" => self.search(),
            key if self.row_key(key, armed.as_deref()) => {}
            _ => {
                let listing = Listing::load();
                let (count, page) = (visible(&listing, &self.screen).len(), self.page());
                self.screen.list.on_key(event, count, page);
                self.screen.list.settle(count, page);
                self.load_more(&listing);
            }
        }
    }

    pub(super) fn list_mouse(&mut self, event: &MouseEvent) {
        self.disarm();
        let listing = Listing::load();
        let (count, page) = (visible(&listing, &self.screen).len(), self.page());
        if self.screen.list.on_mouse(event, ROWS_FROM, count, page) {
            self.choose();
            return;
        }
        self.screen.list.settle(count, page);
        self.load_more(&listing);
    }

    fn submit_search(&mut self) {
        let query = self.screen.input.text().trim().to_owned();
        if query.is_empty() {
            return;
        }
        self.screen.mode = Mode::Browse;
        self.screen.list = List::default();
        let source = Source::Search {
            query,
            tab: Tab::default(),
        };
        Listing {
            source: Some(source.clone()),
            ..Listing::default()
        }
        .save();
        self.load_rows(&source, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{api::Found, testing};
    use rexkit_block::RexBlock;

    fn open_with(pane: &mut Spotify, source: Source, names: &[&str]) {
        pane.open(source);
        let row = |name: &&str| Found {
            kind: "playlist".to_owned(),
            name: (*name).to_owned(),
            uri: format!("spotify:playlist:{name}"),
            ..Found::default()
        };
        Listing::update(|listing| {
            listing.loading = false;
            listing.rows = names.iter().map(row).collect();
        });
    }

    #[test]
    fn a_note_goes_when_what_was_armed_is_taken_back() {
        let mut pane = testing::pane();
        open_with(&mut pane, Source::Library, &["a"]);
        pane.on_key(testing::key("f"));
        assert!(testing::screen(&pane).contains("Press f again"));
        pane.on_key(testing::key("Down"));
        assert_eq!(Listing::load().note, None);
    }

    #[test]
    fn a_second_enter_does_not_add_the_song_again() {
        let mut pane = testing::pane();
        let source = Source::AddTo {
            uri: "spotify:track:1".to_owned(),
        };
        open_with(&mut pane, source, &["a"]);
        pane.on_key(testing::key("Enter"));
        pane.on_key(testing::key("Enter"));
        let added = testing::started()
            .into_iter()
            .filter(|words| words[0] == "add");
        assert_eq!(added.count(), 1);
    }

    #[test]
    fn a_shorter_list_keeps_a_selected_row() {
        let mut pane = testing::pane();
        let source = Source::Playlist {
            uri: "spotify:playlist:p".to_owned(),
            name: "P".to_owned(),
        };
        open_with(&mut pane, source, &["a", "b"]);
        // As after removing the last row.
        pane.screen.list.selected = 2;
        pane.on_key(testing::key("["));
        assert_eq!(pane.screen.list.selected, 0);
        assert_eq!(Listing::load().rows[0].name, "b");
    }

    #[test]
    fn typing_a_search_keeps_its_letters_and_survives_a_restart() {
        let mut block = testing::pane();
        block.screen.view = View::List;
        block.screen.mode = Mode::Search;
        for key in ["n", "p", "Space", "d"] {
            block.on_key(KeyEvent {
                key: key.to_owned(),
                ctrl: false,
                alt: false,
                shift: false,
            });
        }
        let mut again = Spotify::load();
        again.on_init(block.save_state());
        assert_eq!(again.screen.input.text(), "np d");
        assert!(matches!(again.screen.mode, Mode::Search));
    }
}
