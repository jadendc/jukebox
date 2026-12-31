//! Lyrics from [LRCLIB](https://lrclib.net). Spotify has no lyrics in its Web API.
//!
//! Off unless the user turns it on: Spotify's Developer Policy (III.5) doesn't allow showing lyrics
//! from another service with its music, and LRCLIB learns what is being played.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{
    api::{self, Playback},
    auth, settings, store,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;

/// The lyrics of the song that was last looked up.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Lyrics {
    /// The song's URI.
    pub(crate) uri: String,
    /// Each line, with when it is sung, in milliseconds, if LRCLIB knows that.
    pub(crate) lines: Vec<(Option<u64>, String)>,
    pub(crate) problem: Option<String>,
}

impl Lyrics {
    pub(crate) fn load() -> Self {
        store::load("lyrics.json").unwrap_or_default()
    }

    /// Whether this song was looked up and answered. A failure is tried again.
    pub(crate) fn has(&self, uri: &str) -> bool {
        self.uri == uri && self.problem.is_none()
    }

    /// The line being sung. `None` before the first one, and when the lines have no times.
    pub(crate) fn current(&self, progress_ms: u64) -> Option<usize> {
        self.lines
            .iter()
            .rposition(|(at, _)| at.is_some_and(|at| at <= progress_ms))
    }
}

pub(crate) fn enabled() -> bool {
    settings::get().lyrics
}

pub(crate) fn set_enabled(on: bool) -> std::io::Result<()> {
    settings::update(|settings| settings.lyrics = on)?;
    if !on {
        forget();
    }
    Ok(())
}

/// Drops the words that are kept.
pub(crate) fn forget() {
    let _ = fs::remove_file(store::path("lyrics.json"));
}

/// A line such as `[01:02.50] words`.
fn timed(line: &str) -> Option<(Option<u64>, String)> {
    let (time, words) = line.strip_prefix('[')?.split_once(']')?;
    let (minutes, seconds) = time.split_once(':')?;
    let (seconds, part) = seconds.split_once('.').unwrap_or((seconds, "0"));
    // `5` is half a second, `50` too.
    let millis: u64 = format!("{part:0<3}").get(..3)?.parse().ok()?;
    let at = minutes.parse::<u64>().ok()? * 60_000 + seconds.parse::<u64>().ok()? * 1000 + millis;
    Some((Some(at), api::clean(words.trim())))
}

fn lines(record: &Value) -> Vec<(Option<u64>, String)> {
    if let Some(synced) = record["syncedLyrics"].as_str() {
        return synced.lines().filter_map(timed).collect();
    }
    record["plainLyrics"]
        .as_str()
        .map(|plain| plain.lines().map(|line| (None, api::clean(line))).collect())
        .unwrap_or_default()
}

/// Episodes and chapters have no lyrics to look for.
fn spoken(song: &Playback) -> bool {
    song.uri.contains(":episode:") || song.uri.contains(":chapter:")
}

/// Whether enough of the song is known to ask about it. A song can show before its names and length
/// are here, and LRCLIB answers 400 without them.
pub(crate) fn ready(song: &Playback) -> bool {
    let named = !song.title.is_empty() && !song.artist_name.is_empty();
    spoken(song) || (named && song.duration_ms >= 1000)
}

fn look_up(song: &Playback) -> Result<Vec<(Option<u64>, String)>, String> {
    // LRCLIB takes no longer ones.
    if spoken(song) || song.duration_ms / 1000 > 3600 {
        return Ok(Vec::new());
    }
    let url = format!(
        "https://lrclib.net/api/get?track_name={}&artist_name={}&album_name={}&duration={}",
        auth::encode(&song.title),
        auth::encode(&song.artist_name),
        auth::encode(&song.album),
        song.duration_ms / 1000
    );
    let agent = api::agent()?;
    let request = agent.get(&url).set(
        "User-Agent",
        concat!("rexkit-jukebox/", env!("CARGO_PKG_VERSION")),
    );
    match request.call() {
        Ok(response) => {
            let record: Value = response.into_json().map_err(|err| err.to_string())?;
            Ok(lines(&record))
        }
        Err(ureq::Error::Status(404, _)) => Ok(Vec::new()),
        Err(ureq::Error::Status(status, _)) => Err(format!("LRCLIB: HTTP {status}")),
        Err(err) => Err(err.to_string()),
    }
}

