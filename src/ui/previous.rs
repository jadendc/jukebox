//! Keys 0 to 9, which seek, and going back to what played before, at the spot where it was left.
//!
//! What played is noted in `before.json` just before Jukebox puts something else on.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Spotify;
use crate::{
    api::Playback,
    held,
    state::{Report, UpNext},
    store::{self, now_ms},
};

/// Commands that put something else on.
const STARTS: [&str; 4] = ["start", "songs", "liked", "shuffled"];
/// Two notes of the same song this close in it are of the same moment.
const SAME_MS: u64 = 2000;

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct Before {
    song: Playback,
    /// The song and what came after it, for where it plays in nothing that can be started.
    then: Vec<String>,
    /// The list that Jukebox held for it, which the next one played takes the place of.
    held: Option<Value>,
}

pub(super) fn before() -> Option<Before> {
    store::read(&store::path("before.json"))
}

/// Whether a song can be started within `context`. Not within an artist, say.
fn starts_within(context: &str) -> bool {
    context.ends_with(":collection")
        || ["spotify:album:", "spotify:show:"]
            .iter()
            .any(|kind| context.starts_with(kind))
        || context.contains(":playlist:")
}

impl Spotify {
    /// Seeks to as many tenths of the song as the digit says.
    pub(super) fn seek_tenth(&mut self, tenth: u64) {
        if let Some(duration) = self.report.playback.as_ref().map(|now| now.duration_ms) {
            self.seek(duration * tenth / 10);
        }
    }

    /// Notes what plays, before something else is put on.
    pub(super) fn keep_before(&self) {
        // With a song just picked, what shows has not played yet.
        let playing = self.report.playback.as_ref();
        let Some(now) = playing.filter(|_| self.report.picked.is_none()) else {
            return;
        };
        let mut song = now.clone();
        song.progress_ms = self.report.progress_ms(now_ms());
        let noted = before().is_some_and(|old| {
            old.song.uri == song.uri && old.song.progress_ms.abs_diff(song.progress_ms) < SAME_MS
        });
        if noted {
            return;
        }
        let next = self.up_next.get(self.one_shot, UpNext::load);
        let window = &next.window;
        let at = window.rows.iter().position(|row| row.uri == song.uri);
        if song.context.is_empty() && at.is_some() {
            song.context.clone_from(&window.context);
        }
        let held = held::is(&song.context);
        let after: Vec<&str> = match at.filter(|_| held) {
            Some(at) => window.rows[at + 1..]
                .iter()
                .map(|r| r.uri.as_str())
                .collect(),
            None if next.after == song.uri => next.rows.iter().map(|r| r.uri.as_str()).collect(),
            None => Vec::new(),
        };
        let then = std::iter::once(song.uri.as_str())
            .chain(after)
            .take(held::SENT)
            .map(str::to_owned)
            .collect();
        let held = held
            .then(|| store::read(&store::path("held.json")))
            .flatten();
        let _ = store::write(&store::path("before.json"), &Before { song, then, held });
    }

    /// `keep_before` for a command, if it is one that puts something else on.
    pub(super) fn keep_before_of(&self, words: &[&str]) {
        if words.iter().take(2).any(|word| STARTS.contains(word)) {
            self.keep_before();
        }
    }

    /// Plays what played before, from where it was. What plays now can be gone back to in turn.
    pub(super) fn play_before(&mut self) {
        let Some(Before { song, then, held }) = before() else {
            return self.say("Nothing to go back to yet.");
        };
        self.keep_before();
        if let Some(held) = held {
            let _ = store::write(&store::path("held.json"), &held);
        }
        let from = song.progress_ms.to_string();
        let picked = Playback {
            playing: true,
            disallows: Vec::new(),
            ..song.clone()
        };
        self.report = Report::update(|report| report.pick(picked, now_ms()));
        if starts_within(&song.context) {
            self.start_playing(&["start", &song.uri, &song.context, &from]);
        } else {
            self.start_playing(&["songs", &then.join(","), &from]);
        }
        self.say(format!("Back to {}.", song.title));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        api::{Found, Source},
        soloist::Player,
        state::{Queue, Report},
        testing,
    };
    use rexkit_block::RexBlock;

    fn song(id: &str, context: &str) -> Playback {
        Playback {
            title: id.to_owned(),
            uri: format!("spotify:track:{id}"),
            context: context.to_owned(),
            duration_ms: 200_000,
            progress_ms: 30_000,
            ..Playback::default()
        }
    }

