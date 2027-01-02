//! What Soloist says as it happens. One background process listens to it, so that nothing has to
//! ask Spotify what is playing on this computer.
//! <https://developer.spotify.com/personal/documentation/soloist/reference/soloist-ctl>

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::api::text;
use crate::explicit;
use crate::{
    api::{clean, cover_url, thumb_url, Found, Playback, Quality},
    background, cover, history, lastfm, settings, soloist,
    state::{Report, UpNext},
    stations,
    store::{self, now_ms},
    sys::Process,
};
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Read},
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread,
    time::{Duration, Instant},
};

/// Soloist is stopped after this long without music.
const IDLE_MS: u64 = if cfg!(test) { 100 } else { 10 * 60_000 };
/// The same where `minutes` were chosen. Zero for the usual.
fn idle_ms(minutes: u32) -> u64 {
    match minutes {
        0 => IDLE_MS,
        minutes => u64::from(minutes) * 60_000,
    }
}
/// How often the listener says that it is still there.
const BEAT: Duration = Duration::from_millis(if cfg!(test) { 5 } else { 3000 });
/// A listener that hasn't said so for this long is gone.
const STALE_MS: u64 = 10_000;
/// Changes within this time of one another are asked about once.
// Long under test, so that a busy machine can't split events that are sent together.
const GATHER: Duration = Duration::from_millis(if cfg!(test) { 2000 } else { 200 });
/// How far the song may be from where the pane reckons it is, before that is written down.
const DRIFT_MS: u64 = 1000;

/// How often the song shown is compared with the one Soloist plays.
const CHECK: Duration = Duration::from_secs(30);

/// Says that someone listens, and whether this computer is the one that plays.
fn beat(active: bool) {
    let now = now_ms();
    let _ = store::save("live.json", &(now, active));
    if active {
        // Keeps the panes from asking Spotify.
        let _ = store::save("polled.json", &(now + 5000));
    }
}

fn last_beat() -> Option<bool> {
    let (at, active): (u64, bool) = store::load("live.json")?;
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

/// A song or episode of Soloist's queue. `None` for anything else, such as what DJ says.
fn queued(entry: &Value) -> Option<Found> {
    let item = &entry["item"];
    let uri = item["uri"].as_str()?;
    let kind = match uri.split(':').nth(1)? {
        "track" => "song",
        "episode" => "episode",
        _ => return None,
    };
    let shown = &item["decorations"];
    let parent = &shown["parent"]["entity"];
    let creators = shown["creators"].as_array().map_or(&[][..], Vec::as_slice);
    let artists: Vec<String> = creators.iter().map(|one| name_of(&one["entity"])).collect();
    let album_uri = text(&parent["uri"]);
    Some(Found {
        kind: kind.to_owned(),
        name: name_of(item),
        by: if artists.is_empty() {
            name_of(parent)
        } else {
            artists.join(", ")
        },
        uri: uri.to_owned(),
        duration_ms: shown["playback"]["duration_ms"]
            .as_u64()
            .unwrap_or_default(),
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
        artist_name: artists.first().cloned().unwrap_or_default(),
        image: thumb_url(&shown["visual_identity"]["cover"]),
        ..Found::default()
    })
}

/// What Soloist says of the queue.
#[derive(Debug, Default)]
pub(crate) struct Coming {
    /// The ones before, the oldest first.
    pub(crate) before: Vec<Found>,
    pub(crate) rows: Vec<Found>,
    /// Why each of `rows` is there: `context`, `queue` or `autoplay`.
    pub(crate) sources: Vec<String>,
}

fn coming_of(event: &Value) -> Coming {
    let entries = |list: &str| event[list].as_array().map_or(&[][..], Vec::as_slice);
    let (rows, sources) = entries("upcoming")
        .iter()
        .filter_map(|entry| Some((queued(entry)?, text(&entry["source"]))))
        .unzip();
    let mut before: Vec<Found> = entries("previous").iter().filter_map(queued).collect();
    before.reverse();
    Coming {
        before,
        rows,
        sources,
    }
}

/// What Soloist plays, asked now. The report can be a moment behind, as the cover and such are got
/// before a new song is written down.
pub(crate) fn now() -> Option<Playback> {
    let device = Report::load().playback.map(|now| now.device_id);
    snapshot(&soloist::state()?, &device.unwrap_or_default(), now_ms())
}

/// The queue from Soloist, while it is what plays. Explicit ones can't be told apart in it, so
/// where they are hidden Spotify is asked.
pub(crate) fn coming() -> Option<Coming> {
    if !active() || settings::get().hide_explicit {
        return None;
    }
    let coming = coming_of(&soloist::queue()?);
    (!coming.rows.is_empty()).then_some(coming)
}

/// Writes down a queue that changed, for the song that it was read for.
fn queue_moved() {
    let mut next = UpNext::load();
    let playing = Report::load().playback.map(|now| now.uri);
    if next.after.is_empty() || playing.as_ref() != Some(&next.after) {
        return;
    }
    if let Some(mut coming) = coming() {
        coming.rows.truncate(background::UP_NEXT);
        coming.sources.truncate(background::UP_NEXT);
        next.before = coming.before;
        next.rows = coming.rows;
        next.sources = coming.sources;
        next.save();
    }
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
        // Not said. Asked for where it matters.
        explicit: false,
        title: name_of(item),
        artist_name: artists.first().cloned().unwrap_or_default(),
        artists: artists
            .iter()
            .cloned()
            .zip(creators.iter().map(|one| text(&one["entity"]["uri"])))
            .collect(),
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
        // Only a station's, so that it shows as what plays. Other lists are as Jukebox holds them.
        context: state["context"]["uri"]
            .as_str()
            .filter(|uri| stations::known(uri))
            .map(str::to_owned)
            .unwrap_or_default(),
        album: name_of(parent),
        year: None,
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
        thumb: thumb_url(&shown["visual_identity"]["cover"]),
        disallows: Vec::new(),
        quality: state["audio_quality"]["tier"].as_str().map(|tier| Quality {
            tier: clean(tier),
            bit_depth: state["audio_quality"]["source_bit_depth"]
                .as_u64()
                .and_then(|bits| u8::try_from(bits).ok()),
        }),
    })
}

