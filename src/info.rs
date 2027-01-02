//! What the page of a song or an artist says.
//!
//! Spotify tells little of either, so credits and an artist's life come from `MusicBrainz`, and the
//! biography from `Wikipedia`, by way of the `Wikidata` entry that `MusicBrainz` links to. Both are only
//! asked when a page is opened, or for the biography on the panel, and what they said is kept. Nothing is shown of a match that is not
//! certain: a song must agree by ISRC or by name, artist and length, and an artist by the Spotify
//! link that `MusicBrainz` has, never by name.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

mod more;

use crate::api::text;
use crate::{
    api::{self, clean},
    auth::encode,
    cover, desktop, settings,
    store::{self, now_ms, Lock},
    sys,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{cell::RefCell, time::Duration};

const MUSICBRAINZ: &str = "https://musicbrainz.org/ws/2";
const WIKIDATA: &str = "https://www.wikidata.org/w/api.php";
pub(crate) const WIKIPEDIA: &str = "https://en.wikipedia.org/";
/// Names the app, its version and where the project is, as `MusicBrainz` and Wikimedia ask, and
/// nothing of the user.
const AGENT: &str = concat!(
    "rexkit-jukebox/",
    env!("CARGO_PKG_VERSION"),
    " ( ",
    env!("CARGO_PKG_REPOSITORY"),
    " )"
);
/// `MusicBrainz` allows one request a second.
const GAP_MS: u64 = 1100;
/// How often a busy `MusicBrainz` is asked again, and the longest wait before that.
const TRIES: u32 = 4;
const LONGEST_MS: u64 = 16_000;
/// What shows while it is asked again, and once that is given up.
const RETRYING: &str = "MusicBrainz is busy, retrying…";
pub(crate) const BUSY: &str = "MusicBrainz is busy.";
/// The most answers of `MusicBrainz` kept for a page that isn't whole yet.
const ANSWERS: usize = 8;
/// The most pages kept.
const KEPT: usize = 30;
/// The most characters of a biography.
const BIO: usize = 3000;
/// How far the length may be off: with the same ISRC, and without one.
const SAME_ISRC_MS: u64 = 5000;
const SAME_NAME_MS: u64 = 3000;

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Fact {
    pub(crate) label: String,
    /// Empty for a heading.
    pub(crate) value: String,
    /// Where a click on it goes, if anywhere.
    pub(crate) uri: String,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub(crate) struct Info {
    pub(crate) uri: String,
    pub(crate) title: String,
    pub(crate) facts: Vec<Fact>,
    pub(crate) bio: String,
    /// The article that the biography is from.
    pub(crate) source: String,
    pub(crate) image: String,
    /// Whether the page of a song was asked since these have their cover.
    #[serde(default)]
    pub(crate) pictured: bool,
    pub(crate) problem: String,
    /// Whether everything was asked, so that it is not asked again.
    pub(crate) whole: bool,
    /// Which of `MusicBrainz` and Wikipedia were on when it was asked.
    #[serde(default)]
    pub(crate) asked: (bool, bool),
    /// When a busy `MusicBrainz` may be asked again.
    #[serde(default)]
    pub(crate) again_at_ms: u64,
}

impl Info {
    fn fact(&mut self, label: &str, value: &str, uri: &str) {
        self.facts.push(Fact {
            label: label.to_owned(),
            value: clean(value),
            uri: uri.to_owned(),
        });
    }

    fn heading(&mut self, label: &str) {
        self.fact(label, "", "");
    }

    /// A fact that says so when there is nothing to tell.
    fn told(&mut self, label: &str, values: &[String]) {
        let value = values.join(", ");
        let value = if value.is_empty() { "unknown" } else { &value };
        self.fact(label, value, "");
    }
}

fn all() -> Vec<Info> {
    store::load("info.json").unwrap_or_default()
}

/// What is kept of the page of `uri`.
pub(crate) fn load(uri: &str) -> Option<Info> {
    all().into_iter().find(|info| info.uri == uri)
}

fn keep(info: &Info) {
    let _lock = Lock::brief("info.lock");
    let mut pages = all();
    pages.retain(|page| page.uri != info.uri);
    pages.push(info.clone());
    let spare = pages.len().saturating_sub(KEPT);
    let _ = store::save("info.json", &pages[spare..].to_vec());
}

/// Which of `MusicBrainz` and Wikipedia may be asked. Wikipedia is reached through the first.
pub(crate) fn may_ask() -> (bool, bool) {
    let settings = settings::get();
    (
        settings.musicbrainz,
        settings.musicbrainz && settings.wikipedia,
    )
}

thread_local! {
    /// The page that this process gets, to say on it that it has to wait.
    static FETCHING: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Says on the page that shows meanwhile that it takes longer.
fn say_retrying() {
    let uri = FETCHING.with_borrow(Clone::clone);
    let mut page = load(&uri).unwrap_or_else(|| Info {
        uri: uri.clone(),
        ..Info::default()
    });
    page.whole = false;
    RETRYING.clone_into(&mut page.problem);
    keep(&page);
}

/// Gets the page of a song or artist. Runs in the background.
pub(crate) fn fetch(uri: &str) {
    fetch_with(uri, may_ask());
}

/// The same for the artist card of the panel, which shows of other hosts only the biography: they
/// are only asked for it, and a page opened later asks them then.
pub(crate) fn fetch_card(uri: &str) {
    let asked = may_ask();
    fetch_with(uri, if asked.1 { asked } else { (false, false) });
}

/// Gets only the picture of a page that is kept, once another page's has taken its place.
pub(crate) fn fetch_picture(uri: &str) {
    if let Some(page) = load(uri) {
        cover::fetch_page(&page.image);
    }
}

fn fetch_with(uri: &str, asked: (bool, bool)) {
    FETCHING.set(uri.to_owned());
    let mut info = Info {
        uri: uri.to_owned(),
        asked,
        pictured: true,
        ..Info::default()
    };
    let id = encode(uri.rsplit(':').next().unwrap_or_default());
    let done = if uri.starts_with("spotify:track:") {
        let done = song(&mut info, &id);
        more::add(&mut info);
        done
    } else if uri.starts_with("spotify:episode:") {
        episode(&mut info, &id)
    } else {
        artist(&mut info, &id)
    };
    match done {
        Ok(()) => {
            info.whole = true;
            let _ = std::fs::remove_file(store::path("answers.json"));
        }
        Err(why) => {
            // What was found before stays, where this time got less far.
            if let Some(before) = load(uri).filter(|page| page.facts.len() > info.facts.len()) {
                info = Info {
                    asked: info.asked,
                    whole: false,
                    ..before
                };
            }
            if why == BUSY {
                let from: u64 = store::load("musicbrainz.json").unwrap_or_default();
                info.again_at_ms = from.max(now_ms());
            }
            info.problem = why;
        }
    }
    keep(&info);
}

/// Shows what there is while more is asked for, unless the page kept has more already.
fn show(info: &Info) {
    if load(&info.uri).is_none_or(|kept| kept.facts.len() <= info.facts.len()) {
        keep(info);
    }
}

/// `musicbrainz`, but not asked again for what it already answered to a page that then failed.
fn remembered(path: &str) -> Result<Option<Value>, String> {
    let file = store::path("answers.json");
    let kept = || store::read::<Vec<(String, Value)>>(&file).unwrap_or_default();
    if let Some((_, answer)) = kept().into_iter().find(|(asked, _)| asked == path) {
        return Ok(Some(answer).filter(|answer| !answer.is_null()));
    }
    let answer = musicbrainz(path)?;
    let mut all = kept();
    all.push((path.to_owned(), answer.clone().unwrap_or_default()));
    let spare = all.len().saturating_sub(ANSWERS);
    let _ = store::write(&file, &all[spare..].to_vec());
    Ok(answer)
}

fn spotify(path: &str) -> Result<Value, String> {
    api::get(path).map_err(|err| err.to_string())
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

/// Why a host gave no answer.
#[derive(Debug, PartialEq, Eq)]
enum Failed {
    /// It asks to be tried later, after so many seconds if it says.
    Busy(Option<u64>),
    Other(String),
}

/// Asks a host outside Spotify. `None` when it has no such thing.
fn ask(url: &str) -> Result<Option<Value>, Failed> {
    let host = url.split('/').nth(2).unwrap_or_default();
    let agent = api::agent().map_err(Failed::Other)?;
    let request = agent.get(url).set("User-Agent", AGENT);
    match request.call() {
        Ok(response) => response
            .into_json()
            .map(Some)
            .map_err(|_| Failed::Other(format!("{host}: unreadable answer."))),
        Err(ureq::Error::Status(404, _)) => Ok(None),
        Err(ureq::Error::Status(429 | 503, response)) => {
            let after = response.header("Retry-After");
            Err(Failed::Busy(after.and_then(|text| text.parse().ok())))
        }
        Err(ureq::Error::Status(status, _)) => {
            Err(Failed::Other(format!("{host}: HTTP {status}.")))
        }
        Err(_) => Err(Failed::Other(format!("Can't reach {host}."))),
    }
}

/// The same for the hosts that have no rate of their own to keep to.
fn outside(url: &str) -> Result<Option<Value>, String> {
    ask(url).map_err(|failed| match failed {
        Failed::Busy(_) => {
            let host = url.split('/').nth(2).unwrap_or_default();
            format!("{host} is busy.")
        }
        Failed::Other(why) => why,
    })
}

/// Asks `MusicBrainz`. Whichever process it is, only one asks at a time, and no sooner after the
/// one before than is allowed. While it is busy, it is asked again after longer and longer.
fn musicbrainz(path: &str) -> Result<Option<Value>, String> {
    let and = if path.contains('?') { '&' } else { '?' };
    let url = format!("{MUSICBRAINZ}/{path}{and}fmt=json");
    let stamp = store::path("musicbrainz.json");
    let (stale, step) = (Duration::from_secs(40), Duration::from_millis(100));
    for again in 0..TRIES {
        // Held over the request, so that no other one goes out beside it.
        let Some(_turn) = Lock::take("musicbrainz.lock", stale, 600, step) else {
            break;
        };
        // No request before this.
        let from: u64 = store::read(&stamp).unwrap_or_default();
        let wait = from.saturating_sub(now_ms()).min(LONGEST_MS);
        if wait > 0 {
            sys::sleep(Duration::from_millis(wait));
        }
        let answer = ask(&url);
        let gap = match &answer {
            Err(Failed::Busy(after)) => {
                let asked = after.map_or(0, |seconds| seconds.saturating_mul(1000));
                (GAP_MS << (again + 1)).max(asked)
            }
            _ => GAP_MS,
        };
        let _ = store::write(&stamp, &now_ms().saturating_add(gap));
        match answer {
            Ok(found) => return Ok(found),
            Err(Failed::Other(why)) => return Err(why),
            // Asked to stay away for long.
            Err(Failed::Busy(_)) if gap > LONGEST_MS => break,
            Err(Failed::Busy(_)) => say_retrying(),
        }
    }
    Err(BUSY.to_owned())
}

/// Only letters and digits, to compare names by.
fn plain(name: &str) -> String {
    let letters = name.chars().filter(|c| c.is_alphanumeric());
    letters.flat_map(char::to_lowercase).collect()
}

/// What a recording must agree with.
struct Sought<'a> {
    title: &'a str,
    artists: &'a [String],
    length: u64,
}

/// The ID of the recording among `found` that is closest in length of those that agree.
fn matching(found: &Value, sought: &Sought<'_>, by_isrc: bool) -> Option<String> {
    let off = |one: &Value| one["length"].as_u64().map(|ms| ms.abs_diff(sought.length));
    let agrees = |one: &&Value| {
        let credited = list(&one["artist-credit"]).any(|credit| {
            let name = plain(&text(&credit["name"]));
            sought.artists.iter().any(|artist| plain(artist) == name)
        });
        let near = if by_isrc {
            off(one).is_none_or(|off| off <= SAME_ISRC_MS)
        } else {
            plain(&text(&one["title"])) == plain(sought.title)
                && off(one).is_some_and(|off| off <= SAME_NAME_MS)
        };
        credited && near
    };
    list(&found["recordings"])
        .filter(agrees)
        .min_by_key(|one| off(one).unwrap_or(u64::MAX))
        .map(|one| encode(&text(&one["id"])))
}

fn recording(isrc: &str, sought: &Sought<'_>) -> Result<Option<String>, String> {
    if !isrc.is_empty() {
        let path = format!("isrc/{}?inc=artist-credits", encode(isrc));
        let found = remembered(&path)?;
        if let Some(id) = found.and_then(|found| matching(&found, sought, true)) {
            return Ok(Some(id));
        }
    }
    let quoted = |words: &str| format!("\"{}\"", words.replace(['"', '\\'], " "));
    let Some(artist) = sought.artists.first() else {
        return Ok(None);
    };
    let query = format!(
        "recording:{} AND artist:{}",
        quoted(sought.title),
        quoted(artist)
    );
    let found = remembered(&format!("recording?query={}&limit=25", encode(&query)))?;
    Ok(found.and_then(|found| matching(&found, sought, false)))
}

/// Who wrote, composed, produced and played.
#[derive(Default)]
struct Credits([Vec<String>; 5]);

const ROLES: [&str; 5] = ["Writer", "Composer", "Lyricist", "Producer", "Performers"];

impl Credits {
    fn add(&mut self, role: usize, name: String) {
        if !name.is_empty() && !self.0[role].contains(&name) {
            self.0[role].push(name);
        }
    }

    fn read(recording: &Value) -> Self {
        let mut credits = Self::default();
        for relation in list(&recording["relations"]) {
            let name = text(&relation["artist"]["name"]);
            match relation["type"].as_str() {
                Some("producer") => credits.add(3, name),
                Some("instrument" | "vocal" | "performer") => {
                    let played: Vec<String> = list(&relation["attributes"]).map(text).collect();
                    let played = played.join(", ");
                    let with = if played.is_empty() {
                        name
                    } else {
                        format!("{name} ({played})")
                    };
                    credits.add(4, with);
                }
                _ => {}
            }
            for relation in list(&relation["work"]["relations"]) {
                let role = match relation["type"].as_str() {
                    Some("writer") => 0,
                    Some("composer") => 1,
                    Some("lyricist") => 2,
                    _ => continue,
                };
                credits.add(role, text(&relation["artist"]["name"]));
            }
        }
        credits
    }
}

fn song(info: &mut Info, id: &str) -> Result<(), String> {
    let song = spotify(&format!("tracks/{id}"))?;
    info.title = text(&song["name"]);
    let artists: Vec<String> = list(&song["artists"])
        .map(|one| text(&one["name"]))
        .collect();
    for artist in list(&song["artists"]) {
        info.fact("Artist", &text(&artist["name"]), &text(&artist["uri"]));
    }
    let album = &song["album"];
    info.fact("Album", &text(&album["name"]), &text(&album["uri"]));
    // The size that the bars show, so that the song that plays is not downloaded again.
    let image = api::cover_url(
        list(&album["images"]).collect::<Vec<_>>().into_iter().rev(),
        cover::pictures(),
    );
    if cover::from_spotify(&image) {
        cover::fetch_page(&image);
        info.image = image;
    }
    info.told("Released", &told(&album["release_date"]));
    let number = song["track_number"].as_u64();
    let track = number.map(|number| match song["disc_number"].as_u64() {
        Some(disc @ 2..) => format!("{number}, disc {disc}"),
        _ => number.to_string(),
    });
    info.told("Track", track.as_slice());
    let length = song["duration_ms"].as_u64().unwrap_or_default();
    let seconds = length / 1000;
    let clock = format!("{}:{:02}", seconds / 60, seconds % 60);
    info.fact("Length", &clock, "");
    let explicit = song["explicit"]
        .as_bool()
        .map(|yes| if yes { "yes" } else { "no" }.to_owned());
    info.told("Explicit", explicit.as_slice());
    // What Spotify says shows while MusicBrainz is asked.
    show(info);
    if !info.asked.0 {
        info.heading("MusicBrainz");
        info.fact("Credits", "off: press , to turn MusicBrainz on", "");
        return Ok(());
    }

    let sought = Sought {
        title: &info.title.clone(),
        artists: &artists,
        length,
    };
    let isrc = text(&song["external_ids"]["isrc"]);
    let recording = match recording(&isrc, &sought)? {
        Some(id) => remembered(&format!(
            "recording/{id}?inc=artist-rels+work-rels+work-level-rels"
        ))?,
        None => None,
    };
    info.heading("Credits from MusicBrainz");
    let Some(recording) = recording else {
        info.fact("Credits", "unknown: no certain match", "");
        return Ok(());
    };
    for (role, names) in ROLES.iter().zip(&Credits::read(&recording).0) {
        info.told(role, names);
    }
    Ok(())
}

/// A text of Spotify's or `MusicBrainz`'s, if there is one.
fn told(value: &Value) -> Vec<String> {
    Some(text(value))
        .filter(|text| !text.is_empty())
        .into_iter()
        .collect()
}

/// What Spotify says of a podcast episode. No other host is asked.
fn episode(info: &mut Info, id: &str) -> Result<(), String> {
    let episode = spotify(&format!("episodes/{id}"))?;
    info.title = text(&episode["name"]);
    info.fact("Podcast", &text(&episode["show"]["name"]), "");
    info.told("Released", &told(&episode["release_date"]));
    let minutes = episode["duration_ms"].as_u64().unwrap_or_default() / 60_000;
    info.fact("Length", &format!("{minutes} min"), "");
    info.bio = text(&episode["description"]);
    Ok(())
}

fn artist(info: &mut Info, id: &str) -> Result<(), String> {
    let artist = spotify(&format!("artists/{id}"))?;
    info.title = text(&artist["name"]);
    let images = list(&artist["images"]).next();
    let image = images.map(|image| text(&image["url"])).unwrap_or_default();
    if cover::from_spotify(&image) {
        cover::fetch_artist(&image);
        info.image = image;
    }
    // Spotify has stopped telling apps this, but may again, or to some.
    if let Some(followers) = artist["followers"]["total"].as_u64() {
        info.fact("Followers", &grouped(followers), "");
    }
    let albums = format!("albums:spotify:artist:{id}");
    info.fact("Albums", "on Spotify", &albums);
    show(info);
    if !info.asked.0 {
        info.heading("Facts");
        info.fact("More", "off: press , to turn MusicBrainz on", "");
        let genres: Vec<String> = list(&artist["genres"]).map(text).collect();
        info.told("Genres", &genres);
        return Ok(());
    }

    let link = desktop::link(&info.uri).unwrap_or_default();
    let path = format!("url?resource={}&inc=artist-rels", encode(&link));
    let found = remembered(&path)?.unwrap_or_default();
    let mbid = list(&found["relations"]).find_map(|one| one["artist"]["id"].as_str());
    info.heading("From MusicBrainz");
    let known = match mbid {
        Some(mbid) => {
            let inc = "url-rels+artist-rels+genres";
            remembered(&format!("artist/{}?inc={inc}", encode(mbid)))?
        }
        None => None,
    };
    let Some(known) = known else {
        info.fact("Artist", "unknown: not linked to this Spotify artist", "");
        let genres: Vec<String> = list(&artist["genres"]).map(text).collect();
        info.told("Genres", &genres);
        return Ok(());
    };
    life(info, &known);
    let page = list(&known["relations"])
        .filter(|one| one["type"] == "wikidata")
        .find_map(|one| one["url"]["resource"].as_str());
    if let Some(page) = page.filter(|_| info.asked.1) {
        biography(info, page)?;
    }
    Ok(())
}

/// What `MusicBrainz` knows of an artist.
fn life(info: &mut Info, known: &Value) {
    let person = known["type"] == "Person";
    info.told("Type", &told(&known["type"]));
    let places = [&known["begin-area"]["name"], &known["area"]["name"]];
    let mut origin: Vec<String> = places.iter().flat_map(|place| told(place)).collect();
    origin.dedup();
    info.told("Origin", &origin);
    let span = &known["life-span"];
    let begin = text(&span["begin"]);
    let end = text(&span["end"]);
    let ended = span["ended"].as_bool().unwrap_or_default();
    let years = match (begin.get(..4), end.get(..4), ended) {
        (Some(begin), Some(end), _) => vec![format!("{begin} to {end}")],
        (Some(begin), None, false) if !person => vec![format!("{begin} to now")],
        (Some(begin), None, _) => vec![begin.to_owned()],
        _ => Vec::new(),
    };
    // A person's span is their life, not their years of music.
    info.told(if person { "Lived" } else { "Active" }, &years);
    if !person {
        let mut members: Vec<String> = Vec::new();
        for one in list(&known["relations"]) {
            if one["type"] != "member of band" || one["direction"] != "backward" {
                continue;
            }
            let mut name = text(&one["artist"]["name"]);
            if one["ended"] == true {
                name.push_str(" (former)");
            }
            if !members.contains(&name) {
                members.push(name);
            }
        }
        info.told("Members", &members);
    }
    let mut genres: Vec<&Value> = list(&known["genres"]).collect();
    genres.sort_by_key(|genre| std::cmp::Reverse(genre["count"].as_u64()));
    let genres: Vec<String> = genres
        .iter()
        .take(8)
        .map(|one| text(&one["name"]))
        .collect();
    info.told("Genres", &genres);
}

/// The start of the English article that a Wikidata entry links to.
fn biography(info: &mut Info, wikidata: &str) -> Result<(), String> {
    let item = wikidata.rsplit('/').next().unwrap_or_default();
    let digits = item.strip_prefix('Q').unwrap_or_default();
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(());
    }
    let asked = format!(
        "{WIKIDATA}?action=wbgetentities&props=sitelinks&sitefilter=enwiki&format=json&ids={item}"
    );
    let entry = outside(&asked)?.unwrap_or_default();
    let title = text(&entry["entities"][item]["sitelinks"]["enwiki"]["title"]);
    if title.is_empty() {
        return Ok(());
    }
    let title = encode(&title.replace(' ', "_"));
    let summary = outside(&format!("{WIKIPEDIA}api/rest_v1/page/summary/{title}"))?;
    let Some(summary) = summary.filter(|summary| summary["type"] != "disambiguation") else {
        return Ok(());
    };
    info.bio = text(&summary["extract"]).chars().take(BIO).collect();
    if !info.bio.is_empty() {
        info.source = format!("{WIKIPEDIA}wiki/{title}");
    }
    Ok(())
}

/// `1234567` as `1,234,567`.
fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    const TRACK: &str = "spotify:track:t";
    const ARTIST: &str = "spotify:artist:a1";

    #[test]
    fn an_episode_says_what_it_is_about() {
        testing::login();
        testing::reply(
            200,
            r#"{"name":"Pilot","show":{"name":"Talk"},"release_date":"2026-05-04",
                "duration_ms":1800000,"description":"Where it began."}"#,
        );
        fetch("spotify:episode:e1");
        let page = load("spotify:episode:e1").unwrap_or_default();
        assert!(page.whole, "{}", page.problem);
        assert_eq!(
            (page.title.as_str(), page.bio.as_str()),
            ("Pilot", "Where it began.")
        );
        assert_eq!(value(&page, "Released"), "2026-05-04");
        assert_eq!(value(&page, "Length"), "30 min");
    }

    fn value(info: &Info, label: &str) -> String {
        let fact = info.facts.iter().find(|fact| fact.label == label);
        fact.map_or_else(String::new, |fact| fact.value.clone())
    }

    fn allow(musicbrainz: bool, wikipedia: bool) {
        let done = settings::update(|settings| {
            settings.musicbrainz = musicbrainz;
            settings.wikipedia = wikipedia;
        });
        assert!(done.is_ok());
    }

    fn urls() -> Vec<String> {
        testing::requests()
            .into_iter()
            .map(|request| request.url)
            .collect()
    }

    fn track(isrc: &str) {
        testing::reply(
            200,
            &format!(
                r#"{{"name":"So Long","duration_ms":200000,"explicit":false,"track_number":3,
                "disc_number":2,"external_ids":{{"isrc":"{isrc}"}},
                "artists":[{{"name":"The Band","uri":"{ARTIST}"}},{{"name":"Guest","uri":"spotify:artist:g"}}],
                "album":{{"name":"First","uri":"spotify:album:f","release_date":"1999-05-01"}}}}"#
            ),
        );
    }

    fn found(title: &str, artist: &str, length: u64) -> String {
        format!(
            r#"{{"recordings":[{{"id":"r1","title":"{title}","length":{length},
            "artist-credit":[{{"name":"{artist}"}}]}}]}}"#
        )
    }

    const CREDITS: &str = r#"{"relations":[
        {"type":"producer","artist":{"name":"Pat"}},
        {"type":"instrument","attributes":["guitar"],"artist":{"name":"Gil"}},
        {"type":"vocal","artist":{"name":"Val"}},
        {"type":"performance","work":{"relations":[
            {"type":"writer","artist":{"name":"Wes"}},
            {"type":"composer","artist":{"name":"Cam"}},
            {"type":"composer","artist":{"name":"Cam"}},
            {"type":"publishing"}]}}]}"#;

    #[test]
    fn a_song_has_what_spotify_says_and_credits_by_isrc() {
        testing::login();
        allow(true, true);
        track("US123");
        testing::reply(200, &found("So Long (live)", "The Band", 201_000));
        testing::reply(200, CREDITS);
        fetch(TRACK);
        let info = load(TRACK).unwrap_or_default();
        assert!(info.whole, "{}", info.problem);
        for (label, expected) in [
            ("Artist", "The Band"),
            ("Album", "First"),
            ("Released", "1999-05-01"),
            ("Track", "3, disc 2"),
            ("Length", "3:20"),
            ("Explicit", "no"),
            ("Writer", "Wes"),
            ("Composer", "Cam"),
            ("Lyricist", "unknown"),
            ("Producer", "Pat"),
            ("Performers", "Gil (guitar), Val"),
        ] {
            assert_eq!(value(&info, label), expected, "{label}");
        }
        assert!(urls()[1].contains("/isrc/US123?inc=artist-credits&fmt=json"));
        assert!(urls()[2].contains("/recording/r1?inc=artist-rels+work-rels"));
        // Named, and nothing of the user.
        let asked = testing::requests();
        assert_eq!(asked[1].agent.as_deref(), Some(AGENT));
        assert!(asked[1].authorization.is_none());
    }

    #[test]
    fn a_song_without_a_certain_match_has_no_credits() {
        testing::login();
        allow(true, true);
        for (title, artist, length) in [
            ("So Long", "Another", 200_000),
            ("So Long", "The Band", 260_000),
            ("So Long Again", "The Band", 200_000),
        ] {
            track("");
            testing::reply(200, &found(title, artist, length));
            fetch(TRACK);
            let info = load(TRACK).unwrap_or_default();
            assert_eq!(value(&info, "Credits"), "unknown: no certain match");
            assert_eq!(value(&info, "Writer"), "");
        }
        assert!(urls()[1].contains("/recording?query=recording%3A%22So%20Long%22"));
        // The name, artist and length agree, after an ISRC that MusicBrainz lacks.
        track("US9");
        testing::reply(404, "");
        testing::reply(200, &found("so long!", "the band", 202_000));
        testing::reply(200, "{}");
        fetch(TRACK);
        assert_eq!(value(&load(TRACK).unwrap_or_default(), "Writer"), "unknown");
    }

    #[test]
    fn an_artist_has_facts_and_a_biography_reached_by_links() {
        testing::login();
        allow(true, true);
        testing::reply(
            200,
            r#"{"name":"The Band","followers":{"total":1234567},"images":[{"url":"https://i.scdn.co/image/p"}]}"#,
        );
        testing::reply(200, "not a picture");
        testing::reply(200, r#"{"relations":[{"artist":{"id":"m1"}}]}"#);
        testing::reply(
            200,
            r#"{"type":"Group","begin-area":{"name":"Leeds"},"area":{"name":"England"},
            "life-span":{"begin":"1990-02","ended":false},
            "genres":[{"name":"pop","count":1},{"name":"rock","count":5}],
            "relations":[
              {"type":"member of band","direction":"backward","artist":{"name":"Ann"}},
              {"type":"member of band","direction":"backward","ended":true,"artist":{"name":"Bo"}},
              {"type":"wikidata","url":{"resource":"https://www.wikidata.org/wiki/Q42"}}]}"#,
        );
        testing::reply(
            200,
            r#"{"entities":{"Q42":{"sitelinks":{"enwiki":{"title":"The Band (group)"}}}}}"#,
        );
        testing::reply(200, r#"{"type":"standard","extract":"A band from Leeds."}"#);
        fetch(ARTIST);
        let info = load(ARTIST).unwrap_or_default();
        assert!(info.whole, "{}", info.problem);
        for (label, expected) in [
            ("Followers", "1,234,567"),
            ("Type", "Group"),
            ("Origin", "Leeds, England"),
            ("Active", "1990 to now"),
            ("Members", "Ann, Bo (former)"),
            ("Genres", "rock, pop"),
        ] {
            assert_eq!(value(&info, label), expected, "{label}");
        }
        assert_eq!(info.bio, "A band from Leeds.");
        assert_eq!(
            info.source,
            "https://en.wikipedia.org/wiki/The_Band_%28group%29"
        );
        let asked = urls();
        assert!(asked[2].contains("url?resource=https%3A%2F%2Fopen.spotify.com%2Fartist%2Fa1"));
        assert!(asked[5].ends_with("/page/summary/The_Band_%28group%29"));
    }

    #[test]
    fn an_artist_that_musicbrainz_does_not_link_is_not_guessed_at() {
        testing::login();
        allow(true, true);
        testing::reply(200, r#"{"name":"Solo","genres":["folk"]}"#);
        testing::reply(404, "");
        fetch(ARTIST);
        let info = load(ARTIST).unwrap_or_default();
        assert!(info.whole && info.bio.is_empty() && info.image.is_empty());
        assert_eq!(
            value(&info, "Artist"),
            "unknown: not linked to this Spotify artist"
        );
        assert_eq!(value(&info, "Genres"), "folk");
        assert_eq!(value(&info, "Followers"), "");
        assert_eq!(urls().len(), 2);
    }

    #[test]
    fn a_person_has_a_life_and_no_members() {
        let mut info = Info::default();
        let known = serde_json::json!({"type": "Person", "life-span": {"begin": "1950-01-01"}});
        life(&mut info, &known);
        assert_eq!(value(&info, "Lived"), "1950");
        assert_eq!(value(&info, "Members"), "");
        assert_eq!(value(&info, "Origin"), "unknown");
        let mut info = Info::default();
        life(
            &mut info,
            &serde_json::json!({"life-span": {"begin": "1950", "end": "1960"}}),
        );
        assert_eq!(value(&info, "Active"), "1950 to 1960");
        assert_eq!(grouped(1000), "1,000");
        assert_eq!(grouped(12), "12");
    }

    #[test]
    fn asks_again_while_busy_and_waits_as_long_as_told() {
        testing::login();
        FETCHING.set(TRACK.to_owned());
        testing::reply_with(503, &["Retry-After: 3"], "");
        testing::reply(429, "");
        testing::reply(200, r#"{"id":"x"}"#);
        let found = musicbrainz("artist/x");
        assert!(found.is_ok_and(|found| found.is_some()));
        assert_eq!(testing::requests().len(), 3);
        // The page said so meanwhile.
        assert_eq!(load(TRACK).unwrap_or_default().problem, RETRYING);
        // Given up after some tries, and at once when told to stay away long.
        for _ in 0..TRIES {
            testing::reply(503, "");
        }
        assert_eq!(musicbrainz("artist/x"), Err(BUSY.to_owned()));
        assert_eq!(testing::requests().len(), 3 + 4);
        testing::reply_with(503, &["Retry-After: 120"], "");
        assert_eq!(musicbrainz("artist/x"), Err(BUSY.to_owned()));
        assert_eq!(testing::requests().len(), 8);
        // The next process keeps away too.
        let from: u64 = store::load("musicbrainz.json").unwrap_or_default();
        assert!(from > now_ms() + 60_000);
        assert!(AGENT.ends_with("( https://github.com/jadendc/jukebox )"));
    }

    #[test]
    fn asking_again_goes_on_from_what_was_answered_and_keeps_what_shows() {
        testing::login();
        allow(true, true);
        track("US1");
        testing::reply(200, &found("So Long", "The Band", 200_000));
        for _ in 0..TRIES {
            testing::reply(503, "");
        }
        fetch(TRACK);
        let info = load(TRACK).unwrap_or_default();
        assert_eq!(info.problem, BUSY);
        assert!(info.again_at_ms >= now_ms());
        // Spotify fails this time, and what was found stays.
        testing::reply(500, "");
        fetch(TRACK);
        assert_eq!(value(&load(TRACK).unwrap_or_default(), "Album"), "First");
        let before = urls().len();
        track("US1");
        testing::reply(200, CREDITS);
        fetch(TRACK);
        let info = load(TRACK).unwrap_or_default();
        assert!(info.whole, "{}", info.problem);
        assert_eq!(value(&info, "Writer"), "Wes");
        // The song by its ISRC was answered already. The third asks for the artist's albums.
        assert_eq!(urls().len(), before + 3);
        assert!(!store::path("answers.json").exists());
    }

    #[test]
    fn only_one_process_asks_at_a_time() {
        testing::login();
        let held = Lock::brief("musicbrainz.lock");
        let other = testing::elsewhere(|| {
            testing::reply(200, "{}");
            let done = musicbrainz("artist/x").is_ok();
            (done, testing::requests().len())
        });
        std::thread::sleep(Duration::from_millis(300));
        assert!(!other.is_finished());
        drop(held);
        assert_eq!(other.join().unwrap_or_default(), (true, 1));
    }

    #[test]
    fn keeps_what_it_got_when_a_host_fails_and_only_so_many_pages() {
        testing::login();
        allow(true, true);
        track("");
        for _ in 0..TRIES {
            testing::reply(503, "");
        }
        fetch(TRACK);
        let info = load(TRACK).unwrap_or_default();
        assert!(!info.whole);
        assert_eq!(info.problem, BUSY);
        assert_eq!(value(&info, "Album"), "First");
        // No network at all, and an answer that can't be read.
        fetch(TRACK);
        assert_ne!(load(TRACK).unwrap_or_default().problem, "");
        testing::reply(200, "nonsense");
        assert_eq!(
            outside("https://musicbrainz.org/x"),
            Err("musicbrainz.org: unreadable answer.".to_owned())
        );
        assert_eq!(
            outside("https://musicbrainz.org/x"),
            Err("Can't reach musicbrainz.org.".to_owned())
        );
        for n in 0..KEPT + 2 {
            keep(&Info {
                uri: format!("spotify:track:{n}"),
                ..Info::default()
            });
        }
        assert_eq!(all().len(), KEPT);
        assert!(load("spotify:track:0").is_none());
    }

    #[test]
    fn asks_no_host_but_spotify_while_it_is_off() {
        testing::login();
        track("US1");
        fetch(TRACK);
        assert_eq!(
            value(&load(TRACK).unwrap_or_default(), "Credits"),
            "off: press , to turn MusicBrainz on"
        );
        testing::reply(200, r#"{"name":"Solo"}"#);
        fetch(ARTIST);
        // Wikipedia is reached through MusicBrainz, so it alone asks nothing either.
        allow(false, true);
        testing::reply(200, r#"{"name":"Solo"}"#);
        fetch(ARTIST);
        assert!(
            urls()
                .iter()
                .all(|url| url.starts_with("https://api.spotify.com/")),
            "{:?}",
            urls()
        );
        assert_eq!(urls().len(), 4);
        // With MusicBrainz alone, the link to Wikidata is not followed.
        allow(true, false);
        testing::reply(200, r#"{"name":"Solo"}"#);
        testing::reply(200, r#"{"relations":[{"artist":{"id":"m"}}]}"#);
        testing::reply(
            200,
            r#"{"relations":[{"type":"wikidata","url":{"resource":"https://www.wikidata.org/wiki/Q1"}}]}"#,
        );
        fetch(ARTIST);
        assert_eq!(urls().len(), 7);
    }
}
