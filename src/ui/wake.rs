//! What the frame tells the block's Lua, so that it starts this program only when there is something
//! new: when to wake it, and which progress bar it can move by itself.
//!
//! Both are marked with lines that start with `\u{1}`, which the Lua never prints.

use std::cell::Cell;

use super::{due_at, Mode, Spotify};
use crate::store::{self, now_ms};
use rexkit_block::{DrawOp, Frame, Span};

/// The longest without a run. It covers what only time changes, such as the minutes of a timer.
const LONGEST_MS: u64 = 10_000;
/// The same in low power mode while nothing plays or counts down: what only time changes, such as
/// how long ago a song was added, may then show this much later.
const RESTING_MS: u64 = 60_000;
/// How soon to run again while something is under way.
const SOON_MS: u64 = 1000;
/// The most coming lines of the lyrics that one frame holds.
const MOST_LATER: usize = 8;
/// Starts the line before what the Lua puts into the frame later.
pub(crate) const LATER: &str = "\u{1}later ";

/// Starts the line that says how far the panel is scrolled, and the line before each other way
/// that it can be.
pub(crate) const PANEL: &str = "\u{1}panel ";
pub(crate) const SCROLL: &str = "\u{1}scroll ";
/// The steps each way that one frame holds.
const AROUND: u16 = 5;

thread_local! {
    /// Set while the panel is drawn scrolled somewhere else.
    static PANEL_AT: Cell<Option<u16>> = const { Cell::new(None) };
    /// Set while a frame for Rex is drawn: whether its progress bars move.
    static MOVING: Cell<Option<bool>> = const { Cell::new(None) };
    /// Whether the frame has something that moves and only this program can draw, such as dots.
    static ANIMATED: Cell<bool> = const { Cell::new(false) };
    /// Set while a coming frame is worked out: where the song is then, for the lyrics.
    static LYRICS_AT: Cell<Option<u64>> = const { Cell::new(None) };
}

/// Where the panel is to be drawn, if not where it is.
pub(super) fn panel_at() -> Option<u16> {
    PANEL_AT.get()
}

/// Notes that the frame has to be drawn again soon.
pub(super) fn animated() {
    ANIMATED.set(true);
}

/// The line that lets the Lua move a progress bar with a knob, of `length` cells. It goes right
/// before the spans of the bar. `None` for a frame that is not for Rex.
pub(super) fn bar_marker(
    progress_ms: u64,
    duration_ms: u64,
    length: u16,
    remaining: bool,
) -> Option<Span> {
    let moving = u8::from(MOVING.get()?);
    let plain = u8::from(crate::settings::get().plain);
    Some(Span::raw(format!(
        "\u{1}bar {progress_ms} {duration_ms} {length} {} {moving} {plain}",
        u8::from(remaining)
    )))
}

impl Spotify {
    /// Before a frame for Rex is drawn.
    pub(super) fn begin_frame(&self) {
        ANIMATED.set(false);
        MOVING.set(Some(self.playing() && self.scrubbed().is_none()));
    }

    /// Where the song is, as far as the lyrics go.
    pub(super) fn lyrics_ms(&self) -> u64 {
        let now = || self.report.progress_ms(now_ms());
        LYRICS_AT.get().unwrap_or_else(now)
    }

    /// What changes in `frame` at each coming line of the lyrics within `wait`, so that the Lua
    /// shows it without another run of this program. Returns the lines that say so, and how long
    /// until a line that they leave out.
    fn later(&self, frame: &Frame, wait: u64) -> (Vec<DrawOp>, u64) {
        let shown = self.screen.lyrics_open || self.words_beside();
        if !shown || !self.playing() || self.scrubbed().is_some() {
            return (Vec::new(), wait);
        }
        let progress = self.report.progress_ms(now_ms());
        let lyrics = self.lyrics();
        let mut times: Vec<u64> = lyrics
            .lines
            .iter()
            .filter_map(|(at, _)| *at)
            .filter(|&at| at > progress && at - progress < wait)
            .collect();
        times.sort_unstable();
        times.dedup();
        let mut lines = Vec::new();
        for &at in times.iter().take(MOST_LATER) {
            LYRICS_AT.set(Some(at));
            let mut then = Frame::new(frame.width, frame.height);
            self.draw(&mut then);
            super::look::adapt(&mut then);
            let (from, drop, put) = changed(&frame.ops, &then.ops);
            let marker = format!("{LATER}{} {from} {drop} {}", at - progress, put.len());
            lines.push(DrawOp {
                x: 1,
                y: 1,
                spans: vec![Span::raw(marker)],
            });
            lines.extend_from_slice(put);
        }
        LYRICS_AT.set(None);
        let left_out = times.get(MOST_LATER).map_or(wait, |at| at - progress);
        (lines, left_out)
    }

