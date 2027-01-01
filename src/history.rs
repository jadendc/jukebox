//! What was played, for the recap and for Last.fm. Nothing is asked of Spotify for it: it is told
//! what Soloist and the usual polls see, so plays made while nothing of Jukebox runs are missed,
//! save for those that the library's look at recently played brings in. Off until turned on, and
//! kept only on this computer.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{
    api::{clean, Found, Playback},
    lastfm, settings, store,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fs, io::Write};

const FILE: &str = "history.jsonl";
const NOW: &str = "history-now.json";
/// A song this short never counts.
const SHORTEST_MS: u64 = 30_000;
/// This much of a long song is enough.
const ENOUGH_MS: u64 = 4 * 60_000;
/// Two tellings of one song this close together are of one play.
const SAME_MS: u64 = 15 * 60_000;
const DAY_MS: u64 = 24 * 60 * 60_000;
/// The most of each that a recap names.
const TOP: usize = 20;

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Play {
    /// When it began.
    pub(crate) at_ms: u64,
    pub(crate) uri: String,
    pub(crate) title: String,
    pub(crate) artist: String,
    pub(crate) artist_uri: String,
    pub(crate) album: String,
    pub(crate) duration_ms: u64,
}

/// The song that is being heard.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Hearing {
    play: Play,
    /// How much of it was heard, as of `seen_ms`.
    heard_ms: u64,
    seen_ms: u64,
    progress_ms: u64,
    playing: bool,
    counted: bool,
}

/// What a telling brought.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct News {
    /// A song that began.
    pub(crate) began: Option<Play>,
    /// One that has now been heard enough to count.
    pub(crate) counted: Option<Play>,
}

fn enough(play: &Play, heard_ms: u64) -> bool {
    play.duration_ms > SHORTEST_MS && heard_ms >= (play.duration_ms / 2).min(ENOUGH_MS)
}

impl Hearing {
    /// Adds what was heard since the last telling, and counts the play once that is enough.
    fn hear(&mut self, now: u64) -> Option<Play> {
        if self.playing {
            // No further than its end, however long nothing was told.
            let left = self.play.duration_ms.saturating_sub(self.progress_ms);
            self.heard_ms += now.saturating_sub(self.seen_ms).min(left);
        }
        self.seen_ms = now;
        if self.counted || !enough(&self.play, self.heard_ms) {
            return None;
        }
        self.counted = true;
        Some(self.play.clone())
    }
}

fn play_of(playback: &Playback, now: u64) -> Play {
    Play {
        at_ms: now.saturating_sub(playback.progress_ms),
        uri: playback.uri.clone(),
        title: playback.title.clone(),
        artist: if playback.artist_name.is_empty() {
            playback.artist.clone()
        } else {
            playback.artist_name.clone()
        },
        artist_uri: playback.artist_uri.clone(),
        album: playback.album.clone(),
        duration_ms: playback.duration_ms,
    }
}

/// Follows the song from one telling to the next. Keeps those that count, where that is on.
pub(crate) fn observe(playback: &Playback, now: u64) -> News {
    let mut news = News::default();
    let keeps = settings::get().history;
    if !(keeps || lastfm::connected() && settings::get().scrobble) || playback.uri.is_empty() {
        return news;
    }
    let Some(_lock) = store::Lock::brief("history.lock") else {
        return news;
    };
    let mut hearing: Hearing = store::load(NOW).unwrap_or_default();
    news.counted = hearing.hear(now);
    // Back at its start after it counted, it is another play.
    let again = hearing.counted && playback.progress_ms + 5000 < hearing.progress_ms.min(10_000);
    let replayed = hearing.counted
        && hearing.progress_ms > playback.duration_ms / 2
        && playback.progress_ms < 5000;
    if hearing.play.uri != playback.uri || again || replayed {
        let play = play_of(playback, now);
        news.began = Some(play.clone());
        hearing = Hearing {
            play,
            seen_ms: now,
            ..Hearing::default()
        };
    }
    hearing.progress_ms = playback.progress_ms;
    hearing.playing = playback.playing;
    let _ = store::save(NOW, &hearing);
    if let Some(play) = news.counted.as_ref().filter(|_| keeps) {
        add(std::slice::from_ref(play));
    }
    news
}

