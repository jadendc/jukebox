//! Scrobbling to Last.fm, off until `setup lastfm` is run with an API account of the user's own.
//! What counts as a play is what `history` says.
//! <https://www.last.fm/api/scrobbling>

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{
    api,
    history::{News, Play},
    settings,
    state::Report,
    store, sys,
};
use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fmt::Write, io::BufRead};

const ROOT: &str = "https://ws.audioscrobbler.com/2.0/";
const ACCOUNT: &str = "lastfm.json";
/// Plays that are still to be sent.
const WAITING: &str = "lastfm-waiting.json";
/// The most that one request takes.
const BATCH: usize = 50;
/// The most that are kept for later. The oldest go first.
const KEPT: usize = 1000;

#[derive(Default, Serialize, Deserialize)]
struct Account {
    key: String,
    secret: String,
    session: String,
}

/// Why a request failed, by what can be done about it.
#[derive(Debug, PartialEq, Eq)]
enum Failed {
    /// Send it again later.
    Later,
    /// The user has to allow it again.
    Login,
    /// It would fail again.
    Never,
}

fn account() -> Option<Account> {
    store::load(ACCOUNT)
}

pub(crate) fn connected() -> bool {
    account().is_some()
}

/// The signature of a request: each name and value in the order of the names, then the secret.
fn sign(params: &[(String, String)], secret: &str) -> String {
    let mut sorted: Vec<&(String, String)> = params.iter().collect();
    sorted.sort();
    let mut hash = Md5::new();
    for (name, value) in sorted {
        hash.update(name.as_bytes());
        hash.update(value.as_bytes());
    }
    hash.update(secret.as_bytes());
    hash.finalize().iter().fold(String::new(), |mut all, byte| {
        let _ = write!(all, "{byte:02x}");
        all
    })
}

const fn failed(code: u64) -> Failed {
    match code {
        4 | 9 => Failed::Login,
        // A bad key or signature is put right by setting up again, and the plays can then go.
        8 | 10 | 11 | 13 | 16 | 26 | 29 => Failed::Later,
        _ => Failed::Never,
    }
}

fn call(mut params: Vec<(String, String)>, secret: &str) -> Result<Value, Failed> {
    let signature = sign(&params, secret);
    params.push(("api_sig".to_owned(), signature));
    // Not signed.
    params.push(("format".to_owned(), "json".to_owned()));
    let form: Vec<(&str, &str)> = params
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let agent = api::agent().map_err(|_| Failed::Later)?;
    let body: Value = match agent.post(ROOT).send_form(&form) {
        Ok(response) | Err(ureq::Error::Status(_, response)) => {
            response.into_json().map_err(|_| Failed::Later)?
        }
        Err(_) => return Err(Failed::Later),
    };
    let error = body["error"].as_u64();
    error.map_or(Ok(body), |code| Err(failed(code)))
}

fn param(name: &str, value: impl Into<String>) -> (String, String) {
    (name.to_owned(), value.into())
}

fn signed_in(method: &str, account: &Account) -> Vec<(String, String)> {
    vec![
        param("method", method),
        param("api_key", &*account.key),
        param("sk", &*account.session),
    ]
}

/// The names of what describes `play`, each ending with `at`.
fn about(params: &mut Vec<(String, String)>, play: &Play, at: &str) {
    params.push(param(&format!("artist{at}"), &*play.artist));
    params.push(param(&format!("track{at}"), &*play.title));
    if !play.album.is_empty() {
        params.push(param(&format!("album{at}"), &*play.album));
    }
    if play.duration_ms > 0 {
        let seconds = (play.duration_ms / 1000).to_string();
        params.push(param(&format!("duration{at}"), seconds));
    }
}

/// Only songs are scrobbled, not episodes.
fn song(play: &Play) -> bool {
    play.uri.starts_with("spotify:track:") && !play.artist.is_empty() && !play.title.is_empty()
}

/// Sends what is waiting, the oldest first.
fn send_waiting(account: &Account) {
    loop {
        let mut waiting: Vec<Play> = store::load(WAITING).unwrap_or_default();
        if waiting.is_empty() {
            return;
        }
        let count = waiting.len().min(BATCH);
        let mut params = signed_in("track.scrobble", account);
        for (at, play) in waiting[..count].iter().enumerate() {
            let at = format!("[{at}]");
            about(&mut params, play, &at);
            let started = (play.at_ms / 1000).to_string();
            params.push(param(&format!("timestamp{at}"), started));
        }
        match call(params, &account.secret) {
            Ok(_) | Err(Failed::Never) => {}
            Err(Failed::Later) => return,
            Err(Failed::Login) => {
                Report::update(|report| {
                    report.note = Some("Last.fm: run rexkit-jukebox setup lastfm.".to_owned());
                });
                return;
            }
        }
        waiting.drain(..count);
        if store::save(WAITING, &waiting).is_err() {
            return;
        }
    }
}

