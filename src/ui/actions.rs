//! What keys do to the rows of a list.

use super::{view::visible, Spotify, View};
use crate::{
    api::{Found, Source},
    desktop,
    held::{self, SENT},
    soloist::Player,
};
use rexkit_block::KeyEvent;

/// Swaps two neighboring rows. Says where the one at `from` was, and before which it goes now, as
/// Spotify counts them. `None` when a row isn't there.
fn shift(rows: &mut [Found], from: usize, to: usize) -> Option<(u32, u32)> {
    if from.max(to) >= rows.len() {
        return None;
    }
    let (at, other) = (rows[from].at, rows[to].at);
    let span = &mut rows[from.min(to)..=from.max(to)];
    // The places stay, and the songs between move up or down by one.
    let places: Vec<u32> = span.iter().map(|row| row.at).collect();
    if to > from {
        span.rotate_left(1);
    } else {
        span.rotate_right(1);
    }
    for (row, place) in span.iter_mut().zip(places) {
        row.at = place;
    }
    Some((at, if to > from { other + 1 } else { other }))
}

/// The most songs that Spotify takes into a playlist at once.
const MOST_ADDED: usize = 100;

impl Spotify {
    fn selected(&self) -> Option<Found> {
        let listing = self.listing();
        let at = *visible(&listing, &self.screen).get(self.screen.list.selected)?;
        listing.rows.get(at).cloned()
    }

