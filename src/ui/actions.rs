//! What keys do to the rows of a list.

use super::{Spotify, View};
use crate::{
    api::{Found, Source},
    state::Listing,
};

/// Songs sent at once from a list that isn't a playlist or album. They have to fit on a command line.
const SENT_AT_ONCE: usize = 50;

/// Swaps two neighboring rows. Says where the one at `from` was, and before which it goes now, as
/// Spotify counts them. `None` when a row isn't there.
fn shift(rows: &mut [Found], from: usize, to: usize) -> Option<(u32, u32)> {
    if from.max(to) >= rows.len() {
        return None;
    }
    let (at, other) = (rows[from].at, rows[to].at);
    rows.swap(from, to);
    (rows[from].at, rows[to].at) = (at, other);
    Some((at, if to > from { other + 1 } else { other }))
}

impl Spotify {
    fn selected(&self) -> Option<Found> {
        Listing::load().rows.get(self.screen.list.selected).cloned()
    }

    /// Opens what holds songs, and plays a song.
    pub(super) fn choose(&mut self) {
        let Some(found) = self.selected() else {
            return;
        };
        if let Some(source) = found.opens {
            return self.open(source);
        }
        if let Some(Source::AddTo { uri }) = self.screen.trail.last() {
            let uri = uri.clone();
            if !self.screen.added.contains(&found.uri) {
                self.screen.added.push(found.uri.clone());
                self.start(&["add", &found.uri, &uri]);
            }
            return;
        }
        // The artist at the top of their own page plays.
        let here = matches!(self.screen.trail.last(), Some(Source::Artist { uri, .. }) if *uri == found.uri);
        if here {
            return self.play_selected();
        }
        match found.kind.as_str() {
            "device" => self.move_to(&found.uri),
            "playlist" => self.open(Source::Playlist {
                uri: found.uri,
                name: found.name,
            }),
            "album" => self.open(Source::Album {
                uri: found.uri,
                name: found.name,
            }),
            "artist" => self.open(Source::Artist {
                uri: found.uri,
                name: found.name,
            }),
            "podcast" => self.open(Source::Podcast {
                uri: found.uri,
                name: found.name,
            }),
            "book" => self.open(Source::Audiobook {
                uri: found.uri,
                name: found.name,
            }),
            _ => self.play_selected(),
        }
    }

    /// Plays the row, whatever it is.
    fn play_selected(&mut self) {
        let listing = Listing::load();
        if matches!(listing.source, Some(Source::AddTo { .. })) {
            return self.choose();
        }
        let Some(found) = listing.rows.get(self.screen.list.selected) else {
            return;
        };
        if found.kind == "device" {
            return self.move_to(&found.uri);
        }
        if let Some(source) = &found.opens {
            // A part of the library can't be played by name, so open it to play what is in it.
            return self.open(source.clone());
        }
        let loose = matches!(
            listing.source,
            Some(Source::Liked | Source::Recent | Source::TopSongs)
        );
        if loose {
            // These have no playlist to go on in, so send the ones after it too.
            let uris: Vec<&str> = listing.rows[self.screen.list.selected..]
                .iter()
                .take(SENT_AT_ONCE)
                .map(|row| row.uri.as_str())
                .collect();
            self.start_playing(&["songs", &uris.join(",")]);
        } else {
            let context = found.context.as_deref().unwrap_or_default();
            let from = found.resume_ms.to_string();
            self.start_playing(&["start", &found.uri, context, &from]);
        }
        self.screen.trail.clear();
        self.show(View::Player);
    }

    fn move_to(&mut self, device: &str) {
        self.start(&["transfer", device]);
        self.screen.trail.clear();
        self.show(View::Player);
    }

    /// Saves or follows the row, or takes that back.
    fn save_selected(&mut self, armed: Option<&str>) {
        let Some(found) = self.selected() else {
            return;
        };
        match found.kind.as_str() {
            "song" | "episode" | "album" | "podcast" | "book" => {}
            // Removing your own playlist from the library is how Spotify deletes it.
            "artist" | "playlist" => {
                let says = format!("Press f again to follow or unfollow {}.", found.name);
                if !self.confirmed(armed, &found.uri, &says) {
                    return;
                }
            }
            _ => return,
        }
        self.start(&["save", &found.uri]);
    }

