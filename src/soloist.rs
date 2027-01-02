//! Spotify's own player without a window, so that this computer can play without the Spotify app.
//! <https://developer.spotify.com/personal/documentation/soloist>

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{
    api::{self, Error},
    settings, store,
    sys::{self, Process},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

/// The name under which this computer shows up in Spotify.
pub(crate) const NAME: &str = "Rex";
/// Seconds to wait for it to show up.
const PATIENCE: u64 = 20;
/// What Soloist exits with once its build is 90 days old.
const EXPIRED: i32 = 10;

/// What music plays on.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Player {
    /// Whatever Spotify app is in use.
    #[default]
    App,
    /// Soloist, started when needed.
    Soloist,
}

impl Player {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::App => "app",
            Self::Soloist => "soloist",
        }
    }

    pub(crate) fn parse(name: &str) -> Option<Self> {
        match name {
            "app" => Some(Self::App),
            "soloist" => Some(Self::Soloist),
            _ => None,
        }
    }

    /// The one to use when a pane doesn't say.
    pub(crate) fn saved() -> Self {
        settings::get().player
    }

    pub(crate) fn save(self) -> Result<(), String> {
        let done = settings::update(|settings| settings.player = self);
        done.map_err(|err| err.to_string())
    }
}

/// Remembers how even Soloist should make the volume: `off`, `quiet`, `normal`, `loud` or `auto`.
pub(crate) fn set_normalization(level: &str) -> Result<(), String> {
    let done = settings::update(|settings| level.clone_into(&mut settings.normalize));
    done.map_err(|err| err.to_string())
}

/// The options that pass on what was chosen about the sound.
fn options() -> Vec<String> {
    let chosen = settings::get();
    let mut options = Vec::new();
    let mut with = |name: &str, value: String| options.extend([name.to_owned(), value]);
    if !chosen.normalize.is_empty() {
        with("--volume-normalization", chosen.normalize.clone());
    }
    if !chosen.output_id.is_empty() {
        with("--audio-device", chosen.output_id.clone());
    }
    if chosen.cache_limit() > 0 {
        with("--cache-size", chosen.cache_limit().to_string());
    }
    if chosen.exclusive {
        options.push("--exclusive".to_owned());
    }
    options
}

/// Lists the outputs that Windows has, one `id<tab>name` to a line.
const OUTPUTS: &str = "[Console]::OutputEncoding = [Text.Encoding]::UTF8; \
    Get-PnpDevice -Class AudioEndpoint -PresentOnly | \
    Where-Object InstanceId -like 'SWD\\MMDEVAPI\\{0.0.0.*' | \
    ForEach-Object { $_.InstanceId.Substring(13) + \"`t\" + $_.FriendlyName }";

/// The outputs of this computer as `(id, name)`.
fn outputs() -> Result<Vec<(String, String)>, String> {
    let args = ["-NoProfile", "-NonInteractive", "-Command", OUTPUTS];
    let (done, said) = sys::output(Path::new("powershell"), &args)
        .map_err(|err| format!("Only Windows lists its outputs: {err}"))?;
    if !done {
        return Err("Windows didn't list its outputs.".to_owned());
    }
    let lines = String::from_utf8_lossy(&said);
    let named = lines
        .lines()
        .filter_map(|line| line.trim().split_once('\t'));
    Ok(named
        .map(|(id, name)| (id.to_lowercase(), api::clean(name)))
        .collect())
}

/// Says which outputs there are, or takes the one with number `which`.
pub(crate) fn output(which: Option<&str>) -> Result<String, String> {
    let keep = |id: &str, name: &str| {
        settings::update(|settings| {
            id.clone_into(&mut settings.output_id);
            name.clone_into(&mut settings.output_name);
        })
        .map_err(|err| err.to_string())
    };
    if which == Some("default") {
        keep("", "")?;
        return Ok("Soloist plays on the system's output, from its next start.".to_owned());
    }
    let all = outputs()?;
    let Some(which) = which else {
        let chosen = settings::get().output_id.clone();
        let lines = all.iter().enumerate().map(|(at, (id, name))| {
            let mark = if *id == chosen { " (chosen)" } else { "" };
            format!("{}  {name}{mark}", at + 1)
        });
        return Ok(lines.collect::<Vec<_>>().join("\n"));
    };
    let at = which.parse::<usize>().ok().and_then(|at| at.checked_sub(1));
    let Some((id, name)) = at.and_then(|at| all.get(at)) else {
        return Err(format!("There is no output {which}."));
    };
    keep(id, name)?;
    Ok(format!("Soloist plays on {name}, from its next start."))
}

