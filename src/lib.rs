//! Jukebox: a terminal client for Spotify, in a Rex pane.
//!
//! The block plays no sound. It controls a device that does, such as the Spotify app, a tab with
//! <https://open.spotify.com> or Spotify Soloist.
//!
//! Rex stops a program that takes long, so the block never talks to Spotify itself. It starts this
//! program again in the background, which does the slow work and writes the answer to a file that
//! the block reads:
//!
//! - `ui` draws the pane and handles keys and clicks.
//! - `background` does what the pane asked for.
//! - `state` is what the two share.

mod api;
mod art;
mod auth;
mod background;
mod cover;
mod desktop;
mod doctor;
mod explicit;
mod hearts;
mod held;
mod history;
mod info;
mod install;
mod kept_lists;
mod lastfm;
mod library;
mod link;
mod live;
mod lyrics;
mod notify;
mod once;
mod picture;
mod played;
mod presence;
mod settings;
mod setup;
mod sleep;
mod soloist;
mod state;
mod stations;
mod store;
mod sys;
#[cfg(test)]
mod testing;
mod theme;
mod thumbs;
mod trace;
mod ui;

use std::{env, io, path::Path, process::ExitCode};

/// What both programs do: `rexkit-jukebox` for the terminal, and `rexkit-jukeboxw` for Rex, which
/// on Windows has no console, and so no console host is started beside each of its runs.
pub fn run() -> ExitCode {
    let started = std::time::Instant::now();
    store::migrate();
    let args: Vec<String> = env::args().skip(1).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = command(&words).unwrap_or_else(|| {
        let mut pane = ui::Spotify::load();
        pane.shows_pictures = words == [install::PICTURES];
        pane.one_shot = true;
        store::hush();
        let done = rexkit_block::run(pane, &install::options());
        done.map(|()| String::new()).map_err(|err| err.to_string())
    });
    let command = words.first().copied();
    // Rex starts the pane with this where it shows pictures.
    let command = command.filter(|&word| word != install::PICTURES);
    trace::write(command.unwrap_or("pane"), started);
    report(done)
}

/// Does what `words` ask, and returns what to say about it. `None` when they are for the pane.
fn command(words: &[&str]) -> Option<Result<String, String>> {
    Some(match *words {
        // Commands for the user.
        ["login", client_id] => auth::login(client_id).map(|()| {
            // They may be of another account.
            kept_lists::forget();
            "Logged in.".to_owned()
        }),
        ["setup", "lastfm"] => lastfm::setup(&mut io::stdin().lock()),
        ["lastfm", "off"] => {
            lastfm::off();
            Ok("Scrobbling to Last.fm is off.".to_owned())
        }
        ["setup", "soloist"] => setup::soloist(&mut io::stdin().lock(), None),
        ["setup", "soloist", path] => setup::soloist(&mut io::stdin().lock(), Some(path)),
        ["setup", ref rest @ ..] if rest.len() < 2 => rexkit_block::config_dir()
            .map_err(|err| err.to_string())
            .and_then(|dir| setup::run(&mut io::stdin().lock(), rest.first().copied(), &dir)),
        ["logout"] => {
            auth::logout();
            state::forget();
            Ok(String::new())
        }
        ["doctor"] => Ok(doctor::report(rexkit_block::config_dir().ok().as_deref())),
        ["install"] => rexkit_block::config_dir()
            .map_err(|err| err.to_string())
            .and_then(|dir| install::install(&dir)),
        ["install", dir] => install::install(Path::new(dir)),
        ["pictures", switch @ ("on" | "off")] => cover::set_pictures(switch == "on"),
        ["lyrics", switch @ ("on" | "off")] => lyrics::set_enabled(switch == "on")
            .map(|()| format!("Lyrics are {switch}."))
            .map_err(|err| err.to_string()),
        ["discord", id] => {
            presence::set_app(id).map(|()| "Saved your Discord application.".to_owned())
        }
        ["presence"] => {
            presence::run();
            Ok(String::new())
        }
        ["player", name] => soloist::Player::parse(name)
            .ok_or_else(|| "Choose app or soloist.".to_owned())
            .and_then(soloist::Player::save)
            .map(|()| format!("Music plays with: {name}.")),
        ["soloist", path] => {
            soloist::set_program(path).map(|()| "Saved where Soloist is.".to_owned())
        }
        ["normalize", level @ ("off" | "quiet" | "normal" | "loud" | "auto")] => {
            soloist::set_normalization(level)
                .map(|()| format!("Volume normalization: {level}, from the next Soloist start."))
        }
        ["history", switch @ ("on" | "off")] => {
            settings::update(|settings| settings.history = switch == "on")
                .map(|()| format!("Listening history is {switch}."))
                .map_err(|err| err.to_string())
        }
        ["history", "erase"] => {
            history::erase();
            Ok("Erased the listening history.".to_owned())
        }
        ["recap", ref span @ ..] => match span {
            [] | ["week"] => Ok(recap(7)),
            ["month"] => Ok(recap(30)),
            ["all"] => Ok(recap(0)),
            _ => Err("Choose week, month or all.".to_owned()),
        },
        ["output"] => soloist::output(None),
        ["output", which] => soloist::output(Some(which)),
        ["dj"] => stations::play("dj"),
        ["station"] => Ok(stations::listed()),
        ["station", "add", name, link] => {
            stations::add(name, link).map(|()| format!("Saved {name}."))
        }
        ["station", "remove", name] => stations::remove(name).map(|()| format!("Forgot {name}.")),
        ["station", "play", name] => stations::play(name),
        // Work that the pane starts in the background. Anything else is Rex's.
        _ if background::run(words) => Ok(String::new()),
        _ => return None,
    })
}

