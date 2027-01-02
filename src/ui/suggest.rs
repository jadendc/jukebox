//! What the box under the search box lists while words are typed in it, over what shows.
//!
//! It is the same request as the search screen's, asked once the typing has rested, and kept for
//! that screen, so that going on to it asks nothing more.

use super::{find::rest_ms, Spotify};
use crate::{
    api::{self, Source, Tab},
    kept_lists, link,
    state::Listing,
    store::{self, now_ms},
};

const FILE: &str = "suggest.json";
/// The fewest characters that are asked about.
const LEAST: usize = 2;

fn source(query: &str) -> Source {
    Source::Search {
        query: query.to_owned(),
        tab: Tab::All,
    }
}

/// Why `query` is not asked about, which the box says instead of looking forever.
pub(super) fn unasked(query: &str) -> Option<&'static str> {
    if link::uri(query).is_some() {
        Some("Press enter to open the link.")
    } else if query.chars().count() < LEAST {
        Some("Type one more letter.")
    } else {
        None
    }
}

/// What was found for `query`. `None` where something else was asked for last.
pub(super) fn found(query: &str) -> Option<Listing> {
    let kept: Listing = store::load(FILE).unwrap_or_default();
    (kept.source == Some(source(query))).then_some(kept)
}

/// Asks Spotify. Runs in the background.
pub(crate) fn fetch(query: &str) {
    let answer = api::list(&source(query), 0).map_err(|err| err.to_string());
    // Dropped if more has been typed since.
    let Some(mut listing) = found(query) else {
        return;
    };
    listing.add(answer);
    let _ = store::save(FILE, &listing);
}

impl Spotify {
    /// The words typed in the open box. `None` while it lists the picks.
    pub(super) fn suggesting(&self) -> Option<String> {
        self.screen.dropdown?;
        let typed = self.screen.input.text().trim().to_owned();
        (!typed.is_empty()).then_some(typed)
    }

    /// Asks about what is typed once the typing has rested. Called on each tick.
    pub(super) fn want_suggest(&mut self) {
        let Some(query) = self.suggesting() else {
            return;
        };
        let rested = now_ms() >= self.screen.typed_ms.saturating_add(rest_ms());
        if self.screen.typed_ms == 0 || !rested {
            return;
        }
        self.screen.typed_ms = 0;
        if unasked(&query).is_some() || !self.logged_in {
            return;
        }
        if found(&query).is_some_and(|listing| listing.problem.is_none()) {
            return;
        }
        // One searched for just now is still there.
        let young = kept_lists::show(&source(&query), 0).filter(|listing| !listing.loading);
        let ask = young.is_none();
        let listing = young.unwrap_or_else(|| Listing {
            source: Some(source(&query)),
            loading: true,
            read: kept_lists::stamp(),
            ..Listing::default()
        });
        if store::save(FILE, &listing).is_ok() && ask {
            self.start(&["suggest", &query]);
        }
    }

    /// Goes on from the box to the screen with all that was found.
    pub(super) fn view_all(&mut self) {
        let query = self.screen.input.text().trim().to_owned();
        // Kept as a searched list is, so that the screen shows it without asking again.
        let whole = found(&query).filter(|listing| !listing.loading && listing.problem.is_none());
        if let Some(listing) = whole {
            kept_lists::keep(&listing);
        }
        self.screen.dropdown = None;
        self.search();
        self.submit_search();
    }
}

#[cfg(test)]
#[path = "suggest_tests.rs"]
mod tests;
