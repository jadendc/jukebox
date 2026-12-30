//! The Spotify app and the clipboard of this computer.
//!
//! Only `spotify:kind:id` URIs of letters and digits leave here, and no shell ever reads them.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{
    cover, info,
    state::{Listing, Report},
    store, sys,
};
use serde::{Deserialize, Serialize};
use std::{env, io, path::Path};

const WEB: &str = "https://open.spotify.com";

/// What `detect` found.
#[derive(Serialize, Deserialize)]
struct App {
    installed: bool,
}

fn app() -> Option<App> {
    store::read(&store::path("app.json"))
}

/// The program that knows whether the app is here, and its arguments.
fn probe(os: &str) -> (&'static str, &'static [&'static str]) {
    match os {
        "windows" => ("reg", &["query", r"HKCR\spotify"]),
        // `open -Ra` would also answer, but it brings up Finder.
        "macos" => (
            "mdfind",
            &["kMDItemCFBundleIdentifier == 'com.spotify.client'"],
        ),
        _ => (
            "xdg-mime",
            &["query", "default", "x-scheme-handler/spotify"],
        ),
    }
}

/// Looks for the Spotify app, and writes `app.json`. Runs in the background.
pub(crate) fn detect() {
    let os = env::consts::OS;
    let (program, args) = probe(os);
    let installed = sys::output(Path::new(program), args).is_ok_and(|(success, stdout)| {
        // All but `reg` succeed without finding anything.
        success && (os == "windows" || !stdout.trim_ascii().is_empty())
    });
    let _ = store::write(&store::path("app.json"), &App { installed });
}

/// Whether `detect` found the app. `None` until it has said anything.
pub(crate) fn found() -> Option<bool> {
    app().map(|app| app.installed)
}

/// The kind and ID of a `spotify:kind:id` URI. `None` for anything else.
fn parts(uri: &str) -> Option<(&str, &str)> {
    let word = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric());
    let (kind, id) = uri.strip_prefix("spotify:")?.split_once(':')?;
    (word(kind) && word(id)).then_some((kind, id))
}

/// The `https://open.spotify.com/...` link for a `spotify:kind:id` URI.
pub(crate) fn link(uri: &str) -> Option<String> {
    parts(uri).map(|(kind, id)| format!("{WEB}/{kind}/{id}"))
}

/// Opens `uri` in the app, or else on the web. Anything but a safe URI opens Spotify itself.
pub(crate) fn open(uri: &str, installed: bool) -> io::Result<()> {
    let web = link(uri);
    if installed {
        let app = if web.is_some() { uri } else { "spotify:" };
        if sys::open_url(app).is_ok() {
            return Ok(());
        }
    }
    sys::open_url(web.as_deref().unwrap_or(WEB))
}

/// The programs that take text for the clipboard, the first to try first.
fn clipboards(os: &str) -> &'static [(&'static str, &'static [&'static str])] {
    match os {
        "windows" => &[("clip", &[])],
        "macos" => &[("pbcopy", &[])],
        _ => &[("wl-copy", &[]), ("xclip", &["-selection", "clipboard"])],
    }
}