    /// What changes in `frame` with the panel scrolled to each step around where it is, so that
    /// the Lua follows the wheel without a run of this program for each turn.
    fn scrolls(&self, frame: &Frame) -> Vec<DrawOp> {
        let Some((by, most)) = self.wheeled_panel() else {
            return Vec::new();
        };
        let line = |text: String| DrawOp {
            x: 1,
            y: 1,
            spans: vec![Span::raw(text)],
        };
        let size = (frame.width, frame.height);
        let left = frame.width.saturating_sub(self.areas_for(size).panel) + 1;
        let step = super::panel::STEP;
        let mut lines = vec![line(format!("{PANEL}{by} {most} {left} {step}"))];
        let from = (by / step).saturating_sub(AROUND);
        let mut offsets: Vec<u16> = (from..=by / step + AROUND)
            .map(|nth| (nth * step).min(most))
            .filter(|&offset| offset != by)
            .collect();
        offsets.dedup();
        for offset in offsets {
            PANEL_AT.set(Some(offset));
            let mut then = Frame::new(frame.width, frame.height);
            self.draw(&mut then);
            super::look::adapt(&mut then);
            let (from, drop, put) = changed(&frame.ops, &then.ops);
            lines.push(line(format!(
                "{SCROLL}{offset} {from} {drop} {}",
                put.len()
            )));
            lines.extend_from_slice(put);
        }
        PANEL_AT.set(None);
        lines
    }

    /// After it, says when to wake.
    pub(super) fn end_frame(&self, frame: &mut Frame) {
        let (later, wait) = self.later(frame, self.wake_ms());
        let scrolls = self.scrolls(frame);
        MOVING.set(None);
        let path = store::path(store::CHANGED);
        let marker = format!("\u{1}wake {wait} {}", path.display());
        frame.print(1, 1, vec![Span::raw(marker)]);
        // Where there are panels, only the view's fades.
        let areas = self.areas_for((frame.width, frame.height));
        let panels = super::surface::canvas(&crate::settings::get()).is_some();
        let over = if panels {
            let bottom = areas.view.1 + areas.top - 1;
            (
                areas.side + 1,
                areas.side + areas.view.0,
                areas.top + 1,
                bottom,
            )
        } else {
            (1, frame.width, 1, frame.height)
        };
        if let Some(fade) = super::tint::fade_marker(over) {
            frame.print(1, 1, vec![Span::raw(fade)]);
        }
        // Last, so that the lines they replace keep their places.
        frame.ops.extend(later);
        frame.ops.extend(scrolls);
    }

    /// How long this frame stays right, unless a background process changes a file.
    fn wake_ms(&self) -> u64 {
        let screen = &self.screen;
        let typing = matches!(screen.mode, Mode::Search) && screen.typed_ms != 0;
        // Right when the typing has rested, and not before Spotify may be asked again.
        if typing && super::table::on() {
            let due = screen.typed_ms + super::find::rest_ms();
            let due = due.max(self.report.wait_until_ms);
            return due.saturating_sub(now_ms()).clamp(100, LONGEST_MS);
        }
        if ANIMATED.get() || typing || screen.aim.is_some() || screen.follow {
            return SOON_MS;
        }
        if !self.logged_in {
            return LONGEST_MS;
        }
        let now = now_ms();
        let asked = store::load("polled.json").unwrap_or(0);
        let resting = crate::settings::get().low_power
            && !self.report.playback.as_ref().is_some_and(|one| one.playing)
            && crate::sleep::minutes_left(now).is_none();
        due_at(&self.report, asked)
            .saturating_sub(now)
            .min(if resting { RESTING_MS } else { LONGEST_MS })
    }
}

