//! Logging in with Spotify's Authorization Code flow with PKCE, which needs no client secret.
//! <https://developer.spotify.com/documentation/web-api/tutorials/code-pkce-flow>

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::store::{self, now_ms};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

/// Must be listed, exactly so, under "Redirect URIs" of the Spotify app.
const REDIRECT: &str = "http://127.0.0.1:8888/callback";
const SCOPES: &str = "user-read-playback-state user-modify-playback-state \
    user-library-read user-library-modify playlist-read-private playlist-read-collaborative \
    playlist-modify-private playlist-modify-public user-follow-read user-follow-modify \
    user-read-recently-played user-top-read user-read-playback-position";
const TOKEN_URL: &str = "https://accounts.spotify.com/api/token";
const LOGIN_TIMEOUT: Duration = Duration::from_secs(300);
/// Refresh this long before the access token ends.
const MARGIN_MS: u64 = 60_000;

#[derive(Serialize, Deserialize)]
struct Tokens {
    client_id: String,
    access_token: String,
    refresh_token: String,
    expires_at_ms: u64,
}

pub(crate) fn logged_in() -> bool {
    store::path("tokens.json").is_file()
}

pub(crate) fn logout() {
    let _ = fs::remove_file(store::path("tokens.json"));
}

/// Opens a page in the default browser, without a shell that would read the `&` in it.
pub(crate) fn open_url(url: &str) -> io::Result<()> {
    let mut command = if cfg!(windows) {
        let mut command = Command::new("rundll32");
        command.arg("url.dll,FileProtocolHandler");
        command
    } else if cfg!(target_os = "macos") {
        Command::new("open")
    } else {
        Command::new("xdg-open")
    };
    command
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
}

/// Encodes a value for a URL's query.
pub(crate) fn encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

fn random<const N: usize>() -> io::Result<String> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|err| io::Error::other(err.to_string()))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

/// The code in a request such as `GET /callback?code=abc&state=xyz HTTP/1.1`. `None` for other
/// requests, and for a callback that this login didn't start.
fn callback(line: &str, state: &str) -> Option<Result<String, String>> {
    let query = line.split_whitespace().nth(1)?.strip_prefix("/callback?")?;
    let value = |name: &str| {
        query
            .split('&')
            .find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='))
    };
    if value("state") != Some(state) {
        return None;
    }
    value("code").map_or_else(
        || Some(Err(value("error").unwrap_or("no code").to_owned())),
        |code| Some(Ok(code.to_owned())),
    )
}

fn answer(mut stream: &TcpStream, text: &str) {
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{text}",
        text.len()
    );
}

fn wait_for_code(listener: &TcpListener, state: &str) -> io::Result<String> {
    listener.set_nonblocking(true)?;
    let deadline = Instant::now() + LOGIN_TIMEOUT;
    while Instant::now() < deadline {
        let stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(100));
                continue;
            }
            Err(err) => return Err(err),
        };
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        let mut line = String::new();
        // A browser may open a connection that it never writes to.
        if BufReader::new(&stream).read_line(&mut line).is_err() {
            continue;
        }
        match callback(&line, state) {
            Some(Ok(code)) => {
                answer(&stream, "Logged in. You can close this tab.");
                return Ok(code);
            }
            Some(Err(error)) => {
                answer(&stream, "Not logged in. You can close this tab.");
                return Err(io::Error::other(format!("Spotify said: {error}")));
            }
            None => answer(&stream, "Nothing here."),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::TimedOut,
        "no answer from the browser in 5 minutes",
    ))
}

/// Asks for tokens. The error is Spotify's own word for it, such as `invalid_grant`.
fn token_request(form: &[(&str, &str)]) -> Result<Value, String> {
    match crate::api::agent()?.post(TOKEN_URL).send_form(form) {
        Ok(response) => response.into_json().map_err(|err| err.to_string()),
        Err(ureq::Error::Status(status, response)) => Err(response
            .into_json::<Value>()
            .ok()
            .and_then(|body| body["error"].as_str().map(str::to_owned))
            .unwrap_or_else(|| format!("HTTP {status}"))),
        Err(err) => Err(err.to_string()),
    }
}

