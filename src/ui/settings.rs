//! The settings page, in sections with a tab for each, so that little has to be scrolled.
//!
//! A section has its rows in `rows_of`. A setting's note shows only while it is chosen, except where
//! it says what an outside service gets.

use super::cells;
use super::{
    chrome::{accent_fill, clicked, on_text},
    lyric_settings::{self, Lyric},
    nav::{draw_page_header, over_back},
    recent, Spotify, View,
};
use crate::{
    cover, kept_lists, lastfm,
    presence::Status,
    settings::{self, Layout, Settings},
    sleep,
    soloist::Player,
    state::{Listing, UpNext},
    store::{self, now_ms},
    theme::THEMES,
};
use rexkit_block::{widgets::truncate, Frame, KeyEvent, MouseEvent, MouseKind, Style};
use serde::{Deserialize, Serialize};
use std::fs;

mod page;

/// From this height, the page has the keys under its title and room around the tabs.
const ROOMY: u16 = 10;
/// Where the values start.
const VALUE: u16 = 24;

/// A part of the settings.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Section {
    #[default]
    Looks,
    Playing,
    Lyrics,
    Unofficial,
    Sharing,
    More,
}

/// Each section, with its name in a wide pane and in a narrow one.
const SECTIONS: [(Section, &str, &str); 6] = [
    (Section::Looks, " Looks ", "Looks"),
    (Section::Playing, " Playing ", "Play"),
    (Section::Lyrics, " Lyrics ", "Lyrics"),
    (Section::Unofficial, " Unofficial ", "Extra"),
    (Section::Sharing, " Sharing ", "Share"),
    (Section::More, " More ", "More"),
];
/// Said over what Jukebox doesn't back.
const NOTICE: [&str; 4] = [
    "Jukebox does not endorse, support or back anything on this page. Spotify's Developer Terms and Policy may not allow these features, so each is off unless you turn it on.",
    "Turning one on is your own choice, at your own risk. Spotify may end your app's access.",
    "Any of them will be removed if Spotify asks.",
    "Jukebox is not affiliated with or endorsed by Spotify.",
];
/// From this width, the wide names all fit.
const WIDE_TABS: u16 = 60;

/// The rows of the tabs and of the first line under them.
const fn places(height: u16) -> (u16, u16) {
    if height >= ROOMY {
        (3, 5)
    } else {
        (2, 3)
    }
}

/// The tabs that show, each with its column. In a very narrow pane, starts late enough to show the
/// one that is on.
fn section_tabs(columns: u16, on: Section) -> Vec<(u16, &'static str, Section)> {
    let name = |&(section, wide, short): &(Section, &'static str, &'static str)| {
        (section, if columns < WIDE_TABS { short } else { wide })
    };
    let start = if columns < WIDE_TABS { 1 } else { 3 };
    let at = SECTIONS.iter().position(|one| one.0 == on).unwrap_or(0);
    let fits = |from: usize| {
        let names = SECTIONS[from..=at].iter().map(|one| cells(name(one).1) + 1);
        start + names.sum::<u16>() <= columns + 1
    };
    let first = (0..at).find(|&from| fits(from)).unwrap_or(at);
    let mut x = start;
    let mut tabs = Vec::new();
    for (section, label) in SECTIONS.iter().skip(first).map(name) {
        if x + cells(label) > columns + 1 {
            break;
        }
        tabs.push((x, label, section));
        x += cells(label) + 1;
    }
    tabs
}

pub(super) const COLORS: [(&str, &str); 7] = [
    ("amber", settings::ACCENT),
    ("green", "#1db954"),
    ("blue", "#3b9cff"),
    ("pink", "#ff5fa2"),
    ("purple", "#a78bfa"),
    ("red", "#ff5c5c"),
    ("white", "#ffffff"),
];
const STEPS: [i8; 4] = [1, 2, 5, 10];
const LOUDNESS: [&str; 5] = ["auto", "off", "quiet", "normal", "loud"];
/// Zero for no limit.
const CACHES: [u32; 5] = [500, 1000, 5000, 10_000, 0];
/// Minutes without music before Soloist is stopped. Zero for the usual ten.
const STOPS: [u32; 3] = [0, 2, 1];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Key {
    /// One of how the lyrics look.
    Lyric(Lyric),
    Dj,
    Stations,
    Scrobble,
    MusicBrainz,
    Wikipedia,
    Lyrics,
    Discord,
    ShareFile,
    ShareAlbum,
    ShareCover,
    ShareTime,
    ShareLink,
    SharePaused,
    Layout,
    Sidebar,
    Panel,
    Theme,
    Accent,
    Custom,
    FromCover,
    Background,
    Terminal,
    Contrast,
    BigTargets,
    Hints,
    Plain,
    Labels,
    Compact,
    Pictures,
    Step,
    Explicit,
    Recent,
    Forget,
    Player,
    Loudness,
    Exclusive,
    CacheSize,
    SoloistStop,
    TrueShuffle,
    History,
    Sleep,
    Fade,
    Reopen,
    LowPower,
    Popup,
    PaneTitle,
    Defaults,
}

/// A line of the page: each text with its column, style and the row it is of.
type Line = Vec<(u16, String, Style, usize)>;

/// A heading, or a setting that can be chosen.
pub(super) struct Row {
    key: Option<Key>,
    label: &'static str,
    value: String,
    notes: Vec<String>,
}

pub(super) fn row(key: Key, label: &'static str, value: impl Into<String>, notes: &[&str]) -> Row {
    Row {
        key: Some(key),
        label,
        value: value.into(),
        notes: notes.iter().map(|&note| note.to_owned()).collect(),
    }
}

pub(super) const fn heading(label: &'static str) -> Row {
    Row {
        key: None,
        label,
        value: String::new(),
        notes: Vec::new(),
    }
}

/// What can't be set on this page, and where it is set instead.
fn not_set_here(notes: Vec<String>) -> Row {
    Row {
        notes,
        ..heading("Not set here")
    }
}

pub(super) const fn switch(on: bool) -> &'static str {
    if on {
        "on"
    } else {
        "off"
    }
}

/// The one `by` places on from `now` in `all`, going around.
pub(super) fn turn<T: Copy + PartialEq>(all: &[T], now: T, by: isize) -> T {
    let at = all.iter().position(|&one| one == now).unwrap_or(0);
    let count = isize::try_from(all.len()).unwrap_or(1);
    let to = (isize::try_from(at).unwrap_or(0) + by).rem_euclid(count);
    all[to.unsigned_abs()]
}

