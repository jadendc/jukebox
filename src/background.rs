//! The slow work, done in a process of its own.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{
    api::{self, Error, Playback, Source},
    cover, desktop, live, lyrics, sleep, soloist,
    state::{setting, Listing, Queue, Report, UpNext, ALL},
    store::{now_ms, Lock},
    sys, thumbs,
};
use std::time::Duration;

/// Spotify takes a moment to do what it was told.
const SETTLE: Duration = Duration::from_millis(500);
/// Times to ask a Soloist that just started to go on, and the time between.
const RESUMES: u32 = 3;
const RESUME_WAIT: Duration = Duration::from_secs(1);
/// Time between skips, so that Spotify takes each one.
const BETWEEN_SKIPS: Duration = Duration::from_millis(300);

/// The most songs kept of what plays next.
pub(crate) const UP_NEXT: usize = 10;

/// Put before a command that plays music, to play it with Soloist. It goes first, where no text of
/// the user's can be, such as a playlist's name.
pub(crate) const HERE: &str = "--soloist";

/// Does the work that `words` names. `false` if they name none.
pub(crate) fn run(words: &[&str]) -> bool {
    // Soloist takes orders itself, and its events then say what changed.
    let asked = words.strip_prefix(&[HERE]).unwrap_or(words);
    if live::active() && soloist::ctl(asked) {
        requeued(asked);
        return true;
    }
    match *words {
        ["list", source, offset, generation] => {
            if let (Ok(source), Ok(offset), Ok(generation)) = (
                serde_json::from_str(source),
                offset.parse(),
                generation.parse(),
            ) {
                list(&source, offset, generation);
            }
        }
        ["lyrics-fetch"] => {
            if let Some(song) = Report::load().playback {
                lyrics::fetch(&song);
            }
        }
        ["poll"] => refresh(None),
        ["skip", shown, uri] => skip(shown.parse().unwrap_or_default(), uri),
        ["up-next", after] => up_next(after),
        ["thumbs", ref urls @ ..] => thumbs::fetch(urls),
        ["queued"] => drain(),
        [HERE, ref command @ ..] => return play_here(command),
        ["sleep"] => sleep::run(),
        ["detect-app"] => desktop::detect(),
        ["copy", url] => desktop::copy(url),
        ["details", playlist, details] => {
            if let Ok(details) = serde_json::from_str::<api::Details>(details) {
                edited(api::save_details(playlist, &details), "Saved.", true);
            }
        }
        ["save", uri] => save(uri),
        ["add", playlist, uri] => edited(api::add(playlist, uri), "Added.", false),
        ["remove", playlist, uri] => edited(api::remove(playlist, uri), "Removed.", true),
        ["create", name] => edited(api::create(name), "Playlist created.", true),
        ["rename", playlist, name] => edited(api::rename(playlist, name), "Renamed.", true),
        ["move", playlist, from, before] => {
            if let (Ok(from), Ok(before)) = (from.parse(), before.parse()) {
                let done = api::reorder(playlist, from, before);
                // The pane moved the row already, so only a failure needs a new look.
                let failed = done.is_err();
                if failed {
                    // The moves after this one count from where it should have gone.
                    Queue::clear();
                }
                edited(done, "Moved.", failed);
            }
        }
        _ => {
            let Some(done) = change(words, None) else {
                return false;
            };
            if done.is_ok() {
                requeued(words);
            } else if let Some(failed) = setting(words) {
                // It didn't happen, unless a later press has asked for something else.
                Report::update(|report| report.release(|what, value| (what, value) == failed));
            }
            // The last of several in a row looks for them all.
            if done.is_err() || Queue::is_empty() {
                sys::sleep(SETTLE);
                refresh(done.err());
            }
        }
    }
    true
}

/// Adding to the queue and shuffling change what plays next.
fn requeued(words: &[&str]) {
    if matches!(words.first(), Some(&("queue" | "shuffle"))) {
        // Asked for too soon, Spotify would answer as before.
        sys::sleep(SETTLE);
        UpNext::forget();
    }
}

