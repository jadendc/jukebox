//! The view of what is playing.
//!
//! ```text
//! cover  status
//! cover  title
//! cover  artist
//! cover  progress bar     BAR_ROW
//! cover
//! cover  buttons          BUTTON_ROW
//! cover  shuffle, repeat
//! cover  device           DEVICE_ROW
//! cover  sleep timer
//! cover  tabs             TAB_ROW
//! cover  problem or note
//! cover  help and link    FOOTER_ROW
//! ```
//!
//! What Spotify disallows is left out, and its key and click do nothing.

use super::{line, wrap, Spotify, View, ACCENT};
use crate::{
    api::{Playback, Source},
    cover::{self, Cover},
    desktop, sleep, soloist,
    state::Report,
    store::{self, now_ms},
};
use rexkit_block::{
    widgets::{bar, width},
    Frame, MouseEvent, MouseKind, Span, Style,
};
use std::io;

const BAR_ROW: u16 = 4;
const BUTTON_ROW: u16 = 6;
const DEVICE_ROW: u16 = 8;
const TAB_ROW: u16 = 10;
const FOOTER_ROW: u16 = 12;
/// The first row below the cover.
const UNDER_COVER: u16 = cover::COLUMNS / 2 + 2;
/// The cover only shows when the pane is this wide.
const COVER_FROM_WIDTH: u16 = 80;
const SEEK_MS: u64 = 10_000;
/// Speech is skipped through in longer steps.
const SPEECH_SEEK_MS: u64 = 15_000;
/// Time before looking for the app again, if the last search said nothing.
const DETECT_MS: u64 = 30_000;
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

fn disallows(playback: &Playback, what: &str) -> bool {
    playback.disallows.iter().any(|no| no == what)
}

/// Whether the button or key for `command` does anything.
fn allowed(playback: &Playback, command: &str) -> bool {
    let what = match command {
        "play" => "resuming",
        "pause" => "pausing",
        "next" => "skipping_next",
        "previous" => "skipping_prev",
        "device" => "transferring_playback",
        _ => return true,
    };
    !disallows(playback, what)
}

/// Whether repeat may change at all.
fn repeats(playback: &Playback) -> bool {
    !disallows(playback, "toggling_repeat_context") || !disallows(playback, "toggling_repeat_track")
}

/// The repeat state after the current one, past any that is disallowed.
fn next_repeat(playback: &Playback) -> Option<&'static str> {
    if !repeats(playback) {
        return None;
    }
    let states = ["off", "context", "track"];
    let at = states.iter().position(|state| *state == playback.repeat);
    let from = at.map_or(0, |at| at + 1);
    let mut after = states.into_iter().cycle().skip(from).take(states.len());
    after.find(|state| *state == "off" || !disallows(playback, &format!("toggling_repeat_{state}")))
}

fn seek_step(uri: &str) -> u64 {
    let speech = ["spotify:episode:", "spotify:chapter:"];
    if speech.iter().any(|kind| uri.starts_with(kind)) {
        SPEECH_SEEK_MS
    } else {
        SEEK_MS
    }
}

/// How good the sound is, which only Soloist says.
fn quality(playback: &Playback) -> Option<String> {
    let quality = playback.quality.as_ref()?;
    if playback.device != soloist::NAME {
        return None;
    }
    let tier = quality.tier.to_lowercase().replace('_', " ");
    Some(match quality.bit_depth {
        Some(bits) => format!("{tier} {bits}-bit"),
        None => tier,
    })
}

