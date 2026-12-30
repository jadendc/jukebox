//! The pane. It has three views, each in its own file with how it is drawn and used, and a help
//! screen above them. Keys, clicks and pastes are handed out from here.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

mod actions;
mod columns;
mod edit;
mod help;
mod list;
mod lyrics;
mod player;
mod tabs;
mod view;

use crate::{
    api::{Playback, Source, Tab},
    auth, background, sleep,
    soloist::Player,
    state::{Listing, Queue, Report},
    store::{self, now_ms},
    sys,
};
use rexkit_block::{
    widgets::{truncate, List, TextInput},
    BlockMethodSpec, BlockSpec, Frame, KeyEvent, MouseEvent, RexBlock, Style,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use view::Sort;

/// Times between requests for what is playing. Spotify doesn't say what its limits are.
const PLAYING_MS: u64 = 10_000;
const PAUSED_MS: u64 = 30_000;
const IDLE_MS: u64 = 60_000;
/// Never ask again sooner than this.
const SOONEST_MS: u64 = 2000;
/// Commands that must not overtake one another on the way to Spotify.
const ORDERED: [&str; 5] = ["seek", "volume", "shuffle", "repeat", "move"];
const ACCENT: &str = "#f5a623";

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum View {
    #[default]
    Player,
    List,
    Lyrics,
}

/// What the keys do in a list.
#[derive(Debug, Default, Serialize, Deserialize)]
enum Mode {
    /// Move through the rows.
    #[default]
    Browse,
    /// Type a search.
    Search,
    /// Type the filter.
    Filter,
    /// Fill in the form of a playlist.
    Edit(edit::Form),
}

/// What this pane is doing. Rex keeps it, because the program ends after each event.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Screen {
    view: View,
    input: TextInput,
    #[serde(default)]
    mode: Mode,
    #[serde(default)]
    sort: Sort,
    #[serde(default)]
    reverse: bool,
    /// Only rows with this text show.
    #[serde(default)]
    filter: TextInput,
    /// The type of search result asked for.
    #[serde(default)]
    tab: Tab,
    /// Whether the help screen is over the view.
    #[serde(default)]
    help: bool,
    /// The first key that the help screen shows.
    #[serde(default)]
    help_top: usize,
    list: List,
    /// The lists opened on the way to this one, which is last.
    #[serde(default)]
    trail: Vec<Source>,
    /// What a second press of the same key will do.
    #[serde(default)]
    armed: Option<String>,
    /// From the options the pane was opened with.
    #[serde(default)]
    player: Option<Player>,
    /// Playlists that the song was just added to, so that a second Enter doesn't add it again.
    #[serde(default)]
    added: Vec<String>,
}

/// Prints text, cut off where the pane ends.
fn line(frame: &mut Frame, x: u16, y: u16, text: &str, style: Style) {
    let room = usize::from(frame.width.saturating_sub(x + 1));
    frame.print_styled(x, y, truncate(text, room), style);
}

/// When to ask what is playing again, after asking at `asked`. Without an answer, the wait doubles
/// each time, up to a minute.
fn due_at(report: &Report, asked: u64) -> u64 {
    let due = news_at(report, asked);
    if report.failures == 0 {
        return due;
    }
    let back_off = (SOONEST_MS << report.failures.min(5)).min(IDLE_MS);
    due.max(asked + back_off)
}

/// While music plays, the answer is only news at the end of the song, or when another device changes
/// something.
fn news_at(report: &Report, asked: u64) -> u64 {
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
    /// Whether the block's Lua can show pictures, which it says when it starts the program.
    pub(crate) shows_pictures: bool,
}

impl Spotify {
    pub(crate) fn load() -> Self {
        Self {
            report: Report::load(),
            logged_in: auth::logged_in(),
            screen: Screen::default(),
            size: (80, 24),
            shows_pictures: false,
        }
    }

    fn show(&mut self, view: View) {
        self.forget_note();
        self.screen.view = view;
        self.screen.mode = Mode::Browse;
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
        let ordered = words.first().is_some_and(|word| ORDERED.contains(word));
        let started = if ordered {
            Queue::push(words);
            sys::run_in_background(&["queued"])
        } else {
            sys::run_in_background(words)
        };
        if let Err(err) = started {
            self.start_failed(&err.to_string());
        }
    }

