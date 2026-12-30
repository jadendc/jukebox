//! Logging in with Spotify's Authorization Code flow with PKCE, which needs no client secret.
//! <https://developer.spotify.com/documentation/web-api/tutorials/code-pkce-flow>

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{
    store::{self, now_ms, Lock},
    sys,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    time::{Duration, Instant},
};

/// Must be listed, exactly so, under "Redirect URIs" of the Spotify app.
const REDIRECT: &str = "http://127.0.0.1:8888/callback";
const SCOPES: &str = "user-read-playback-state user-modify-playback-state \
    user-library-read user-library-modify playlist-read-private playlist-read-collaborative \
    playlist-modify-private playlist-modify-public user-follow-read user-follow-modify \
    user-read-recently-played user-top-read user-read-playback-position ugc-image-upload";
const TOKEN_URL: &str = "https://accounts.spotify.com/api/token";
const LOGIN_TIMEOUT: Duration = Duration::from_secs(300);
/// The most that is read of one request, and the longest that it may take.
const REQUEST_BYTES: u64 = 8192;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(2);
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

/// Only one process may refresh at a time, because a new refresh token ends the old one.
fn refresh_lock() -> Option<Lock> {
    let (stale, wait) = (Duration::from_secs(30), Duration::from_millis(100));
    Lock::take("refresh.lock", stale, 100, wait)
}

fn remove_tokens() {
    let _ = fs::remove_file(store::path("tokens.json"));
}

pub(crate) fn logout() {
    // A refresh that is under way would write them back.
    let _lock = refresh_lock();
    remove_tokens();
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

/// The first line of a request. `None` if it isn't all there by `deadline`, even when it keeps
/// coming a byte at a time.
fn request_line(from: impl Read, deadline: Instant) -> Option<String> {
    let mut from = BufReader::new(from.take(REQUEST_BYTES));
    let mut line = Vec::new();
    while Instant::now() < deadline {
        let more = from.fill_buf().ok()?;
        let end = more.iter().position(|&byte| byte == b'\n');
        let used = end.map_or(more.len(), |at| at + 1);
        line.extend_from_slice(&more[..used]);
        from.consume(used);
        if end.is_some() || used == 0 {
            return String::from_utf8(line).ok();
        }
    }
    None
}

fn wait_for_code(listener: &TcpListener, state: &str, timeout: Duration) -> io::Result<String> {
    listener.set_nonblocking(true)?;
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        let stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                sys::sleep(Duration::from_millis(100));
                continue;
            }
            Err(err) => return Err(err),
        };
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(REQUEST_TIMEOUT))?;
        let until = deadline.min(Instant::now() + REQUEST_TIMEOUT);
        // A browser may open a connection that it never writes to.
        let Some(line) = request_line(&stream, until) else {
            continue;
        };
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
    let listener =
        TcpListener::bind("127.0.0.1:8888").map_err(|err| format!("port 8888: {err}"))?;
    login_on(&listener, client_id, |url| {
        println!("Log in to Spotify in your browser. If it didn't open, go to:\n{url}");
        let _ = sys::open_url(url);
    })
}

/// The login itself, apart from the fixed port and the browser, so that tests can stand in for both.
fn login_on(
    listener: &TcpListener,
    client_id: &str,
    open: impl FnOnce(&str),
) -> Result<(), String> {
    let text = |err: io::Error| err.to_string();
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
    open(&url);
    let code = wait_for_code(listener, &state, LOGIN_TIMEOUT).map_err(text)?;
    let answer = token_request(&[
        ("grant_type", "authorization_code"),
        ("code", &code),
        ("redirect_uri", REDIRECT),
        ("client_id", client_id),
        ("code_verifier", &verifier),
    ])?;
    let new = tokens(&answer, client_id, None)?;
    // A refresh that is under way would write the old login over this one.
    let _lock = refresh_lock();
    store::write(&store::path("tokens.json"), &new).map_err(text)
}