/// The recap of the last `days` as lines.
fn recap(days: u64) -> String {
    let lines: Vec<String> = history::recap(days, store::now_ms())
        .into_iter()
        .map(|row| {
            if row.by.is_empty() {
                row.name
            } else {
                format!("  {}  ({})", row.name, row.by)
            }
        })
        .collect();
    lines.join("\n")
}

/// Says how a command went.
fn report(done: Result<String, String>) -> ExitCode {
    match done {
        Ok(success) => {
            if !success.is_empty() {
                println!("{success}");
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn says(words: &[&str]) -> Option<Result<String, String>> {
        command(words)
    }

    #[test]
    fn commands_for_the_user_save_settings() {
        let done = |text: &str| Some(Ok(text.to_owned()));
        assert_eq!(says(&["lyrics", "on"]), done("Lyrics are on."));
        assert!(lyrics::enabled());
        assert_eq!(says(&["lyrics", "off"]), done("Lyrics are off."));
        assert!(!lyrics::enabled());
        assert_eq!(
            says(&["player", "soloist"]),
            done("Music plays with: soloist.")
        );
        assert_eq!(soloist::Player::saved(), soloist::Player::Soloist);
        assert!(says(&["player", "radio"]).is_some_and(|done| done.is_err()));
        assert!(says(&["soloist", "no such file"]).is_some_and(|done| done.is_err()));
        assert!(says(&["normalize", "loud"]).is_some_and(|done| done.is_ok()));
        assert_eq!(says(&["normalize", "max"]), None);
        assert!(says(&["pictures", "off"]).is_some_and(|done| done.is_ok()));
        assert!(!cover::pictures());
        assert!(says(&["pictures", "on"]).is_some_and(|done| done.is_ok()));
        assert!(cover::pictures());
        let dir = testing::dir().join("config");
        assert!(says(&["install", &dir.display().to_string()]).is_some_and(|done| done.is_ok()));
        assert_eq!(says(&["spec"]), None);
        assert_eq!(says(&[install::PICTURES]), None);
    }

    #[test]
    fn logout_keeps_settings_and_removes_the_rest() {
        testing::login();
        let kept = ["lyrics-on", "player.json"];
        let removed = [
            "tokens.json",
            "cover.json",
            "cover.png",
            "info.json",
            "photo.json",
            "photo.png",
            "page.json",
            "page.png",
            "lyrics.json",
            "lyrics-asked.json",
            "queue.json",
            "upnext.json",
            "limits.json",
            "report.123.new",
        ];
        for name in kept.iter().chain(&removed[1..]) {
            assert!(store::write(&store::path(name), &1).is_ok());
        }
        assert_eq!(says(&["logout"]), Some(Ok(String::new())));
        assert!(kept.iter().all(|name| store::path(name).is_file()));
        assert!(!removed.iter().any(|name| store::path(name).exists()));
        assert!(!store::path("refresh.lock").exists());
    }

    #[test]
    fn exit_codes_follow_the_outcome() {
        let code = |done| format!("{:?}", report(done));
        assert_eq!(
            code(Ok("fine".to_owned())),
            format!("{:?}", ExitCode::SUCCESS)
        );
        assert_eq!(
            code(Err("bad".to_owned())),
            format!("{:?}", ExitCode::FAILURE)
        );
    }
}
