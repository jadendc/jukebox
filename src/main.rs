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
mod auth;
mod background;
mod cover;
mod live;
mod lyrics;
mod soloist;
mod state;
mod store;
mod ui;

use rexkit_block::BlockLuaOptions;
use std::{env, process::ExitCode, time::Duration};

fn main() -> ExitCode {
    store::migrate();
    let args: Vec<String> = env::args().skip(1).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words[..] {
        // Commands for the user.
        ["login", client_id] => report(auth::login(client_id), "Logged in."),
        ["logout"] => {
            auth::logout();
            state::forget();
            ExitCode::SUCCESS
        }
        ["lyrics", switch @ ("on" | "off")] => {
            let done = lyrics::set_enabled(switch == "on").map_err(|err| err.to_string());
            report(done, &format!("Lyrics are {switch}."))
        }
        ["player", name] => {
            let done = soloist::Player::parse(name)
                .ok_or_else(|| "Choose app or soloist.".to_owned())
                .and_then(soloist::Player::save);
            report(done, &format!("Music plays with: {name}."))
        }
        ["soloist", path] => report(soloist::set_program(path), "Saved where Soloist is."),
        // Work that the pane starts in the background. Anything else is Rex's.
        _ if background::run(&words) => ExitCode::SUCCESS,
        _ => {
            let options = BlockLuaOptions::default().tick_interval(Duration::from_secs(1));
            let done = rexkit_block::run(ui::Spotify::load(), &options);
            report(done.map_err(|err| err.to_string()), "")
        }
    }
}

/// Says how a command went.
fn report(done: Result<(), String>, success: &str) -> ExitCode {
    match done {
        Ok(()) => {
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