    /// Opens what holds songs, and plays a song.
    pub(super) fn choose(&mut self) {
        let Some(found) = self.selected() else {
            return;
        };
        self.note_search_pick(&found);
        if let Some(source) = found.opens {
            return self.open(source);
        }
        if let Some(Source::AddTo { uri }) = self.screen.trail.last() {
            let uri = uri.clone();
            if found.uri.is_empty() {
                return self.new_with(String::new(), uri);
            }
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
        if found.kind == "device" {
            return self.move_to(&found.uri, &found.name);
        }
        match crate::library::source_of(&found) {
            Some(source) => self.open(source),
            None => self.play_selected(),
        }
    }

    /// Plays the row, whatever it is.
    pub(super) fn play_selected(&mut self) {
        let listing = self.listing();
        if matches!(listing.source, Some(Source::AddTo { .. })) {
            return self.choose();
        }
        let shown = visible(&listing, &self.screen);
        let from_here = shown.get(self.screen.list.selected..).unwrap_or_default();
        let Some(found) = from_here.first().map(|&at| &listing.rows[at]) else {
            return;
        };
        if found.kind == "device" {
            return self.move_to(&found.uri, &found.name);
        }
        // A line that only says something.
        if found.uri.is_empty() && found.opens.is_none() {
            return;
        }
        self.note_search_pick(found);
        if let Some(source) = &listing.source {
            self.note_pick(source, &found.uri, from_here[0]);
        }
        if let Some(source) = &found.opens {
            // A part of the library can't be played by name, so open it to play what is in it.
            return self.open(source.clone());
        }
        if let Some(source) = listing.source.as_ref() {
            // The queue only moves within what plays.
            if !matches!(
                source,
                Source::Queue | Source::Stations | Source::RecapOf { .. }
            ) {
                let songs = shown.iter().map(|&at| &listing.rows[at]);
                let songs = songs.filter(|row| !row.uri.is_empty() && row.opens.is_none());
                let before = from_here.len();
                let before = shown[..shown.len() - before].iter();
                let at = before
                    .filter(|&&at| !listing.rows[at].uri.is_empty())
                    .count();
                // Before the list takes the place of the one held for what plays.
                self.keep_before();
                // Sorted or filtered, the pages after these aren't what follows.
                let next = listing.next.filter(|_| !self.screen.reordered());
                held::keep(source, songs.cloned().collect(), at, next);
            }
        }
        if let Some(
            Source::Liked
            | Source::Recent
            | Source::TopSongs
            | Source::TopSongsMonth
            | Source::TopSongsYear
            | Source::Episodes
            | Source::Podcast { .. }
            | Source::Queue,
        ) = listing.source
        {
            // These send the ones after it too, to go on with.
            let uris: Vec<&str> = from_here
                .iter()
                .map(|&at| listing.rows[at].uri.as_str())
                .filter(|uri| !uri.is_empty())
                .take(SENT)
                .collect();
            let uris = uris.join(",");
            let from = found.resume_ms.to_string();
            // Sent without their albums, so those are not what plays. Nothing does, of a held list.
            if matches!(
                listing.source,
                Some(
                    Source::TopSongs
                        | Source::TopSongsMonth
                        | Source::TopSongsYear
                        | Source::Recent
                        | Source::Episodes
                )
            ) {
                self.show_picked(&Found {
                    context: Some(String::new()),
                    ..found.clone()
                });
            } else {
                self.show_within(found);
            }
            match listing.source {
                // Has a context of its own, in Spotify's order only.
                Some(Source::Liked) if !self.screen.reordered() => {
                    self.start_playing(&["liked", &uris]);
                }
                Some(Source::Episodes | Source::Podcast { .. }) => {
                    self.start_playing(&["songs", &uris, &from]);
                }
                // On the device that plays, within what plays.
                Some(Source::Queue) => self.jump_to(&uris.split(',').collect::<Vec<_>>()),
                _ => self.start_playing(&["songs", &uris]),
            }
        } else {
            if found.kind == "song" || found.kind == "episode" {
                self.show_picked(found);
            }
            let context = found.context.as_deref().unwrap_or_default();
            let from = found.resume_ms.to_string();
            self.start_playing(&["start", &found.uri, context, &from]);
        }
        // A playlist or album's page stays, as in the app.
        if self.headed().is_none() {
            self.screen.trail.clear();
            self.show(View::Player);
        }
    }

    fn move_to(&mut self, device: &str, name: &str) {
        // A row that chooses what Jukebox plays with, and no device.
        let player = device.strip_prefix("player:").and_then(Player::parse);
        if let Some(player) = player {
            self.use_player(player);
        } else {
            self.start(&["transfer", device]);
        }
        self.screen.trail.clear();
        self.show(View::Player);
        if player.is_none() {
            self.say(format!("Moving to {name}."));
        }
    }

    /// Plays with `player` from now on. A song that plays moves to Soloist, which is started for
    /// it; the app's devices have rows of their own to move to.
    pub(super) fn use_player(&mut self, player: Player) {
        if let Err(err) = player.save() {
            self.report.problem = Some(err);
            return;
        }
        // What the pane was opened with counts over the setting, so that changes too.
        self.screen.player = self.screen.player.map(|_| player);
        if player == Player::Soloist && self.playing() {
            self.start_playing(&["play"]);
        }
    }

    /// Saves or follows the row, or takes that back.
    fn save_selected(&mut self, armed: Option<&str>) {
        let Some(found) = self.selected() else {
            return;
        };
        match found.kind.as_str() {
            "song" | "episode" | "album" | "podcast" | "book" => {}
            // Removing your own playlist from the library is how Spotify deletes it, and the row
            // doesn't say whose it is. The name goes last, so that the warning isn't cut off.
            "artist" | "playlist" => {
                if self.waits_for_fresh() {
                    return;
                }
                let deletes = if found.kind == "playlist" {
                    " (deletes your own)"
                } else {
                    ""
                };
                let says = format!(
                    "Press f again to follow or unfollow{deletes}: {}.",
                    found.name
                );
                if !self.confirmed(armed, &found.uri, &says) {
                    return;
                }
            }
            _ => return,
        }
        self.like(&found.uri);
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

    /// Opens the album of the row, or the show of an episode.
    fn row_album(&mut self) {
        let Some(found) = self.selected() else {
            return;
        };
        let (uri, name) = (found.album_uri, found.album);
        let source = if uri.starts_with("spotify:album:") {
            Source::Album { uri, name }
        } else if uri.starts_with("spotify:show:") {
            Source::Podcast { uri, name }
        } else {
            return;
        };
        self.open_unless_here(source);
    }

    /// Opens the first artist of the row.
    fn row_artist(&mut self) {
        let Some(found) = self.selected().filter(|row| !row.artist_uri.is_empty()) else {
            return;
        };
        self.open_unless_here(Source::Artist {
            uri: found.artist_uri,
            name: found.artist_name,
        });
    }

    fn open_unless_here(&mut self, source: Source) {
        if self.screen.trail.last() != Some(&source) {
            self.open(source);
        }
    }

    /// The URI of the row, if it is something that Spotify has a page for.
    fn selected_uri(&self) -> Option<String> {
        self.selected()
            .map(|found| found.uri)
            .filter(|uri| uri.starts_with("spotify:"))
    }

    fn row_open(&self) {
        if let Some(Err(err)) = self
            .selected_uri()
            .map(|uri| desktop::open(&uri, self.installed()))
        {
            self.update_listing(|listing| listing.note = Some(err.to_string()));
        }
    }

    fn row_copy(&mut self) {
        if let Some(link) = self.selected_uri().and_then(|uri| desktop::link(&uri)) {
            self.start(&["copy", &link]);
        }
    }

    /// Opens the menu of the selected row.
    pub(super) fn row_menu(&mut self) {
        let playlist = self.playlist().unwrap_or_default().to_owned();
        if let Some(found) = self.selected() {
            self.menu_of(found, playlist);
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
        if self.waits_for_fresh() {
            return;
        }
        let says = format!("Press x again to remove every copy of {}.", found.name);
        if self.confirmed(armed, &format!("x {}", found.uri), &says) {
            self.start(&["remove", &playlist, &found.uri]);
        }
    }

    /// Moves the selected song one row up or down in its playlist.
    fn shift_selected(&mut self, down: bool) {
        let from = self.screen.list.selected;
        let to = if down {
            Some(from + 1)
        } else {
            from.checked_sub(1)
        };
        if let Some(to) = to {
            self.move_row(from, to);
        }
    }

    /// Moves the song at row `from` of its playlist to row `to`.
    pub(super) fn move_row(&mut self, from: usize, to: usize) {
        let Some(playlist) = self.playlist().map(str::to_owned) else {
            return;
        };
        // Rows out of their places can't be moved.
        if self.screen.reordered() || self.waits_for_fresh() {
            return;
        }
        let mut moved = None;
        // Shows it moved at once.
        let listing = self.update_listing(|listing| {
            moved = shift(&mut listing.rows, from, to);
        });
        let Some((at, before)) = moved else {
            return;
        };
        self.screen.list.selected = to;
        self.screen.list.settle(listing.rows.len(), self.page());
        self.start(&["move", &playlist, &at.to_string(), &before.to_string()]);
    }

    /// Shows the form for a new playlist, for the selected one, or for the one on screen.
    fn edit_playlist(&mut self, new: bool) {
        match self.screen.trail.last() {
            Some(Source::AddTo { uri }) if new => {
                let uri = uri.clone();
                self.new_with(String::new(), uri);
            }
            Some(Source::TopSongs | Source::TopSongsMonth | Source::TopSongsYear) if new => {
                self.save_top();
            }
            Some(Source::Library) if new => self.edit_form(String::new(), String::new(), None),
            Some(Source::Library) => {
                if let Some(found) = self.selected().filter(|found| found.kind == "playlist") {
                    self.edit_form(found.uri, found.name, None);
                }
            }
            // Its form starts from what is said about it, which may be from before.
            Some(Source::Playlist { uri, name }) if !new && !self.waits_for_fresh() => {
                let (uri, name) = (uri.clone(), name.clone());
                self.edit_form(uri, name, self.listing().about.clone());
            }
            _ => {}
        }
    }

    /// Shows the form of a playlist of the top songs that are listed, as many as one request adds.
    pub(super) fn save_top(&mut self) {
        let Some(span) = self.top_songs_span() else {
            return;
        };
        let listing = self.listing();
        let uris: Vec<&str> = visible(&listing, &self.screen)
            .into_iter()
            .map(|at| listing.rows[at].uri.as_str())
            .filter(|uri| !uri.is_empty())
            .take(MOST_ADDED)
            .collect();
        if !uris.is_empty() {
            self.new_with(format!("Top songs · {span}"), uris.join(","));
        }
    }

    /// The keys that open and copy do nothing with Ctrl or Alt. `true` if this is one held so.
    pub(super) fn held_row_key(&mut self, event: &KeyEvent) -> bool {
        let held = (event.ctrl || event.alt) && matches!(event.key.as_str(), "a" | "t" | "o" | "y");
        if held {
            self.disarm();
        }
        held
    }

    /// Does what a key does to the list. `false` if it isn't one of these.
    pub(super) fn row_key(&mut self, key: &str, armed: Option<&str>) -> bool {
        match key {
            "Enter" => self.choose(),
            "p" => self.play_selected(),
            "e" => self.queue_selected(),
            "f" => self.save_selected(armed),
            "." => self.row_menu(),
            "i" => self.add_selected(),
            "x" => self.remove_selected(armed),
            "[" => self.shift_selected(false),
            "]" => self.shift_selected(true),
            "c" => self.edit_playlist(true),
            "m" => self.edit_playlist(false),
            "a" => self.row_album(),
            "t" => self.row_artist(),
            "o" => self.row_open(),
            "y" => self.row_copy(),
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        api::About,
        state::Listing,
        testing::{self, key},
        ui::Mode,
    };
    use rexkit_block::RexBlock;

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

    fn row(kind: &str, id: &str) -> Found {
        Found {
            kind: kind.to_owned(),
            name: id.to_owned(),
            uri: format!("spotify:{kind}:{id}"),
            ..Found::default()
        }
    }

    fn song(id: &str) -> Found {
        Found {
            uri: format!("spotify:track:{id}"),
            ..row("song", id)
        }
    }

    fn playlist() -> Source {
        Source::Playlist {
            uri: "spotify:playlist:p".to_owned(),
            name: "P".to_owned(),
        }
    }

    /// A pane that shows `rows` of `source`.
    fn showing(source: Source, rows: Vec<Found>) -> Spotify {
        let mut pane = testing::pane();
        pane.open(source);
        Listing::update(|listing| {
            listing.loading = false;
            listing.rows = rows;
        });
        pane
    }

    fn press(pane: &mut Spotify, keys: &[&str]) {
        for name in keys {
            pane.on_key(key(name));
        }
    }

    #[test]
    fn stations_start_from_their_list_the_d_key_and_rex() {
        crate::testing::allow();
        let mut pane = showing(Source::Stations, vec![row("station", "mix")]);
        press(&mut pane, &["Enter"]);
        press(&mut pane, &["D"]);
        assert!(pane.on_method("dj", serde_json::Value::Null).is_ok());
        let started: Vec<String> = testing::started()
            .iter()
            .filter(|words| words.contains(&"start".to_owned()))
            .map(|words| words.join(" "))
            .collect();
        assert!(started[0].contains("spotify:station:mix"), "{started:?}");
        assert!(started[1].contains(crate::stations::DJ), "{started:?}");
    }

    #[test]
    fn rex_can_like_shuffle_repeat_and_set_the_volume() {
        crate::testing::allow();
        let mut pane = testing::pane();
        pane.logged_in = true;
        pane.report.playback = Some(crate::api::Playback {
            uri: "spotify:track:now".to_owned(),
            volume: Some(50),
            ..Default::default()
        });
        for name in ["like", "shuffle", "repeat_mode", "volume_up", "volume_down"] {
            assert!(
                pane.on_method(name, serde_json::Value::Null).is_ok(),
                "{name}"
            );
        }
        let asked = testing::started();
        assert!(asked.iter().any(|words| words[0] == "save"), "{asked:?}");
        pane.report.playback = None;
        assert!(pane.on_method("like", serde_json::Value::Null).is_err());
    }

    #[test]
    fn the_menu_saves_a_playlist_as_a_station_and_takes_it_out() {
        crate::testing::allow();
        let mut pane = showing(Source::Library, vec![row("playlist", "p")]);
        let found = row("playlist", "p");
        let choose = |pane: &mut Spotify, found: &Found, says: &str| {
            pane.menu_of(found.clone(), String::new());
            pane.choose_saying(says);
        };
        choose(&mut pane, &found, "Save as a station");
        assert!(crate::stations::known(&found.uri));
        choose(&mut pane, &found, "Remove from stations");
        assert!(crate::stations::known(&found.uri));
        pane.choose_saying("Remove from stations: choose again to confirm");
        assert!(!crate::stations::known(&found.uri));
        crate::stations::add("Mix", "spotify:playlist:m").unwrap_or_default();
        let mix = Found {
            kind: "station".to_owned(),
            uri: "spotify:playlist:m".to_owned(),
            ..row("station", "m")
        };
        let mut pane = showing(Source::Stations, vec![mix.clone()]);
        choose(&mut pane, &mix, "Remove from stations");
        pane.choose_saying("Remove from stations: choose again to confirm");
        assert!(!crate::stations::known(&mix.uri));
    }

    /// What was started, apart from loading lists.
    fn done() -> Vec<String> {
        testing::started()
            .into_iter()
            .filter(|words| words[0] != "list")
            .map(|words| words.join(" "))
            .collect()
    }

    fn top(pane: &Spotify) -> Option<Source> {
        pane.screen.trail.last().cloned()
    }

    #[test]
    fn enter_opens_what_holds_songs() {
        for kind in ["playlist", "album", "artist", "podcast", "book"] {
            let mut pane = showing(Source::Liked, vec![row(kind, "x")]);
            press(&mut pane, &["Enter"]);
            assert_eq!(pane.screen.trail.len(), 2, "{kind}");
        }
        let part = Found {
            opens: Some(Source::Podcasts),
            ..Found::default()
        };
        for name in ["Enter", "p"] {
            crate::once::forget();
            let mut pane = showing(Source::Library, vec![part.clone()]);
            press(&mut pane, &[name]);
            assert_eq!(top(&pane), Some(Source::Podcasts));
        }
    }

    #[test]
    fn plays_loose_songs_with_the_ones_after_and_others_in_their_list() {
        let mut pane = showing(Source::Liked, vec![song("1"), song("2")]);
        press(&mut pane, &["Enter"]);
        assert!(done()[0].starts_with("liked spotify:track:1,spotify:track:2"));
        assert_eq!(pane.screen.trail.len(), 0);
        let within = Found {
            context: Some("spotify:playlist:p".to_owned()),
            resume_ms: 7,
            ..song("3")
        };
        let mut pane = showing(playlist(), vec![within]);
        press(&mut pane, &["p"]);
        assert!(done()[1].starts_with("start spotify:track:3 spotify:playlist:p 7"));
    }

    #[test]
    fn play_in_the_menu_of_a_row_plays_as_a_click_on_it_does() {
        let in_album = Found {
            context: Some("spotify:album:a".to_owned()),
            ..song("1")
        };
        let mut pane = showing(Source::Liked, vec![in_album]);
        press(&mut pane, &[".", "Enter"]);
        assert!(
            done()[0].starts_with("liked spotify:track:1"),
            "{:?}",
            done()
        );
    }

    #[test]
    fn the_artist_on_their_page_plays() {
        let artist = row("artist", "x");
        let source = Source::Artist {
            uri: artist.uri.clone(),
            name: "x".to_owned(),
        };
        let mut pane = showing(source, vec![artist]);
        press(&mut pane, &["Enter"]);
        assert!(done()[0].starts_with("start spotify:artist:x"));
    }

    #[test]
    fn a_device_takes_over() {
        for name in ["Enter", "p"] {
            crate::once::forget();
            let mut pane = showing(Source::Devices, vec![row("device", "d")]);
            press(&mut pane, &[name]);
            assert_eq!(pane.screen.trail.len(), 0);
        }
        assert_eq!(done(), ["transfer spotify:device:d"; 2]);
    }

    #[test]
    fn saves_queues_and_adds_the_row() {
        let rows = vec![song("1"), row("artist", "a"), row("device", "d")];
        let mut pane = showing(playlist(), rows);
        press(&mut pane, &["f", "e", "Down", "e", "f"]);
        assert!(testing::screen(&pane).contains("Press f again to follow or unfollow: a."));
        press(&mut pane, &["f", "Down", "f"]);
        assert_eq!(
            done(),
            [
                "save spotify:track:1",
                "queue spotify:track:1",
                "save spotify:artist:a"
            ]
        );
        press(&mut pane, &["Home", "i"]);
        let adds = Source::AddTo {
            uri: "spotify:track:1".to_owned(),
        };
        assert_eq!(top(&pane), Some(adds));
        Listing::update(|listing| listing.rows = vec![row("playlist", "q")]);
        press(&mut pane, &["p"]);
        assert_eq!(
            done().last().map(String::as_str),
            Some("add spotify:playlist:q spotify:track:1")
        );
    }

    #[test]
    fn warns_of_what_f_and_x_take_away() {
        let mut pane = showing(Source::Library, vec![row("playlist", "q")]);
        press(&mut pane, &["f"]);
        assert!(testing::screen(&pane).contains("unfollow (deletes your own): q."));
        let mut pane = showing(playlist(), vec![song("1")]);
        press(&mut pane, &["x"]);
        assert!(testing::screen(&pane).contains("remove every copy of 1."));
    }

    #[test]
    fn lists_without_a_context_go_on_within_themselves() {
        let songs = || vec![song("1"), song("2"), song("3")];
        let both = "spotify:track:2,spotify:track:3";
        let show = Source::Podcast {
            uri: "spotify:show:s".to_owned(),
            name: "S".to_owned(),
        };
        for (source, command) in [
            (Source::Liked, format!("liked {both}")),
            (Source::Recent, format!("songs {both}")),
            (Source::TopSongs, format!("songs {both}")),
            (Source::Episodes, format!("songs {both} 0")),
            (show, format!("songs {both} 0")),
        ] {
            crate::once::forget();
            let mut pane = showing(source, songs());
            press(&mut pane, &["Down", "Enter"]);
            assert_eq!(done().pop(), Some(command));
        }
        // Liked Songs sorted or filtered go on as they are shown.
        crate::once::forget();
        let mut pane = showing(Source::Liked, songs());
        press(&mut pane, &["S", "Enter"]);
        let shown = "songs spotify:track:3,spotify:track:2,spotify:track:1";
        assert_eq!(done().pop().as_deref(), Some(shown));
    }

    #[test]
    fn a_song_of_the_queue_is_jumped_to_with_those_after_it() {
        let mut pane = showing(Source::Queue, vec![song("1"), song("2"), song("3")]);
        press(&mut pane, &["Down", "Enter"]);
        assert_eq!(done(), ["jump spotify:track:2,spotify:track:3"]);
        // It shows at once.
        let shows = pane.report.playback.as_ref().map(|now| now.uri.as_str());
        assert_eq!(shows, Some("spotify:track:2"));
        assert_eq!(pane.screen.view, View::Player);
    }

    #[test]
    fn removes_and_moves_songs_of_a_playlist() {
        let second = Found { at: 1, ..song("2") };
        let mut pane = showing(playlist(), vec![song("1"), second]);
        press(&mut pane, &["x", "x", "["]);
        assert_eq!(done(), ["remove spotify:playlist:p spotify:track:1"]);
        press(&mut pane, &["]", "]", "["]);
        assert_eq!(pane.screen.list.selected, 0);
        // Both moves wait in order.
        assert_eq!(done()[1..], ["queued", "queued"]);
        pane.screen.reverse = true;
        press(&mut pane, &["]"]);
        assert_eq!(done().len(), 3);
    }

    #[test]
    fn keys_for_playlists_do_nothing_elsewhere() {
        let mut pane = showing(Source::Liked, vec![song("1")]);
        press(&mut pane, &["x", "]", "c", "m"]);
        assert!(matches!(pane.screen.mode, Mode::Browse));
        let mut pane = showing(Source::Library, vec![song("1")]);
        press(&mut pane, &["m"]);
        assert!(matches!(pane.screen.mode, Mode::Browse));
        let mut pane = showing(playlist(), Vec::new());
        press(
            &mut pane,
            &["Enter", "p", "f", "e", "i", "x", "a", "t", "o", "y", "c"],
        );
        assert_eq!(done().len(), 0);
        assert!(matches!(pane.screen.mode, Mode::Browse));
    }

    #[test]
    fn m_fills_the_form_with_what_is_known() {
        let mut pane = showing(Source::Library, vec![row("playlist", "q")]);
        press(&mut pane, &["m"]);
        assert!(testing::screen(&pane).contains("unchanged"));
        let mut pane = showing(playlist(), Vec::new());
        Listing::update(|listing| {
            listing.about = Some(About {
                description: "Rock &amp; roll".to_owned(),
                public: Some(true),
                ..About::default()
            });
        });
        press(&mut pane, &["m"]);
        let screen = testing::screen(&pane);
        assert!(screen.contains("Rock & roll") && screen.contains("public"));
    }

    #[test]
    fn a_and_t_jump_to_the_album_and_first_artist() {
        let found = Found {
            album: "Al".to_owned(),
            album_uri: "spotify:album:al".to_owned(),
            by: "First, Jr., Second".to_owned(),
            artist_name: "First, Jr.".to_owned(),
            artist_uri: "spotify:artist:f".to_owned(),
            ..song("1")
        };
        let mut pane = showing(playlist(), vec![found.clone()]);
        press(&mut pane, &["a"]);
        let album = Source::Album {
            uri: "spotify:album:al".to_owned(),
            name: "Al".to_owned(),
        };
        assert_eq!(top(&pane), Some(album));
        // Already there, so esc still goes straight back.
        Listing::update(|listing| listing.rows = vec![found.clone()]);
        press(&mut pane, &["a"]);
        assert_eq!(pane.screen.trail.len(), 2);
        press(&mut pane, &["Esc"]);
        assert_eq!(top(&pane), Some(playlist()));
        Listing::update(|listing| listing.rows = vec![found]);
        press(&mut pane, &["t"]);
        let artist = Source::Artist {
            uri: "spotify:artist:f".to_owned(),
            name: "First, Jr.".to_owned(),
        };
        assert_eq!(top(&pane), Some(artist));
    }

    #[test]
    fn a_opens_the_show_of_an_episode() {
        let episode = Found {
            album: "Sh".to_owned(),
            album_uri: "spotify:show:sh".to_owned(),
            ..row("episode", "e")
        };
        let mut pane = showing(Source::Episodes, vec![episode]);
        press(&mut pane, &["a"]);
        let show = Source::Podcast {
            uri: "spotify:show:sh".to_owned(),
            name: "Sh".to_owned(),
        };
        assert_eq!(top(&pane), Some(show));
    }

    #[test]
    fn open_and_copy_ignore_ctrl_and_alt() {
        let found = Found {
            album_uri: "spotify:album:al".to_owned(),
            artist_uri: "spotify:artist:f".to_owned(),
            ..song("1")
        };
        let mut pane = showing(Source::Liked, vec![found]);
        for name in ["a", "t", "o", "y"] {
            for (ctrl, alt) in [(true, false), (false, true)] {
                pane.on_key(KeyEvent {
                    ctrl,
                    alt,
                    ..key(name)
                });
            }
        }
        assert_eq!(pane.screen.trail.len(), 1);
        assert_eq!(done().len(), 0);
        press(&mut pane, &["o", "y"]);
        assert_eq!(pane.screen.trail.len(), 1);
    }
}
