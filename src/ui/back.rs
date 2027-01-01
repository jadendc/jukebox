//! Going back to the playlist, album or Liked Songs that plays, at the song.
//!
//! That is the song that plays, or else the one last picked there, or else where the list was
//! left. Rows are loaded from the top, so only as many as reach it are asked for, one page after
//! the other. Until they are in, the place to go to is kept aside, as selecting a row that is not
//! there would lose it.

use rexkit_block::widgets::{truncate, width, List};
use serde::{Deserialize, Serialize};

use super::{view::visible, Mode, Spotify, View};
use crate::{
    api::{Found, Source, Window},
    store::now_ms,
};

/// The places kept.
const KEPT: usize = 8;
/// The furthest row that is loaded up to. No song is looked for beyond it.
const FURTHEST: usize = 1000;

/// The rows that stay above the song.
const LEAD: usize = 2;

/// Where a list that is opening is to go.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Aim {
    /// The song to select. Empty for a kept place.
    uri: String,
    /// Where it should be, counted from 0.
    row: usize,
    place: Option<List>,
}

/// The song last played from a list.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Picked {
    source: Source,
    uri: String,
    row: usize,
    at_ms: u64,
}

/// What a list's place is kept under, for those that can play.
fn context_of(source: &Source) -> Option<&str> {
    match source {
        Source::Playlist { uri, .. } | Source::Album { uri, .. } => Some(uri),
        Source::Liked => Some(":collection"),
        _ => None,
    }
}

