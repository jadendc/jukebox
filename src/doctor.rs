//! `rexkit-jukebox doctor`: what is set up and what isn't, with what to do about it. It reads only,
//! and prints no token, ID or key.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{api, auth, settings, soloist, sys};
use std::path::Path;

fn login() -> String {
    if !auth::logged_in() {
        return "not logged in. Run: rexkit-jukebox setup".to_owned();
    }
    match api::playback() {
        Ok(_) => "logged in, and Spotify answers".to_owned(),
        Err(err) => format!("logged in, but Spotify didn't answer: {err}"),
    }
}

/// Where Soloist is, and whether it has its key, which only a running one shows.
fn soloist_lines() -> (String, &'static str) {
    const UNKNOWN: &str = "can't be checked while Soloist isn't running. \
                           Save one with its setup-api-key command.";
    match soloist::installed() {
        None => (
            "not set up (optional). Run: rexkit-jukebox setup soloist".to_owned(),
            "needed only for Soloist",
        ),
        Some(false) => (
            "the saved program is gone. Run: rexkit-jukebox setup soloist".to_owned(),
            UNKNOWN,
        ),
        Some(true) if soloist::up() => (
            "found, and running".to_owned(),
            "fine: Soloist doesn't start without one",
        ),
        Some(true) => ("found, not running".to_owned(), UNKNOWN),
    }
}

fn rex(config_dir: Option<&Path>) -> String {
    let version = sys::output(Path::new("rex"), &["version"])
        .ok()
        .filter(|(success, _)| *success)
        .and_then(|(_, out)| String::from_utf8_lossy(&out).lines().next().map(api::clean));
    let Some(version) = version else {
        return "not found on the PATH".to_owned();
    };
    let block = config_dir.map(|dir| dir.join("rexkit_jukebox").join("block.lua"));
    if block.is_some_and(|file| file.is_file()) {
        format!("{version}, with the block installed")
    } else {
        format!("{version}, without the block. Run: rexkit-jukebox install")
    }
}

/// How much Soloist keeps, and may.
fn cache_line() -> Option<String> {
    soloist::installed().filter(|&there| there)?;
    let limit = match settings::get().cache_limit() {
        0 => "with no limit".to_owned(),
        most => format!("kept to {most} MB"),
    };
    let size = soloist::cache_bytes().map(|bytes| format!("{} MB now, ", bytes / (1 << 20)));
    Some(format!("{}{limit}", size.unwrap_or_default()))
}

/// A line for each thing that Jukebox needs, `config_dir` being Rex's.
pub(crate) fn report(config_dir: Option<&Path>) -> String {
    let login = self::login();
    let (program, key) = soloist_lines();
    let plays = match settings::get().player {
        soloist::Player::App => "the Spotify app",
        soloist::Player::Soloist => "Soloist",
    };
    let rex = rex(config_dir);
    let cache = cache_line().map(|says| ("Cache", says));
    [
        ("Login", login),
        ("Plays on", plays.to_owned()),
        ("Soloist", program),
        ("Soloist key", key.to_owned()),
        ("Rex", rex),
    ]
    .into_iter()
    .chain(cache)
    // Last, as it may take several lines, and after the login, which asks Spotify.
    .chain([("Rate limits", api::limits())])
    .map(|(what, says)| format!("{what:<12} {says}"))
    .collect::<Vec<_>>()
    .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{store, testing};
    use std::{fs, path::PathBuf};

    #[test]
    fn says_what_is_missing() {
        testing::program_says(false, "");
        let said = report(None);
        for words in ["not logged in", "not set up", "not found on the PATH"] {
            assert!(said.contains(words), "{words}: {said}");
        }
    }

    #[test]
    fn says_what_is_there_without_its_secrets() {
        testing::login();
        testing::reply(204, "");
        let program = store::path("soloist");
        assert!(fs::create_dir_all(store::path("")).is_ok() && fs::write(&program, "").is_ok());
        assert!(store::save("soloist.json", &program).is_ok());
        testing::program_says(true, "running");
        testing::program_says(true, "rex 1.2\ncommit: x");
        let config = testing::dir().join("config");
        assert!(fs::create_dir_all(config.join("rexkit_jukebox")).is_ok());
        assert!(fs::write(config.join("rexkit_jukebox/block.lua"), "").is_ok());
        let said = report(Some(&config));
        for words in [
            "Spotify answers",
            "found, and running",
            "rex 1.2, with the block",
        ] {
            assert!(said.contains(words), "{words}: {said}");
        }
        for secret in ["token", "client", "refresh"] {
            assert!(!said.contains(secret), "{said}");
        }
    }

    #[test]
    fn says_when_spotify_or_the_program_is_not_there() {
        testing::login();
        testing::reply_nothing();
        assert!(store::save("soloist.json", &PathBuf::from("gone")).is_ok());
        testing::program_says(true, "rex 1.2");
        let said = report(Some(Path::new("nowhere")));
        for words in ["didn't answer", "is gone", "without the block"] {
            assert!(said.contains(words), "{words}: {said}");
        }
        // A program that is there, and not running.
        let program = store::path("soloist");
        assert!(fs::write(&program, "").is_ok());
        assert!(store::save("soloist.json", &program).is_ok());
        testing::program_says(false, "not running");
        assert!(report(None).contains("found, not running"));
    }
}