/// Makes `change`, and says whether the pane would show anything else for it.
fn news(report: &mut Report, now: u64, change: impl FnOnce(&mut Report)) -> bool {
    let was = report.playback.clone();
    let expected = report.progress_ms(now);
    let other = (report.saved.clone(), report.problem.take(), report.failures);
    report.failures = 0;
    change(report);
    report.keep_held(now);
    let same = match (was, &report.playback) {
        (Some(was), Some(is)) => {
            let moved = Playback {
                progress_ms: is.progress_ms,
                ..was
            };
            moved == *is && expected.abs_diff(is.progress_ms) < DRIFT_MS
        }
        (was, is) => was.is_none() && is.is_none(),
    };
    !same || other != (report.saved.clone(), None, 0)
}

/// Writes down what an event changed.
fn apply(event: &Value, device_id: &str) {
    let now = now_ms();
    let changed = |change: &dyn Fn(&mut Report)| {
        Report::update_if(|report| {
            let news = news(report, now, change);
            report.fetched_at_ms = now;
            news
        });
    };
    match event["type"].as_str() {
        Some("playback_state") => {
            let Some(mut playback) = snapshot(event, device_id, now) else {
                return;
            };
            playback.explicit = explicit::told(&playback.uri);
            lastfm::deliver(&history::observe(&playback, now));
            let saved = background::decorate(&playback);
            changed(&|report| {
                report.saved = saved.clone().or_else(|| report.saved.take());
                report.playback = Some(playback.clone());
            });
            if let Some((way, says)) = explicit::skip(&playback) {
                soloist::ctl(&[way]);
                Report::update(|report| report.note = Some(says.to_owned()));
            }
        }
        Some("position_sync") => changed(&|report| {
            if let Some(playback) = &mut report.playback {
                playback.progress_ms = progress(&event["position"], now);
            }
        }),
        Some("queue_changed") => queue_moved(),
        _ => {}
    }
}

