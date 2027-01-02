//! The sleep timer: `sleep.json` says when to pause, and a background process waits for it.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{
    api::{self, Playback, Source},
    background, live, settings, soloist,
    state::Report,
    store::{self, now_ms},
    sys,
};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// The choices, after off: minutes, and then the end of the song or the album.
const STEPS: [u64; 4] = [15, 30, 45, 60];
const MINUTE_MS: u64 = 60_000;
/// How often to look at the clock. One long sleep would not count the time the computer is asleep.
const CHECK_MS: u64 = 3000;
/// A timer for an end is given up after this long, should its process be lost.
const GIVE_UP_MS: u64 = 12 * 60 * MINUTE_MS;
/// The longest without asking what plays, while waiting for an end: it may have been skipped.
const RECHECK_MS: u64 = 20_000;
/// This close to the end of a song, it is settled whether to stop there.
const CLOSE_MS: u64 = 8000;
/// The pause is sent this long before the end, as it takes a moment to arrive.
const EARLY_MS: u64 = 1000;
/// How long a fade takes, and in how many steps the volume goes down.
const FADE_MS: u64 = 8000;
const FADE_STEPS: u8 = 5;
/// How long a pause may take to be heard.
const SETTLE: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum End {
    Song,
    Album,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Timer {
    /// For an end, when to give up.
    until_ms: u64,
    /// What was chosen, so that the next press goes on from it.
    #[serde(default)]
    minutes: u64,
    #[serde(default)]
    end: Option<End>,
}

fn load() -> Timer {
    store::load("sleep.json").unwrap_or_default()
}

fn save(timer: Timer) {
    let _ = store::save("sleep.json", &timer);
}

/// Goes to the next of off, 15, 30, 45 and 60 minutes, the end of the song and of the album, and
/// writes `sleep.json`. `false` for off.
pub(crate) fn cycle() -> bool {
    let (now, timer) = (now_ms(), load());
    let on = timer.until_ms > now;
    let chosen = if on { timer.minutes } else { 0 };
    let end = match timer.end.filter(|_| on) {
        Some(End::Song) => Some(Some(End::Album)),
        Some(End::Album) => Some(None),
        None => None,
    };
    let minutes = STEPS.into_iter().find(|&step| step > chosen);
    let next = match (end, minutes) {
        (Some(end), _) => end.map(|end| (GIVE_UP_MS, 0, Some(end))),
        (None, Some(minutes)) => Some((minutes * MINUTE_MS, minutes, None)),
        (None, None) => Some((GIVE_UP_MS, 0, Some(End::Song))),
    };
    save(
        next.map_or_else(Timer::default, |(wait, minutes, end)| Timer {
            until_ms: now + wait,
            minutes,
            end,
        }),
    );
    next.is_some()
}

/// Minutes until the pause, rounded up, if the timer is one of minutes.
pub(crate) fn minutes_left(now_ms: u64) -> Option<u64> {
    let timer = load();
    let left = timer.until_ms.saturating_sub(now_ms);
    (left > 0 && timer.end.is_none()).then(|| left.div_ceil(MINUTE_MS))
}

/// What the timer waits for the end of, if it does.
pub(crate) fn ending(now_ms: u64) -> Option<&'static str> {
    let timer = load();
    let end = timer.end.filter(|_| timer.until_ms > now_ms)?;
    Some(match end {
        End::Song => "song",
        End::Album => "album",
    })
}

/// Sleeps until `until_ms`. `false` if `sleep.json` changed meanwhile.
fn wait(timer: Timer, until_ms: u64) -> bool {
    loop {
        let left = until_ms.saturating_sub(now_ms());
        if left == 0 {
            return load() == timer;
        }
        sys::sleep(Duration::from_millis(left.min(CHECK_MS)));
        if load() != timer {
            return false;
        }
    }
}

/// What plays. Where this computer plays, the listener has it already, and Spotify isn't asked.
fn heard() -> Result<Option<Playback>, api::Error> {
    if live::active() {
        let report = Report::load();
        let progress_ms = report.progress_ms(now_ms());
        if let Some(now) = report.playback {
            return Ok(Some(Playback { progress_ms, ..now }));
        }
    }
    api::playback()
}

/// Whether the song after `now` is of another album.
fn last_of_album(now: &Playback) -> bool {
    let next = |rows: &[api::Found]| {
        let next = rows.first();
        next.is_none_or(|next| next.album_uri != now.album_uri)
    };
    live::coming().map_or_else(
        || api::list(&Source::Queue, 0).is_ok_and(|page| next(&page.rows)),
        |coming| next(&coming.rows),
    )
}

