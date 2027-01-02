//! What the background processes write and the pane reads.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{
    api::{About, Found, Page, Playback, Source, Window},
    kept_lists,
    store::{self, Lock},
    thumbs,
};
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, fs};

/// What is playing, as last heard from Spotify.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Report {
    pub(crate) playback: Option<Playback>,
    pub(crate) fetched_at_ms: u64,
    pub(crate) problem: Option<String>,
    /// Whether the song with this URI is in the library.
    #[serde(default)]
    pub(crate) saved: Option<(String, bool)>,
    /// Spotify asked for no requests until then.
    pub(crate) wait_until_ms: u64,
    /// Asks in a row that got no answer.
    #[serde(default)]
    pub(crate) failures: u8,
    /// What played before nothing did, to start again with.
    #[serde(default)]
    pub(crate) last: Option<Playback>,
    /// What a key on the player just did, such as copying a link.
    #[serde(default)]
    pub(crate) note: Option<String>,
    /// What was just set on the pane.
    #[serde(default)]
    pub(crate) held: Vec<Held>,
    /// The song that was just picked, shown until Spotify says that it plays.
    #[serde(default)]
    pub(crate) picked: Option<Picked>,
    /// Shuffle as chosen while nothing played, until something does.
    #[serde(default)]
    pub(crate) shuffle: Option<bool>,
}

/// A song that shows before Spotify plays it.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Picked {
    song: Playback,
    /// What showed before, to go back to.
    before: Option<Playback>,
    at_ms: u64,
}

/// How long no reading may undo what was set. Spotify often answers with what was before.
const HOLD_MS: u64 = 5000;

/// A value that was set, such as `volume` 60.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Held {
    what: String,
    value: String,
    /// Where it was set. Another device has its own.
    device: String,
    /// The song, which a seek, a play or a pause is only of.
    song: String,
    at_ms: u64,
}

/// The value that the command `words` sets, and what of.
pub(crate) fn setting<'a>(words: &[&'a str]) -> Option<(&'a str, &'a str)> {
    match *words {
        ["play"] => Some(("playing", "true")),
        ["pause"] => Some(("playing", "false")),
        [what, value] => Some((what, value)),
        _ => None,
    }
}

impl Report {
    /// Turns what is known of whether `uri` is saved the other way round.
    pub(crate) fn flip_saved(&mut self, uri: &str) {
        if let Some((known, saved)) = &mut self.saved {
            if known == uri {
                *saved = !*saved;
            }
        }
    }

    pub(crate) fn load() -> Self {
        store::load("report.json").unwrap_or_default()
    }

    pub(crate) fn save(&self) {
        // If this fails, the pane shows the last report, and asks again later.
        let _ = store::save("report.json", self);
    }

    /// Changes the saved report, while no other process does.
    pub(crate) fn update(change: impl FnOnce(&mut Self)) -> Self {
        Self::update_if(|report| {
            change(report);
            true
        })
    }

    /// The same, but only writes when `change` says that there is something to.
    pub(crate) fn update_if(change: impl FnOnce(&mut Self) -> bool) -> Self {
        let _lock = Lock::brief("report.lock");
        let mut report = Self::load();
        if change(&mut report) {
            report.save();
        }
        report
    }

    /// Shows `song` as playing from now on.
    pub(crate) fn pick(&mut self, song: Playback, now: u64) {
        let before = self
            .picked
            .take()
            .map_or_else(|| self.playback.clone(), |old| old.before);
        self.picked = Some(Picked {
            song,
            before,
            at_ms: now,
        });
        self.fetched_at_ms = now;
        self.keep_held(now);
    }

    /// Goes back to what showed before the pick, as nothing was sent.
    pub(crate) fn unpick(&mut self) {
        if let Some(picked) = self.picked.take() {
            self.playback = picked.before;
        }
    }

