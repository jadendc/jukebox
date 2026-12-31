//! The player of a very small pane, without tabs or the bar.
//!
//! ```text
//! one line     ▮▮  title · artist                  ◂◂  ▸▸
//!
//! two lines    title · artist                                 Spotify
//!              ◂◂  ▮▮  ▸▸    1:01 ━━━●──── 3:35
//!
//! three to 8   cover title ⋯
//!              cover artist
//!              ◂◂  ▮▮  ▸▸
//!              1:01 ━━━━━━━●────────── 3:35
//!              Next: title · artist
//!              volume, or what a key just said
//!              Content from Spotify
//! ```
//!
//! A pane of one or two lines has this whatever view it was on, as none would fit. The keys that
//! would open one do nothing there.
//!
//! Every size credits Spotify: on its own line where there is one to spare, and otherwise at the end
//! of the line with the title or the buttons.

use super::cells;
use super::{
    chrome::{clicked, draw_transport, print_to, progress_spans, transport},
    line,
    seek::Bar,
    volume, Spotify, View,
};
use crate::{
    api::Playback,
    cover::{self, Cover},
};
use rexkit_block::{widgets::width, Frame, KeyEvent, MouseEvent, MouseKind, Style};

/// Below either of these, what is playing has this layout.
const HEIGHT: u16 = 9;
const WIDTH: u16 = 28;
/// The most lines of a pane that has nothing but this.
const LINES: u16 = 2;
/// Below this height, the bar under the player would only say the same again.
const BAR_UNDER_NOW: u16 = 16;
/// From this width, the one line has previous and next too.
const ALL_BUTTONS: u16 = 34;
/// From this width, a pane of three lines or more has the small cover.
const WITH_COVER: u16 = 36;
/// The columns of the three buttons and the space after them.
const BUTTONS: u16 = 16;
/// The fewest cells of a progress bar.
const SHORTEST: u16 = 4;
/// The row of the next song, in a pane that has one.
const NEXT_ROW: u16 = 5;
/// Who the songs are from, where the whole line fits and where only the name does.
const CREDIT: &str = "Content from Spotify";
const SHORT_CREDIT: &str = "Spotify";

/// Where the parts are.
struct Places {
    /// The previous, play and next buttons, each on row `y`.
    buttons: Vec<(u16, &'static str, &'static str)>,
    y: u16,
    bar: Option<Bar>,
}

impl Spotify {
    /// Whether what is playing shows, with nothing over it.
    pub(super) fn on_now(&self) -> bool {
        let screen = &self.screen;
        let over = screen.help || screen.menu.is_some() || screen.lyrics_open;
        screen.view == View::Player && !over && screen.tour.is_none()
    }

    /// Whether a pane of this size has the small player.
    pub(super) fn is_mini(&self, (columns, height): (u16, u16)) -> bool {
        // Home has no room there either.
        let player = self.on_now() || self.screen.view == View::Home;
        height <= LINES || player && (height < HEIGHT || columns < WIDTH)
    }

    /// Whether to leave out the bar under what is shown.
    pub(super) fn has_no_bar(&self, size: (u16, u16)) -> bool {
        self.is_mini(size) || self.on_now() && size.1 < BAR_UNDER_NOW
    }

    /// Whether the small player names the next song.
    pub(super) fn mini_has_next(&self) -> bool {
        self.is_mini(self.size) && self.size.1 >= NEXT_ROW
    }

    fn places(&self, (columns, height): (u16, u16)) -> Places {
        let playing = self.playing();
        let three = |x| transport(x, playing, true).to_vec();
        let duration = self
            .report
            .playback
            .as_ref()
            .map_or(0, |now| now.duration_ms);
        let time = super::cells(&super::player::clock(duration));
        // A bar from `x` to the end, between its two times.
        let bar = |x: u16, y: u16| {
            let cells = columns.saturating_sub(x + 2 * time + 2).min(60);
            (cells >= SHORTEST).then_some(Bar {
                x: x + time + 1,
                y,
                cells,
            })
        };
        match height {
            1 if columns >= ALL_BUTTONS => Places {
                buttons: three(columns - BUTTONS + 2),
                y: 1,
                bar: None,
            },
            1 => Places {
                buttons: three(1)
                    .into_iter()
                    .skip(1)
                    .take(1)
                    .map(|(_, label, command)| (1, label, command))
                    .collect(),
                y: 1,
                bar: None,
            },
            2 => Places {
                buttons: three(1),
                y: 2,
                bar: bar(BUTTONS + 1, 2),
            },
            _ => {
                let y = if height == 3 { 2 } else { 3 };
                Places {
                    buttons: three(1),
                    y,
                    bar: bar(1, y + 1),
                }
            }
        }
    }

