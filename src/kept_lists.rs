//! The rows of lists seen before, kept on this computer. A list opened again shows them at once.
//! Young ones are taken as they are, to spare Spotify's limits, and the others as stale ones, until
//! Spotify's answer takes their place (see `background`). A file for each, so that opening one
//! reads no other, and only so many and so much: the longest unwritten go first.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{
    api::{About, Found, Source},
    auth, settings,
    state::Listing,
    store::{self, now_ms, Lock},
};
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

/// The most lists kept, and the most bytes that they take together.
const MOST: usize = 30;
const BYTES: u64 = 3 << 20;
/// How long rows are taken to be as Spotify has them.
const FRESH_MS: u64 = 5 * 60_000;
/// Counts the changes made here, each of which may make any list out of date.
const EDITED: &str = "edited.json";

#[derive(Debug, Serialize, Deserialize)]
struct Entry {
    /// Rows read with explicit ones left out are of no use once they show, and the other way round.
    hide_explicit: bool,
    source: Source,
    rows: Vec<Found>,
    about: Option<About>,
    next: Option<u32>,
    hidden: u32,
    /// The rows of the first page.
    first: usize,
    /// See `stamp`. Missing in older files, which makes them old.
    #[serde(default)]
    read: (u64, u64),
}

/// What plays next, the devices and a choice of playlists are only right as they are now.
const fn keeps(source: &Source) -> bool {
    !matches!(
        source,
        Source::Queue
            | Source::Devices
            | Source::Stations
            | Source::Recap
            | Source::RecapOf { .. }
            | Source::AddTo { .. }
    )
}

fn dir() -> PathBuf {
    store::path("lists")
}

fn file(source: &Source) -> Option<PathBuf> {
    let of = serde_json::to_vec(source).ok()?;
    let name = store::digest(of);
    Some(dir().join(format!("{}.json", &name[..32])))
}

fn edited() -> u64 {
    store::load(EDITED).unwrap_or_default()
}

/// To note before rows are asked for: the time, and the changes made until then.
pub(crate) fn stamp() -> (u64, u64) {
    (now_ms(), edited())
}

/// Has every kept list asked for again, after a change.
pub(crate) fn expire() {
    let _lock = Lock::brief("edited.lock");
    let _ = store::save(EDITED, &(edited() + 1));
}

/// Whether rows with this stamp need not be asked for. What was played changes by itself.
fn young(source: &Source, (at_ms, edits): (u64, u64)) -> bool {
    let age = now_ms().checked_sub(at_ms);
    *source != Source::Recent && edits == edited() && age.is_some_and(|age| age < FRESH_MS)
}

/// The list of `source` as it was. A young one is whole. Else it is to show until the fresh rows
/// are here, with only as many rows as will be asked for, the first page or up to `until`, so that
/// they cost no more requests.
pub(crate) fn show(source: &Source, until: usize) -> Option<Listing> {
    let mut entry: Entry = store::read(&file(source).filter(|_| keeps(source))?)?;
    let current = entry.source == *source && entry.hide_explicit == settings::get().hide_explicit;
    let young = young(source, entry.read);
    // A young one goes on from `next`, so it needs every row before that.
    if !young {
        entry.rows.truncate(entry.first.max(until));
    }
    (current && !entry.rows.is_empty()).then(|| Listing {
        source: Some(entry.source),
        first: entry.first,
        rows: entry.rows,
        about: entry.about,
        next: entry.next,
        hidden: entry.hidden,
        loading: !young,
        stale: !young,
        read: entry.read,
        until,
        ..Listing::default()
    })
}

