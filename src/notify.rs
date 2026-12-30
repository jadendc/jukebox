//! A notification of the computer's own, for the song that just started. Rex has none for blocks.
//!
//! Song names are anyone's text, so no shell or script ever has them as code: Windows reads them
//! from standard input, and the others get them as arguments of their own.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{api::clean, state::Report, sys};
use std::{env, path::Path};

/// A toast, under `PowerShell`'s own name, as Windows shows none for a program it doesn't know. The
/// two lines of standard input only ever become the text of nodes.
const TOAST: &str = "[Console]::InputEncoding=[Text.Encoding]::UTF8\n\
$title=[Console]::In.ReadLine();$body=[Console]::In.ReadLine()\n\
$null=[Windows.UI.Notifications.ToastNotificationManager,Windows.UI.Notifications,ContentType=WindowsRuntime]\n\
$xml=[Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02)\n\
$text=$xml.GetElementsByTagName('text')\n\
$null=$text.Item(0).AppendChild($xml.CreateTextNode($title))\n\
$null=$text.Item(1).AppendChild($xml.CreateTextNode($body))\n\
$app='{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell\\v1.0\\powershell.exe'\n\
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($app).Show([Windows.UI.Notifications.ToastNotification]::new($xml))";

/// The program that shows `title` over `body`, its arguments, and what goes on its standard input.
fn command(os: &str, title: &str, body: &str) -> (&'static str, Vec<String>, String) {
    let (title, body) = (clean(title), clean(body));
    let words = |words: &[&str]| words.iter().map(ToString::to_string).collect();
    match os {
        "windows" => (
            "powershell",
            words(&["-NoProfile", "-NonInteractive", "-Command", TOAST]),
            format!("{title}\n{body}\n"),
        ),
        "macos" => (
            "osascript",
            words(&[
                "-e",
                "on run argv",
                "-e",
                "display notification (item 2 of argv) with title (item 1 of argv)",
                "-e",
                "end run",
                "--",
                &title,
                &body,
            ]),
            String::new(),
        ),
        _ => {
            // Some notification services read the body as markup.
            let body = body
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            (
                "notify-send",
                words(&["--app-name=Jukebox", "--", &title, &body]),
                String::new(),
            )
        }
    }
}

/// Shows the song that plays. Runs in the background.
pub(crate) fn song() {
    let Some(now) = Report::load().playback else {
        return;
    };
    let (program, args, input) = command(env::consts::OS, &now.title, &now.artist);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    // Without a way to show it, there is nothing to say about it.
    let _ = sys::pipe(Path::new(program), &args, input.as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{api::Playback, testing};

    const NASTY: &str = "a'; rm -rf / \"$(boom)\"\n<b>&";

    #[test]
    fn song_text_is_never_code() {
        let (program, args, input) = command("windows", NASTY, "Ann");
        assert_eq!((program, args[3].as_str()), ("powershell", TOAST));
        assert_eq!(input.lines().count(), 2);
        assert!(input.starts_with("a'; rm -rf / \"$(boom)\"<b>&\n"));
        let (program, args, input) = command("macos", NASTY, "Ann");
        assert_eq!((program, input.as_str()), ("osascript", ""));
        assert!(args[..7].iter().all(|arg| !arg.contains("boom")));
        assert!(args[7].contains("$(boom)"));
        let (program, args, _) = command("linux", "-t", "<b>&");
        assert_eq!(program, "notify-send");
        assert_eq!(args[1..], ["--", "-t", "&lt;b&gt;&amp;"]);
    }

    #[test]
    fn shows_the_song_that_plays() {
        song();
        assert_eq!(testing::ran().len(), 0);
        Report {
            playback: Some(Playback {
                title: "So Long".to_owned(),
                ..Playback::default()
            }),
            ..Report::default()
        }
        .save();
        song();
        assert_eq!(testing::ran().len(), 1);
    }
}
