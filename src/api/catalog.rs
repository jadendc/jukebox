//! Lists of things to play (search results, the library, the queue).

use super::{clean, is_saved, player, send, thumb_url, Error, API};
use crate::auth;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The most of each kind that Spotify gives for one search.
const SEARCH_PAGE: u32 = 10;
const LIBRARY_PAGE: u32 = 50;
/// The most albums that Spotify gives at once for an artist.
const ARTIST_PAGE: u32 = 10;

/// Where a list comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Source {
    Search {
        query: String,
        #[serde(default)]
        tab: Tab,
    },
    /// The parts of the library, then the playlists.
    Library,
    SavedAlbums,
    FollowedArtists,
    Recent,
    TopSongs,
    TopArtists,
    /// Saved podcast episodes.
    Episodes,
    Podcasts,
    Podcast {
        uri: String,
        name: String,
    },
    Audiobooks,
    Audiobook {
        uri: String,
        name: String,
    },
    /// The playlists, to add this song to one.
    AddTo {
        uri: String,
    },
    Liked,
    /// What plays next.
    Queue,
    /// Where music can play.
    Devices,
    Playlist {
        uri: String,
        name: String,
    },
    Album {
        uri: String,
        name: String,
    },
    /// Their albums and singles.
    Artist {
        uri: String,
        name: String,
    },
}

/// Which type of search result to ask for.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Tab {
    #[default]
    All,
    Songs,
    Albums,
    Artists,
    Playlists,
    Podcasts,
    Episodes,
    Audiobooks,
}

impl Tab {
    /// The `type=` of a search.
    const fn types(self) -> &'static str {
        match self {
            Self::All => "track,album,artist,playlist,show,episode,audiobook",
            Self::Songs => "track",
            Self::Albums => "album",
            Self::Artists => "artist",
            Self::Playlists => "playlist",
            Self::Podcasts => "show",
            Self::Episodes => "episode",
            Self::Audiobooks => "audiobook",
        }
    }
}

/// What a list says about the album or playlist that it is of.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct About {
    pub(crate) year: Option<u16>,
    pub(crate) description: String,
    pub(crate) public: Option<bool>,
    /// The album's smallest picture, which its songs don't come with.
    #[serde(default)]
    pub(crate) image: String,
}

/// A row of a list.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Found {
    /// `song`, `episode`, `album`, `artist`, `playlist`, `podcast`, `book`,
    /// `chapter`, `device`, or empty for a part of the library.
    pub(crate) kind: String,
    pub(crate) name: String,
    /// The artists, or the owner of a playlist.
    pub(crate) by: String,
    pub(crate) uri: String,
    /// What a song plays within, so that music goes on after it.
    pub(crate) context: Option<String>,
    /// The list that this row stands for.
    #[serde(default)]
    pub(crate) opens: Option<Source>,
    /// Where an episode was left.
    #[serde(default)]
    pub(crate) resume_ms: u64,
    /// Where it is in its list, counting the rows that aren't shown.
    #[serde(default)]
    pub(crate) at: u32,
    #[serde(default)]
    pub(crate) duration_ms: u64,
    /// When it came out.
    #[serde(default)]
    pub(crate) year: Option<u16>,
    /// The album of a song, or the show of an episode.
    #[serde(default)]
    pub(crate) album: String,
    #[serde(default)]
    pub(crate) album_uri: String,
    /// The first artist.
    #[serde(default)]
    pub(crate) artist_uri: String,
    /// Their name, which may have a comma in it, so it can't be cut out of `by`.
    #[serde(default)]
    pub(crate) artist_name: String,
    /// The smallest picture: of the album, show or artist.
    #[serde(default)]
    pub(crate) image: String,
}

/// The rows above the playlists.
fn library_parts() -> Vec<Found> {
    [
        ("Liked Songs", Source::Liked),
        ("Saved albums", Source::SavedAlbums),
        ("Followed artists", Source::FollowedArtists),
        ("Recently played", Source::Recent),
        ("Your top songs", Source::TopSongs),
        ("Your top artists", Source::TopArtists),
        ("Saved episodes", Source::Episodes),
        ("Podcasts", Source::Podcasts),
        ("Audiobooks", Source::Audiobooks),
    ]
    .into_iter()
    .map(|(name, source)| Found {
        name: name.to_owned(),
        opens: Some(source),
        ..Found::default()
    })
    .collect()
}