    pub(super) fn draw_mini(&self, frame: &mut Frame) {
        let (columns, height) = (frame.width, frame.height);
        let dim = Style::plain().dim();
        if !self.logged_in {
            line(frame, 1, 1, "Run: rexkit-jukebox setup", Style::plain());
            return;
        }
        let said = self.said();
        let Some(playback) = &self.report.playback else {
            let first = said.as_deref().unwrap_or("Nothing is playing.");
            line(frame, 1, 1, first, Style::plain().bold());
            if height > 1 {
                line(frame, 1, 2, "o opens Spotify", dim);
            }
            return;
        };
        let places = self.places((columns, height));
        draw_transport(frame, 0, places.y, places.buttons.iter().copied(), playback);
        let bold = Style::plain().bold();
        let both = format!("{} · {}", playback.title, playback.artist);
        // A tall enough pane has the credit on its last line. A lower one shares a line with it:
        // that of the buttons where they leave room, and that of the title otherwise.
        let own_line = height > NEXT_ROW + 1;
        let beside = !own_line && height > LINES && columns > BUTTONS + cells(SHORT_CREDIT);
        let mut title_end = columns + 1;
        if !own_line {
            let (row, from, to) = match height {
                1 if places.buttons.len() > 1 => (1, 1, columns - BUTTONS),
                _ if beside => (places.y, BUTTONS + 1, columns + 1),
                _ => (1, 1, columns + 1),
            };
            let credit = if to - from >= cells(CREDIT) && (beside || columns >= 60) {
                CREDIT
            } else {
                SHORT_CREDIT
            };
            let at = to.saturating_sub(cells(credit)).max(1);
            print_to(frame, (at, row), to, credit, dim.clone());
            if row == 1 {
                title_end = at.saturating_sub(1);
            }
        }
        if height <= LINES {
            let x = if height == 1 && places.buttons.len() == 1 {
                6
            } else {
                1
            };
            // A note goes at the next key, and until then takes the song's place.
            let text = self.report.note.as_ref().unwrap_or(&both);
            print_to(frame, (x, 1), title_end, text, bold);
        } else {
            let x = if height >= 4 && columns >= WITH_COVER {
                self.draw_mini_cover(frame, playback)
            } else {
                1
            };
            if places.y == 2 {
                print_to(frame, (x, 1), title_end, &both, bold);
            } else {
                print_to(frame, (x, 1), title_end, &playback.title, bold);
                print_to(frame, (x, 2), columns + 1, &playback.artist, Style::plain());
            }
        }
        if let Some(bar) = places.bar {
            self.draw_mini_bar(frame, playback, bar);
        }
        if height < NEXT_ROW {
            return;
        }
        if let Some(next) = self.following() {
            let text = format!("Next: {} · {}", next.name, next.by);
            line(frame, 1, NEXT_ROW, &text, dim.clone());
        }
        if height > NEXT_ROW {
            let volume = playback.volume.map(|volume| format!("♪ {volume}%"));
            if let Some(text) = said.or(volume) {
                line(frame, 1, NEXT_ROW + 1, &text, dim.clone());
            }
        }
        if own_line {
            let credit = if columns >= cells(CREDIT) {
                CREDIT
            } else {
                SHORT_CREDIT
            };
            line(frame, 1, height, credit, dim);
        }
    }

    /// The small cover at the top left. Returns where the text then starts.
    fn draw_mini_cover(&self, frame: &mut Frame, playback: &Playback) -> u16 {
        let (thumb, pictures) = (&playback.thumb, self.marks_pictures());
        if self.thumbs().draw(frame, 1, 1, thumb, pictures) {
            return cover::TINY + 2;
        }
        // Until then, the big cover made small.
        let cover = Cover::load();
        // The kept cover may still be that of the song before.
        if cover.url != playback.image || cover.rgb().is_empty() {
            return 1;
        }
        cover.draw_tiny(frame, 1, 1);
        cover::TINY + 2
    }

