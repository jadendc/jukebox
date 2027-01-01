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

/// What is said of words that don't follow the music.
pub(crate) const UNTIMED: &str = "No synced lyrics";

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

    /// Whether there are words, but none with a time.
    pub(crate) fn untimed(&self) -> bool {
        !self.lines.is_empty() && self.lines.iter().all(|(at, _)| at.is_none())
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

/// The timed lines of a record, if it has any.
fn synced(record: &Value) -> Vec<(Option<u64>, String)> {
    let words = record["syncedLyrics"].as_str().unwrap_or_default();
    words.lines().filter_map(timed).collect()
}

/// The timed lines, or else the words without times.
fn lines(record: &Value) -> Vec<(Option<u64>, String)> {
    let synced = synced(record);
    if !synced.is_empty() {
        return synced;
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
    let exact = ask(&url)?;
    if let Some(record) = &exact {
        let timed = synced(record);
        if !timed.is_empty() || record["instrumental"].as_bool() == Some(true) {
            return Ok(timed);
        }
    }
    // Words without times come last: only once no copy of the song has them with times.
    let plain = exact.as_ref().map(lines).unwrap_or_default();
    match search(song) {
        Ok(found) if plain.is_empty() || found.iter().any(|line| line.0.is_some()) => Ok(found),
        Err(problem) if plain.is_empty() => Err(problem),
        _ => Ok(plain),
    }
}

/// What LRCLIB answers, or `None` where it has no such record.
fn ask(url: &str) -> Result<Option<Value>, String> {
    let agent = api::agent()?;
    let request = agent.get(url).set(
        "User-Agent",
        concat!("rexkit-jukebox/", env!("CARGO_PKG_VERSION")),
    );
    match request.call() {
        Ok(response) => response
            .into_json()
            .map(Some)
            .map_err(|err| err.to_string()),
        Err(ureq::Error::Status(404, _)) => Ok(None),
        Err(ureq::Error::Status(status, _)) => Err(format!("LRCLIB: HTTP {status}")),
        Err(err) => Err(err.to_string()),
    }
}

/// How far apart in seconds two lengths may be and still be taken for the same cut.
const SAME_CUT: f64 = 5.0;

/// The best of what LRCLIB's search finds, one with times before any without. Its exact answer wants the length within two seconds, and its copy of a song is often
/// longer or shorter than Spotify's. Its search doesn't, so that is asked after a miss. The times
/// of another cut are kept: they may run early or late, and that is better than none.
fn search(song: &Playback) -> Result<Vec<(Option<u64>, String)>, String> {
    let url = format!(
        "https://lrclib.net/api/search?track_name={}&artist_name={}",
        auth::encode(&song.title),
        auth::encode(&song.artist_name),
    );
    let found = ask(&url)?.unwrap_or_default();
    #[allow(clippy::cast_precision_loss)] // A song is a few thousand seconds at most.
    let seconds = (song.duration_ms / 1000) as f64;
    let same = |record: &Value, field: &str, ours: &str| {
        record[field]
            .as_str()
            .is_some_and(|theirs| theirs.to_lowercase() == ours.to_lowercase())
    };
    let off = |record: &Value| (record["duration"].as_f64().unwrap_or(0.0) - seconds).abs();
    let rank = |record: &Value| {
        let cut = off(record) > SAME_CUT;
        let untimed = synced(record).is_empty();
        (untimed, cut, !same(record, "albumName", &song.album))
    };
    let best = found
        .as_array()
        .into_iter()
        .flatten()
        .filter(|record| same(record, "trackName", &song.title))
        .filter(|record| {
            let theirs = record["artistName"].as_str().unwrap_or_default();
            theirs
                .to_lowercase()
                .contains(&song.artist_name.to_lowercase())
        })
        .filter(|record| !lines(record).is_empty())
        .min_by(|one, other| {
            let by_kind = rank(one).cmp(&rank(other));
            by_kind.then(off(one).total_cmp(&off(other)))
        });
    Ok(best.map_or_else(Vec::new, lines))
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
        let instrumental = r#"{"instrumental":true}"#;
        for replies in [
            &[(404, ""), (200, "[]")][..],
            &[(200, "{}"), (200, "[]")],
            &[(200, instrumental)],
        ] {
            for &(status, body) in replies {
                testing::reply(status, body);
            }
            fetch(&song());
            let lyrics = Lyrics::load();
            assert!(lyrics.has("song") && lyrics.lines.is_empty());
        }
    }

    #[test]
    fn a_song_of_another_length_is_searched_for() {
        assert!(set_enabled(true).is_ok());
        let record = |album: &str, duration: u32, words: &str| {
            format!(
                r#"{{"trackName":"a & b","artistName":"One, the First","albumName":"{album}",
                "duration":{duration},"syncedLyrics":"[00:01.00] {words}"}}"#
            )
        };
        let find = |found: &[String]| {
            testing::reply(404, "");
            testing::reply(200, &format!("[{}]", found.join(",")));
            fetch(&song());
            Lyrics::load().lines
        };
        // Another cut keeps its times. The same album counts before a closer length.
        let cuts = [record("X", 75, "near"), record("C", 90, "album")];
        assert_eq!(find(&cuts), [(Some(1000), "album".to_owned())]);
        // One that is about as long comes before one of the same album that isn't.
        let close = [record("C", 90, "album"), record("X", 63, "close")];
        assert_eq!(find(&close), [(Some(1000), "close".to_owned())]);
        let others = record("C", 61, "no").replace("a & b", "another");
        assert_eq!(find(&[others]), []);
        assert!(testing::requests()[1]
            .url
            .starts_with("https://lrclib.net/api/search?track_name=A%20%26%20B"));
    }

    #[test]
    fn words_without_times_come_last() {
        assert!(set_enabled(true).is_ok());
        let exact = r#"{"plainLyrics":"exact"}"#;
        let found = |fields: &str| {
            format!(
                r#"[{{"trackName":"A & B","artistName":"One, the First","duration":90,{fields}}}]"#
            )
        };
        let find = |status, body: &str| {
            testing::reply(200, exact);
            testing::reply(status, body);
            fetch(&song());
            Lyrics::load().lines
        };
        let timed = found(r#""syncedLyrics":"[00:01.00] timed""#);
        assert_eq!(find(200, &timed), [(Some(1000), "timed".to_owned())]);
        let plain = [(None, "exact".to_owned())];
        assert_eq!(find(200, &found(r#""plainLyrics":"other""#)), plain);
        assert_eq!(find(200, "[]"), plain);
        assert_eq!(find(500, ""), plain);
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
        testing::reply(200, "[]");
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
