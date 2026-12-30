//! The view of what is playing.
//!
//! ```text
//! cover  NOW PLAYING
//! cover  title
//! cover  artist
//! cover  progress bar     BAR_ROW
//! cover
//! cover  buttons          BUTTON_ROW
//! cover  shuffle, repeat
//! cover  device           DEVICE_ROW
//! cover
//! cover  tabs             TAB_ROW
//! ```

use super::{line, Spotify, View, ACCENT};
use crate::{
    api::{Playback, Source},
    cover::{self, Cover},
    store::now_ms,
    sys,
};
use rexkit_block::{
    widgets::{bar, width},
    Frame, MouseEvent, MouseKind, Span, Style,
};

const BAR_ROW: u16 = 4;
const BUTTON_ROW: u16 = 6;
const DEVICE_ROW: u16 = 8;
const TAB_ROW: u16 = 10;
/// The cover only shows when the pane is this wide.
const COVER_FROM_WIDTH: u16 = 80;
const SEEK_MS: u64 = 10_000;
const VOLUME_STEP: i8 = 10;
/// The tabs, each with its column, counted from where the player starts.
const TABS: [(u16, &str, &str); 4] = [
    (3, "[/ find]", "/"),
    (12, "[b library]", "b"),
    (24, "[q queue]", "q"),
    (34, "[l lyrics]", "l"),
];

/// The buttons, each with its column and the command that it runs.
const fn buttons(playing: bool) -> [(u16, &'static str, &'static str); 3] {
    let (middle, command) = if playing {
        ("[ pause ]", "pause")
    } else {
        ("[ play  ]", "play")
    };
    [
        (3, "[ prev ]", "previous"),
        (13, middle, command),
        (24, "[ next ]", "next"),
    ]
}

/// Which of the buttons or tabs is at `column`.
fn clicked<T: Copy>(row: &[(u16, &str, T)], column: u16) -> Option<T> {
    row.iter()
        .find(|(x, label, _)| {
            (usize::from(*x)..usize::from(*x) + width(label)).contains(&usize::from(column))
        })
        .map(|&(_, _, what)| what)
}

/// How far right the cover pushes everything else.
const fn indent(pane_width: u16) -> u16 {
    if pane_width >= COVER_FROM_WIDTH {
        cover::COLUMNS + 2
    } else {
        0
    }
}

fn clock(ms: u64) -> String {
    format!("{}:{:02}", ms / 60_000, ms / 1000 % 60)
}

/// The first column of the progress bar, counted like the buttons', and its length.
fn bar_place(progress_ms: u64, duration_ms: u64, pane_width: u16) -> (u16, u16) {
    let left_time = width(&clock(progress_ms));
    let times = left_time + width(&clock(duration_ms));
    let room = usize::from((pane_width - indent(pane_width)).saturating_sub(4));
    let length = room.saturating_sub(times + 2).min(60);
    let small = |cells: usize| u16::try_from(cells).unwrap_or(0);
    (small(4 + left_time), small(length))
}

const fn next_repeat(now: &str) -> &'static str {
    match now.as_bytes() {
        b"off" => "context",
        b"context" => "track",
        _ => "off",
    }
}

/// The page on the web for a URI such as `spotify:track:abc`.
fn web_url(uri: &str) -> String {
    let mut parts = uri.split(':').skip(1);
    match (parts.next(), parts.next()) {
        (Some(kind), Some(id)) if id.bytes().all(|byte| byte.is_ascii_alphanumeric()) => {
            format!("https://open.spotify.com/{kind}/{id}")
        }
        _ => "https://open.spotify.com".to_owned(),
    }
}