    /// Keeps the picked song over a reading that is from before it.
    fn keep_picked(&mut self, now: u64) {
        let playing = self.playback.as_ref().map(|one| one.uri.as_str());
        let Some(picked) = &self.picked else {
            return;
        };
        if now >= picked.at_ms + HOLD_MS || playing == Some(picked.song.uri.as_str()) {
            self.picked = None;
            return;
        }
        // The device and what is set on it stay as they were read.
        let read = self.playback.take().or_else(|| picked.before.clone());
        let device = read.unwrap_or_default();
        self.playback = Some(Playback {
            device: device.device,
            device_id: device.device_id,
            volume: device.volume,
            shuffle: device.shuffle,
            repeat: device.repeat,
            ..picked.song.clone()
        });
    }

    /// Keeps what the command `words` sets, if it sets a value.
    pub(crate) fn hold(&mut self, words: &[&str], now: u64) {
        let (Some((what, value)), Some(playback)) = (setting(words), &self.playback) else {
            return;
        };
        self.held
            .retain(|held| held.what != what && now < held.at_ms + HOLD_MS);
        self.held.push(Held {
            what: what.to_owned(),
            value: value.to_owned(),
            device: playback.device_id.clone(),
            song: playback.uri.clone(),
            at_ms: now,
        });
    }

    /// Puts what was set back over a reading taken at `now`.
    pub(crate) fn keep_held(&mut self, now: u64) {
        self.keep_picked(now);
        let Some(playback) = &mut self.playback else {
            return;
        };
        let fresh = |held: &&Held| now < held.at_ms + HOLD_MS && held.device == playback.device_id;
        for held in self.held.iter().filter(fresh) {
            match held.what.as_str() {
                // Not on a device that says it has none.
                "volume" if playback.volume.is_some() => playback.volume = held.value.parse().ok(),
                "shuffle" => playback.shuffle = held.value == "true",
                "repeat" => playback.repeat.clone_from(&held.value),
                "playing" if held.song == playback.uri => {
                    let playing = held.value == "true";
                    if playback.playing != playing {
                        playback.playing = playing;
                        // These are about the state before, and would hide the button.
                        playback
                            .disallows
                            .retain(|what| what != "pausing" && what != "resuming");
                    }
                }
                "seek" if held.song == playback.uri => {
                    let moved = if playback.playing {
                        now.saturating_sub(held.at_ms)
                    } else {
                        0
                    };
                    let to: u64 = held.value.parse().unwrap_or_default();
                    playback.progress_ms = to.saturating_add(moved).min(playback.duration_ms);
                }
                _ => {}
            }
        }
    }

    /// Lets readings count again, for what `of` picks.
    pub(crate) fn release(&mut self, of: impl Fn(&str, &str) -> bool) {
        self.held.retain(|held| !of(&held.what, &held.value));
    }

    /// How far into the song it is now. It moves on between reports while music plays.
    pub(crate) fn progress_ms(&self, now: u64) -> u64 {
        self.playback.as_ref().map_or(0, |playback| {
            let since = if playback.playing {
                now.saturating_sub(self.fetched_at_ms)
            } else {
                0
            };
            playback
                .progress_ms
                .saturating_add(since)
                .min(playback.duration_ms)
        })
    }
}

/// The most rows loaded to sort or filter a list.
pub(crate) const ALL: usize = 500;
/// The same for Liked Songs, so that a filter covers them: forty requests at the most.
pub(crate) const LIKED: usize = 2000;

/// The list on screen.
#[derive(Debug, Default, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)] // Unrelated to one another.
pub(crate) struct Listing {
    pub(crate) source: Option<Source>,
    /// Rows are on their way.
    pub(crate) loading: bool,
    /// The rows are from before, and the fresh ones have yet to take their place.
    #[serde(default)]
    pub(crate) stale: bool,
    /// The rows are of a search that is still being typed, which is not worth keeping.
    #[serde(default)]
    pub(crate) typed: bool,
    /// The rows of the first page.
    #[serde(default)]
    pub(crate) first: usize,
    /// When the first rows were asked for, and the changes made until then (see `kept_lists`).
    #[serde(default)]
    pub(crate) read: (u64, u64),
    pub(crate) rows: Vec<Found>,
    /// What a key just did, such as saving.
    #[serde(default)]
    pub(crate) note: Option<String>,
    /// Explicit ones left out of the rows.
    #[serde(default)]
    pub(crate) hidden: u32,
    /// Where the rows after these start, if there are more.
    pub(crate) next: Option<u32>,
    pub(crate) problem: Option<String>,
    /// About the album or playlist that the rows are of.
    #[serde(default)]
    pub(crate) about: Option<About>,
    /// Every page is wanted, to sort or filter them.
    #[serde(default)]
    pub(crate) all: bool,
    /// Rows are wanted up to this one.
    #[serde(default)]
    pub(crate) until: usize,
    /// Counts the lists put on screen, so that rows asked for by an earlier one are dropped.
    #[serde(default)]
    pub(crate) generation: u64,
}

