//! "Hide explicit songs". Lists leave them out as they are read. Spotify can still start one from
//! a playlist, an album or its queue, so whoever reads what plays skips it.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{
    api::{self, Playback},
    auth, settings,
    store::{self, now_ms, Lock},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The most skipped one after another. Then the music is paused.
const MOST: u8 = 5;
/// For this long after it was skipped, Spotify may still name the same song.
const AGAIN_MS: u64 = 3000;
/// For this long after "previous", skipping goes backwards too.
const BACK_MS: u64 = 10_000;

#[derive(Debug, Default, Serialize, Deserialize)]
struct Skips {
    count: u8,
    uri: String,
    at_ms: u64,
    back_ms: u64,
}

fn update<T>(change: impl FnOnce(&mut Skips) -> T) -> T {
    let _lock = Lock::brief("skips.lock");
    let file = store::path("skips.json");
    let mut skips = store::read(&file).unwrap_or_default();
    let result = change(&mut skips);
    let _ = store::write(&file, &skips);
    result
}

/// Whether `item` of an answer of Spotify's is to be left out.
pub(crate) fn barred(item: &Value) -> bool {
    settings::get().hide_explicit && item["explicit"].as_bool() == Some(true)
}

/// Whether the song at `uri` is explicit, for the player that does not say. Asks once per song.
pub(crate) fn told(uri: &str) -> bool {
    if !settings::get().hide_explicit {
        return false;
    }
    let file = store::path("told.json");
    let kept: Option<(String, bool)> = store::read(&file);
    if let Some((_, explicit)) = kept.filter(|(known, _)| known == uri) {
        return explicit;
    }
    let Some((kind, id)) = uri
        .strip_prefix("spotify:")
        .and_then(|rest| rest.split_once(':'))
    else {
        return false;
    };
    let Ok(item) = api::get(&format!("{kind}s/{}", auth::encode(id))) else {
        return false;
    };
    let explicit = item["explicit"].as_bool().unwrap_or_default();
    let _ = store::write(&file, &(uri, explicit));
    explicit
}

/// Notes which way the user is going.
pub(crate) fn heading(command: &str) {
    if settings::get().hide_explicit && matches!(command, "next" | "previous") {
        let back = if command == "previous" { now_ms() } else { 0 };
        update(|skips| skips.back_ms = back);
    }
}

/// What to do about `song`, which plays, and what to say about it.
pub(crate) fn skip(song: &Playback) -> Option<(&'static str, &'static str)> {
    if !settings::get().hide_explicit || !song.playing {
        return None;
    }
    let now = now_ms();
    update(|skips| {
        if !song.explicit {
            skips.count = 0;
            return None;
        }
        let same = skips.uri == song.uri;
        if same && now < skips.at_ms + AGAIN_MS {
            return None;
        }
        if skips.count >= MOST {
            skips.count = 0;
            return Some(("pause", "Paused: several explicit songs in a row."));
        }
        skips.count += 1;
        skips.uri.clone_from(&song.uri);
        skips.at_ms = now;
        // Where "previous" only starts the same one again, there is nothing before it.
        let back = now < skips.back_ms + BACK_MS && !same;
        let way = if back { "previous" } else { "next" };
        Some((way, "Skipped an explicit song."))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    fn song(uri: &str, explicit: bool) -> Playback {
        Playback {
            uri: uri.to_owned(),
            explicit,
            playing: true,
            ..Playback::default()
        }
    }

    fn way(uri: &str) -> Option<&'static str> {
        skip(&song(uri, true)).map(|(way, _)| way)
    }

    #[test]
    fn skips_each_once_and_pauses_after_several_in_a_row() {
        testing::login();
        assert_eq!(way("a"), None);
        assert!(settings::update(|settings| settings.hide_explicit = true).is_ok());
        assert_eq!(way("a"), Some("next"));
        // Still named a moment later.
        assert_eq!(way("a"), None);
        for uri in ["b", "c", "d", "e"] {
            assert_eq!(way(uri), Some("next"));
        }
        assert_eq!(way("f"), Some("pause"));
        // A clean one starts the count anew, and a paused one is left alone.
        assert_eq!(way("g"), Some("next"));
        assert_eq!(skip(&song("h", false)), None);
        assert_eq!(
            skip(&Playback {
                playing: false,
                ..song("i", true)
            }),
            None
        );
    }

    #[test]
    fn asks_once_whether_a_song_of_soloists_is_explicit() {
        testing::login();
        assert!(!told("spotify:track:a"));
        assert!(settings::update(|settings| settings.hide_explicit = true).is_ok());
        testing::reply(200, r#"{"explicit":true}"#);
        assert!(told("spotify:track:a") && told("spotify:track:a"));
        assert_eq!(testing::requests().len(), 1);
        testing::reply(503, "");
        assert!(!told("spotify:episode:b") && !told("odd"));
    }

    #[test]
    fn goes_on_backwards_after_previous() {
        testing::login();
        assert!(settings::update(|settings| settings.hide_explicit = true).is_ok());
        heading("previous");
        assert_eq!(way("a"), Some("previous"));
        // The first of the list starts again, so there is only forwards.
        update(|skips| skips.at_ms = 0);
        assert_eq!(way("a"), Some("next"));
        heading("next");
        assert_eq!(way("b"), Some("next"));
    }
}