/// Some rows, and where the ones after them start.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Page {
    pub(crate) rows: Vec<Found>,
    pub(crate) next: Option<u32>,
    /// Only with the first page of an album or playlist.
    pub(crate) about: Option<About>,
}

fn text(value: &Value) -> String {
    clean(value.as_str().unwrap_or_default())
}

/// The year of a `release_date` such as `1997-05-21`.
pub(super) fn year(item: &Value) -> Option<u16> {
    item["release_date"].as_str()?.get(..4)?.parse().ok()
}

/// A song, album, artist or playlist. `None` where Spotify puts `null`, or hides one.
fn row(item: &Value) -> Option<Found> {
    let uri = item["uri"].as_str()?;
    // A song or album has artists, and an audiobook authors.
    let artists: Vec<&str> = item["artists"]
        .as_array()
        .or_else(|| item["authors"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|artist| artist["name"].as_str())
        .collect();
    let by = if artists.is_empty() {
        text(&item["owner"]["display_name"])
    } else {
        clean(&artists.join(", "))
    };
    let kind = match item["type"].as_str()? {
        "track" => "song",
        "show" => "podcast",
        "audiobook" => "book",
        other => other,
    };
    // An episode has a show where a song has an album.
    let album = if item["album"].is_object() {
        &item["album"]
    } else {
        &item["show"]
    };
    Some(Found {
        kind: clean(kind),
        name: text(&item["name"]),
        by,
        uri: uri.to_owned(),
        context: item["album"]["uri"].as_str().map(str::to_owned),
        opens: None,
        // A finished one starts again.
        resume_ms: item["resume_point"]["resume_position_ms"]
            .as_u64()
            .filter(|_| item["resume_point"]["fully_played"].as_bool() != Some(true))
            .unwrap_or_default(),
        at: 0,
        duration_ms: item["duration_ms"].as_u64().unwrap_or_default(),
        year: year(&item["album"]).or_else(|| year(item)),
        album: text(&album["name"]),
        album_uri: text(&album["uri"]),
        artist_uri: text(&item["artists"][0]["uri"]),
        artist_name: text(&item["artists"][0]["name"]),
        image: thumb_url(if item["album"]["images"].is_array() {
            &item["album"]["images"]
        } else {
            &item["images"]
        }),
    })
}

fn search_page(body: &Value, offset: u32) -> Page {
    let groups = [
        "tracks",
        "albums",
        "artists",
        "playlists",
        "shows",
        "episodes",
        "audiobooks",
    ];
    let rows = groups
        .iter()
        .flat_map(|group| body[group]["items"].as_array().into_iter().flatten())
        .filter_map(row)
        .collect();
    let more = groups.iter().any(|group| body[group]["next"].is_string());
    Page {
        rows,
        next: more.then_some(offset + SEARCH_PAGE),
        about: None,
    }
}

/// A page of the library. Songs are under `field`, inside each item.
fn library_page(body: &Value, field: Option<&str>, offset: u32, size: u32) -> Page {
    let rows = body["items"]
        .as_array()
        .into_iter()
        .flatten()
        .zip(offset..)
        .filter_map(|(item, at)| {
            let found = row(field.map_or(item, |field| &item[field]))?;
            Some(Found { at, ..found })
        })
        .collect();
    Page {
        rows,
        next: body["next"].is_string().then_some(offset + size),
        about: None,
    }
}

/// The ID in a URI such as `spotify:album:abc`.
pub(super) fn id(uri: &str) -> String {
    auth::encode(uri.rsplit(':').next().unwrap_or_default())
}

fn queue_page(body: &Value) -> Page {
    let rows = body["queue"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(row)
        .collect();
    Page {
        rows,
        ..Page::default()
    }
}

/// Each device as a row, with its ID where a song has its URI.
fn device_page() -> Result<Page, Error> {
    let rows = player::devices()?
        .into_iter()
        .map(|device| Found {
            kind: "device".to_owned(),
            name: device.name,
            by: if device.active { "playing here" } else { "" }.to_owned(),
            uri: device.id,
            ..Found::default()
        })
        .collect();
    Ok(Page {
        rows,
        ..Page::default()
    })
}

/// Spotify gives followed artists after the last one seen, not from a number, so get them all.
fn followed_artists() -> Result<Page, Error> {
    let mut rows = Vec::new();
    let mut after = String::new();
    // Stops after 500, in case Spotify never says that it is done.
    for _ in 0..10 {
        let url = format!("{API}/me/following?type=artist&limit={LIBRARY_PAGE}{after}");
        let body = send("GET", &url, None)?;
        let artists = &body["artists"];
        rows.extend(
            artists["items"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(row),
        );
        let Some(last) = artists["cursors"]["after"].as_str() else {
            break;
        };
        after = format!("&after={}", auth::encode(last));
    }
    Ok(Page {
        rows,
        ..Page::default()
    })
}

/// What was played last, each song once.
fn recent_page(body: &Value) -> Page {
    let mut page = library_page(body, Some("track"), 0, LIBRARY_PAGE);
    page.next = None;
    let mut seen = std::collections::HashSet::new();
    page.rows.retain(|row| seen.insert(row.uri.clone()));
    page
}

/// Asks about an album or playlist. A list still shows without the answer.
fn about(source: &Source) -> Option<About> {
    let path = match source {
        Source::Album { uri, .. } => format!("albums/{}", id(uri)),
        Source::Playlist { uri, .. } => {
            format!("playlists/{}?fields=description,public", id(uri))
        }
        _ => return None,
    };
    let body = send("GET", &format!("{API}/{path}"), None).ok()?;
    Some(About {
        year: year(&body),
        description: text(&body["description"]),
        public: body["public"].as_bool(),
        image: thumb_url(&body["images"]),
    })
}

/// Where the music of a playlist, album or Liked Songs ends, in Spotify's own order.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct End {
    pub(crate) context: String,
    pub(crate) name: String,
    /// The last song, and the one before it, which is empty without one.
    pub(crate) last: String,
    pub(crate) before_last: String,
}

/// The songs played last, the oldest first. Spotify leaves out what was skipped early.
pub(crate) fn played() -> Result<Vec<Found>, Error> {
    let url = format!("{API}/me/player/recently-played?limit={PLAYED}");
    let body = send("GET", &url, None)?;
    let mut rows = library_page(&body, Some("track"), 0, PLAYED).rows;
    rows.reverse();
    Ok(rows)
}

/// The name of a playlist, album or Liked Songs, and its last two songs. They are left empty where
/// there is no order to end, or it may not be read.
pub(crate) fn end_of(context: &str) -> Result<End, Error> {
    let mut end = End {
        context: context.to_owned(),
        ..End::default()
    };
    match last_two(context, &mut end) {
        Ok(()) | Err(Error::Other(_)) => Ok(end),
        Err(err) => Err(err),
    }
}

fn last_two(context: &str, end: &mut End) -> Result<(), Error> {
    let get = |path: String| send("GET", &format!("{API}/{path}"), None);
    let total = |body: &Value| body["total"].as_u64().unwrap_or_default();
    let (name, songs, count) = if context.ends_with(":collection") {
        let count = total(&get("me/tracks?limit=1".to_owned())?);
        ("Liked Songs".to_owned(), "me/tracks?".to_owned(), count)
    } else if context.starts_with("spotify:album:") {
        let album = get(format!("albums/{}", id(context)))?;
        let songs = format!("albums/{}/tracks?", id(context));
        (text(&album["name"]), songs, total(&album["tracks"]))
    } else if context.contains(":playlist:") {
        let playlist = format!("playlists/{}", id(context));
        let name = text(&get(format!("{playlist}?fields=name"))?["name"]);
        let count = total(&get(format!("{playlist}/items?fields=total&limit=1"))?);
        let songs = format!("{playlist}/items?fields=items(item(uri))&");
        (name, songs, count)
    } else {
        return Ok(());
    };
    let offset = count.saturating_sub(2);
    let body = get(format!("{songs}limit=2&offset={offset}"))?;
    let mut uris = body["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|one| {
            let song = [&one["item"], &one["track"], one];
            song.iter().find_map(|song| song["uri"].as_str())
        })
        .rev();
    uris.next().unwrap_or_default().clone_into(&mut end.last);
    uris.next()
        .unwrap_or_default()
        .clone_into(&mut end.before_last);
    end.name = name;
    Ok(())
}

/// The most songs asked for that played before.
const PLAYED: u32 = 10;
/// The pages of a playlist or album that are looked through for a song.
const PAGES_LOOKED_THROUGH: u32 = 4;

/// Whether the music of `context` holds the song `uri`. `None` when that can't be told with a few
/// requests.
pub(crate) fn holds(context: &str, uri: &str) -> Result<Option<bool>, Error> {
    if context.ends_with(":collection") {
        // Liked Songs, which have no episodes.
        let liked = uri.starts_with("spotify:track:") && is_saved(uri)?;
        return Ok(Some(liked));
    }
    let path = if context.starts_with("spotify:album:") {
        format!("albums/{}/tracks?", id(context))
    } else if context.contains(":playlist:") {
        format!(
            "playlists/{}/items?fields=next,items(item(uri))&",
            id(context)
        )
    } else {
        // Nothing, or one in which a song can't be chosen, such as an artist.
        return Ok(Some(false));
    };
    for page in 0..PAGES_LOOKED_THROUGH {
        let offset = page * LIBRARY_PAGE;
        let url = format!("{API}/{path}limit={LIBRARY_PAGE}&offset={offset}");
        let body = match send("GET", &url, None) {
            Ok(body) => body,
            // Such as a playlist that only its owner may read.
            Err(Error::Other(_)) => return Ok(None),
            Err(err) => return Err(err),
        };
        let mut items = body["items"].as_array().into_iter().flatten();
        // A playlist has each song under `item`, and an album has it as it is.
        if items.any(|one| one["item"]["uri"] == uri || one["uri"] == uri) {
            return Ok(Some(true));
        }
        if !body["next"].is_string() {
            return Ok(Some(false));
        }
    }
    Ok(None)
}

/// The rows of `source` from `offset` on.
pub(crate) fn list(source: &Source, offset: u32) -> Result<Page, Error> {
    let get = |path: String| send("GET", &format!("{API}/{path}"), None);
    match source {
        Source::Search { query, tab } => {
            let body = get(format!(
                "search?type={}&limit={SEARCH_PAGE}&offset={offset}&q={}",
                tab.types(),
                auth::encode(query)
            ))?;
            Ok(search_page(&body, offset))
        }
        Source::Library => {
            let body = get(format!("me/playlists?limit={LIBRARY_PAGE}&offset={offset}"))?;
            let mut page = library_page(&body, None, offset, LIBRARY_PAGE);
            if offset == 0 {
                page.rows.splice(0..0, library_parts());
            }
            Ok(page)
        }
        Source::Devices => device_page(),
        Source::Queue => Ok(queue_page(&get("me/player/queue".to_owned())?)),
        Source::SavedAlbums => {
            let body = get(format!("me/albums?limit={LIBRARY_PAGE}&offset={offset}"))?;
            Ok(library_page(&body, Some("album"), offset, LIBRARY_PAGE))
        }
        Source::FollowedArtists => followed_artists(),
        Source::Recent => Ok(recent_page(&get(format!(
            "me/player/recently-played?limit={LIBRARY_PAGE}"
        ))?)),
        Source::TopSongs => {
            let body = get(format!(
                "me/top/tracks?limit={LIBRARY_PAGE}&offset={offset}"
            ))?;
            Ok(library_page(&body, None, offset, LIBRARY_PAGE))
        }
        Source::TopArtists => {
            let body = get(format!(
                "me/top/artists?limit={LIBRARY_PAGE}&offset={offset}"
            ))?;
            Ok(library_page(&body, None, offset, LIBRARY_PAGE))
        }
        Source::Episodes => {
            let body = get(format!("me/episodes?limit={LIBRARY_PAGE}&offset={offset}"))?;
            Ok(library_page(&body, Some("episode"), offset, LIBRARY_PAGE))
        }
        Source::Podcasts => {
            let body = get(format!("me/shows?limit={LIBRARY_PAGE}&offset={offset}"))?;
            Ok(library_page(&body, Some("show"), offset, LIBRARY_PAGE))
        }
        Source::Podcast { uri, name } => {
            let path = format!("shows/{}/episodes", id(uri));
            let body = get(format!("{path}?limit={LIBRARY_PAGE}&offset={offset}"))?;
            let mut page = library_page(&body, None, offset, LIBRARY_PAGE);
            // Spotify leaves the show out of its own episodes.
            for row in &mut page.rows {
                row.album.clone_from(name);
                row.album_uri.clone_from(uri);
            }
            Ok(page)
        }
        Source::Audiobooks => {
            let body = get(format!(
                "me/audiobooks?limit={LIBRARY_PAGE}&offset={offset}"
            ))?;
            Ok(library_page(&body, None, offset, LIBRARY_PAGE))
        }
        Source::Audiobook { uri, .. } => {
            let path = format!("audiobooks/{}/chapters", id(uri));
            let body = get(format!("{path}?limit={LIBRARY_PAGE}&offset={offset}"))?;
            let mut page = library_page(&body, None, offset, LIBRARY_PAGE);
            for row in &mut page.rows {
                row.context = Some(uri.clone());
            }
            Ok(page)
        }
        Source::AddTo { .. } => {
            let body = get(format!("me/playlists?limit={LIBRARY_PAGE}&offset={offset}"))?;
            Ok(library_page(&body, None, offset, LIBRARY_PAGE))
        }
        Source::Liked => {
            let body = get(format!("me/tracks?limit={LIBRARY_PAGE}&offset={offset}"))?;
            Ok(library_page(&body, Some("track"), offset, LIBRARY_PAGE))
        }
        Source::Playlist { uri, .. } => {
            let path = format!("playlists/{}/items", id(uri));
            let body = get(format!("{path}?limit={LIBRARY_PAGE}&offset={offset}"))?;
            let mut page = library_page(&body, Some("item"), offset, LIBRARY_PAGE);
            // A song plays within the playlist, not within its album.
            for row in &mut page.rows {
                row.context = Some(uri.clone());
            }
            page.about = (offset == 0).then(|| about(source)).flatten();
            Ok(page)
        }
        Source::Album { uri, name } => {
            let path = format!("albums/{}/tracks", id(uri));
            let body = get(format!("{path}?limit={LIBRARY_PAGE}&offset={offset}"))?;
            let mut page = library_page(&body, None, offset, LIBRARY_PAGE);
            // Spotify leaves the album out of its own songs.
            for row in &mut page.rows {
                row.context = Some(uri.clone());
                row.album.clone_from(name);
                row.album_uri.clone_from(uri);
            }
            page.about = (offset == 0).then(|| about(source)).flatten();
            Ok(page)
        }
        Source::Artist { uri, .. } => {
            let path = format!("artists/{}/albums", id(uri));
            let query = format!("include_groups=album,single&limit={ARTIST_PAGE}&offset={offset}");
            let body = get(format!("{path}?{query}"))?;
            let mut page = library_page(&body, None, offset, ARTIST_PAGE);
            // The artist leads, to play or follow them from here.
            if let Source::Artist { uri, name } = source {
                if offset == 0 {
                    let artist = Found {
                        kind: "artist".to_owned(),
                        name: name.clone(),
                        uri: uri.clone(),
                        ..Found::default()
                    };
                    page.rows.insert(0, artist);
                }
            }
            Ok(page)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use serde_json::json;

    #[test]
    fn each_row_has_the_smallest_picture_of_spotifys_own() {
        let images = json!([
            { "url": "https://i.scdn.co/image/large", "width": 640 },
            { "url": "https://i.scdn.co/image/small", "width": 64 },
            { "url": "https://example.com/64/a", "width": 10 },
        ]);
        let unsized_ones = json!([
            { "url": "https://i.scdn.co/image/large" },
            { "url": "https://i.scdn.co/image/small" },
        ]);
        for item in [
            json!({ "uri": "u", "type": "track", "album": { "images": images } }),
            json!({ "uri": "u", "type": "album", "images": images }),
            json!({ "uri": "u", "type": "show", "images": unsized_ones }),
        ] {
            let found = row(&item);
            assert_eq!(
                found.map(|found| found.image).as_deref(),
                Some("https://i.scdn.co/image/small")
            );
        }
        let none = row(&json!({ "uri": "u", "type": "device" }));
        assert_eq!(none.map(|found| found.image).as_deref(), Some(""));
    }

    #[test]
    fn an_album_tells_its_year_and_names_its_songs() {
        testing::login();
        testing::reply(
            200,
            r#"{"items":[{"type":"track","uri":"spotify:track:1","duration_ms":5,
                "artists":[{"name":"A","uri":"spotify:artist:2"}]}]}"#,
        );
        testing::reply(200, r#"{"release_date":"1997-05-21"}"#);
        let source = Source::Album {
            uri: "spotify:album:3".to_owned(),
            name: "N".to_owned(),
        };
        let page = list(&source, 0).unwrap_or_default();
        assert_eq!(page.about.and_then(|about| about.year), Some(1997));
        let row = &page.rows[0];
        assert_eq!((row.album.as_str(), row.duration_ms), ("N", 5));
        assert_eq!(row.artist_uri, "spotify:artist:2");
        assert_eq!(row.artist_name, "A");
    }

    #[test]
    fn shows_a_song_played_twice_once() {
        let song = json!({ "track": { "type": "track", "uri": "spotify:track:1" } });
        let page = recent_page(&json!({ "next": "url", "items": [song, song] }));
        assert_eq!((page.rows.len(), page.next), (1, None));
    }

    #[test]
    fn names_cannot_carry_escape_sequences() {
        let found = row(&json!({ "type": "playlist", "name": "P\u{1b}[2J",
            "uri": "spotify:playlist:1", "owner": { "display_name": "O\u{7}" } }));
        let found = found.unwrap_or_default();
        assert_eq!((found.name.as_str(), found.by.as_str()), ("P[2J", "O"));
    }

    #[test]
    fn reads_songs_from_a_playlist_page() {
        let song = json!({ "type": "track", "name": "S", "uri": "spotify:track:1" });
        let body = json!({ "next": null, "items": [{ "item": song }, { "item": null }] });
        let page = library_page(&body, Some("item"), 50, LIBRARY_PAGE);
        assert_eq!((page.rows.len(), page.next), (1, None));
        assert_eq!(id("spotify:playlist:abc"), "abc");
    }

    #[test]
    fn reads_search_results_and_knows_if_there_are_more() {
        let body = json!({
            "tracks": { "next": "url", "items": [{ "type": "track", "name": "S",
                "uri": "spotify:track:1", "artists": [{ "name": "A" }],
                "album": { "uri": "spotify:album:2" } }] },
            "playlists": { "items": [null, { "type": "playlist", "name": "P",
                "uri": "spotify:playlist:3", "owner": { "display_name": "O" } }] },
        });
        let page = search_page(&body, 0);
        assert_eq!(page.next, Some(10));
        assert_eq!(page.rows.len(), 2);
        assert_eq!(
            (page.rows[0].kind.as_str(), page.rows[0].context.as_deref()),
            ("song", Some("spotify:album:2"))
        );
        assert_eq!(
            (page.rows[1].kind.as_str(), page.rows[1].by.as_str()),
            ("playlist", "O")
        );
    }

    fn asked(at: usize) -> String {
        testing::requests()[at].url.replace(API, "")
    }

    #[test]
    fn each_list_asks_its_own_address() {
        testing::login();
        let uri = || "spotify:x:i".to_owned();
        let lists = [
            (Source::SavedAlbums, "/me/albums?limit=50&offset=5"),
            (Source::TopSongs, "/me/top/tracks?limit=50&offset=5"),
            (Source::TopArtists, "/me/top/artists?limit=50&offset=5"),
            (Source::Episodes, "/me/episodes?limit=50&offset=5"),
            (Source::Podcasts, "/me/shows?limit=50&offset=5"),
            (Source::Audiobooks, "/me/audiobooks?limit=50&offset=5"),
            (
                Source::AddTo { uri: uri() },
                "/me/playlists?limit=50&offset=5",
            ),
            (Source::Liked, "/me/tracks?limit=50&offset=5"),
            (Source::Library, "/me/playlists?limit=50&offset=5"),
            (Source::Queue, "/me/player/queue"),
            (Source::Recent, "/me/player/recently-played?limit=50"),
            (
                Source::Search {
                    query: "a b".to_owned(),
                    tab: Tab::Songs,
                },
                "/search?type=track&limit=10&offset=5&q=a%20b",
            ),
        ];
        for (at, (source, url)) in lists.into_iter().enumerate() {
            testing::reply(200, "{}");
            assert!(list(&source, 5).is_ok());
            assert_eq!(asked(at), url);
        }
        assert!(list(&Source::Liked, 0).is_err());
    }

    #[test]
    fn each_tab_asks_for_one_type() {
        for (tab, types) in [
            (Tab::Albums, "album"),
            (Tab::Artists, "artist"),
            (Tab::Playlists, "playlist"),
            (Tab::Podcasts, "show"),
            (Tab::Episodes, "episode"),
            (Tab::Audiobooks, "audiobook"),
        ] {
            assert_eq!(tab.types(), types);
        }
        assert_eq!(Tab::All.types().split(',').count(), 7);
    }

    #[test]
    fn the_first_pages_bring_what_spotify_leaves_out() {
        testing::login();
        let episode = r#"{"items":[{"type":"episode","uri":"spotify:episode:1"}]}"#;
        testing::reply(200, episode);
        let source = Source::Podcast {
            uri: "spotify:show:s".to_owned(),
            name: "Show".to_owned(),
        };
        let page = list(&source, 0).unwrap_or_default();
        assert_eq!(page.rows[0].album, "Show");

        testing::reply(
            200,
            r#"{"items":[{"type":"chapter","uri":"spotify:chapter:1"}]}"#,
        );
        let source = Source::Audiobook {
            uri: "spotify:audiobook:b".to_owned(),
            name: "Book".to_owned(),
        };
        let page = list(&source, 0).unwrap_or_default();
        assert_eq!(page.rows[0].context.as_deref(), Some("spotify:audiobook:b"));

        testing::reply(
            200,
            r#"{"items":[{"item":{"type":"track","uri":"spotify:track:1"}}]}"#,
        );
        testing::reply(200, r#"{"description":"D","public":true}"#);
        let source = Source::Playlist {
            uri: "spotify:playlist:p".to_owned(),
            name: "P".to_owned(),
        };
        let page = list(&source, 0).unwrap_or_default();
        let told = page.about.unwrap_or_default();
        assert_eq!((told.description.as_str(), told.public), ("D", Some(true)));
        assert_eq!(page.rows[0].context.as_deref(), Some("spotify:playlist:p"));

        testing::reply(200, r#"{"items":[]}"#);
        let source = Source::Artist {
            uri: "spotify:artist:a".to_owned(),
            name: "Who".to_owned(),
        };
        let page = list(&source, 0).unwrap_or_default();
        assert_eq!(page.rows[0].name, "Who");
        assert_eq!(about(&source), None);
    }

    #[test]
    fn follows_the_cursor_to_every_followed_artist() {
        testing::login();
        let artist = r#"{"type":"artist","uri":"spotify:artist:a"}"#;
        testing::reply(
            200,
            &format!(r#"{{"artists":{{"items":[{artist}],"cursors":{{"after":"a"}}}}}}"#),
        );
        testing::reply(200, &format!(r#"{{"artists":{{"items":[{artist}]}}}}"#));
        let page = list(&Source::FollowedArtists, 0).unwrap_or_default();
        assert_eq!(page.rows.len(), 2);
        assert!(asked(1).ends_with("&after=a"));
    }

    #[test]
    fn devices_are_rows_with_their_ids() {
        testing::login();
        testing::reply(
            200,
            r#"{"devices":[{"id":"d","name":"Desk","is_active":true}]}"#,
        );
        let page = list(&Source::Devices, 0).unwrap_or_default();
        let row = &page.rows[0];
        assert_eq!((row.uri.as_str(), row.by.as_str()), ("d", "playing here"));
    }
}