/// Keeps the rows of `listing`, if they are fresh.
pub(crate) fn keep(listing: &Listing) {
    let fresh = !listing.stale && !listing.typed && listing.problem.is_none() && auth::logged_in();
    let Some(source) = listing.source.clone().filter(|_| fresh) else {
        return;
    };
    let Some(file) = file(&source).filter(|_| keeps(&source)) else {
        return;
    };
    let mut rows = listing.rows.clone();
    // Rows that are cut off leave a gap before `next`, so then it is never young.
    let cut = rows.len() > listing.most();
    rows.truncate(listing.most());
    let entry = Entry {
        hide_explicit: settings::get().hide_explicit,
        source,
        rows,
        about: listing.about.clone(),
        next: listing.next,
        hidden: listing.hidden,
        first: listing.first,
        read: if cut { (0, 0) } else { listing.read },
    };
    if store::write(&file, &entry).is_ok() {
        trim();
    }
}

/// Removes what is over the caps, the longest unwritten first.
fn trim() {
    let mut files: Vec<_> = fs::read_dir(dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let data = entry.metadata().ok()?;
            Some((data.modified().ok()?, data.len(), entry.path()))
        })
        .collect();
    files.sort_by_key(|file| std::cmp::Reverse(file.0));
    let mut bytes = 0;
    for (at, (_, size, path)) in files.into_iter().enumerate() {
        bytes += size;
        if at >= MOST || bytes > BYTES {
            let _ = fs::remove_file(path);
        }
    }
}

/// Removes all that is kept.
pub(crate) fn forget() {
    let _ = fs::remove_dir_all(dir());
    crate::held::forget();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{state::ALL, testing};

    fn playlist(name: &str) -> Source {
        Source::Playlist {
            uri: format!("spotify:playlist:{name}"),
            name: name.to_owned(),
        }
    }

    fn listing(source: Source, songs: usize, name: &str) -> Listing {
        let row = |at: usize| Found {
            name: name.to_owned(),
            uri: format!("spotify:track:{at}"),
            ..Found::default()
        };
        Listing {
            source: Some(source),
            rows: (0..songs).map(row).collect(),
            first: 50,
            next: Some(50),
            ..Listing::default()
        }
    }

    fn rows(source: &Source, until: usize) -> Option<usize> {
        show(source, until).map(|shown| shown.rows.len())
    }

    #[test]
    fn shows_the_first_page_or_as_far_as_is_wanted() {
        testing::login();
        let source = playlist("a");
        assert_eq!(rows(&source, 0), None);
        keep(&listing(source.clone(), 120, "S"));
        assert_eq!(rows(&source, 0), Some(50));
        assert_eq!(rows(&source, 90), Some(90));
        assert!(show(&source, 0).is_some_and(|shown| shown.stale && shown.loading));
        // Not once explicit ones are to be hidden.
        assert!(settings::update(|settings| settings.hide_explicit = true).is_ok());
        assert_eq!(rows(&source, 0), None);
    }

    #[test]
    fn keeps_only_fresh_lists_that_stay_right() {
        testing::login();
        keep(&listing(Source::Queue, 1, "S"));
        keep(&Listing {
            stale: true,
            ..listing(playlist("a"), 1, "S")
        });
        keep(&Listing {
            problem: Some("no".to_owned()),
            ..listing(playlist("b"), 1, "S")
        });
        assert!(!dir().exists());
        assert!(fs::remove_file(store::path("tokens.json")).is_ok());
        keep(&listing(playlist("c"), 1, "S"));
        assert!(!dir().exists());
    }

    #[test]
    fn only_so_many_and_so_much_are_kept() {
        testing::login();
        let count = || fs::read_dir(dir()).map_or(0, Iterator::count);
        for number in 0..MOST + 3 {
            keep(&listing(playlist(&number.to_string()), 1, "S"));
        }
        assert_eq!(count(), MOST);
        forget();
        assert_eq!(count(), 0);
        // Each a megabyte and a bit.
        let long = "x".repeat(2500);
        for number in 0..5 {
            keep(&listing(playlist(&number.to_string()), ALL, &long));
        }
        assert_eq!(count(), 2);
        assert_eq!(rows(&playlist("4"), 0), Some(50));
    }
}