impl Listing {
    pub(crate) fn load() -> Self {
        store::load("list.json").unwrap_or_default()
    }

    pub(crate) fn save(&self) {
        let _ = store::save("list.json", self);
    }

    /// Changes the saved list, while no other process does.
    pub(crate) fn update(change: impl FnOnce(&mut Self)) -> Self {
        let _lock = Lock::brief("list.lock");
        let mut listing = Self::load();
        change(&mut listing);
        listing.save();
        listing
    }

    /// The most rows that are loaded to sort, filter or search it.
    pub(crate) fn most(&self) -> usize {
        if self.source == Some(Source::Liked) {
            LIKED
        } else {
            ALL
        }
    }

    /// Whether more than `loaded` rows are wanted.
    pub(crate) fn wants(&self, loaded: usize) -> bool {
        self.all && loaded < self.most() || loaded < self.until
    }

    /// Adds what Spotify answered.
    pub(crate) fn add(&mut self, answer: Result<Page, String>) {
        self.loading = false;
        match answer {
            Ok(page) => {
                let mut rows = page.rows;
                // A song that was played again is on a later page too.
                if self.source == Some(Source::Recent) {
                    rows.retain(|new| self.rows.iter().all(|row| row.uri != new.uri));
                }
                if self.rows.is_empty() {
                    self.first = rows.len();
                }
                self.rows.extend(rows);
                self.hidden += page.hidden;
                self.next = page.next;
                // Only the first page brings it.
                self.about = page.about.or_else(|| self.about.take());
                if let (Some(Source::Album { .. }), Some(about)) = (&self.source, &self.about) {
                    for row in self.rows.iter_mut().filter(|row| row.image.is_empty()) {
                        row.image.clone_from(&about.image);
                    }
                }
                self.problem = None;
            }
            Err(problem) => self.problem = Some(problem),
        }
    }
}

/// What plays after the song, as last asked for. It has a file of its own, so that it can't disturb
/// the list on screen.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub(crate) struct UpNext {
    /// The song that played when this was asked for.
    pub(crate) after: String,
    /// What Spotify said the song plays in, then. It may say the right one only later.
    #[serde(default)]
    pub(crate) context: String,
    pub(crate) rows: Vec<Found>,
    /// Where it is in the playlist or album that plays.
    #[serde(default)]
    pub(crate) window: Window,
    /// Why each of `rows` is there, where Soloist says so.
    #[serde(default)]
    pub(crate) sources: Vec<String>,
    /// The songs before, where Soloist says so.
    #[serde(default)]
    pub(crate) before: Vec<Found>,
}

impl UpNext {
    pub(crate) fn load() -> Self {
        store::load("upnext.json").unwrap_or_default()
    }

    pub(crate) fn save(&self) {
        let _ = store::save("upnext.json", self);
    }

    /// Has it asked for again, but keeps what played.
    pub(crate) fn stale() {
        let mut kept = Self::load();
        kept.after.clear();
        kept.save();
    }

    /// Has it asked for again, when a player next wants it.
    pub(crate) fn forget() {
        let _ = fs::remove_file(store::path("upnext.json"));
    }
}

/// Commands that have to reach Spotify in the order in which they were given.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Queue(VecDeque<Vec<String>>);

impl Queue {
    fn load() -> Self {
        store::load("queue.json").unwrap_or_default()
    }