/// Changes the setting `key` to the next of its values, or the one before.
fn change(settings: &mut Settings, key: Key, by: isize) {
    let flip = |on: &mut bool| *on = !*on;
    match key {
        Key::Lyric(key) => lyric_settings::change(&mut settings.lyric_look, key, by),
        Key::Layout => settings.layout = turn(&Layout::ALL, settings.layout, by),
        Key::Sidebar => flip(&mut settings.hide_side),
        Key::Panel => flip(&mut settings.hide_panel),
        Key::Dj => flip(&mut settings.dj),
        Key::Stations => flip(&mut settings.stations),
        Key::Scrobble => flip(&mut settings.scrobble),
        Key::MusicBrainz => flip(&mut settings.musicbrainz),
        Key::Wikipedia => flip(&mut settings.wikipedia),
        Key::Lyrics => flip(&mut settings.lyrics),
        Key::Discord => flip(&mut settings.share.discord),
        Key::ShareFile => flip(&mut settings.share.file),
        Key::ShareAlbum => flip(&mut settings.share.album),
        Key::ShareCover => flip(&mut settings.share.cover),
        Key::ShareTime => flip(&mut settings.share.time),
        Key::ShareLink => flip(&mut settings.share.link),
        Key::SharePaused => flip(&mut settings.share.paused),
        Key::Contrast => flip(&mut settings.high_contrast),
        Key::Terminal => flip(&mut settings.terminal_colors),
        Key::BigTargets => flip(&mut settings.big_targets),
        Key::Hints => flip(&mut settings.key_hints),
        Key::FromCover => flip(&mut settings.accent_from_cover),
        Key::Background => flip(&mut settings.fade_background),
        Key::Fade => flip(&mut settings.fade_on_sleep),
        Key::Exclusive => flip(&mut settings.exclusive),
        Key::TrueShuffle => flip(&mut settings.true_shuffle),
        Key::History => flip(&mut settings.history),
        Key::CacheSize => {
            settings.cache_mb = turn(&CACHES, settings.cache_limit(), by);
            settings.cache_unlimited = settings.cache_mb == 0;
        }
        Key::SoloistStop => {
            settings.soloist_stop_min = turn(&STOPS, settings.soloist_stop_min, by);
        }
        Key::Reopen => flip(&mut settings.reopen_off),
        Key::LowPower => flip(&mut settings.low_power),
        Key::Popup => flip(&mut settings.song_popup),
        Key::PaneTitle => flip(&mut settings.pane_title),
        Key::Theme => settings.set_theme(turn(&THEMES, settings.theme(), by)),
        Key::Plain => flip(&mut settings.plain),
        Key::Labels => flip(&mut settings.labels),
        Key::Compact => flip(&mut settings.compact),
        Key::Pictures => flip(&mut settings.pictures_off),
        Key::Explicit => flip(&mut settings.hide_explicit),
        Key::Recent => flip(&mut settings.recent_off),
        Key::Accent => {
            let colors = COLORS.map(|(_, color)| color);
            let now = settings.accent();
            let now = colors.into_iter().find(|&color| color == now);
            settings.set_accent(turn(&colors, now.unwrap_or(""), by));
        }
        Key::Step => settings.set_volume_step(turn(&STEPS, settings.volume_step(), by)),
        Key::Player => settings.player = turn(&[Player::App, Player::Soloist], settings.player, by),
        Key::Loudness => {
            let now = LOUDNESS.into_iter().find(|&one| one == settings.normalize);
            let to = turn(&LOUDNESS, now.unwrap_or("auto"), by);
            to.clone_into(&mut settings.normalize);
        }
        // Not kept in the settings.
        Key::Custom | Key::Sleep | Key::Defaults | Key::Forget => {}
    }
}

/// How many of the rows can be chosen: all but the headings.
fn choosable(rows: &[Row]) -> usize {
    rows.iter().filter(|row| row.key.is_some()).count()
}

/// Has every list read anew, as what they hold has changed.
fn forget_lists() {
    kept_lists::forget();
    Listing::update(|listing| listing.source = None);
    UpNext::default().save();
    let _ = fs::remove_file(store::path("places.json"));
}

impl Spotify {
    fn looks_rows(&self) -> Vec<Row> {
        let now = settings::get();
        let accent = now.accent();
        let color = COLORS.iter().find(|(_, color)| *color == accent);
        let color = color.map_or("custom", |(name, _)| name);
        // A theme's own has no name among the presets.
        let color = if now.chose_accent() || color != "custom" {
            color
        } else {
            "the theme's"
        };
        let typed = &self.screen.hex;
        let custom = if typed.is_empty() { &accent } else { typed };
        vec![
            heading("Appearance"),
            row(Key::Layout, "Layout", now.layout.name(), &["Classic is one column, as before."]),
            row(Key::Theme, "Theme", now.theme().name(), &["Each paints the whole pane."]),
            row(Key::Accent, "Accent color", color, &[]),
            row(Key::Custom, "Custom color", custom.as_str(), &["Type six hex digits."]),
            row(Key::FromCover, "Color from cover", switch(now.accent_from_cover), &["The accent color follows what plays."]),
            row(Key::Background, "Fading background", switch(now.fade_background), &["The pane takes the cover's color, fading between songs."]),
            heading("Readability"),
            row(Key::Terminal, "Terminal colors", switch(now.terminal_colors), &["No colors but your terminal's, and the covers'. Theme and accent are left out."]),
            row(Key::Contrast, "High contrast", switch(now.high_contrast), &["White on black, and no dim text."]),
            row(Key::Plain, "Plain symbols", switch(now.plain), &["ASCII in place of special glyphs."]),
            row(Key::Labels, "Words on buttons", switch(now.labels), &[]),
            row(Key::Compact, "Compact rows", switch(now.compact), &["One line each, without covers. The compact layout always does."]),
            row(Key::BigTargets, "Bigger click targets", switch(now.big_targets), &["Room between rows, and a click beside or below a button counts."]),
            row(Key::Hints, "Key hints", switch(now.key_hints), &["The keys that work where you are, along the bottom."]),
            heading("Pictures and panels"),
            row(Key::Pictures, "Pictures", switch(cover::pictures()), &["Real pictures where Rex can show them."]),
            row(Key::Sidebar, "Sidebar", switch(!now.hide_side), &["In wide panes, not in classic. Key B."]),
            row(Key::Panel, "Now-playing panel", switch(!now.hide_panel), &["In the widest panes, spotify-like only. Key N."]),
        ]
    }

