//! The sleep timer: `sleep.json` says when to pause, and a background process waits for it.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{
    api, background,
    store::{self, now_ms},
    sys,
};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// The choices, in minutes. Zero is off.
const STEPS: [u64; 5] = [0, 15, 30, 45, 60];
const MINUTE_MS: u64 = 60_000;
/// How often to look at the clock. One long sleep would not count the time the computer is asleep.
const CHECK: Duration = Duration::from_secs(3);

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Timer {
    until_ms: u64,
    /// What was chosen, so that the next press goes on from it.
    #[serde(default)]
    minutes: u64,
}

fn load() -> Timer {
    store::read(&store::path("sleep.json")).unwrap_or_default()
}

/// Goes to the next of off, 15, 30, 45 and 60 minutes, and writes `sleep.json`. Returns when to
/// pause, or `None` for off.
pub(crate) fn cycle() -> Option<u64> {
    let (now, timer) = (now_ms(), load());
    let chosen = if timer.until_ms > now {
        timer.minutes
    } else {
        0
    };
    let minutes = STEPS.into_iter().find(|&step| step > chosen).unwrap_or(0);
    let until_ms = if minutes == 0 {
        0
    } else {
        now + minutes * MINUTE_MS
    };
    let _ = store::write(&store::path("sleep.json"), &Timer { until_ms, minutes });
    (minutes > 0).then_some(until_ms)
}

/// Minutes until the pause, rounded up, if the timer is on.
pub(crate) fn minutes_left(now_ms: u64) -> Option<u64> {
    let left = load().until_ms.saturating_sub(now_ms);
    (left > 0).then(|| left.div_ceil(MINUTE_MS))
}

/// Waits and then pauses. Runs in the background, and ends if `sleep.json` changes.
pub(crate) fn run() {
    let timer = load();
    if timer.until_ms == 0 {
        return;
    }
    while now_ms() < timer.until_ms {
        sys::sleep(CHECK);
        if load() != timer {
            return;
        }
    }
    // Pausing what is paused already is an error to Spotify.
    if !matches!(api::playback(), Ok(Some(now)) if !now.playing) {
        background::run(&["pause"]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use std::thread;

    fn set(until_ms: u64) {
        let timer = Timer {
            until_ms,
            minutes: 15,
        };
        assert!(store::write(&store::path("sleep.json"), &timer).is_ok());
    }

    #[test]
    fn goes_round_the_choices() {
        assert_eq!(minutes_left(now_ms()), None);
        for minutes in [15, 30, 45, 60] {
            let until = cycle().unwrap_or_default();
            assert_eq!(minutes_left(until - minutes * MINUTE_MS), Some(minutes));
            assert_eq!(minutes_left(until - 1), Some(1));
        }
        assert_eq!(cycle(), None);
        assert_eq!(minutes_left(now_ms()), None);
        // One that ran out starts over.
        set(1);
        assert!(cycle().is_some());
        assert_eq!(load().minutes, 15);
    }

    #[test]
    fn pauses_when_the_time_has_come() {
        testing::login();
        run();
        assert!(testing::requests().is_empty());
        set(now_ms() + 20);
        testing::reply(200, r#"{"is_playing":true,"item":{"name":"S"}}"#);
        testing::reply(204, "");
        run();
        assert!(testing::requests()[1].url.ends_with("/me/player/pause"));
    }

    #[test]
    fn leaves_paused_music_alone() {
        testing::login();
        set(1);
        testing::reply(200, r#"{"is_playing":false,"item":{"name":"S"}}"#);
        run();
        assert_eq!(testing::requests().len(), 1);
    }

    #[test]
    fn stops_waiting_when_the_timer_changes() {
        testing::login();
        set(now_ms() + 60 * MINUTE_MS);
        let other = testing::elsewhere(|| {
            thread::sleep(Duration::from_millis(30));
            set(0);
        });
        run();
        assert!(other.join().is_ok());
        assert!(testing::requests().is_empty());
    }
}
