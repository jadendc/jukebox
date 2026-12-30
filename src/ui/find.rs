//! Searching while typing, and opening what a pasted link names.
//!
//! Each event runs the program anew, so there is no timer of its own: a key notes the time, and
//! the next tick after a short rest searches. Typing on asks nothing.

use super::{recent, travel::Move, Mode, Spotify};
use crate::{api::Source, kept_lists, link, state::Listing, store::now_ms};

/// The rest after the last key. The classic layout keeps its own.
pub(super) fn rest_ms() -> u64 {
    if super::table::on() {
        500
    } else {
        400
    }
}
/// The fewest characters that are searched for before `enter`.
const LEAST: usize = 3;

impl Spotify {
    /// Whether the rows on screen are what `enter` would ask for.
    fn searched(&self) -> bool {
        let typed = self.screen.input.text().trim();
        matches!(
            self.screen.trail.as_slice(),
            [Source::Search { query, tab }] if query == typed && *tab == self.screen.tab
        ) && self.listing().problem.is_none()
    }

    /// Notes that the text of the search box changed. An emptied one has no results.
    pub(super) fn typed(&mut self) {
        self.screen.typed_ms = now_ms();
        if self.screen.input.text().trim().is_empty() && !self.screen.trail.is_empty() {
            self.screen.trail.clear();
            self.screen.recent_at = 0;
            self.new_listing(Listing::default());
        }
    }

    /// Searches once the typing has rested. Called on each tick of a list.
    pub(super) fn want_typed(&mut self) {
        let rested = now_ms() >= self.screen.typed_ms.saturating_add(rest_ms());
        if !matches!(self.screen.mode, Mode::Search) || self.screen.typed_ms == 0 || !rested {
            return;
        }
        self.screen.typed_ms = 0;
        let typed = self.screen.input.text().trim();
        // A link is not words to look for.
        if typed.chars().count() < LEAST || link::uri(typed).is_some() || self.searched() {
            return;
        }
        self.tracked(Move::Other, Self::load_search);
    }

    /// `down` from the search box to the rows.
    pub(super) fn leave_box(&mut self) {
        self.screen.mode = Mode::Browse;
        // A search that was only typed has been used now.
        if self.searched() {
            recent::keep(self.screen.input.text().trim());
        }
    }

    /// `enter` in the search box. What was searched while typing is not asked for again.
    pub(super) fn submit_search(&mut self) {
        let query = self.screen.input.text().trim().to_owned();
        if query.is_empty() || self.open_link(&query) {
            return;
        }
        self.screen.mode = Mode::Browse;
        self.screen.typed_ms = 0;
        recent::keep(&query);
        if self.searched() {
            // Worth keeping now that it is whole.
            let listing = self.update_listing(|listing| listing.typed = false);
            if !listing.loading {
                kept_lists::keep(&listing);
            }
        } else {
            self.load_search();
        }
    }

    /// Asks for what a link or URI names, to open it once known. `false` if `text` is neither.
    pub(super) fn open_link(&mut self, text: &str) -> bool {
        let Some(uri) = link::uri(text) else {
            return false;
        };
        self.screen.mode = Mode::Browse;
        self.screen.typed_ms = 0;
        self.screen.trail = vec![Source::Link { uri }];
        self.screen.follow = true;
        self.load_top();
        true
    }

