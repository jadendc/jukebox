//! Changes to the library and to playlists.

use super::{catalog::id, send, send_jpeg, Error, API};
use crate::auth;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::{
    fs::{self, File},
    io::Read,
    path::Path,
};

/// Spotify takes at most 256 KB of base64, which holds this many bytes of JPEG.
const COVER_BYTES: usize = 256 * 1024 / 4 * 3;
/// What the edit form of a playlist saves. Only what changed is set, so nothing else is overwritten.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Details {
    pub(crate) name: Option<String>,
    pub(crate) description: Option<String>,
    pub(crate) public: Option<bool>,
    /// The path of a new cover.
    pub(crate) cover: Option<String>,
}

/// Whether the file can be a cover. Only its start is read, so the pane can ask.
pub(crate) fn check_cover(path: &Path) -> Result<(), String> {
    let file = File::open(path).map_err(|err| format!("Can't open the cover: {err}"))?;
    let size = file
        .metadata()
        .ok()
        .filter(std::fs::Metadata::is_file)
        .ok_or("The cover must be a file.")?
        .len();
    let mut start = [0; 3];
    if (&file).read_exact(&mut start).is_err() || start != [0xff, 0xd8, 0xff] {
        return Err("The cover must be a JPEG picture.".to_owned());
    }
    // Refused rather than shrunk: that would put a picture encoder in the program.
    if size > COVER_BYTES as u64 {
        return Err("The cover is over 192 KB. Use a smaller picture.".to_owned());
    }
    Ok(())
}

/// The cover as Spotify takes it.
fn cover_data(path: &Path) -> Result<String, String> {
    check_cover(path)?;
    let jpeg = fs::read(path).map_err(|err| format!("Can't read the cover: {err}"))?;
    Ok(STANDARD.encode(jpeg))
}

pub(crate) fn save_details(playlist: &str, details: &Details) -> Result<(), Error> {
    // Read first, so that a bad picture leaves nothing half saved.
    let cover = details
        .cover
        .as_deref()
        .map(|path| cover_data(Path::new(path)))
        .transpose()?;
    let url = format!("{API}/playlists/{}", id(playlist));
    let mut body = Map::new();
    if let Some(name) = &details.name {
        body.insert("name".to_owned(), json!(name));
    }
    if let Some(description) = &details.description {
        body.insert("description".to_owned(), json!(description));
    }
    if let Some(public) = details.public {
        body.insert("public".to_owned(), json!(public));
    }
    let changed = !body.is_empty();
    if changed {
        send("PUT", &url, Some(&Value::Object(body)))?;
    }
    let Some(cover) = cover else {
        return Ok(());
    };
    send_jpeg(&format!("{url}/images"), &cover).map_err(|err| match err {
        Error::Other(message) if changed => {
            Error::Other(format!("Saved all but the cover: {message}"))
        }
        err => err,
    })
}

/// Whether a song or album is in the library.
pub(crate) fn is_saved(uri: &str) -> Result<bool, Error> {
    let url = format!("{API}/me/library/contains?uris={}", auth::encode(uri));
    Ok(send("GET", &url, None)?[0].as_bool().unwrap_or_default())
}

/// Whether each of up to 40 songs is in the library, in their order. One request.
pub(crate) fn saved(uris: &[&str]) -> Result<Vec<bool>, Error> {
    let uris: Vec<String> = uris.iter().map(|uri| auth::encode(uri)).collect();
    let url = format!("{API}/me/library/contains?uris={}", uris.join(","));
    let body = send("GET", &url, None)?;
    let each = body.as_array().into_iter().flatten();
    Ok(each.map(|one| one.as_bool().unwrap_or_default()).collect())
}

/// Saves to the library, or removes what is there. `true` if it saved.
pub(crate) fn toggle_saved(uri: &str) -> Result<bool, Error> {
    let save = !is_saved(uri)?;
    let method = if save { "PUT" } else { "DELETE" };
    send(
        method,
        &format!("{API}/me/library?uris={}", auth::encode(uri)),
        None,
    )?;
    Ok(save)
}

fn items(playlist: &str) -> String {
    format!("{API}/playlists/{}/items", id(playlist))
}

/// Makes an empty, private playlist, and returns its URI, or nothing if Spotify doesn't say.
pub(crate) fn create(name: &str) -> Result<String, Error> {
    let body = json!({ "name": name, "public": false });
    let made = send("POST", &format!("{API}/me/playlists"), Some(&body))?;
    Ok(super::text(&made["uri"]))
}

pub(crate) fn rename(playlist: &str, name: &str) -> Result<(), Error> {
    let url = format!("{API}/playlists/{}", id(playlist));
    send("PUT", &url, Some(&json!({ "name": name }))).map(drop)
}