/// Remembers where the program is.
pub(crate) fn set_program(path: &str) -> Result<(), String> {
    let path = std::fs::canonicalize(path).map_err(|err| format!("{path}: {err}"))?;
    if !path.is_file() {
        return Err(format!("{} isn't a program", path.display()));
    }
    store::save("soloist.json", &path).map_err(|err| err.to_string())
}

pub(crate) fn program() -> Result<PathBuf, Error> {
    store::load("soloist.json")
        .ok_or_else(|| Error::Other("Run: rexkit-jukebox setup soloist".to_owned()))
}

/// Whether the saved program is there. `None` when none was told of.
pub(crate) fn installed() -> Option<bool> {
    program().ok().map(|path| path.is_file())
}

/// Whether Soloist is running.
pub(crate) fn up() -> bool {
    program().is_ok_and(|program| running(&program))
}

/// Whether a copy is running already.
fn running(program: &Path) -> bool {
    sys::output(program, &["ctl", "status"]).is_ok_and(|(success, stdout)| {
        let said = String::from_utf8_lossy(&stdout).to_lowercase();
        success && !said.contains("not running") && !said.contains("stale")
    })
}

/// The words that `soloist ctl` takes for a command of the pane.
fn ctl_words<'a>(words: &[&'a str]) -> Option<Vec<&'a str>> {
    Some(match *words {
        ["play"] => vec!["play"],
        ["pause"] => vec!["pause"],
        ["next"] => vec!["next"],
        ["previous"] => vec!["prev"],
        ["seek", ms] => vec!["seek", ms],
        ["volume", percent] => vec!["volume", percent],
        ["shuffle", on] => vec!["shuffle", if on == "true" { "on" } else { "off" }],
        ["repeat", state] => vec!["repeat", state],
        ["queue", uri] => vec!["add-to-queue", uri],
        _ => return None,
    })
}

/// A folder as Soloist's help writes it, which may start with `%NAME%`, `$NAME` or `~`.
fn expanded(written: &str) -> Option<PathBuf> {
    let (name, rest) = if let Some(after) = written.strip_prefix('%') {
        after.split_once('%')?
    } else if let Some(after) = written.strip_prefix('$') {
        after.split_once('/')?
    } else if let Some(after) = written.strip_prefix("~/") {
        ("HOME", after)
    } else {
        return Some(PathBuf::from(written));
    };
    let start = PathBuf::from(std::env::var_os(name)?);
    Some(start.join(rest.trim_start_matches('/')))
}

fn folder_bytes(folder: &Path) -> u64 {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    entries
        .filter_map(|entry| Some((entry.path(), entry.metadata().ok()?)))
        .map(|(path, data)| {
            if data.is_dir() {
                folder_bytes(&path)
            } else {
                data.len()
            }
        })
        .sum()
}

/// The bytes that Soloist keeps of what it has played, in the folder that its help names.
pub(crate) fn cache_bytes() -> Option<u64> {
    let (_, help) = sys::output(&program().ok()?, &["--help"]).ok()?;
    let help = String::from_utf8_lossy(&help);
    let line = help.lines().find(|line| line.contains("--cache-dir"))?;
    let (_, folder) = line.split_once("(default: ")?;
    let folder = expanded(folder.trim_end().strip_suffix(')')?)?;
    folder.is_dir().then(|| folder_bytes(&folder))
}

/// Tells Soloist directly. `false` if it can't, so that Spotify has to be asked.
pub(crate) fn ctl(words: &[&str]) -> bool {
    let (Some(words), Ok(program)) = (ctl_words(words), program()) else {
        return false;
    };
    let args: Vec<&str> = std::iter::once("ctl").chain(words).collect();
    sys::output(&program, &args).is_ok_and(|(success, _)| success)
}

/// What Soloist is playing, as one `playback_state` event.
pub(crate) fn state() -> Option<Value> {
    let (_, stdout) = sys::output(&program().ok()?, &["ctl", "now", "--json"]).ok()?;
    serde_json::from_slice(&stdout).ok()
}

/// The songs before and after the one that plays, as one `queue_changed` event.
pub(crate) fn queue() -> Option<Value> {
    let args = ["ctl", "queue", "50", "--json"];
    let (done, stdout) = sys::output(&program().ok()?, &args).ok()?;
    done.then(|| serde_json::from_slice(&stdout).ok()).flatten()
}