    fn playing_rows(&self) -> Vec<Row> {
        let now = settings::get();
        let sleeps = sleep::minutes_left(now_ms())
            .map(|minutes| format!("{minutes} min left"))
            .or_else(|| sleep::ending(now_ms()).map(|end| format!("end of {end}")));
        let player = match now.player {
            Player::App => "Spotify app",
            Player::Soloist => "Soloist",
        };
        // What the pane was opened with counts over the setting.
        let overridden: Vec<&str> = match self.screen.player {
            Some(Player::App) => vec!["But this pane was opened with the Spotify app."],
            Some(Player::Soloist) => vec!["But this pane was opened with Soloist."],
            None => Vec::new(),
        };
        let loudness = if now.normalize.is_empty() {
            "auto"
        } else {
            &now.normalize
        };
        let playing = self.report.playback.as_ref();
        let mut about = vec![
            "Audio quality: Soloist has no setting for it. Choose it in a Spotify app, under the device's quality settings.".to_owned(),
        ];
        if let Some(quality) = playing.and_then(super::player::quality) {
            about.push(format!("Playing now: {quality}."));
        }
        vec![
            row(Key::Step, "Volume step", format!("{}%", now.volume_step()), &[]),
            row(
                Key::Explicit,
                "Hide explicit songs",
                switch(now.hide_explicit),
                &["Left out of lists, and skipped while Jukebox is open: a second or two may be heard, up to ten if started elsewhere. Spotify's own explicit filter, in its app, is the reliable block."],
            ),
            row(Key::Player, "Plays on", player, &overridden),
            row(
                Key::TrueShuffle,
                "True shuffle",
                switch(now.true_shuffle),
                &["The shuffle button of a list picks an order itself, of its first 1000 songs, and plays up to 500. Asks Spotify once for each 50 songs. The list is no longer what plays."],
            ),
            row(Key::Loudness, "Soloist loudness", loudness, &["From the next Soloist start."]),
            row(
                Key::Exclusive,
                "Soloist takes the output",
                switch(now.exclusive),
                &["Other programs may go silent while it plays. From the next Soloist start."],
            ),
            row(
                Key::CacheSize,
                "Soloist cache",
                if now.cache_limit() == 0 {
                    "no limit".to_owned()
                } else {
                    format!("{} MB", now.cache_limit())
                },
                &["From the next Soloist start."],
            ),
            row(
                Key::SoloistStop,
                "Stop Soloist when paused",
                match now.soloist_stop_min {
                    0 => "after 10 min".to_owned(),
                    minutes => format!("after {minutes} min"),
                },
                &["Sooner frees its memory, and playing again then takes longer to start."],
            ),
            row(
                Key::Sleep,
                "Sleep timer",
                sleeps.unwrap_or_else(|| "off".to_owned()),
                &[],
            ),
            row(
                Key::Fade,
                "Fade out on sleep",
                switch(now.fade_on_sleep),
                &["The volume goes down first, and comes back once paused."],
            ),
            not_set_here(about),
        ]
    }

    /// What Jukebox offers but doesn't back, under a notice that says so.
    fn unofficial_rows() -> Vec<Row> {
        let now = settings::get();
        let share = &now.share;
        let scrobbles: &[&str] = if lastfm::connected() {
            &["What you play goes to your Last.fm account."]
        } else {
            &["Needs an API account of yours. Run: rexkit-jukebox setup lastfm"]
        };
        let notice = Row {
            notes: NOTICE.iter().map(|&note| note.to_owned()).collect(),
            ..heading("Unofficial: at your own risk")
        };
        vec![
            notice,
            row(Key::Dj, "DJ", switch(now.dj), &["Starts Spotify's DJ, by a link that Spotify doesn't document."]),
            row(Key::Stations, "Saved stations", switch(now.stations), &["Saves and plays links to mixes, the daylist and radio."]),
            row(
                Key::Lyrics,
                "Lyrics (LRCLIB)",
                switch(now.lyrics),
                &["Gets title, artist, album and length. Spotify's Developer Policy doesn't allow it and may end your app's access."],
            ),
            row(
                Key::History,
                "Listening history",
                switch(now.history),
                &["Keeps what you play on this computer, for Your recap in the library. rexkit-jukebox history erase deletes it. Spotify's Developer Policy restricts listening statistics."],
            ),
            row(Key::Scrobble, "Last.fm scrobbling", switch(now.scrobble), scrobbles),
            row(
                Key::MusicBrainz,
                "MusicBrainz",
                switch(now.musicbrainz),
                &["Credits and artist facts. Gets a song's ISRC or title and artist, or an artist's Spotify address."],
            ),
            row(
                Key::Wikipedia,
                "Wikipedia",
                switch(now.wikipedia),
                &["Biographies, with MusicBrainz on. Wikidata and Wikipedia get the entry that MusicBrainz links to."],
            ),
            row(Key::Discord, "Discord status", switch(share.discord), &["Anyone who sees your profile sees what you hear. Stays while Jukebox or its player runs."]),
            row(Key::ShareFile, "Now-playing files", switch(share.file), &["nowplaying.txt and .json, for overlays, status bars and scripts."]),
        ]
    }

    fn sharing_rows() -> Vec<Row> {
        let share = &settings::get().share;
        let mut about = Vec::new();
        if share.app.is_empty() {
            about.push("Discord needs an application of yours, whose name it shows. Make one at discord.com/developers, then run: rexkit-jukebox discord <application ID>".to_owned());
        }
        if let Some(problem) = Status::load().problem.filter(|_| share.on()) {
            about.push(problem);
        }
        let file = store::path("nowplaying.json");
        about.push(format!("The files are beside {}.", file.display()));
        vec![
            heading("Discord status and files are turned on under Unofficial"),
            heading("What is told"),
            row(Key::ShareAlbum, "Album name", switch(share.album), &[]),
            row(Key::ShareCover, "Cover picture", switch(share.cover), &[]),
            row(Key::ShareTime, "Time left", switch(share.time), &[]),
            row(
                Key::ShareLink,
                "Link to the song",
                switch(share.link),
                &["Discord shows its button to others, not to you."],
            ),
            row(
                Key::SharePaused,
                "Also when paused",
                switch(share.paused),
                &[],
            ),
            not_set_here(about),
        ]
    }

    fn more_rows(&self) -> Vec<Row> {
        let now = settings::get();
        let restore = if self.screen.restoring {
            "press again to restore"
        } else {
            ""
        };
        vec![
            row(
                Key::Recent,
                "Recent searches",
                switch(!now.recent_off),
                &["The last ten, kept on this computer only."],
            ),
            row(
                Key::Forget,
                "Clear searches",
                format!("{} kept", recent::stored().len()),
                &[],
            ),
            row(
                Key::Reopen,
                "Reopen last screen",
                switch(!now.reopen_off),
                &[],
            ),
            row(Key::LowPower, "Low power mode", switch(now.low_power), &["Asks Spotify less often and shows no small covers. What other devices change shows later."]),
            row(Key::Popup, "Song change popup", switch(now.song_popup), &["A notification of your computer's, while Jukebox is open."]),
            row(
                Key::PaneTitle,
                "Song in pane title",
                switch(now.pane_title),
                &["The pane is named after what plays."],
            ),
            row(
                Key::Defaults,
                "Restore defaults",
                restore,
                &["You stay logged in."],
            ),
            not_set_here(vec![
                "Font size and screen readers are your terminal's: a pane can't set them.".to_owned(),
            ]),
            Row {
                notes: vec![concat!("Jukebox ", env!("CARGO_PKG_VERSION")).to_owned()],
                ..heading("Version")
            },
        ]
    }

    fn rows_of(&self, section: Section) -> Vec<Row> {
        match section {
            Section::Looks => self.looks_rows(),
            Section::Playing => self.playing_rows(),
            Section::Lyrics => Self::lyric_rows(),
            Section::Unofficial => Self::unofficial_rows(),
            Section::Sharing => Self::sharing_rows(),
            Section::More => self.more_rows(),
        }
    }

    fn setting_rows(&self) -> Vec<Row> {
        self.rows_of(self.screen.section)
    }

