//! The list behind songs that are sent by themselves: top songs, recently played and saved
//! episodes. Spotify has no context for them and tells only a short queue, so the list is kept
//! here as a `Window` of its own, for what shows under the player.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{
    api::{self, Found, Source, Window},
    background::MOST,
    store,
};
use serde::{Deserialize, Serialize};

/// Songs sent at once. They have to fit on a command line.
pub(crate) const SENT: usize = 50;
/// The songs kept before the one that plays.
const BEHIND: usize = 20;
/// Stands where Spotify would name what plays. It is never sent to Spotify.
const CONTEXT: &str = "jukebox:list";

#[derive(Debug, Serialize, Deserialize)]
struct Held {
    source: Source,
    rows: Vec<Found>,
    /// Where the page after these starts, if there is one.
    next: Option<u32>,
    /// The place of the last song that was sent.
    stops: u32,
}

/// The name of a list that is held. `None` for those that Spotify can tell the order of.
const fn name(source: &Source) -> Option<&'static str> {
    match source {
        Source::TopSongs | Source::TopSongsMonth | Source::TopSongsYear => Some("Your top songs"),
        Source::Recent => Some("Recently played"),
        Source::Episodes => Some("Saved episodes"),
        _ => None,
    }
}

/// Whether `context` is that of a held list, which Spotify knows nothing of.
pub(crate) fn is(context: &str) -> bool {
    context == CONTEXT
}

fn load() -> Option<Held> {
    store::load("held.json")
}

fn save(held: &Held) {
    let _ = store::save("held.json", held);
}

pub(crate) fn forget() {
    let _ = std::fs::remove_file(store::path("held.json"));
}

/// The place of the last of the songs sent from `at` on.
fn last_sent(at: usize, songs: usize) -> u32 {
    u32::try_from(songs.min(at + SENT).saturating_sub(1)).unwrap_or(u32::MAX)
}

/// Keeps `rows` of `source`, played from the one at `at`, if it is a list to hold. Any other
/// takes the place of the one kept.
pub(crate) fn keep(source: &Source, rows: Vec<Found>, at: usize, next: Option<u32>) {
    if name(source).is_none() {
        return forget();
    }
    let stops = last_sent(at, rows.len());
    let rows = rows.into_iter().zip(0_u32..);
    save(&Held {
        source: source.clone(),
        rows: rows.map(|(row, at)| Found { at, ..row }).collect(),
        next,
        stops,
    });
}

/// Notes that the songs from the place `from` on were sent again.
pub(crate) fn sent(from: u32) {
    if let Some(mut held) = load() {
        held.stops = last_sent(usize::try_from(from).unwrap_or(0), held.rows.len());
        save(&held);
    }
}

/// The held list around the song `uri`, last known to be at `near`. Gets the next page first
/// when too few songs are left for a whole send. `None` when the list doesn't have the song.
pub(crate) fn window(uri: &str, near: u32) -> Option<Window> {
    let mut held = load()?;
    let found = held.rows.iter().filter(|row| row.uri == uri);
    let at = found.min_by_key(|row| row.at.abs_diff(near + 1))?.at;
    let index = usize::try_from(at).ok()?;
    let short = held.rows.len() - index < SENT && held.rows.len() < MOST;
    if let Some(from) = held.next.filter(|_| short) {
        // Without it, what is held still shows.
        if let Ok(page) = api::list(&held.source, from) {
            let songs = page.rows.into_iter().filter(|row| !row.uri.is_empty());
            let places = u32::try_from(held.rows.len()).ok()?..;
            let songs: Vec<Found> = songs.zip(places).map(|(r, at)| Found { at, ..r }).collect();
            held.rows.extend(songs);
            held.next = page.next;
            save(&held);
        }
    }
    let total = held.rows.len() + usize::from(held.next.is_some());
    Some(Window {
        context: CONTEXT.to_owned(),
        name: name(&held.source)?.to_owned(),
        total: u32::try_from(total).ok()?,
        at,
        rows: held.rows.split_off(index.saturating_sub(BEHIND)),
        stops: Some(held.stops),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    fn songs(range: std::ops::Range<u32>) -> Vec<Found> {
        range
            .map(|n| Found {
                uri: format!("spotify:track:{n}"),
                ..Found::default()
            })
            .collect()
    }

    fn page(range: std::ops::Range<u32>, total: u32) -> String {
        let items: Vec<String> = range
            .map(|n| format!(r#"{{"type":"track","name":"S{n}","uri":"spotify:track:{n}"}}"#))
            .collect();
        format!(r#"{{"total":{total},"items":[{}]}}"#, items.join(","))
    }

    #[test]
    fn gives_the_songs_around_the_one_that_plays() {
        keep(&Source::TopSongs, songs(0..100), 52, None);
        let window = window("spotify:track:52", 0).unwrap_or_default();
        assert_eq!((window.at, window.total, window.stops), (52, 100, Some(99)));
        assert_eq!(window.rows.first().map(|row| row.at), Some(32));
        assert_eq!(window.rows.last().map(|row| row.at), Some(99));
        assert_eq!(window.name, "Your top songs");
        sent(10);
        assert_eq!(load().map(|held| held.stops), Some(59));
        assert_eq!(super::window("spotify:track:200", 0), None);
    }

    #[test]
    fn gets_the_next_page_before_too_few_songs_are_left() {
        testing::login();
        keep(&Source::TopSongs, songs(0..100), 52, Some(100));
        testing::reply(200, &page(100..150, 150));
        let window = window("spotify:track:52", 51).unwrap_or_default();
        assert_eq!(window.rows.last().map(|row| row.at), Some(149));
        // All of it is there now, and a whole send is left.
        assert_eq!(window.total, 150);
        assert!(testing::requests()[0].url.ends_with("offset=100"));
        assert!(super::window("spotify:track:60", 59).is_some());
        assert_eq!(testing::requests().len(), 1);
    }

    #[test]
    fn a_page_that_fails_leaves_what_is_held() {
        testing::login();
        keep(&Source::Recent, songs(0..3), 0, Some(7));
        testing::reply(500, "");
        let window = window("spotify:track:1", 0).unwrap_or_default();
        // One more than is held says that the end is not here.
        assert_eq!((window.rows.len(), window.total), (3, 4));
    }

    #[test]
    fn only_lists_without_a_context_are_held() {
        keep(&Source::Episodes, songs(0..3), 0, None);
        assert!(window("spotify:track:1", 0).is_some());
        keep(&Source::Liked, songs(0..3), 0, None);
        assert_eq!(window("spotify:track:1", 0), None);
        sent(1);
        assert!(load().is_none());
    }
}
