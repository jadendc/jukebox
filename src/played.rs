//! What was played lately: the playlists, albums and artists, the last first. The library shows
//! them above its rows, and can be sorted by them. Asked for in the background when the library
//! is opened, and only so often.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{
    api::{self, clean, Error},
    history,
    state::Report,
    store::{self, now_ms},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{cell::RefCell, rc::Rc};

const FILE: &str = "played.json";
/// An answer is good for this long.
const FRESH_MS: u64 = 5 * 60_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Played {
    pub(crate) uri: String,
    /// Empty for a playlist, whose name the answer doesn't have.
    pub(crate) name: String,
    /// The cover of an album.
    #[serde(default)]
    pub(crate) image: String,
}

#[derive(Default, Serialize, Deserialize)]
struct Kept {
    at_ms: u64,
    all: Vec<Played>,
}

thread_local! {
    /// Read once, as the rows are arranged several times for each event.
    static KEPT: RefCell<Option<Rc<Vec<Played>>>> = const { RefCell::new(None) };
}

fn read() -> Kept {
    store::read(&store::path(FILE)).unwrap_or_default()
}

pub(crate) fn all() -> Rc<Vec<Played>> {
    KEPT.with_borrow_mut(|kept| Rc::clone(kept.get_or_insert_with(|| Rc::new(read().all))))
}

/// What a song was played in, once for each.
fn parse(body: &Value) -> Vec<Played> {
    let mut all: Vec<Played> = Vec::new();
    for item in body["items"].as_array().into_iter().flatten() {
        let Some(uri) = item["context"]["uri"].as_str() else {
            continue;
        };
        if all.iter().any(|one| one.uri == uri) {
            continue;
        }
        let track = &item["track"];
        let named = [&track["album"], &track["artists"][0]];
        let name = if uri.ends_with(":collection") {
            "Liked Songs"
        } else {
            let of = named.iter().find(|one| one["uri"] == uri);
            of.and_then(|one| one["name"].as_str()).unwrap_or_default()
        };
        all.push(Played {
            uri: uri.to_owned(),
            name: clean(name),
            image: if uri.starts_with("spotify:album:") {
                api::thumb_url(&track["album"]["images"])
            } else {
                String::new()
            },
        });
    }
    all
}

/// Asks Spotify, if what is kept is old. Runs in the background.
pub(crate) fn refresh() {
    if now_ms() < read().at_ms.saturating_add(FRESH_MS) {
        return;
    }
    match api::get("me/player/recently-played?limit=50") {
        Ok(body) => {
            history::backfill(&body);
            let kept = Kept {
                at_ms: now_ms(),
                all: parse(&body),
            };
            if store::write(&store::path(FILE), &kept).is_ok() {
                KEPT.set(None);
            }
        }
        Err(Error::Wait(seconds)) => {
            Report::update(|report| report.wait_until_ms = now_ms() + seconds * 1000);
        }
        // Without it, the library is as it was.
        Err(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    #[test]
    fn keeps_each_context_once_with_the_names_that_are_told() {
        testing::login();
        testing::reply(
            200,
            r#"{"items":[
            {"context":{"uri":"spotify:album:a"},"track":{"album":{"uri":"spotify:album:a","name":"Al"}}},
            {"context":{"uri":"spotify:playlist:p"},"track":{}},
            {"context":{"uri":"spotify:album:a"},"track":{}},
            {"context":null,"track":{}},
            {"context":{"uri":"spotify:user:u:collection"},"track":{}}]}"#,
        );
        refresh();
        let names: Vec<_> = all().iter().map(|one| one.name.clone()).collect();
        assert_eq!(names, ["Al", "", "Liked Songs"]);
        // Not asked again so soon.
        refresh();
        assert_eq!(testing::requests().len(), 1);
    }

    #[test]
    fn a_wait_is_heeded() {
        testing::login();
        testing::reply_with(429, &["Retry-After: 9"], "");
        refresh();
        assert!(Report::load().wait_until_ms > now_ms());
        assert!(all().is_empty());
    }
}
