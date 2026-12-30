//! Spotify's Web API. This file sends the requests; the others say which.
//! <https://developer.spotify.com/documentation/web-api>

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

mod catalog;
mod edit;
mod player;

pub(crate) use catalog::{list, Found, Page, Source};
pub(crate) use edit::{add, create, is_saved, remove, rename, reorder, toggle_saved};
pub(crate) use player::{
    control, device_named, next_device, play, play_songs, playback, start, transfer, Playback,
};

use crate::auth;
use serde_json::Value;
use std::{fmt, sync::Arc, time::Duration};

const API: &str = "https://api.spotify.com/v1";

/// Text from another service, without the control characters that a terminal would obey.
pub(crate) fn clean(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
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

pub(crate) fn agent() -> Result<ureq::Agent, String> {
    let tls = native_tls::TlsConnector::new().map_err(|err| err.to_string())?;
    Ok(ureq::AgentBuilder::new()
        .tls_connector(Arc::new(tls))
        .timeout(Duration::from_secs(10))
        .build())
}

// Boxing ureq's error would only add an allocation.
#[allow(clippy::result_large_err)]
fn request(
    agent: &ureq::Agent,
    (method, url, body): (&str, &str, Option<&Value>),
    token: &str,
) -> Result<ureq::Response, ureq::Error> {
    let request = agent
        .request(method, url)
        .set("Authorization", &format!("Bearer {token}"));
    match body {
        Some(body) => request.send_json(body),
        // Spotify refuses a `PUT` or `POST` that doesn't say how long it is.
        None if method != "GET" => request.set("Content-Length", "0").call(),
        None => request.call(),
    }
}

/// Sends a request. The answer is `Null` when there's nothing in it, as with HTTP 204.
fn send(method: &str, url: &str, body: Option<&Value>) -> Result<Value, Error> {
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
            Err(error(status, wait, &body))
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
    use serde_json::json;

    #[test]
    fn drops_control_characters() {
        assert_eq!(clean("a\u{1b}]52;c;eA==\u{7}b\r\n\u{9b}é"), "a]52;c;eA==bé");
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