/// Skips to where the DJ next speaks, which starts its next set. The voice clips are the only
/// entries that aren't tracks. With none in sight, one song is skipped.
pub(crate) fn next_set() {
    let coming = queue().unwrap_or_default();
    let coming = coming["upcoming"].as_array().into_iter().flatten();
    let clip = coming
        .map(|entry| entry["item"]["uri"].as_str().unwrap_or_default())
        .position(|uri| uri.starts_with("spotify:media:"));
    for _ in 0..=clip.unwrap_or(0) {
        if !ctl(&["next"]) {
            break;
        }
    }
}

/// Prints a line for each thing that happens.
pub(crate) fn trace() -> Option<Process> {
    sys::spawn(&program().ok()?, &["ctl", "trace"], true).ok()
}

/// The ID of this computer's device, after starting Soloist if it isn't there.
///
/// The second value is the Soloist that this call started. The caller has to wait for it: when a
/// program that Rex started ends, Rex may stop what it started too.
pub(crate) fn device() -> Result<(String, Option<Process>), Error> {
    if let Some(id) = api::device_named(NAME)? {
        return Ok((id, None));
    }
    let program = program()?;
    let mut child = if running(&program) {
        None
    } else {
        // A socket on this computer only, for `ctl`. It has no password.
        let chosen = options();
        let mut args = vec!["--device-name", NAME, "--ws", "127.0.0.1:0"];
        args.extend(chosen.iter().map(String::as_str));
        let started = sys::spawn(&program, &args, false)
            .map_err(|err| Error::Other(format!("Soloist: {err}")))?;
        Some(started)
    };
    for _ in 0..PATIENCE {
        sys::sleep(Duration::from_secs(1));
        if let Some((code, status)) = child.as_mut().and_then(Process::ended) {
            return Err(Error::Other(match code {
                Some(EXPIRED) => "Soloist is too old. Download it again.".to_owned(),
                _ => format!("Soloist stopped: {status}"),
            }));
        }
        if let Some(id) = api::device_named(NAME)? {
            return Ok((id, child));
        }
    }
    Err(Error::Other(format!(
        "{NAME} didn't appear. Pick it once in a Spotify app."
    )))
}

#[cfg(test)]
mod tests {
    #[test]
    fn says_how_much_the_cache_holds() {
        let folder = super::store::path("cache");
        assert!(std::fs::create_dir_all(folder.join("deeper")).is_ok());
        assert!(std::fs::write(folder.join("one"), [0; 3]).is_ok());
        assert!(std::fs::write(folder.join("deeper").join("two"), [0; 4]).is_ok());
        assert!(super::store::save("soloist.json", &"soloist").is_ok());
        let help = format!(
            "  -C, --cache-dir <path>  Cache (default: {})\n",
            folder.display()
        );
        crate::testing::program_says(true, &help);
        assert_eq!(super::cache_bytes(), Some(7));
        crate::testing::program_says(true, "no such line");
        assert_eq!(super::cache_bytes(), None);
    }

    #[test]
    fn a_folder_may_start_with_a_variable() {
        let path = std::env::var_os("PATH").map(std::path::PathBuf::from);
        let under = path.map(|path| path.join("a"));
        assert_eq!(super::expanded("%PATH%/a"), under);
        assert_eq!(super::expanded("$PATH/a"), under);
        assert_eq!(super::expanded("plain"), Some("plain".into()));
        assert_eq!(super::expanded("%JUKEBOX_UNSET%/a"), None);
    }

    use super::*;
    use crate::testing;

    /// A logged-in user who told where Soloist is.
    fn set_up() {
        testing::login();
        assert!(store::save("soloist.json", &PathBuf::from("soloist")).is_ok());
    }