/// Puts the song right where what is shown is another one. Spotify can still name the song from
/// before just after a change, and written down late, that stays until the next event.
fn reconcile(device_id: &str) {
    let Some(state) = soloist::state() else {
        return;
    };
    let shown = Report::load().playback.map(|now| now.uri);
    if state["item"]["uri"].as_str() != shown.as_deref() {
        apply(&state, device_id);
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
    // What `live.json` says, and since when.
    let mut said: Option<(bool, Instant)> = None;
    // When to ask for the whole state.
    let mut ask: Option<Instant> = None;
    let mut checked = Instant::now();
    loop {
        let beat_in = said.map_or(BEAT, |(_, at)| BEAT.saturating_sub(at.elapsed()));
        let wait = ask.map_or(beat_in, |at| {
            beat_in.min(at.saturating_duration_since(Instant::now()))
        });
        let ended = match events.recv_timeout(wait) {
            Ok(event) => {
                if let Some(now) = event["is_active"].as_bool() {
                    active = now;
                }
                match event["type"].as_str() {
                    // These don't say enough. A slider sends many, so waits for more of them.
                    Some("volume_changed" | "options_changed" | "device_changed") => {
                        ask.get_or_insert_with(|| Instant::now() + GATHER);
                    }
                    // While another device plays, what Spotify says counts.
                    kind if active => {
                        // It says everything, so there is nothing left to ask.
                        if kind == Some("playback_state") {
                            ask = None;
                        }
                        apply(&event, device_id);
                    }
                    _ => {}
                }
                false
            }
            Err(RecvTimeoutError::Timeout) => false,
            Err(RecvTimeoutError::Disconnected) => true,
        };
        if ask.is_some_and(|at| ended || at <= Instant::now()) {
            ask = None;
            if let Some(state) = active.then(soloist::state).flatten() {
                apply(&state, device_id);
            }
        }
        if ended {
            break;
        }
        if active && checked.elapsed() >= CHECK {
            checked = Instant::now();
            reconcile(device_id);
        }
        // Writes only when there is something new, or it is time to say that it is still there.
        if said.is_some_and(|(was, at)| was == active && at.elapsed() < BEAT) {
            continue;
        }
        beat(active);
        said = Some((active, Instant::now()));
        let playing = Report::load().playback.is_some_and(|now| now.playing);
        if active && playing {
            last_music = now_ms();
        }
        // Read anew, as the choice can be made while this runs. Only once it could matter.
        let idle = now_ms().saturating_sub(last_music);
        if idle > IDLE_MS.min(60_000) && idle > idle_ms(settings::fresh().soloist_stop_min) {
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

    #[test]
    fn reads_the_queue_without_what_dj_says() {
        let entry = |uri: &str, source: &str| {
            serde_json::json!({ "source": source, "item": { "uri": uri, "decorations": {
                "identity": { "name": uri },
                "creators": [{ "entity": { "uri": "spotify:artist:a",
                    "decorations": { "identity": { "name": "A" } } } }],
            } } })
        };
        let coming = coming_of(&serde_json::json!({
            "previous": [entry("spotify:track:2", "context"), entry("spotify:track:1", "context")],
            "upcoming": [
                entry("spotify:track:3", "queue"),
                entry("spotify:media:v", "context"),
                entry("spotify:episode:4", "autoplay"),
            ],
        }));
        let uris = |rows: &[Found]| rows.iter().map(|row| row.uri.clone()).collect::<Vec<_>>();
        assert_eq!(uris(&coming.before), ["spotify:track:1", "spotify:track:2"]);
        assert_eq!(uris(&coming.rows), ["spotify:track:3", "spotify:episode:4"]);
        assert_eq!(coming.sources, ["queue", "autoplay"]);
        assert_eq!(
            (coming.rows[0].kind.as_str(), coming.rows[0].by.as_str()),
            ("song", "A")
        );
    }

    #[test]
    fn soloist_can_be_stopped_sooner() {
        assert_eq!((idle_ms(0), idle_ms(2)), (IDLE_MS, 120_000));
    }

    #[test]
    fn asks_soloist_for_the_queue_while_it_plays_and_writes_down_changes() {
        testing::login();
        assert!(store::save("soloist.json", &std::path::PathBuf::from("soloist")).is_ok());
        assert!(coming().is_none());
        beat(true);
        let said = r#"{"upcoming":[{"source":"queue","item":{"uri":"spotify:track:q"}}]}"#;
        testing::program_says(true, said);
        assert_eq!(
            coming().map(|coming| coming.sources),
            Some(vec!["queue".to_owned()])
        );
        Report::update(|report| {
            report.playback = Some(Playback {
                uri: "spotify:track:now".to_owned(),
                ..Playback::default()
            });
        });
        UpNext {
            after: "spotify:track:now".to_owned(),
            ..UpNext::default()
        }
        .save();
        testing::program_says(true, said);
        apply(&serde_json::json!({ "type": "queue_changed" }), "d");
        assert_eq!(UpNext::load().rows.len(), 1);
    }

    #[test]
    fn names_the_context_only_of_a_station() {
        let state = |context: &str| {
            serde_json::json!({
                "status": "playing",
                "item": { "uri": "spotify:track:t" },
                "context": { "uri": context },
            })
        };
        let context = |uri: &str| snapshot(&state(uri), "d", 0).map(|now| now.context);
        assert_eq!(context(stations::DJ).as_deref(), Some(stations::DJ));
        assert_eq!(context("spotify:playlist:p").as_deref(), Some(""));
    }
    use crate::testing;
    use serde_json::json;

    /// A line of `ctl trace` for a song that is paused here.
    const PAUSED: &str = r#"12 {"type":"playback_state","is_active":true,"status":"paused","item":{"uri":"spotify:track:1","decorations":{"identity":{"name":"S"}}}}"#;

    #[test]
    fn follows_the_events_until_they_end() {
        testing::login();
        assert!(store::save("soloist.json", &"soloist").is_ok());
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
        assert!(store::save("soloist.json", &"soloist").is_ok());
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
        assert_eq!(playback.artist_name, "A");
        assert_eq!((playback.progress_ms, playback.playing), (3000, true));
        assert_eq!(playback.album_uri, "spotify:album:2");
        assert_eq!(playback.volume, Some(40));
        assert_eq!(snapshot(&json!({}), "d", 0), None);
    }

    #[test]
    fn keeps_up_with_what_changes() {
        testing::login();
        assert!(store::save("soloist.json", &"soloist").is_ok());
        Report {
            playback: Some(Playback::default()),
            ..Report::default()
        }
        .save();
        Report::update(|report| {
            report.playback = Some(Playback {
                duration_ms: 9000,
                ..Playback::default()
            });
        });
        let at = |ms: u64| json!({ "type": "position_sync", "position": { "position_ms": ms } });
        let progress = || Report::load().playback.map(|now| now.progress_ms);
        // Where the pane reckons it is already, so nothing is written.
        apply(&at(7), "d");
        assert_eq!(progress(), Some(0));
        apply(&at(7000), "d");
        assert_eq!(progress(), Some(7000));
        let state = json!({ "type": "playback_state", "item": { "uri": "spotify:track:1", "decorations": {
                "identity": { "name": "S" },
                "visual_identity": { "cover": [{ "url": "small" }] } } },
            "audio_quality": { "tier": "lossless", "source_bit_depth": 24 } });
        testing::reply(200, "[false]");
        apply(&state, "d");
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
    fn asks_once_about_changes_that_come_together() {
        assert!(store::save("soloist.json", &"soloist").is_ok());
        let state = json!({ "type": "playback_state", "volume": 30,
            "item": { "uri": "spotify:track:1" } });
        testing::program_says(true, &state.to_string());
        let (send, events) = mpsc::channel();
        for kind in ["volume_changed", "options_changed", "volume_changed"] {
            assert!(send
                .send(json!({ "type": kind, "is_active": true }))
                .is_ok());
        }
        drop(send);
        listen(&events, None, "d");
        assert_eq!(testing::ran().len(), 1);
        assert_eq!(Report::load().playback.and_then(|now| now.volume), Some(30));
    }

    #[test]
    fn puts_right_a_song_that_was_written_down_late() {
        testing::login();
        assert!(store::save("soloist.json", &"soloist").is_ok());
        let old = Playback {
            title: "Old".to_owned(),
            uri: "spotify:track:0".to_owned(),
            ..Playback::default()
        };
        Report::update(|report| report.playback = Some(old));
        let state = json!({ "type": "playback_state", "item": { "uri": "spotify:track:1",
            "decorations": { "identity": { "name": "New" } } } });
        testing::program_says(true, &state.to_string());
        testing::reply(200, "[false]");
        reconcile("d");
        let title = || Report::load().playback.map(|now| now.title);
        assert_eq!(title(), Some("New".to_owned()));
        // The same song is left as it is, with what only Spotify says of it.
        Report::update(|report| {
            if let Some(now) = &mut report.playback {
                now.context = "spotify:album:a".to_owned();
            }
        });
        testing::program_says(true, &state.to_string());
        reconcile("d");
        let context = Report::load().playback.map(|now| now.context);
        assert_eq!(context, Some("spotify:album:a".to_owned()));
    }

    #[test]
    fn only_waits_for_a_soloist_that_cannot_be_traced() {
        testing::next_process(None, "");
        let child = crate::sys::spawn("soloist".as_ref(), &[], false).ok();
        assert!(child.is_some());
        follow(child, "d");
        assert!(!listening());
        // Traced, but over at once.
        assert!(store::save("soloist.json", &"soloist").is_ok());
        testing::next_process(None, "");
        testing::next_process(None, "");
        let child = crate::sys::spawn("soloist".as_ref(), &[], false).ok();
        follow(child, "d");
        assert!(!listening());
    }
}