    fn update<T>(change: impl FnOnce(&mut Self) -> T) -> T {
        let _lock = Lock::brief("queue.lock");
        let mut queue = Self::load();
        let result = change(&mut queue);
        let _ = store::save("queue.json", &queue);
        result
    }

    fn add(&mut self, words: &[&str]) {
        // Only the last of several of a kind in a row matters.
        let kind = |word: &str| match word {
            "seek" => Some(0),
            "volume" => Some(1),
            "play" | "pause" => Some(2),
            "shuffle" => Some(3),
            "repeat" => Some(4),
            _ => None,
        };
        if let Some(new) = words.first().and_then(|word| kind(word)) {
            if self.0.back().and_then(|last| kind(&last[0])) == Some(new) {
                self.0.pop_back();
            }
        }
        self.0
            .push_back(words.iter().map(ToString::to_string).collect());
    }

    pub(crate) fn push(words: &[&str]) {
        Self::update(|queue| queue.add(words));
    }

    pub(crate) fn pop() -> Option<Vec<String>> {
        Self::update(|queue| queue.0.pop_front())
    }

    pub(crate) fn is_empty() -> bool {
        Self::load().0.is_empty()
    }

    pub(crate) fn clear() {
        Self::update(|queue| queue.0.clear());
    }
}

/// Clears what was saved about the account that logged out. Settings stay.
pub(crate) fn forget() {
    Report::default().save();
    Listing::default().save();
    for name in [
        "cover.json",
        "cover.png",
        "top.json",
        "top.png",
        "about.json",
        "about.png",
        "info.json",
        "photo.json",
        "photo.png",
        "page.json",
        "page.png",
        "lyrics.json",
        "lyrics-asked.json",
        "queue.json",
        "sleep.json",
        "before.json",
        "upnext.json",
        "places.json",
        "asked.json",
        "me.json",
        "screen.json",
        crate::ui::drawer::file(crate::ui::drawer::Drawer::Recent),
        crate::ui::drawer::file(crate::ui::drawer::Drawer::Devices),
        "popped.json",
        "hearts.json",
        "releases.json",
        // Or another client ID would be held back by this one's wait.
        "limits.json",
    ] {
        let _ = fs::remove_file(store::path(name));
    }
    thumbs::forget();
    crate::art::forget();
    kept_lists::forget();
    store::remove_partial();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_last_of_several_seeks_waits() {
        let mut queue = Queue::default();
        for words in [["seek", "1"], ["seek", "2"], ["volume", "3"], ["seek", "4"]] {
            queue.add(&words);
        }
        let kept: Vec<&str> = queue.0.iter().map(|words| words[1].as_str()).collect();
        assert_eq!(kept, ["2", "3", "4"]);
    }

    #[test]
    fn songs_of_an_album_get_its_picture_on_every_page() {
        let mut listing = Listing {
            source: Some(Source::Album {
                uri: "a".to_owned(),
                name: "A".to_owned(),
            }),
            ..Listing::default()
        };
        let page = |about| Page {
            hidden: 0,
            rows: vec![Found::default()],
            about,
            next: None,
        };
        let about = About {
            image: "picture".to_owned(),
            ..About::default()
        };
        listing.add(Ok(page(Some(about))));
        listing.add(Ok(page(None)));
        let images: Vec<_> = listing.rows.iter().map(|row| row.image.as_str()).collect();
        assert_eq!(images, ["picture", "picture"]);
    }

    #[test]
    fn progress_moves_only_while_playing() {
        let playback = Playback {
            playing: true,
            progress_ms: 1000,
            duration_ms: 5000,
            ..Playback::default()
        };
        let mut report = Report {
            playback: Some(playback),
            fetched_at_ms: 10_000,
            ..Report::default()
        };
        assert_eq!(report.progress_ms(12_000), 3000);
        assert_eq!(report.progress_ms(60_000), 5000);
        if let Some(playback) = &mut report.playback {
            playback.playing = false;
        }
        assert_eq!(report.progress_ms(12_000), 1000);
    }
}