    /// The lines of the page, each with its column, text, style and row, and the chosen row's lines.
    fn setting_lines(&self, columns: u16) -> (Vec<Line>, (usize, usize)) {
        let dim = Style::plain().dim();
        let room = usize::from(columns.saturating_sub(6)).max(1);
        let big = settings::get().big_targets;
        let accented = Style::plain().fg(super::accent());
        // What there is to know is said before any of it is chosen.
        let all_notes = self.screen.section == Section::Unofficial;
        let mut lines = Vec::new();
        let mut chosen = (0, 0);
        for (at, one) in self.setting_rows().into_iter().enumerate() {
            let from = lines.len();
            let picked = one.key.is_some() && self.picked_setting() == one.key;
            match one.key {
                None => {
                    if at > 0 {
                        lines.push(Vec::new());
                    }
                    lines.push(vec![(3, one.label.to_owned(), Style::plain().bold(), at)]);
                }
                Some(key) => {
                    let label = if picked {
                        accent_fill()
                    } else {
                        Style::plain()
                    };
                    let after = super::cells(one.label) + 7;
                    // Never against a label that reaches that far.
                    let x = if columns >= VALUE + 16 {
                        VALUE.max(after - 1)
                    } else {
                        after
                    };
                    // A color of the lyrics shows what is being typed for it.
                    let typed = &self.screen.hex;
                    let typing = picked && matches!(key, Key::Lyric(_)) && !typed.is_empty();
                    let value = if typing {
                        typed.clone()
                    } else if key == Key::Accent {
                        format!("‹ {} ›", one.value)
                    } else {
                        one.value
                    };
                    lines.push(vec![
                        (5, one.label.to_owned(), label, at),
                        (x, value, accented.clone(), at),
                    ]);
                    if key == Key::Custom {
                        // What the color looks like, with text on it and as text.
                        lines.push(vec![
                            (7, " Play ".to_owned(), accent_fill(), at),
                            (14, "━━━●───".to_owned(), accented.clone(), at),
                        ]);
                    }
                }
            }
            let indent = if one.key.is_some() { 7 } else { 3 };
            let noted = picked || all_notes || one.key.is_none();
            for note in one.notes.iter().filter(|_| noted) {
                for part in super::info::lines(note, room.saturating_sub(indent - 3)) {
                    let x = u16::try_from(indent).unwrap_or(3);
                    lines.push(vec![(x, part, dim.clone(), at)]);
                }
            }
            if picked {
                chosen = (from, lines.len());
            }
            if big && one.key.is_some() {
                // Its own, so that a click on it counts.
                lines.push(vec![(1, String::new(), Style::plain(), at)]);
            }
        }
        (lines, chosen)
    }

    pub(super) fn picked_setting(&self) -> Option<Key> {
        let mut keys = self.setting_rows().into_iter().filter_map(|row| row.key);
        keys.nth(self.screen.setting)
    }

    /// The first line that shows, so that the chosen setting does.
    fn settings_top(height: u16, (from, to): (usize, usize)) -> usize {
        let room = usize::from((height + 1).saturating_sub(places(height).1));
        // The first one keeps its heading.
        to.saturating_sub(room).min(from)
    }

    pub(super) fn open_settings(&mut self) {
        if self.screen.view == View::Settings {
            return;
        }
        self.forget_note();
        self.remember();
        self.screen.view = View::Settings;
        self.uncover();
        self.screen.setting = 0;
        self.screen.hex.clear();
        self.screen.restoring = false;
    }

    fn move_setting(&mut self, by: isize) {
        let count = choosable(&self.setting_rows());
        let to = self.screen.setting.saturating_add_signed(by);
        self.screen.setting = to.min(count.saturating_sub(1));
        self.screen.hex.clear();
        self.screen.restoring = false;
    }

    fn show_section(&mut self, section: Section) {
        self.screen.section = section;
        self.screen.setting = 0;
        self.move_setting(0);
    }

    /// The section `by` places on, going around.
    fn turn_section(&mut self, by: isize) {
        let all = SECTIONS.map(|one| one.0);
        self.show_section(turn(&all, self.screen.section, by));
    }

    fn save(&mut self, change: impl FnOnce(&mut Settings)) {
        if let Err(err) = settings::update(change) {
            self.report.problem = Some(err.to_string());
        }
    }

    fn choose_setting(&mut self, by: isize) {
        match self.picked_setting() {
            Some(Key::Sleep) => {
                if sleep::cycle() {
                    self.start(&["sleep"]);
                }
            }
            Some(Key::Forget) => recent::clear(),
            Some(Key::Defaults) => {
                let armed = self.screen.restoring;
                self.screen.restoring = !armed;
                if armed {
                    self.save(|settings| {
                        // The tour has been seen, whatever else is restored.
                        let tour_seen = settings.tour_seen;
                        *settings = Settings::default();
                        settings.tour_seen = tour_seen;
                    });
                    self.screen.hex.clear();
                }
            }
            Some(key) => {
                self.save(|settings| change(settings, key, by));
                if key == Key::Explicit {
                    forget_lists();
                }
            }
            None => {}
        }
        // A mode that takes all would hide this page, and restoring the defaults may choose one.
        self.uncover();
    }

    /// Takes a digit of a color that can be typed, and uses it as soon as it is whole.
    pub(super) fn type_color(&mut self, text: &str) {
        let Some(key) = self.picked_setting() else {
            return;
        };
        let takes = matches!(
            key,
            Key::Custom | Key::Lyric(Lyric::Current | Lyric::Other | Lyric::Background)
        );
        if !takes {
            return;
        }
        if let Some(color) = settings::color(text) {
            self.screen.hex = color;
        } else {
            for letter in text.chars().filter(char::is_ascii_hexdigit) {
                // A whole color starts anew.
                if self.screen.hex.len() >= 7 || self.screen.hex.is_empty() {
                    "#".clone_into(&mut self.screen.hex);
                }
                self.screen.hex.push(letter);
            }
        }
        // Part of a color changes nothing.
        let typed = self.screen.hex.clone();
        if settings::color(&typed).is_none() {
            return;
        }
        self.save(|settings| match key {
            Key::Lyric(key) => {
                lyric_settings::set_color(&mut settings.lyric_look, key, &typed);
            }
            _ => settings.set_accent(&typed),
        });
    }

    pub(super) fn settings_key(&mut self, event: &KeyEvent) {
        self.forget_note();
        let key = event.key.as_str();
        match key {
            "Esc" | "," => self.go_back(),
            "Tab" => self.turn_section(if event.shift { -1 } else { 1 }),
            "BackTab" => self.turn_section(-1),
            "Up" | "k" => self.move_setting(-1),
            "Down" | "j" => self.move_setting(1),
            "Enter" | "Space" | " " | "Right" => self.choose_setting(1),
            "Left" => self.choose_setting(-1),
            "Backspace" => {
                self.screen.hex.pop();
            }
            _ if key.chars().count() == 1 => self.type_color(key),
            _ => {}
        }
    }

