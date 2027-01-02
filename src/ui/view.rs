//! Which rows of a list show, and in what order: sort and filter.

use super::{pins, Mode, Screen, Spotify};
use crate::{
    api::{Found, Source},
    played,
    state::Listing,
};
use rexkit_block::{widgets::List, KeyEvent};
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
    /// The day that it was added.
    Added,
    Album,
    /// The library only: what was played last first.
    Recent,
}

impl Sort {
    const fn next(self) -> Self {
        match self {
            Self::List => Self::Title,
            Self::Title => Self::By,
            Self::By | Self::Album => Self::Time,
            Self::Time => Self::Year,
            Self::Year => Self::Added,
            Self::Added | Self::Recent => Self::List,
        }
    }

    /// The library has names and owners, and what was played.
    const fn next_in_library(self) -> Self {
        match self {
            Self::List => Self::Title,
            Self::Title => Self::By,
            Self::By => Self::Recent,
            Self::Time | Self::Year | Self::Added | Self::Album | Self::Recent => Self::List,
        }
    }

    const fn name(self, library: bool) -> &'static str {
        match self {
            Self::Title if library => "name",
            Self::By if library => "owner",
            Self::Recent => "recently played",
            Self::List => "list",
            Self::Title => "title",
            Self::By => "by",
            Self::Time => "time",
            Self::Year => "year",
            Self::Added => "added",
            Self::Album => "album",
        }
    }
}

impl Screen {
    /// Whether rows may show out of their places, so that they can't be moved.
    pub(super) fn reordered(&self) -> bool {
        self.sort != Sort::List || self.reverse || !self.filter.text().is_empty()
    }
}

/// The parts of the library, and the artist above their albums, stay on top.
fn pinned(listing: &Listing, row: &Found) -> bool {
    row.kind.is_empty()
        || matches!(&listing.source, Some(Source::Artist { uri, .. }) if *uri == row.uri)
}

/// Whether the page is an artist's, which the layout with panels heads.
fn headed(listing: &Listing) -> bool {
    matches!(listing.source, Some(Source::Artist { .. }))
        && super::surface::canvas(&crate::settings::get()).is_some()
}

/// The index in `listing.rows` of each row that shows, from the top.
pub(super) fn visible(listing: &Listing, screen: &Screen) -> Vec<usize> {
    let all = 0..listing.rows.len();
    let library = listing.source == Some(Source::Library);
    // The chip of the playlists leaves out the parts of the library.
    // Where a header stands for the artist, their row doesn't show.
    let headed = headed(listing);
    let chosen = |&at: &usize| {
        let row = &listing.rows[at];
        !(headed && row.kind == "artist" && pinned(listing, row))
            && (!(library && screen.playlists_only) || row.kind == "playlist")
    };
    if !screen.reordered() {
        let mut rows: Vec<usize> = all.filter(chosen).collect();
        pins::arrange(listing, &mut rows);
        return rows;
    }
    let rows = &listing.rows;
    let (mut top, mut rest): (Vec<usize>, Vec<usize>) = all
        .filter(chosen)
        .partition(|&at| pinned(listing, &rows[at]));
    let wanted = screen.filter.text().to_lowercase();
    if !wanted.is_empty() {
        rest.retain(|&at| {
            let row = &rows[at];
            [&row.name, &row.by, &row.album]
                .iter()
                .any(|text| text.to_lowercase().contains(&wanted))
        });
    }
    match screen.sort {
        Sort::List => {}
        Sort::Title => rest.sort_by_cached_key(|&at| rows[at].name.to_lowercase()),
        Sort::By => rest.sort_by_cached_key(|&at| rows[at].by.to_lowercase()),
        Sort::Album => rest.sort_by_cached_key(|&at| rows[at].album.to_lowercase()),
        Sort::Time => rest.sort_by_key(|&at| rows[at].duration_ms),
        Sort::Year => rest.sort_by_key(|&at| rows[at].year),
        Sort::Added => rest.sort_by(|&a, &b| rows[a].added.cmp(&rows[b].added)),
        Sort::Recent => {
            let played = played::all();
            let place = |at: usize| played.iter().position(|one| one.uri == rows[at].uri);
            rest.sort_by_cached_key(|&at| place(at).unwrap_or(usize::MAX));
        }
    }
    if screen.reverse {
        rest.reverse();
    }
    top.append(&mut rest);
    pins::arrange(listing, &mut top);
    top
}

/// How many of the rows that can be hidden show.
pub(super) fn count(listing: &Listing, shown: usize) -> String {
    let pinned = listing
        .rows
        .iter()
        .filter(|row| !headed(listing) && pinned(listing, row))
        .count();
    let most = listing.most();
    let capped = if listing.next.is_some() && listing.rows.len() >= most {
        format!(" · only the first {most} loaded")
    } else {
        String::new()
    };
    // `shown` has the pinned rows too.
    format!(
        "{} of {}{capped}",
        shown.saturating_sub(pinned),
        listing.rows.len() - pinned
    )
}

