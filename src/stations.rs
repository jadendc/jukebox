//! Lists that Spotify makes, such as DJ, the daylist or a mix. The Web API doesn't show what is in
//! them, so they are kept by their link and started directly.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{api::clean, background, link, once, settings, soloist::Player, store, sys};
use serde::{Deserialize, Serialize};

const FILE: &str = "stations.json";
/// DJ X. Spotify doesn't document it; it plays like any playlist.
pub(crate) const DJ: &str = "spotify:playlist:37i9dQZF1EYkqdzj48dyYq";
/// How the IDs of the playlists that Spotify makes begin.
const MADE_BY_SPOTIFY: &str = "spotify:playlist:37i9dQZF1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Station {
    pub(crate) name: String,
    pub(crate) uri: String,
}

fn saved() -> Vec<Station> {
    store::load(FILE).unwrap_or_default()
}

pub(crate) const DJ_OFF: &str = "DJ is off. Turn it on in Settings, under Unofficial.";
const OFF: &str = "Stations are off. Turn them on in Settings, under Unofficial.";

/// DJ, then the ones that were saved, as far as each is on.
pub(crate) fn all() -> Vec<Station> {
    let set = settings::get();
    let dj = set.dj.then(|| Station {
        name: "DJ".to_owned(),
        uri: DJ.to_owned(),
    });
    let kept = if set.stations { saved() } else { Vec::new() };
    dj.into_iter().chain(kept).collect()
}

/// Whether `uri` is the DJ or was saved, whether or not that is on.
pub(crate) fn known(uri: &str) -> bool {
    uri == DJ || saved().iter().any(|station| station.uri == uri)
}

/// Whether `uri` may be one of Spotify's own, which the Web API doesn't open.
pub(crate) fn made_by_spotify(uri: &str) -> bool {
    uri.starts_with(MADE_BY_SPOTIFY)
}

/// Keeps the list behind `link`, a link or URI, as `name`. One of the same name or list is replaced.
pub(crate) fn add(name: &str, link: &str) -> Result<(), String> {
    if !settings::get().stations {
        return Err(OFF.to_owned());
    }
    let uri = link::uri(link).ok_or_else(|| "That isn't a Spotify link.".to_owned())?;
    let name = clean(name.trim());
    if name.is_empty() || uri == DJ {
        return Err("Give it a name of its own. DJ is there already.".to_owned());
    }
    let mut kept = saved();
    kept.retain(|station| station.uri != uri && station.name != name);
    kept.push(Station { name, uri });
    store::save(FILE, &kept).map_err(|err| err.to_string())
}

/// Forgets the one with this name or URI.
pub(crate) fn remove(which: &str) -> Result<(), String> {
    let mut kept = saved();
    let before = kept.len();
    kept.retain(|station| station.uri != which && station.name != which);
    if kept.len() == before {
        return Err(format!("There is no station {which}."));
    }
    store::save(FILE, &kept).map_err(|err| err.to_string())
}

/// One line for each, for the command line.
pub(crate) fn listed() -> String {
    let lines: Vec<String> = all()
        .iter()
        .map(|station| format!("{}  {}", station.name, station.uri))
        .collect();
    lines.join("\n")
}

/// Starts the one with this name, in a process of its own, as listening to Soloist goes on for long.
pub(crate) fn play(name: &str) -> Result<String, String> {
    let dj = name.eq_ignore_ascii_case("dj");
    let set = settings::get();
    if dj && !set.dj || !dj && !set.stations {
        return Err(if dj { DJ_OFF } else { OFF }.to_owned());
    }
    let found = all()
        .into_iter()
        .find(|station| station.name.eq_ignore_ascii_case(name));
    let station = found.ok_or_else(|| format!("There is no station {name}."))?;
    let mut words = vec!["start", &station.uri, "", "0"];
    if settings::get().player == Player::Soloist {
        words.insert(0, background::HERE);
    }
    // Without its claim, it would give way to whatever was asked to play before.
    if once::claim(&words) {
        sys::run_in_background(&words).map_err(|err| err.to_string())?;
    }
    Ok(format!("Starting {}.", station.name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        api::{self, Source},
        once, testing,
    };

    #[test]
    fn keeps_lists_by_name_after_dj() {
        crate::testing::allow();
        testing::login();
        let link = "https://open.spotify.com/playlist/37i9dQZF1Ep?si=1";
        assert_eq!(add("Daylist", link), Ok(()));
        assert_eq!(add("Daylist", "spotify:playlist:p"), Ok(()));
        assert_eq!(listed(), format!("DJ  {DJ}\nDaylist  spotify:playlist:p"));
        assert!(known("spotify:playlist:p"));
        assert!(add("x", "nonsense").is_err());
        assert!(add(" ", "spotify:playlist:q").is_err());
        assert!(add("x", DJ).is_err());
        assert_eq!(remove("Daylist"), Ok(()));
        assert!(remove("Daylist").is_err());
        assert!(made_by_spotify(DJ));
    }

    #[test]
    fn a_pasted_mix_that_spotify_keeps_closed_can_still_be_played() {
        crate::testing::allow();
        testing::login();
        testing::reply(404, r#"{"error":{"message":"Resource not found"}}"#);
        let mix = "spotify:playlist:37i9dQZF1Ex".to_owned();
        let source = Source::Link { uri: mix.clone() };
        let rows = api::list(&source, 0).unwrap_or_default().rows;
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].kind.as_str(), &rows[0].uri), ("station", &mix));
        let rows = api::list(&Source::Stations, 0).unwrap_or_default().rows;
        assert_eq!(
            rows.iter().map(|row| row.uri.as_str()).collect::<Vec<_>>(),
            [DJ]
        );
        assert_eq!(testing::requests().len(), 1);
    }

    #[test]
    fn nothing_unbacked_is_on_until_chosen() {
        testing::login();
        assert_eq!(all(), []);
        assert_eq!(play("dj"), Err(DJ_OFF.to_owned()));
        assert_eq!(play("Daylist"), Err(OFF.to_owned()));
        assert_eq!(add("Daylist", "spotify:playlist:p"), Err(OFF.to_owned()));
        let mut pane = testing::pane();
        rexkit_block::RexBlock::on_key(&mut pane, testing::key("D"));
        assert!(testing::started()
            .iter()
            .all(|words| !words.iter().any(|word| word == DJ)));
    }

    #[test]
    fn starts_one_by_its_name() {
        crate::testing::allow();
        testing::login();
        assert_eq!(play("dj"), Ok("Starting DJ.".to_owned()));
        let started = testing::started();
        assert_eq!(started.last().map(|words| words[1].as_str()), Some(DJ));
        assert!(play("nothing").is_err());
        // Another was started before, and this one still gets its turn.
        assert_eq!(add("Mix", "spotify:playlist:m"), Ok(()));
        assert_eq!(play("Mix"), Ok("Starting Mix.".to_owned()));
        assert!(once::turn(&["start", "spotify:playlist:m", "", "0"]).is_some());
    }
}
