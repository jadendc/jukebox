//! What the user chose, in one file. The settings page and the commands read and write the same.
//!
//! It is read once in each process: Rex starts the block anew for every event, so a change applies
//! at once.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{
    soloist::Player,
    store::{self, Lock},
    theme::{self, Palette, Theme},
};
use serde::{Deserialize, Serialize};
use std::{cell::RefCell, io, rc::Rc};

pub(crate) use crate::{presence::Share, theme::ACCENT};
const VOLUME_STEP: i8 = 5;

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
// Each is a switch of its own.
#[allow(clippy::struct_excessive_bools)]
pub(crate) struct Settings {
    /// Hosts that aren't Spotify's are only asked when these are on.
    pub(crate) musicbrainz: bool,
    pub(crate) wikipedia: bool,
    pub(crate) lyrics: bool,
    /// `#rrggbb`, or empty.
    accent: String,
    /// The accent color follows the cover of what plays.
    pub(crate) accent_from_cover: bool,
    pub(crate) fade_background: bool,
    theme: Theme,
    /// No colors of Jukebox's own, so that the terminal's show.
    pub(crate) terminal_colors: bool,
    pub(crate) high_contrast: bool,
    /// Rows with room between them, and buttons that take a click beside them.
    pub(crate) big_targets: bool,
    /// The keys that work, along the bottom.
    pub(crate) key_hints: bool,
    pub(crate) low_power: bool,
    /// A notification when the song changes.
    pub(crate) song_popup: bool,
    /// The song in the title of the pane.
    pub(crate) pane_title: bool,
    pub(crate) fade_on_sleep: bool,
    /// The last screen comes back unless this is on.
    pub(crate) reopen_off: bool,
    /// The first-run tour was shown.
    pub(crate) tour_seen: bool,
    pub(crate) plain: bool,
    pub(crate) labels: bool,
    pub(crate) compact: bool,
    /// Each song of a playlist takes one line. Apart from `compact`, which makes its header small
    /// too.
    pub(crate) compact_rows: bool,
    pub(crate) pictures_off: bool,
    pub(crate) hide_explicit: bool,
    /// Zero for the usual.
    volume_step: i8,
    pub(crate) player: Player,
    /// Empty leaves it to Soloist.
    pub(crate) normalize: String,
    /// The output that Soloist plays on, by its WASAPI ID and its name. Empty for the system's.
    pub(crate) output_id: String,
    pub(crate) output_name: String,
    /// What is played is kept on this computer, for the recap.
    pub(crate) history: bool,
    /// Features that Jukebox doesn't back, as Spotify may not allow them: the DJ, playing lists
    /// that Spotify makes, and scrobbling.
    pub(crate) dj: bool,
    pub(crate) stations: bool,
    pub(crate) scrobble: bool,
    /// The shuffle button picks the order itself, and doesn't leave it to Spotify.
    pub(crate) true_shuffle: bool,
    /// Soloist takes the output for itself.
    pub(crate) exclusive: bool,
    /// The most megabytes that Soloist keeps, as chosen. Zero where none was: see `cache_limit`.
    pub(crate) cache_mb: u32,
    /// Chosen to keep all that Soloist plays. Apart from `cache_mb`, whose zero older files have
    /// without anything having been chosen.
    pub(crate) cache_unlimited: bool,
    /// Minutes without music before Soloist is stopped. Zero for the usual ten.
    pub(crate) soloist_stop_min: u32,
    pub(crate) lyric_look: LyricLook,
    pub(crate) share: Share,
    pub(crate) layout: Layout,
    pub(crate) hide_side: bool,
    pub(crate) hide_panel: bool,
    /// The sidebar shows covers only.
    pub(crate) fold_side: bool,
    /// Zero for the usual.
    pub(crate) side_width: u16,
    pub(crate) panel_width: u16,
    /// Searches are kept unless this is on, so that older files keep the default.
    pub(crate) recent_off: bool,
}

/// How the pane is laid out.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Layout {
    /// A library sidebar, the view, and a now-playing panel, as wide as they fit.
    #[cfg_attr(not(test), default)]
    Spotify,
    /// The same without the panel, with a line to a row.
    Compact,
    /// One column. The default in tests, which were written for it.
    #[cfg_attr(test, default)]
    Classic,
}

impl Layout {
    pub(crate) const ALL: [Self; 3] = [Self::Spotify, Self::Compact, Self::Classic];

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Spotify => "spotify-like",
            Self::Compact => "compact",
            Self::Classic => "classic",
        }
    }
}

/// Where the lyrics go.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum LyricMode {
    /// A panel at the right, beside the view.
    #[default]
    Side,
    /// All that is above the bar.
    Full,
    /// A few lines above the bar.
    Strip,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// How the lyrics look. A zero or an empty color stands for the usual, and what is read is held to
