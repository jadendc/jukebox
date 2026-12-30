//! What Soloist says as it happens. One background process listens to it, so that nothing has to
//! ask Spotify what is playing on this computer.
//! <https://developer.spotify.com/personal/documentation/soloist/reference/soloist-ctl>

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{
    api::{clean, cover_url, Playback, Quality},
    background, cover, soloist,
    state::Report,
    store::{self, now_ms},
    sys::Process,
};
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Read},
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread,
    time::Duration,
};

/// Soloist is stopped after this long without music.
const IDLE_MS: u64 = if cfg!(test) { 100 } else { 10 * 60_000 };
/// How often the listener says that it is still there.
const BEAT: Duration = Duration::from_millis(if cfg!(test) { 5 } else { 3000 });
/// A listener that hasn't said so for this long is gone.
const STALE_MS: u64 = 10_000;

/// Says that someone listens, and whether this computer is the one that plays.
fn beat(active: bool) {
    let now = now_ms();
    let _ = store::write(&store::path("live.json"), &(now, active));
    if active {
        // Keeps the panes from asking Spotify.
        let _ = store::write(&store::path("polled.json"), &(now + 5000));
    }
}

fn last_beat() -> Option<bool> {
    let (at, active): (u64, bool) = store::read(&store::path("live.json"))?;
    (now_ms() < at + STALE_MS).then_some(active)
}

/// Whether a process listens already.
pub(crate) fn listening() -> bool {
    last_beat().is_some()
}

/// Whether this computer plays, and someone listens to it.
pub(crate) fn active() -> bool {
    last_beat() == Some(true)
}

fn text(value: &Value) -> String {
    clean(value.as_str().unwrap_or_default())
}

fn name_of(entity: &Value) -> String {
    text(&entity["decorations"]["identity"]["name"])
}

/// Where the song is at `now`, from where Soloist last saw it.
fn progress(position: &Value, now: u64) -> u64 {
    let at = position["position_ms"].as_u64().unwrap_or_default();
    let moving = position["speed"].as_f64().unwrap_or_default() > 0.0;
    let since = position["timestamp_ms"].as_u64().unwrap_or(now);
    at + if moving { now.saturating_sub(since) } else { 0 }
}

/// Reads a `playback_state` event.
fn snapshot(state: &Value, device_id: &str, now: u64) -> Option<Playback> {
    let item = &state["item"];
    // Right after it starts, a song can come before anything is known about it.
    let uri = item["uri"].as_str().filter(|uri| !uri.is_empty())?;
    let shown = &item["decorations"];
    let parent = &shown["parent"]["entity"];
    let creators = shown["creators"].as_array().map_or(&[][..], Vec::as_slice);
    let artists: Vec<String> = creators.iter().map(|one| name_of(&one["entity"])).collect();
    let album_uri = text(&parent["uri"]);
    let covers = shown["visual_identity"]["cover"].as_array();
    Some(Playback {
        title: name_of(item),
        // An episode has a show, and no artists.
        artist: if artists.is_empty() {
            name_of(parent)
        } else {
            artists.join(", ")
        },
        playing: matches!(state["status"].as_str(), Some("playing" | "buffering")),
        progress_ms: progress(&state["position"], now),
        duration_ms: shown["playback"]["duration_ms"]
            .as_u64()
            .unwrap_or_default(),
        device: soloist::NAME.to_owned(),
        device_id: device_id.to_owned(),
        uri: uri.to_owned(),
        album: name_of(parent),
        album_uri: if album_uri.starts_with("spotify:album:") {
            album_uri
        } else {
            String::new()
        },
        artist_uri: creators
            .first()
            .map(|one| text(&one["entity"]["uri"]))
            .unwrap_or_default(),
        volume: state["volume"]
            .as_u64()
            .and_then(|volume| u8::try_from(volume).ok()),
        shuffle: state["options"]["shuffle"].as_bool().unwrap_or_default(),
        repeat: text(&state["options"]["repeat"]),
        // The smallest comes first.
        image: cover_url(covers.into_iter().flatten(), cover::pictures()),
        disallows: Vec::new(),
        quality: state["audio_quality"]["tier"].as_str().map(|tier| Quality {
            tier: clean(tier),
            bit_depth: state["audio_quality"]["source_bit_depth"]
                .as_u64()
                .and_then(|bits| u8::try_from(bits).ok()),
        }),
    })
}