fn is_of(source: &Source, context: &str) -> bool {
    match source {
        Source::Liked => context.ends_with(":collection"),
        _ => context_of(source) == Some(context),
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

/// The selected row of a list of kept rows.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Mark {
    generation: u64,
    /// Which row it is, and where among those that show.
    key: String,
    at: usize,
    /// The rows above it on screen.
    above: usize,
}

/// What tells a row from the others. The parts of the library have no address.
fn key_of(row: &Found) -> &str {
    if row.uri.is_empty() {
        &row.name
    } else {
        &row.uri
    }
}

impl Spotify {
    /// Keeps the selection on its row, and at its height, when the fresh rows take the place of
    /// the kept ones. Called before and after each event.
    pub(super) fn follow_fresh(&mut self) {
        if self.screen.view != View::List || self.screen.aim.is_some() {
            return;
        }
        let listing = self.listing();
        let rows = visible(&listing, &self.screen);
        if let Some(mark) = self.screen.mark.take() {
            // Not where a key has moved on since.
            let arrived = !listing.stale && mark.generation == listing.generation;
            if arrived && mark.at == self.screen.list.selected {
                let same = |&at: &usize| key_of(&listing.rows[rows[at]]) == mark.key;
                let found = (0..rows.len())
                    .filter(same)
                    .min_by_key(|at| at.abs_diff(mark.at));
                let to = found.unwrap_or_else(|| mark.at.min(rows.len().saturating_sub(1)));
                let page = self.page().max(1);
                let mut list = List::default();
                // Scrolls so that as many rows are above it as before.
                list.selected = to.saturating_sub(mark.above) + page - 1;
                list.settle(usize::MAX, page);
                list.selected = to;
                list.settle(rows.len(), page);
                self.screen.list = list;
            }
        }
        if !listing.stale {
            return;
        }
        let at = self.screen.list.selected;
        if let Some(&row) = rows.get(at) {
            let start = self.screen.list.visible(rows.len(), self.page()).start;
            self.screen.mark = Some(Mark {
                generation: listing.generation,
                key: key_of(&listing.rows[row]).to_owned(),
                at,
                above: at.saturating_sub(start),
            });
        }
    }

    /// Keeps where the list on screen is. Called before a key or the mouse changes anything.
    pub(super) fn keep_place(&mut self) {
        let browsing = self.screen.view == View::List && matches!(self.screen.mode, Mode::Browse);
        if !browsing || self.screen.reordered() || self.screen.aim.is_some() {
            return;
        }
        let Some(source) = self.screen.trail.last().cloned() else {
            return;
        };
        if context_of(&source).is_none() || self.listing().rows.is_empty() {
            return;
        }
        let kept = &mut self.screen.kept;
        kept.retain(|(of, _)| context_of(of) != context_of(&source));
        kept.push((source, self.screen.list.clone()));
        if kept.len() > KEPT {
            kept.remove(0);
        }
    }

    /// Notes the song that is being played from a list, at row `row` of it.
    pub(super) fn note_pick(&mut self, source: &Source, uri: &str, row: usize) {
        if context_of(source).is_some() {
            self.screen.last_played = Some(Picked {
                source: source.clone(),
                uri: uri.to_owned(),
                row,
                at_ms: now_ms(),
            });
        }
    }

    /// The same for a song of the list that plays, clicked on the Now page.
    pub(super) fn pick_from_window(&mut self, uri: &str) {
        let next = self.up_next();
        let row = next.window.rows.iter().find(|row| row.uri == uri);
        if let (Some(source), Some(row)) = (source_of(&next.window), row) {
            self.note_pick(&source, uri, row.at as usize);
        }
    }

    /// The list that plays, with where to go in it.
    pub(super) fn playing_list(&self) -> Option<(Source, Aim)> {
        let playing = self.report.playback.as_ref()?;
        let aim = |uri: &str, row| Aim {
            uri: uri.to_owned(),
            row,
            place: None,
        };
        let picked = self.screen.last_played.as_ref();
        // What Spotify said before the pick is about the song from before.
        let newest =
            picked.filter(|one| self.report.fetched_at_ms < one.at_ms || one.uri == playing.uri);
        if let Some(one) = newest {
            return Some((one.source.clone(), aim(&one.uri, one.row)));
        }
        let next = self.up_next();
        let window = &next.window;
        let context = if playing.context.is_empty() {
            &window.context
        } else {
            &playing.context
        };
        let named = *context == window.context && !window.name.is_empty();
        let rows = window.rows.iter().filter(|row| row.uri == playing.uri);
        let row = rows.min_by_key(|row| row.at.abs_diff(window.at));
        if let (true, Some(row), Some(source)) = (named, row, source_of(window)) {
            return Some((source, aim(&row.uri, row.at as usize)));
        }
        // Spotify often names nothing for Liked Songs, or can't be asked: the list last played from
        // is then the best that is known.
        let of = |one: &&Picked| playing.context.is_empty() || is_of(&one.source, &playing.context);
        if let Some(one) = picked.filter(of) {
            return Some((one.source.clone(), aim(&one.uri, one.row)));
        }
        let kept = self.screen.kept.iter().rev();
        let (source, list) = kept
            .into_iter()
            .find(|(of, _)| is_of(of, &playing.context))?;
        let place = Aim {
            uri: String::new(),
            row: list.selected,
            place: Some(list.clone()),
        };
        Some((source.clone(), place))
    }

    /// Opens the list that plays.
    pub(super) fn return_to_list(&mut self) {
        let Some((source, aim)) = self.playing_list() else {
            return;
        };
        self.show(View::List);
        self.screen.returns = None;
        self.screen.trail.clear();
        // Where it was scrolled to, if it was looked at, and else at the song.
        let of = context_of(&source);
        let kept = self
            .screen
            .kept
            .iter()
            .find(|(one, _)| context_of(one) == of);
        let kept = kept.map(|(_, list)| list.clone());
        self.screen.trail.push(source);
        if let Some(list) = kept {
            return self.load_at(list);
        }
        self.load_until((aim.row + self.page()).min(FURTHEST));
        self.screen.aim = Some(aim);
    }

    /// Loads the list on the trail, to show it as `list` had it.
    pub(super) fn load_at(&mut self, list: List) {
        self.load_until((list.selected + self.page()).min(FURTHEST));
        self.screen.aim = Some(Aim {
            uri: String::new(),
            row: list.selected,
            place: Some(list),
        });
    }

    /// A list with row `at` selected, a couple of rows below the top.
    fn placed(&self, at: usize) -> List {
        let page = self.page().max(1);
        let lead = LEAD.min(page - 1).min(at);
        let mut list = List::default();
        list.selected = at - lead + page - 1;
        list.settle(usize::MAX, page);
        list.selected = at;
        list
    }

    /// Goes where the list is to go, once the row is there.
    pub(super) fn take_aim(&mut self) {
        if self.screen.view != View::List {
            self.screen.aim = None;
        }
        let Some(aim) = &self.screen.aim else {
            return;
        };
        let listing = self.listing();
        // Rows that don't show make it come earlier, never later.
        if listing.loading && listing.rows.len() <= aim.row {
            return;
        }
        let Some(last) = listing.rows.len().checked_sub(1) else {
            return;
        };
        let rows = listing.rows.iter().enumerate();
        let found = rows
            .filter(|(_, row)| row.uri == aim.uri)
            .map(|(at, _)| at)
            .min_by_key(|at| at.abs_diff(aim.row));
        // The fresh rows may have it, where the kept ones don't.
        if found.is_none() && !aim.uri.is_empty() && listing.stale && listing.loading {
            return;
        }
        let song = found.unwrap_or_else(|| aim.row.min(last));
        let kept = aim.place.clone();
        self.screen.list = kept.unwrap_or_else(|| self.placed(song));
        self.screen.aim = None;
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
        state::{Listing, Report, UpNext},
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
            context: context.to_owned(),
            rows: Vec::new(),
            sources: Vec::new(),
            before: Vec::new(),
            window: Window {
                stops: None,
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

    /// One event, as Rex has it done: by a new process that only has the saved state.
    fn process(state: &mut Option<serde_json::Value>, event: impl FnOnce(&mut Spotify)) -> Spotify {
        let mut pane = Spotify::load();
        pane.on_init(state.clone().or_else(|| Some(serde_json::json!({}))));
        event(&mut pane);
        if let Some(saved) = pane.save_state() {
            *state = Some(saved);
        }
        pane
    }

    #[test]
    fn the_button_lands_on_song_237_through_the_events_that_rex_sends() {
        drop(playing(LIST, 236));
        let mut state = None;
        process(&mut state, |pane| pane.on_key(testing::key("u")));
        // The first page is in, and the mouse is let go of, or merely moves.
        arrive(0..50);
        Listing::update(|listing| listing.loading = true);
        process(&mut state, |pane| {
            pane.on_mouse(testing::mouse(MouseKind::Up, 70, 12));
        });
        arrive(0..300);
        process(&mut state, |pane| pane.on_tick(1000));
        let pane = process(&mut state, |pane| pane.on_resize(100, 40));
        let shown = testing::screen(&pane);
        assert_eq!(pane.screen.list.selected, 236, "{shown}");
        let first = pane.screen.list.visible(300, pane.page()).start;
        assert_eq!(first, 234, "{shown}");
    }

    /// The window as it is once song `at` plays.
    fn now_plays(pane: &mut Spotify, at: u32) {
        Report::update(|report| {
            if let Some(playback) = &mut report.playback {
                playback.uri = format!("spotify:track:{at}");
            }
        });
        pane.report = Report::load();
    }

    #[test]
    fn goes_to_the_song_at_first_and_later_to_where_the_list_was_left() {
        let mut pane = playing(LIST, 300);
        assert_eq!(heading(&pane), "‹ Back to Road trip");
        pane.on_key(testing::key("u"));
        assert!(matches!(
            pane.screen.trail.last(),
            Some(Source::Playlist { .. })
        ));
        assert!((300..400).contains(&Listing::load().until));
        // Two rows before it don't show.
        arrive(2..400);
        pane.on_tick(1000);
        assert_eq!(pane.screen.list.selected, 298);
        pane.on_key(testing::key("Down"));
        pane.on_key(testing::key("Esc"));
        assert_eq!(pane.screen.view, View::Player);
        now_plays(&mut pane, 305);
        pane.on_key(testing::key("u"));
        arrive(0..400);
        pane.on_tick(1000);
        assert_eq!(pane.screen.list.selected, 299);
    }

    #[test]
    fn a_song_picked_in_the_list_or_on_the_now_page_is_the_target_until_it_plays() {
        let mut pane = playing(LIST, 3);
        pane.on_key(testing::key("u"));
        arrive(0..40);
        pane.on_tick(1000);
        for _ in 0..20 {
            pane.on_key(testing::key("Down"));
        }
        pane.on_key(testing::key("Enter"));
        assert_eq!(pane.screen.view, View::Player);
        // Spotify has not said yet that it plays.
        pane.report.fetched_at_ms = 0;
        pane.on_key(testing::key("u"));
        arrive(0..40);
        pane.on_tick(1000);
        assert_eq!(pane.screen.list.selected, 23);
        // Clicked in the timeline.
        let mut pane = playing(LIST, 3);
        pane.pick_from_window("spotify:track:9");
        pane.report.fetched_at_ms = 0;
        assert_eq!(pane.playing_list().map(|(_, aim)| aim.row), Some(9));
    }

    #[test]
    fn a_queued_song_leaves_the_picked_one_or_else_the_kept_place() {
        let mut pane = playing(LIST, 3);
        now_plays(&mut pane, 999);
        assert_eq!(pane.playing_list().map(|(_, aim)| aim.row), None);
        let mut kept = List::default();
        kept.selected = 7;
        let source = Source::Playlist {
            uri: LIST.to_owned(),
            name: "Road trip".to_owned(),
        };
        pane.screen.kept.push((source.clone(), kept));
        pane.on_key(testing::key("u"));
        arrive(0..40);
        pane.on_tick(1000);
        assert_eq!(pane.screen.list.selected, 7);
        pane.note_pick(&source, "spotify:track:11", 11);
        pane.screen.view = View::Player;
        assert_eq!(pane.playing_list().map(|(_, aim)| aim.row), Some(11));
    }

    #[test]
    fn goes_back_to_where_the_list_was_scrolled_even_without_a_queue() {
        let mut pane = playing("", 3);
        let mut kept = List::default();
        kept.selected = 30;
        pane.screen.kept.push((Source::Liked, kept));
        pane.note_pick(&Source::Liked, "spotify:track:2", 2);
        // Another song since, and nothing is told of what it plays in.
        now_plays(&mut pane, 999);
        UpNext::forget();
        pane.up_next.set(UpNext::default());
        let (x, y, label) = pane.lone_back(pane.size).unwrap_or_default();
        assert_eq!(label, "‹ Back to Liked Songs");
        pane.on_mouse(testing::mouse(MouseKind::Down, x + 1, y));
        assert_eq!(pane.screen.trail, [Source::Liked]);
        arrive(0..40);
        pane.on_tick(1000);
        assert_eq!(pane.screen.list.selected, 30);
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
            arrive(0..10);
            pane.on_tick(1000);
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