impl Spotify {
    /// Takes the list keys for sort and filter. `false` if it isn't one, and then does nothing.
    pub(super) fn view_key(&mut self, event: &KeyEvent) -> bool {
        if event.ctrl || event.alt {
            return false;
        }
        match event.key.as_str() {
            "s" if !event.shift => {
                if self.listing().source == Some(Source::Library) {
                    self.screen.sort = self.screen.sort.next_in_library();
                } else {
                    self.screen.sort = self.screen.sort.next();
                    // A playlist doesn't say when its songs came out.
                    let listing = self.listing();
                    if self.screen.sort == Sort::Year
                        && matches!(
                            listing.source,
                            Some(Source::Playlist { .. } | Source::Liked)
                        )
                    {
                        self.screen.sort = self.screen.sort.next();
                    }
                    // Only where some row says when it was added.
                    let rows = &self.listing().rows;
                    if self.screen.sort == Sort::Added
                        && rows.iter().all(|row| row.added.is_empty())
                    {
                        self.screen.sort = Sort::List;
                    }
                }
            }
            "s" | "S" => self.screen.reverse = !self.screen.reverse,
            "v" => self.screen.mode = Mode::Filter,
            "Esc" if !self.screen.filter.is_empty() => {
                self.screen.filter.take();
            }
            _ => return false,
        }
        self.screen.list = List::default();
        self.disarm();
        self.keep_order(&self.listing());
        self.load_all();
        true
    }

    /// Keys while the filter is typed.
    pub(super) fn filter_key(&mut self, event: &KeyEvent) {
        match event.key.as_str() {
            "Enter" | "Down" => self.screen.mode = Mode::Browse,
            "Esc" => {
                self.screen.filter.take();
                self.screen.mode = Mode::Browse;
                self.screen.list = List::default();
            }
            _ => {
                let before = self.screen.filter.text().to_owned();
                self.screen.filter.on_key(event);
                if self.screen.filter.text() != before {
                    self.screen.list = List::default();
                }
            }
        }
        self.disarm();
    }

    /// Shows the rows as Spotify gave them, as each list starts.
    pub(super) fn unsorted(&mut self) {
        self.screen.sort = Sort::List;
        self.screen.reverse = false;
        self.screen.filter.take();
    }

    /// Sort and filter are only right with every row, so asks for the pages that are left.
    pub(super) fn load_all(&mut self) {
        if !self.screen.reordered() && !matches!(self.screen.mode, Mode::Filter) {
            return;
        }
        self.load_rest();
    }

    /// Asks for the pages that are left, up to the most that are loaded.
    pub(super) fn load_rest(&mut self) {
        // A process that is loading a page sees this, and goes on.
        let listing = self.update_listing(|listing| listing.all = true);
        if let (false, true, Some(source), Some(next)) = (
            listing.loading,
            listing.rows.len() < listing.most(),
            &listing.source,
            listing.next,
        ) {
            self.load_rows(source, next);
        }
    }