/// Plays `uri`, the `shown`th song of what played next, by skipping to it. What follows it stays.
fn skip(shown: usize, uri: &str) {
    let done = skip_to(shown, uri);
    let skipped = done.is_ok();
    UpNext::forget();
    sys::sleep(SETTLE);
    refresh(done.err());
    // Several skips may take longer to show, so looks once more.
    if skipped && Report::load().playback.is_some_and(|now| now.uri != uri) {
        sys::sleep(SETTLE);
        refresh(None);
    }
}

/// Skips as far as the queue has it now, and never further than it was shown.
fn skip_to(shown: usize, uri: &str) -> Result<(), Error> {
    let queue = api::list(&Source::Queue, 0)?.rows;
    let near = &queue[..shown.min(queue.len())];
    // Songs may have ended since, so it can only have come nearer.
    let Some(at) = near.iter().rposition(|row| row.uri == uri) else {
        return Err(Error::Other("The queue has changed. Try again.".to_owned()));
    };
    for skipped in 0..=at {
        if skipped > 0 {
            sys::sleep(BETWEEN_SKIPS);
        }
        if !(live::active() && soloist::ctl(&["next"])) {
            api::control(&["next"]).unwrap_or(Ok(()))?;
        }
    }
    Ok(())
}

/// Asks what plays after the song `after`, which the pane noted before it started this.
fn up_next(after: &str) {
    match api::list(&Source::Queue, 0) {
        Ok(mut page) => {
            // Another song may have started meanwhile, or the queue changed.
            if UpNext::load().after == after {
                page.rows.truncate(UP_NEXT);
                let after = after.to_owned();
                let rows = page.rows;
                UpNext { after, rows }.save();
            }
        }
        Err(Error::Wait(seconds)) => {
            Report::update(|report| report.wait_until_ms = now_ms() + seconds * 1000);
            UpNext::forget();
        }
        // Not asked again before the next song.
        Err(_) => {}
    }
}

/// Does the queued commands, one at a time, so that they arrive in order.
fn drain() {
    loop {
        let (stale, wait) = (Duration::from_secs(30), Duration::from_millis(100));
        // Taken anew for each command, so that it never looks left behind. A process that gives up
        // can, because the one that holds it does the rest.
        let Some(_turn) = Lock::take("order.lock", stale, 100, wait) else {
            return;
        };
        let Some(words) = Queue::pop() else {
            return;
        };
        run(&words.iter().map(String::as_str).collect::<Vec<_>>());
    }
}

/// Plays on this computer, and then listens to the Soloist that does it.
fn play_here(words: &[&str]) -> bool {
    // Read now: a poll may find nothing playing while Soloist starts.
    let report = Report::load();
    let last = report.playback.or(report.last);
    let (done, started) = match soloist::device() {
        Ok((id, child)) => {
            let done = if words == ["play"] {
                resume(&id, last.as_ref())
            } else if let Some(done) = change(words, Some(&id)) {
                done
            } else {
                return false;
            };
            (done, Some((id, child)))
        }
        Err(err) => (Err(err), None),
    };
    sys::sleep(SETTLE);
    refresh(done.err());
    if let Some((id, child)) = started {
        if child.is_some() || !live::listening() {
            live::follow(child, &id);
        }
    }
    true
}

/// How Spotify says that there is nothing to go on with.
fn nothing_to_resume(err: &Error) -> bool {
    match err {
        Error::NoDevice => true,
        Error::Other(message) => message.starts_with("Server error"),
        Error::Wait(_) => false,
    }
}

/// Goes on with the music on `device`. A Soloist that just started may have nothing to go on with,
/// so this asks a few times, and then starts the `last` song where it was.
fn resume(device: &str, last: Option<&Playback>) -> Result<(), Error> {
    let mut done = api::play(Some(device));
    for _ in 0..RESUMES {
        if !done.as_ref().is_err_and(nothing_to_resume) {
            return done;
        }
        sys::sleep(RESUME_WAIT);
        done = api::play(Some(device));
    }
    match (done, last) {
        (Err(err), Some(song)) if nothing_to_resume(&err) => {
            let album = Some(song.album_uri.as_str()).filter(|uri| !uri.is_empty());
            api::start(&song.uri, album, song.progress_ms, Some(device))
        }
        (done, _) => done,
    }
}