impl Spotify {
    pub(super) fn draw_player(&self, frame: &mut Frame) {
        let dim = Style::plain().dim();
        let indent = indent(frame.width);
        let left = indent + 3;

        for (x, label, _) in TABS {
            frame.print_styled(indent + x, TAB_ROW, label, dim.clone());
        }
        let problem = self.report.problem.as_deref().unwrap_or_default();
        line(frame, left, TAB_ROW + 1, problem, dim.clone());

        let Some(playback) = &self.report.playback else {
            line(frame, left, 2, "Nothing is playing.", Style::plain().bold());
            line(
                frame,
                left,
                3,
                "Start something in Spotify, or press / to search.",
                dim.clone(),
            );
            line(frame, left, 4, "o opens the web player.", dim);
            return;
        };
        if indent > 0 {
            let cover = Cover::load();
            // The kept cover may still be that of the song before.
            if cover.url == playback.image {
                cover.draw(frame, 3, 1, self.shows_pictures);
            }
        }
        let status = if playback.playing {
            "NOW PLAYING"
        } else {
            "PAUSED"
        };
        line(
            frame,
            left,
            1,
            &format!("{status} · Spotify"),
            Style::plain().fg(ACCENT),
        );
        let saved = self.report.saved.as_ref();
        let heart = if saved.is_some_and(|(uri, saved)| *saved && *uri == playback.uri) {
            " ♥"
        } else {
            ""
        };
        line(
            frame,
            left,
            2,
            &format!("{}{heart}", playback.title),
            Style::plain().bold(),
        );
        line(frame, left, 3, &playback.artist, dim.clone());
        self.draw_progress(frame, left, playback);
        for (x, label, _) in buttons(playback.playing) {
            frame.print_styled(indent + x, BUTTON_ROW, label, Style::plain().fg(ACCENT));
        }
        let shuffle = if playback.shuffle { "on" } else { "off" };
        let volume = playback
            .volume
            .map_or_else(String::new, |volume| format!(" · volume {volume}%"));
        let modes = format!("shuffle {shuffle} · repeat {}{volume}", playback.repeat);
        line(frame, left, BUTTON_ROW + 1, &modes, dim.clone());
        line(
            frame,
            left,
            DEVICE_ROW,
            &format!("on {} · d for devices", playback.device),
            dim,
        );
    }

    fn draw_progress(&self, frame: &mut Frame, left: u16, playback: &Playback) {
        let dim = Style::plain().dim();
        let progress = self.report.progress_ms(now_ms());
        #[allow(clippy::cast_precision_loss)]
        let ratio = progress as f64 / playback.duration_ms.max(1) as f64;
        let (_, length) = bar_place(progress, playback.duration_ms, frame.width);
        let mut spans = vec![Span::styled(format!("{} ", clock(progress)), dim.clone())];
        spans.extend(bar(ratio, usize::from(length), Style::plain().fg(ACCENT)));
        spans.push(Span::styled(
            format!(" {}", clock(playback.duration_ms)),
            dim,
        ));
        frame.print(left, BAR_ROW, spans);
    }

    pub(super) fn player_key(&mut self, key: &str) {
        let progress = self.report.progress_ms(now_ms());
        match key {
            "Space" | " " => self.toggle(),
            "n" => self.command("next"),
            "p" => self.command("previous"),
            "Left" => self.seek(progress.saturating_sub(SEEK_MS)),
            "Right" => self.seek(progress + SEEK_MS),
            "Up" | "+" => self.change_volume(VOLUME_STEP),
            "Down" | "-" => self.change_volume(-VOLUME_STEP),
            "s" => self.toggle_shuffle(),
            "x" => self.change_repeat(),
            "d" => {
                self.screen.trail.clear();
                self.open(Source::Devices);
            }
            "r" => self.command("poll"),
            "o" => self.open_on_web(),
            "/" => self.search(),
            "b" => {
                self.screen.trail.clear();
                self.open(Source::Library);
            }
            "f" => self.save_current(),
            "i" => {
                let uri = self.report.playback.as_ref().map(|now| now.uri.clone());
                self.screen.trail.clear();
                self.add_to_playlist(uri.unwrap_or_default());
            }
            "q" => {
                self.screen.trail.clear();
                self.open(Source::Queue);
            }
            "a" => self.open_album(),
            "t" => self.open_artist(),
            "l" => self.show(View::Lyrics),
            _ => {}
        }
    }

    pub(super) fn player_mouse(&mut self, event: &MouseEvent) {
        if event.kind != MouseKind::Down {
            return;
        }
        // Clicks left of the player are on the cover.
        let Some(column) = event.x.checked_sub(indent(self.size.0)) else {
            return;
        };
        match event.y {
            BAR_ROW => self.click_bar(column),
            BUTTON_ROW => {
                if let Some(command) = clicked(&buttons(self.playing()), column) {
                    self.command(command);
                }
            }
            DEVICE_ROW => self.player_key("d"),
            TAB_ROW => {
                // A tab does what its key does.
                if let Some(key) = clicked(&TABS, column) {
                    self.player_key(key);
                }
            }
            _ => {}
        }
    }

