//! The ready-made themes, and the one lookup of the colors that the pane is drawn in.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Theme {
    /// Amber, on warm black.
    #[cfg_attr(test, default)]
    Default,
    #[cfg_attr(not(test), default)]
    Spotify,
    Nord,
    Dracula,
    Gruvbox,
    /// For daylight.
    Paper,
    /// Black all over, for screens that switch black pixels off.
    Midnight,
    Mocha,
    TokyoNight,
    RosePine,
    Everforest,
    Ocean,
    Synthwave,
    Vinyl,
    Matrix,
    Sakura,
}

pub(crate) const THEMES: [Theme; 16] = [
    Theme::Default,
    Theme::Spotify,
    Theme::Nord,
    Theme::Dracula,
    Theme::Gruvbox,
    Theme::Midnight,
    Theme::Mocha,
    Theme::TokyoNight,
    Theme::RosePine,
    Theme::Everforest,
    Theme::Ocean,
    Theme::Synthwave,
    Theme::Vinyl,
    Theme::Matrix,
    Theme::Sakura,
    Theme::Paper,
];

/// Each as `#rrggbb`. `None` leaves it to the terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Palette {
    /// Unless the user chose an accent color of their own.
    pub(crate) accent: &'static str,
    pub(crate) text: Option<&'static str>,
    /// In place of dim text.
    pub(crate) muted: Option<&'static str>,
    pub(crate) background: Option<&'static str>,
    /// What shows between the panels, where the layout has them.
    pub(crate) canvas: Option<&'static str>,
    /// The buttons that don't stand out, and the words on them.
    pub(crate) button: &'static str,
    pub(crate) on_button: &'static str,
}

/// The accent color when no theme or color is chosen.
pub(crate) const ACCENT: &str = "#f5a623";

/// Most tests lay the pane out without panels, so in them amber paints nothing.
const PLAIN: Palette = Palette {
    accent: ACCENT,
    text: None,
    muted: None,
    background: None,
    canvas: None,
    button: "#4a4d55",
    on_button: "#ffffff",
};

const AMBER: Palette = painted([
    ACCENT, "#f4efe6", "#aaa296", "#141210", "#000000", "#2c2823", "#f4efe6",
]);

