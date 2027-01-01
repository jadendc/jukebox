//! Several songs picked in a list, to queue them or add them to a playlist: Space picks, or a
//! click at the left of a row.

use super::{view::visible, Mode, Spotify};
use crate::{
    api::{Found, Source},
    state::Listing,
};
use rexkit_block::KeyEvent;

/// The most queued at once: each is a request of its own.
const QUEUED: usize = 20;
/// The most that Spotify adds to a playlist at once.
const ADDED: usize = 100;

fn picks(found: &Found) -> bool {
    matches!(found.kind.as_str(), "song" | "episode") && found.uri.starts_with("spotify:")
}

impl Spotify {
    /// Picks the row, or lets it go. `false` if it can't be picked.
    pub(super) fn toggle_mark(&mut self, found: &Found) -> bool {
        let chooses = matches!(
            self.screen.trail.last(),
            Some(
                Source::AddTo { .. }
                    | Source::Devices
                    | Source::Stations
                    | Source::Recap
                    | Source::RecapOf { .. }
            )
        );
        if chooses || !picks(found) {
            return false;
        }
        let marked = &mut self.screen.marked;
        let before = marked.len();
        marked.retain(|uri| *uri != found.uri);
        if marked.len() == before && marked.len() < ADDED {
            marked.push(found.uri.clone());
        }
        true
    }

    /// The picked ones, in the order of the list.
    fn marked(&self) -> Vec<String> {
        let listing = self.listing();
        let mut all: Vec<String> = Vec::new();
        for at in visible(&listing, &self.screen) {
            let uri = &listing.rows[at].uri;
            if self.screen.marked.contains(uri) && !all.contains(uri) {
                all.push(uri.clone());
            }
        }
        all
    }

    /// What the status line says while some are picked.
    pub(super) fn marked_says(&self) -> Option<String> {
        let count = self.screen.marked.len();
        (count > 0 && matches!(self.screen.mode, Mode::Browse))
            .then(|| format!("{count} picked · e queue · i add to playlist · esc clear"))
    }

    /// Takes Space, and the keys that act on the picked ones. `false` if it isn't one.
    pub(super) fn select_key(&mut self, event: &KeyEvent) -> bool {
        if event.ctrl || event.alt {
            return false;
        }
        let some = !self.screen.marked.is_empty();
        match event.key.as_str() {
            "Space" | " " => {
                let listing = self.listing();
                let shown = visible(&listing, &self.screen);
                let at = shown.get(self.screen.list.selected);
                let Some(found) = at.map(|&at| &listing.rows[at]) else {
                    return false;
                };
                self.disarm();
                // On to the next, to pick several in a run.
                if self.toggle_mark(found) && self.screen.list.selected + 1 < shown.len() {
                    self.screen.list.selected += 1;
                    let page = self.page();
                    self.screen.list.settle(shown.len(), page);
                }
            }
            "e" if some => self.queue_marked(),
            "i" if some => {
                let mut uris = self.marked();
                uris.truncate(ADDED);
                self.add_to_playlist(uris.join(","));
            }
            "Esc" if some => {
                self.disarm();
                self.screen.marked.clear();
            }
            _ => return false,
        }
        true
    }

    fn queue_marked(&mut self) {
        let mut uris = self.marked();
        let left = uris.len().saturating_sub(QUEUED);
        uris.truncate(QUEUED);
        self.disarm();
        self.screen.marked.clear();
        self.start(&["queue-many", &uris.join(",")]);
        if left > 0 {
            let says = format!("Queueing the first {QUEUED}; {left} left out.");
            self.update_listing(|listing: &mut Listing| listing.note = Some(says));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{background, testing};
    use rexkit_block::{MouseKind, RexBlock};

    fn pane(count: usize) -> Spotify {
        let mut pane = testing::pane();
        pane.open(Source::Liked);
        let row = |at: usize| Found {
            kind: "song".to_owned(),
            name: format!("S{at}"),
            uri: format!("spotify:track:{at}"),
            ..Found::default()
        };
        Listing::update(|listing| {
            listing.loading = false;
            listing.rows = (0..count).map(row).collect();
        });
        pane
    }

    fn press(pane: &mut Spotify, keys: &[&str]) {
        for key in keys {
            pane.on_key(testing::key(key));
        }
    }

    fn last() -> Vec<String> {
        let started = testing::started().into_iter();
        let mut done = started.filter(|words| words[0] != "list" && words[0] != "hearts");
        done.next_back().unwrap_or_default()
    }

    #[test]
    fn picked_songs_are_queued_or_added() {
        let mut pane = pane(3);
        press(&mut pane, &["Space", "Space"]);
        assert!(testing::screen(&pane).contains("2 picked"));
        assert_eq!(testing::screen(&pane).matches('✓').count(), 2);
        press(&mut pane, &["e"]);
        assert_eq!(last(), ["queue-many", "spotify:track:0,spotify:track:1"]);
        assert_eq!(pane.screen.marked.len(), 0);
        press(
            &mut pane,
            &["Up", "Up", "Space", "Space", "Space", "Up", "Space", "i"],
        );
        let both = "spotify:track:0,spotify:track:2".to_owned();
        // The third was picked and the second let go.
        assert_eq!(
            pane.screen.trail.last(),
            Some(&Source::AddTo { uri: both.clone() }),
            "{both}"
        );
    }

    #[test]
    fn esc_and_the_margin_clear_and_pick() {
        let mut pane = pane(2);
        let y = pane.rows_from();
        pane.on_mouse(testing::mouse(MouseKind::Down, 2, y));
        assert_eq!(pane.screen.marked, ["spotify:track:0"]);
        press(&mut pane, &["Esc"]);
        assert_eq!(pane.screen.marked.len(), 0);
        assert_eq!(pane.screen.trail.len(), 1);
        // What was picked doesn't come along to the list that back leads to.
        press(&mut pane, &["Space"]);
        pane.go_back();
        assert_eq!(pane.screen.marked.len(), 0);
    }

    #[test]
    fn only_so_many_are_queued() {
        let mut pane = pane(QUEUED + 2);
        for _ in 0..QUEUED + 2 {
            press(&mut pane, &["Space"]);
        }
        press(&mut pane, &["e"]);
        assert_eq!(last()[1].split(',').count(), QUEUED);
        assert!(Listing::load()
            .note
            .is_some_and(|note| note.contains("2 left out")));
    }

    #[test]
    fn each_is_queued_in_turn() {
        testing::login();
        testing::reply(200, "");
        testing::reply(200, "");
        assert!(background::run(&[
            "queue-many",
            "spotify:track:a,spotify:track:b"
        ]));
        assert_eq!(testing::requests().len(), 2);
        assert_eq!(
            Listing::load().note.as_deref(),
            Some("Added 2 to the queue.")
        );
        testing::reply(500, "");
        assert!(background::run(&["queue-many", "spotify:track:c"]));
        assert_eq!(Listing::load().note.as_deref(), Some("Spotify: HTTP 500"));
    }
}