/// Whether `url` is a page of Spotify's, or an article, with nothing odd in it.
pub(crate) fn safe(url: &str) -> bool {
    // Titles of articles have brackets, commas and such. No shell reads them.
    let plain = |rest: &str| {
        rest.bytes()
            .all(|b| b.is_ascii_graphic() && !br#""<>\^`{|}"#.contains(&b))
    };
    let after = |host: &str| url.strip_prefix(host);
    after(WEB)
        .filter(|rest| rest.starts_with('/'))
        .or_else(|| after(info::WIKIPEDIA))
        .is_some_and(plain)
}

/// Opens a link in the browser, and says so where that fails. Runs in the background. Rex is
/// asked first, as it opens on the computer that the pane is shown on.
pub(crate) fn browse(url: &str) {
    let rex = || sys::output(Path::new("rex"), &["open", url]).is_ok_and(|(done, _)| done);
    if safe(url) && (rex() || sys::open_url(url).is_ok()) {
        return;
    }
    Report::update(|report| {
        report.note = Some("Couldn't open the link. Press y to copy it.".to_owned());
    });
}

/// The programs that put the JPEG at `path` on the clipboard, and whether each takes its bytes on
/// standard input.
fn image_clipboards(os: &str, path: &str) -> Vec<(&'static str, Vec<String>, bool)> {
    let words = |words: &[&str]| words.iter().map(ToString::to_string).collect();
    match os {
        "windows" => {
            // Quoted so that PowerShell reads nothing in the path.
            let script = format!(
                "Add-Type -A System.Windows.Forms,System.Drawing; \
                 [Windows.Forms.Clipboard]::SetImage([Drawing.Image]::FromFile('{}'))",
                path.replace('\'', "''")
            );
            let args = words(&["-NoProfile", "-STA", "-Command", &script]);
            vec![("powershell", args, false)]
        }
        "macos" => {
            let path = path.replace('\\', "\\\\").replace('"', "\\\"");
            let script =
                format!("set the clipboard to (read POSIX file \"{path}\" as JPEG picture)");
            vec![("osascript", words(&["-e", &script]), false)]
        }
        _ => vec![
            ("wl-copy", words(&["--type", "image/jpeg"]), true),
            (
                "xclip",
                words(&["-selection", "clipboard", "-t", "image/jpeg", "-i"]),
                true,
            ),
        ],
    }
}

/// Puts the picture at `url`, as Spotify serves it, on the clipboard. Runs in the background.
pub(crate) fn copy_image(url: &str) {
    let path = store::path("copy.jpg");
    let jpeg = cover::download(url).filter(|jpeg| std::fs::write(&path, jpeg).is_ok());
    let copied = jpeg.is_some_and(|jpeg| {
        let programs = image_clipboards(env::consts::OS, &path.to_string_lossy());
        programs.iter().any(|(program, args, piped)| {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            let done = if *piped {
                sys::pipe(Path::new(program), &args, &jpeg)
            } else {
                sys::output(Path::new(program), &args).map(|(success, _)| success)
            };
            done.is_ok_and(|success| success)
        })
    });
    said(if copied {
        "Cover copied.".to_owned()
    } else {
        "Couldn't copy the cover here. Copy its link instead.".to_owned()
    });
}

/// Says it under the player and under a list.
fn said(note: String) {
    Report::update(|report| report.note = Some(note.clone()));
    Listing::update(|listing| listing.note = Some(note));
}

/// Puts `url` on the clipboard, and says how it went. Runs in the background.
pub(crate) fn copy(url: &str) {
    if !safe(url) {
        return;
    }
    let copied = put(clipboards(env::consts::OS), url);
    // Without a clipboard, the link can still be read off the pane.
    let note = if copied {
        "Link copied.".to_owned()
    } else {
        format!("Copy failed: {url}")
    };
    said(note);
}

/// Whether one of `programs` took `text` for the clipboard.
fn put(programs: &[(&str, &[&str])], text: &str) -> bool {
    programs.iter().any(|&(program, args)| {
        sys::pipe(Path::new(program), args, text.as_bytes()).is_ok_and(|success| success)
    })
}

/// The programs for text that may have any letters. Windows' `clip` would garble them.
fn text_clipboards(os: &str, text: &str) -> &'static [(&'static str, &'static [&'static str])] {
    const UTF8: &str = "[Console]::InputEncoding=[Text.Encoding]::UTF8; \
                        Set-Clipboard -Value ([Console]::In.ReadToEnd())";
    if os == "windows" && !text.is_ascii() {
        &[(
            "powershell",
            &["-NoProfile", "-NonInteractive", "-Command", UTF8],
        )]
    } else {
        clipboards(os)
    }
}

