//! Spotify's "too many requests": a record of which request got each, and what is held back for
//! it. No ID, name or search text goes in it.

use super::API;
use crate::store::{self, now_ms, Lock};
use serde::{Deserialize, Serialize};

const FILE: &str = "limits.json";
const KEPT: usize = 50;
/// The latest of them, which `doctor` lists.
const SHOWN: usize = 5;
/// The words of the paths asked for. Any other part of a path may be an ID or a name.
const WORDS: [&str; 28] = [
    "albums",
    "artists",
    "audiobooks",
    "chapters",
    "contains",
    "devices",
    "episodes",
    "following",
    "images",
    "items",
    "library",
    "me",
    "next",
    "pause",
    "play",
    "player",
    "playlists",
    "previous",
    "queue",
    "recently-played",
    "repeat",
    "search",
    "seek",
    "shows",
    "shuffle",
    "top",
    "tracks",
    "volume",
];

#[derive(Serialize, Deserialize)]
struct Limit {
    at_ms: u64,
    method: String,
    path: String,
    retry_after: u64,
}

impl Limit {
    /// The seconds still to wait, rounded up.
    const fn left(&self, now: u64) -> u64 {
        let wait = self.retry_after.saturating_mul(1000);
        let spent = now.saturating_sub(self.at_ms);
        wait.saturating_sub(spent).div_ceil(1000)
    }
}

fn load() -> Vec<Limit> {
    store::load(FILE).unwrap_or_default()
}

/// The path of `url`, with `{id}` for what isn't a word of the API, and without the query.
fn path_of(url: &str) -> String {
    let path = url.strip_prefix(API).unwrap_or_default();
    let path = path.split('?').next().unwrap_or_default();
    path.split('/')
        .filter(|part| !part.is_empty())
        .map(|part| if WORDS.contains(&part) { part } else { "{id}" })
        .collect::<Vec<_>>()
        .join("/")
}

pub(super) fn record(method: &str, url: &str, retry_after: u64) {
    let _lock = Lock::brief("limits.lock");
    let mut all = load();
    all.push(Limit {
        at_ms: now_ms(),
        method: method.to_owned(),
        path: path_of(url),
        retry_after,
    });
    all.drain(..all.len().saturating_sub(KEPT));
    let _ = store::save(FILE, &all);
}

/// The seconds for which this request is held back. Only reading is: the rest is what the user
/// asked for with a press, which must not be lost.
pub(super) fn held(method: &str, url: &str) -> Option<u64> {
    if method != "GET" {
        return None;
    }
    let (path, now) = (path_of(url), now_ms());
    load()
        .iter()
        .filter(|one| one.method == method && one.path == path)
        .map(|one| one.left(now))
        .max()
        .filter(|&left| left > 0)
}

/// What `doctor` says of the record.
pub(crate) fn summary() -> String {
    let all = load();
    if all.is_empty() {
        return "none recorded".to_owned();
    }
    let now = now_ms();
    let latest = all.iter().rev().take(SHOWN).map(|one| {
        let ago = now.saturating_sub(one.at_ms) / 60_000;
        format!(
            "\n  {} {}: {ago} min ago, asked to wait {}s",
            one.method, one.path, one.retry_after
        )
    });
    format!(
        "{} recorded, the latest first:{}",
        all.len(),
        latest.collect::<String>()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{add, get, Error};
    use crate::testing;

    fn limited(path: &str) {
        testing::reply_with(429, &["Retry-After: 7"], "");
        assert_eq!(get(path), Err(Error::Wait(7)));
    }

    #[test]
    fn only_the_endpoint_that_asked_to_wait_is_held_back() {
        testing::login();
        limited("artists/first/albums?limit=10");
        // Another artist is the same endpoint.
        let again = get("artists/second/albums");
        assert!(matches!(again, Err(Error::Wait(1..=7))), "{again:?}");
        assert_eq!(testing::requests().len(), 1);
        testing::reply(200, "{}");
        assert!(get("artists/first").is_ok());
        assert_eq!(testing::requests().len(), 2);
    }

    #[test]
    fn a_command_is_always_sent() {
        testing::login();
        for _ in 0..2 {
            testing::reply_with(429, &["Retry-After: 7"], "");
            assert_eq!(
                add("spotify:playlist:p", "spotify:track:1"),
                Err(Error::Wait(7))
            );
        }
        assert_eq!(testing::requests().len(), 2);
        // Nor does it hold back reading the same path.
        testing::reply(200, "{}");
        assert!(get("playlists/p/items").is_ok());
    }

    #[test]
    fn asks_again_once_the_wait_is_over() {
        testing::login();
        limited("me/player");
        let mut all = load();
        all[0].at_ms -= 7000;
        assert!(store::save(FILE, &all).is_ok());
        testing::reply(200, "{}");
        assert!(get("me/player").is_ok());
        assert_eq!(testing::requests().len(), 2);
    }

    #[test]
    fn the_record_has_no_ids_or_search_text_and_is_short() {
        testing::login();
        for (path, kept) in [
            (
                "me/player/queue?uri=spotify%3Atrack%3Asecret",
                "me/player/queue",
            ),
            ("search?type=track&q=secret", "search"),
            ("playlists/secret/items", "playlists/{id}/items"),
            ("artists/secret/albums?limit=10", "artists/{id}/albums"),
            ("tracks/secret", "tracks/{id}"),
            ("me/library/contains?uris=secret", "me/library/contains"),
            ("users/secret", "{id}/{id}"),
        ] {
            assert_eq!(path_of(&format!("{API}/{path}")), kept);
        }
        limited("playlists/secret/items?q=secret");
        let file = std::fs::read_to_string(store::path(FILE)).unwrap_or_default();
        assert!(file.contains("playlists/{id}/items"), "{file}");
        for secret in ["secret", "token", "q="] {
            assert!(!file.contains(secret), "{file}");
        }
        assert!(summary().contains("GET playlists/{id}/items: 0 min ago, asked to wait 7s"));
        // Without the header, the wait is the usual one.
        for _ in 0..KEPT {
            record("PUT", API, 30);
        }
        assert_eq!(load().len(), KEPT);
        testing::reply(429, "");
        assert_eq!(get("me"), Err(Error::Wait(30)));
        assert_eq!(load().last().map(|one| one.retry_after), Some(30));
    }
}
