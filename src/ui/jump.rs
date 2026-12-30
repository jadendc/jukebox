//! Jumping in a long list: `'` and then a letter goes to the next row that starts with it.
//! A key of its own comes first, as most letters already do something.

use super::{
    view::{visible, Sort},
    Spotify,
};
use rexkit_block::KeyEvent;

/// The key that comes before the letter.
const PREFIX: &str = "'";

impl Spotify {
    /// Waits for the letter. `false` if the key isn't the prefix.
    pub(super) fn jump_prefix(&mut self, event: &KeyEvent) -> bool {
        if event.key != PREFIX || event.ctrl || event.alt {
            return false;
        }
        self.disarm();
        self.screen.jumping = true;
        let says = "Jump to: press a letter.".to_owned();
        self.update_listing(|listing| listing.note = Some(says));
        true
    }

    /// The key after the prefix. Anything but a letter or digit only takes the prefix back.
    pub(super) fn jump_letter(&mut self, event: &KeyEvent) {
        self.disarm();
        let mut chars = event.key.chars();
        let letter = chars.next().filter(|c| c.is_alphanumeric());
        let (Some(letter), None) = (letter, chars.next()) else {
            return;
        };
        let letter: String = letter.to_lowercase().collect();
        let listing = self.listing();
        let rows = visible(&listing, &self.screen);
        let starts = |at: usize| {
            let row = &listing.rows[rows[at]];
            let text = if self.screen.sort == Sort::By {
                &row.by
            } else {
                &row.name
            };
            // Past quotes, brackets and such.
            let text = text.trim_start_matches(|c: char| !c.is_alphanumeric());
            !row.kind.is_empty() && text.to_lowercase().starts_with(&letter)
        };
        // From the row after the selected one, and round to it.
        let after = self.screen.list.selected + 1;
        let found = (0..rows.len())
            .map(|n| (after + n) % rows.len())
            .find(|&at| starts(at));
        if let Some(at) = found {
            self.screen.list.selected = at;
            let page = self.page();
            self.screen.list.settle(rows.len(), page);
            return;
        }
        let says = if listing.next.is_some() && listing.rows.len() < listing.most() {
            self.load_rest();
            format!("No {letter} yet: loading the rest, then try again.")
        } else {
            format!("Nothing starts with {letter}.")
        };
        self.update_listing(|listing| listing.note = Some(says));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        api::{Found, Source},
        state::Listing,
        testing,
    };
    use rexkit_block::RexBlock;

    fn showing(names: &[&str], next: Option<u32>) -> Spotify {
        let mut pane = testing::pane();
        pane.open(Source::Liked);
        Listing::update(|listing| {
            listing.loading = false;
            listing.next = next;
            listing.rows = names
                .iter()
                .map(|name| Found {
                    kind: "song".to_owned(),
                    name: (*name).to_owned(),
                    uri: format!("spotify:track:{name}"),
                    ..Found::default()
                })
                .collect();
        });
        pane
    }

    fn press(pane: &mut Spotify, keys: &[&str]) {
        for key in keys {
            pane.on_key(testing::key(key));
        }
    }

    #[test]
    fn goes_to_the_next_row_of_a_letter_and_round() {
        let mut pane = showing(&["Alpha", "Lima", "\"Low\"", "Zulu"], None);
        // Also letters that do something by themselves.
        for row in [1, 2, 1] {
            press(&mut pane, &["'", "l"]);
            assert_eq!(pane.screen.list.selected, row);
        }
        assert!(!pane.screen.lyrics_open);
        press(&mut pane, &["'", "z"]);
        assert_eq!(pane.screen.list.selected, 3);
        press(&mut pane, &["'", "q"]);
        assert!(testing::screen(&pane).contains("Nothing starts with q."));
        press(&mut pane, &["'", "Esc"]);
        assert_eq!(pane.screen.list.selected, 3);
        assert_eq!(pane.screen.trail.len(), 1);
    }

    #[test]
    fn asks_for_the_rest_of_a_list_only_when_not_found() {
        let mut pane = showing(&["Alpha"], Some(50));
        press(&mut pane, &["'", "a"]);
        assert_eq!(testing::started().len(), 1);
        press(&mut pane, &["'", "m"]);
        assert_eq!(testing::started()[1][2], "50");
        assert!(Listing::load().all);
    }
}