/// Looks up the lyrics of a song, and saves them.
pub(crate) fn fetch(song: &Playback) {
    // What plays may have changed since this was asked for.
    if !enabled() || !ready(song) {
        return;
    }
    let (lines, problem) = match look_up(song) {
        Ok(lines) => (lines, None),
        Err(problem) => (Vec::new(), Some(problem)),
    };
    let lyrics = Lyrics {
        uri: song.uri.clone(),
        lines,
        problem,
    };
    let _ = store::save("lyrics.json", &lyrics);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    fn song() -> Playback {
        Playback {
            title: "A & B".to_owned(),
            artist: "One, the First, Two".to_owned(),
            artist_name: "One, the First".to_owned(),
            album: "C".to_owned(),
            uri: "song".to_owned(),
            duration_ms: 61_500,
            ..Playback::default()
        }
    }

    #[test]
    fn asks_nothing_until_the_song_is_known() {
        assert!(set_enabled(true).is_ok());
        let unnamed = Playback {
            artist_name: String::new(),
            ..song()
        };
        let untitled = Playback {
            title: String::new(),
            ..song()
        };
        let no_length = Playback {
            duration_ms: 0,
            ..song()
        };
        for early in [unnamed, untitled, no_length] {
            assert!(!ready(&early));
            fetch(&early);
        }
        assert_eq!(testing::requests().len(), 0);
        let episode = Playback {
            uri: "spotify:episode:1".to_owned(),
            artist_name: String::new(),
            ..song()
        };
        assert!(ready(&episode));
        assert_eq!(look_up(&episode), Ok(Vec::new()));
    }

    #[test]
    fn a_look_up_is_saved() {
        assert!(set_enabled(true).is_ok());
        testing::reply(200, r#"{"syncedLyrics":"[00:01.00] a","plainLyrics":"x"}"#);
        fetch(&song());
        let lyrics = Lyrics::load();
        assert!(lyrics.has("song"));
        assert_eq!(lyrics.lines, [(Some(1000), "a".to_owned())]);
        assert_eq!(
            testing::requests()[0].url,
            "https://lrclib.net/api/get?track_name=A%20%26%20B&artist_name=One%2C%20the%20First&album_name=C\
             &duration=61"
        );
    }

    #[test]
    fn a_song_without_lyrics_is_not_a_problem() {
        assert!(set_enabled(true).is_ok());
        for (status, body) in [(404, ""), (200, "{}")] {
            testing::reply(status, body);
            fetch(&song());
            let lyrics = Lyrics::load();
            assert!(lyrics.has("song") && lyrics.lines.is_empty());
        }
    }

    #[test]
    fn says_why_a_look_up_failed() {
        assert!(set_enabled(true).is_ok());
        let problem = || {
            fetch(&song());
            Lyrics::load().problem.unwrap_or_default()
        };
        testing::reply(500, "");
        assert_eq!(problem(), "LRCLIB: HTTP 500");
        testing::reply(200, "not JSON");
        assert_ne!(problem(), "");
        testing::reply_nothing();
        assert!(problem().contains("no network"));
    }

    #[test]
    fn nothing_is_asked_or_kept_while_off() {
        fetch(&song());
        assert!(testing::requests().is_empty());
        // Already off.
        assert!(set_enabled(false).is_ok());
        assert!(set_enabled(true).is_ok());
        testing::reply(404, "");
        fetch(&song());
        assert!(set_enabled(false).is_ok());
        assert!(!store::path("lyrics.json").exists());
    }

    #[test]
    fn says_when_it_cannot_be_turned_off() {
        // A folder can't be written as a file.
        assert!(fs::create_dir_all(store::path("settings.json")).is_ok());
        assert!(set_enabled(false).is_err());
    }

    #[test]
    fn reads_timed_lines() {
        assert_eq!(
            timed("[01:02.5] words"),
            Some((Some(62_500), "words".to_owned()))
        );
        assert_eq!(timed("[00:00.07]"), Some((Some(70), String::new())));
        assert_eq!(timed("[ar: someone]"), None);
    }

    #[test]
    fn a_failed_look_up_is_not_kept() {
        let mut lyrics = Lyrics {
            uri: "song".to_owned(),
            ..Lyrics::default()
        };
        assert!(lyrics.has("song"));
        lyrics.problem = Some("LRCLIB: HTTP 500".to_owned());
        assert!(!lyrics.has("song"));
    }

    #[test]
    fn lyrics_cannot_carry_escape_sequences() {
        let synced = serde_json::json!({ "syncedLyrics": "[00:01.00] a\u{1b}[2J" });
        assert_eq!(lines(&synced), [(Some(1000), "a[2J".to_owned())]);
        let plain = serde_json::json!({ "plainLyrics": "b\u{7}\nc" });
        assert_eq!(
            lines(&plain),
            [(None, "b".to_owned()), (None, "c".to_owned())]
        );
    }

    #[test]
    fn finds_the_line_being_sung() {
        let lyrics = Lyrics {
            lines: vec![(Some(1000), "a".to_owned()), (Some(2000), "b".to_owned())],
            ..Lyrics::default()
        };
        assert_eq!(lyrics.current(500), None);
        assert_eq!(lyrics.current(1500), Some(0));
        assert_eq!(lyrics.current(9000), Some(1));
    }
}