/// Tells Last.fm what began, and what was heard enough.
pub(crate) fn deliver(news: &News) {
    if news.began.is_none() && news.counted.is_none() {
        return;
    }
    let Some(account) = account().filter(|_| settings::get().scrobble) else {
        return;
    };
    let Some(_lock) = store::Lock::brief("lastfm.lock") else {
        return;
    };
    if let Some(play) = news.counted.as_ref().filter(|play| song(play)) {
        let mut waiting: Vec<Play> = store::load(WAITING).unwrap_or_default();
        waiting.push(play.clone());
        let over = waiting.len().saturating_sub(KEPT);
        waiting.drain(..over);
        let _ = store::save(WAITING, &waiting);
        send_waiting(&account);
    }
    if let Some(play) = news.began.as_ref().filter(|play| song(play)) {
        let mut params = signed_in("track.updateNowPlaying", &account);
        about(&mut params, play, "");
        // Not sent again: by then something else plays.
        let _ = call(params, &account.secret);
    }
}

/// Asks for the user's API account, and has them allow it in the browser.
pub(crate) fn setup(input: &mut dyn BufRead) -> Result<String, String> {
    let mut ask = |question: &str| {
        println!("{question}");
        let mut answer = String::new();
        input
            .read_line(&mut answer)
            .map(|_| answer.trim().to_owned())
            .map_err(|err| err.to_string())
    };
    let key = ask("API key of your own account, from https://www.last.fm/api/account/create :")?;
    let secret = ask("Its shared secret:")?;
    if key.is_empty() || secret.is_empty() {
        return Err("Both are needed.".to_owned());
    }
    let refused = |_| "Last.fm didn't accept that.".to_owned();
    let asks = vec![param("method", "auth.getToken"), param("api_key", &*key)];
    let token = call(asks, &secret).map_err(refused)?;
    let token = token["token"].as_str().ok_or("Last.fm sent no token.")?;
    let url = format!(
        "https://www.last.fm/api/auth/?api_key={}&token={}",
        crate::auth::encode(&key),
        crate::auth::encode(token)
    );
    let _ = sys::open_url(&url);
    ask(&format!("Allow it in the browser, then press enter. {url}"))?;
    let asks = vec![
        param("method", "auth.getSession"),
        param("api_key", &*key),
        param("token", token),
    ];
    let session = call(asks, &secret).map_err(refused)?;
    let session = session["session"]["key"]
        .as_str()
        .ok_or("Last.fm sent no session.")?
        .to_owned();
    let account = Account {
        key,
        secret,
        session,
    };
    store::save(ACCOUNT, &account).map_err(|err| err.to_string())?;
    settings::update(|set| set.scrobble = true).map_err(|err| err.to_string())?;
    Ok("Scrobbling to Last.fm is on.".to_owned())
}

/// Forgets the account, and what was still to be sent.
pub(crate) fn off() {
    let _ = std::fs::remove_file(store::path(ACCOUNT));
    let _ = std::fs::remove_file(store::path(WAITING));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    fn play(title: &str) -> Play {
        Play {
            at_ms: 5_000,
            uri: format!("spotify:track:{title}"),
            title: title.to_owned(),
            artist: "A".to_owned(),
            album: "B".to_owned(),
            duration_ms: 100_000,
            ..Play::default()
        }
    }

    fn set_up() {
        crate::testing::allow();
        testing::login();
        let account = Account {
            key: "k".to_owned(),
            secret: "s".to_owned(),
            session: "x".to_owned(),
        };
        assert!(store::save(ACCOUNT, &account).is_ok());
    }

    fn waiting() -> usize {
        store::load::<Vec<Play>>(WAITING).unwrap_or_default().len()
    }

    #[test]
    fn signs_in_the_order_of_the_names() {
        let params = [param("b", "2"), param("a", "1")];
        // MD5 of `a1b2s`.
        assert_eq!(sign(&params, "s"), "1d0396bcbc2c54e569e7af9cf9c4685e");
        assert_eq!(
            (failed(9), failed(16), failed(6)),
            (Failed::Login, Failed::Later, Failed::Never)
        );
    }

    #[test]
    fn keeps_a_play_until_it_is_taken() {
        set_up();
        let counted = |title| News {
            began: None,
            counted: Some(play(title)),
        };
        // No network.
        deliver(&counted("a"));
        assert_eq!(waiting(), 1);
        testing::reply(200, r#"{"error":9}"#);
        deliver(&counted("b"));
        assert_eq!(waiting(), 2);
        assert!(Report::load().note.is_some());
        testing::reply(200, r#"{"scrobbles":{}}"#);
        testing::reply(200, r#"{"nowplaying":{}}"#);
        deliver(&News {
            began: Some(play("d")),
            counted: Some(play("c")),
        });
        assert_eq!(waiting(), 0);
        assert_eq!(testing::requests().len(), 4);
        off();
        assert!(!connected());
        deliver(&counted("e"));
        assert_eq!(testing::requests().len(), 4);
    }

    #[test]
    fn sets_up_with_the_users_own_account() {
        testing::login();
        testing::reply(200, r#"{"token":"t"}"#);
        testing::reply(200, r#"{"session":{"key":"x"}}"#);
        let mut input = std::io::Cursor::new("k\ns\n\n");
        assert!(setup(&mut input).is_ok());
        assert!(connected());
        assert!(testing::opened()[0].ends_with("api_key=k&token=t"));
        assert!(setup(&mut std::io::Cursor::new("\n\n")).is_err());
    }
}
