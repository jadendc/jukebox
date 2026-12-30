//! Changes to the library and to playlists.

use super::{catalog::id, send, Error, API};
use crate::auth;
use serde_json::{json, Value};

/// Whether a song or album is in the library.
pub(crate) fn is_saved(uri: &str) -> Result<bool, Error> {
    let url = format!("{API}/me/library/contains?uris={}", auth::encode(uri));
    Ok(send("GET", &url, None)?[0].as_bool().unwrap_or_default())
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

/// Makes an empty, private playlist.
pub(crate) fn create(name: &str) -> Result<(), Error> {
    let body = json!({ "name": name, "public": false });
    send("POST", &format!("{API}/me/playlists"), Some(&body)).map(drop)
}

pub(crate) fn rename(playlist: &str, name: &str) -> Result<(), Error> {
    let url = format!("{API}/playlists/{}", id(playlist));
    send("PUT", &url, Some(&json!({ "name": name }))).map(drop)
}

pub(crate) fn add(playlist: &str, uri: &str) -> Result<(), Error> {
    send("POST", &items(playlist), Some(&json!({ "uris": [uri] }))).map(drop)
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
