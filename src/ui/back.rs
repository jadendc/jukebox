//! Going back to the playlist, album or Liked Songs that plays, where it was left.
//!
//! Rows are loaded from the top, so only as many as reach that place are asked for, one page
//! after the other. Without a kept place the list opens at the song that plays.

use rexkit_block::widgets::{truncate, width, List};

use super::{up_next::around, Mode, Spotify, View};
use crate::{
    api::{Source, Window},
    state::UpNext,
};

/// The places kept.
const KEPT: usize = 8;
/// The furthest row that is loaded up to. No song is looked for beyond it.
const FURTHEST: usize = 1000;

/// What a list's place is kept under, for those that can play.
fn context_of(source: &Source) -> Option<&str> {
    match source {
        Source::Playlist { uri, .. } | Source::Album { uri, .. } => Some(uri),
        Source::Liked => Some(":collection"),
        _ => None,
    }
}

fn source_of(window: &Window) -> Option<Source> {
    let (uri, name) = (window.context.clone(), window.name.clone());
    if uri.ends_with(":collection") {
        Some(Source::Liked)
    } else if uri.starts_with("spotify:album:") {
        Some(Source::Album { uri, name })
    } else {
        uri.contains(":playlist:")
            .then_some(Source::Playlist { uri, name })
    }
}

impl Spotify {
    /// Keeps where the list on screen is. Called before a key or the mouse changes anything.
    pub(super) fn keep_place(&mut self) {
        // Whoever acts has taken over from the search for the song.
        self.screen.find = None;
        let browsing = self.screen.view == View::List && matches!(self.screen.mode, Mode::Browse);
        if !browsing || self.screen.reordered() {
            return;
        }
        let source = self.screen.trail.last();
        let Some(context) = source.and_then(context_of).map(str::to_owned) else {
            return;
        };
        if self.listing().rows.is_empty() {
            return;
        }
        let kept = &mut self.screen.kept;
        kept.retain(|(of, _)| *of != context);
        kept.push((context, self.screen.list.clone()));
        if kept.len() > KEPT {
            kept.remove(0);
        }
    }

    /// The list that plays and has the song, with where the song is in it.
    pub(super) fn playing_list(&self) -> Option<(Source, usize)> {
        let playing = self.report.playback.as_ref()?;
        let next = self.up_next.get(self.one_shot, UpNext::load);
        let window = around(&next, playing).filter(|window| !window.name.is_empty())?;
        Some((source_of(window)?, window.at as usize))
    }

    /// Opens the list that plays.
    pub(super) fn return_to_list(&mut self) {
        let Some((source, at)) = self.playing_list() else {
            return;
        };
        let context = context_of(&source);
        let kept = self.screen.kept.iter();
        let list = kept
            .rev()
            .find(|(of, _)| Some(of.as_str()) == context)
            .map(|(_, list)| list.clone());
        let song = list.is_none().then(|| self.uri().to_owned());
        let list = list.unwrap_or_else(|| self.placed(at));
        self.show(View::List);
        self.screen.returns = None;
        self.screen.trail.clear();
        self.screen.trail.push(source);
        self.load_until((list.selected + self.page()).min(FURTHEST));
        self.screen.list = list;
        self.screen.find = song;
    }

    /// A list with row `at` selected in the middle of the pane.
    fn placed(&self, at: usize) -> List {
        let page = self.page();
        let mut list = List::default();
        list.selected = at + page / 2;
        list.settle(usize::MAX, page);
        list.selected = at;
        list
    }

    /// Selects the song once its rows are there, as some rows of a playlist don't show.
    pub(super) fn find_row(&mut self) {
        let Some(song) = &self.screen.find else {
            return;
        };
        let listing = self.listing();
        if listing.loading {
            return;
        }
        let near = self.screen.list.selected;
        let rows = listing.rows.iter().enumerate();
        let found = rows
            .filter(|(_, row)| row.uri == *song)
            .min_by_key(|(at, _)| at.abs_diff(near));
        if let Some((at, _)) = found {
            self.screen.list = self.placed(at);
        }
        self.screen.find = None;
    }

    /// The button to the list that plays, with its column: on the right of a line that has
    /// `taken` columns used.
    pub(super) fn back_button(&self, columns: u16, taken: usize) -> Option<(u16, String)> {
        let (source, _) = self.playing_list()?;
        let name = match &source {
            Source::Playlist { name, .. } | Source::Album { name, .. } => name.as_str(),
            _ => "Liked Songs",
        };
        let room = usize::from(columns).saturating_sub(taken + 3);
        let full = format!("‹ Back to {name}");
        let label = if width(&full) <= room {
            full
        } else if room >= 16 {
            truncate(&full, room)
        } else if room >= 6 {
            "‹ Back".to_owned()
        } else {
            return None;
        };
        let x = usize::from(columns).saturating_sub(width(&label) + 1);
        Some((u16::try_from(x).ok()?, label))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        api::{Found, Playback},
        state::{Listing, Report},
        testing,
    };
    use rexkit_block::{Frame, MouseKind, RexBlock};

