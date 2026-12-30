//! What is around the views and shared by them: the tabs on top, filled buttons, and under a list
//! what is playing.
//!
//! ```text
//! wide    cover  title                   prev play next
//!         cover  artist          time  progress  time
//! narrow  title · artist    time         prev play next
//! ```

use super::{
    accent,
    player::{allowed, clock},
    seek::Bar,
    volume::{self, Slider},
    Mode, Spotify, View,
};
use crate::{
    api::{Playback, Source},
    cover::{self, Cover},
};
use rexkit_block::{
    widgets::{truncate, width},
    Frame, MouseEvent, MouseKind, Span, Style,
};

pub(super) const TAB_ROW: u16 = 1;
/// Below this width, tabs have shorter names and the bar under a list is one row.
pub(super) const NARROW: u16 = 60;
/// A shorter pane has no bar under its lists.
const BAR_FROM_HEIGHT: u16 = 14;
const CREDIT: &str = "Content from Spotify";
/// Where the title and artist of the wide bar start.
pub(super) const BAR_TEXT: u16 = 3 + cover::TINY + 1;
/// The columns of the title that the volume slider leaves at least.
const BAR_TITLE: u16 = 28;
/// Each tab: its name, its name in a narrow pane, and the player's key that does the same. The
/// player itself has none.
const TABS: [(&str, &str, &str); 5] = [
    (" Now ", " Now ", ""),
    (" Search ", " Find ", "/"),
    (" Library ", " Lib ", "b"),
    (" Queue ", " Queue ", "q"),
    (" History ", " Hist ", "h"),
];

/// Black or white, whichever reads better on `color`. One of them always reads well.
fn readable_on(color: &str) -> &'static str {
    let light = |at: usize| {
        let pair = color.get(at..at + 2).unwrap_or_default();
        let value = f32::from(u8::from_str_radix(pair, 16).unwrap_or_default()) / 255.0;
        if value <= 0.040_45 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    let lightness = 0.0722_f32.mul_add(light(5), 0.2126_f32.mul_add(light(1), 0.7152 * light(3)));
    if lightness > 0.179 {
        "#000000"
    } else {
        "#ffffff"
    }
}

/// A block in the accent color. Both colors are set, so that it reads on any theme.
pub(super) fn accent_fill() -> Style {
    let now = accent();
    Style::plain().fg(readable_on(&now)).bg(now)
}

/// A block that doesn't stand out.
pub(super) fn quiet_fill() -> Style {
    Style::plain().fg("#ffffff").bg("#4a4d55")
}

/// Which of the buttons is at `column`.
pub(super) fn clicked<T: Copy>(row: &[(u16, &str, T)], column: u16) -> Option<T> {
    row.iter()
        .find(|(x, label, _)| {
            (usize::from(*x)..usize::from(*x) + width(label)).contains(&usize::from(column))
        })
        .map(|&(_, _, what)| what)
}

/// Previous, play or pause, and next from column `x`, each with the command that it runs.
pub(super) fn transport(
    x: u16,
    playing: bool,
    compact: bool,
) -> [(u16, &'static str, &'static str); 3] {
    let words = crate::settings::get().labels;
    let (previous, middle, next) = match (compact, playing) {
        (false, true) if words => (" prev ", "pause ", " next "),
        (false, false) if words => (" prev ", " play ", " next "),
        (true, true) if words => ("prev", "stop", "next"),
        (true, false) if words => ("prev", "play", "next"),
        (false, true) => ("  ◂◂  ", "  ▮▮  ", "  ▸▸  "),
        (false, false) => ("  ◂◂  ", "  ▸   ", "  ▸▸  "),
        (true, true) => (" ◂◂ ", " ▮▮ ", " ▸▸ "),
        (true, false) => (" ◂◂ ", " ▸  ", " ▸▸ "),
    };
    let step = if compact { 5 } else { 7 };
    let command = if playing { "pause" } else { "play" };
    [
        (x, previous, "previous"),
        (x + step, middle, command),
        (x + 2 * step, next, "next"),
    ]
}