    /// A click changes the setting that it is on, the right button the other way.
    pub(super) fn settings_mouse(&mut self, event: &MouseEvent) {
        match event.kind {
            MouseKind::ScrollUp => self.move_setting(-1),
            MouseKind::ScrollDown => self.move_setting(1),
            // In a short pane the tabs are where bigger targets would have the way back.
            MouseKind::Down if over_back(event) && event.y != places(self.body().1).0 => {
                self.go_back();
            }
            MouseKind::Down => {
                let (columns, height) = self.body();
                let paged = page::fits(columns, height);
                let (tabs, top) = places(height);
                let top = if paged { page::TOP } else { top };
                // The empty row under the tabs is theirs with bigger targets.
                let under = event.y == tabs + 1 && tabs + 1 < top;
                if paged {
                    if let Some(section) = page::section_at(event.x, event.y) {
                        self.show_section(section);
                        return;
                    }
                } else if event.y == tabs || under && settings::get().big_targets {
                    let shown = section_tabs(columns, self.screen.section);
                    if let Some(section) = clicked(&shown, event.x) {
                        self.show_section(section);
                    }
                    return;
                }
                let Some(row) = event.y.checked_sub(top) else {
                    return;
                };
                let (lines, at) = if paged {
                    let (lines, chosen) = self.page_lines(columns);
                    (lines, Self::page_top(height, chosen))
                } else {
                    let (lines, chosen) = self.setting_lines(columns);
                    (lines, Self::settings_top(height, chosen))
                };
                let at = at + usize::from(row);
                let Some(line) = lines.get(at) else {
                    return;
                };
                let Some(&(.., clicked)) = line.first() else {
                    return;
                };
                let rows = self.setting_rows();
                if rows[clicked].key.is_none() {
                    return;
                }
                // The page has switches and buttons to hit; the plain list, the name and value.
                let parts = if paged {
                    let control = line.get(1).filter(|_| line[0].1 == rows[clicked].label);
                    control.map_or(&[][..], std::slice::from_ref)
                } else {
                    &line[..]
                };
                let mut parts = parts.iter();
                let hit = parts.find(|(x, text, ..)| on_text(event.x, *x, text));
                if hit.is_none() && !settings::get().big_targets {
                    return;
                }
                // The arrow that points back goes back.
                let back = hit.is_some_and(|(x, text, ..)| {
                    text.trim_start().starts_with('‹') && (*x..*x + 3).contains(&event.x)
                });
                self.move_setting(0);
                self.screen.setting = choosable(&rows[..clicked]);
                let right = event.button.as_deref() == Some("right");
                self.choose_setting(if right || back { -1 } else { 1 });
            }
            _ => {}
        }
    }