    fn pane(now: Playback) -> Spotify {
        let mut pane = testing::pane();
        Report {
            playback: Some(now),
            ..Report::default()
        }
        .save();
        pane.report = Report::load();
        pane.screen.player = Some(Player::App);
        pane.on_resize(80, 30);
        pane
    }

    fn row(id: &str) -> Found {
        Found {
            kind: "song".to_owned(),
            name: id.to_owned(),
            uri: format!("spotify:track:{id}"),
            ..Found::default()
        }
    }

    /// The command that was started last.
    fn last() -> Vec<String> {
        testing::started().pop().unwrap_or_default()
    }

    #[test]
    fn digits_seek_on_the_player_and_in_a_list_but_not_while_typing() {
        let mut pane = pane(song("a", ""));
        pane.on_key(testing::key("5"));
        assert_eq!(
            Queue::pop().map(|w| w.join(" ")).as_deref(),
            Some("seek 100000")
        );
        pane.on_key(testing::key("b"));
        pane.on_key(testing::key("0"));
        assert_eq!(Queue::pop().map(|w| w.join(" ")).as_deref(), Some("seek 0"));
        pane.on_key(testing::key("/"));
        pane.on_key(testing::key("7"));
        assert_eq!(pane.screen.input.text(), "7");
        pane.on_key(testing::key("Down"));
        pane.open_settings();
        pane.on_key(testing::key("7"));
        assert_eq!(Queue::pop(), None);
        pane.report.playback = None;
        pane.seek_tenth(3);
        assert_eq!(Queue::pop(), None);
    }

    #[test]
    fn goes_back_to_the_spot_within_the_playlist_and_forth_again() {
        let mut pane = pane(song("a", "spotify:playlist:p"));
        pane.on_key(testing::key("U"));
        assert!(testing::screen(&pane).contains("Nothing to go back to yet."));
        pane.show_picked(&row("b"));
        pane.start_playing(&["songs", "spotify:track:b"]);
        // A reading has confirmed the pick.
        pane.report.picked = None;
        pane.on_key(testing::key("U"));
        let started = last();
        assert_eq!(
            started[..3],
            ["start", "spotify:track:a", "spotify:playlist:p"]
        );
        assert!(started[3].parse::<u64>().is_ok_and(|ms| ms >= 30_000));
        assert_eq!(pane.uri(), "spotify:track:a");
        assert_eq!(
            before().map(|b| b.song.uri).as_deref(),
            Some("spotify:track:b")
        );
    }

    #[test]
    fn goes_back_into_a_held_list_and_to_loose_songs() {
        let mut pane = pane(song("a", ""));
        UpNext {
            after: "spotify:track:a".to_owned(),
            rows: vec![row("n")],
            ..UpNext::default()
        }
        .save();
        pane.keep_before();
        pane.report.playback = Some(song("z", ""));
        pane.play_before();
        assert_eq!(last()[..2], ["songs", "spotify:track:a,spotify:track:n"]);

        held::keep(&Source::TopSongs, vec![row("t"), row("u")], 0, None);
        let window = held::window("spotify:track:t", 0).unwrap_or_default();
        UpNext {
            window,
            ..UpNext::default()
        }
        .save();
        pane.report.picked = None;
        pane.report.playback = Some(song("t", ""));
        pane.keep_before();
        held::forget();
        pane.report.playback = Some(song("z", ""));
        crate::once::forget();
        pane.play_before();
        assert_eq!(last()[..2], ["songs", "spotify:track:t,spotify:track:u"]);
        assert!(held::window("spotify:track:u", 0).is_some());
    }

    #[test]
    fn the_menu_of_the_song_goes_back_too() {
        let mut pane = pane(song("a", "spotify:album:1"));
        pane.keep_before();
        pane.report.playback = Some(song("z", ""));
        pane.on_key(testing::key("."));
        assert!(testing::screen(&pane).contains("Back to what played before"));
        // It comes right after "Play".
        pane.on_key(testing::key("Down"));
        pane.on_key(testing::key("Enter"));
        assert_eq!(last()[..2], ["start", "spotify:track:a"]);
    }

    #[test]
    fn knows_where_a_song_can_be_started() {
        assert!(starts_within("spotify:user:me:collection"));
        assert!(starts_within("spotify:album:1"));
        assert!(!starts_within("spotify:artist:1"));
        assert!(!starts_within("jukebox:list"));
        assert!(!starts_within(""));
    }
}