/// A theme that paints the whole pane, so that it reads on any terminal.
const fn painted(
    [accent, text, muted, background, canvas, button, on_button]: [&'static str; 7],
) -> Palette {
    Palette {
        accent,
        text: Some(text),
        muted: Some(muted),
        background: Some(background),
        canvas: Some(canvas),
        button,
        on_button,
    }
}

impl Theme {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Default => "amber",
            Self::Spotify => "Spotify",
            Self::Nord => "Nord",
            Self::Dracula => "Dracula",
            Self::Gruvbox => "Gruvbox",
            Self::Paper => "paper (light)",
            Self::Midnight => "midnight",
            Self::Mocha => "Catppuccin Mocha",
            Self::TokyoNight => "Tokyo Night",
            Self::RosePine => "Rosé Pine",
            Self::Everforest => "Everforest",
            Self::Ocean => "deep ocean",
            Self::Synthwave => "synthwave",
            Self::Vinyl => "vinyl",
            Self::Matrix => "matrix",
            Self::Sakura => "sakura (light)",
        }
    }

    pub(crate) const fn palette(self) -> Palette {
        match self {
            Self::Default if cfg!(test) => PLAIN,
            Self::Default => AMBER,
            Self::Spotify => painted([
                "#1ed760", "#ffffff", "#a7a7a7", "#121212", "#000000", "#2a2a2a", "#ffffff",
            ]),
            Self::Nord => painted([
                "#88c0d0", "#d8dee9", "#8f9bb3", "#2e3440", "#20242d", "#434c5e", "#eceff4",
            ]),
            Self::Dracula => painted([
                "#bd93f9", "#f8f8f2", "#8b93b8", "#282a36", "#191a21", "#44475a", "#f8f8f2",
            ]),
            Self::Gruvbox => painted([
                "#fabd2f", "#ebdbb2", "#a89984", "#282828", "#1a1a1a", "#504945", "#ebdbb2",
            ]),
            Self::Paper => painted([
                "#a85400", "#222222", "#666666", "#faf4e8", "#e6dcc6", "#ddd4c0", "#222222",
            ]),
            Self::Midnight => painted([
                "#1ed760", "#f2f2f2", "#8f8f8f", "#000000", "#000000", "#181818", "#f2f2f2",
            ]),
            Self::Mocha => painted([
                "#cba6f7", "#cdd6f4", "#a6adc8", "#1e1e2e", "#11111b", "#313244", "#cdd6f4",
            ]),
            Self::TokyoNight => painted([
                "#7aa2f7", "#c0caf5", "#8a92bd", "#1a1b26", "#101016", "#292e42", "#c0caf5",
            ]),
            Self::RosePine => painted([
                "#ebbcba", "#e0def4", "#908caa", "#191724", "#100f18", "#26233a", "#e0def4",
            ]),
            Self::Everforest => painted([
                "#a7c080", "#d3c6aa", "#9da9a0", "#2d353b", "#232a2e", "#3d484d", "#d3c6aa",
            ]),
            Self::Ocean => painted([
                "#4fd6be", "#d6e7f5", "#87a1b8", "#0f1c2e", "#08111d", "#1c3049", "#d6e7f5",
            ]),
            Self::Synthwave => painted([
                "#ff7edb", "#f8f0ff", "#a99fd0", "#241b35", "#150f22", "#3b2d5a", "#f8f0ff",
            ]),
            Self::Vinyl => painted([
                "#e8804c", "#f1e3d0", "#b09c86", "#221a15", "#140f0c", "#3a2d24", "#f1e3d0",
            ]),
            Self::Matrix => painted([
                "#39ff6a", "#b8f5c4", "#5fa870", "#07100a", "#020503", "#10271a", "#b8f5c4",
            ]),
            Self::Sakura => painted([
                "#b0285f", "#33202a", "#76596a", "#fdf1f4", "#f1dbe2", "#ebd0da", "#33202a",
            ]),
        }
    }
}

/// White on black, and nothing faint.
pub(crate) const fn high_contrast(accent: &'static str) -> Palette {
    painted([
        accent, "#ffffff", "#ffffff", "#000000", "#000000", "#ffffff", "#000000",
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How far `one` stands out from `other`, from 1 to 21, as WCAG counts it.
    fn contrast(one: &str, other: &str) -> f64 {
        let light = |color: &str| {
            let channel = |at: usize| {
                let byte = u8::from_str_radix(&color[at..at + 2], 16).unwrap_or(0);
                let part = f64::from(byte) / 255.0;
                ((part + 0.055) / 1.055).powf(2.4)
            };
            0.0722f64.mul_add(
                channel(5),
                0.2126f64.mul_add(channel(1), 0.7152 * channel(3)),
            )
        };
        let (a, b) = (light(one) + 0.05, light(other) + 0.05);
        a.max(b) / a.min(b)
    }

    #[test]
    fn every_painted_theme_can_be_read() {
        for theme in &THEMES {
            let palette = if *theme == Theme::Default {
                AMBER
            } else {
                theme.palette()
            };
            let ground = palette.background.unwrap_or_default();
            let (text, muted) = (palette.text, palette.muted);
            let name = theme.name();
            assert!(contrast(text.unwrap_or_default(), ground) >= 7.0, "{name}");
            assert!(contrast(muted.unwrap_or_default(), ground) >= 4.0, "{name}");
            assert!(contrast(palette.accent, ground) >= 3.0, "{name}");
            assert!(contrast(palette.on_button, palette.button) >= 4.5, "{name}");
        }
    }

    #[test]
    fn every_theme_but_amber_in_tests_paints_the_pane() {
        for (at, theme) in THEMES.into_iter().enumerate() {
            let palette = theme.palette();
            assert_eq!(palette.background.is_some(), at > 0, "{}", theme.name());
            assert_eq!(palette.canvas.is_some(), at > 0);
            assert_eq!(palette.text.is_some(), palette.muted.is_some());
            assert!(THEMES[at + 1..]
                .iter()
                .all(|one| one.name() != theme.name()));
        }
    }
}