    /// Opens what the link turned out to be. A song has its page, and an episode stays as a row,
    /// so that nothing plays unasked.
    pub(super) fn follow_link(&mut self) {
        if !self.screen.follow {
            return;
        }
        let listing = self.listing();
        let Some(Source::Link { .. }) = self.screen.trail.last() else {
            self.screen.follow = false;
            return;
        };
        if listing.loading || listing.source.as_ref() != self.screen.trail.last() {
            return;
        }
        self.screen.follow = false;
        let Some(found) = listing.rows.first() else {
            return;
        };
        // Noted for the next pane. The link's own row is not a screen to go back to.
        self.tracked(Move::Travel, |pane| match found.kind.as_str() {
            "song" => pane.open_info(&found.uri),
            "episode" => {}
            _ => {
                pane.screen.trail.clear();
                pane.choose();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        api::{Found, Tab},
        background, testing,
        ui::View,
    };
    use rexkit_block::RexBlock;

    fn press(pane: &mut Spotify, keys: &[&str]) {
        for key in keys {
            pane.on_key(testing::key(key));
        }
    }

    /// The rest is over.
    fn tick(pane: &mut Spotify) {
        if pane.screen.typed_ms > 0 {
            pane.screen.typed_ms -= rest_ms();
        }
        pane.on_tick(1000);
    }

    fn lists() -> Vec<String> {
        let started = testing::started().into_iter();
        started
            .filter(|words| words[0] == "list")
            .map(|words| words[1].clone())
            .collect()
    }

    #[test]
    fn searches_after_a_rest_from_three_letters() {
        let mut pane = testing::pane();
        press(&mut pane, &["/", "a", "b"]);
        tick(&mut pane);
        assert_eq!(lists().len(), 0);
        press(&mut pane, &["c"]);
        // Still typing.
        pane.on_tick(1000);
        assert_eq!(lists().len(), 0);
        tick(&mut pane);
        tick(&mut pane);
        assert_eq!(lists().len(), 1);
        assert!(lists()[0].contains("abc"));
        assert!(Listing::load().typed);
        assert!(matches!(pane.screen.mode, Mode::Search));
        // Enter takes what is there.
        press(&mut pane, &["Enter"]);
        assert_eq!(lists().len(), 1);
        assert!(!Listing::load().typed);
        assert_eq!(recent::kept(), ["abc"]);
        // Going down to the rows notes it too.
        press(&mut pane, &["/", "x", "y", "z"]);
        tick(&mut pane);
        press(&mut pane, &["Down"]);
        assert_eq!(recent::kept(), ["abcxyz", "abc"]);
    }

    #[test]
    fn a_search_made_while_typing_is_what_the_next_pane_shows() {
        let mut pane = testing::pane();
        press(&mut pane, &["/", "a", "b", "c"]);
        tick(&mut pane);
        assert!(crate::settings::update(|settings| settings.tour_seen = true).is_ok());
        let mut next = Spotify::load();
        next.on_init(None);
        assert!(matches!(
            next.screen.trail.as_slice(),
            [Source::Search { query, .. }] if query == "abc"
        ));
    }

    #[test]
    fn an_emptied_box_has_no_results() {
        let mut pane = testing::pane();
        press(&mut pane, &["/", "a", "b", "c"]);
        tick(&mut pane);
        Listing::update(|listing| listing.loading = false);
        press(&mut pane, &["Backspace"]);
        tick(&mut pane);
        assert_eq!(lists().len(), 1);
        press(&mut pane, &["Backspace", "Backspace"]);
        assert_eq!(Listing::load().source, None);
        assert_eq!(pane.screen.trail.len(), 0);
    }

    fn follow(pane: &mut Spotify, link: &str, answer: &str) {
        press(pane, &["/"]);
        pane.on_paste(link);
        testing::reply(200, answer);
        let words = testing::started().pop().unwrap_or_default();
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        crate::once::forget();
        assert!(background::run(&words));
        pane.on_tick(1000);
    }

    #[test]
    fn a_pasted_link_opens_what_it_names() {
        let mut pane = testing::pane();
        follow(
            &mut pane,
            "https://open.spotify.com/album/a1?si=x",
            r#"{"type":"album","name":"Al","uri":"spotify:album:a1"}"#,
        );
        assert!(testing::requests()[0].url.ends_with("/albums/a1"));
        let album = Source::Album {
            uri: "spotify:album:a1".to_owned(),
            name: "Al".to_owned(),
        };
        assert_eq!(pane.screen.trail, [album]);
    }

    #[test]
    fn a_pasted_song_shows_its_page_and_plays_nothing() {
        let mut pane = testing::pane();
        follow(
            &mut pane,
            "spotify:track:t1",
            r#"{"type":"track","name":"S","uri":"spotify:track:t1"}"#,
        );
        assert_eq!(pane.screen.view, View::Info);
        assert!(!testing::started().iter().any(|words| words[0] == "start"));
    }

    #[test]
    fn a_pasted_episode_stays_as_a_row() {
        let mut pane = testing::pane();
        follow(
            &mut pane,
            "spotify:episode:e1",
            r#"{"type":"episode","name":"E","uri":"spotify:episode:e1"}"#,
        );
        assert_eq!(pane.screen.view, View::List);
        assert!(!pane.screen.follow);
        assert!(testing::screen(&pane).contains("Link"));
    }

    #[test]
    fn a_typed_link_is_opened_by_enter_only() {
        let mut pane = testing::pane();
        press(&mut pane, &["/"]);
        pane.screen.input.set("spotify:artist:a1".to_owned());
        pane.typed();
        tick(&mut pane);
        assert_eq!(lists().len(), 0);
        press(&mut pane, &["Enter"]);
        assert!(lists()[0].contains("Link"));
        // Left before the answer.
        press(&mut pane, &["Esc"]);
        pane.follow_link();
        assert!(!pane.screen.follow);
    }

    #[test]
    fn a_top_result_of_everything_has_a_card() {
        let mut pane = testing::pane();
        pane.on_resize(80, 30);
        pane.open(Source::Search {
            query: "so".to_owned(),
            tab: Tab::All,
        });
        Listing::update(|listing| {
            listing.loading = false;
            listing.rows = vec![Found {
                kind: "song".to_owned(),
                name: "So".to_owned(),
                uri: "spotify:track:s".to_owned(),
                ..Found::default()
            }];
        });
        assert!(testing::screen_of(&pane, 80, 30).contains("Top result"));
        pane.screen.trail = vec![Source::Liked];
        Listing::update(|listing| listing.source = Some(Source::Liked));
        assert!(!testing::screen_of(&pane, 80, 30).contains("Top result"));
    }
}