/// Writes down what an event changed.
fn apply(event: &Value, device_id: &str) {
    let now = now_ms();
    let changed = |change: &dyn Fn(&mut Report)| {
        Report::update(|report| {
            change(report);
            report.problem = None;
            report.failures = 0;
            report.fetched_at_ms = now;
        });
    };
    match event["type"].as_str() {
        Some("playback_state") => {
            let Some(playback) = snapshot(event, device_id, now) else {
                return;
            };
            let saved = background::decorate(&playback);
            changed(&|report| {
                report.saved = saved.clone().or_else(|| report.saved.take());
                report.playback = Some(playback.clone());
            });
        }
        Some("position_sync") => changed(&|report| {
            if let Some(playback) = &mut report.playback {
                playback.progress_ms = progress(&event["position"], now);
            }
        }),
        // These don't say enough, so ask for the whole state. Others come with one.
        Some("volume_changed" | "options_changed" | "device_changed") => {
            if let Some(state) = soloist::state() {
                apply(&state, device_id);
            }
        }
        _ => {}
    }
}

/// Listens until Soloist ends. Stops the `child` that this process started once it sits idle.
pub(crate) fn follow(mut child: Option<Process>, device_id: &str) {
    let Some(mut trace) = soloist::trace() else {
        // Nothing to listen to, so only keep the child's parent alive.
        if let Some(mut child) = child {
            child.wait();
        }
        return;
    };
    let (send, events) = mpsc::channel();
    if let Some(out) = trace.stdout() {
        thread::spawn(move || read_events(out, &send));
    }
    listen(&events, child.as_mut(), device_id);
    trace.kill();
    trace.wait();
    let _ = std::fs::remove_file(store::path("live.json"));
    if let Some(mut child) = child {
        child.wait();
    }
}

/// Passes on the events that `ctl trace` prints, until it ends.
fn read_events(out: impl Read, send: &Sender<Value>) {
    for line in BufReader::new(out).lines().map_while(Result::ok) {
        // Each line is a time and an event.
        let event = line.split_once(' ').map(|(_, json)| json);
        let Some(event) = event.and_then(|json| serde_json::from_str(json).ok()) else {
            continue;
        };
        if send.send(event).is_err() {
            break;
        }
    }
}

