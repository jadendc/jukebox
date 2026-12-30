//! The slow work, done in a process of its own.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{
    api::{self, Error, Playback, Source},
    cover, live, lyrics, soloist,
    state::{Listing, Report},
    store::now_ms,
};
use std::{thread, time::Duration};

/// Spotify takes a moment to do what it was told.
const SETTLE: Duration = Duration::from_millis(500);

/// Added to a command that plays music, to play it with Soloist.
pub(crate) const HERE: &str = "--soloist";

/// Does the work that `words` names. `false` if they name none.
pub(crate) fn run(words: &[&str]) -> bool {
    // Soloist takes orders itself, and its events then say what changed.
    let asked = words.strip_suffix(&[HERE]).unwrap_or(words);
    if live::active() && soloist::ctl(asked) {
        return true;
    }
    match *words {
        ["list", source, offset] => {
            if let (Ok(source), Ok(offset)) = (serde_json::from_str(source), offset.parse()) {
                list(&source, offset);
            }
        }
        ["lyrics-fetch"] => {
            if let Some(song) = Report::load().playback {
                lyrics::fetch(&song);
            }
        }
        ["poll"] => refresh(None),
        [ref command @ .., HERE] => return play_here(command),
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
                edited(done, "Moved.", failed);
            }
        }
        _ => {
            let Some(done) = change(words, None) else {
                return false;
            };
            thread::sleep(SETTLE);
            refresh(done.err());
        }
    }
    true
}

/// Plays on this computer, and then listens to the Soloist that does it.
fn play_here(words: &[&str]) -> bool {
    let (done, started) = match soloist::device() {
        Ok((id, child)) => match change(words, Some(&id)) {
            Some(done) => (done, Some((id, child))),
            None => return false,
        },
        Err(err) => (Err(err), None),
    };
    thread::sleep(SETTLE);
    refresh(done.err());
    if let Some((id, child)) = started {
        if child.is_some() || !live::listening() {
            live::follow(child, &id);
        }
    }
    true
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
        ["songs", uris] => api::play_songs(&uris.split(',').collect::<Vec<_>>(), device),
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
    let mut report = Report::load();
    report.problem = failed.map(|err| err.to_string());
    match read {
        Ok(playback) => {
            if let Some(song) = &playback {
                decorate(&mut report, song);
            }
            report.playback = playback;
            report.fetched_at_ms = now_ms();
        }
        Err(err) => {
            if let Error::Wait(seconds) = err {
                report.wait_until_ms = now_ms() + seconds * 1000;
            }
            report.problem = Some(err.to_string());
        }
    }
    report.save();
}

/// Gets what a new song needs: its cover, and once, whether it is in the library. Without
/// permission, no heart shows.
pub(crate) fn decorate(report: &mut Report, song: &Playback) {
    cover::fetch(&song.image);
    if report
        .saved
        .as_ref()
        .is_some_and(|(known, _)| *known == song.uri)
    {
        return;
    }
    if let Ok(saved) = api::is_saved(&song.uri) {
        report.saved = Some((song.uri.clone(), saved));
    }
}

fn save(uri: &str) {
    let done = api::toggle_saved(uri);
    let mut report = Report::load();
    let mut listing = Listing::load();
    match done {
        Ok(saved) => {
            report.saved = report
                .saved
                .map(|old| if old.0 == uri { (old.0, saved) } else { old });
            let word = if saved { "Saved to" } else { "Removed from" };
            listing.note = Some(format!("{word} your library."));
        }
        Err(err) => {
            report.problem = Some(err.to_string());
            listing.note = Some(err.to_string());
        }
    }
    report.save();
    listing.save();
}

/// Says how a change to a playlist went, and `reload`s the list that it changed.
fn edited(done: Result<(), Error>, says: &str, reload: bool) {
    let mut listing = Listing::load();
    listing.note = Some(done.map_or_else(|err| err.to_string(), |()| says.to_owned()));
    listing.save();
    let Some(source) = listing.source.filter(|_| reload) else {
        return;
    };
    // Spotify takes a moment to show what it was told.
    thread::sleep(SETTLE);
    let answer = api::list(&source, 0).map_err(|err| err.to_string());
    let mut listing = Listing::load();
    if listing.source.as_ref() == Some(&source) {
        listing.rows.clear();
        listing.add(answer);
        listing.save();
    }
}

fn list(source: &Source, offset: u32) {
    let answer = api::list(source, offset).map_err(|err| err.to_string());
    let mut listing = Listing::load();
    // Another list may have been opened meanwhile.
    if listing.source.as_ref() == Some(source) {
        listing.add(answer);
        listing.save();
    }
}
