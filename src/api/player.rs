//! What is playing, and the commands that change it.

use super::catalog::year;
use super::{clean, send, Error, API};
use crate::{auth, cover, store};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// What is playing, and where.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Playback {
    pub(crate) title: String,
    pub(crate) artist: String,
    /// The first artist's name, which may have a comma in it. Empty for an episode.
    #[serde(default)]
    pub(crate) artist_name: String,
    /// Each artist's name and URI.
    #[serde(default)]
    pub(crate) artists: Vec<(String, String)>,
    pub(crate) playing: bool,
    #[serde(default)]
    pub(crate) explicit: bool,
    pub(crate) progress_ms: u64,
    pub(crate) duration_ms: u64,
    pub(crate) device: String,
    pub(crate) device_id: String,
    pub(crate) uri: String,
    /// The playlist, album or such that plays. Empty without one, and Soloist doesn't say.
    #[serde(default)]
    pub(crate) context: String,
    pub(crate) album: String,
    /// When the album came out. Soloist doesn't say.
    #[serde(default)]
    pub(crate) year: Option<u16>,
    #[serde(default)]
    pub(crate) album_uri: String,
    /// The first artist. Empty for an episode.
    #[serde(default)]
    pub(crate) artist_uri: String,
    /// `None` when the device can't change it.
    pub(crate) volume: Option<u8>,
    pub(crate) shuffle: bool,
    /// `off`, `context` or `track`.
    pub(crate) repeat: String,
    /// The cover's address.
    #[serde(default)]
    pub(crate) image: String,
    /// The same picture at its smallest, for the bar under a list.
    #[serde(default)]
    pub(crate) thumb: String,
    /// What Spotify won't do now, such as `seeking`. See `actions.disallows`.
    #[serde(default)]
    pub(crate) disallows: Vec<String>,
    /// Only Soloist says it.
    #[serde(default)]
    pub(crate) quality: Option<Quality>,
}

/// How good the sound is.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Quality {
    pub(crate) tier: String,
    pub(crate) bit_depth: Option<u8>,
}

/// The address of the cover to get. To show as a picture, it is the smallest one that is sharp
/// enough. To draw with characters, the smallest there is.
pub(crate) fn cover_url<'a>(
    smallest_first: impl Iterator<Item = &'a Value>,
    for_picture: bool,
) -> String {
    let all: Vec<&Value> = smallest_first.collect();
    // Soloist says how big each is in words, not pixels. `default` is the one of 300 pixels, which a
    // dense screen shows softer than the largest, so it is only taken to save power.
    // Read anew, as the listener runs for long and the mode can be turned on while it does.
    let modest = || crate::settings::fresh().low_power;
    let sharp = |one: &&&Value| {
        one["width"].as_u64().map_or_else(
            || one["size"] == "default" && modest(),
            |width| width >= 300,
        )
    };
    let chosen = if for_picture {
        all.iter().find(sharp).or_else(|| all.last())
    } else {
        all.first()
    };
    clean(
        chosen
            .and_then(|one| one["url"].as_str())
            .unwrap_or_default(),
    )
}

/// The smallest of Spotify's own pictures in a list of them that is large enough for a card, or else
/// the largest of the rest. The list may name no sizes and then has the largest first. Empty without
/// one.
pub(crate) fn thumb_url(images: &Value) -> String {
    const CARD_PIXELS: u64 = 160;
    let smallest = images
        .as_array()
        .into_iter()
        .flatten()
        .rev()
        .filter(|one| one["url"].as_str().is_some_and(cover::from_spotify))
        .min_by_key(|one| {
            let width = one["width"].as_u64().unwrap_or(u64::MAX);
            let small = width < CARD_PIXELS;
            (small, if small { u64::MAX - width } else { width })
        });
    clean(
        smallest
            .and_then(|one| one["url"].as_str())
            .unwrap_or_default(),
    )
}

