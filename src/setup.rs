//! `rexkit-jukebox setup`: asks for what is missing and does the rest. The Soloist key is typed
//! into Soloist itself, so it never passes through this program.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{auth, install, kept_lists, soloist, sys};
use std::{
    io::{self, BufRead, Write},
    path::Path,
};

/// Asks `question` and returns the answer, empty at the end of the input. Quotes are dropped,
/// which a file that was dragged into the terminal has around it.
fn ask(input: &mut dyn BufRead, question: &str) -> Result<String, String> {
    print!("{question} ");
    io::stdout().flush().map_err(|err| err.to_string())?;
    let mut answer = String::new();
    input
        .read_line(&mut answer)
        .map_err(|err| err.to_string())?;
    Ok(answer.trim().trim_matches(['"', '\'']).to_owned())
}

fn login(input: &mut dyn BufRead, client_id: Option<&str>) -> Result<(), String> {
    if client_id.is_none() && auth::logged_in() {
        println!("Already logged in.");
        return Ok(());
    }
    let client_id = if let Some(id) = client_id {
        id.to_owned()
    } else {
        println!(
            "Create a Spotify app at https://developer.spotify.com/dashboard for the Web API,\n\
             with the redirect URI http://127.0.0.1:8888/callback"
        );
        ask(input, "Its Client ID (not the secret):")?
    };
    if client_id.is_empty() {
        return Err("No Client ID, so nothing was set up.".to_owned());
    }
    auth::login(&client_id)?;
    // They may be of another account.
    kept_lists::forget();
    println!("Logged in.");
    Ok(())
}

/// Sets up Soloist from `path`, or else from where it is already, or is said to be.
pub(crate) fn soloist(input: &mut dyn BufRead, path: Option<&str>) -> Result<String, String> {
    match path {
        Some(path) => soloist::set_program(path)?,
        None if soloist::installed() == Some(true) => {}
        None => {
            println!(
                "Soloist plays on this computer: \
                 https://developer.spotify.com/personal/documentation/soloist"
            );
            let path = ask(input, "Path to Soloist (enter to skip):")?;
            if path.is_empty() {
                return Ok("Soloist skipped. Later: rexkit-jukebox setup soloist".to_owned());
            }
            soloist::set_program(&path)?;
        }
    }
    let answer = ask(input, "Save your Soloist API key now? [Y/n]")?;
    if !answer.to_lowercase().starts_with('n') {
        let program = soloist::program().map_err(|err| err.to_string())?;
        let saved = sys::interactive(&program, &["setup-api-key"]);
        if !saved.map_err(|err| err.to_string())? {
            return Err(
                "Soloist didn't save the key. Run: rexkit-jukebox setup soloist".to_owned(),
            );
        }
    }
    soloist::Player::Soloist.save()?;
    Ok("Music plays with Soloist.".to_owned())
}

/// Logs in, installs the block in `config_dir`, and offers Soloist.
pub(crate) fn run(
    input: &mut dyn BufRead,
    client_id: Option<&str>,
    config_dir: &Path,
) -> Result<String, String> {
    login(input, client_id)?;
    println!("{}", install::install(config_dir)?);
    let reloaded =
        sys::output(Path::new("rex"), &["config", "reload"]).is_ok_and(|(success, _)| success);
    if !reloaded {
        println!("Rex didn't reload. Run: rex config reload");
    }
    // Where Soloist is known but doesn't play, an earlier try may have stopped half way. It may
    // also have been chosen so, which is why the answer is no unless typed.
    let wanted = match soloist::installed() {
        Some(true) if soloist::Player::saved() == soloist::Player::App => {
            let answer = ask(input, "Set up Soloist to play on this computer? [y/N]")?;
            answer.to_lowercase().starts_with('y')
        }
        Some(true) => false,
        _ => true,
    };
    if wanted {
        println!("{}", soloist(input, None)?);
    }
    Ok("Done. Open it with: rex block new dev.rexkit.jukebox.player".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use std::io::Cursor;

    fn typed(text: &str) -> Cursor<Vec<u8>> {
        Cursor::new(text.as_bytes().to_vec())
    }

    /// A file to stand for the program.
    fn program() -> String {
        assert!(std::fs::create_dir_all(testing::dir()).is_ok());
        let file = testing::dir().join("soloist-program");
        assert!(std::fs::write(&file, "").is_ok());
        file.display().to_string()
    }

    #[test]
    fn needs_a_client_id() {
        let done = run(&mut typed("\n"), None, &testing::dir());
        assert!(done.is_err_and(|err| err.contains("Client ID")));
    }

    #[test]
    fn installs_and_leaves_soloist_out() {
        testing::login();
        testing::program_says(false, "");
        let config = testing::dir().join("config");
        let done = run(&mut typed("\n"), None, &config);
        assert!(done.is_ok_and(|said| said.starts_with("Done.")));
        assert!(config.join("rexkit_jukebox").join("block.lua").is_file());
        assert_eq!(testing::ran().len(), 1);
        assert_eq!(soloist::Player::saved(), soloist::Player::App);
    }

    #[test]
    fn offers_soloist_again_where_it_does_not_play_yet() {
        testing::login();
        assert!(soloist::set_program(&program()).is_ok());
        let config = testing::dir().join("config");
        // Left as it is, unless asked for.
        testing::program_says(false, "");
        assert!(run(&mut typed("\n"), None, &config).is_ok());
        assert_eq!(soloist::Player::saved(), soloist::Player::App);
        testing::program_says(false, "");
        testing::program_says(true, "");
        assert!(run(&mut typed("y\ny\n"), None, &config).is_ok());
        assert_eq!(soloist::Player::saved(), soloist::Player::Soloist);
    }

    #[test]
    fn has_soloist_ask_for_its_key() {
        testing::program_says(true, "");
        let dragged = format!("\"{}\"\n\n", program());
        assert!(soloist(&mut typed(&dragged), None).is_ok());
        assert_eq!(soloist::Player::saved(), soloist::Player::Soloist);
        let ran = testing::ran();
        assert_eq!(
            ran.last()
                .and_then(|words| words.last())
                .map(String::as_str),
            Some("setup-api-key")
        );
    }

    #[test]
    fn says_when_the_key_was_not_saved_and_can_leave_it() {
        testing::program_says(false, "");
        let path = program();
        assert!(soloist(&mut typed("y\n"), Some(&path)).is_err());
        assert_eq!(soloist::Player::saved(), soloist::Player::App);
        // Known already, and the key left alone.
        assert!(soloist(&mut typed("n\n"), None).is_ok());
        assert_eq!(testing::ran().len(), 1);
    }
}