pub(crate) fn add(playlist: &str, uri: &str) -> Result<(), Error> {
    // Several are given with commas between.
    let uris: Vec<&str> = uri.split(',').collect();
    send("POST", &items(playlist), Some(&json!({ "uris": uris }))).map(drop)
}

/// Takes a song out of a playlist, every time that it is in it.
pub(crate) fn remove(playlist: &str, uri: &str) -> Result<(), Error> {
    let body: Value = json!({ "items": [{ "uri": uri }] });
    send("DELETE", &items(playlist), Some(&body)).map(drop)
}

/// Moves the song at `from` to just before the one at `before`.
pub(crate) fn reorder(playlist: &str, from: u32, before: u32) -> Result<(), Error> {
    let body = json!({ "range_start": from, "insert_before": before });
    send("PUT", &items(playlist), Some(&body)).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use std::path::PathBuf;

    const PLAYLIST: &str = "spotify:playlist:p";

    fn file(name: &str, bytes: &[u8]) -> PathBuf {
        let path = testing::dir().join(name);
        assert!(fs::create_dir_all(testing::dir()).is_ok());
        assert!(fs::write(&path, bytes).is_ok());
        path
    }

    fn with_cover(path: &Path) -> Details {
        Details {
            cover: Some(path.display().to_string()),
            ..Details::default()
        }
    }

    #[test]
    fn sends_only_what_changed() {
        testing::login();
        testing::reply(200, "");
        let details = Details {
            description: Some("D".to_owned()),
            public: Some(true),
            ..Details::default()
        };
        assert_eq!(save_details(PLAYLIST, &details), Ok(()));
        let sent = testing::requests();
        assert_eq!((sent.len(), sent[0].method.as_str()), (1, "PUT"));
        assert!(sent[0].url.ends_with("/playlists/p"));
        assert_eq!(
            testing::body(0),
            Some(json!({ "description": "D", "public": true }))
        );
        assert_eq!(save_details(PLAYLIST, &Details::default()), Ok(()));
        assert_eq!(testing::requests().len(), 1);
    }

    #[test]
    fn uploads_a_small_cover_as_it_is() {
        testing::login();
        testing::reply(202, "");
        let path = file("small.jpg", &[0xff, 0xd8, 0xff, 1]);
        assert_eq!(save_details(PLAYLIST, &with_cover(&path)), Ok(()));
        assert!(testing::requests()[0].url.ends_with("/playlists/p/images"));
        assert_eq!(testing::body(0), Some(json!("/9j/AQ==")));
    }

    #[test]
    fn refuses_what_cannot_be_a_cover() {
        let says = |path: &Path| cover_data(path).err().unwrap_or_default();
        assert!(says(&testing::dir().join("none.jpg")).starts_with("Can't"));
        assert!(says(&file("a.png", b"\x89PNG")).contains("JPEG"));
        assert!(says(&file("empty.jpg", b"")).contains("JPEG"));
        let mut large = vec![0xff, 0xd8, 0xff];
        large.resize(COVER_BYTES + 1, 0);
        let huge = file("large.jpg", &large);
        assert!(says(&huge).contains("192 KB"));
        assert!(save_details(PLAYLIST, &with_cover(&huge)).is_err());
        assert!(testing::requests().is_empty());
    }

    #[test]
    fn says_what_was_saved_when_the_cover_fails() {
        testing::login();
        let path = file("small.jpg", &[0xff, 0xd8, 0xff]);
        let details = Details {
            name: Some("N".to_owned()),
            ..with_cover(&path)
        };
        testing::reply(200, "");
        testing::reply(500, "");
        let failed = Error::Other("Saved all but the cover: Spotify: HTTP 500".to_owned());
        assert_eq!(save_details(PLAYLIST, &details), Err(failed));
        testing::reply_with(429, &["Retry-After: 3"], "");
        assert_eq!(
            save_details(PLAYLIST, &with_cover(&path)),
            Err(Error::Wait(3))
        );
    }

    #[test]
    fn changes_the_library_and_playlists() {
        testing::login();
        testing::reply(200, "[false]");
        testing::reply(200, "");
        assert_eq!(toggle_saved("spotify:track:1"), Ok(true));
        for _ in 0..3 {
            testing::reply(200, "");
        }
        assert_eq!(rename(PLAYLIST, "N"), Ok(()));
        assert_eq!(remove(PLAYLIST, "spotify:track:1"), Ok(()));
        assert_eq!(reorder(PLAYLIST, 1, 3), Ok(()));
        assert_eq!(testing::requests().len(), 5);
    }
}