/// `None` when nothing is playing anywhere.
fn parse(body: &Value) -> Option<Playback> {
    // A device that just started can send a song before anything is known about it.
    let item = body
        .get("item")
        .filter(|item| item["name"].as_str().is_some_and(|name| !name.is_empty()))?;
    let text = |value: &Value| clean(value.as_str().unwrap_or_default());
    // A song has artists, and a podcast episode has a show.
    let artists: Vec<&str> = item["artists"]
        .as_array()
        .map(|artists| {
            artists
                .iter()
                .filter_map(|artist| artist["name"].as_str())
                .collect()
        })
        .unwrap_or_default();
    let artist = if artists.is_empty() {
        text(&item["show"]["name"])
    } else {
        clean(&artists.join(", "))
    };
    Some(Playback {
        title: text(&item["name"]),
        artist,
        artist_name: text(&item["artists"][0]["name"]),
        artists: item["artists"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|artist| (text(&artist["name"]), text(&artist["uri"])))
            .collect(),
        playing: body["is_playing"].as_bool().unwrap_or_default(),
        explicit: item["explicit"].as_bool().unwrap_or_default(),
        progress_ms: body["progress_ms"].as_u64().unwrap_or_default(),
        duration_ms: item["duration_ms"].as_u64().unwrap_or_default(),
        device: text(&body["device"]["name"]),
        device_id: text(&body["device"]["id"]),
        uri: text(&item["uri"]),
        context: text(&body["context"]["uri"]),
        album: text(&item["album"]["name"]),
        year: year(&item["album"]),
        album_uri: text(&item["album"]["uri"]),
        artist_uri: text(&item["artists"][0]["uri"]),
        volume: body["device"]["volume_percent"]
            .as_u64()
            .filter(|_| body["device"]["supports_volume"].as_bool() != Some(false))
            .and_then(|volume| u8::try_from(volume).ok()),
        shuffle: body["shuffle_state"].as_bool().unwrap_or_default(),
        repeat: text(&body["repeat_state"]),
        // The largest comes first. An episode has its own pictures.
        image: cover_url(
            item["album"]["images"]
                .as_array()
                .or_else(|| item["images"].as_array())
                .into_iter()
                .flatten()
                .rev(),
            cover::pictures(),
        ),
        thumb: thumb_url(if item["album"]["images"].is_array() {
            &item["album"]["images"]
        } else {
            &item["images"]
        }),
        disallows: body["actions"]["disallows"]
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(_, no)| no.as_bool() == Some(true))
            .map(|(what, _)| clean(what))
            .collect(),
        quality: None,
    })
}

pub(crate) fn playback() -> Result<Option<Playback>, Error> {
    let body = send(
        "GET",
        &format!("{API}/me/player?additional_types=episode"),
        None,
    )?;
    Ok(parse(&body))
}

/// A device that takes commands.
pub(crate) struct Device {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) active: bool,
}

pub(crate) fn devices() -> Result<Vec<Device>, Error> {
    let body = send("GET", &format!("{API}/me/player/devices"), None)?;
    Ok(body["devices"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|device| !device["is_restricted"].as_bool().unwrap_or_default())
        .filter_map(|device| {
            Some(Device {
                id: device["id"].as_str()?.to_owned(),
                name: clean(device["name"].as_str().unwrap_or_default()),
                active: device["is_active"].as_bool().unwrap_or_default(),
            })
        })
        .collect())
}

pub(crate) fn device_named(name: &str) -> Result<Option<String>, Error> {
    Ok(devices()?
        .into_iter()
        .find(|device| device.name == name)
        .map(|device| device.id))
}

/// The request for a command that needs no answer, such as `["seek", "1000"]`.
fn request_for(words: &[&str]) -> Option<(&'static str, String)> {
    let value = |name: &str, value: &str| format!("{API}/me/player/{name}={}", auth::encode(value));
    Some(match *words {
        ["pause"] => ("PUT", format!("{API}/me/player/pause")),
        ["next"] => ("POST", format!("{API}/me/player/next")),
        ["previous"] => ("POST", format!("{API}/me/player/previous")),
        ["seek", ms] => ("PUT", value("seek?position_ms", ms)),
        ["volume", percent] => ("PUT", value("volume?volume_percent", percent)),
        ["shuffle", on] => ("PUT", value("shuffle?state", on)),
        ["repeat", state] => ("PUT", value("repeat?state", state)),
        ["queue", uri] => ("POST", value("queue?uri", uri)),
        _ => return None,
    })
}

/// Sends such a command. `None` if `words` aren't one.
pub(crate) fn control(words: &[&str]) -> Option<Result<(), Error>> {
    let (method, url) = request_for(words)?;
    Some(send(method, &url, None).map(drop))
}

