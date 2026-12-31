//! What the frame tells the block's Lua, so that it starts this program only when there is something
//! new: when to wake it, and which progress bar it can move by itself.
//!
//! Both are marked with lines that start with `\u{1}`, which the Lua never prints.

use std::cell::Cell;

use super::{due_at, Mode, Spotify};
use crate::store::{self, now_ms};
use rexkit_block::{Frame, Span};

/// The longest without a run. It covers what only time changes, such as the minutes of a timer.
const LONGEST_MS: u64 = 10_000;
/// How soon to run again while something is under way.
const SOON_MS: u64 = 1000;

thread_local! {
    /// Set while a frame for Rex is drawn: whether its progress bars move.
    static MOVING: Cell<Option<bool>> = const { Cell::new(None) };
    /// Whether the frame has something that moves and only this program can draw, such as dots.
    static ANIMATED: Cell<bool> = const { Cell::new(false) };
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

    /// After it, says when to wake.
    pub(super) fn end_frame(&self, frame: &mut Frame) {
        MOVING.set(None);
        let path = store::path(store::CHANGED);
        let marker = format!("\u{1}wake {} {}", self.wake_ms(), path.display());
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
        let mut wait = due_at(&self.report, asked).saturating_sub(now);
        if (screen.lyrics_open || self.words_beside()) && self.playing() {
            let progress = self.report.progress_ms(now);
            let lyrics = self.lyrics();
            let next = lyrics.lines.iter().filter_map(|(at, _)| *at);
            if let Some(at) = next.filter(|&at| at > progress).min() {
                wait = wait.min(at - progress);
            }
        }
        wait.min(LONGEST_MS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{api::Playback, lyrics::Lyrics, state::Report, testing};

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
        assert!(pane.wake_ms() <= 2000);
        animated();
        assert_eq!(pane.wake_ms(), SOON_MS);
        ANIMATED.set(false);
        pane.logged_in = false;
        assert_eq!(pane.wake_ms(), LONGEST_MS);
    }
}