/// Spotify may leave the refresh token out of an answer. The old one then stays good.
fn tokens(answer: &Value, client_id: &str, old_refresh: Option<&str>) -> Result<Tokens, String> {
    let text = |name: &str| answer[name].as_str();
    Ok(Tokens {
        client_id: client_id.to_owned(),
        access_token: text("access_token").ok_or("no access token")?.to_owned(),
        refresh_token: text("refresh_token")
            .or(old_refresh)
            .ok_or("no refresh token")?
            .to_owned(),
        expires_at_ms: now_ms() + answer["expires_in"].as_u64().unwrap_or(3600) * 1000,
    })
}

/// Logs in through the browser, and saves the tokens.
pub(crate) fn login(client_id: &str) -> Result<(), String> {
    let text = |err: io::Error| err.to_string();
    let listener =
        TcpListener::bind("127.0.0.1:8888").map_err(|err| format!("port 8888: {err}"))?;
    let verifier = random::<48>().map_err(text)?;
    let state = random::<16>().map_err(text)?;
    let url = format!(
        "https://accounts.spotify.com/authorize?response_type=code&client_id={}&scope={}\
         &redirect_uri={}&state={state}&code_challenge_method=S256&code_challenge={}",
        encode(client_id),
        encode(SCOPES),
        encode(REDIRECT),
        challenge(&verifier)
    );
    println!("Log in to Spotify in your browser. If it didn't open, go to:\n{url}");
    let _ = open_url(&url);
    let code = wait_for_code(&listener, &state).map_err(text)?;
    let answer = token_request(&[
        ("grant_type", "authorization_code"),
        ("code", &code),
        ("redirect_uri", REDIRECT),
        ("client_id", client_id),
        ("code_verifier", &verifier),
    ])?;
    store::write(
        &store::path("tokens.json"),
        &tokens(&answer, client_id, None)?,
    )
    .map_err(text)
}

/// Only one process may refresh at a time, because a new refresh token ends the old one.
struct Lock;

impl Lock {
    fn take() -> Result<Self, String> {
        let file = store::path("refresh.lock");
        for _ in 0..100 {
            if fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&file)
                .is_ok()
            {
                return Ok(Self);
            }
            // Left behind by a process that was stopped.
            let old = fs::metadata(&file)
                .and_then(|data| data.modified())
                .is_ok_and(|at| at.elapsed().is_ok_and(|age| age > Duration::from_secs(30)));
            if old {
                let _ = fs::remove_file(&file);
            }
            thread::sleep(Duration::from_millis(100));
        }
        Err("busy logging in".to_owned())
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = fs::remove_file(store::path("refresh.lock"));
    }
}

/// An access token that is good for at least another minute.
pub(crate) fn access_token() -> Result<String, String> {
    let file = store::path("tokens.json");
    let fresh = |tokens: &Tokens| tokens.expires_at_ms > now_ms() + MARGIN_MS;
    let load = || store::read::<Tokens>(&file).ok_or_else(|| "not logged in".to_owned());
    let current = load()?;
    if fresh(&current) {
        return Ok(current.access_token);
    }
    let _lock = Lock::take()?;
    // Another process may have refreshed while this one waited.
    let current = load()?;
    if fresh(&current) {
        return Ok(current.access_token);
    }
    let answer = token_request(&[
        ("grant_type", "refresh_token"),
        ("refresh_token", &current.refresh_token),
        ("client_id", &current.client_id),
    ]);
    match answer {
        Ok(answer) => {
            let new = tokens(&answer, &current.client_id, Some(&current.refresh_token))?;
            store::write(&file, &new).map_err(|err| err.to_string())?;
            Ok(new.access_token)
        }
        // Expired after six months, or taken back. Only logging in again helps.
        Err(error) if error == "invalid_grant" => {
            logout();
            Err("log in again".to_owned())
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The example in RFC 7636, appendix B.
    #[test]
    fn the_challenge_matches_the_standard() {
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn only_this_logins_callback_counts() {
        let line = "GET /callback?code=abc&state=xyz HTTP/1.1";
        assert_eq!(callback(line, "xyz"), Some(Ok("abc".to_owned())));
        assert_eq!(callback(line, "other"), None);
        assert_eq!(callback("GET /favicon.ico HTTP/1.1", "xyz"), None);
        let denied = "GET /callback?error=access_denied&state=xyz HTTP/1.1";
        assert_eq!(
            callback(denied, "xyz"),
            Some(Err("access_denied".to_owned()))
        );
    }

    #[test]
    fn values_are_safe_in_a_url() {
        assert_eq!(encode("a b:/&"), "a%20b%3A%2F%26");
    }
}
