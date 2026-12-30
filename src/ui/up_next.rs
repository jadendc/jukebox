//! What plays next, under the player where a tall pane would be blank.
//!
//! Each look at the queue is a request, so it is asked for only when another song plays, a pane is
//! opened or the queue was changed, and only by a player with room to show it.

use super::{columns, line, Spotify, View, ACCENT};
use crate::{
    background::UP_NEXT,
    state::UpNext,
    store::{self, now_ms},
};
use rexkit_block::{Frame, Style};
use std::rc::Rc;

/// With room for fewer songs, none show.
const FEWEST: u16 = 3;

impl Spotify {
    /// The heading's row and how many songs fit under it, above an empty row and the links.
    fn up_next_room(&self, size: (u16, u16)) -> Option<(u16, usize)> {
        self.report.playback.as_ref()?;
        let top = self.player_end(size) + 1;
        let room = size.1.saturating_sub(2).saturating_sub(top + 1);
        (room >= FEWEST).then(|| (top, usize::from(room).min(UP_NEXT)))
    }

    fn up_next(&self) -> Rc<UpNext> {
        self.up_next.get(self.one_shot, UpNext::load)
    }

    /// The heading's row and the songs to show. The file is only read when there is room.
    fn up_next_shown(&self, size: (u16, u16)) -> Option<(u16, Rc<UpNext>, usize)> {
        let (top, room) = self.up_next_room(size)?;
        let next = self.up_next();
        let playing = &self.report.playback.as_ref()?.uri;
        let count = room.min(next.rows.len());
        (count > 0 && next.after == *playing).then_some((top, next, count))
    }

    /// Asks for the queue if the one kept is not of this song.
    pub(super) fn want_up_next(&mut self) {
        // While asks go unanswered, only the poll tries again.
        let waits = self.report.failures > 0 || now_ms() < self.report.wait_until_ms;
        if self.screen.view != View::Player || self.screen.help || waits {
            return;
        }
        if self.up_next_room(self.size).is_none() {
            return;
        }
        let uri = self.uri().to_owned();
        if uri.is_empty() || self.up_next().after == uri {
            return;
        }
        // Noted first, so that the next ticks and other panes don't ask too.
        let asked = UpNext {
            after: uri.clone(),
            rows: Vec::new(),
        };
        if store::write(&store::path("upnext.json"), &asked).is_ok() {
            self.up_next.set(asked);
            self.start(&["up-next", &uri]);
        }
    }

    pub(super) fn draw_up_next(&self, frame: &mut Frame) {
        let Some((top, next, count)) = self.up_next_shown((frame.width, frame.height)) else {
            return;
        };
        line(frame, 3, top, "Up next", Style::plain().fg(ACCENT));
        for (y, found) in (top + 1..).zip(&next.rows[..count]) {
            let text = columns::queued(found, frame.width);
            line(frame, 3, y, &text, Style::plain());
        }
    }

    /// Opens the queue for a click on the heading or a song. `false` if it was elsewhere.
    pub(super) fn click_up_next(&mut self, y: u16) -> bool {
        let hit = self
            .up_next_shown(self.size)
            .is_some_and(|(top, _, count)| {
                (usize::from(top)..=usize::from(top) + count).contains(&usize::from(y))
            });
        if hit {
            self.player_key("q");
        }
        hit
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        api::{Found, Playback, Source},
        state::{Listing, Report},
        testing,
    };
    use rexkit_block::{widgets::width, MouseKind, RexBlock};

    fn song(uri: &str) -> Playback {
        Playback {
            title: "Now".to_owned(),
            playing: true,
            duration_ms: 200_000,
            uri: uri.to_owned(),
            image: "url".to_owned(),
            ..Playback::default()
        }
    }

    fn report(change: impl FnOnce(&mut Report)) {
        Report::update(change);
    }

    /// A pane of this size that plays a song, with nothing else to ask for.
    fn playing(columns: u16, height: u16) -> Spotify {
        let mut pane = testing::pane();
        report(|report| {
            report.playback = Some(song("spotify:track:1"));
            report.fetched_at_ms = u64::MAX / 2;
        });
        assert!(store::write(&store::path("polled.json"), &(u64::MAX / 2)).is_ok());
        pane.report = Report::load();
        pane.on_resize(columns, height);
        pane
    }

    fn queued(after: &str, songs: usize) {
        let rows = (0..songs)
            .map(|i| Found {
                kind: "song".to_owned(),
                name: format!("Next {i} 日本語の長い長い曲名 and more of it"),
                by: "Band".to_owned(),
                duration_ms: 65_000,
                ..Found::default()
            })
            .collect();
        let after = after.to_owned();
        UpNext { after, rows }.save();
    }

    /// The rows from the heading on, without the links.
    fn section(pane: &Spotify) -> Vec<(u16, u16, String)> {
        let (columns, height) = pane.size;
        let mut frame = Frame::new(columns, height);
        pane.render(&mut frame);
        let text = |op: &rexkit_block::DrawOp| {
            let spans = op.spans.iter().map(|span| span.text.as_str());
            (op.y, op.x, spans.collect::<String>())
        };
        let all = frame.ops.iter().map(text);
        all.skip_while(|(.., text)| text != "Up next").collect()
    }