/// the limits, because the file can be edited by hand.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
// Each is a switch of its own.
#[allow(clippy::struct_excessive_bools)]
pub(crate) struct LyricLook {
    pub(crate) mode: LyricMode,
    /// Half-block letters.
    pub(crate) large: bool,
    pub(crate) bold: bool,
    pub(crate) italic: bool,
    pub(crate) align: Align,
    /// Empty rows between lines.
    spacing: u8,
    strip_lines: u8,
    panel_width: u16,
    current: String,
    other: String,
    background: String,
    /// In percent.
    opacity: u8,
}

/// The most empty rows between lines.
const SPACING: u8 = 2;
/// The least, the usual and the most.
const STRIP_LINES: (u8, u8, u8) = (1, 3, 8);
const PANEL_WIDTH: (u16, u16, u16) = (24, 34, 60);
const OPACITY: (u8, u8, u8) = (10, 100, 100);

/// `value` within the limits, or the usual for zero.
fn within<T: Ord + Default>(value: T, (least, usual, most): (T, T, T)) -> T {
    if value == T::default() {
        usual
    } else {
        value.clamp(least, most)
    }
}

/// Takes a color, or nothing to go back to the usual.
fn choose(kept: &mut String, text: &str) {
    if text.is_empty() {
        kept.clear();
    } else if let Some(color) = color(text) {
        *kept = color;
    }
}

impl LyricLook {
    pub(crate) fn spacing(&self) -> u8 {
        self.spacing.min(SPACING)
    }

    pub(crate) fn set_spacing(&mut self, rows: u8) {
        self.spacing = rows.min(SPACING);
    }

    pub(crate) fn strip_lines(&self) -> u8 {
        within(self.strip_lines, STRIP_LINES)
    }

    pub(crate) fn set_strip_lines(&mut self, lines: u8) {
        self.strip_lines = lines.clamp(STRIP_LINES.0, STRIP_LINES.2);
    }

    pub(crate) fn panel_width(&self) -> u16 {
        within(self.panel_width, PANEL_WIDTH)
    }

    pub(crate) fn set_panel_width(&mut self, columns: u16) {
        self.panel_width = columns.clamp(PANEL_WIDTH.0, PANEL_WIDTH.2);
    }

    pub(crate) fn opacity(&self) -> u8 {
        within(self.opacity, OPACITY)
    }

    pub(crate) fn set_opacity(&mut self, percent: u8) {
        self.opacity = percent.clamp(OPACITY.0, OPACITY.2);
    }

    /// The color of the line being sung. `None` for the accent color.
    pub(crate) fn current_color(&self) -> Option<String> {
        color(&self.current)
    }

    pub(crate) fn set_current_color(&mut self, text: &str) {
        choose(&mut self.current, text);
    }

    /// The color of the other lines. `None` for dim text.
    pub(crate) fn other_color(&self) -> Option<String> {
        color(&self.other)
    }

    pub(crate) fn set_other_color(&mut self, text: &str) {
        choose(&mut self.other, text);
    }

    /// `None` for the pane's own.
    pub(crate) fn background(&self) -> Option<String> {
        color(&self.background)
    }

    pub(crate) fn set_background(&mut self, text: &str) {
        choose(&mut self.background, text);
    }
}

/// The color in `text`, as `#rrggbb`, if it is one.
pub(crate) fn color(text: &str) -> Option<String> {
    let digits = text.trim().trim_start_matches('#');
    let hex = digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit());
    hex.then(|| format!("#{}", digits.to_ascii_lowercase()))
}

impl Settings {
    pub(crate) fn accent(&self) -> String {
        color(&self.accent).unwrap_or_else(|| self.theme.palette().accent.to_owned())
    }

    /// Whether the accent color is the user's own, and not the theme's.
    pub(crate) fn chose_accent(&self) -> bool {
        color(&self.accent).is_some()
    }

    /// Whether each row of songs takes one line, without a cover.
    pub(crate) fn one_line(&self) -> bool {
        self.compact || self.low_power || self.layout == Layout::Compact
    }

    pub(crate) const fn theme(&self) -> Theme {
        self.theme
    }

    /// Takes the theme's accent color with it.
    pub(crate) fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
        self.accent.clear();
    }

    /// The colors to draw in.
    pub(crate) const fn palette(&self) -> Palette {
        if self.high_contrast {
            theme::high_contrast(self.theme.palette().accent)
        } else {
            self.theme.palette()
        }
    }

    pub(crate) fn set_accent(&mut self, text: &str) {
        if let Some(color) = color(text) {
            self.accent = color;
        }
    }

    pub(crate) const fn volume_step(&self) -> i8 {
        if self.volume_step > 0 {
            self.volume_step
        } else {
            VOLUME_STEP
        }
    }

    pub(crate) const fn set_volume_step(&mut self, step: i8) {
        self.volume_step = step;
    }
}

/// What was chosen before there was one file, each in a file of its own.
fn from_before() -> Settings {
    Settings {
        lyrics: store::path("lyrics-on").is_file(),
        pictures_off: store::path("pictures-off").is_file(),
        player: store::load("player.json").unwrap_or_default(),
        normalize: store::load("normalize.json").unwrap_or_default(),
        ..Settings::default()
    }
}