    fn draw_mini_bar(&self, frame: &mut Frame, playback: &Playback, bar: Bar) {
        let progress = self.shown_progress();
        let time = width(&super::player::clock(playback.duration_ms));
        let from = bar.x.saturating_sub(u16::try_from(time).unwrap_or(0) + 1);
        let left = self.screen.remaining;
        let spans = progress_spans(progress, playback.duration_ms, bar.cells, left);
        frame.print(from, bar.y, spans);
    }

    /// Takes a key of a small pane. `false` where it is left to the usual.
    pub(super) fn mini_key(&mut self, event: &KeyEvent) -> bool {
        let key = event.key.as_str();
        let plays = [
            "Space", " ", "n", "p", "Left", "Right", "Up", "Down", "+", "-", "s", "x", "f", "y",
            "r", "o", "Y",
        ];
        if !event.ctrl && !event.alt && plays.contains(&key) {
            self.player_key(key);
            return true;
        }
        // The sleep timer, the digits and going back work as everywhere. Where nothing but this
        // shows, nothing is opened that could not be seen.
        let digit = key.len() == 1 && key.starts_with(|one: char| one.is_ascii_digit());
        self.size.1 <= LINES && !(digit || key == "z" || key == "U")
    }

    pub(super) fn mini_mouse(&mut self, event: &MouseEvent) {
        match event.kind {
            MouseKind::ScrollUp => return self.change_volume(volume::step()),
            MouseKind::ScrollDown => return self.change_volume(-volume::step()),
            MouseKind::Down => {}
            _ => return,
        }
        self.forget_note();
        let places = self.places(self.size);
        if event.y == places.y {
            if let Some(command) = clicked(&places.buttons, event.x) {
                return self.command(command);
            }
        }
        let Some(bar) = places.bar else {
            return;
        };
        let along = event.x.checked_sub(bar.x).filter(|&at| at < bar.cells);
        let (Some(along), Some(now)) = (along, &self.report.playback) else {
            return;
        };
        if event.y == bar.y {
            let to = now.duration_ms * u64::from(along) / u64::from(bar.cells - 1);
            self.seek(to);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        soloist::Player,
        state::{Queue, Report, UpNext},
        testing,
    };
    use rexkit_block::RexBlock;

    fn pane(columns: u16, height: u16) -> Spotify {
        let mut pane = testing::pane();
        Report {
            playback: Some(Playback {
                title: "A Fairly Long Song Title (Remastered)".to_owned(),
                artist: "Artist".to_owned(),
                playing: true,
                progress_ms: 61_000,
                duration_ms: 215_000,
                uri: "spotify:track:1".to_owned(),
                image: "url".to_owned(),
                volume: Some(60),
                ..Playback::default()
            }),
            fetched_at_ms: u64::MAX / 2,
            ..Report::default()
        }
        .save();
        pane.report = Report::load();
        pane.screen.player = Some(Player::App);
        pane.on_resize(columns, height);
        pane
    }

    fn drawn(pane: &Spotify) -> Frame {
        let mut frame = Frame::new(pane.size.0, pane.size.1);
        pane.render(&mut frame);
        frame
    }

    /// Every part is inside the pane, and nothing is over something else.
    fn assert_fits(frame: &Frame) {
        let mut taken = std::collections::BTreeSet::new();
        for op in &frame.ops {
            let cells = super::cells(&testing::text_of(op));
            let at = format!(
                "{:?} at {}x{}",
                testing::text_of(op),
                frame.width,
                frame.height
            );
            assert!(
                op.y <= frame.height && op.x + cells <= frame.width + 1,
                "{at}"
            );
            for x in op.x..op.x + cells {
                assert!(taken.insert((x, op.y)), "{at}");
            }
        }
    }

    #[test]
    fn the_digits_seek_in_a_pane_of_one_line_too() {
        let mut pane = pane(40, 1);
        pane.on_key(testing::key("5"));
        let queued = std::iter::from_fn(Queue::pop).map(|words| words.join(" "));
        assert_eq!(queued.collect::<Vec<_>>(), ["seek 107500"]);
    }

    #[test]
    fn fits_every_small_size() {
        for columns in [16, 24, 30, 36, 60, 100] {
            for height in 1..=12 {
                let pane = pane(columns, height);
                assert_fits(&drawn(&pane));
            }
        }
    }

    #[test]
    fn one_and_two_lines_say_the_song_and_play() {
        let one = testing::screen_of(&pane(60, 1), 60, 1);
        for part in ["A Fairly", "▮▮", "◂◂", "▸▸"] {
            assert!(one.contains(part), "{one}");
        }
        let narrow = testing::screen_of(&pane(24, 1), 24, 1);
        assert!(narrow.contains("▮▮") && !narrow.contains("◂◂"), "{narrow}");
        let two = testing::screen_of(&pane(60, 2), 60, 2);
        for part in ["A Fairly", "▸▸", "1:01", "3:35", "●"] {
            assert!(two.contains(part), "{two}");
        }
    }

    #[test]
    fn every_small_size_credits_spotify() {
        for columns in [16, 24, 30, 36, 60, 100] {
            for height in 1..=8 {
                let screen = testing::screen_of(&pane(columns, height), columns, height);
                assert!(screen.contains("Spotify"), "{columns}x{height}: {screen}");
            }
        }
        let wide = testing::screen_of(&pane(60, 4), 60, 4);
        assert!(wide.contains("Content from Spotify"), "{wide}");
    }

    #[test]
    fn a_small_pane_has_no_tabs_or_bar_and_names_the_next() {
        let pane = pane(50, 8);
        UpNext {
            after: "spotify:track:1".to_owned(),
            rows: vec![crate::api::Found {
                name: "After".to_owned(),
                by: "Them".to_owned(),
                ..Default::default()
            }],
            ..Default::default()
        }
        .save();
        assert_eq!(pane.bar_rows(pane.size), 0);
        let screen = testing::screen_of(&pane, 50, 8);
        for part in ["Next: After · Them", "♪ 60%", "Content from Spotify"] {
            assert!(screen.contains(part), "{screen}");
        }
        assert!(!screen.contains("Library"), "{screen}");
    }

    #[test]
    fn keys_of_two_lines_play_and_open_nothing() {
        let mut pane = pane(60, 2);
        for key in ["b", "/", "?", "Esc", "."] {
            pane.on_key(testing::key(key));
        }
        assert_eq!((pane.screen.view, pane.screen.help), (View::Player, false));
        assert_eq!(testing::started().len(), 0);
        pane.on_key(testing::key("n"));
        assert_eq!(testing::started(), [["next"]]);
        // A taller one opens what it is asked to.
        pane.on_resize(60, 8);
        pane.on_key(testing::key("b"));
        assert_eq!(pane.screen.view, View::List);
    }

    #[test]
    fn clicks_play_seek_and_turn_the_volume() {
        for height in [1, 2, 3, 6] {
            crate::once::forget();
            while Queue::pop().is_some() {}
            let mut pane = pane(60, height);
            let places = pane.places(pane.size);
            let next = places.buttons[2].0;
            let before = testing::started().len();
            pane.on_mouse(testing::mouse(MouseKind::Down, next, places.y));
            assert_eq!(testing::started()[before], ["next"], "{height}");
            if let Some(bar) = places.bar {
                pane.on_mouse(testing::mouse(
                    MouseKind::Down,
                    bar.x + bar.cells - 1,
                    bar.y,
                ));
                assert_eq!(
                    Queue::pop(),
                    Some(vec!["seek".to_owned(), "214000".to_owned()])
                );
            }
            pane.on_mouse(testing::mouse(MouseKind::Up, 1, 1));
            pane.on_mouse(testing::mouse(MouseKind::ScrollUp, 1, 1));
            pane.on_mouse(testing::mouse(MouseKind::ScrollDown, 1, 1));
            assert!(Queue::pop().is_some());
        }
    }

    #[test]
    fn says_when_nothing_plays_and_when_logged_out() {
        let mut pane = testing::pane();
        pane.on_resize(40, 2);
        assert!(testing::screen_of(&pane, 40, 2).contains("Nothing is playing."));
        pane.logged_in = false;
        assert!(testing::screen_of(&pane, 40, 2).contains("setup"));
    }
}
