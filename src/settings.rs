//! What the user chose, in one file. The settings page and the commands read and write the same.
//!
//! It is read once in each process: Rex starts the block anew for every event, so a change applies
//! at once.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{
    soloist::Player,
    store::{self, Lock},
};
use serde::{Deserialize, Serialize};
use std::{cell::RefCell, io, rc::Rc};

/// The accent color when none is chosen.
pub(crate) const ACCENT: &str = "#f5a623";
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
    pub(crate) high_contrast: bool,
    pub(crate) plain: bool,
    pub(crate) labels: bool,
    pub(crate) compact: bool,
    pub(crate) pictures_off: bool,
    pub(crate) hide_explicit: bool,
    /// Zero for the usual.
    volume_step: i8,
    pub(crate) player: Player,
    /// Empty leaves it to Soloist.
    pub(crate) normalize: String,
}

/// The color in `text`, as `#rrggbb`, if it is one.
pub(crate) fn color(text: &str) -> Option<String> {
    let digits = text.trim().trim_start_matches('#');
    let hex = digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit());
    hex.then(|| format!("#{}", digits.to_ascii_lowercase()))
}

impl Settings {
    pub(crate) fn accent(&self) -> String {
        color(&self.accent).unwrap_or_else(|| ACCENT.to_owned())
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
        player: store::read(&store::path("player.json")).unwrap_or_default(),
        normalize: store::read(&store::path("normalize.json")).unwrap_or_default(),
        ..Settings::default()
    }
}

fn read() -> Settings {
    store::read(&store::path("settings.json")).unwrap_or_else(from_before)
}

thread_local! {
    static NOW: RefCell<Option<Rc<Settings>>> = const { RefCell::new(None) };
}

pub(crate) fn get() -> Rc<Settings> {
    NOW.with_borrow_mut(|now| Rc::clone(now.get_or_insert_with(|| Rc::new(read()))))
}

pub(crate) fn update(change: impl FnOnce(&mut Settings)) -> io::Result<()> {
    let _lock = Lock::brief("settings.lock");
    let mut settings = read();
    change(&mut settings);
    store::write(&store::path("settings.json"), &settings)?;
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
        assert!(store::write(&store::path("lyrics-on"), &true).is_ok());
        assert!(store::write(&store::path("pictures-off"), &true).is_ok());
        assert!(store::write(&store::path("normalize.json"), &"loud").is_ok());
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
