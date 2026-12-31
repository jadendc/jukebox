//! The ready-made themes, and the one lookup of the colors that the pane is drawn in.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Theme {
    /// Amber, on the terminal's own colors.
    #[cfg_attr(test, default)]
    Default,
    #[cfg_attr(not(test), default)]
    Spotify,
    Nord,
    Dracula,
    Gruvbox,
    /// For daylight.
    Paper,
}

pub(crate) const THEMES: [Theme; 6] = [
    Theme::Default,
    Theme::Spotify,
    Theme::Nord,
    Theme::Dracula,
    Theme::Gruvbox,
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

const PLAIN: Palette = Palette {
    accent: ACCENT,
    text: None,
    muted: None,
    background: None,
    canvas: None,
    button: "#4a4d55",
    on_button: "#ffffff",
};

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
        }
    }

    pub(crate) const fn palette(self) -> Palette {
        match self {
            Self::Default => PLAIN,
            Self::Spotify => painted([
                "#1ed760", "#ffffff", "#b3b3b3", "#121212", "#000000", "#2a2a2a", "#ffffff",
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

    #[test]
    fn every_theme_but_the_usual_paints_the_pane() {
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