/// Tells Spotify to change something. `None` if `words` aren't a command.
fn change(words: &[&str], device: Option<&str>) -> Option<Result<(), Error>> {
    Some(match *words {
        ["play"] => api::play(device),
        ["device"] => {
            let (current, playing) = Report::load()
                .playback
                .map_or_else(|| (String::new(), true), |now| (now.device_id, now.playing));
            api::next_device(&current, playing)
        }
        ["start", uri, context, from] => api::start(
            uri,
            Some(context).filter(|context| !context.is_empty()),
            from.parse().unwrap_or_default(),
            device,
        ),
        ["transfer", id] => {
            let playing = Report::load().playback.is_none_or(|now| now.playing);
            api::transfer(id, playing)
        }
        ["songs", uris, ref from @ ..] => {
            let from = from
                .first()
                .and_then(|ms| ms.parse().ok())
                .unwrap_or_default();
            api::play_songs(&uris.split(',').collect::<Vec<_>>(), from, device)
        }
        ["liked", uris] => api::play_liked(&uris.split(',').collect::<Vec<_>>(), device),
        _ => api::control(words)?,
    })
}

/// Reads what is playing, and saves it with `failed`, what went wrong just before.
fn refresh(failed: Option<Error>) {
    // Asked to wait, so don't ask again right away.
    let read = match failed {
        Some(Error::Wait(seconds)) => Err(Error::Wait(seconds)),
        _ => api::playback(),
    };
    // Asks Spotify before the report is locked.
    let saved = match &read {
        Ok(Some(song)) => decorate(song),
        _ => None,
    };
    Report::update(|report| {
        report.problem = failed.map(|err| err.to_string());
        match read {
            Ok(playback) => {
                if playback.is_none() {
                    report.last = report.playback.take().or_else(|| report.last.take());
                }
                report.saved = saved.or_else(|| report.saved.take());
                report.playback = playback;
                report.fetched_at_ms = now_ms();
                report.keep_held(report.fetched_at_ms);
                report.failures = 0;
            }
            Err(err) => {
                if let Error::Wait(seconds) = err {
                    report.wait_until_ms = now_ms() + seconds * 1000;
                }
                report.problem = Some(err.to_string());
                report.failures = report.failures.saturating_add(1);
            }
        }
    });
}

/// Gets what a new song needs: its cover, and once, whether it is in the library. `None` when that
/// is known already. Without permission, no heart shows.
pub(crate) fn decorate(song: &Playback) -> Option<(String, bool)> {
    cover::fetch(&song.image);
    if Report::load()
        .saved
        .is_some_and(|(known, _)| known == song.uri)
    {
        return None;
    }
    let saved = api::is_saved(&song.uri).ok()?;
    Some((song.uri.clone(), saved))
}

fn save(uri: &str) {
    let done = api::toggle_saved(uri);
    let listing = Listing::load();
    let row = listing.rows.iter().find(|row| row.uri == uri);
    // Artists and playlists are followed, not saved.
    let followed = row.filter(|row| matches!(row.kind.as_str(), "artist" | "playlist"));
    let note = match &done {
        Ok(saved) => match (followed, saved) {
            (Some(row), true) => format!("Following {}.", row.name),
            (Some(row), false) => format!("Unfollowed {}.", row.name),
            (None, true) => "Saved to your library.".to_owned(),
            (None, false) => "Removed from your library.".to_owned(),
        },
        Err(err) => err.to_string(),
    };
    Report::update(|report| match &done {
        Ok(saved) => {
            if let Some((known, is_saved)) = &mut report.saved {
                if known == uri {
                    *is_saved = *saved;
                }
            }
        }
        Err(err) => report.problem = Some(err.to_string()),
    });
    let gone = done == Ok(false) && row.is_some();
    let listing = Listing::update(|listing| listing.note = Some(note));
    if gone && listing.source.as_ref().is_some_and(in_library) {
        reload(&listing);
    }
}

/// Whether a list loses what is taken out of the library.
const fn in_library(source: &Source) -> bool {
    matches!(
        source,
        Source::Library
            | Source::SavedAlbums
            | Source::FollowedArtists
            | Source::Liked
            | Source::Episodes
            | Source::Podcasts
            | Source::Audiobooks
    )
}