    /// Says that a background process didn't start, so that nothing waits for it.
    fn start_failed(&mut self, error: &str) {
        Queue::clear();
        self.report = Report::update(|report| {
            report.problem = Some(error.to_owned());
            report.failures = report.failures.saturating_add(1);
        });
        Listing::update(|listing| {
            if listing.loading {
                listing.add(Err(error.to_owned()));
            }
        });
    }

    /// Shows the result of a command at once, and sends it to Spotify in the background.
    fn change(&mut self, words: &[&str], apply: impl FnOnce(&mut Playback)) {
        let now = now_ms();
        self.report = Report::update(|report| {
            let progress = report.progress_ms(now);
            if let Some(playback) = &mut report.playback {
                playback.progress_ms = progress;
                report.fetched_at_ms = now;
                apply(playback);
            }
        });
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
        if !self.allows(command) {
            return;
        }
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

    /// Takes the keys that work in more than one view. `false` if it isn't one.
    fn common_key(&mut self, event: &KeyEvent) -> bool {
        let typing = self.screen.view == View::List && !matches!(self.screen.mode, Mode::Browse);
        if typing || event.ctrl || event.alt {
            return false;
        }
        let slept = match event.key.as_str() {
            "?" => {
                self.screen.help = true;
                self.screen.help_top = 0;
                None
            }
            "z" if self.screen.view != View::Lyrics => {
                let until = sleep::cycle();
                if until.is_some() {
                    self.start(&["sleep"]);
                }
                Some(until)
            }
            _ => return false,
        };
        // Like any other key, takes back what was armed.
        if self.screen.view == View::List {
            self.disarm();
            // The list has no line for the timer, so says it once.
            if let Some(until) = slept {
                let says = until.and_then(|_| sleep::minutes_left(now_ms()));
                let says = says.map_or_else(
                    || "Sleep timer off.".to_owned(),
                    |minutes| format!("Pausing in {minutes} min."),
                );
                Listing::update(|listing| listing.note = Some(says));
            }
        }
        true
    }

    fn key_in_list(&mut self, event: &KeyEvent) {
        match self.screen.mode {
            Mode::Edit(_) => self.edit_key(event),
            Mode::Filter => self.filter_key(event),
            Mode::Browse | Mode::Search => {
                let taken = self.tab_key(event)
                    || matches!(self.screen.mode, Mode::Browse)
                        && (self.view_key(event) || self.held_row_key(event));
                if !taken {
                    self.list_key(event);
                }
            }
        }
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
            daemon_args: self
                .shows_pictures
                .then(|| crate::install::PICTURES.to_owned())
                .into_iter()
                .collect(),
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
        if self.screen.help {
            return self.draw_help(frame);
        }
        match self.screen.view {
            View::Player => self.draw_player(frame),
            View::List if matches!(self.screen.mode, Mode::Edit(_)) => self.draw_edit(frame),
            View::List => self.draw_list(frame),
            View::Lyrics => self.draw_lyrics(frame),
        }
    }

    fn on_tick(&mut self, _elapsed_ms: u64) {
        if !self.logged_in || now_ms() < self.report.wait_until_ms {
            return;
        }
        match self.screen.view {
            View::Player => self.want_app(),
            View::Lyrics => self.want_lyrics(),
            View::List => {}
        }
        self.poll();
    }

    fn on_key(&mut self, event: KeyEvent) {
        if !self.logged_in {
            return;
        }
        if self.screen.help {
            return self.help_key(&event);
        }
        if self.common_key(&event) {
            return;
        }
        match self.screen.view {
            // The search box takes Ctrl and Alt, to edit text.
            View::List => self.key_in_list(&event),
            _ if event.ctrl || event.alt => {}
            View::Player => self.player_key(&event.key),
            View::Lyrics => self.lyrics_key(&event.key),
        }
    }

    fn on_paste(&mut self, text: &str) {
        if self.screen.view != View::List || self.screen.help {
            return;
        }
        let line = text.replace(['\r', '\n'], " ");
        match self.screen.mode {
            Mode::Browse => {}
            Mode::Search => self.screen.input.insert(&line),
            Mode::Filter => self.screen.filter.insert(&line),
            Mode::Edit(_) => self.edit_paste(text),
        }
    }

    fn on_mouse(&mut self, event: MouseEvent) {
        if !self.logged_in || self.screen.help {
            return;
        }
        match self.screen.view {
            View::Player => self.player_mouse(&event),
            View::List if matches!(self.screen.mode, Mode::Edit(_)) => self.edit_mouse(&event),
            View::List => self.list_mouse(&event),
            View::Lyrics => {}
        }
    }

    fn on_call_failed(&mut self, method: &str, error: &str) {
        // Rex starts the background processes for the block on Windows.
        if method == "rexkit.start" {
            self.start_failed(error);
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
    use crate::testing;

    #[test]
    fn nothing_waits_for_a_process_that_did_not_start() {
        let mut pane = testing::pane();
        pane.on_key(testing::key("b"));
        assert!(Listing::load().loading);
        pane.on_call_failed("rexkit.start", "nope");
        let listing = Listing::load();
        assert_eq!(
            (listing.loading, listing.problem.as_deref()),
            (false, Some("nope"))
        );
        testing::break_starting();
        pane.on_key(testing::key("Esc"));
        pane.on_key(testing::key("q"));
        assert!(!Listing::load().loading);
        assert!(testing::screen(&pane).contains("can't start"));
    }

    #[test]
    fn help_covers_the_view_until_closed() {
        let mut pane = testing::pane();
        pane.on_key(testing::key("?"));
        assert!(testing::screen(&pane).contains("Help"));
        pane.on_key(testing::key("b"));
        assert_eq!(testing::started().len(), 0);
        pane.on_key(testing::key("Esc"));
        pane.on_key(testing::key("z"));
        assert!(testing::screen(&pane).contains("Nothing is playing."));
        pane.on_key(testing::key("b"));
        for says in ["Pausing in 30 min.", "Pausing in 45 min."] {
            pane.on_key(testing::key("z"));
            assert_eq!(Listing::load().note.as_deref(), Some(says));
        }
        pane.on_key(testing::key("z"));
        pane.on_key(testing::key("z"));
        assert_eq!(Listing::load().note.as_deref(), Some("Sleep timer off."));
        pane.on_key(testing::key("/"));
        pane.on_key(testing::key("?"));
        pane.on_key(testing::key("z"));
        assert_eq!(pane.screen.input.text(), "?z");
    }

    #[test]
    fn a_new_playlist_is_named_and_made() {
        let mut pane = testing::pane();
        pane.on_key(testing::key("b"));
        pane.on_key(testing::key("c"));
        pane.on_paste("Mix");
        assert!(testing::screen(&pane).contains("Playlist name: "));
        pane.on_key(testing::key("Enter"));
        assert_eq!(testing::started()[1], ["create", "Mix"]);
        assert!(matches!(pane.screen.mode, Mode::Browse));
    }

    #[test]
    fn quick_presses_are_queued() {
        let mut pane = testing::pane();
        Report {
            playback: Some(Playback {
                volume: Some(50),
                ..Playback::default()
            }),
            ..Report::default()
        }
        .save();
        let mut pane_again = Spotify::load();
        pane_again.on_key(testing::key("Up"));
        pane_again.on_key(testing::key("Up"));
        pane.on_tick(1000);
        assert_eq!(testing::started(), [["queued"], ["queued"], ["poll"]]);
        assert_eq!(
            Queue::pop(),
            Some(vec!["volume".to_owned(), "70".to_owned()])
        );
        assert_eq!(Queue::pop(), None);
    }

    #[test]
    fn waits_longer_after_each_ask_without_an_answer() {
        let playback = Some(Playback {
            playing: true,
            ..Playback::default()
        });
        let after = |failures| {
            let report = Report {
                playback: playback.clone(),
                failures,
                ..Report::default()
            };
            due_at(&report, 100_000) - 100_000
        };
        assert_eq!((after(0), after(1), after(3)), (2000, 4000, 16_000));
        assert_eq!(after(200), IDLE_MS);
    }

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