fn add(plays: &[Play]) {
    let path = store::path(FILE);
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let mut lines = String::new();
    for play in plays {
        if let Ok(line) = serde_json::to_string(play) {
            lines.push_str(&line);
            lines.push('\n');
        }
    }
    let file = fs::OpenOptions::new().create(true).append(true).open(path);
    // A play that can't be written is left out.
    let _ = file.and_then(|mut file| file.write_all(lines.as_bytes()));
}

pub(crate) fn all() -> Vec<Play> {
    let text = fs::read_to_string(store::path(FILE)).unwrap_or_default();
    text.lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

pub(crate) fn erase() {
    let _ = fs::remove_file(store::path(FILE));
    let _ = fs::remove_file(store::path(NOW));
}

/// Milliseconds since 1970 of a time such as `2026-12-31T20:15:00.000Z`.
fn time_ms(text: &str) -> Option<u64> {
    let number = |from: usize, to: usize| text.get(from..to)?.parse::<u64>().ok();
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
    if !(1970..3000).contains(&year) || !(1..=12).contains(&month) {
        return None;
    }
    // Years that begin in March put the leap day last.
    let year = if month <= 2 { year - 1 } else { year };
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day.checked_sub(1)?;
    let days = year * 365 + year / 4 - year / 100 + year / 400 + of_year;
    // The days from the start of that count to 1970.
    let days = days.checked_sub(719_468)?;
    Some((((days * 24 + hour) * 60 + minute) * 60 + second) * 1000)
}

/// Brings in what an answer of `recently-played` has and the history hasn't.
pub(crate) fn backfill(body: &Value) {
    if !settings::get().history {
        return;
    }
    let Some(_lock) = store::Lock::brief("history.lock") else {
        return;
    };
    let kept = all();
    let mut missing = Vec::new();
    for item in body["items"].as_array().into_iter().flatten() {
        let track = &item["track"];
        let at = item["played_at"].as_str().and_then(time_ms);
        let (Some(uri), Some(at_ms)) = (track["uri"].as_str(), at) else {
            continue;
        };
        let known = |play: &Play| play.uri == uri && play.at_ms.abs_diff(at_ms) < SAME_MS;
        if kept.iter().any(known) {
            continue;
        }
        let text = |value: &Value| clean(value.as_str().unwrap_or_default());
        missing.push(Play {
            at_ms,
            uri: uri.to_owned(),
            title: text(&track["name"]),
            artist: text(&track["artists"][0]["name"]),
            artist_uri: text(&track["artists"][0]["uri"]),
            album: text(&track["album"]["name"]),
            duration_ms: track["duration_ms"].as_u64().unwrap_or_default(),
        });
    }
    add(&missing);
}

/// The `TOP` that were played most, by `key`, with how often. The first seen leads a tie.
fn top<'a>(plays: &'a [&Play], key: impl Fn(&Play) -> &str) -> Vec<(&'a Play, usize)> {
    let mut counted: Vec<(&Play, usize)> = Vec::new();
    for &play in plays {
        let name = key(play);
        if name.is_empty() {
            continue;
        }
        match counted.iter_mut().find(|(one, _)| key(one) == name) {
            Some((_, times)) => *times += 1,
            None => counted.push((play, 1)),
        }
    }
    counted.sort_by_key(|&(_, times)| std::cmp::Reverse(times));
    counted.truncate(TOP);
    counted
}

fn line(text: String) -> Found {
    Found {
        name: text,
        ..Found::default()
    }
}