/// Writes down what happens, until the events end or the `child` has sat idle and is stopped.
fn listen(events: &Receiver<Value>, mut child: Option<&mut Process>, device_id: &str) {
    let mut active = false;
    let mut last_music = now_ms();
    loop {
        match events.recv_timeout(BEAT) {
            Ok(event) => {
                if let Some(now) = event["is_active"].as_bool() {
                    active = now;
                }
                // While another device plays, what Spotify says counts.
                if active {
                    apply(&event, device_id);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        beat(active);
        let playing = Report::load().playback.is_some_and(|now| now.playing);
        if active && playing {
            last_music = now_ms();
        }
        if now_ms() > last_music + IDLE_MS {
            if let Some(child) = &mut child {
                child.kill();
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use serde_json::json;

    /// A line of `ctl trace` for a song that is paused here.
    const PAUSED: &str = r#"12 {"type":"playback_state","is_active":true,"status":"paused","item":{"uri":"spotify:track:1","decorations":{"identity":{"name":"S"}}}}"#;

    #[test]
    fn follows_the_events_until_they_end() {
        testing::login();
        assert!(store::write(&store::path("soloist.json"), &"soloist").is_ok());
        testing::next_process(None, &format!("junk\n{PAUSED}\n"));
        testing::reply(200, "[true]");
        follow(None, "d");
        let report = Report::load();
        assert_eq!(report.playback.map(|now| now.title), Some("S".to_owned()));
        assert_eq!(report.saved, Some(("spotify:track:1".to_owned(), true)));
        assert!(!listening());
    }

    #[test]
    fn stops_an_idle_soloist() {
        assert!(store::write(&store::path("soloist.json"), &"soloist").is_ok());
        testing::next_process(None, "");
        let Ok(mut child) = crate::sys::spawn("soloist".as_ref(), &[], false) else {
            return;
        };
        // Kept open, so only idleness ends it.
        let (_send, events) = mpsc::channel();
        listen(&events, Some(&mut child), "d");
        assert!(child.ended().is_some());
        assert!(listening());
    }

    #[test]
    fn reads_what_soloist_says() {
        let artist = json!({ "entity": { "uri": "spotify:artist:3",
            "decorations": { "identity": { "name": "A" } } } });
        let state = json!({
            "type": "playback_state", "status": "playing", "volume": 40,
            "position": { "position_ms": 1000, "timestamp_ms": 5000, "speed": 1 },
            "options": { "shuffle": true, "repeat": "off" },
            "item": { "uri": "spotify:track:1", "decorations": {
                "identity": { "name": "S" },
                "creators": [artist],
                "parent": { "entity": { "uri": "spotify:album:2",
                    "decorations": { "identity": { "name": "L" } } } },
                "playback": { "duration_ms": 9000 } } },
        });
        let playback = snapshot(&state, "d", 7000).unwrap_or_default();
        assert_eq!(
            (playback.title.as_str(), playback.artist.as_str()),
            ("S", "A")
        );
        assert_eq!((playback.progress_ms, playback.playing), (3000, true));
        assert_eq!(playback.album_uri, "spotify:album:2");
        assert_eq!(playback.volume, Some(40));
        assert_eq!(snapshot(&json!({}), "d", 0), None);
    }

    #[test]
    fn keeps_up_with_what_changes() {
        testing::login();
        assert!(store::write(&store::path("soloist.json"), &"soloist").is_ok());
        Report {
            playback: Some(Playback::default()),
            ..Report::default()
        }
        .save();
        let sync = json!({ "type": "position_sync", "position": { "position_ms": 7 } });
        apply(&sync, "d");
        assert_eq!(Report::load().playback.map(|now| now.progress_ms), Some(7));
        let state = json!({ "type": "playback_state", "item": { "uri": "spotify:track:1", "decorations": {
                "identity": { "name": "S" },
                "visual_identity": { "cover": [{ "url": "small" }] } } },
            "audio_quality": { "tier": "lossless", "source_bit_depth": 24 } });
        testing::program_says(true, &state.to_string());
        testing::reply(200, "[false]");
        apply(&json!({ "type": "volume_changed" }), "d");
        let now = Report::load().playback.unwrap_or_default();
        assert_eq!(now.image, "small");
        assert_eq!(now.quality.and_then(|quality| quality.bit_depth), Some(24));
        // Nothing is known about the song yet, or the event says nothing new.
        apply(&json!({ "type": "playback_state" }), "d");
        apply(&json!({ "type": "other" }), "d");
        assert_eq!(
            Report::load().playback.map(|now| now.title),
            Some("S".to_owned())
        );
    }

    #[test]
    fn only_waits_for_a_soloist_that_cannot_be_traced() {
        testing::next_process(None, "");
        let child = crate::sys::spawn("soloist".as_ref(), &[], false).ok();
        assert!(child.is_some());
        follow(child, "d");
        assert!(!listening());
        // Traced, but over at once.
        assert!(store::write(&store::path("soloist.json"), &"soloist").is_ok());
        testing::next_process(None, "");
        testing::next_process(None, "");
        let child = crate::sys::spawn("soloist".as_ref(), &[], false).ok();
        follow(child, "d");
        assert!(!listening());
    }
}