    /// The sort, the filter, and how many rows are left.
    pub(super) fn summary(&self, listing: &Listing, shown: usize) -> String {
        let mut parts = Vec::new();
        if self.screen.sort != Sort::List || self.screen.reverse {
            let arrow = if self.screen.reverse { "↓" } else { "↑" };
            let library = listing.source == Some(Source::Library);
            let name = self.screen.sort.name(library);
            parts.push(format!("sort: {name} {arrow}"));
        }
        let filter = self.screen.filter.text();
        if !filter.is_empty() {
            parts.push(format!("filter: \"{filter}\""));
        }
        parts.push(count(listing, shown));
        parts.join(" · ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{background, state::ALL, testing};
    use rexkit_block::RexBlock;

    fn row(name: &str, by: &str, duration_ms: u64, year: u16) -> Found {
        Found {
            kind: "song".to_owned(),
            name: name.to_owned(),
            by: by.to_owned(),
            uri: format!("spotify:track:{name}"),
            duration_ms,
            year: Some(year),
            ..Found::default()
        }
    }

    fn songs() -> Vec<Found> {
        vec![
            row("b", "Z", 2, 2001),
            row("C", "x", 1, 2003),
            row("a", "y", 3, 2002),
        ]
    }

    fn opened(source: Source, rows: Vec<Found>, next: Option<u32>) -> Spotify {
        let mut pane = testing::pane();
        pane.open(source);
        Listing::update(|listing| {
            listing.loading = false;
            listing.rows = rows;
            listing.next = next;
        });
        pane
    }

    fn press(pane: &mut Spotify, keys: &[&str]) {
        for key in keys {
            pane.on_key(testing::key(key));
        }
    }

    fn names(pane: &Spotify) -> String {
        let listing = Listing::load();
        let shown = visible(&listing, &pane.screen);
        shown
            .iter()
            .map(|&at| listing.rows[at].name.as_str())
            .collect()
    }

    #[test]
    fn sorts_by_each_column_and_back() {
        let mut pane = opened(Source::Liked, songs(), None);
        for (head, order) in [("Title ↑", "abC"), ("Artist ↑", "Cab"), ("↑Time", "Cba")] {
            press(&mut pane, &["s"]);
            assert_eq!(names(&pane), order);
            assert!(testing::screen(&pane).contains(head), "{head}");
        }
        press(&mut pane, &["s"]);
        assert_eq!(names(&pane), "bCa");
        press(&mut pane, &["S"]);
        assert_eq!(names(&pane), "aCb");
        // No column stands for the list's own order, and too narrow a pane for names says it.
        assert!(testing::screen_of(&pane, 50, 24).contains("sort: list ↓"));
        pane.on_key(KeyEvent {
            shift: true,
            ..testing::key("s")
        });
        assert_eq!((names(&pane).as_str(), pane.screen.reverse), ("bCa", false));
        pane.on_key(KeyEvent {
            ctrl: true,
            ..testing::key("s")
        });
        assert_eq!(pane.screen.sort, Sort::List);
    }

    #[test]
    fn a_filter_is_kept_by_enter_and_cleared_by_esc() {
        let mut pane = opened(Source::Liked, songs(), None);
        press(&mut pane, &["v", "z"]);
        assert_eq!(names(&pane), "b");
        assert!(testing::screen(&pane).contains("filter: z  · 1 of 3"));
        press(&mut pane, &["Enter"]);
        assert!(testing::screen(&pane).contains("filter: \"z\" · 1 of 3"));
        press(&mut pane, &["Esc"]);
        assert_eq!(names(&pane), "bCa");
        press(&mut pane, &["v", "c", "Left", "Esc"]);
        assert_eq!(names(&pane), "bCa");
        assert!(matches!(pane.screen.mode, Mode::Browse));
        press(&mut pane, &["v"]);
        pane.on_paste("A");
        assert_eq!(names(&pane), "a");
        press(&mut pane, &["Down", "Esc", "Esc"]);
        assert_eq!(pane.screen.view, super::super::View::Player);
    }

    #[test]
    fn a_row_key_acts_on_the_row_that_shows() {
        let mut pane = opened(Source::Liked, songs(), None);
        press(&mut pane, &["s", "p"]);
        let songs = "spotify:track:a,spotify:track:b,spotify:track:C";
        assert_eq!(testing::started()[1], ["songs", songs]);
    }

    #[test]
    fn the_parts_of_the_library_and_the_artist_stay_on_top() {
        let part = Found {
            name: "P".to_owned(),
            ..Found::default()
        };
        let mut rows = songs();
        rows.insert(0, part);
        let mut pane = opened(Source::Library, rows, None);
        press(&mut pane, &["s"]);
        assert_eq!(names(&pane), "PabC");
        press(&mut pane, &["v", "q"]);
        assert_eq!(names(&pane), "P");
        assert!(testing::screen(&pane).contains("0 of 3"));
        let source = Source::Artist {
            uri: "spotify:track:C".to_owned(),
            name: "C".to_owned(),
        };
        pane.open(source);
        assert!(!pane.screen.reordered());
        Listing::update(|listing| listing.rows = songs());
        press(&mut pane, &["Esc", "s"]);
        pane.open(Source::Artist {
            uri: "spotify:track:C".to_owned(),
            name: "C".to_owned(),
        });
        Listing::update(|listing| listing.rows = songs());
        press(&mut pane, &["S"]);
        assert_eq!(names(&pane), "Cab");
    }

    #[test]
    fn sorting_loads_every_page() {
        let mut pane = opened(Source::Liked, songs(), Some(50));
        press(&mut pane, &["s"]);
        let asked = testing::started()[1].clone();
        assert_eq!(asked[2], "50");
        let answer = |next: &str| {
            format!(r#"{{"next":{next},"items":[{{"track":{{"type":"track","uri":"u"}}}}]}}"#)
        };
        testing::reply(200, &answer(r#""more""#));
        testing::reply(200, &answer("null"));
        let words: Vec<&str> = asked.iter().map(String::as_str).collect();
        assert!(background::run(&words));
        let listing = Listing::load();
        assert_eq!(
            (listing.rows.len(), listing.next, listing.loading),
            (5, None, false)
        );
    }

    #[test]
    fn stops_loading_at_the_cap_and_says_so() {
        let rows = vec![row("a", "b", 1, 2000); ALL];
        let mut pane = opened(Source::TopSongs, rows, Some(500));
        press(&mut pane, &["s", "End"]);
        assert_eq!(testing::started().len(), 1);
        assert!(testing::screen(&pane).contains("only the first 500 loaded"));
    }

    #[test]
    fn a_page_on_its_way_is_not_asked_for_twice() {
        let mut pane = opened(Source::Liked, songs(), Some(50));
        Listing::update(|listing| listing.loading = true);
        press(&mut pane, &["v"]);
        assert_eq!(testing::started().len(), 1);
        assert!(Listing::load().all);
        assert!(testing::screen(&pane).contains("loading."));
    }
}
