//! New releases of the followed artists. Spotify has no list of them, so each artist is asked in
//! turn, which costs requests: only when the list is opened, at most once a day, and no more than
//! `ARTISTS` artists. Those left out come first the next time.

use super::{
    catalog::{followed_artists, id, library_page},
    send, Error, Found, Page, API,
};
use crate::{
    store::{self, now_ms, Lock},
    sys,
};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// The most artists asked at once, each with a request for albums and one for singles.
const ARTISTS: usize = 25;
/// The rows kept, the newest first.
const ROWS: usize = 60;
const DAY_MS: u64 = 86_400_000;
/// Between requests, to keep under Spotify's rate.
const GAP: Duration = Duration::from_millis(100);

#[derive(Debug, Default, Serialize, Deserialize)]
struct Kept {
    /// When all this was last looked for.
    at_ms: u64,
    /// When each artist was asked.
    asked: Vec<(String, u64)>,
    /// Each with its date after its artists, which also orders them.
    rows: Vec<(String, Found)>,
}

impl Kept {
    fn asked_at(&self, uri: &str) -> u64 {
        let found = self.asked.iter().find(|one| one.0 == uri);
        found.map_or(0, |one| one.1)
    }

    fn page(self) -> Page {
        Page {
            rows: self.rows.into_iter().map(|row| row.1).collect(),
            ..Page::default()
        }
    }

    fn add(&mut self, date: String, mut row: Found) {
        if self.rows.iter().any(|one| one.1.uri == row.uri) {
            return;
        }
        row.by = format!("{} · {date}", row.by);
        row.at = 0;
        self.rows.push((date, row));
    }

    fn save(&mut self) {
        self.rows.sort_by(|a, b| b.0.cmp(&a.0));
        self.rows.truncate(ROWS);
        let _ = store::save("releases.json", self);
    }
}

fn load() -> Kept {
    store::load("releases.json").unwrap_or_default()
}

/// The albums or singles of an artist, each with its release date.
fn releases(artist: &str, group: &str) -> Result<Vec<(String, Found)>, Error> {
    let url = format!(
        "{API}/artists/{}/albums?include_groups={group}&limit=10",
        id(artist)
    );
    let body = send("GET", &url, None)?;
    let dates: Vec<(String, String)> = body["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let date = item["release_date"].as_str()?;
            Some((item["uri"].as_str()?.to_owned(), super::clean(date)))
        })
        .collect();
    let rows = library_page(&body, None, 0, 10).rows;
    Ok(rows
        .into_iter()
        .map(|row| {
            let date = dates.iter().find(|date| date.0 == row.uri);
            (date.map_or_else(String::new, |date| date.1.clone()), row)
        })
        .collect())
}

pub(super) fn page() -> Result<Page, Error> {
    // A second opening waits, and then finds the answer of the first.
    let step = Duration::from_millis(100);
    let Some(_turn) = Lock::take("releases.lock", Duration::from_secs(120), 900, step) else {
        return Ok(load().page());
    };
    let mut kept = load();
    let now = now_ms();
    if now < kept.at_ms.saturating_add(DAY_MS) {
        return Ok(kept.page());
    }
    let followed = followed_artists()?.rows;
    kept.asked
        .retain(|one| followed.iter().any(|row| row.uri == one.0));
    let mut due: Vec<&str> = followed
        .iter()
        .map(|row| row.uri.as_str())
        .filter(|uri| now >= kept.asked_at(uri).saturating_add(DAY_MS))
        .collect();
    due.sort_by_key(|uri| kept.asked_at(uri));
    let mut answered = false;
    for artist in due.into_iter().take(ARTISTS) {
        for group in ["album", "single"] {
            sys::sleep(GAP);
            match releases(artist, group) {
                Ok(rows) => {
                    answered = true;
                    for (date, row) in rows {
                        kept.add(date, row);
                    }
                }
                // What was found stays, and the next opening goes on.
                Err(err @ Error::Wait(_)) => {
                    kept.save();
                    return Err(err);
                }
                // With none so far, there may be no network.
                Err(err) if !answered => return Err(err),
                Err(_) => {}
            }
        }
        kept.asked.retain(|one| one.0 != artist);
        kept.asked.push((artist.to_owned(), now));
    }
    kept.at_ms = now;
    kept.save();
    Ok(kept.page())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    fn artists(count: usize) -> String {
        let items: Vec<String> = (0..count)
            .map(|at| format!(r#"{{"type":"artist","uri":"spotify:artist:{at}","name":"A"}}"#))
            .collect();
        format!(r#"{{"artists":{{"items":[{}]}}}}"#, items.join(","))
    }

    fn albums(uri: &str, date: &str) -> String {
        format!(
            r#"{{"items":[{{"type":"album","uri":"{uri}","name":"N","release_date":"{date}",
            "artists":[{{"name":"A"}}]}}]}}"#
        )
    }

    #[test]
    fn newest_come_first_and_are_kept_for_a_day() {
        testing::login();
        testing::reply(200, &artists(1));
        testing::reply(200, &albums("spotify:album:old", "2001-01-01"));
        testing::reply(200, &albums("spotify:album:new", "2024-05-06"));
        let rows = page().map(|page| page.rows).unwrap_or_default();
        let by: Vec<&str> = rows.iter().map(|row| row.by.as_str()).collect();
        assert_eq!(by, ["A · 2024-05-06", "A · 2001-01-01"]);
        assert_eq!(testing::requests().len(), 3);
        assert_eq!(page().map(|page| page.rows.len()), Ok(2));
        assert_eq!(testing::requests().len(), 3);
    }

    #[test]
    fn requests_are_capped_and_the_rest_come_next() {
        testing::login();
        testing::reply(200, &artists(ARTISTS + 3));
        for _ in 0..ARTISTS * 2 {
            testing::reply(200, r#"{"items":[]}"#);
        }
        assert!(page().is_ok());
        assert_eq!(testing::requests().len(), 1 + ARTISTS * 2);
        let mut kept = load();
        kept.at_ms = 0;
        kept.save();
        testing::reply(200, &artists(ARTISTS + 3));
        for _ in 0..6 {
            testing::reply(200, r#"{"items":[]}"#);
        }
        assert!(page().is_ok());
        assert_eq!(testing::requests().len(), 2 + ARTISTS * 2 + 6);
    }

    #[test]
    fn a_wait_stops_and_no_network_says_so() {
        testing::login();
        testing::reply(200, &artists(2));
        testing::reply(200, &albums("spotify:album:a", "2020"));
        testing::reply_with(429, &["Retry-After: 4"], "");
        assert_eq!(page(), Err(Error::Wait(4)));
        assert_eq!((load().rows.len(), load().at_ms), (1, 0));
        // The wait is over.
        assert!(std::fs::remove_file(store::path("limits.json")).is_ok());
        testing::reply(200, &artists(1));
        testing::reply_nothing();
        assert!(matches!(page(), Err(Error::Other(_))));
    }
}
