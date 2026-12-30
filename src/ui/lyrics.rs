//! The words of the song that is playing.

use super::{line, Spotify, View, ACCENT};
use crate::{
    lyrics::{self, Lyrics},
    store::{self, now_ms},
};
use rexkit_block::{Frame, Style};

/// The first row of the words.
const WORDS_ROW: u16 = 4;
/// Time before looking up the same song again.
const RETRY_MS: u64 = 30_000;

impl Spotify {
    /// Looks up the words of the song that is playing, if they aren't here yet.
    pub(super) fn want_lyrics(&mut self) {
        let Some(song) = &self.report.playback else {
            return;
        };
        if !lyrics::enabled() || Lyrics::load().uri == song.uri {
            return;
        }
        let stamp = store::path("lyrics-asked.json");
        let now = now_ms();
        let asked: Option<(String, u64)> = store::read(&stamp);
        if asked.is_some_and(|(uri, at)| uri == song.uri && now < at + RETRY_MS) {
            return;
        }
        if store::write(&stamp, &(song.uri.clone(), now)).is_ok() {
            self.start(&["lyrics-fetch"]);
        }
    }

    pub(super) fn draw_lyrics(&self, frame: &mut Frame) {
        let dim = Style::plain().dim();
        if !lyrics::enabled() {
            line(frame, 3, 1, "Lyrics are off.", Style::plain().bold());
            line(
                frame,
                3,
                3,
                "They come from lrclib.net, which then learns what you play.",
                dim.clone(),
            );
            line(
                frame,
                3,
                4,
                "Spotify's Developer Policy doesn't allow them: it may",
                dim.clone(),
            );
            line(
                frame,
                3,
                5,
                "end your app's access. To turn them on anyway:",
                dim.clone(),
            );
            line(
                frame,
                3,
                6,
                "rexkit-jukebox lyrics on",
                Style::plain().fg(ACCENT),
            );
            line(frame, 3, 8, "esc goes back", dim);
            return;
        }
        let Some(song) = &self.report.playback else {
            line(frame, 3, 1, "Nothing is playing.", dim);
            return;
        };
        line(
            frame,
            3,
            1,
            &format!("{} · {}", song.title, song.artist),
            Style::plain().bold(),
        );
        line(
            frame,
            3,
            2,
            "lyrics from lrclib.net · esc goes back",
            dim.clone(),
        );
        let lyrics = Lyrics::load();
        if lyrics.uri != song.uri {
            line(frame, 3, WORDS_ROW, "looking…", dim);
            return;
        }
        if lyrics.lines.is_empty() {
            let why = lyrics.problem.as_deref().unwrap_or("No lyrics found.");
            line(frame, 3, WORDS_ROW, why, dim);
            return;
        }

        let rows = usize::from(frame.height.saturating_sub(WORDS_ROW - 1)).max(1);
        let current = lyrics.current(self.report.progress_ms(now_ms()));
        // Timed lines follow the music. Others scroll with the arrows.
        let timed = lyrics.lines.iter().any(|(at, _)| at.is_some());
        let first = if timed {
            current.unwrap_or(0).saturating_sub(rows / 2)
        } else {
            self.screen.list.selected
        }
        .min(lyrics.lines.len().saturating_sub(rows));
        let shown = lyrics.lines.iter().enumerate().skip(first).take(rows);
        for (row, (index, (_, words))) in (WORDS_ROW..).zip(shown) {
            let style = if current == Some(index) {
                Style::plain().fg(ACCENT).bold()
            } else if timed {
                dim.clone()
            } else {
                Style::plain()
            };
            line(frame, 3, row, words, style);
        }
    }

    pub(super) fn lyrics_key(&mut self, key: &str) {
        let selected = self.screen.list.selected;
        match key {
            "Esc" | "l" => self.show(View::Player),
            "Up" => self.screen.list.selected = selected.saturating_sub(1),
            "Down" => {
                let last = Lyrics::load().lines.len().saturating_sub(1);
                self.screen.list.selected = (selected + 1).min(last);
            }
            "Space" | " " => self.toggle(),
            _ => {}
        }
    }
}