    pub(super) fn draw_settings(&self, frame: &mut Frame) {
        let (tabs, first) = places(frame.height);
        let keys = if frame.height >= ROOMY {
            "esc back · tab section · up down choose · enter or left right change"
        } else {
            ""
        };
        draw_page_header(frame, "Settings", keys);
        if page::fits(frame.width, frame.height) {
            return self.draw_page(frame);
        }
        for (x, label, section) in section_tabs(frame.width, self.screen.section) {
            let style = if section == self.screen.section {
                accent_fill()
            } else {
                Style::plain().dim()
            };
            frame.print_styled(x, tabs, label, style);
        }
        let (lines, chosen) = self.setting_lines(frame.width);
        let top = Self::settings_top(frame.height, chosen);
        for (y, spans) in (first..=frame.height).zip(lines.into_iter().skip(top)) {
            for (x, text, style, _) in spans {
                let room = usize::from(frame.width.saturating_sub(x));
                frame.print_styled(x, y, truncate(&text, room), style);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{api::Found, api::Playback, lyrics, state::Report, testing};
    use rexkit_block::{MouseKind, RexBlock};

    fn pane() -> Spotify {
        let mut pane = testing::pane();
        Report::update(|report| {
            report.playback = Some(Playback {
                title: "So Long".to_owned(),
                artist: "Ann".to_owned(),
                playing: true,
                uri: "spotify:track:t".to_owned(),
                duration_ms: 100_000,
                volume: Some(50),
                ..Playback::default()
            });
            report.fetched_at_ms = u64::MAX / 2;
        });
        pane.report = Report::load();
        pane.on_resize(80, 60);
        pane
    }

    fn press(pane: &mut Spotify, keys: &[&str]) {
        for key in keys {
            pane.on_key(testing::key(key));
        }
    }

    /// Moves to the setting with `label`, in whichever section it is.
    fn choose(pane: &mut Spotify, label: &str) {
        let found = SECTIONS.iter().find_map(|&(section, ..)| {
            let rows = pane.rows_of(section);
            let mut keys = rows.iter().filter(|row| row.key.is_some());
            keys.position(|row| row.label == label)
                .map(|at| (section, at))
        });
        assert!(found.is_some(), "{label}");
        let (section, at) = found.unwrap_or_default();
        pane.screen.section = section;
        pane.screen.setting = at;
    }

    fn frame(pane: &Spotify) -> Frame {
        let mut frame = Frame::new(pane.size.0, pane.size.1);
        pane.render(&mut frame);
        frame
    }

    #[test]
    fn opens_from_a_key_and_a_link_and_goes_back_where_it_was() {
        let mut pane = pane();
        press(&mut pane, &[",", "Esc"]);
        assert_eq!(pane.screen.view, View::Player);
        press(&mut pane, &["b", ",", ","]);
        assert_eq!(pane.screen.view, View::List);
        // The button at the top right, and the way back.
        let mut pane = self::pane();
        let link = frame(&pane)
            .ops
            .into_iter()
            .find(|op| op.spans.iter().any(|span| span.text == " ⚙ "));
        let (x, y) = link.map_or((0, 0), |op| (op.x, op.y));
        pane.on_mouse(testing::mouse(MouseKind::Down, x, y));
        assert_eq!(pane.screen.view, View::Settings);
        pane.on_mouse(testing::mouse(MouseKind::Down, 4, 1));
        assert_eq!(pane.screen.view, View::Player);
    }

    #[test]
    fn keys_and_clicks_change_and_save_each_setting() {
        let mut pane = pane();
        press(&mut pane, &[","]);
        for label in [
            "MusicBrainz",
            "Wikipedia",
            "Lyrics (LRCLIB)",
            "High contrast",
        ] {
            choose(&mut pane, label);
            press(&mut pane, &["Enter"]);
        }
        for label in [
            "Plain symbols",
            "Words on buttons",
            "Compact rows",
            "Pictures",
        ] {
            choose(&mut pane, label);
            press(&mut pane, &["Space"]);
        }
        let now = settings::get();
        assert!(now.musicbrainz && now.wikipedia && now.lyrics && now.high_contrast);
        assert!(now.plain && now.labels && now.compact && now.pictures_off);
        assert!(lyrics::enabled() && !cover::pictures());
        choose(&mut pane, "Volume step");
        press(&mut pane, &["Right"]);
        assert_eq!(settings::get().volume_step(), 10);
        press(&mut pane, &["Left", "Left"]);
        assert_eq!(settings::get().volume_step(), 2);
        choose(&mut pane, "Plays on");
        press(&mut pane, &["Enter"]);
        assert_eq!(Player::saved(), Player::Soloist);
        choose(&mut pane, "Soloist loudness");
        press(&mut pane, &["Right"]);
        assert_eq!(settings::get().normalize, "off");
        choose(&mut pane, "Sleep timer");
        press(&mut pane, &["Enter"]);
        assert_eq!(
            testing::started().last().map(|words| words.join(" ")),
            Some("sleep".to_owned())
        );
        // A click changes what is on its line.
        press(&mut pane, &["Esc", ","]);
        choose(&mut pane, "MusicBrainz");
        let at = frame(&pane)
            .ops
            .into_iter()
            .find(|op| op.spans.iter().any(|span| span.text == "Wikipedia"));
        let y = at.map_or(0, |op| op.y);
        pane.on_mouse(testing::mouse(MouseKind::Down, 6, y));
        assert!(!settings::get().wikipedia);
        pane.on_mouse(testing::mouse(MouseKind::ScrollDown, 6, y));
        assert_eq!(pane.screen.setting, 7);
        pane.on_mouse(testing::mouse(MouseKind::ScrollUp, 6, y));
        assert_eq!(pane.screen.setting, 6);
        // A heading takes no click.
        pane.on_mouse(testing::mouse(MouseKind::Down, 6, places(60).1));
        assert_eq!(pane.screen.setting, 6);
    }

    #[test]
    fn a_color_is_a_preset_or_typed_and_text_on_it_reads() {
        let mut pane = pane();
        press(&mut pane, &[","]);
        choose(&mut pane, "Accent color");
        press(&mut pane, &["Right"]);
        assert_eq!(settings::get().accent(), "#1db954");
        press(&mut pane, &["Left", "Left"]);
        assert_eq!(settings::get().accent(), "#ffffff");
        assert_eq!(accent_fill().fg.as_deref(), Some("#000000"));
        choose(&mut pane, "Custom color");
        press(&mut pane, &["1", "0", "2", "0"]);
        assert_eq!(settings::get().accent(), "#ffffff");
        press(&mut pane, &["4", "0"]);
        assert_eq!(settings::get().accent(), "#102040");
        assert_eq!(accent_fill().fg.as_deref(), Some("#ffffff"));
        assert_eq!(accent_fill().bg.as_deref(), Some("#102040"));
        press(&mut pane, &["a", "Backspace"]);
        assert_eq!(pane.screen.hex, "#");
        pane.on_paste("#00FF00");
        assert_eq!(settings::get().accent(), "#00ff00");
        // It shows on the page before leaving it.
        assert!(frame(&pane)
            .ops
            .iter()
            .any(|op| op.spans.iter().any(|span| {
                span.style.as_ref().and_then(|style| style.bg.as_deref()) == Some("#00ff00")
            })));
    }

    #[test]
    fn restoring_defaults_takes_two_presses_and_keeps_the_login() {
        let mut pane = pane();
        assert!(settings::update(|now| now.plain = true).is_ok());
        press(&mut pane, &[","]);
        choose(&mut pane, "Restore defaults");
        press(&mut pane, &["Enter"]);
        assert!(settings::get().plain);
        assert!(testing::screen(&pane).contains("press again to restore"));
        press(&mut pane, &["k", "j", "Enter"]);
        assert!(settings::get().plain);
        press(&mut pane, &["Enter"]);
        assert_eq!(*settings::get(), Settings::default());
        assert!(crate::store::path("tokens.json").is_file());
    }

    #[test]
    fn plain_symbols_reach_the_volume_buttons() {
        let pane = pane();
        assert!(settings::update(|now| now.plain = true).is_ok());
        let shown = testing::screen_of(&pane, 80, 60);
        assert!(shown.contains("- 50% +") && !shown.contains('−'), "{shown}");
    }

    #[test]
    fn restoring_the_defaults_is_never_hidden_by_the_lyrics() {
        let mut pane = pane();
        assert!(settings::update(|now| {
            now.lyric_look.mode = settings::LyricMode::Strip;
        })
        .is_ok());
        // Room for a strip, and none for the usual side panel.
        pane.on_resize(70, 30);
        press(&mut pane, &[",", "l"]);
        choose(&mut pane, "Restore defaults");
        press(&mut pane, &["Enter", "Enter"]);
        assert!(!pane.screen.lyrics_open);
    }

    #[test]
    fn counts_the_searches_that_are_on_disk_while_they_are_off() {
        let pane = pane();
        recent::keep(&crate::api::Found {
            uri: "spotify:album:abc".to_owned(),
            ..Default::default()
        });
        assert!(settings::update(|now| now.recent_off = true).is_ok());
        let rows = pane.rows_of(Section::More);
        let row = rows.iter().find(|row| row.label == "Clear searches");
        assert_eq!(row.map(|row| row.value.as_str()), Some("1 kept"));
    }

    #[test]
    fn plain_and_high_contrast_change_every_view() {
        let mut pane = pane();
        pane.on_resize(80, 30);
        let text = |pane: &Spotify| testing::screen(pane);
        assert!(text(&pane).contains('▮') && text(&pane).contains('━'));
        assert!(settings::update(|now| {
            now.plain = true;
            now.high_contrast = true;
        })
        .is_ok());
        for keys in [&[][..], &["b"], &["Esc", ","]] {
            press(&mut pane, keys);
            let frame = frame(&pane);
            for span in frame.ops.iter().flat_map(|op| &op.spans) {
                assert!(
                    span.style.as_ref().is_none_or(|style| !style.dim),
                    "{}",
                    span.text
                );
                assert!(!span.text.contains(['▮', '━', '‹', '●']), "{}", span.text);
            }
        }
    }

    #[test]
    fn words_on_buttons_and_compact_rows() {
        let mut pane = pane();
        assert!(settings::update(|now| now.labels = true).is_ok());
        for columns in [80, 30] {
            pane.on_resize(columns, 30);
            let text = testing::screen(&pane);
            for word in ["prev", "next"] {
                assert!(text.contains(word), "{columns} {word}: {text}");
            }
        }
    }

    #[test]
    fn fits_short_and_narrow_panes() {
        let mut pane = pane();
        press(&mut pane, &[","]);
        pane.on_resize(30, 12);
        choose(&mut pane, "Recent searches");
        for _ in 0..30 {
            press(&mut pane, &["Down"]);
        }
        let shown = frame(&pane);
        assert!(testing::screen(&pane).contains("Restore defaults"));
        assert!(shown.ops.iter().all(|op| op.y < 12));
    }

    /// One event as Rex has it done: by a new process, which reads everything anew.
    fn process<T: Send + 'static>(
        state: &mut Option<serde_json::Value>,
        columns: u16,
        event: impl FnOnce(&mut Spotify) -> T + Send + 'static,
    ) -> T {
        let kept = state.clone();
        let (saved, result) = testing::elsewhere(move || {
            let mut pane = Spotify::load();
            pane.on_init(kept.or_else(|| Some(serde_json::json!({}))));
            pane.on_resize(columns, 60);
            let result = event(&mut pane);
            (pane.save_state(), result)
        })
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
        *state = saved.or_else(|| state.take());
        result
    }

    /// Presses enter on the setting `label` until `done`, on the page.
    fn set(label: &'static str, done: fn(&settings::Settings) -> bool) {
        process(&mut None, 80, move |pane| {
            press(pane, &[","]);
            choose(pane, label);
            for _ in 0..12 {
                if done(&settings::get()) {
                    break;
                }
                press(pane, &["Enter"]);
            }
            assert!(done(&settings::get()), "{label}");
        });
    }

    /// The frame of a new process, after `keys`.
    fn shown(columns: u16, keys: &'static [&'static str]) -> String {
        process(&mut None, columns, move |pane| {
            press(pane, keys);
            let mut frame = Frame::new(columns, 60);
            pane.render(&mut frame);
            serde_json::to_string(&frame.ops).unwrap_or_default()
        })
    }

    fn playing() {
        drop(pane());
    }

    #[test]
    fn soloists_output_and_cache_are_chosen_in_the_settings() {
        let mut chosen = Settings::default();
        change(&mut chosen, Key::Exclusive, 1);
        assert_eq!(chosen.cache_limit(), 1000);
        change(&mut chosen, Key::CacheSize, 1);
        assert_eq!((chosen.exclusive, chosen.cache_limit()), (true, 5000));
        change(&mut chosen, Key::CacheSize, -1);
        change(&mut chosen, Key::CacheSize, -1);
        change(&mut chosen, Key::CacheSize, -1);
        assert_eq!(chosen.cache_limit(), 0);
        assert!(chosen.cache_unlimited);
    }

    #[test]
    fn a_step_of_one_percent_moves_both_sliders_by_one() {
        playing();
        set("Volume step", |now| now.volume_step() == 1);
        let mut volume: i8 = 50;
        let now = || Report::load().playback.and_then(|now| now.volume);
        for (view, columns) in [("w", 80), ("w", 100), ("b", 60), ("b", 80), ("b", 120)] {
            let mut state = None;
            if view == "b" {
                process(&mut state, columns, |pane| press(pane, &["b"]));
            }
            if view == "w" {
                for (key, by) in [("+", 1), ("Up", 1), ("-", -1), ("Down", -1), ("+", 1)] {
                    process(&mut state, columns, move |pane| press(pane, &[key]));
                    volume += by;
                    assert_eq!(now(), Some(volume.unsigned_abs()), "{key} {columns}");
                }
            }
            for (kind, by) in [(MouseKind::ScrollUp, 1), (MouseKind::ScrollUp, 1)] {
                let drawn = process(&mut state, columns, move |pane| {
                    let slider = pane.slider(pane.screen.view != View::Player);
                    assert!(slider.is_some(), "a slider");
                    if let Some(slider) = slider {
                        pane.on_mouse(testing::mouse(kind, slider.x, slider.y));
                    }
                    testing::screen_of(pane, columns, 60)
                });
                volume += by;
                assert_eq!(now(), Some(volume.unsigned_abs()), "{view} {columns}");
                assert!(
                    drawn.contains(&format!("{volume}%")),
                    "{view} {columns} {drawn}"
                );
            }
        }
    }

    #[test]
    fn the_looks_take_effect_in_processes_started_after() {
        playing();
        let before = shown(100, &[]);
        assert!(
            before.contains("▮▮") && before.contains(r#""dim":true"#) && before.contains("#f5a623")
        );
        set("Accent color", |now| now.accent() != settings::ACCENT);
        assert!(!shown(100, &[]).contains("#f5a623"));
        process(&mut None, 80, |pane| {
            press(pane, &[","]);
            choose(pane, "Custom color");
            pane.on_paste("#123456");
        });
        assert!(shown(100, &[]).contains("#123456"));
        set("High contrast", |now| now.high_contrast);
        assert!(!shown(100, &[]).contains(r#""dim":true"#));
        set("Words on buttons", |now| now.labels);
        assert!(shown(100, &[]).contains("pause"));
        set("Plain symbols", |now| now.plain);
        assert!(!shown(100, &[]).contains('▮'));
        set("Compact rows", |now| now.compact);
        assert_eq!(process(&mut None, 100, |pane| pane.row_height()), 1);
        set("Pictures", |now| now.pictures_off);
        assert!(!process(&mut None, 80, |_| crate::cover::pictures()));
    }

    #[test]
    fn playing_settings_take_effect_in_processes_started_after() {
        playing();
        set("Plays on", |now| now.player == Player::Soloist);
        let started = process(&mut None, 80, |pane| {
            pane.start_playing(&["songs", "spotify:track:t"]);
            testing::started()
        });
        assert_eq!(started[0][0], crate::background::HERE);
        set("Soloist loudness", |now| now.normalize == "loud");
        let level = process(&mut None, 80, |_| settings::get().normalize.clone());
        assert_eq!(level, "loud");
        process(&mut None, 80, |pane| {
            press(pane, &[","]);
            choose(pane, "Sleep timer");
            press(pane, &["Enter"]);
        });
        assert!(process(&mut None, 80, |_| sleep::minutes_left(now_ms())).is_some());
        process(&mut None, 80, |pane| {
            press(pane, &[","]);
            choose(pane, "Restore defaults");
            press(pane, &["Enter"]);
        });
        // The first press only asks, and its pane remembers that.
        let mut state = None;
        for _ in 0..2 {
            process(&mut state, 80, |pane| {
                if pane.screen.view != View::Settings {
                    press(pane, &[","]);
                    choose(pane, "Restore defaults");
                }
                press(pane, &["Enter"]);
            });
        }
        assert_eq!(*settings::get(), settings::Settings::default());
    }

    #[test]
    fn outside_services_are_asked_only_once_switched_on() {
        playing();
        assert!(!process(&mut None, 80, |_| lyrics::enabled()));
        set("Lyrics (LRCLIB)", |now| now.lyrics);
        assert!(process(&mut None, 80, |_| lyrics::enabled()));
        set("MusicBrainz", |now| now.musicbrainz);
        set("Wikipedia", |now| now.wikipedia);
        let both = process(&mut None, 80, |_| {
            let now = settings::get();
            (now.musicbrainz, now.wikipedia)
        });
        assert_eq!(both, (true, true));
    }

    #[test]
    fn says_when_the_pane_was_opened_with_a_player_of_its_own() {
        let mut pane = pane();
        pane.on_options(serde_json::json!({ "player": "app" }));
        press(&mut pane, &[","]);
        choose(&mut pane, "Plays on");
        assert!(testing::screen_of(&pane, 80, 90).contains("this pane was opened with"));
    }

    /// The column and row of the text `says`.
    fn at(pane: &Spotify, says: &str) -> (u16, u16) {
        let found = frame(pane)
            .ops
            .into_iter()
            .find(|op| op.spans.iter().any(|span| span.text == says));
        assert!(found.is_some(), "{says}: {}", testing::screen(pane));
        found.map_or((0, 0), |op| (op.x, op.y))
    }

    #[test]
    fn each_section_has_a_tab_for_keys_and_clicks() {
        let mut pane = pane();
        press(&mut pane, &[",", "Down", "Tab"]);
        assert_eq!(
            (pane.screen.section, pane.screen.setting),
            (Section::Playing, 0)
        );
        press(&mut pane, &["BackTab", "BackTab"]);
        assert_eq!(pane.screen.section, Section::More);
        // Past sharing, to the one before.
        press(&mut pane, &["BackTab"]);
        assert_eq!(pane.screen.section, Section::Sharing);
        pane.on_key(KeyEvent {
            shift: true,
            ..testing::key("Tab")
        });
        assert_eq!(pane.screen.section, Section::Unofficial);
        // Its notes say what goes out, whichever row is chosen.
        let shown = testing::screen_of(&pane, 80, 60);
        assert!(shown.contains("ISRC") && shown.contains("Developer Policy"));
        let (x, y) = at(&pane, " Lyrics ");
        pane.on_mouse(testing::mouse(MouseKind::Down, x + 1, y));
        assert_eq!(pane.screen.section, Section::Lyrics);
        // Beside the tabs is nothing.
        pane.on_mouse(testing::mouse(MouseKind::Down, 70, y));
        assert_eq!(pane.screen.section, Section::Lyrics);
        // It comes back to the same one.
        press(&mut pane, &["Esc", ","]);
        assert_eq!(pane.screen.section, Section::Lyrics);
    }

    #[test]
    fn a_small_pane_keeps_the_tab_that_is_on_and_the_chosen_row() {
        let mut pane = pane();
        press(&mut pane, &[","]);
        pane.on_resize(20, 6);
        for _ in 0..5 {
            press(&mut pane, &["Tab"]);
        }
        let shown = testing::screen_of(&pane, 20, 6);
        assert!(
            shown.contains("More") && shown.contains("Recent"),
            "{shown}"
        );
        assert!(frame(&pane).ops.iter().all(|op| op.y <= 6));
        assert_eq!(section_tabs(80, Section::Looks).len(), 6);
        assert_eq!(section_tabs(30, Section::More).len(), 5);
    }

    #[test]
    fn what_was_added_is_offered_and_kept() {
        let pane = pane();
        let shown = SECTIONS.iter().flat_map(|one| pane.rows_of(one.0));
        let keys: Vec<Key> = shown.filter_map(|row| row.key).collect();
        let mut settings = Settings::default();
        let added = [
            Key::FromCover,
            Key::Fade,
            Key::Reopen,
            Key::LowPower,
            Key::Popup,
            Key::PaneTitle,
        ];
        for key in added {
            assert!(keys.contains(&key));
            change(&mut settings, key, 1);
        }
        assert!(settings.accent_from_cover && settings.fade_on_sleep && settings.reopen_off);
        assert!(settings.low_power && settings.song_popup && settings.pane_title);
    }

    #[test]
    fn themes_and_terminal_colors_are_chosen_here() {
        let mut pane = pane();
        press(&mut pane, &[","]);
        choose(&mut pane, "Theme");
        press(&mut pane, &["Left"]);
        assert_eq!(settings::get().theme().name(), "paper (light)");
        let shown = testing::screen_of(&pane, 80, 30);
        assert!(shown.contains("paper (light)") && shown.contains("the theme's"));
        choose(&mut pane, "Terminal colors");
        press(&mut pane, &["Enter"]);
        assert!(settings::get().terminal_colors);
        assert!(frame(&pane)
            .ops
            .iter()
            .flat_map(|op| &op.spans)
            .all(|span| {
                let style = span.style.clone().unwrap_or_default();
                style.fg.is_none() && style.bg.is_none()
            }));
    }

    #[test]
    fn bigger_targets_take_a_click_beside_or_below() {
        let mut pane = pane();
        press(&mut pane, &[","]);
        choose(&mut pane, "Bigger click targets");
        press(&mut pane, &["Enter"]);
        assert!(settings::get().big_targets);
        // The empty row under a setting is its own.
        let (x, y) = at(&pane, "Compact rows");
        pane.on_mouse(testing::mouse(MouseKind::Down, x, y + 1));
        assert!(settings::get().compact);
        // The right button goes the other way, and the row under the tabs is theirs.
        let (x, y) = at(&pane, " Playing ");
        pane.on_mouse(testing::mouse(MouseKind::Down, x, y + 1));
        assert_eq!(pane.screen.section, Section::Playing);
        let (x, y) = at(&pane, "Volume step");
        pane.on_mouse(MouseEvent {
            button: Some("right".to_owned()),
            ..testing::mouse(MouseKind::Down, x, y)
        });
        assert_eq!(settings::get().volume_step(), 2);
        // Back, from the row under the button.
        pane.on_mouse(testing::mouse(MouseKind::Down, 4, 2));
        assert_eq!(pane.screen.view, View::Player);
        // The row under the tabs, and beside one.
        let (x, y) = at(&pane, " Library ");
        pane.on_mouse(testing::mouse(MouseKind::Down, x, y + 1));
        assert_eq!(pane.screen.view, View::List);
    }

    #[test]
    fn restoring_the_defaults_keeps_the_tour_seen() {
        let mut pane = pane();
        assert!(settings::update(|now| now.tour_seen = true).is_ok());
        press(&mut pane, &[","]);
        choose(&mut pane, "Restore defaults");
        press(&mut pane, &["Enter", "Enter"]);
        assert!(settings::get().tour_seen);
    }

    #[test]
    fn bigger_targets_reach_rows_menus_and_buttons() {
        let mut pane = pane();
        assert!(settings::update(|now| now.big_targets = true).is_ok());
        // Rows of one line have an empty one between them, which is theirs.
        pane.on_resize(40, 30);
        pane.on_key(testing::key("b"));
        Listing::update(|listing| {
            listing.loading = false;
            listing.rows = ["One", "Two"]
                .map(|name| Found {
                    kind: "song".to_owned(),
                    name: name.to_owned(),
                    uri: format!("spotify:track:{name}"),
                    ..Found::default()
                })
                .to_vec();
        });
        let shown = frame(&pane);
        let row = |says: &str| {
            let found = shown
                .ops
                .iter()
                .find(|op| op.spans.iter().any(|span| span.text.starts_with(says)));
            found.map_or(0, |op| op.y)
        };
        assert_eq!(row("Two") - row("One"), 2);
        let under = row("One") + 1;
        pane.on_mouse(testing::mouse(MouseKind::Down, 6, under));
        assert!(testing::started().iter().any(|words| words[0] != "list"));
        // The menu of what plays is spaced too, and a click below a choice takes it.
        pane.on_key(testing::key("Esc"));
        pane.on_resize(80, 30);
        press(&mut pane, &["."]);
        let (x, y) = at(&pane, "Add to queue");
        pane.on_mouse(testing::mouse(MouseKind::Down, x, y + 1));
        assert!(testing::started().iter().any(|words| words[0] == "queue"));
        // The second row of the player's buttons.
        press(&mut pane, &["Esc"]);
        pane.on_resize(80, 30);
        let (x, y) = at(&pane, "  ▮▮  ");
        pane.on_mouse(testing::mouse(MouseKind::Down, x + 1, y + 1));
        assert!(!pane.playing());
        // In a short pane the row under the tabs is the title's.
        pane.on_resize(80, 14);
        pane.on_mouse(testing::mouse(MouseKind::Down, 20, 2));
        assert_eq!(pane.screen.view, View::Player);
        // A bar of one line takes a click under it.
        pane.on_resize(50, 24);
        pane.on_key(testing::key("b"));
        let (x, y) = at(&pane, " ▸  ");
        pane.on_mouse(testing::mouse(MouseKind::Down, x + 1, y + 1));
        assert!(pane.playing());
    }
}