    #[test]
    fn starts_soloist_and_waits_for_it_to_show_up() {
        set_up();
        testing::reply(200, r#"{"devices":[]}"#);
        testing::program_says(false, "not running");
        testing::next_process(None, "");
        testing::reply(200, r#"{"devices":[{"id":"d","name":"Rex"}]}"#);
        let found = device().map(|(id, child)| (id, child.is_some()));
        assert_eq!(found, Ok(("d".to_owned(), true)));
        assert_eq!(testing::ran()[1][1], "--device-name");
        // The five, and the cache's usual limit.
        assert_eq!(testing::ran()[1][5..], ["--cache-size", "1000"]);
    }

    #[test]
    fn starts_soloist_with_the_chosen_normalization() {
        set_up();
        assert!(set_normalization("loud").is_ok());
        testing::reply(200, r#"{"devices":[]}"#);
        testing::program_says(false, "not running");
        testing::next_process(Some(1), "");
        assert!(device().is_err());
        assert_eq!(testing::ran()[1][5..7], ["--volume-normalization", "loud"]);
    }

    #[test]
    fn takes_an_output_by_its_number_and_passes_it_on() {
        set_up();
        let listed = "{0.0.0.00000000}.{AB}\tSpeakers\r\n{0.0.0.00000000}.{cd}\tHeadphones\r\n";
        testing::program_says(true, listed);
        assert_eq!(
            output(Some("2")),
            Ok("Soloist plays on Headphones, from its next start.".to_owned())
        );
        testing::program_says(true, listed);
        let said = output(None).unwrap_or_default();
        assert_eq!(said, "1  Speakers\n2  Headphones (chosen)");
        testing::program_says(true, listed);
        assert!(output(Some("3")).is_err());
        testing::program_says(false, "");
        assert!(output(None).is_err());
        let _ = settings::update(|settings| {
            settings.exclusive = true;
            settings.cache_mb = 500;
        });
        assert_eq!(
            options(),
            [
                "--audio-device",
                "{0.0.0.00000000}.{cd}",
                "--cache-size",
                "500",
                "--exclusive"
            ]
        );
        assert!(output(Some("default")).is_ok());
        assert_eq!(options(), ["--cache-size", "500", "--exclusive"]);
    }

    #[test]
    fn says_when_soloist_is_too_old() {
        set_up();
        testing::reply(200, r#"{"devices":[]}"#);
        testing::next_process(Some(EXPIRED), "");
        let said = device().err().map(|err| err.to_string());
        assert_eq!(
            said.as_deref(),
            Some("Soloist is too old. Download it again.")
        );
    }

    #[test]
    fn tells_soloist_directly() {
        set_up();
        testing::program_says(true, "");
        assert!(ctl(&["seek", "5"]));
        assert_eq!(testing::ran(), [["soloist", "ctl", "seek", "5"]]);
        assert!(!ctl(&["device"]));
    }

    #[test]
    fn turns_commands_into_ctl_words() {
        assert_eq!(ctl_words(&["shuffle", "true"]), Some(vec!["shuffle", "on"]));
        assert_eq!(ctl_words(&["previous"]), Some(vec!["prev"]));
        assert_eq!(ctl_words(&["device"]), None);
    }

    #[test]
    fn every_command_of_the_pane_has_ctl_words() {
        for words in [
            &["play"][..],
            &["pause"],
            &["next"],
            &["volume", "5"],
            &["repeat", "off"],
            &["queue", "spotify:track:1"],
        ] {
            assert!(ctl_words(words).is_some(), "{words:?}");
        }
        assert_eq!(Player::parse("app"), Some(Player::App));
    }

    #[test]
    fn asks_for_the_state_and_needs_to_know_where_soloist_is() {
        assert_eq!(state(), None);
        assert!(program().is_err());
        set_up();
        testing::program_says(true, "{}");
        assert!(state().is_some());
        assert_eq!(testing::ran(), [["soloist", "ctl", "now", "--json"]]);
    }

    #[test]
    fn saves_only_a_file_as_the_program() {
        let dir = store::path("");
        assert!(std::fs::create_dir_all(&dir).is_ok());
        assert!(set_program(&dir.display().to_string()).is_err());
        let file = dir.join("soloist");
        assert!(std::fs::write(&file, "").is_ok());
        assert!(set_program(&file.display().to_string()).is_ok());
        assert!(program().is_ok());
    }

    #[test]
    fn says_when_soloist_does_not_show_up() {
        set_up();
        testing::reply(200, r#"{"devices":[]}"#);
        testing::program_says(true, "running");
        for _ in 0..PATIENCE {
            testing::reply(200, r#"{"devices":[]}"#);
        }
        let said = device().err().map(|err| err.to_string());
        assert_eq!(
            said.as_deref(),
            Some("Rex didn't appear. Pick it once in a Spotify app.")
        );
        // One that is there already is used as it is.
        testing::reply(200, r#"{"devices":[{"id":"d","name":"Rex"}]}"#);
        assert!(device().is_ok_and(|(id, child)| id == "d" && child.is_none()));
    }
}