/// The rows of a recap of the last `days`, or of all for zero.
pub(crate) fn recap(days: u64, now: u64) -> Vec<Found> {
    let since = if days == 0 {
        0
    } else {
        now.saturating_sub(days * DAY_MS)
    };
    let all = all();
    let plays: Vec<&Play> = all.iter().filter(|play| play.at_ms >= since).collect();
    if plays.is_empty() {
        let why = if settings::get().history {
            "Nothing was kept of this time yet."
        } else {
            "Turn on Listening history in the settings."
        };
        return vec![line(why.to_owned())];
    }
    let heard: u64 = plays.iter().map(|play| play.duration_ms).sum();
    let mut rows = vec![line(format!(
        "{} plays, about {} min",
        plays.len(),
        heard / 60_000
    ))];
    rows.push(line("Top songs".to_owned()));
    rows.extend(top(&plays, |play| &play.uri).into_iter().map(|(play, n)| {
        let kind = if play.uri.starts_with("spotify:episode:") {
            "episode"
        } else {
            "song"
        };
        Found {
            kind: kind.to_owned(),
            name: play.title.clone(),
            by: format!("{} · {n}×", play.artist),
            uri: play.uri.clone(),
            artist_uri: play.artist_uri.clone(),
            artist_name: play.artist.clone(),
            album: play.album.clone(),
            duration_ms: play.duration_ms,
            ..Found::default()
        }
    }));
    rows.push(line("Top artists".to_owned()));
    rows.extend(
        top(&plays, |play| &play.artist_uri)
            .into_iter()
            .map(|(play, n)| Found {
                kind: "artist".to_owned(),
                name: play.artist.clone(),
                by: format!("{n}×"),
                uri: play.artist_uri.clone(),
                ..Found::default()
            }),
    );
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    fn on() {
        testing::login();
        assert!(settings::update(|settings| settings.history = true).is_ok());
    }

    fn at(uri: &str, progress_ms: u64, playing: bool) -> Playback {
        Playback {
            uri: format!("spotify:track:{uri}"),
            title: uri.to_owned(),
            artist: "A".to_owned(),
            artist_uri: "spotify:artist:a".to_owned(),
            duration_ms: 100_000,
            progress_ms,
            playing,
            ..Playback::default()
        }
    }

    #[test]
    fn nothing_is_followed_while_it_is_off() {
        testing::login();
        assert_eq!(observe(&at("a", 0, true), 1000), News::default());
        assert_eq!(all(), []);
    }

    #[test]
    fn a_song_counts_once_half_of_it_was_heard() {
        on();
        assert!(observe(&at("a", 0, true), 1_000_000).began.is_some());
        // Paused, the time doesn't count.
        assert_eq!(observe(&at("a", 30_000, false), 1_030_000), News::default());
        assert_eq!(observe(&at("a", 30_000, true), 1_500_000), News::default());
        let news = observe(&at("a", 55_000, true), 1_525_000);
        assert!(news.counted.is_some());
        assert_eq!(observe(&at("a", 60_000, true), 1_530_000), News::default());
        // Skipped early, the next one doesn't count.
        assert!(observe(&at("b", 0, true), 1_540_000).began.is_some());
        assert!(observe(&at("c", 0, true), 1_550_000).counted.is_none());
        // Over again, it counts again.
        assert!(observe(&at("c", 90_000, true), 1_640_000).counted.is_some());
        assert!(observe(&at("c", 100, true), 1_660_000).began.is_some());
        let kept: Vec<String> = all().into_iter().map(|play| play.title).collect();
        assert_eq!(kept, ["a", "c"]);
        erase();
        assert_eq!(all(), []);
    }

    #[test]
    fn recently_played_fills_in_what_was_missed_once() {
        on();
        assert_eq!(time_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(time_ms("2024-03-01T00:00:01.5Z"), Some(1_709_251_201_000));
        assert_eq!(time_ms("soon"), None);
        let body = serde_json::json!({ "items": [
            { "played_at": "2024-03-01T00:00:00Z", "track": { "uri": "spotify:track:a",
              "name": "a", "duration_ms": 60_000,
              "artists": [{ "name": "A", "uri": "spotify:artist:a" }] } },
            { "played_at": "bad", "track": {} },
        ]});
        backfill(&body);
        backfill(&body);
        assert_eq!(all().len(), 1);
        let rows = recap(0, 0);
        let names: Vec<&str> = rows.iter().map(|row| row.name.as_str()).collect();
        assert_eq!(
            names,
            ["1 plays, about 1 min", "Top songs", "a", "Top artists", "A"]
        );
        let late = recap(7, 1_900_000_000_000);
        assert_eq!(late.len(), 1);
    }
}