    const LIST: &str = "spotify:playlist:p";

    fn song(at: u32) -> Found {
        Found {
            kind: "track".to_owned(),
            name: format!("Song {at}"),
            uri: format!("spotify:track:{at}"),
            at,
            ..Found::default()
        }
    }

    /// A player on song `at` of the list `context`.
    fn playing(context: &str, at: u32) -> Spotify {
        let mut pane = testing::pane();
        Report::update(|report| {
            report.playback = Some(Playback {
                title: format!("Song {at}"),
                uri: format!("spotify:track:{at}"),
                playing: true,
                duration_ms: 200_000,
                context: context.to_owned(),
                ..Playback::default()
            });
            report.fetched_at_ms = u64::MAX / 2;
        });
        UpNext {
            after: format!("spotify:track:{at}"),
            rows: Vec::new(),
            window: Window {
                context: context.to_owned(),
                name: "Road trip".to_owned(),
                total: 900,
                at,
                rows: (at.saturating_sub(2)..at + 12).map(song).collect(),
            },
        }
        .save();
        pane.report = Report::load();
        pane.on_resize(80, 30);
        pane
    }

    fn arrive(rows: std::ops::Range<u32>) {
        Listing::update(|listing| {
            listing.loading = false;
            listing.rows = rows.map(song).collect();
        });
    }

    fn heading(pane: &Spotify) -> String {
        let mut frame = Frame::new(pane.size.0, pane.size.1);
        pane.render(&mut frame);
        let spans = frame.ops.iter().flat_map(|op| &op.spans);
        let back = spans
            .map(|span| &span.text)
            .find(|text| text.contains("Back"));
        back.cloned().unwrap_or_default()
    }

    #[test]
    fn opens_at_the_song_and_later_where_it_was_left() {
        let mut pane = playing(LIST, 300);
        assert_eq!(heading(&pane), "‹ Back to Road trip");
        pane.on_key(testing::key("u"));
        assert!(matches!(
            pane.screen.trail.last(),
            Some(Source::Playlist { .. })
        ));
        assert!(
            (300..400).contains(&Listing::load().until),
            "{}",
            Listing::load().until
        );
        assert_eq!(pane.screen.list.selected, 300);
        // Two rows before it don't show.
        arrive(2..400);
        pane.on_tick(1000);
        assert_eq!(pane.screen.list.selected, 298);
        pane.on_key(testing::key("Down"));
        pane.on_key(testing::key("Down"));
        let left = pane.screen.list.clone();
        pane.on_key(testing::key("Esc"));
        assert_eq!(pane.screen.view, View::Player);
        pane.on_key(testing::key("u"));
        assert_eq!(pane.screen.list, left);
        assert!(Listing::load().until > left.selected);
    }

    #[test]
    fn works_for_albums_and_liked_songs_by_click_too() {
        for context in ["spotify:album:a", "spotify:user:me:collection"] {
            let mut pane = playing(context, 3);
            let line = heading(&pane);
            assert!(line.contains("Back to "), "{line}");
            let columns = pane.size.0;
            let y = pane.section(pane.size).map_or(0, |section| section.top);
            pane.on_mouse(testing::mouse(MouseKind::Down, columns - 3, y));
            assert_eq!(pane.screen.view, View::List, "{context}");
            assert_eq!(pane.screen.trail.len(), 1);
            assert_eq!(pane.screen.list.selected, 3);
        }
    }

    #[test]
    fn hides_without_a_list_and_shortens_where_narrow() {
        let mut pane = playing("", 3);
        assert_eq!(heading(&pane), "");
        pane.on_key(testing::key("u"));
        assert_eq!(pane.screen.view, View::Player);
        let pane = playing(LIST, 3);
        assert_eq!(
            pane.back_button(18, 8).map(|b| b.1).as_deref(),
            Some("‹ Back")
        );
        assert_eq!(pane.back_button(12, 8), None);
        let cut = pane.back_button(27, 8).map(|b| b.1).unwrap_or_default();
        assert_eq!(width(&cut), 16, "{cut}");
    }

    #[test]
    fn keeps_only_some_places_and_none_of_other_lists() {
        let mut pane = testing::pane();
        pane.screen.view = View::List;
        arrive(0..3);
        for at in 0..10 {
            pane.screen.trail = vec![Source::Album {
                uri: format!("spotify:album:{at}"),
                name: String::new(),
            }];
            pane.keep_place();
        }
        assert_eq!(pane.screen.kept.len(), KEPT);
        pane.screen.trail = vec![Source::Queue];
        pane.keep_place();
        assert_eq!(pane.screen.kept.len(), KEPT);
    }
}