/// Goes on with the music, on `device`. With none given and none active, on the first there is.
pub(crate) fn play(device: Option<&str>) -> Result<(), Error> {
    if let Some(id) = device {
        return transfer(id, true);
    }
    match send("PUT", &format!("{API}/me/player/play"), None) {
        Err(Error::NoDevice) => transfer(&first_device()?, true),
        other => other.map(drop),
    }
}

fn first_device() -> Result<String, Error> {
    devices()?
        .into_iter()
        .next()
        .map(|device| device.id)
        .ok_or(Error::NoDevice)
}

/// What to send to play a search result. A song plays within its album, so music goes on after it.
fn start_body(uri: &str, album_uri: Option<&str>) -> Value {
    let song = ["spotify:track:", "spotify:episode:", "spotify:chapter:"]
        .iter()
        .any(|kind| uri.starts_with(kind));
    if !song {
        return json!({ "context_uri": uri });
    }
    album_uri.map_or_else(
        || json!({ "uris": [uri] }),
        |album| json!({ "context_uri": album, "offset": { "uri": uri } }),
    )
}

/// Plays a song, album, artist or playlist, on `device` if given.
pub(crate) fn start(
    uri: &str,
    context: Option<&str>,
    from_ms: u64,
    device: Option<&str>,
) -> Result<(), Error> {
    let mut body = start_body(uri, context);
    if from_ms > 0 {
        body["position_ms"] = from_ms.into();
    }
    put_on(&body, device)
}

/// Plays these songs, one after another, the first from `from_ms`.
pub(crate) fn play_songs(uris: &[&str], from_ms: u64, device: Option<&str>) -> Result<(), Error> {
    // Says where to begin, or shuffle would choose.
    let mut body = json!({ "uris": uris, "offset": { "position": 0 } });
    if from_ms > 0 {
        body["position_ms"] = from_ms.into();
    }
    put_on(&body, device)
}

/// The user's ID, asked for once, so that playing doesn't wait for it.
fn user() -> Result<String, Error> {
    let file = store::path("me.json");
    if let Some(id) = store::read(&file) {
        return Ok(id);
    }
    let me = send("GET", &format!("{API}/me"), None)?;
    let id = me["id"].as_str().ok_or_else(|| "No user.".to_owned())?;
    let _ = store::write(&file, &id);
    Ok(id.to_owned())
}

/// What Liked Songs play in.
pub(crate) fn liked_context() -> Result<String, Error> {
    user().map(|id| format!("spotify:user:{id}:collection"))
}

/// Plays `uris`, the Liked Songs from the one chosen on, within Liked Songs. Spotify doesn't
/// document their context, so without it they are sent as they are, and end with the last.
pub(crate) fn play_liked(uris: &[&str], device: Option<&str>) -> Result<(), Error> {
    let first = uris.first().copied().unwrap_or_default();
    let within = liked_context().and_then(|context| start(first, Some(&context), 0, device));
    match within {
        Err(Error::Other(_)) => play_songs(uris, 0, device),
        done => done,
    }
}

fn put_on(body: &Value, device: Option<&str>) -> Result<(), Error> {
    let on = |id: &str| {
        let url = format!("{API}/me/player/play?device_id={}", auth::encode(id));
        send("PUT", &url, Some(body)).map(drop)
    };
    if let Some(id) = device {
        return on(id);
    }
    match send("PUT", &format!("{API}/me/player/play"), Some(body)) {
        Err(Error::NoDevice) => on(&first_device()?),
        other => other.map(drop),
    }
}

/// Moves playback to another device.
pub(crate) fn transfer(id: &str, play: bool) -> Result<(), Error> {
    let body = json!({ "device_ids": [id], "play": play });
    send("PUT", &format!("{API}/me/player"), Some(&body)).map(drop)
}

/// The device after `current`, going round.
fn following<'a>(ids: &'a [String], current: &str) -> Option<&'a String> {
    let next = ids
        .iter()
        .position(|id| id == current)
        .map_or(0, |at| at + 1);
    ids.get(next % ids.len().max(1))
}

/// Moves playback to the next device.
pub(crate) fn next_device(current: &str, playing: bool) -> Result<(), Error> {
    let ids: Vec<String> = devices()?.into_iter().map(|device| device.id).collect();
    transfer(following(&ids, current).ok_or(Error::NoDevice)?, playing)
}