/// Waits until the song, or the last one of its album, is about to end, with `fade_ms` left for
/// the fade. `false` if there is nothing to pause any more.
fn wait_for_end(timer: Timer, end: End, fade_ms: u64) -> bool {
    // The song and album last seen, and when that song ends.
    let mut seen: Option<(String, String, u64)> = None;
    while now_ms() < timer.until_ms {
        let now = match heard() {
            Ok(Some(now)) => now,
            Ok(None) => return false,
            Err(_) => {
                if !wait(timer, now_ms() + RECHECK_MS) {
                    return false;
                }
                continue;
            }
        };
        // It went on by itself before it could be stopped. A skip is not that.
        let over = seen.take().is_some_and(|(uri, album, ends)| {
            let other = match end {
                End::Song => uri != now.uri,
                End::Album => album != now.album_uri,
            };
            other && now_ms() + CLOSE_MS >= ends
        });
        if over {
            return load() == timer;
        }
        let left = now.duration_ms.saturating_sub(now.progress_ms);
        let ends = now_ms() + left;
        let close = CLOSE_MS + fade_ms;
        let next = if !now.playing {
            now_ms() + RECHECK_MS
        } else if left > close {
            now_ms() + (left - close).min(RECHECK_MS)
        } else if end == End::Song || last_of_album(&now) {
            return wait(timer, ends.saturating_sub(EARLY_MS + fade_ms));
        } else {
            ends + EARLY_MS
        };
        seen = Some((now.uri, now.album_uri, ends));
        if !wait(timer, next) {
            return false;
        }
    }
    false
}

fn set_volume(volume: u8) {
    let volume = volume.to_string();
    let words = ["volume", volume.as_str()];
    if !(live::active() && soloist::ctl(&words)) {
        // A device that takes no volume just goes without the fade.
        let _ = api::control(&words);
    }
}

/// Pauses, with the volume going down first if that was chosen, and back afterwards.
fn stop(timer: Timer) {
    let now = heard();
    // Pausing what is paused already is an error to Spotify.
    if matches!(&now, Ok(Some(now)) if !now.playing) {
        return;
    }
    let volume = now.ok().flatten().and_then(|now| now.volume);
    let volume = volume.filter(|&volume| volume > 0 && settings::get().fade_on_sleep);
    if let Some(volume) = volume {
        for step in (1..FADE_STEPS).rev() {
            let lower = u16::from(volume) * u16::from(step) / u16::from(FADE_STEPS);
            set_volume(u8::try_from(lower).unwrap_or(volume));
            sys::sleep(Duration::from_millis(FADE_MS / u64::from(FADE_STEPS)));
            // Turned off or changed during the fade.
            if load() != timer {
                return set_volume(volume);
            }
        }
    }
    background::run(&["pause"]);
    if let Some(volume) = volume {
        // Not heard in what is still playing out.
        sys::sleep(SETTLE);
        set_volume(volume);
    }
}

