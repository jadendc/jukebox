//! What follows the song outside the pane, each off until chosen: its name as the pane's title, and
//! a notification when it changes. Also copying it as text.

use super::Spotify;
use crate::{api::clean, desktop, settings, store};
use rexkit_block::RexCall;
use serde_json::json;

/// The most that Rex takes for a label.
const LABEL: usize = 128;
/// What the pane is called while nothing plays.
const IDLE: &str = "Jukebox";
/// Stands for the block's own ID, which only its Lua knows.
pub(crate) const THIS_BLOCK: &str = "rexkit.this";

impl Spotify {
    /// Has a notification shown once for each new song, however many panes there are.
    pub(super) fn want_popup(&mut self) {
        if !settings::get().song_popup || !self.playing() || self.uri().is_empty() {
            return;
        }
        let file = store::path("popped.json");
        let uri = self.uri().to_owned();
        if store::read::<String>(&file).as_ref() == Some(&uri) {
            return;
        }
        // Noted first, so that the next ticks and other panes don't show it too.
        if store::write(&file, &uri).is_ok() {
            self.start(&["popup"]);
        }
    }

    /// What Rex has to do so that the pane's title says the song, or says it no more.
    pub(super) fn title_calls(&mut self) -> Vec<RexCall> {
        let on = settings::get().pane_title && self.logged_in;
        let label = on.then(|| {
            let song = self.report.playback.as_ref();
            let text = song.map_or_else(String::new, |now| {
                clean(&format!("{} - {}", now.title, now.artist))
            });
            let text: String = text.chars().take(LABEL).collect();
            if text.is_empty() {
                IDLE.to_owned()
            } else {
                text
            }
        });
        if label == self.screen.titled {
            return Vec::new();
        }
        self.screen.titled.clone_from(&label);
        // An empty label gives the pane Rex's own name for it back.
        let params = json!({ "session_id": RexCall::HERE, "block_id": THIS_BLOCK,
            "label": label.unwrap_or_default() });
        vec![RexCall::new("session.set_block_label", params)]
    }

    /// Copies "Artist - Song" and the link of `uri`.
    pub(super) fn copy_song(&mut self, by: &str, name: &str, uri: &str) {
        if let Some(url) = desktop::link(uri) {
            self.start(&["copy-song", &format!("{by} - {name}"), &url]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::View;
    use super::*;
    use crate::{
        api::{self, Playback, Source},
        background,
        soloist::Player,
        state::{Listing, Report},
        testing,
    };
    use rexkit_block::RexBlock;

    fn play(pane: &mut Spotify, title: &str, uri: &str) {
        Report {
            playback: Some(Playback {
                title: title.to_owned(),
                artist: "Ann".to_owned(),
                uri: uri.to_owned(),
                playing: true,
                ..Playback::default()
            }),
            fetched_at_ms: u64::MAX / 2,
            ..Report::default()
        }
        .save();
        pane.report = Report::load();
    }

    fn label(calls: &[RexCall]) -> Option<&str> {
        calls.first().and_then(|call| call.params["label"].as_str())
    }

    #[test]
    fn a_new_song_shows_a_popup_once_when_chosen() {
        let mut pane = testing::pane();
        play(&mut pane, "One", "spotify:track:1");
        pane.on_tick(1000);
        assert!(!testing::started().iter().any(|words| words[0] == "popup"));
        assert!(settings::update(|settings| settings.song_popup = true).is_ok());
        let mut pane = testing::pane();
        play(&mut pane, "One", "spotify:track:1");
        pane.on_tick(1000);
        pane.on_tick(1000);
        play(&mut pane, "Two", "spotify:track:2");
        pane.on_tick(1000);
        let popups = testing::started()
            .into_iter()
            .filter(|words| words[0] == "popup");
        assert_eq!(popups.count(), 2);
    }

    #[test]
    fn the_title_follows_the_song_only_when_chosen() {
        let mut pane = testing::pane();
        play(&mut pane, "One", "spotify:track:1");
        assert_eq!(pane.take_calls().len(), 0);
        assert!(settings::update(|settings| settings.pane_title = true).is_ok());
        assert_eq!(label(&pane.take_calls()), Some("One - Ann"));
        assert_eq!(pane.take_calls().len(), 0);
        play(&mut pane, &"é\n".repeat(200), "spotify:track:2");
        let calls = pane.take_calls();
        let long = label(&calls).unwrap_or_default();
        assert!(long.chars().count() == LABEL && !long.contains('\n'));
        pane.report.playback = None;
        assert_eq!(label(&pane.take_calls()), Some(IDLE));
        assert!(settings::update(|settings| settings.pane_title = false).is_ok());
        assert_eq!(label(&pane.take_calls()), Some(""));
        assert_eq!(pane.take_calls().len(), 0);
    }

    #[test]
    fn the_devices_choose_what_plays_once_soloist_is_set_up() {
        let mut pane = testing::pane();
        let program = store::path("soloist");
        assert!(std::fs::create_dir_all(store::path("")).is_ok());
        assert!(std::fs::write(&program, "").is_ok());
        assert!(store::write(&store::path("soloist.json"), &program).is_ok());
        testing::reply(200, r#"{"devices":[]}"#);
        let rows = api::list(&Source::Devices, 0).unwrap_or_default().rows;
        let ids: Vec<_> = rows.iter().map(|row| row.uri.as_str()).collect();
        assert_eq!(ids, ["player:soloist", "player:app"]);
        assert_eq!(rows[1].by, "chosen");
        pane.on_options(json!({ "player": "app" }));
        play(&mut pane, "One", "spotify:track:1");
        for (row, player, started) in [(0, Player::Soloist, 1), (1, Player::App, 1)] {
            Listing::update(|listing| {
                listing.source = Some(Source::Devices);
                listing.rows.clone_from(&rows);
            });
            pane.screen.view = View::List;
            pane.screen.list.selected = row;
            pane.play_selected();
            assert_eq!((pane.player(), Player::saved()), (player, player));
            assert_eq!(testing::started().len(), started);
        }
        assert_eq!(testing::started()[0], [background::HERE, "play"]);
    }

    #[test]
    fn low_power_asks_less_and_leaves_out_small_covers() {
        let mut pane = testing::pane();
        pane.on_resize(100, 40);
        let report = Report::default();
        assert_eq!(super::super::due_at(&report, 0), 60_000);
        assert!(pane.row_height() > 1);
        assert!(settings::update(|settings| settings.low_power = true).is_ok());
        assert_eq!(super::super::due_at(&report, 0), 180_000);
        assert_eq!(pane.row_height(), 1);
    }

    #[test]
    fn copies_the_song_and_its_link() {
        let mut pane = testing::pane();
        play(&mut pane, "One", "spotify:track:1");
        pane.on_key(testing::key("Y"));
        let link = "https://open.spotify.com/track/1";
        assert_eq!(
            testing::started().last().map(Vec::as_slice),
            Some(&["copy-song", "Ann - One", link].map(str::to_owned)[..])
        );
        pane.copy_song("Ann", "One", "nope");
        assert_eq!(testing::started().len(), 1);
    }
}