    fn queue_selected(&mut self) {
        let queues = |found: &Found| found.kind == "song" || found.kind == "episode";
        if let Some(song) = self.selected().filter(queues) {
            self.start(&["queue", &song.uri]);
        }
    }

    /// Shows the playlists, to add `uri` to one.
    pub(super) fn add_to_playlist(&mut self, uri: String) {
        if uri.starts_with("spotify:track:") || uri.starts_with("spotify:episode:") {
            self.open(Source::AddTo { uri });
        }
    }

    fn add_selected(&mut self) {
        if let Some(found) = self.selected() {
            self.add_to_playlist(found.uri);
        }
    }

    /// The playlist on screen, if the list is one.
    fn playlist(&self) -> Option<&str> {
        match self.screen.trail.last() {
            Some(Source::Playlist { uri, .. }) => Some(uri),
            _ => None,
        }
    }

    fn remove_selected(&mut self, armed: Option<&str>) {
        let (Some(playlist), Some(found)) = (self.playlist().map(str::to_owned), self.selected())
        else {
            return;
        };
        let says = format!("Press x again to remove {}.", found.name);
        if self.confirmed(armed, &format!("x {}", found.uri), &says) {
            self.start(&["remove", &playlist, &found.uri]);
        }
    }

    /// Moves the selected song one row up or down in its playlist.
    fn shift_selected(&mut self, down: bool) {
        let Some(playlist) = self.playlist().map(str::to_owned) else {
            return;
        };
        let from = self.screen.list.selected;
        let to = if down {
            Some(from + 1)
        } else {
            from.checked_sub(1)
        };
        let Some(to) = to else {
            return;
        };
        let mut moved = None;
        // Shows it moved at once.
        let listing = Listing::update(|listing| {
            moved = shift(&mut listing.rows, from, to);
        });
        let Some((at, before)) = moved else {
            return;
        };
        self.screen.list.selected = to;
        self.screen.list.settle(listing.rows.len(), self.page());
        self.start(&["move", &playlist, &at.to_string(), &before.to_string()]);
    }

    /// Types the name of a new playlist, or a new name for the selected one.
    fn name_playlist(&mut self, new: bool) {
        if self.screen.trail.last() != Some(&Source::Library) {
            return;
        }
        let (uri, name) = if new {
            (String::new(), String::new())
        } else {
            match self.selected().filter(|found| found.kind == "playlist") {
                Some(found) => (found.uri, found.name),
                None => return,
            }
        };
        self.screen.input.set(name);
        self.screen.naming = Some(uri);
        self.screen.typing = true;
    }

    pub(super) fn submit_name(&mut self) {
        let name = self.screen.input.text().trim().to_owned();
        if name.is_empty() {
            return;
        }
        match self.screen.naming.take() {
            Some(uri) if uri.is_empty() => self.start(&["create", &name]),
            Some(uri) => self.start(&["rename", &uri, &name]),
            None => {}
        }
        self.screen.typing = false;
    }

    /// Does what a key does to the list. `false` if it isn't one of these.
    pub(super) fn row_key(&mut self, key: &str, armed: Option<&str>) -> bool {
        match key {
            "Enter" => self.choose(),
            "p" => self.play_selected(),
            "e" => self.queue_selected(),
            "f" => self.save_selected(armed),
            "i" => self.add_selected(),
            "x" => self.remove_selected(armed),
            "[" => self.shift_selected(false),
            "]" => self.shift_selected(true),
            "c" => self.name_playlist(true),
            "m" => self.name_playlist(false),
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_past_the_end_does_not_move() {
        let row = |at| Found {
            at,
            ..Found::default()
        };
        let mut rows = [row(3), row(5)];
        assert_eq!(shift(&mut rows, 2, 1), None);
        assert_eq!(shift(&mut rows, 1, 2), None);
        assert_eq!(shift(&mut rows, 1, 0), Some((5, 3)));
        assert_eq!(shift(&mut rows, 0, 1), Some((3, 6)));
    }
}