/// Waits and then pauses. Runs in the background, and ends if `sleep.json` changes.
pub(crate) fn run() {
    let timer = load();
    if timer.until_ms == 0 {
        return;
    }
    let fade_ms = if settings::get().fade_on_sleep {
        FADE_MS
    } else {
        0
    };
    let due = timer.end.map_or_else(
        || wait(timer, timer.until_ms.saturating_sub(fade_ms)),
        |end| wait_for_end(timer, end, fade_ms),
    );
    if due {
        stop(timer);
    }
    // An end is waited for once.
    if timer.end.is_some() && load() == timer {
        save(Timer::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use std::thread;

    fn set(until_ms: u64, end: Option<End>) {
        save(Timer {
            until_ms,
            minutes: 15,
            end,
        });
    }

    #[test]
    fn goes_round_the_choices() {
        assert_eq!(minutes_left(now_ms()), None);
        for minutes in STEPS {
            assert!(cycle());
            let until = load().until_ms;
            assert_eq!(minutes_left(until - minutes * MINUTE_MS), Some(minutes));
            assert_eq!(minutes_left(until - 1), Some(1));
        }
        for end in ["song", "album"] {
            assert!(cycle());
            assert_eq!(
                (ending(now_ms()), minutes_left(now_ms())),
                (Some(end), None)
            );
        }
        assert!(!cycle());
        assert_eq!((ending(now_ms()), minutes_left(now_ms())), (None, None));
        // One that ran out starts over.
        set(1, Some(End::Album));
        assert!(cycle());
        assert_eq!((load().minutes, load().end), (15, None));
    }

    #[test]
    fn pauses_when_the_time_has_come() {
        testing::login();
        run();
        assert!(testing::requests().is_empty());
        set(now_ms() + 20, None);
        testing::reply(200, r#"{"is_playing":true,"item":{"name":"S"}}"#);
        testing::reply(204, "");
        run();
        assert!(testing::requests()[1].url.ends_with("/me/player/pause"));
    }

    #[test]
    fn leaves_paused_music_alone() {
        testing::login();
        set(1, None);
        testing::reply(200, r#"{"is_playing":false,"item":{"name":"S"}}"#);
        run();
        assert_eq!(testing::requests().len(), 1);
    }

    #[test]
    fn stops_waiting_when_the_timer_changes() {
        testing::login();
        set(now_ms() + 60 * MINUTE_MS, None);
        let other = testing::elsewhere(|| {
            thread::sleep(Duration::from_millis(30));
            set(0, None);
        });
        run();
        assert!(other.join().is_ok());
        assert!(testing::requests().is_empty());
    }

    /// What Spotify says while song `id` of album `album` has `left` to go.
    fn playing(id: &str, album: &str, left: u64) -> String {
        format!(
            r#"{{"is_playing":true,"progress_ms":{},"device":{{"id":"d","volume_percent":50}},
            "item":{{"type":"track","name":"S","uri":"spotify:track:{id}","duration_ms":100000,
            "album":{{"uri":"spotify:album:{album}","name":"A"}}}}}}"#,
            100_000 - left
        )
    }

    fn sent() -> Vec<String> {
        testing::requests()
            .iter()
            .filter(|one| one.method != "GET")
            .map(|one| one.url.replace("https://api.spotify.com/v1/me/player/", ""))
            .collect()
    }

    fn queue(album: &str) -> String {
        format!(
            r#"{{"queue":[{{"type":"track","name":"N","uri":"spotify:track:n",
            "album":{{"uri":"spotify:album:{album}","name":"A"}}}}]}}"#
        )
    }

    #[test]
    fn stops_at_the_end_of_the_song() {
        testing::login();
        set(now_ms() + GIVE_UP_MS, Some(End::Song));
        testing::reply(200, &playing("a", "x", 20));
        testing::reply(200, &playing("a", "x", 10));
        testing::reply(204, "");
        run();
        assert_eq!(sent(), ["pause"]);
        assert_eq!(ending(now_ms()), None);
    }

    #[test]
    fn stops_after_the_last_song_of_the_album() {
        testing::login();
        set(now_ms() + GIVE_UP_MS, Some(End::Album));
        // The next one is of the same album, so it goes on.
        testing::reply(200, &playing("a", "x", 1));
        testing::reply(200, &queue("x"));
        testing::reply(200, &playing("b", "x", 1));
        testing::reply(200, &queue("y"));
        testing::reply(200, &playing("b", "x", 1));
        testing::reply(204, "");
        run();
        assert_eq!(sent(), ["pause"]);
        assert_eq!(testing::requests().len(), 7);
    }

    #[test]
    fn where_this_computer_plays_spotify_is_not_asked_what() {
        testing::login();
        let now = now_ms();
        assert!(store::save("live.json", &(now, true)).is_ok());
        let report = Report {
            playback: api::Playback {
                playing: true,
                duration_ms: 100_000,
                progress_ms: 99_990,
                uri: "spotify:track:a".to_owned(),
                ..Default::default()
            }
            .into(),
            fetched_at_ms: now,
            ..Report::default()
        };
        assert!(store::save("report.json", &report).is_ok());
        set(now + GIVE_UP_MS, Some(End::Song));
        testing::reply(204, "");
        run();
        // The first thing asked of Spotify is to pause: what plays was already known.
        assert!(testing::requests()[0].url.ends_with("/me/player/pause"));
    }

    #[test]
    fn a_song_that_went_on_by_itself_is_paused() {
        testing::login();
        set(now_ms() + GIVE_UP_MS, Some(End::Album));
        testing::reply(200, &playing("a", "x", 1));
        // The queue still shows the same album.
        testing::reply(200, &queue("x"));
        testing::reply(200, &playing("c", "y", 90_000));
        testing::reply(200, &playing("c", "y", 90_000));
        testing::reply(204, "");
        run();
        assert_eq!(sent(), ["pause"]);
    }

    #[test]
    fn nothing_playing_ends_the_timer() {
        testing::login();
        set(now_ms() + GIVE_UP_MS, Some(End::Song));
        testing::reply(204, "");
        run();
        assert_eq!(testing::requests().len(), 1);
        assert_eq!(ending(now_ms()), None);
    }

    #[test]
    fn fades_out_and_puts_the_volume_back() {
        testing::login();
        assert!(settings::update(|settings| settings.fade_on_sleep = true).is_ok());
        set(1, None);
        testing::reply(200, &playing("a", "x", 50_000));
        for _ in 0..8 {
            testing::reply(204, "");
        }
        run();
        let sent = sent();
        assert_eq!(
            sent[..5],
            [40, 30, 20, 10].map(|v| format!("volume?volume_percent={v}"))[..]
                .iter()
                .cloned()
                .chain(["pause".to_owned()])
                .collect::<Vec<_>>()[..]
        );
        assert_eq!(
            sent.last().map(String::as_str),
            Some("volume?volume_percent=50")
        );
    }
}