#[cfg(test)]
mod tests {
    #[test]
    fn soloist_s_covers_are_smaller_in_low_power() {
        let sizes = ["small", "default", "large"];
        let covers: Vec<_> = sizes
            .iter()
            .map(|size| serde_json::json!({ "url": format!("https://i.scdn.co/image/{size}"), "size": size }))
            .collect();
        let taken = || super::cover_url(covers.iter(), true);
        assert!(taken().ends_with("large"));
        assert!(crate::settings::update(|settings| settings.low_power = true).is_ok());
        assert!(taken().ends_with("default"));
    }

    use super::*;

    #[test]
    fn reads_a_song_and_an_episode() {
        let song = json!({
            "is_playing": true, "progress_ms": 1000, "device": { "id": "d", "name": "PC" },
            "item": { "name": "Song", "duration_ms": 2000,
                      "artists": [{ "name": "A" }, { "name": "B" }] },
        });
        let playback = parse(&song).unwrap_or_default();
        assert_eq!((playback.artist.as_str(), playback.playing), ("A, B", true));
        assert_eq!(playback.artist_name, "A");
        let episode = json!({ "item": { "name": "Ep", "show": { "name": "Show" } } });
        assert_eq!(parse(&episode).unwrap_or_default().artist, "Show");
        assert_eq!(parse(&Value::Null), None);
        let limited = json!({ "item": { "name": "S" },
            "actions": { "disallows": { "seeking": true, "pausing": false } } });
        assert_eq!(parse(&limited).unwrap_or_default().disallows, ["seeking"]);
    }

    #[test]
    fn a_picture_needs_a_sharper_cover_than_characters() {
        let sizes = json!([{ "url": "64", "width": 64 }, { "url": "300", "width": 300 },
                           { "url": "640", "width": 640 }]);
        let url =
            |images: &Value, picture| cover_url(images.as_array().into_iter().flatten(), picture);
        assert_eq!(url(&sizes, true), "300");
        assert_eq!(url(&sizes, false), "64");
        let unsized_ones = json!([{ "url": "small" }, { "url": "large" }]);
        assert_eq!(url(&unsized_ones, true), "large");
        assert_eq!(url(&json!([]), true), "");
    }

    #[test]
    fn a_song_plays_within_its_album() {
        let song = start_body("spotify:track:1", Some("spotify:album:2"));
        assert_eq!(song["context_uri"], "spotify:album:2");
        assert_eq!(song["offset"]["uri"], "spotify:track:1");
        assert_eq!(
            start_body("spotify:track:1", None)["uris"][0],
            "spotify:track:1"
        );
        assert_eq!(
            start_body("spotify:artist:3", None)["context_uri"],
            "spotify:artist:3"
        );
    }

    #[test]
    fn commands_become_requests() {
        let url = |words: &[&str]| request_for(words).map(|(_, url)| url);
        assert_eq!(url(&["pause"]), Some(format!("{API}/me/player/pause")));
        assert_eq!(
            url(&["seek", "1000"]),
            Some(format!("{API}/me/player/seek?position_ms=1000"))
        );
        let queued = format!("{API}/me/player/queue?uri=spotify%3Atrack%3A1");
        assert_eq!(url(&["queue", "spotify:track:1"]), Some(queued));
        assert_eq!(url(&["install"]), None);
    }

    #[test]
    fn devices_go_round() {
        let ids = ["a".to_owned(), "b".to_owned()];
        assert_eq!(following(&ids, "a"), Some(&ids[1]));
        assert_eq!(following(&ids, "b"), Some(&ids[0]));
        assert_eq!(following(&ids, "gone"), Some(&ids[0]));
        assert_eq!(following(&[], "a"), None);
    }

    #[test]
    fn plays_and_moves_on_the_first_device_when_none_is_active() {
        crate::testing::login();
        let none = r#"{"error":{"reason":"NO_ACTIVE_DEVICE"}}"#;
        let devices = r#"{"devices":[{"id":"a","name":"A"},{"id":"b","name":"B"}]}"#;
        for start in [true, false] {
            crate::testing::reply(404, none);
            crate::testing::reply(200, devices);
            crate::testing::reply(204, "");
            let done = if start {
                play_songs(&["spotify:track:1"], 0, None)
            } else {
                play(None)
            };
            assert_eq!(done, Ok(()));
        }
        crate::testing::reply(200, devices);
        crate::testing::reply(204, "");
        assert_eq!(next_device("a", true), Ok(()));
        let last = crate::testing::requests().len() - 1;
        let body = crate::testing::body(last).unwrap_or_default();
        assert_eq!(body["device_ids"][0], "b");
    }
}