/// The links under the player, each with its column and the key that does the same.
fn footer(installed: bool) -> [(u16, String, &'static str); 2] {
    [
        (3, "[? help]".to_owned(), "?"),
        (13, format!("[{}]", desktop::label(installed)), ""),
    ]
}

impl Spotify {
    pub(super) fn draw_player(&self, frame: &mut Frame) {
        let dim = Style::plain().dim();
        let indent = indent(frame.width);
        let left = indent + 3;

        for (x, label, _) in TABS {
            frame.print_styled(indent + x, TAB_ROW, label, dim.clone());
        }
        if !self.draw_message(frame) {
            for (x, label, _) in footer(self.installed()) {
                frame.print_styled(indent + x, FOOTER_ROW, label, dim.clone());
            }
        }
        if let Some(minutes) = sleep::minutes_left(now_ms()) {
            let text = format!("sleep {minutes}m");
            line(frame, left, DEVICE_ROW + 1, &text, dim.clone());
        }

        let Some(playback) = &self.report.playback else {
            line(frame, left, 2, "Nothing is playing.", Style::plain().bold());
            line(
                frame,
                left,
                3,
                "Start something in Spotify, or press / to search.",
                dim.clone(),
            );
            line(frame, left, 4, "o opens Spotify.", dim);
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
            &format!("{status} · Content from Spotify"),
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
        for (x, label, command) in buttons(playback.playing) {
            if allowed(playback, command) {
                frame.print_styled(indent + x, BUTTON_ROW, label, Style::plain().fg(ACCENT));
            }
        }
        let shuffle = if playback.shuffle { "on" } else { "off" };
        let modes = [
            (!disallows(playback, "toggling_shuffle")).then(|| format!("shuffle {shuffle}")),
            repeats(playback).then(|| format!("repeat {}", playback.repeat)),
            playback.volume.map(|volume| format!("volume {volume}%")),
        ];
        let modes: Vec<String> = modes.into_iter().flatten().collect();
        line(frame, left, BUTTON_ROW + 1, &modes.join(" · "), dim.clone());
        let device = [
            Some(format!("on {}", playback.device)),
            quality(playback),
            (!disallows(playback, "transferring_playback")).then(|| "d devices".to_owned()),
        ];
        let device: Vec<String> = device.into_iter().flatten().collect();
        line(frame, left, DEVICE_ROW, &device.join(" · "), dim);
    }

    /// What a key just did, or else what went wrong. `true` if it covers the links.
    fn draw_message(&self, frame: &mut Frame) -> bool {
        let message = self.report.note.as_ref().or(self.report.problem.as_ref());
        let Some(message) = message else {
            return false;
        };
        let indent = indent(frame.width);
        let long = width(message) > usize::from(frame.width.saturating_sub(indent + 4));
        // A link is only of use whole, so a long one goes below the cover or the links, where
        // there is room. A short pane has neither, and it covers the links.
        let (x, y) = if long && indent > 0 && frame.height > UNDER_COVER + 1 {
            (3, UNDER_COVER)
        } else if long && frame.height > FOOTER_ROW + 2 {
            (indent + 3, FOOTER_ROW + 1)
        } else {
            (indent + 3, TAB_ROW + 1)
        };
        let (first, rest) = wrap(message, usize::from(frame.width.saturating_sub(x + 1)));
        line(frame, x, y, first, Style::plain().dim());
        if rest.is_empty() {
            return false;
        }
        line(frame, x, y + 1, rest, Style::plain().dim());
        y + 1 == FOOTER_ROW
    }

    /// Takes away what the last key said.
    pub(super) fn forget_note(&mut self) {
        if self.report.note.is_some() {
            self.report = Report::update(|report| report.note = None);
        }
    }

    pub(super) fn allows(&self, command: &str) -> bool {
        let playback = self.report.playback.as_ref();
        playback.is_none_or(|now| allowed(now, command))
    }

    fn disallowed(&self, what: &str) -> bool {
        let playback = self.report.playback.as_ref();
        playback.is_some_and(|now| disallows(now, what))
    }

    pub(super) fn uri(&self) -> &str {
        let playback = self.report.playback.as_ref();
        playback.map_or("", |now| now.uri.as_str())
    }

    /// Looks for the Spotify app, if that hasn't been done.
    pub(super) fn want_app(&mut self) {
        if self.app().is_some() {
            return;
        }
        let stamp = store::path("app-asked.json");
        let now = now_ms();
        let asked: Option<u64> = store::read(&stamp);
        if asked.is_some_and(|at| now < at + DETECT_MS) {
            return;
        }
        if store::write(&stamp, &now).is_ok() {
            self.start(&["detect-app"]);
        }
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
        self.forget_note();
        let progress = self.report.progress_ms(now_ms());
        let step = seek_step(self.uri());
        match key {
            "Space" | " " => self.toggle(),
            "n" => self.command("next"),
            "p" => self.command("previous"),
            "Left" => self.seek(progress.saturating_sub(step)),
            "Right" => self.seek(progress + step),
            "Up" | "+" => self.change_volume(VOLUME_STEP),
            "Down" | "-" => self.change_volume(-VOLUME_STEP),
            "s" => self.toggle_shuffle(),
            "x" => self.change_repeat(),
            "d" if !self.disallowed("transferring_playback") => {
                self.screen.trail.clear();
                self.open(Source::Devices);
            }
            "r" => {
                self.command("poll");
                // It may have been installed since the last look.
                if !self.installed() {
                    self.start(&["detect-app"]);
                }
            }
            "o" => self.opened(desktop::open(self.uri(), self.installed())),
            "y" => self.copy_link(),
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
            FOOTER_ROW => self.click_footer(column),
            TAB_ROW => {
                // A tab does what its key does.
                if let Some(key) = clicked(&TABS, column) {
                    self.player_key(key);
                }
            }
            _ => {}
        }
    }

    fn click_footer(&mut self, column: u16) {
        let links = footer(self.installed());
        let row = links
            .each_ref()
            .map(|(x, label, key)| (*x, label.as_str(), *key));
        match clicked(&row, column) {
            Some("?") => {
                self.screen.help = true;
                self.screen.help_top = 0;
            }
            Some(_) => self.opened(desktop::visit(self.uri(), self.installed())),
            None => {}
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
        let can = |now: &&Playback| !disallows(now, "seeking");
        let Some(playback) = self.report.playback.as_ref().filter(can) else {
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
        if self.disallowed("toggling_shuffle") {
            return;
        }
        if let Some(on) = self.report.playback.as_ref().map(|now| !now.shuffle) {
            self.change(&["shuffle", &on.to_string()], |now| now.shuffle = on);
        }
    }

    fn change_repeat(&mut self) {
        if let Some(state) = self.report.playback.as_ref().and_then(next_repeat) {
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
        let source = Source::Artist {
            uri: now.artist_uri.clone(),
            name: now.artist_name.clone(),
        };
        self.screen.trail.clear();
        self.open(source);
    }

    fn save_current(&mut self) {
        if let Some(uri) = self.report.playback.as_ref().map(|now| now.uri.clone()) {
            self.start(&["save", &uri]);
        }
    }

    /// Says why the browser or the app didn't open.
    fn opened(&mut self, done: io::Result<()>) {
        if let Err(err) = done {
            self.report.problem = Some(err.to_string());
        }
    }

    fn copy_link(&mut self) {
        if let Some(url) = desktop::link(self.uri()) {
            self.start(&["copy", &url]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{api::Quality, soloist::Player, testing};
    use rexkit_block::RexBlock;

    fn song() -> Playback {
        Playback {
            title: "Title".to_owned(),
            artist: "Tyler, The Creator, Other".to_owned(),
            artist_name: "Tyler, The Creator".to_owned(),
            playing: true,
            progress_ms: 50_000,
            duration_ms: 200_000,
            device: "PC".to_owned(),
            uri: "spotify:track:1".to_owned(),
            album: "Album".to_owned(),
            album_uri: "spotify:album:2".to_owned(),
            artist_uri: "spotify:artist:3".to_owned(),
            volume: Some(50),
            repeat: "off".to_owned(),
            ..Playback::default()
        }
    }

    /// A pane that shows this, without the time moving on.
    fn with(playback: Playback) -> Spotify {
        let mut pane = testing::pane();
        Report {
            playback: Some(playback),
            fetched_at_ms: u64::MAX,
            ..Report::default()
        }
        .save();
        pane.report = Report::load();
        pane.screen.player = Some(Player::App);
        pane
    }

    fn press(pane: &mut Spotify, keys: &[&str]) {
        for key in keys {
            pane.on_key(testing::key(key));
        }
    }

    fn click(pane: &mut Spotify, column: u16, row: u16) {
        let x = indent(pane.size.0) + column;
        pane.on_mouse(testing::mouse(MouseKind::Down, x, row));
    }

    /// The commands started, each joined into one line. Queued ones are read from the queue.
    fn sent() -> Vec<String> {
        let queued = std::iter::from_fn(crate::state::Queue::pop);
        let others = testing::started()
            .into_iter()
            .filter(|words| words != &["queued"]);
        others.chain(queued).map(|words| words.join(" ")).collect()
    }

    /// What is drawn, with the row and column of each.
    fn drawn(pane: &Spotify, width: u16, height: u16) -> Vec<(u16, u16, String)> {
        let mut frame = Frame::new(width, height);
        pane.draw_player(&mut frame);
        let text = |op: &rexkit_block::DrawOp| {
            let spans = op.spans.iter().map(|span| span.text.as_str());
            (op.y, op.x, spans.collect())
        };
        frame.ops.iter().map(text).collect()
    }

    #[test]
    fn draws_what_is_playing() {
        let mut pane = with(song());
        let screen = testing::screen(&pane);
        for text in [
            "NOW PLAYING · Content from Spotify",
            "Title",
            "Tyler, The Creator, Other",
            "0:50",
            "3:20",
            "[ pause ]",
            "shuffle off · repeat off · volume 50%",
            "on PC · d devices",
            "[? help]",
            "[GET SPOTIFY FREE]",
        ] {
            assert!(screen.contains(text), "{text}");
        }
        assert!(!screen.contains("sleep"));
        press(&mut pane, &["z"]);
        pane.report.saved = Some(("spotify:track:1".to_owned(), true));
        pane.report.problem = Some("Oops.".to_owned());
        if let Some(now) = &mut pane.report.playback {
            now.playing = false;
            now.shuffle = true;
        }
        let screen = testing::screen(&pane);
        for text in ["PAUSED", "Title ♥", "sleep 15m", "shuffle on", "Oops."] {
            assert!(screen.contains(text), "{text}");
        }
    }

    #[test]
    fn draws_the_cover_of_this_song() {
        let mut playback = song();
        playback.image = "url".to_owned();
        let pane = with(playback);
        let cover = serde_json::json!({ "url": "url", "pixels": "A".repeat(32 * 32 * 4) });
        assert!(store::write(&store::path("cover.json"), &cover).is_ok());
        assert!(testing::screen(&pane).contains('▀'));
        assert!(!drawn(&pane, 60, 24).iter().any(|(_, _, t)| t.contains('▀')));
    }

    #[test]
    fn says_that_nothing_plays() {
        let mut pane = testing::pane();
        let screen = testing::screen(&pane);
        assert!(screen.contains("Nothing is playing."));
        assert!(screen.contains("[? help]"));
        press(
            &mut pane,
            &["Left", "s", "x", "y", "a", "t", "f", "Up", "o"],
        );
        click(&mut pane, 8, BAR_ROW);
        assert_eq!(sent(), Vec::<String>::new());
        assert_eq!(testing::opened(), ["https://open.spotify.com"]);
    }

    #[test]
    fn says_the_quality_of_soloist_only() {
        let mut playback = song();
        playback.quality = Some(Quality {
            tier: "HI_RES".to_owned(),
            bit_depth: Some(24),
        });
        assert_eq!(quality(&playback), None);
        playback.device = soloist::NAME.to_owned();
        assert_eq!(quality(&playback).as_deref(), Some("hi res 24-bit"));
        let pane = with(playback.clone());
        assert!(testing::screen(&pane).contains("on Rex · hi res 24-bit · d devices"));
        playback.quality = Some(Quality {
            tier: "high".to_owned(),
            bit_depth: None,
        });
        assert_eq!(quality(&playback).as_deref(), Some("high"));
    }

    #[test]
    fn keys_change_what_plays() {
        let mut pane = with(song());
        press(&mut pane, &["n", "p", "Right", "Up", "Down", "s", "x", "f"]);
        let sent = sent();
        for command in [
            "next",
            "previous",
            "volume 50",
            "shuffle true",
            "repeat context",
            "save spotify:track:1",
        ] {
            assert!(sent.iter().any(|one| one == command), "{command}: {sent:?}");
        }
        assert!(sent.iter().any(|one| one == "seek 60000"), "{sent:?}");
        press(&mut pane, &["Space"]);
        assert!(!pane.playing());
    }

    #[test]
    fn speech_is_skipped_through_in_longer_steps() {
        for uri in ["spotify:episode:1", "spotify:chapter:1"] {
            let mut playback = song();
            playback.uri = uri.to_owned();
            let mut pane = with(playback);
            press(&mut pane, &["Left"]);
            assert_eq!(sent(), ["seek 35000"]);
        }
    }

    #[test]
    fn keys_open_the_views() {
        for (key, view) in [
            ("/", View::List),
            ("b", View::List),
            ("q", View::List),
            ("d", View::List),
            ("i", View::List),
            ("a", View::List),
            ("t", View::List),
            ("l", View::Lyrics),
        ] {
            let mut pane = with(song());
            press(&mut pane, &[key]);
            assert_eq!(pane.screen.view, view, "{key}");
        }
        // An episode has no album or artist.
        let mut pane = with(Playback::default());
        press(&mut pane, &["a", "t", "w"]);
        assert_eq!(pane.screen.view, View::Player);
    }

    #[test]
    fn t_opens_an_artist_with_a_comma_in_their_name() {
        let mut pane = with(song());
        press(&mut pane, &["t"]);
        let artist = Source::Artist {
            uri: "spotify:artist:3".to_owned(),
            name: "Tyler, The Creator".to_owned(),
        };
        assert_eq!(pane.screen.trail.last(), Some(&artist));
    }

    #[test]
    fn clicks_do_what_the_keys_do() {
        let mut pane = with(song());
        click(&mut pane, 24, BUTTON_ROW);
        click(&mut pane, 12, BUTTON_ROW);
        let (start, length) = bar_place(50_000, 200_000, 80);
        click(&mut pane, start + length / 2, BAR_ROW);
        click(&mut pane, 1, BAR_ROW);
        let sent = sent();
        assert_eq!(sent.len(), 2, "{sent:?}");
        // On the cover, on nothing, and not a press.
        pane.on_mouse(testing::mouse(MouseKind::Down, 1, BUTTON_ROW));
        click(&mut pane, 1, 0);
        pane.on_mouse(testing::mouse(MouseKind::Up, 40, TAB_ROW));
        click(&mut pane, 12, FOOTER_ROW);
        assert_eq!(testing::opened(), Vec::<String>::new());
        click(&mut pane, 13, FOOTER_ROW);
        assert_eq!(testing::opened(), ["https://www.spotify.com/download"]);
        click(&mut pane, 3, FOOTER_ROW);
        assert!(pane.screen.help);
        pane.screen.help = false;
        click(&mut pane, 3, DEVICE_ROW);
        assert_eq!(pane.screen.view, View::List);
        pane.show(View::Player);
        click(&mut pane, 34, TAB_ROW);
        assert_eq!(pane.screen.view, View::Lyrics);
    }

    #[test]
    fn leaves_out_what_is_disallowed() {
        let mut playback = song();
        playback.disallows = [
            "pausing",
            "seeking",
            "skipping_next",
            "skipping_prev",
            "toggling_shuffle",
            "toggling_repeat_context",
            "toggling_repeat_track",
            "transferring_playback",
        ]
        .map(str::to_owned)
        .to_vec();
        let mut pane = with(playback);
        let screen = testing::screen(&pane);
        for hidden in ["pause ]", "prev", "next", "shuffle", "repeat", "d devices"] {
            assert!(!screen.contains(hidden), "{hidden}");
        }
        assert!(screen.contains("volume 50%"));
        press(
            &mut pane,
            &["Space", "n", "p", "Left", "Right", "s", "x", "d"],
        );
        for column in [3, 13, 24] {
            click(&mut pane, column, BUTTON_ROW);
        }
        click(&mut pane, 20, BAR_ROW);
        click(&mut pane, 3, DEVICE_ROW);
        assert!(pane.on_method("next", serde_json::Value::Null).is_ok());
        assert!(pane.on_method("device", serde_json::Value::Null).is_ok());
        assert_eq!(sent(), Vec::<String>::new());
        assert_eq!(pane.screen.view, View::Player);
    }

    #[test]
    fn a_paused_song_that_may_not_resume_has_no_play_button() {
        let mut playback = song();
        playback.playing = false;
        playback.disallows = vec!["resuming".to_owned()];
        let mut pane = with(playback);
        assert!(!testing::screen(&pane).contains("[ play"));
        press(&mut pane, &["Space"]);
        assert_eq!(sent(), Vec::<String>::new());
    }

    #[test]
    fn repeat_goes_round_past_what_is_disallowed() {
        let next = |now: &str, no: &[&str]| {
            next_repeat(&Playback {
                repeat: now.to_owned(),
                disallows: no.iter().map(ToString::to_string).collect(),
                ..Playback::default()
            })
        };
        assert_eq!(next("off", &[]), Some("context"));
        assert_eq!(next("context", &[]), Some("track"));
        assert_eq!(next("track", &[]), Some("off"));
        assert_eq!(next("off", &["toggling_repeat_context"]), Some("track"));
        assert_eq!(next("context", &["toggling_repeat_track"]), Some("off"));
        let both = ["toggling_repeat_context", "toggling_repeat_track"];
        assert_eq!(next("off", &both), None);
    }

    #[test]
    fn opens_the_app_and_says_why_it_could_not() {
        let mut pane = with(song());
        assert!(store::write(
            &store::path("app.json"),
            &serde_json::json!({ "installed": true })
        )
        .is_ok());
        assert!(testing::screen(&pane).contains("[OPEN SPOTIFY]"));
        press(&mut pane, &["o", "r"]);
        click(&mut pane, 13, FOOTER_ROW);
        assert_eq!(testing::opened(), ["spotify:track:1", "spotify:track:1"]);
        assert_eq!(testing::started(), [["poll"]]);
        testing::break_starting();
        press(&mut pane, &["o"]);
        assert!(testing::screen(&pane).contains("can't start"));
    }

    #[test]
    fn copies_the_link_and_drops_the_note_at_the_next_key() {
        let mut pane = with(song());
        press(&mut pane, &["y"]);
        assert_eq!(
            testing::started(),
            [["copy", "https://open.spotify.com/track/1"]]
        );
        Report::update(|report| report.note = Some("Link copied.".to_owned()));
        pane.report = Report::load();
        assert!(testing::screen(&pane).contains("Link copied."));
        press(&mut pane, &["w"]);
        assert_eq!(Report::load().note, None);
    }

    #[test]
    fn a_long_link_is_shown_whole() {
        let mut pane = with(song());
        let note = "Copy failed: https://open.spotify.com/track/4uLU6hMCjmi75M1A2tKUQC";
        pane.report.note = Some(note.to_owned());
        let at = |width, height| {
            let drawn = drawn(&pane, width, height);
            let found = drawn
                .into_iter()
                .find(|(_, _, text)| text.starts_with("Copy"));
            found.map(|(y, x, text)| (y, x, text == note))
        };
        assert_eq!(at(80, 24), Some((UNDER_COVER, 3, true)));
        assert_eq!(at(79, 24), Some((TAB_ROW + 1, 3, true)));
        // Two rows, under the links or over them.
        for (width, height, row, hidden) in [
            (60, 24, FOOTER_ROW + 1, false),
            (80, 14, TAB_ROW + 1, true),
            (50, 13, TAB_ROW + 1, true),
        ] {
            let drawn = drawn(&pane, width, height);
            let shown: String = drawn
                .iter()
                .filter(|(y, _, _)| (row..row + 2).contains(y))
                .map(|(_, _, text)| text.as_str())
                .collect();
            assert_eq!(shown.replace(' ', ""), note.replace(' ', ""));
            let links = drawn.iter().any(|(_, _, text)| text == "[? help]");
            assert_eq!(links, !hidden, "{width}x{height}");
        }
    }

    #[test]
    fn looks_for_the_app_once_in_a_while() {
        testing::login();
        let mut pane = Spotify::load();
        pane.want_app();
        pane.want_app();
        assert_eq!(testing::started(), [["detect-app"]]);
        assert!(store::write(&store::path("app-asked.json"), &0).is_ok());
        pane.on_tick(1000);
        assert_eq!(testing::started()[1], ["detect-app"]);
        press(&mut pane, &["r"]);
        assert!(testing::started().contains(&vec!["detect-app".to_owned()]));
        desktop::detect();
        assert!(store::write(&store::path("app-asked.json"), &0).is_ok());
        let before = testing::started().len();
        pane.want_app();
        assert_eq!(testing::started().len(), before);
    }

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
}
