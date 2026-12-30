//! Which songs of the lists are liked. Asked for many at once, and kept, so that scrolling back and
//! forth costs no requests.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{
    api::{self, Error},
    state::Report,
    store::{self, now_ms, Lock},
};
use serde::{Deserialize, Serialize};

/// The most that Spotify takes in one request.
pub(crate) const AT_ONCE: usize = 40;
/// The most songs remembered.
const KEPT: usize = 600;
/// An answer is good for this long, as likes change on other devices too.
const FRESH_MS: u64 = 6 * 3_600_000;
/// One without an answer is asked again after this long, or longer after a refusal.
const ASKED_MS: u64 = 60_000;
const REFUSED_MS: u64 = 600_000;

/// A song, whether it is liked once that is known, and when it was asked or answered.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Heart(String, Option<bool>, u64);

#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Hearts(Vec<Heart>);

impl Hearts {
    pub(crate) fn load() -> Self {
        store::read(&store::path("hearts.json")).unwrap_or_default()
    }

    fn find(&self, uri: &str) -> Option<&Heart> {
        self.0.iter().find(|heart| heart.0 == uri)
    }

    pub(crate) fn liked(&self, uri: &str) -> bool {
        self.find(uri).is_some_and(|heart| heart.1 == Some(true))
    }

    /// Those of `uris` that there is no recent answer or question for, each once.
    pub(crate) fn unknown<'a>(&self, uris: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
        let now = now_ms();
        let mut unknown: Vec<&str> = Vec::new();
        for uri in uris {
            let known = self.find(uri).is_some_and(|heart| {
                let good = if heart.1.is_some() {
                    FRESH_MS
                } else {
                    ASKED_MS
                };
                now < heart.2.saturating_add(good)
            });
            if !known && !unknown.contains(&uri) {
                unknown.push(uri);
            }
        }
        unknown.truncate(AT_ONCE);
        unknown
    }

    fn put(&mut self, uri: &str, liked: Option<bool>, at: u64) {
        // An older answer shows until the new one is here.
        let liked = liked.or_else(|| self.find(uri).and_then(|heart| heart.1));
        self.0.retain(|heart| heart.0 != uri);
        self.0.push(Heart(uri.to_owned(), liked, at));
        let spare = self.0.len().saturating_sub(KEPT);
        self.0.drain(..spare);
    }

    fn update(change: impl FnOnce(&mut Self)) -> Self {
        let _lock = Lock::brief("hearts.lock");
        let mut hearts = Self::load();
        change(&mut hearts);
        let _ = store::write(&store::path("hearts.json"), &hearts);
        hearts
    }

    /// Notes that `uris` are being asked about, so that the next draw doesn't ask too.
    pub(crate) fn ask(uris: &[&str]) -> Self {
        let now = now_ms();
        Self::update(|hearts| {
            for uri in uris {
                // Without the old answer, or it would pass for a fresh one.
                hearts
                    .0
                    .retain(|heart| heart.0 != *uri || heart.1 == Some(true));
                hearts.put(uri, None, now);
            }
        })
    }

    /// What a save or unsave here made of it.
    pub(crate) fn set(uri: &str, liked: bool) {
        Self::update(|hearts| hearts.put(uri, Some(liked), now_ms()));
    }
}

/// Asks Spotify about `uris`. Runs in the background.
pub(crate) fn fetch(uris: &[&str]) {
    let answer = api::saved(uris);
    let now = now_ms();
    match answer {
        Ok(liked) => {
            Hearts::update(|hearts| {
                for (uri, liked) in uris.iter().zip(liked) {
                    hearts.put(uri, Some(liked), now);
                }
            });
        }
        Err(Error::Wait(seconds)) => {
            Report::update(|report| report.wait_until_ms = now + seconds * 1000);
        }
        // Such as a login without the permission.
        Err(_) => {
            Hearts::update(|hearts| {
                for uri in uris {
                    hearts.put(uri, None, now + REFUSED_MS - ASKED_MS);
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{background, testing};

    #[test]
    fn answers_are_kept_and_not_asked_again() {
        testing::login();
        let uris = ["spotify:track:a", "spotify:track:b"];
        let none = Hearts::default();
        assert_eq!(none.unknown(uris.into_iter().chain(uris)), uris);
        assert_eq!(Hearts::ask(&uris).unknown(uris.into_iter()).len(), 0);
        testing::reply(200, "[true,false]");
        assert!(background::run(&["hearts", uris[0], uris[1]]));
        let kept = Hearts::load();
        assert_eq!(uris.map(|uri| kept.liked(uri)), [true, false]);
        assert_eq!(kept.unknown(uris.into_iter()).len(), 0);
        let url = &testing::requests()[0].url;
        assert!(url.ends_with("/me/library/contains?uris=spotify%3Atrack%3Aa,spotify%3Atrack%3Ab"));
        Hearts::set(uris[1], true);
        assert!(Hearts::load().liked(uris[1]));
    }

    #[test]
    fn a_refusal_and_a_wait_are_heeded() {
        testing::login();
        testing::reply(403, "");
        fetch(&["spotify:track:a"]);
        let unknown = Hearts::load();
        let unknown = unknown.unknown(std::iter::once("spotify:track:a"));
        assert_eq!(unknown.len(), 0);
        testing::reply_with(429, &["Retry-After: 9"], "");
        fetch(&["spotify:track:b"]);
        assert!(Report::load().wait_until_ms > now_ms());
    }

    #[test]
    fn only_so_many_are_kept() {
        let mut hearts = Hearts::default();
        for at in 0..KEPT + 5 {
            hearts.put(&at.to_string(), Some(true), 1);
        }
        assert_eq!((hearts.0.len(), hearts.liked("0")), (KEPT, false));
        let uris: Vec<String> = (0..50).map(|at| format!("u{at}")).collect();
        let unknown = hearts.unknown(uris.iter().map(String::as_str));
        assert_eq!(unknown.len(), AT_ONCE);
    }
}