/// Puts "Artist - Song" and its link on the clipboard. Runs in the background.
pub(crate) fn copy_song(song: &str, url: &str) {
    if !safe(url) {
        return;
    }
    let text = format!("{} {url}", crate::api::clean(song));
    let copied = put(text_clipboards(env::consts::OS, &text), &text);
    said(if copied {
        "Song and link copied.".to_owned()
    } else {
        format!("Copy failed: {url}")
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    #[test]
    fn copies_a_song_with_its_link() {
        testing::program_says(true, "");
        copy_song("Beyoncé - Halo", &format!("{WEB}/track/1"));
        assert_eq!(testing::piped(), [format!("Beyoncé - Halo {WEB}/track/1")]);
        assert_eq!(
            Report::load().note.as_deref(),
            Some("Song and link copied.")
        );
        // No program takes it.
        copy_song("Ann - One", &format!("{WEB}/track/1"));
        assert!(Report::load()
            .note
            .is_some_and(|note| note.starts_with("Copy failed")));
        copy_song("Ann - One", "https://example.com/");
        assert_eq!(
            testing::piped().len(),
            if cfg!(any(windows, target_os = "macos")) {
                2
            } else {
                3
            }
        );
        assert_eq!(text_clipboards("windows", "é")[0].0, "powershell");
        assert_eq!(text_clipboards("windows", "e")[0].0, "clip");
    }

    #[test]
    fn copies_a_picture_with_what_each_system_has() {
        let path = r"C:\x's\copy.jpg";
        let windows = image_clipboards("windows", path);
        assert!(windows[0].1[3].contains(r"FromFile('C:\x''s\copy.jpg')"));
        assert!(image_clipboards("macos", path)[0].1[1].contains(r"C:\\x's\\copy.jpg"));
        assert_eq!(image_clipboards("linux", path).len(), 2);
        testing::login();
        testing::reply(200, "jpeg");
        testing::program_says(true, "");
        copy_image("https://i.scdn.co/image/x");
        assert_eq!(Report::load().note.as_deref(), Some("Cover copied."));
        copy_image("https://example.org/x");
        assert!(Report::load()
            .note
            .is_some_and(|note| note.starts_with("Couldn't")));
    }

    #[test]
    fn links_only_to_safe_uris() {
        assert_eq!(
            link("spotify:track:aB1").as_deref(),
            Some("https://open.spotify.com/track/aB1")
        );
        for bad in [
            "",
            "spotify:track:",
            "spotify::a",
            "spotify:track:a&b",
            "spotify:tr/ck:a",
            "spotify:user:a:collection",
            "file:track:a",
        ] {
            assert_eq!(link(bad), None, "{bad}");
        }
    }

    #[test]
    fn finds_the_app_with_the_program_of_each_system() {
        assert_eq!(probe("windows").0, "reg");
        assert_eq!(probe("macos").0, "mdfind");
        assert_eq!(probe("linux").0, "xdg-mime");
        assert_eq!(found(), None);
        testing::program_says(true, "spotify.desktop");
        detect();
        assert_eq!(found(), Some(true));
        testing::program_says(false, "");
        detect();
        assert_eq!(found(), Some(false));
        assert_eq!(testing::ran()[0][0], probe(env::consts::OS).0);
    }

    #[test]
    fn opens_the_app_or_the_web() {
        assert!(open("spotify:track:1", false).is_ok());
        assert!(open("junk & more", false).is_ok());
        assert!(open("spotify:track:1", true).is_ok());
        assert!(open("", true).is_ok());
        assert_eq!(
            testing::opened(),
            [
                "https://open.spotify.com/track/1",
                WEB,
                "spotify:track:1",
                "spotify:",
            ]
        );
        testing::break_starting();
        assert!(open("spotify:track:1", true).is_err());
    }

    #[test]
    fn copies_through_the_clipboard_program_or_shows_the_link() {
        assert_eq!(clipboards("windows")[0].0, "clip");
        assert_eq!(clipboards("macos")[0].0, "pbcopy");
        assert_eq!(clipboards("linux")[1].0, "xclip");
        let url = "https://open.spotify.com/track/1";
        testing::program_says(true, "");
        copy(url);
        assert_eq!(testing::piped(), [url]);
        assert_eq!(Report::load().note.as_deref(), Some("Link copied."));
        assert_eq!(Listing::load().note.as_deref(), Some("Link copied."));
        testing::break_starting();
        copy(url);
        let failed = format!("Copy failed: {url}");
        assert_eq!(Report::load().note, Some(failed));
    }

    #[test]
    fn copies_nothing_but_links_to_spotify() {
        copy("https://example.com/");
        copy("https://open.spotify.com/a b");
        assert_eq!(testing::piped(), Vec::<String>::new());
    }
}

#[cfg(test)]
mod link_tests {
    use super::*;
    use crate::testing;

    #[test]
    fn opens_through_rex_or_else_the_desktop_and_says_when_neither_can() {
        let url = "https://en.wikipedia.org/wiki/Yes_(band),_or_%22no%22";
        testing::program_says(true, "");
        browse(url);
        assert_eq!(testing::ran(), [["rex", "open", url]]);
        assert_eq!(testing::opened(), Vec::<String>::new());
        testing::program_says(false, "");
        browse(url);
        assert_eq!(testing::opened(), [url]);
        assert!(Report::load().note.is_none());
        testing::break_starting();
        browse(url);
        assert!(Report::load()
            .note
            .is_some_and(|note| note.contains("y to copy")));
        for odd in [
            "https://open.spotify.com.example.org/x",
            "https://example.org/",
            "file:///c:/x",
            "https://en.wikipedia.org/wiki/a b",
        ] {
            assert!(!safe(odd), "{odd}");
        }
    }
}