/// An access token that is good for at least another minute, and isn't the one that Spotify just
/// `rejected`.
pub(crate) fn access_token(rejected: Option<&str>) -> Result<String, String> {
    let file = store::path("tokens.json");
    let fresh = |tokens: &Tokens| {
        tokens.expires_at_ms > now_ms() + MARGIN_MS && rejected != Some(&*tokens.access_token)
    };
    let load = || store::read::<Tokens>(&file).ok_or_else(|| "not logged in".to_owned());
    let current = load()?;
    if fresh(&current) {
        return Ok(current.access_token);
    }
    let _lock = refresh_lock().ok_or("busy logging in")?;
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
        // Or a process that took the lock for stale has used the token already, and saved newer
        // ones, which stay.
        Err(error) if error == "invalid_grant" => match store::read::<Tokens>(&file) {
            Some(newer) if newer.refresh_token != current.refresh_token => Ok(newer.access_token),
            _ => {
                remove_tokens();
                Err("log in again".to_owned())
            }
        },
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use serde_json::json;
    use std::{sync::mpsc, thread};

    const NEW: &str = r#"{"access_token":"new","refresh_token":"r2","expires_in":3600}"#;

    fn expired() {
        let old = json!({ "client_id": "c", "access_token": "old",
            "refresh_token": "r", "expires_at_ms": 0 });
        assert!(store::write(&store::path("tokens.json"), &old).is_ok());
    }

    fn saved() -> Option<Tokens> {
        store::read(&store::path("tokens.json"))
    }

    /// Logs in on a free local port. The "browser" sends these requests, in which `STATE` stands
    /// for the login's state. Returns the outcome, the page opened and what was answered.
    fn log_in(requests: &[&[u8]]) -> (Result<(), String>, String, Vec<String>) {
        let Ok(listener) = TcpListener::bind("127.0.0.1:0") else {
            return (Err("no port".to_owned()), String::new(), Vec::new());
        };
        let address = listener.local_addr().ok();
        let (mut page, mut browser) = (String::new(), Vec::new());
        let done = login_on(&listener, "my client", |url| {
            url.clone_into(&mut page);
            let state = url
                .split("&state=")
                .nth(1)
                .and_then(|s| s.split('&').next());
            for request in requests {
                let stream = address.and_then(|to| TcpStream::connect(to).ok());
                let Some(mut stream) = stream else { continue };
                let request = String::from_utf8(request.to_vec()).map_or_else(
                    std::string::FromUtf8Error::into_bytes,
                    |text| {
                        text.replace("STATE", state.unwrap_or_default())
                            .into_bytes()
                    },
                );
                assert!(stream.write_all(&request).is_ok());
                browser.push(stream);
            }
        });
        let answers = browser.into_iter().map(|mut stream| {
            let mut answer = String::new();
            let _ = stream.read_to_string(&mut answer);
            answer
        });
        (done, page, answers.collect())
    }

    const CALLBACK: &[u8] = b"GET /callback?code=abc&state=STATE HTTP/1.1\r\n";

    #[test]
    fn a_login_saves_the_tokens() {
        testing::reply(200, NEW);
        let (done, page, answers) =
            log_in(&[b"\xff\n", b"GET /favicon.ico HTTP/1.1\r\n", CALLBACK]);
        assert_eq!(done, Ok(()));
        assert!(page.starts_with("https://accounts.spotify.com/authorize?"));
        assert!(page.contains("client_id=my%20client&"));
        assert!(page.contains("%20ugc-image-upload&"));
        assert_eq!(answers.len(), 3);
        assert!(answers[1].ends_with("Nothing here."));
        assert!(answers[2].ends_with("Logged in. You can close this tab."));
        assert_eq!(testing::requests()[0].url, TOKEN_URL);
        let tokens = saved().map(|t| (t.client_id, t.access_token, t.refresh_token));
        let expected = ("my client".to_owned(), "new".to_owned(), "r2".to_owned());
        assert_eq!(tokens, Some(expected));
    }

    #[test]
    fn a_login_that_fails_saves_nothing() {
        let denied: &[u8] = b"GET /callback?error=access_denied&state=STATE HTTP/1.1\r\n";
        let (done, _, answers) = log_in(&[denied]);
        assert_eq!(done, Err("Spotify said: access_denied".to_owned()));
        assert!(answers[0].ends_with("Not logged in. You can close this tab."));
        assert!(testing::requests().is_empty());

        testing::reply(400, r#"{"error":"invalid_client"}"#);
        assert_eq!(log_in(&[CALLBACK]).0, Err("invalid_client".to_owned()));
        testing::reply(200, "{}");
        assert_eq!(log_in(&[CALLBACK]).0, Err("no access token".to_owned()));
        testing::reply(200, r#"{"access_token":"a"}"#);
        assert_eq!(log_in(&[CALLBACK]).0, Err("no refresh token".to_owned()));
        assert!(!logged_in());
    }

    #[test]
    fn a_login_is_not_waited_for_forever() {
        let waited = TcpListener::bind("127.0.0.1:0")
            .and_then(|listener| wait_for_code(&listener, "s", Duration::from_millis(20)));
        assert_eq!(
            waited.map_err(|err| err.kind()),
            Err(io::ErrorKind::TimedOut)
        );
    }

    #[test]
    fn a_refresh_that_fails_keeps_the_login() {
        expired();
        testing::reply(503, "busy");
        assert_eq!(access_token(None), Err("HTTP 503".to_owned()));
        testing::reply(200, "not JSON");
        assert!(access_token(None).is_err());
        testing::reply_nothing();
        assert!(access_token(None).is_err_and(|error| error.contains("no network")));
        assert_eq!(saved().map(|t| t.refresh_token), Some("r".to_owned()));
    }

    #[test]
    fn a_refresh_waits_for_the_one_before_it() {
        expired();
        let lock = refresh_lock();
        // Never let go of, and the fake sleep doesn't wait.
        assert_eq!(access_token(None), Err("busy logging in".to_owned()));
        let other = testing::elsewhere(|| access_token(None));
        thread::sleep(Duration::from_millis(50));
        testing::login();
        drop(lock);
        // It takes what the holder of the lock saved, and sends nothing.
        assert!(other.join().is_ok_and(|got| got == Ok("token".to_owned())));
    }

    /// Runs `other` on another thread while a refresh is waiting for Spotify, then lets the refresh
    /// finish, and waits for both.
    fn during_a_refresh(other: impl FnOnce() + Send + 'static) {
        expired();
        testing::reply(200, NEW);
        let (send, receive) = mpsc::channel();
        testing::while_sending(move || {
            let other = testing::elsewhere(other);
            // Time enough to finish, if it doesn't wait for the refresh.
            thread::sleep(Duration::from_millis(200));
            assert!(send.send(other).is_ok());
        });
        assert_eq!(access_token(None), Ok("new".to_owned()));
        assert!(receive.recv().is_ok_and(|other| other.join().is_ok()));
    }

    #[test]
    fn logout_during_a_refresh_stays_logged_out() {
        during_a_refresh(logout);
        assert!(!logged_in());
        assert!(!store::path("refresh.lock").exists());
    }

    #[test]
    fn a_login_during_a_refresh_is_kept() {
        during_a_refresh(|| {
            testing::reply(200, r#"{"access_token":"theirs","refresh_token":"t"}"#);
            assert_eq!(log_in(&[CALLBACK]).0, Ok(()));
        });
        assert_eq!(saved().map(|t| t.access_token), Some("theirs".to_owned()));
    }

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
    fn a_request_is_read_only_so_far_and_so_long() {
        let later = Instant::now() + Duration::from_secs(60);
        let read = |bytes: &[u8]| request_line(bytes, later);
        assert_eq!(
            read(b"GET / HTTP/1.1\r\nHost: x"),
            Some("GET / HTTP/1.1\r\n".to_owned())
        );
        let endless = request_line(io::repeat(b'a'), later);
        assert_eq!(endless.map(|line| line.len() as u64), Some(REQUEST_BYTES));
        assert_eq!(request_line(io::repeat(b'a'), Instant::now()), None);
    }

    #[test]
    fn a_token_near_its_end_is_refreshed_and_kept() {
        let old = json!({ "client_id": "c", "access_token": "old",
            "refresh_token": "r", "expires_at_ms": 0 });
        assert!(store::write(&store::path("tokens.json"), &old).is_ok());
        testing::reply(200, r#"{"access_token":"new","expires_in":3600}"#);
        assert_eq!(access_token(None), Ok("new".to_owned()));
        // Kept, so no second request.
        assert_eq!(access_token(None), Ok("new".to_owned()));
        assert_eq!(testing::requests().len(), 1);
        assert!(!store::path("refresh.lock").exists());
    }

    #[test]
    fn a_login_that_spotify_ended_is_removed() {
        testing::login();
        testing::reply(400, r#"{"error":"invalid_grant"}"#);
        assert_eq!(access_token(Some("token")), Err("log in again".to_owned()));
        assert!(!logged_in());
        assert_eq!(access_token(None), Err("not logged in".to_owned()));
    }

    #[test]
    fn newer_tokens_outlive_a_refresh_with_the_old_one() {
        expired();
        testing::reply(400, r#"{"error":"invalid_grant"}"#);
        // As a process that took the lock for stale would.
        testing::while_sending(testing::login);
        assert_eq!(access_token(None), Ok("token".to_owned()));
        assert_eq!(saved().map(|t| t.refresh_token), Some("refresh".to_owned()));
    }

    #[test]
    fn values_are_safe_in_a_url() {
        assert_eq!(encode("a b:/&"), "a%20b%3A%2F%26");
    }
}
