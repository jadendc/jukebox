//! What the sidebar and Home show: the user's playlists, albums, artists, podcasts and top ones.
//! Kept in a file of its own, and asked for again only once an hour, to spare Spotify's limits.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{
    api::{self, Error, Found, Source},
    played, settings,
    state::Report,
    store::{self, now_ms},
};
use serde::{Deserialize, Serialize};

const FILE: &str = "shelves.json";
const FRESH_MS: u64 = 60 * 60_000;
/// After a failure, or while an answer is on its way.
const RETRY_MS: u64 = 5 * 60_000;
/// The most pages of 50 asked for of each.
const PAGES: usize = 2;

#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Library {
    /// When it was read. Zero makes it due at once.
    at_ms: u64,
    hide_explicit: bool,
    pub(crate) playlists: Vec<Found>,
    pub(crate) albums: Vec<Found>,
    pub(crate) artists: Vec<Found>,
    pub(crate) podcasts: Vec<Found>,
    pub(crate) top_artists: Vec<Found>,
    pub(crate) top_songs: Vec<Found>,
}

impl Library {
    pub(crate) fn load() -> Self {
        let hide_explicit = settings::get().hide_explicit;
        store::load::<Self>(FILE)
            .filter(|kept| kept.hide_explicit == hide_explicit)
            .unwrap_or_else(|| Self {
                hide_explicit,
                ..Self::default()
            })
    }

    /// Whether it was ever answered.
    pub(crate) const fn read(&self) -> bool {
        !(self.playlists.is_empty() && self.albums.is_empty() && self.top_songs.is_empty())
    }

    pub(crate) fn due(&self) -> bool {
        now_ms() >= self.at_ms.saturating_add(FRESH_MS)
    }

    fn save(&self) {
        // Without it, it is asked for again.
        let _ = store::save(FILE, self);
    }
}

/// Notes that it is asked for, so that the next events don't ask too.
pub(crate) fn asked() {
    let mut kept = Library::load();
    kept.at_ms = now_ms() - FRESH_MS + RETRY_MS;
    kept.save();
}

/// Makes it due, after the user changed what is in it.
pub(crate) fn stale() {
    let mut kept = Library::load();
    kept.at_ms = 0;
    kept.save();
}

/// What a row holds, if it can be opened.
pub(crate) fn source_of(found: &Found) -> Option<Source> {
    let (uri, name) = (found.uri.clone(), found.name.clone());
    Some(match found.kind.as_str() {
        "playlist" => Source::Playlist { uri, name },
        "album" => Source::Album { uri, name },
        "artist" => Source::Artist { uri, name },
        "podcast" => Source::Podcast { uri, name },
        "book" => Source::Audiobook { uri, name },
        _ => return found.opens.clone(),
    })
}

fn rows(source: &Source) -> Result<Vec<Found>, Error> {
    let mut page = api::list(source, 0)?;
    for _ in 1..PAGES {
        let Some(next) = page.next else { break };
        let more = api::list(source, next)?;
        page.rows.extend(more.rows);
        page.next = more.next;
    }
    // The library's own parts are not playlists.
    page.rows.retain(|row| !row.uri.is_empty());
    Ok(page.rows)
}

/// Asks Spotify for all of it. Runs in the background.
pub(crate) fn fetch() {
    let mut kept = Library::load();
    let parts = [
        (&mut kept.playlists, Source::Library),
        (&mut kept.albums, Source::SavedAlbums),
        (&mut kept.artists, Source::FollowedArtists),
        (&mut kept.podcasts, Source::Podcasts),
        (&mut kept.top_artists, Source::TopArtists),
        (&mut kept.top_songs, Source::TopSongs),
    ];
    let mut failed = false;
    for (part, source) in parts {
        match rows(&source) {
            Ok(rows) => *part = rows,
            Err(Error::Wait(seconds)) => {
                Report::update(|report| report.wait_until_ms = now_ms() + seconds * 1000);
                failed = true;
                break;
            }
            // What was kept of it stays.
            Err(_) => failed = true,
        }
    }
    kept.at_ms = if failed {
        now_ms() - FRESH_MS + RETRY_MS
    } else {
        now_ms()
    };
    kept.save();
    if !failed {
        played::refresh();
    }
}
