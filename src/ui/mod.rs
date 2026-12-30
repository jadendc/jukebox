//! The pane. It has three views, each in its own file with how it is drawn and used.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

mod actions;
mod list;
mod lyrics;
mod player;

use crate::{
    api::{Playback, Source},
    auth, background,
    soloist::Player,
    state::Report,
    store::{self, now_ms},
};
use rexkit_block::{
    process::run_in_background,
    widgets::{truncate, List, TextInput},
    BlockMethodSpec, BlockSpec, Frame, KeyEvent, MouseEvent, RexBlock, Style,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Times between requests for what is playing. Spotify doesn't say what its limits are.
const PLAYING_MS: u64 = 10_000;
const PAUSED_MS: u64 = 30_000;
const IDLE_MS: u64 = 60_000;
/// Never ask again sooner than this.
const SOONEST_MS: u64 = 2000;
const ACCENT: &str = "#f5a623";

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum View {
    #[default]
    Player,
    List,
    Lyrics,
}

/// What this pane is doing. Rex keeps it, because the program ends after each event.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Screen {
    view: View,
    input: TextInput,
    /// Whether keys type a search, and not move through its results.
    typing: bool,
    list: List,
    /// The lists opened on the way to this one, which is last.
    #[serde(default)]
    trail: Vec<Source>,
    /// Set while typing the name of a playlist: its URI, or nothing for a new one.
    #[serde(default)]
    naming: Option<String>,
    /// What a second press of the same key will do.
    #[serde(default)]
    armed: Option<String>,
    /// From the options the pane was opened with.
    #[serde(default)]
    player: Option<Player>,
}

/// Prints text, cut off where the pane ends.
fn line(frame: &mut Frame, x: u16, y: u16, text: &str, style: Style) {
    let room = usize::from(frame.width.saturating_sub(x + 1));
    frame.print_styled(x, y, truncate(text, room), style);
}

/// When to ask what is playing again, after asking at `asked`. While music plays, the answer is
/// only news at the end of the song, or when another device changes something.
fn due_at(report: &Report, asked: u64) -> u64 {
    let Some(now) = &report.playback else {
        return asked + IDLE_MS;
    };
    if !now.playing {
        return asked + PAUSED_MS;
    }
    let left = now.duration_ms.saturating_sub(now.progress_ms);
    let song_over = report.fetched_at_ms + left + 500;
    song_over.clamp(asked + SOONEST_MS, asked + PLAYING_MS)
}

pub(crate) struct Spotify {
    report: Report,
    logged_in: bool,
    screen: Screen,
    size: (u16, u16),
}

impl Spotify {
    pub(crate) fn load() -> Self {
        Self {
            report: Report::load(),
            logged_in: auth::logged_in(),
            screen: Screen::default(),
            size: (80, 24),
        }
    }

    fn show(&mut self, view: View) {
        self.screen.view = view;
        self.screen.typing = false;
        self.screen.naming = None;
        self.screen.list = List::default();
        if view == View::Lyrics {
            self.want_lyrics();
        }
    }

    /// Starts a background process.
    fn start(&mut self, words: &[&str]) {
        if !self.logged_in {
            return;
        }
        if let Err(err) = run_in_background(words) {
            self.report.problem = Some(err.to_string());
        }
    }

    /// Shows the result of a command at once, and sends it to Spotify in the background.
    fn change(&mut self, words: &[&str], apply: impl FnOnce(&mut Playback)) {
        let now = now_ms();
        let progress = self.report.progress_ms(now);
        if let Some(playback) = &mut self.report.playback {
            playback.progress_ms = progress;
            self.report.fetched_at_ms = now;
            apply(playback);
            self.report.save();
        }
        self.start(words);
    }

    fn player(&self) -> Player {
        self.screen.player.unwrap_or_else(Player::saved)
    }

    /// Starts a command that puts music on, with the player of this pane.
    fn start_playing(&mut self, words: &[&str]) {
        let mut words = words.to_vec();
        if self.player() == Player::Soloist {
            words.push(background::HERE);
        }
        self.start(&words);
    }

    fn command(&mut self, command: &str) {
        match command {
            "play" if self.player() == Player::Soloist => self.start_playing(&["play"]),
            "play" | "pause" => self.change(&[command], |now| now.playing = command == "play"),
            _ => self.start(&[command]),
        }
    }

    fn playing(&self) -> bool {
        self.report
            .playback
            .as_ref()
            .is_some_and(|playback| playback.playing)
    }

    fn toggle(&mut self) {
        self.command(if self.playing() { "pause" } else { "play" });
    }