    #[test]
    fn fits_under_the_player_at_every_width() {
        queued("spotify:track:1", 10);
        for columns in [100, 80, 60, 44, 30] {
            let pane = playing(columns, 40);
            queued("spotify:track:1", 10);
            let shown = section(&pane);
            // The cover ends above row 19, and without one the status above row 15.
            let top = if columns >= 80 { 20 } else { 16 };
            assert_eq!(shown[0], (top, 3, "Up next".to_owned()), "{columns}");
            assert_eq!(shown.len(), 11, "{columns}");
            for (y, x, text) in &shown[1..] {
                assert!(*y < 38 && *x == 3, "{columns}");
                assert!(width(text) <= usize::from(columns) - 4, "{columns}: {text}");
                assert_eq!(text.ends_with("1:05"), columns >= 44, "{columns}: {text}");
                assert_eq!(text.contains("Band"), columns >= 60, "{columns}: {text}");
            }
        }
    }

    #[test]
    fn takes_as_many_songs_as_fit_and_at_least_three() {
        for (columns, height, songs) in [
            (60, 22, 3),
            (60, 21, 0),
            (60, 24, 5),
            (100, 25, 0),
            (100, 26, 3),
            (100, 60, 10),
        ] {
            let pane = playing(columns, height);
            queued("spotify:track:1", 12);
            assert_eq!(
                section(&pane).len().saturating_sub(1),
                songs,
                "{columns}x{height}"
            );
        }
        // A short queue shows what there is.
        let pane = playing(100, 30);
        queued("spotify:track:1", 1);
        assert_eq!(section(&pane).len(), 2);
    }

    #[test]
    fn goes_below_a_message() {
        let mut pane = playing(100, 30);
        queued("spotify:track:1", 10);
        pane.report.note = Some("x".repeat(150));
        let top = section(&pane)[0].0;
        assert_eq!(top, 23);
    }

    #[test]
    fn shows_nothing_of_another_song_or_when_nothing_plays() {
        let mut pane = playing(100, 30);
        queued("spotify:track:2", 5);
        assert_eq!(section(&pane).len(), 0);
        queued("spotify:track:1", 0);
        assert_eq!(section(&pane).len(), 0);
        queued("spotify:track:1", 5);
        pane.report.playback = None;
        assert_eq!(section(&pane).len(), 0);
    }

    #[test]
    fn asks_once_for_each_song_however_many_ticks() {
        let mut pane = playing(100, 30);
        let asked = || {
            let started = testing::started().into_iter();
            started.filter(|words| words[0] == "up-next").count()
        };
        for _ in 0..30 {
            pane.on_tick(1000);
        }
        assert_eq!(asked(), 1);
        report(|report| report.playback = Some(song("spotify:track:2")));
        pane.report = Report::load();
        for _ in 0..30 {
            pane.on_tick(1000);
        }
        assert_eq!(asked(), 2);
        assert_eq!(testing::started()[1], ["up-next", "spotify:track:2"]);
        // The queue was changed.
        UpNext::forget();
        pane.on_tick(1000);
        pane.on_tick(1000);
        assert_eq!(asked(), 3);
    }

    #[test]
    fn does_not_ask_where_it_would_not_show_or_while_waiting() {
        for case in 0..6 {
            let mut pane = playing(100, 30);
            UpNext::forget();
            match case {
                0 => pane.on_resize(100, 24),
                1 => pane.screen.view = View::Lyrics,
                2 => pane.screen.help = true,
                3 => pane.report.failures = 1,
                4 => pane.report.wait_until_ms = u64::MAX,
                _ => pane.report.playback = None,
            }
            pane.on_tick(1000);
            assert!(
                !testing::started().iter().any(|words| words[0] == "up-next"),
                "{case}"
            );
        }
    }

    #[test]
    fn only_a_new_pane_forgets_what_was_kept() {
        let mut pane = playing(100, 30);
        queued("spotify:track:1", 5);
        pane.on_init(Some(serde_json::json!({})));
        assert_eq!(UpNext::load().rows.len(), 5);
        pane.on_init(None);
        assert_eq!(UpNext::load().after, "");
    }

    #[test]
    fn a_click_on_the_heading_or_a_song_opens_the_queue() {
        for (y, opens) in [(19, false), (20, true), (23, true), (24, false)] {
            let mut pane = playing(100, 30);
            queued("spotify:track:1", 3);
            // Also under the cover.
            pane.on_mouse(testing::mouse(MouseKind::Down, 4, y));
            assert_eq!(pane.screen.view == View::List, opens, "{y}");
            if opens {
                assert_eq!(pane.screen.trail, [Source::Queue]);
                assert!(Listing::load().loading);
            }
        }
    }
}
