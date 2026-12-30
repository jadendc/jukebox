//! Lyrics from [LRCLIB](https://lrclib.net). Spotify has no lyrics in its Web API.
//!
//! Off unless the user turns it on: Spotify's Developer Policy (III.5) doesn't allow showing lyrics
//! from another service with its music, and LRCLIB learns what is being played.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{
    api::{self, Playback},
    auth, store,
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
        store::read(&store::path("lyrics.json")).unwrap_or_default()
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
    store::path("lyrics-on").is_file()
}

pub(crate) fn set_enabled(on: bool) -> std::io::Result<()> {
    if on {
        store::write(&store::path("lyrics-on"), &true)
    } else {
        let _ = fs::remove_file(store::path("lyrics.json"));
        match fs::remove_file(store::path("lyrics-on")) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err),
            _ => Ok(()),
        }
    }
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

fn look_up(song: &Playback) -> Result<Vec<(Option<u64>, String)>, String> {
    let artist = song.artist.split(", ").next().unwrap_or_default();
    let url = format!(
        "https://lrclib.net/api/get?track_name={}&artist_name={}&album_name={}&duration={}",
        auth::encode(&song.title),
        auth::encode(artist),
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
    if !enabled() {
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
    let _ = store::write(&store::path("lyrics.json"), &lyrics);
}

#[cfg(test)]
mod tests {
    use super::*;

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