/// As the file has it now, for a process that runs for long.
pub(crate) fn read() -> Settings {
    store::load("settings.json").unwrap_or_else(from_before)
}

thread_local! {
    static NOW: RefCell<Option<Rc<Settings>>> = const { RefCell::new(None) };
}

pub(crate) fn get() -> Rc<Settings> {
    NOW.with_borrow_mut(|now| Rc::clone(now.get_or_insert_with(|| Rc::new(read()))))
}

/// As chosen by now, for a process that runs for long: [`get`] reads them once.
pub(crate) fn fresh() -> Settings {
    read()
}

/// What Soloist keeps at most where nothing was chosen, in megabytes. Itself, it has no limit.
const CACHE_MB: u32 = 1000;

impl Settings {
    /// The most megabytes that Soloist is to keep, or zero for no limit.
    pub(crate) const fn cache_limit(&self) -> u32 {
        match (self.cache_unlimited, self.cache_mb) {
            (true, _) => 0,
            (false, 0) => CACHE_MB,
            (false, chosen) => chosen,
        }
    }
}

pub(crate) fn update(change: impl FnOnce(&mut Settings)) -> io::Result<()> {
    let _lock = Lock::brief("settings.lock");
    let mut settings = read();
    change(&mut settings);
    store::save("settings.json", &settings)?;
    NOW.set(Some(Rc::new(settings)));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    #[test]
    fn keeps_what_was_chosen_before() {
        testing::login();
        assert!(store::save("lyrics-on", &true).is_ok());
        assert!(store::save("pictures-off", &true).is_ok());
        assert!(store::save("normalize.json", &"loud").is_ok());
        assert!(Player::Soloist.save().is_ok());
        let now = get();
        assert!(now.lyrics && now.pictures_off && !now.musicbrainz && !now.wikipedia);
        assert_eq!(
            (now.player, now.normalize.as_str()),
            (Player::Soloist, "loud")
        );
        // Once saved, the old files count no more.
        assert!(update(|settings| settings.lyrics = false).is_ok());
        NOW.set(None);
        assert!(!get().lyrics && get().pictures_off);
    }

    #[test]
    fn holds_the_look_of_the_lyrics_to_its_limits() {
        let mut look = LyricLook::default();
        let sizes = |look: &LyricLook| {
            (
                look.spacing(),
                look.strip_lines(),
                look.panel_width(),
                look.opacity(),
            )
        };
        assert_eq!(sizes(&look), (0, 3, 34, 100));
        look.set_spacing(9);
        look.set_strip_lines(0);
        look.set_panel_width(1);
        look.set_opacity(0);
        assert_eq!(sizes(&look), (2, 1, 24, 10));
        // As a file edited by hand would say.
        let read: Result<LyricLook, _> = serde_json::from_str(
            r#"{"mode":"Strip","spacing":7,"strip_lines":99,"panel_width":999,"opacity":200}"#,
        );
        let read = read.unwrap_or_default();
        assert_eq!(read.mode, LyricMode::Strip);
        assert_eq!(sizes(&read), (2, 8, 60, 100));
        look.set_current_color("ABCDEF");
        look.set_other_color("#000000");
        look.set_background("123456");
        look.set_other_color("nope");
        let colors = [look.current_color(), look.other_color(), look.background()];
        assert_eq!(
            colors.map(Option::unwrap_or_default),
            ["#abcdef", "#000000", "#123456"]
        );
        look.set_current_color("");
        assert_eq!(look.current_color(), None);
    }

    #[test]
    fn an_older_file_keeps_the_defaults_of_what_is_new() {
        let read: Result<Settings, _> = serde_json::from_str(r#"{"lyrics":true,"plain":true}"#);
        let read = read.unwrap_or_default();
        assert!(read.lyrics && read.plain && !read.reopen_off && !read.tour_seen);
        assert_eq!(read.theme(), Theme::Default);
        assert_eq!(read.palette(), Theme::Default.palette());
    }

    #[test]
    fn a_theme_brings_its_accent_until_one_is_chosen() {
        let mut settings = Settings::default();
        settings.set_accent("#102030");
        settings.set_theme(Theme::Nord);
        assert!(!settings.chose_accent());
        assert_eq!(settings.accent(), "#88c0d0");
        settings.set_accent("#102030");
        assert_eq!(settings.accent(), "#102030");
        settings.high_contrast = true;
        assert_eq!(settings.palette().background, Some("#000000"));
    }

    #[test]
    fn takes_only_whole_colors() {
        assert_eq!(color("A1b2C3").as_deref(), Some("#a1b2c3"));
        assert_eq!(color(" #00ff00 ").as_deref(), Some("#00ff00"));
        for wrong in ["", "#12345", "#1234567", "green", "#gg0000", "#日本"] {
            assert_eq!(color(wrong), None, "{wrong}");
        }
        let mut settings = Settings::default();
        settings.set_accent("nope");
        assert_eq!(
            (settings.accent(), settings.volume_step()),
            (ACCENT.to_owned(), 5)
        );
    }
}