/// Says how a change to a playlist went, and `reload_it` if it changed the list.
fn edited(done: Result<(), Error>, says: &str, reload_it: bool) {
    let note = done.map_or_else(|err| err.to_string(), |()| says.to_owned());
    let listing = Listing::update(|listing| listing.note = Some(note));
    if reload_it {
        reload(&listing);
    }
}

/// Loads the list anew, as far as it had been loaded.
fn reload(before: &Listing) {
    let Some(source) = &before.source else {
        return;
    };
    // Spotify takes a moment to show what it was told.
    sys::sleep(SETTLE);
    let mut answer = api::list(source, 0);
    while let Ok(page) = &mut answer {
        let loaded = |next| before.next.is_none_or(|end| next < end);
        let Some(next) = page.next.filter(|&next| loaded(next)) else {
            break;
        };
        match api::list(source, next) {
            Ok(more) => {
                page.rows.extend(more.rows);
                page.next = more.next;
            }
            Err(err) => answer = Err(err),
        }
    }
    Listing::update(|listing| {
        if listing.generation == before.generation && listing.source.as_ref() == Some(source) {
            if answer.is_ok() {
                listing.rows.clear();
            }
            listing.add(answer.map_err(|err| err.to_string()));
        }
    });
}

/// Loads the rows from `offset`, and the pages after them while the pane wants them all.
fn list(source: &Source, offset: u32, generation: u64) {
    let mut from = Some(offset);
    while let Some(offset) = from.take() {
        let answer = api::list(source, offset).map_err(|err| err.to_string());
        Listing::update(|listing| {
            // Another list, or this one anew, may have been opened meanwhile.
            if listing.generation == generation && listing.source.as_ref() == Some(source) {
                listing.add(answer);
                if listing.all && listing.problem.is_none() && listing.rows.len() < ALL {
                    from = listing.next;
                    listing.loading = from.is_some();
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{store, testing};
    use std::path::PathBuf;

    const SONG: &str = r#"{"is_playing":true,"item":{"name":"S","uri":"spotify:track:1"}}"#;

    fn urls() -> Vec<String> {
        testing::requests()
            .iter()
            .map(|request| request.url.replace("https://api.spotify.com/v1", ""))
            .collect()
    }

    fn opened(source: Source, rows: &[(&str, &str)]) {
        let row = |&(kind, uri): &(&str, &str)| api::Found {
            kind: kind.to_owned(),
            name: "N".to_owned(),
            uri: uri.to_owned(),
            ..api::Found::default()
        };
        Listing {
            source: Some(source),
            rows: rows.iter().map(row).collect(),
            ..Listing::default()
        }
        .save();
    }

    #[test]
    fn a_poll_without_an_answer_is_counted_until_one_comes() {
        testing::login();
        testing::reply_nothing();
        assert!(run(&["poll"]));
        assert_eq!(Report::load().failures, 1);
        testing::reply(200, SONG);
        testing::reply(200, "[false]");
        assert!(run(&["poll"]));
        let report = Report::load();
        assert_eq!((report.failures, report.problem), (0, None));
        // Nothing plays any more, but the song is kept to start again with.
        testing::reply(204, "");
        assert!(run(&["poll"]));
        let report = Report::load();
        assert!(report.playback.is_none());
        assert_eq!(report.last.map(|song| song.title), Some("S".to_owned()));
    }

    #[test]
    fn knows_the_commands_of_new_work() {
        for words in [
            &["sleep"][..],
            &["detect-app"],
            &["copy", "url"],
            &["thumbs", "no host"],
        ] {
            assert!(run(words));
        }
        opened(Source::Liked, &[]);
        testing::login();
        testing::reply(200, r#"{"items":[]}"#);
        let details = r#"{"name":"N","description":"","public":false,"cover":null}"#;
        assert!(run(&["details", "spotify:playlist:p", details]));
        assert!(Listing::load().note.is_some());
    }

    #[test]
    fn queued_commands_go_in_order_and_look_once() {
        testing::login();
        Queue::push(&["seek", "1"]);
        Queue::push(&["volume", "2"]);
        for _ in 0..3 {
            testing::reply(204, "");
        }
        assert!(run(&["queued"]));
        assert_eq!(
            urls(),
            [
                "/me/player/seek?position_ms=1",
                "/me/player/volume?volume_percent=2",
                "/me/player?additional_types=episode",
            ]
        );
        assert!(Queue::is_empty());
        assert!(!store::path("order.lock").exists());
    }

    /// What Spotify says of a device at this volume, playing this song.
    fn at_volume(device: &str, volume: u8) -> String {
        format!(
            r#"{{"is_playing":true,"progress_ms":1000,"shuffle_state":false,"repeat_state":"off",
            "device":{{"id":"{device}","volume_percent":{volume}}},
            "item":{{"name":"S","uri":"spotify:track:1","duration_ms":200000}}}}"#
        )
    }

    fn volume() -> Option<u8> {
        Report::load().playback.and_then(|now| now.volume)
    }

    /// A pane that shows a song on device `d` at volume 50.
    fn at_fifty() -> crate::ui::Spotify {
        let pane = testing::pane();
        testing::reply(200, &at_volume("d", 50));
        testing::reply(200, "[false]");
        assert!(run(&["poll"]));
        drop(pane);
        crate::ui::Spotify::load()
    }

    #[test]
    fn a_stale_reading_leaves_the_volume_that_was_set() {
        use rexkit_block::RexBlock;
        let mut pane = at_fifty();
        pane.on_key(testing::key("Up"));
        testing::reply(204, "");
        // Spotify still says what it said before.
        testing::reply(200, &at_volume("d", 50));
        assert!(run(&["queued"]));
        assert_eq!(volume(), Some(55));
        // So the next press counts from what was set.
        let mut pane = crate::ui::Spotify::load();
        pane.on_key(testing::key("Up"));
        assert_eq!(volume(), Some(60));
    }

    #[test]
    fn a_volume_is_held_only_for_a_while_and_on_its_device() {
        let pane = at_fifty();
        let set = |ago: u64| {
            Report::update(|report| report.hold(&["volume", "80"], now_ms() - ago));
        };
        let poll = |device: &str| {
            testing::reply(200, &at_volume(device, 20));
            assert!(run(&["poll"]));
            volume()
        };
        set(0);
        assert_eq!(poll("d"), Some(80));
        assert_eq!(poll("other"), Some(20));
        set(60_000);
        assert_eq!(poll("d"), Some(20));
        // A device that has no volume gets none.
        set(0);
        testing::reply(200, r#"{"device":{"id":"d"},"item":{"name":"S"}}"#);
        assert!(run(&["poll"]));
        assert_eq!(volume(), None);
        drop(pane);
    }

    #[test]
    fn a_volume_that_could_not_be_set_is_not_held() {
        use rexkit_block::RexBlock;
        let mut pane = at_fifty();
        pane.on_key(testing::key("Up"));
        testing::reply_nothing();
        testing::reply(200, &at_volume("d", 50));
        assert!(run(&["queued"]));
        assert_eq!(volume(), Some(50));
        // Nor one whose command never started.
        testing::break_starting();
        pane.on_key(testing::key("Up"));
        testing::reply(200, &at_volume("d", 50));
        assert!(run(&["poll"]));
        assert_eq!(volume(), Some(50));
    }

    #[test]
    fn stale_readings_leave_shuffle_repeat_and_the_place_in_the_song() {
        use rexkit_block::RexBlock;
        let mut pane = at_fifty();
        for key in ["s", "x", "Right"] {
            pane.on_key(testing::key(key));
        }
        let poll = || {
            testing::reply(200, &at_volume("d", 50));
            assert!(run(&["poll"]));
            Report::load().playback.unwrap_or_default()
        };
        let now = poll();
        assert_eq!((now.shuffle, now.repeat.as_str()), (true, "context"));
        assert!(now.progress_ms >= 11_000, "{}", now.progress_ms);
        // Once the song has been moved on in another way, what Spotify says counts.
        pane.on_key(testing::key("n"));
        assert_eq!(poll().progress_ms, 1000);
    }

    fn playing() -> Option<bool> {
        Report::load().playback.map(|now| now.playing)
    }

    #[test]
    fn a_stale_reading_leaves_the_song_paused() {
        use rexkit_block::RexBlock;
        let mut pane = at_fifty();
        pane.on_key(testing::key("Space"));
        testing::reply(204, "");
        // Spotify still says that it plays, and that it can't resume.
        let stale =
            at_volume("d", 50).replacen('{', r#"{"actions":{"disallows":{"resuming":true}},"#, 1);
        testing::reply(200, &stale);
        assert!(run(&["pause"]));
        assert_eq!(playing(), Some(false));
        let disallows = Report::load().playback.map(|now| now.disallows);
        assert_eq!(disallows, Some(Vec::new()));
    }

    #[test]
    fn a_pause_is_dropped_on_failure_and_for_another_song_device_or_command() {
        use rexkit_block::RexBlock;
        let poll = |device: &str| {
            testing::reply(200, &at_volume(device, 50));
            assert!(run(&["poll"]));
            playing()
        };
        let mut pane = at_fifty();
        pane.on_key(testing::key("Space"));
        testing::reply_nothing();
        testing::reply(200, &at_volume("d", 50));
        assert!(run(&["pause"]));
        assert_eq!(playing(), Some(true));
        let pause = |pane: &mut crate::ui::Spotify| {
            Report::update(|report| report.hold(&["pause"], now_ms()));
            assert_eq!(poll("d"), Some(false));
            pane.on_key(testing::key("w"));
        };
        pause(&mut pane);
        assert_eq!(poll("other"), Some(true));
        // Another song is playing: its reading counts.
        testing::reply(200, &at_volume("d", 50).replace("track:1", "track:2"));
        testing::reply(200, "[false]");
        assert!(run(&["poll"]));
        assert_eq!(playing(), Some(true));
        assert_eq!(poll("d"), Some(false));
        // Skipped, maybe to the same song anew.
        pane.on_key(testing::key("n"));
        assert_eq!(poll("d"), Some(true));
        // Soloist plays, without a hold of its own.
        pause(&mut pane);
        pane.on_options(serde_json::json!({ "player": "soloist" }));
        pane.on_key(testing::key("Space"));
        assert_eq!(poll("d"), Some(true));
    }

    #[test]
    fn a_liked_song_plays_within_liked_songs() {
        testing::login();
        testing::reply(200, r#"{"id":"me"}"#);
        testing::reply(204, "");
        testing::reply(200, SONG);
        testing::reply(200, "[false]");
        assert!(run(&["liked", "spotify:track:1,spotify:track:2"]));
        let body = testing::body(1).unwrap_or_default();
        assert_eq!(body["context_uri"], "spotify:user:me:collection");
        assert_eq!(body["offset"]["uri"], "spotify:track:1");
    }

    #[test]
    fn liked_songs_are_sent_one_by_one_when_their_context_is_refused() {
        testing::login();
        testing::reply(200, r#"{"id":"me"}"#);
        testing::reply(400, r#"{"error":{"message":"Invalid context uri"}}"#);
        testing::reply(204, "");
        testing::reply(200, SONG);
        testing::reply(200, "[false]");
        assert!(run(&["liked", "spotify:track:1,spotify:track:2"]));
        let body = testing::body(2).unwrap_or_default();
        assert_eq!(body["uris"][1], "spotify:track:2");
        assert_eq!(Report::load().problem, None);
    }

    /// What Spotify says is next.
    fn queue_of(songs: &[u8]) -> String {
        let item = |id: &u8| format!(r#"{{"type":"track","name":"N","uri":"spotify:track:{id}"}}"#);
        let songs: Vec<String> = songs.iter().map(item).collect();
        format!(r#"{{"queue":[{}]}}"#, songs.join(","))
    }

    fn skips() -> usize {
        let sent = testing::requests();
        sent.iter().filter(|one| one.url.ends_with("/next")).count()
    }

    #[test]
    fn skips_to_a_song_of_the_queue_and_no_further_than_shown() {
        for (queue, shown, expected) in [
            (&[2, 3, 4][..], "3", 3),
            // Songs ended since the list was shown.
            (&[4, 5], "3", 1),
            // The same song twice: the one that was shown.
            (&[4, 3, 4], "3", 3),
            // It is further off than shown, or gone.
            (&[9, 9, 9, 4], "3", 0),
            (&[2, 3], "3", 0),
        ] {
            testing::login();
            let before = skips();
            testing::reply(200, &queue_of(queue));
            for _ in 0..expected {
                testing::reply(204, "");
            }
            testing::reply(200, &SONG.replace("track:1", "track:4"));
            // Asked only of a song not met before.
            if Report::load().saved.is_none() {
                testing::reply(200, "[false]");
            }
            assert!(run(&["skip", shown, "spotify:track:4"]));
            assert_eq!(skips() - before, expected, "{queue:?}");
            let problem = Report::load().problem;
            assert_eq!(problem.is_some(), expected == 0, "{queue:?}: {problem:?}");
        }
    }

    #[test]
    fn asks_what_plays_next_and_keeps_ten() {
        testing::login();
        let item = r#"{"type":"track","uri":"spotify:track:2","name":"N\u001bx"}"#;
        let queue = format!(r#"{{"queue":[{}]}}"#, [item; 12].join(","));
        let noted = |after: &str| {
            UpNext {
                after: after.to_owned(),
                rows: Vec::new(),
            }
            .save();
        };
        noted("a");
        testing::reply(200, &queue);
        assert!(run(&["up-next", "a"]));
        let kept = UpNext::load();
        assert_eq!((kept.after.as_str(), kept.rows.len()), ("a", UP_NEXT));
        assert_eq!(kept.rows[0].name, "Nx");
        assert_eq!(urls(), ["/me/player/queue"]);
        // The song changed while it was on its way.
        noted("b");
        testing::reply(200, &queue);
        assert!(run(&["up-next", "a"]));
        assert_eq!(UpNext::load().rows.len(), 0);
        // Without an answer it is not asked again, but after a wait it is.
        testing::reply_nothing();
        assert!(run(&["up-next", "b"]));
        assert_eq!(UpNext::load().after, "b");
        testing::reply_with(429, &["Retry-After: 7"], "");
        assert!(run(&["up-next", "b"]));
        assert_eq!(UpNext::load().after, "");
        assert!(Report::load().wait_until_ms > now_ms());
    }

    #[test]
    fn queueing_and_shuffling_forget_what_plays_next() {
        testing::login();
        let noted = || {
            UpNext {
                after: "a".to_owned(),
                rows: Vec::new(),
            }
            .save();
        };
        for (words, forgets) in [
            (&["queue", "spotify:track:1"][..], true),
            (&["shuffle", "true"], true),
            (&["volume", "3"], false),
        ] {
            noted();
            testing::reply(204, "");
            testing::reply(204, "");
            assert!(run(words));
            assert_eq!(UpNext::load().after.is_empty(), forgets, "{words:?}");
        }
        // A command that failed changed nothing.
        noted();
        testing::reply_nothing();
        assert!(run(&["shuffle", "true"]));
        assert_eq!(UpNext::load().after, "a");
        // Soloist takes orders itself.
        assert!(store::write(&store::path("soloist.json"), &"soloist").is_ok());
        assert!(store::write(&store::path("live.json"), &(now_ms(), true)).is_ok());
        testing::program_says(true, "");
        assert!(run(&["shuffle", "true"]));
        assert_eq!(UpNext::load().after, "");
    }

    #[test]
    fn starts_the_last_song_when_there_is_nothing_to_resume() {
        testing::login();
        let song = Playback {
            uri: "spotify:track:1".to_owned(),
            album_uri: "spotify:album:2".to_owned(),
            progress_ms: 3000,
            ..Playback::default()
        };
        for _ in 0..=RESUMES {
            testing::reply(500, r#"{"error":{"message":"Server error."}}"#);
        }
        testing::reply(204, "");
        assert_eq!(resume("d", Some(&song)), Ok(()));
        let body = testing::body(testing::requests().len() - 1).unwrap_or_default();
        assert_eq!(body["context_uri"], "spotify:album:2");
        assert_eq!(body["offset"]["uri"], "spotify:track:1");
        assert_eq!(body["position_ms"], 3000);
    }

    #[test]
    fn a_playlist_may_be_named_like_the_flag() {
        testing::login();
        opened(Source::Liked, &[]);
        for words in [
            &["create", HERE][..],
            &["rename", "spotify:playlist:p", HERE],
        ] {
            testing::reply(200, "{}");
            testing::reply(200, r#"{"items":[]}"#);
            assert!(run(words));
        }
        let sent = testing::requests();
        let named = (0..sent.len())
            .filter_map(testing::body)
            .filter(|body| body["name"] == HERE);
        assert_eq!(named.count(), 2);
    }

    #[test]
    fn a_list_opened_anew_drops_the_rows_of_the_one_before() {
        testing::login();
        opened(Source::Liked, &[]);
        let page = r#"{"items":[{"track":{"type":"track","uri":"a"}}]}"#;
        testing::reply(200, page);
        // Opened again while the page is on its way.
        testing::while_sending(|| {
            Listing::update(|listing| listing.generation += 1);
        });
        let source = serde_json::to_string(&Source::Liked).unwrap_or_default();
        assert!(run(&["list", &source, "0", "0"]));
        assert_eq!(Listing::load().rows.len(), 0);
        testing::reply(200, page);
        assert!(run(&["list", &source, "0", "1"]));
        assert_eq!(Listing::load().rows.len(), 1);
    }

    #[test]
    fn a_reload_leaves_a_list_that_was_opened_anew() {
        testing::login();
        opened(Source::Liked, &[("song", "old")]);
        testing::reply(204, "");
        testing::reply(200, r#"{"items":[]}"#);
        testing::while_sending(|| {
            testing::while_sending(|| {
                Listing::update(|listing| listing.generation += 1);
            });
        });
        assert!(run(&["remove", "spotify:playlist:p", "spotify:track:1"]));
        assert_eq!(Listing::load().rows.len(), 1);
    }

    #[test]
    fn plays_with_a_soloist_that_it_starts() {
        testing::login();
        assert!(store::write(&store::path("soloist.json"), &PathBuf::from("soloist")).is_ok());
        testing::reply(200, r#"{"devices":[]}"#);
        testing::next_process(None, "");
        testing::reply(200, r#"{"devices":[{"id":"d","name":"Rex"}]}"#);
        testing::reply(204, "");
        testing::reply(204, "");
        // For the listener.
        testing::next_process(None, "");
        assert!(run(&[HERE, "play"]));
        assert_eq!(testing::requests()[2].method, "PUT");
        assert_eq!(testing::ran().len(), 3);
    }

    #[test]
    fn following_says_who_and_unfollowing_reloads() {
        testing::login();
        opened(Source::Library, &[("playlist", "spotify:playlist:p")]);
        testing::reply(200, "[false]");
        testing::reply(200, "");
        assert!(run(&["save", "spotify:playlist:p"]));
        assert_eq!(Listing::load().note.as_deref(), Some("Following N."));
        testing::reply(200, "[true]");
        testing::reply(200, "");
        testing::reply(200, r#"{"items":[]}"#);
        assert!(run(&["save", "spotify:playlist:p"]));
        let listing = Listing::load();
        assert_eq!(listing.note.as_deref(), Some("Unfollowed N."));
        // Only the parts of the library are left.
        assert!(listing.rows.iter().all(|row| row.kind.is_empty()));
    }

    #[test]
    fn a_reload_keeps_every_page_that_was_loaded() {
        testing::login();
        let source = Source::Liked;
        opened(source, &[]);
        Listing::update(|listing| listing.next = Some(100));
        testing::reply(204, "");
        let page = |uri: &str| {
            format!(r#"{{"next":"more","items":[{{"track":{{"type":"track","uri":"{uri}"}}}}]}}"#)
        };
        testing::reply(200, &page("a"));
        testing::reply(200, &page("b"));
        assert!(run(&["remove", "spotify:playlist:p", "spotify:track:1"]));
        let listing = Listing::load();
        assert_eq!((listing.rows.len(), listing.next), (2, Some(100)));
        assert_eq!(listing.note.as_deref(), Some("Removed."));
    }
}