/// Where `then` differs from `now`: after how many lines, how many to drop, and what to put there.
/// A progress bar's marker is never a difference, as the Lua moves the bar itself.
fn changed<'a>(now: &[DrawOp], then: &'a [DrawOp]) -> (usize, usize, &'a [DrawOp]) {
    let bar = |span: &Span| span.text.starts_with("\u{1}bar ");
    let same = |(one, other): &(&DrawOp, &DrawOp)| {
        (one.x, one.y, one.spans.len()) == (other.x, other.y, other.spans.len())
            && (one.spans.iter().zip(&other.spans)).all(|(a, b)| a == b || bar(a) && bar(b))
    };
    let from = now.iter().zip(then).take_while(same).count();
    let ends = now[from..].iter().rev().zip(then[from..].iter().rev());
    let after = ends.take_while(same).count();
    (
        from,
        now.len() - from - after,
        &then[from..then.len() - after],
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn low_power_rests_longer_while_nothing_plays() {
        let mut pane = pane();
        pane.logged_in = true;
        if let Some(playback) = &mut pane.report.playback {
            playback.playing = false;
        }
        pane.report.fetched_at_ms = now_ms();
        assert!(store::save("polled.json", &(now_ms() + RESTING_MS)).is_ok());
        assert_eq!(pane.wake_ms(), LONGEST_MS);
        assert!(crate::settings::update(|settings| settings.low_power = true).is_ok());
        assert!(pane.wake_ms() > LONGEST_MS);
    }

    use super::*;
    use crate::{api::Playback, lyrics::Lyrics, state::Report, testing};
    use rexkit_block::RexBlock;

    fn pane() -> Spotify {
        let mut pane = testing::pane();
        Report {
            playback: Some(Playback {
                uri: "spotify:track:1".to_owned(),
                duration_ms: 200_000,
                playing: true,
                ..Playback::default()
            }),
            fetched_at_ms: now_ms(),
            ..Report::default()
        }
        .save();
        pane.report = Report::load();
        pane
    }

    #[test]
    fn a_frame_for_rex_says_when_to_wake_and_marks_its_bar() {
        let pane = pane();
        assert!(bar_marker(1, 2, 3, false).is_none());
        pane.begin_frame();
        let marker = bar_marker(1, 2, 3, true).map(|span| span.text);
        assert_eq!(marker.as_deref(), Some("\u{1}bar 1 2 3 1 1 0"));
        let mut frame = Frame::new(80, 24);
        pane.end_frame(&mut frame);
        let said = &frame.ops[0].spans[0].text;
        assert!(said.starts_with("\u{1}wake "), "{said}");
        assert!(said.ends_with(store::CHANGED), "{said}");
    }

    #[test]
    fn a_frame_holds_what_the_coming_lines_change() {
        let mut pane = pane();
        assert!(store::save("polled.json", &now_ms()).is_ok());
        assert!(crate::settings::update(|set| set.lyrics = true).is_ok());
        let lyrics = Lyrics {
            uri: "spotify:track:1".to_owned(),
            lines: vec![
                (Some(0), "first".to_owned()),
                (Some(2000), "second".to_owned()),
            ],
            problem: None,
        };
        assert!(store::save("lyrics.json", &lyrics).is_ok());
        pane.screen.lyrics_open = true;
        pane.on_resize(80, 24);
        let drawn = |at: Option<u64>| {
            LYRICS_AT.set(at);
            let mut frame = Frame::new(80, 24);
            pane.draw(&mut frame);
            super::super::look::adapt(&mut frame);
            LYRICS_AT.set(None);
            frame.ops
        };
        ANIMATED.set(false);
        pane.begin_frame();
        let mut frame = Frame::new(80, 24);
        pane.render(&mut frame);
        pane.end_frame(&mut frame);
        let text = |op: &DrawOp| op.spans.first().map(|span| span.text.clone());
        let at = frame
            .ops
            .iter()
            .position(|op| text(op).is_some_and(|text| text.starts_with(LATER)));
        let at = at.unwrap_or(frame.ops.len());
        let marker = frame.ops.get(at).and_then(text).unwrap_or_default();
        let numbers: Vec<usize> = marker
            .split_whitespace()
            .filter_map(|word| word.parse().ok())
            .collect();
        let [delay, from, drop, count] = numbers[..] else {
            panic!("{marker}");
        };
        assert!(delay <= 2000 && count > 0, "{marker}");
        let mut later = drawn(Some(0));
        later.splice(from..from + drop, frame.ops[at + 1..=at + count].to_vec());
        let then = drawn(Some(2000));
        assert_eq!(changed(&later, &then).2, [] as [DrawOp; 0]);
        // The line is not a reason to wake any more.
        assert!(pane.wake_ms() > 2000);
    }

    #[test]
    fn wakes_soon_only_when_something_is_under_way() {
        let mut pane = pane();
        assert!(store::save("polled.json", &now_ms()).is_ok());
        ANIMATED.set(false);
        assert!(pane.wake_ms() > SOON_MS && pane.wake_ms() <= LONGEST_MS);
        // The next line of the words comes before that.
        let lyrics = Lyrics {
            uri: "spotify:track:1".to_owned(),
            lines: vec![(Some(2000), "a".to_owned())],
            problem: None,
        };
        assert!(store::save("lyrics.json", &lyrics).is_ok());
        pane.screen.lyrics_open = true;
        animated();
        assert_eq!(pane.wake_ms(), SOON_MS);
        ANIMATED.set(false);
        pane.logged_in = false;
        assert_eq!(pane.wake_ms(), LONGEST_MS);
    }
}