    fn click_bar(&mut self, column: u16) {
        let Some(duration) = self.report.playback.as_ref().map(|now| now.duration_ms) else {
            return;
        };
        let progress = self.report.progress_ms(now_ms());
        let (start, length) = bar_place(progress, duration, self.size.0);
        if (start..start + length).contains(&column) {
            self.seek(duration * u64::from(column - start) / u64::from(length));
        }
    }

    fn seek(&mut self, to: u64) {
        let Some(playback) = &self.report.playback else {
            return;
        };
        // Stop short of the end, or the song is skipped.
        let to = to.min(playback.duration_ms.saturating_sub(1000));
        self.change(&["seek", &to.to_string()], |now| now.progress_ms = to);
    }

    fn change_volume(&mut self, by: i8) {
        let Some(volume) = self.report.playback.as_ref().and_then(|now| now.volume) else {
            return;
        };
        let volume = volume.saturating_add_signed(by).min(100);
        self.change(&["volume", &volume.to_string()], |now| {
            now.volume = Some(volume);
        });
    }

    fn toggle_shuffle(&mut self) {
        if let Some(on) = self.report.playback.as_ref().map(|now| !now.shuffle) {
            self.change(&["shuffle", &on.to_string()], |now| now.shuffle = on);
        }
    }

    fn change_repeat(&mut self) {
        if let Some(state) = self
            .report
            .playback
            .as_ref()
            .map(|now| next_repeat(&now.repeat))
        {
            self.change(&["repeat", state], |now| state.clone_into(&mut now.repeat));
        }
    }

    fn open_album(&mut self) {
        let Some(now) = self
            .report
            .playback
            .as_ref()
            .filter(|now| !now.album_uri.is_empty())
        else {
            return;
        };
        let source = Source::Album {
            uri: now.album_uri.clone(),
            name: now.album.clone(),
        };
        self.screen.trail.clear();
        self.open(source);
    }

    fn open_artist(&mut self) {
        let Some(now) = self
            .report
            .playback
            .as_ref()
            .filter(|now| !now.artist_uri.is_empty())
        else {
            return;
        };
        let name = now.artist.split(", ").next().unwrap_or_default().to_owned();
        let source = Source::Artist {
            uri: now.artist_uri.clone(),
            name,
        };
        self.screen.trail.clear();
        self.open(source);
    }

    fn save_current(&mut self) {
        if let Some(uri) = self.report.playback.as_ref().map(|now| now.uri.clone()) {
            self.start(&["save", &uri]);
        }
    }

    fn open_on_web(&mut self) {
        let uri = self
            .report
            .playback
            .as_ref()
            .map_or("", |now| now.uri.as_str());
        if let Err(err) = sys::open_url(&web_url(uri)) {
            self.report.problem = Some(err.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_was_clicked() {
        assert_eq!(clicked(&buttons(true), 3), Some("previous"));
        assert_eq!(clicked(&buttons(true), 13), Some("pause"));
        assert_eq!(clicked(&buttons(false), 13), Some("play"));
        assert_eq!(clicked(&buttons(false), 12), None);
        assert_eq!(clicked(&TABS, 17), Some("b"));
        assert_eq!(clicked(&TABS, 34), Some("l"));
    }

    #[test]
    fn time_is_minutes_and_seconds() {
        assert_eq!(clock(65_999), "1:05");
    }

    #[test]
    fn repeat_goes_round() {
        assert_eq!(next_repeat("off"), "context");
        assert_eq!(next_repeat("context"), "track");
        assert_eq!(next_repeat("track"), "off");
    }

    #[test]
    fn links_only_to_spotify() {
        assert_eq!(
            web_url("spotify:track:ab1"),
            "https://open.spotify.com/track/ab1"
        );
        assert_eq!(web_url("spotify:track:a&b"), "https://open.spotify.com");
        assert_eq!(web_url(""), "https://open.spotify.com");
    }
}