/// Draws the buttons of `transport` that are allowed.
pub(super) fn draw_transport(
    frame: &mut Frame,
    indent: u16,
    y: u16,
    buttons: [(u16, &str, &str); 3],
    playback: &Playback,
) {
    for (x, label, command) in buttons {
        if allowed(playback, command) {
            let main = command == "play" || command == "pause";
            let style = if main { accent_fill() } else { quiet_fill() };
            frame.print_styled(indent + x, y, label, style);
        }
    }
}

/// A bar of `length` cells, at least one, with its knob where `at` is in `of`.
pub(super) fn bar_spans(at: u64, of: u64, length: u16) -> [Span; 2] {
    let length = usize::from(length);
    let knob = at.min(of) * (length as u64 - 1) / of.max(1);
    let knob = usize::try_from(knob).unwrap_or(0);
    [
        Span::styled("━".repeat(knob) + "●", Style::plain().fg(accent())),
        Span::styled("─".repeat(length - 1 - knob), Style::plain().dim()),
    ]
}

/// The time so far, a bar of `length` cells with a knob, and the whole time.
pub(super) fn progress_spans(progress_ms: u64, duration_ms: u64, length: u16) -> Vec<Span> {
    let dim = Style::plain().dim();
    let end = clock(duration_ms);
    // As wide as the whole time, so that the bar stays where it is.
    let so_far = format!("{:>1$} ", clock(progress_ms), end.len());
    let mut spans = vec![Span::styled(so_far, dim.clone())];
    if length > 0 {
        spans.extend(bar_spans(progress_ms, duration_ms, length));
    }
    spans.push(Span::styled(format!(" {end}"), dim));
    spans
}

/// Prints `text` from `x`, cut off before column `end`.
fn print_to(frame: &mut Frame, (x, y): (u16, u16), end: u16, text: &str, style: Style) {
    let room = usize::from(end.saturating_sub(x));
    frame.print_styled(x, y, truncate(text, room), style);
}

/// Whether the row of the tabs has room to say where all this comes from.
pub(super) fn credits_on_tabs(pane: u16) -> bool {
    let end = tabs(pane).last();
    let end = end.map_or(0, |(x, label, _)| usize::from(x) + width(label));
    usize::from(pane).saturating_sub(width(CREDIT) + 1) > end + 1
}

/// The tabs that fit whole, each with its column and key.
fn tabs(pane: u16) -> impl Iterator<Item = (u16, &'static str, &'static str)> {
    let mut x = 3;
    TABS.iter().map_while(move |&(name, short, key)| {
        let label = if pane < NARROW { short } else { name };
        // Without the space around them, all of them fit in a very narrow pane.
        let label = if pane < 37 { label.trim() } else { label };
        let at = x;
        // No label is near the limits of `u16`.
        x += u16::try_from(width(label)).unwrap_or(0) + 1;
        (x <= pane).then_some((at, label, key))
    })
}