    /// Asks what is playing, if it's time to.
    fn poll(&mut self) {
        // All panes share one stamp, so more panes don't mean more requests.
        let stamp = store::path("polled.json");
        let now = now_ms();
        let due = now >= due_at(&self.report, store::read(&stamp).unwrap_or(0));
        if due && store::write(&stamp, &now).is_ok() {
            self.start(&["poll"]);
        }
    }
}

impl RexBlock for Spotify {
    fn spec(&self) -> BlockSpec {
        // No keys here: a method's key would be taken from the search box.
        let method = |name: &str, description: &str| BlockMethodSpec {
            name: name.to_owned(),
            description: description.to_owned(),
            args: BTreeMap::new(),
            keys: None,
        };
        BlockSpec {
            flavor: "dev.rexkit.jukebox".to_owned(),
            plugin_name: "rexkit_jukebox".to_owned(),
            action_name: "rexkit_jukebox_open".to_owned(),
            title: "Jukebox".to_owned(),
            category: "Media".to_owned(),
            keywords: "music player song podcast search lyrics".to_owned(),
            description: "See and control what Spotify is playing.".to_owned(),
            binary_name: "rexkit-jukebox".to_owned(),
            daemon_args: Vec::new(),
            methods: vec![
                method("toggle", "Play or pause."),
                method("next", "Skip to the next one."),
                method("previous", "Go back one."),
                method("device", "Move to the next device."),
            ],
        }
    }

    fn on_init(&mut self, state: Option<Value>) {
        if let Some(screen) = state.and_then(|state| serde_json::from_value(state).ok()) {
            self.screen = screen;
        }
    }

    fn save_state(&self) -> Option<Value> {
        serde_json::to_value(&self.screen).ok()
    }

    fn on_options(&mut self, options: Value) {
        if let Some(player) = options["player"].as_str().and_then(Player::parse) {
            self.screen.player = Some(player);
        }
    }

    fn on_resize(&mut self, width: u16, height: u16) {
        self.size = (width, height);
    }

    fn render(&self, frame: &mut Frame) {
        if !self.logged_in {
            line(
                frame,
                3,
                2,
                "Not logged in to Spotify.",
                Style::plain().bold(),
            );
            line(frame, 3, 4, "In a terminal, run:", Style::plain().dim());
            line(
                frame,
                3,
                5,
                "rexkit-jukebox login CLIENT_ID",
                Style::plain().fg(ACCENT),
            );
            return;
        }
        match self.screen.view {
            View::Player => self.draw_player(frame),
            View::List => self.draw_list(frame),
            View::Lyrics => self.draw_lyrics(frame),
        }
    }

    fn on_tick(&mut self, _elapsed_ms: u64) {
        if !self.logged_in || now_ms() < self.report.wait_until_ms {
            return;
        }
        if self.screen.view == View::Lyrics {
            self.want_lyrics();
        }
        self.poll();
    }

    fn on_key(&mut self, event: KeyEvent) {
        if !self.logged_in {
            return;
        }
        match self.screen.view {
            // The search box takes Ctrl and Alt, to edit text.
            View::List => self.list_key(&event),
            _ if event.ctrl || event.alt => {}
            View::Player => self.player_key(&event.key),
            View::Lyrics => self.lyrics_key(&event.key),
        }
    }

    fn on_paste(&mut self, text: &str) {
        if self.screen.view == View::List && self.screen.typing {
            self.screen.input.insert(&text.replace(['\r', '\n'], " "));
        }
    }

    fn on_mouse(&mut self, event: MouseEvent) {
        if !self.logged_in {
            return;
        }
        match self.screen.view {
            View::Player => self.player_mouse(&event),
            View::List => self.list_mouse(&event),
            View::Lyrics => {}
        }
    }

    fn on_method(&mut self, name: &str, _args: Value) -> Result<Value, String> {
        if !self.logged_in {
            return Err("not logged in".to_owned());
        }
        match name {
            "toggle" => self.toggle(),
            "next" | "previous" | "device" => self.command(name),
            _ => return Err(format!("unknown method: {name}")),
        }
        Ok(json!({ "ok": true }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_less_when_nothing_changes_and_at_the_end_of_a_song() {
        let mut report = Report::default();
        assert_eq!(due_at(&report, 100_000), 160_000);
        report.playback = Some(Playback {
            duration_ms: 200_000,
            ..Playback::default()
        });
        assert_eq!(due_at(&report, 100_000), 130_000);
        report.fetched_at_ms = 100_000;
        if let Some(now) = &mut report.playback {
            now.playing = true;
        }
        assert_eq!(due_at(&report, 100_000), 110_000);
        if let Some(now) = &mut report.playback {
            now.progress_ms = 196_000;
        }
        assert_eq!(due_at(&report, 100_000), 104_500);
    }
}
