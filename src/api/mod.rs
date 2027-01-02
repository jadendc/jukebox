//! Spotify's Web API. This file sends the requests; the others say which.
//! <https://developer.spotify.com/documentation/web-api>

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

mod catalog;
mod edit;
mod limits;
mod player;
mod releases;
mod top;

pub(crate) use catalog::year;
pub(crate) use catalog::{
    after_queue, continued, every, holds, list, looked_up, window, About, Found, Page, Source, Tab,
    Window,
};
pub(crate) use edit::{
    add, check_cover, create, is_saved, remove, rename, reorder, save_details, saved, toggle_saved,
    Details,
};
pub(crate) use limits::summary as limits;
pub(crate) use player::{
    control, cover_url, device_named, liked_context, next_device, play, play_liked, play_songs,
    playback, start, thumb_url, transfer, Playback, Quality,
};

use crate::auth;
use serde_json::Value;
use std::{
    fmt,
    sync::{Arc, OnceLock},
    time::Duration,
};

const API: &str = "https://api.spotify.com/v1";

/// Text from another service, without the control characters that a terminal would obey.
pub(crate) fn clean(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

/// The text of a value of another service's answer, without control characters. Empty if none.
pub(crate) fn text(value: &serde_json::Value) -> String {
    clean(value.as_str().unwrap_or_default())
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Error {
    /// Too many requests. Wait this many seconds.
    Wait(u64),
    /// Nothing to play on.
    NoDevice,
    Other(String),
}

impl From<String> for Error {
    fn from(message: String) -> Self {
        Self::Other(message)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Wait(seconds) => write!(out, "Spotify asks to wait {seconds}s."),
            Self::NoDevice => out.write_str("No device. Press o to open the web player."),
            Self::Other(message) => out.write_str(message),
        }
    }
}

/// One for the whole process, so that later requests use the connection that is open already.
pub(crate) fn agent() -> Result<ureq::Agent, String> {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    if let Some(agent) = AGENT.get() {
        return Ok(agent.clone());
    }
    let tls = native_tls::TlsConnector::new().map_err(|err| err.to_string())?;
    let builder = ureq::AgentBuilder::new()
        .tls_connector(Arc::new(tls))
        // Or all but one of the connections of covers got at once would be closed after each.
        .max_idle_connections_per_host(crate::thumbs::AT_ONCE)
        .timeout(Duration::from_secs(10));
    // Tests answer in place of the network.
    #[cfg(test)]
    let builder = builder.middleware(crate::testing::http);
    Ok(AGENT.get_or_init(|| builder.build()).clone())
}

/// What goes with a request.
#[derive(Clone, Copy)]
enum Body<'a> {
    Json(&'a Value),
    /// A JPEG in base64, which is how Spotify takes a cover.
    Jpeg(&'a str),
}

// Boxing ureq's error would only add an allocation.
#[allow(clippy::result_large_err)]
fn request(
    agent: &ureq::Agent,
    (method, url, body): (&str, &str, Option<Body<'_>>),
    token: &str,
) -> Result<ureq::Response, ureq::Error> {
    let request = agent
        .request(method, url)
        .set("Authorization", &format!("Bearer {token}"));
    #[cfg(test)]
    match body {
        Some(Body::Json(json)) => crate::testing::sending(json),
        Some(Body::Jpeg(base64)) => crate::testing::sending(&Value::from(base64)),
        None => {}
    }
    match body {
        Some(Body::Json(json)) => request.send_json(json),
        Some(Body::Jpeg(base64)) => request
            .set("Content-Type", "image/jpeg")
            .send_string(base64),
        // Spotify refuses a `PUT` or `POST` that doesn't say how long it is.
        None if method != "GET" => request.set("Content-Length", "0").call(),
        None => request.call(),
    }
}

/// Sends a request. The answer is `Null` when there's nothing in it, as with HTTP 204.
fn send(method: &str, url: &str, body: Option<&Value>) -> Result<Value, Error> {
    exchange(method, url, body.map(Body::Json))
}

/// Reads what the Web API has at `path`.
pub(crate) fn get(path: &str) -> Result<Value, Error> {
    send("GET", &format!("{API}/{path}"), None)
}

/// Uploads a picture.
fn send_jpeg(url: &str, base64: &str) -> Result<(), Error> {
    exchange("PUT", url, Some(Body::Jpeg(base64))).map(drop)
}

fn exchange(method: &str, url: &str, body: Option<Body<'_>>) -> Result<Value, Error> {
    // Here, because some callers drop the wait, and would ask again at once.
    if let Some(seconds) = limits::held(method, url) {
        return Err(Error::Wait(seconds));
    }
    let token = auth::access_token(None)?;
    let agent = agent()?;
    let what = (method, url, body);
    let mut response = request(&agent, what, &token);
    // The token was taken back early. A new one may do.
    if matches!(response, Err(ureq::Error::Status(401, _))) {
        response = request(&agent, what, &auth::access_token(Some(&token))?);
    }
    match response {
        Ok(response) => {
            let text = response
                .into_string()
                .map_err(|err| Error::Other(err.to_string()))?;
            Ok(serde_json::from_str(&text).unwrap_or(Value::Null))
        }
        Err(ureq::Error::Status(status, response)) => {
            let wait = response
                .header("Retry-After")
                .and_then(|text| text.parse().ok());
            let body = response.into_json().unwrap_or(Value::Null);
            let error = error(status, wait, &body);
            if let Error::Wait(seconds) = error {
                limits::record(method, url, seconds);
            }
            Err(error)
        }
        Err(err) => Err(Error::Other(err.to_string())),
    }
}

fn error(status: u16, retry_after: Option<u64>, body: &Value) -> Error {
    let reason = body["error"]["reason"]
        .as_str()
        .or_else(|| body["reason"].as_str());
    let message = body["error"]["message"].as_str().unwrap_or_default();
    match status {
        // Logged in before the block asked for this.
        403 if message.contains("scope") => {
            Error::Other("Log in again: rexkit-jukebox login CLIENT_ID".to_owned())
        }
        429 => Error::Wait(retry_after.unwrap_or(30)),
        404 if reason == Some("NO_ACTIVE_DEVICE") => Error::NoDevice,
        _ => Error::Other(
            body["error"]["message"]
                .as_str()
                .map_or_else(|| format!("Spotify: HTTP {status}"), clean),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use serde_json::json;

    #[test]
    fn drops_control_characters() {
        assert_eq!(clean("a\u{1b}]52;c;eA==\u{7}b\r\n\u{9b}é"), "a]52;c;eA==bé");
    }

    #[test]
    fn asks_again_with_a_new_token_after_a_401() {
        testing::login();
        testing::reply(401, "");
        testing::reply(200, r#"{"access_token":"new"}"#);
        testing::reply(200, "[true]");
        assert_eq!(is_saved("spotify:track:1"), Ok(true));
        let sent = testing::requests();
        assert_eq!(sent.len(), 3);
        assert_eq!(sent[0].authorization.as_deref(), Some("Bearer token"));
        assert_eq!(sent[2].authorization.as_deref(), Some("Bearer new"));
    }

    #[test]
    fn a_body_is_sent_and_a_wait_is_heeded() {
        testing::login();
        testing::reply_with(429, &["Retry-After: 7"], "");
        assert_eq!(
            add("spotify:playlist:p", "spotify:track:1"),
            Err(Error::Wait(7))
        );
        assert_eq!(testing::requests()[0].method, "POST");
        assert_eq!(
            testing::body(0),
            Some(json!({ "uris": ["spotify:track:1"] }))
        );
        testing::reply_nothing();
        assert!(matches!(create("new"), Err(Error::Other(_))));
    }

    #[test]
    fn understands_errors() {
        let none = json!({ "error": { "reason": "NO_ACTIVE_DEVICE", "message": "No device" } });
        assert_eq!(error(404, None, &none), Error::NoDevice);
        assert_eq!(error(429, Some(7), &Value::Null), Error::Wait(7));
        assert_eq!(
            error(500, None, &Value::Null),
            Error::Other("Spotify: HTTP 500".to_owned())
        );
    }
}