impl Spotify {
    /// The tab that the view came from, by its key.
    fn current_tab(&self) -> &'static str {
        if self.screen.view != View::List {
            return "";
        }
        match self.screen.trail.first() {
            None | Some(Source::Search { .. }) => "/",
            Some(Source::Library) => "b",
            Some(Source::Queue) => "q",
            Some(Source::Recent) => "h",
            Some(_) => "",
        }
    }

    pub(super) fn draw_tabs(&self, frame: &mut Frame) {
        let current = self.current_tab();
        for (x, label, key) in tabs(frame.width) {
            let style = if key == current {
                accent_fill()
            } else {
                Style::plain().dim()
            };
            frame.print_styled(x, TAB_ROW, label, style);
        }
        if credits_on_tabs(frame.width) {
            let x = usize::from(frame.width).saturating_sub(width(CREDIT) + 1);
            let x = u16::try_from(x).unwrap_or(0);
            frame.print_styled(x, TAB_ROW, CREDIT, Style::plain().dim());
        }
    }

    /// Goes where the tab under the click says. `false` if the click was not on the tabs' row.
    pub(super) fn click_tabs(&mut self, event: &MouseEvent) -> bool {
        let edits = self.screen.view == View::List && matches!(self.screen.mode, Mode::Edit(_));
        let has_tabs = self.screen.view != View::Lyrics && !edits;
        if !has_tabs || event.kind != MouseKind::Down || event.y != TAB_ROW {
            return false;
        }
        match clicked(&tabs(self.size.0).collect::<Vec<_>>(), event.x) {
            Some("") if self.screen.view != View::Player => {
                self.screen.trail.clear();
                self.show(View::Player);
            }
            Some("") | None => {}
            Some(key) => self.player_key(key),
        }
        true
    }

    /// How many rows the bar takes under a list, with the empty one above it.
    pub(super) const fn bar_rows(&self, (pane, height): (u16, u16)) -> u16 {
        if self.report.playback.is_none() || height < BAR_FROM_HEIGHT {
            0
        } else if pane < NARROW {
            2
        } else {
            3
        }
    }

    /// The address of the small cover in the bar, where it has room for one.
    pub(super) fn bar_thumb(&self) -> Option<&str> {
        let wide = self.size.0 >= NARROW && self.bar_rows(self.size) > 0;
        let playback = self.report.playback.as_ref().filter(|_| wide)?;
        Some(playback.thumb.as_str()).filter(|url| !url.is_empty())
    }

    /// The buttons of the bar. They are on its first row.
    fn bar_buttons(&self, pane: u16) -> [(u16, &'static str, &'static str); 3] {
        transport(pane.saturating_sub(15), self.playing(), true)
    }

    /// The volume slider of the bar, left of its buttons, where the title keeps room enough.
    pub(super) fn bar_slider(&self, (pane, height): (u16, u16)) -> Option<Slider> {
        let rows = self.bar_rows((pane, height));
        let volume = self.report.playback.as_ref()?.volume?;
        if rows == 0 || pane < NARROW {
            return None;
        }
        let end = self.bar_buttons(pane)[0].0 - 2;
        let cells = volume::cells(end.saturating_sub(BAR_TEXT + BAR_TITLE));
        let mut slider = Slider {
            x: 0,
            y: height - rows,
            cells,
            volume,
        };
        slider.x = end.checked_sub(slider.width())?;
        (cells > 0).then_some(slider)
    }

    /// Where the progress bar under a list is, which only the wide one has.
    pub(super) fn now_bar_progress(&self, (pane, height): (u16, u16)) -> Option<Bar> {
        let rows = self.bar_rows((pane, height));
        let playback = self.report.playback.as_ref()?;
        if rows == 0 || pane < NARROW {
            return None;
        }
        let time = u16::try_from(width(&clock(playback.duration_ms))).unwrap_or(0);
        let cells = (pane / 4).min(30);
        // Two times, a space beside each, and one at the edge.
        Some(Bar {
            x: pane.saturating_sub(2 * time + cells + 3) + time + 1,
            y: height - rows + 1,
            cells,
        })
    }

    /// Draws what is playing, above the last line of a list.
    pub(super) fn draw_now_bar(&self, frame: &mut Frame) {
        let rows = self.bar_rows((frame.width, frame.height));
        let Some(playback) = self.report.playback.as_ref().filter(|_| rows > 0) else {
            return;
        };
        let dim = Style::plain().dim();
        let bold = Style::plain().bold();
        let y = frame.height - rows;
        let buttons = self.bar_buttons(frame.width);
        let start = buttons[0].0;
        draw_transport(frame, 0, y, buttons, playback);
        let progress = self.shown_progress();
        if frame.width < NARROW {
            let mut end = start - 1;
            if frame.width >= super::columns::NARROW {
                let time = clock(progress);
                end = end.saturating_sub(u16::try_from(width(&time)).unwrap_or(0));
                print_to(frame, (end, y), start, &time, dim);
                end -= 1;
            }
            let text = format!("{} · {}", playback.title, playback.artist);
            print_to(frame, (3, y), end, &text, bold);
            return;
        }
        let text_from = BAR_TEXT;
        let slider = self.bar_slider((frame.width, frame.height));
        let slider = slider.filter(|_| self.screen.view == View::List);
        let title_end = slider.map_or(start - 2, |slider| slider.x - 2);
        print_to(frame, (text_from, y), title_end, &playback.title, bold);
        if let Some(slider) = slider {
            slider.draw(frame);
        }
        if let Some(bar) = self.now_bar_progress((frame.width, frame.height)) {
            // The time so far goes before the bar.
            let time = width(&clock(playback.duration_ms));
            let from = bar.x.saturating_sub(u16::try_from(time).unwrap_or(0) + 1);
            let end = from.saturating_sub(2);
            print_to(frame, (text_from, bar.y), end, &playback.artist, dim);
            let spans = progress_spans(progress, playback.duration_ms, bar.cells);
            frame.print(from, bar.y, spans);
        }
        let thumb = &playback.thumb;
        let drawn = !thumb.is_empty()
            && self
                .thumbs()
                .draw(frame, 3, y, thumb, self.marks_pictures());
        // Until then, the big cover made small.
        if !drawn && !playback.image.is_empty() {
            let cover = Cover::load();
            if cover.url == playback.image {
                cover.draw_tiny(frame, 3, y);
            }
        }
    }

    /// Takes a click on the bar and the empty row above it. `false` if it was elsewhere.
    pub(super) fn click_now_bar(&mut self, event: &MouseEvent) -> bool {
        let rows = self.bar_rows(self.size);
        let last = self.size.1.saturating_sub(1);
        let top = last.saturating_sub(rows);
        if event.kind != MouseKind::Down || !(top..last).contains(&event.y) {
            return false;
        }
        if event.y == self.size.1 - rows {
            if let Some(command) = clicked(&self.bar_buttons(self.size.0), event.x) {
                self.command(command);
                return true;
            }
        }
        self.click_bar_names(event.x, event.y);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::ACCENT;
    use crate::{
        api::Found, soloist::Player, state::Listing, state::Report, testing,
        thumbs::tests as thumbs,
    };
    use rexkit_block::{DrawOp, RexBlock};

    const SIZES: [u16; 5] = [100, 80, 60, 44, 30];

    fn song() -> Playback {
        Playback {
            title: "A Fairly Long Song Title (Remastered)".to_owned(),
            artist: "Artist, Another Artist".to_owned(),
            album: "An Album With A Long Name".to_owned(),
            year: Some(1997),
            playing: true,
            progress_ms: 61_000,
            duration_ms: 215_000,
            device: "Speaker".to_owned(),
            uri: "spotify:track:1".to_owned(),
            image: "url".to_owned(),
            volume: Some(60),
            shuffle: true,
            repeat: "track".to_owned(),
            ..Playback::default()
        }
    }

    /// A pane that shows this song, without the time moving on, and its cover.
    fn playing() -> Spotify {
        let mut pane = testing::pane();
        Report {
            playback: Some(song()),
            fetched_at_ms: u64::MAX,
            ..Report::default()
        }
        .save();
        let cover = serde_json::json!({ "url": "url", "pixels": "A".repeat(32 * 32 * 4) });
        assert!(crate::store::write(&crate::store::path("cover.json"), &cover).is_ok());
        pane.report = Report::load();
        pane.screen.player = Some(Player::App);
        pane
    }

    /// A list opened with `key`, with rows of which the second is playing.
    fn listed(key: &str) -> Spotify {
        let mut pane = playing();
        pane.on_key(testing::key(key));
        Listing::update(|listing| {
            listing.loading = false;
            listing.rows = (0..40)
                .map(|i| Found {
                    kind: "song".to_owned(),
                    name: format!("Track {i}"),
                    uri: format!("spotify:track:{i}"),
                    ..Found::default()
                })
                .collect();
        });
        pane
    }

    fn frame(pane: &Spotify, columns: u16, height: u16) -> Frame {
        let mut frame = Frame::new(columns, height);
        pane.render(&mut frame);
        frame
    }

    fn text(op: &DrawOp) -> String {
        op.spans.iter().map(|span| span.text.as_str()).collect()
    }

    /// The pane as a terminal shows it.
    fn dump(frame: &Frame) -> String {
        let mut cells = vec![vec![' '; usize::from(frame.width)]; usize::from(frame.height)];
        for op in &frame.ops {
            let row = &mut cells[usize::from(op.y - 1)];
            for (cell, c) in row
                .iter_mut()
                .skip(usize::from(op.x - 1))
                .zip(text(op).chars())
            {
                *cell = c;
            }
        }
        let rows: Vec<String> = cells.iter().map(|row| row.iter().collect()).collect();
        rows.join("\n")
    }

    /// Nothing is drawn over something else, or past the edge.
    fn assert_fits(frame: &Frame) {
        let mut taken = std::collections::BTreeSet::new();
        for op in &frame.ops {
            let cells = u16::try_from(width(&text(op))).unwrap_or(u16::MAX);
            let end = op.x.saturating_add(cells);
            let size = format!("{}x{}\n{}", frame.width, frame.height, dump(frame));
            assert!(end <= frame.width + 1, "{:?} at {size}", text(op));
            for x in op.x..end {
                assert!(taken.insert((x, op.y)), "{:?} at {size}", text(op));
            }
        }
    }

    #[test]
    fn nothing_overlaps_or_is_cut_at_any_size() {
        for key in ["w", "b"] {
            let mut pane = if key == "w" { playing() } else { listed(key) };
            for columns in SIZES {
                for height in [30, 22, 21, 20, 19, 15, 14, 13, 10] {
                    pane.on_resize(columns, height);
                    assert_fits(&frame(&pane, columns, height));
                    // Every button is drawn whole.
                    let drawn = frame(&pane, columns, height);
                    for op in &drawn.ops {
                        let label = text(op);
                        assert!(!label.contains('◂') || label.ends_with(' '), "{label}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_message_or_silence_covers_nothing_either() {
        let long = "Copy failed: https://open.spotify.com/track/4uLU6hMCjmi75M1A2tKUQC";
        for (mut pane, note) in [
            (playing(), Some("Oops.")),
            (playing(), Some(long)),
            (testing::pane(), None),
        ] {
            pane.report.note = note.map(str::to_owned);
            pane.on_key(testing::key("z"));
            pane.report.note = note.map(str::to_owned);
            for columns in SIZES {
                for height in 6..=30 {
                    assert_fits(&frame(&pane, columns, height));
                }
            }
        }
    }

    #[test]
    fn prints_the_screens() {
        let player = dump(&frame(&playing(), 100, 30));
        let mut pane = listed("b");
        pane.on_resize(100, 30);
        let list = dump(&frame(&pane, 100, 30));
        println!("{player}\n{}\n{list}", "-".repeat(100));
        for says in [
            "Content from Spotify",
            "An Album With A Long Name · 1997",
            "repeat one",
        ] {
            assert!(player.contains(says), "{says}");
        }
        assert!(list.contains("▸ ░░░░ Track 1") && list.contains("1:01 "));
    }

    #[test]
    fn the_tab_that_the_list_came_from_is_filled() {
        let current = |pane: &Spotify| {
            let drawn = frame(pane, 80, 24);
            let filled = drawn.ops.iter().filter(|op| op.y == TAB_ROW).find(|op| {
                let style = op.spans[0].style.as_ref();
                style.and_then(|style| style.bg.as_deref()) == Some(ACCENT)
            });
            filled.map(text).unwrap_or_default()
        };
        for (key, tab) in [
            ("w", " Now "),
            ("d", " Now "),
            ("/", " Search "),
            ("b", " Library "),
            ("q", " Queue "),
        ] {
            let mut pane = playing();
            pane.on_key(testing::key(key));
            assert_eq!(current(&pane), tab, "{key}");
        }
        // An album keeps the tab it was opened from.
        let mut pane = listed("b");
        pane.open(Source::Album {
            uri: "spotify:album:1".to_owned(),
            name: "A".to_owned(),
        });
        assert_eq!(current(&pane), " Library ");
    }

    #[test]
    fn clicked_tabs_do_what_their_keys_do() {
        for columns in SIZES {
            let mut pane = playing();
            pane.on_resize(columns, 24);
            for (x, label, key) in tabs(columns) {
                for column in [x, x + u16::try_from(width(label)).unwrap_or(0) - 1] {
                    pane.on_mouse(testing::mouse(MouseKind::Down, column, TAB_ROW));
                    assert_eq!(pane.current_tab(), key, "{columns} {label}");
                }
            }
            assert_eq!(tabs(columns).count(), 5);
            pane.on_mouse(testing::mouse(MouseKind::Down, 3, TAB_ROW));
            assert_eq!(pane.screen.view, View::Player);
        }
        assert_eq!(tabs(20).count(), 3);
        // Not on the lyrics or the form, which have none.
        let mut pane = playing();
        pane.on_key(testing::key("l"));
        assert!(!pane.click_tabs(&testing::mouse(MouseKind::Down, 10, TAB_ROW)));
    }

    #[test]
    fn the_bar_shows_under_a_list_when_there_is_room_and_music() {
        let pane = listed("b");
        assert_eq!(pane.bar_rows((100, 30)), 3);
        assert_eq!(pane.bar_rows((59, 30)), 2);
        assert_eq!(pane.bar_rows((100, 13)), 0);
        for (columns, time) in [(100, true), (59, true), (44, true), (30, false)] {
            let text = dump(&frame(&pane, columns, 24));
            assert!(text.contains("A Fairly"), "{text}");
            assert_eq!(text.contains("1:01"), time, "{text}");
        }
        // The tiny cover only has room in the wide bar, and is never a real picture.
        assert!(dump(&frame(&pane, 80, 24)).contains("▀▀▀▀"));
        assert!(!dump(&frame(&pane, 50, 24)).contains('▀'));
        assert!(!dump(&frame(&pane, 80, 13)).contains("A Fairly"));
        Report::default().save();
        assert_eq!(Spotify::load().bar_rows((100, 30)), 0);
    }

    #[test]
    fn the_list_pages_above_the_bar() {
        let mut pane = listed("b");
        pane.on_resize(80, 24);
        // Lines 5 to 19 have songs of two lines, then an empty row, the bar, and the link.
        assert_eq!(pane.page(), 7);
        let text = dump(&frame(&pane, 80, 24));
        assert!(
            text.contains("Track 6") && !text.contains("Track 7"),
            "{text}"
        );
        pane.on_key(testing::key("Pagedown"));
        assert_eq!(pane.screen.list.selected, 7);
        // A click on the empty row or the bar chooses no song.
        let before = testing::started().len();
        for y in 20..23 {
            pane.on_mouse(testing::mouse(MouseKind::Down, 1, y));
        }
        assert_eq!(testing::started().len(), before);
    }

    /// The same list, with a small cover for each row and for what plays, the first ones kept.
    fn covered(kept: usize) -> Spotify {
        let mut pane = listed("b");
        Listing::update(|listing| {
            for (number, row) in listing.rows.iter_mut().enumerate() {
                row.image = thumbs::url(number);
                row.by = "Some Band".to_owned();
                row.album = "Some Album".to_owned();
                row.year = Some(1999);
                row.duration_ms = 200_000;
            }
        });
        Report::update(|report| {
            if let Some(playback) = &mut report.playback {
                playback.thumb = thumbs::url(1);
            }
        });
        pane.report = Report::load();
        for number in 0..kept {
            thumbs::kept(&thumbs::url(number), true);
        }
        pane
    }

    fn asked() -> Vec<Vec<String>> {
        let started = testing::started().into_iter();
        started.filter(|words| words[0] == "thumbs").collect()
    }

    #[test]
    fn asks_only_for_the_covers_on_screen_and_only_once() {
        let mut pane = covered(2);
        for _ in 0..3 {
            pane.on_resize(100, 30);
        }
        // Ten rows and the bar, of which the first two and the bar's are kept.
        let wanted: Vec<String> = (2..10).map(thumbs::url).collect();
        assert_eq!(asked().len(), 1);
        assert_eq!(asked()[0][1..], wanted);
        // Scrolling asks for the new rows only.
        pane.on_key(testing::key("Pagedown"));
        pane.on_key(testing::key("Down"));
        pane.on_resize(100, 30);
        assert_eq!(asked()[1][1..], [thumbs::url(10), thumbs::url(11)]);
        // Another list asks again for what failed.
        Listing::update(|listing| listing.generation += 1);
        pane.on_resize(100, 30);
        assert_eq!(asked().len(), 3);
        // A narrow pane shows none, and help covers them.
        pane.on_resize(50, 30);
        pane.on_key(testing::key("?"));
        pane.on_resize(100, 30);
        assert_eq!(asked().len(), 3);
    }

    #[test]
    fn a_short_wide_pane_only_wants_the_cover_of_the_bar() {
        let mut pane = covered(0);
        pane.on_resize(80, 16);
        assert_eq!(pane.page(), 7);
        assert_eq!(asked()[0][1..], [thumbs::url(1)]);
    }

    #[test]
    fn asks_for_the_covers_of_up_next() {
        let mut pane = playing();
        let rows = (0..5)
            .map(|number| Found {
                kind: "song".to_owned(),
                image: thumbs::url(number),
                ..Found::default()
            })
            .collect();
        let after = "spotify:track:1".to_owned();
        crate::state::UpNext {
            after,
            rows,
            ..Default::default()
        }
        .save();
        pane.on_resize(100, 30);
        pane.on_resize(100, 30);
        assert_eq!(asked().len(), 1);
        // The song that plays is listed first, and has no cover here.
        assert_eq!(asked()[0].len(), 3);
        // One line each in a narrow pane.
        pane.on_resize(50, 30);
        assert_eq!(asked().len(), 1);
    }

    #[test]
    fn prints_a_list_with_covers() {
        let mut pane = covered(10);
        pane.shows_pictures = true;
        pane.on_resize(100, 30);
        let drawn = frame(&pane, 100, 30);
        let marks = drawn
            .ops
            .iter()
            .filter(|op| text(op).starts_with(crate::thumbs::MARKER));
        // Ten rows and the bar.
        assert_eq!(marks.count(), 11);
        // Without pictures there are only the characters, and no mark shows.
        pane.shows_pictures = false;
        let drawn = frame(&pane, 100, 30);
        assert!(!drawn.ops.iter().any(|op| text(op).starts_with('\u{1}')));
        assert_fits(&drawn);
        let dumped = dump(&drawn);
        println!("{dumped}");
        assert!(dumped.contains("▀▀▀▀ Track 0"), "{dumped}");
        assert!(dumped.contains("Some Band · Some Album · 1999"), "{dumped}");
        assert!(!dumped.contains('░'), "{dumped}");
    }

    #[test]
    fn a_click_on_either_line_chooses_the_row() {
        for (y, chosen) in [(5, 0), (6, 0), (7, 1), (8, 1), (23, 9), (24, 9)] {
            let mut pane = covered(0);
            pane.on_resize(100, 30);
            pane.on_mouse(testing::mouse(MouseKind::Down, 4, y));
            // A click plays the row.
            let played = testing::started().pop().unwrap_or_default();
            let uri = format!("spotify:track:{chosen}");
            assert_eq!(played.get(..2), Some(&["start".to_owned(), uri][..]), "{y}");
        }
        // The empty row above the bar is no song.
        let mut pane = covered(0);
        pane.on_resize(100, 31);
        let before = testing::started().len();
        pane.on_mouse(testing::mouse(MouseKind::Down, 4, 27));
        assert_eq!(testing::started().len(), before);
    }

    #[test]
    fn rows_of_two_lines_fit_and_select_both_lines() {
        let mut pane = covered(3);
        pane.shows_pictures = true;
        for columns in [100, 80, 60] {
            for height in 16..=34 {
                pane.on_resize(columns, height);
                let mut drawn = frame(&pane, columns, height);
                drawn.ops.retain(|op| !text(op).starts_with('\u{1}'));
                assert_fits(&drawn);
            }
        }
        pane.on_resize(100, 30);
        let filled: Vec<u16> = frame(&pane, 100, 30)
            .ops
            .iter()
            .filter(|op| op.x == 8 && op.y >= 5)
            .filter(|op| {
                let style = op.spans[0].style.as_ref();
                style.and_then(|style| style.bg.as_deref()) == Some(ACCENT)
            })
            .map(|op| op.y)
            .collect();
        assert_eq!(filled, [5, 6]);
    }

    #[test]
    fn the_buttons_of_the_bar_can_be_clicked() {
        for (columns, row) in [(100, 21), (44, 22)] {
            let mut pane = listed("b");
            pane.on_resize(columns, 24);
            let before = testing::started().len();
            for (x, _, _) in pane.bar_buttons(columns) {
                pane.on_mouse(testing::mouse(MouseKind::Down, x + 1, row));
            }
            let started = testing::started()[before..].to_vec();
            assert!(
                started.iter().any(|words| words == &["next"]),
                "{started:?}"
            );
            assert!(started.iter().any(|words| words == &["previous"]));
            assert!(!pane.playing());
            assert_eq!(pane.screen.view, View::List);
        }
    }
}
