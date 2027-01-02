//! Says what plays to other programs, when the user asks: to Discord as rich presence, and in files
//! that anything can read, such as a stream overlay or a status bar.
//!
//! Discord drops a status when its connection closes, and each run of Jukebox is short, so one
//! background process stays while there is something to say.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{
    api::Playback,
    auth, settings,
    state::Report,
    store::{self, now_ms},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    io::{self, Read, Write},
    thread,
    time::Duration,
};

/// Time between looks at what plays.
const EVERY: Duration = Duration::from_millis(if cfg!(test) { 1 } else { 5000 });
/// A process that hasn't said that it is there for this long is gone.
const STALE_MS: u64 = 15_000;
/// It ends after this long with nothing to say.
const IDLE_MS: u64 = if cfg!(test) { 20 } else { 10 * 60_000 };
/// A song this far past its end, with no news, no longer plays: the pane was closed.
const LATE_MS: u64 = 15_000;
/// Where the song began moves by less than this from one look to the next.
const DRIFT_MS: u64 = 3000;
/// Discord's answers are short.
const LONGEST: u32 = 65_536;

/// What is shared, and how.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
// Each is a switch of its own.
#[allow(clippy::struct_excessive_bools)]
pub(crate) struct Share {
    pub(crate) discord: bool,
    /// The user's own Discord application, whose name the status carries.
    pub(crate) app: String,
    pub(crate) file: bool,
    pub(crate) album: bool,
    pub(crate) cover: bool,
    pub(crate) time: bool,
    pub(crate) link: bool,
    pub(crate) paused: bool,
}

impl Default for Share {
    fn default() -> Self {
        Self {
            discord: false,
            app: String::new(),
            file: false,
            album: true,
            cover: true,
            time: true,
            link: true,
            paused: false,
        }
    }
}

impl Share {
    pub(crate) const fn on(&self) -> bool {
        self.discord || self.file
    }
}

/// What the background process says of itself.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Status {
    at_ms: u64,
    pub(crate) problem: Option<String>,
}

impl Status {
    pub(crate) fn load() -> Self {
        store::load("presence.json").unwrap_or_default()
    }

    pub(crate) fn running(&self) -> bool {
        now_ms() < self.at_ms.saturating_add(STALE_MS)
    }
}

/// Keeps the user's Discord application ID.
pub(crate) fn set_app(id: &str) -> Result<(), String> {
    if !(15..=22).contains(&id.len()) || !id.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("A Discord application ID is a number of about 19 digits.".to_owned());
    }
    settings::update(|settings| id.clone_into(&mut settings.share.app))
        .map_err(|err| err.to_string())
}

/// What plays, unless nothing does or the news is too old to tell.
fn now_playing(report: &Report, share: &Share, now: u64) -> Option<(Playback, u64)> {
    let song = report.playback.clone()?;
    let at = report.progress_ms(now);
    let over = report.fetched_at_ms + song.duration_ms.saturating_sub(song.progress_ms) + LATE_MS;
    let shown = if song.playing {
        now < over
    } else {
        share.paused && now < report.fetched_at_ms + IDLE_MS
    };
    (shown && !song.title.is_empty()).then_some((song, at))
}

/// Discord takes from 2 to 128 characters.
fn fit(text: &str) -> String {
    let mut fitted: String = text.chars().take(128).collect();
    while fitted.chars().count() < 2 {
        fitted.push(' ');
    }
    fitted
}

/// The page of the song, from a URI such as `spotify:track:id`.
fn link(uri: &str) -> Option<String> {
    let (kind, id) = uri.strip_prefix("spotify:")?.split_once(':')?;
    let page = matches!(kind, "track" | "episode") && id.bytes().all(|b| b.is_ascii_alphanumeric());
    page.then(|| format!("https://open.spotify.com/{kind}/{id}"))
}

/// The status of Discord for `song`, `at` milliseconds into it. 2 is "Listening to".
fn activity(song: &Playback, at: u64, share: &Share, now: u64) -> Value {
    let paused = if song.playing { "" } else { " (paused)" };
    // Discord heads the status with the name, so the song is named there and not again below.
    let mut activity = json!({
        "type": 2,
        "name": fit(&song.title),
        "details": fit(&song.artist),
        "state": format!("via Jukebox in Rex{paused}"),
    });
    if share.time && song.playing {
        let start = now.saturating_sub(at);
        activity["timestamps"] = json!({ "start": start, "end": start + song.duration_ms });
    }
    let image = if song.image.is_empty() {
        &song.thumb
    } else {
        &song.image
    };
    if share.cover && image.starts_with("https://") {
        activity["assets"] = json!({ "large_image": image });
        if share.album && !song.album.is_empty() {
            activity["assets"]["large_text"] = json!(fit(&song.album));
        }
    } else if share.album && !song.album.is_empty() {
        activity["details"] = json!(fit(&format!("{} · {}", song.artist, song.album)));
    }
    if let Some(url) = link(&song.uri).filter(|_| share.link) {
        activity["buttons"] = json!([{ "label": "Play on Spotify", "url": url }]);
    }
    activity
}

/// Writes `nowplaying.json` and `nowplaying.txt`, both empty when nothing plays.
fn write_files(song: Option<&(Playback, u64)>, share: &Share) {
    let (text, data) = song.map_or_else(
        || (String::new(), json!({})),
        |(song, _)| {
            let mut data = json!({
                "title": song.title,
                "artist": song.artist,
                "playing": song.playing,
                "duration_ms": song.duration_ms,
            });
            if share.album {
                data["album"] = json!(song.album);
            }
            if share.cover {
                data["cover"] = json!(song.image);
            }
            if share.link {
                data["url"] = json!(link(&song.uri));
            }
            (format!("{} - {}", song.artist, song.title), data)
        },
    );
    keep_file("nowplaying.txt", text.as_bytes());
    if let Ok(data) = serde_json::to_vec(&data) {
        keep_file("nowplaying.json", &data);
    }
}

/// Writes only what differs, as this is looked at every few seconds.
fn keep_file(name: &str, bytes: &[u8]) {
    let path = store::path(name);
    if fs::read(&path).ok().as_deref() != Some(bytes) {
        let _ = store::write_bytes(&path, bytes);
    }
}

trait Pipe: Read + Write {}
impl<T: Read + Write> Pipe for T {}

/// Why no socket of Discord could be opened.
fn unreachable(refused: bool) -> io::Error {
    io::Error::other(if refused {
        "Discord runs as administrator. Quit it, then start it normally."
    } else {
        "Discord isn't open."
    })
}

/// Discord's local socket, on the computer that it runs on.
#[cfg(not(test))]
fn open() -> io::Result<Box<dyn Pipe>> {
    let mut refused = false;
    let found = (0..10).find_map(|number| {
        #[cfg(windows)]
        let pipe = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(format!(r"\\.\pipe\discord-ipc-{number}"));
        #[cfg(unix)]
        let pipe = {
            let dirs = ["XDG_RUNTIME_DIR", "TMPDIR"];
            let dir = dirs.iter().find_map(|name| std::env::var(name).ok());
            let dir = dir.unwrap_or_else(|| "/tmp".to_owned());
            std::os::unix::net::UnixStream::connect(format!("{dir}/discord-ipc-{number}"))
        };
        refused |= matches!(&pipe, Err(err) if err.kind() == io::ErrorKind::PermissionDenied);
        pipe.ok().map(|pipe| Box::new(pipe) as Box<dyn Pipe>)
    });
    found.ok_or_else(|| unreachable(refused))
}

#[cfg(test)]
fn open() -> io::Result<Box<dyn Pipe>> {
    tests::open().ok_or_else(|| unreachable(false))
}

/// Sends one frame, and reads Discord's answer to it.
fn exchange(pipe: &mut dyn Pipe, op: u32, data: &Value) -> io::Result<Value> {
    let data = data.to_string();
    let length = u32::try_from(data.len()).map_err(io::Error::other)?;
    let mut frame = op.to_le_bytes().to_vec();
    frame.extend(length.to_le_bytes());
    frame.extend(data.as_bytes());
    pipe.write_all(&frame)?;
    pipe.flush()?;
    let mut head = [0; 8];
    pipe.read_exact(&mut head)?;
    let length = u32::from_le_bytes([head[4], head[5], head[6], head[7]]).min(LONGEST);
    let mut body = vec![0; length as usize];
    pipe.read_exact(&mut body)?;
    let answer: Value = serde_json::from_slice(&body).unwrap_or_default();
    // It closes with the reason.
    if head[0] == 2 {
        let why = answer["message"].as_str().unwrap_or("no reason given");
        return Err(io::Error::other(format!("Discord said: {why}")));
    }
    Ok(answer)
}

/// The connection to Discord, and what it was last told.
#[derive(Default)]
struct Discord {
    pipe: Option<Box<dyn Pipe>>,
    app: String,
    told: Value,
}

impl Discord {
    /// Tells Discord the status, or with `null` takes it away, when that is news.
    fn tell(&mut self, app: &str, activity: Value) -> io::Result<()> {
        if self.app != app {
            *self = Self {
                app: app.to_owned(),
                ..Self::default()
            };
        }
        if same(&self.told, &activity) {
            return Ok(());
        }
        let mut pipe = if let Some(pipe) = self.pipe.take() {
            pipe
        } else {
            let mut pipe = open()?;
            exchange(&mut *pipe, 0, &json!({ "v": 1, "client_id": app }))?;
            pipe
        };
        let set = json!({
            "cmd": "SET_ACTIVITY",
            "args": { "pid": std::process::id(), "activity": activity },
            "nonce": now_ms().to_string(),
        });
        let answer = exchange(&mut *pipe, 1, &set)?;
        // A connection that failed is dropped, and made again.
        self.pipe = Some(pipe);
        self.told = activity;
        match answer["data"]["message"].as_str() {
            Some(why) if answer["evt"] == "ERROR" => {
                Err(io::Error::other(format!("Discord said: {why}")))
            }
            _ => Ok(()),
        }
    }
}

/// Whether two statuses differ only in a start that drifted.
fn same(one: &Value, other: &Value) -> bool {
    let start = |status: &Value| status["timestamps"]["start"].as_u64();
    let rest = |status: &Value| {
        let mut status = status.clone();
        if let Some(status) = status.as_object_mut() {
            status.remove("timestamps");
        }
        status
    };
    let near = match (start(one), start(other)) {
        (Some(one), Some(other)) => one.abs_diff(other) < DRIFT_MS,
        (one, other) => one == other,
    };
    near && rest(one) == rest(other)
}

/// One look: says what plays. Returns whether there was something to say.
fn step(discord: &mut Discord, share: &Share) -> bool {
    let now = now_ms();
    let song = now_playing(&Report::load(), share, now);
    if share.file {
        write_files(song.as_ref(), share);
    } else if fs::metadata(store::path("nowplaying.txt")).is_ok_and(|file| file.len() > 0) {
        // Just turned off: what was written last would stay as the song that plays.
        write_files(None, share);
    }
    let mut problem = None;
    if share.discord && share.app.is_empty() {
        problem = Some("No Discord application ID yet.".to_owned());
    } else if share.discord || discord.pipe.is_some() {
        let shown = song.as_ref().filter(|_| share.discord);
        let activity = shown.map_or(Value::Null, |(song, at)| activity(song, *at, share, now));
        // With nothing to show and nothing shown, Discord is left alone.
        if discord.pipe.is_some() || !activity.is_null() {
            problem = discord
                .tell(&share.app, activity)
                .err()
                .map(|err| err.to_string());
        }
    }
    let _ = store::save(
        "presence.json",
        &Status {
            at_ms: now,
            problem,
        },
    );
    song.is_some()
}

/// Runs until sharing is turned off, or nothing has played for a while.
pub(crate) fn run() {
    if Status::load().running() {
        return;
    }
    let mut discord = Discord::default();
    let mut busy_ms = now_ms();
    loop {
        // Read anew each time, as the pane changes them.
        let share = settings::read().share;
        if !share.on() || !auth::logged_in() || now_ms() > busy_ms + IDLE_MS {
            break;
        }
        if step(&mut discord, &share) {
            busy_ms = now_ms();
        }
        thread::sleep(EVERY);
    }
    let share = settings::read().share;
    if discord.pipe.is_some() {
        let _ = discord.tell(&share.app, Value::Null);
    }
    write_files(None, &share);
    let _ = fs::remove_file(store::path("presence.json"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use std::{cell::RefCell, rc::Rc};

    /// What was sent to Discord, and what it is to answer.
    #[derive(Default)]
    struct Fake {
        sent: Vec<(u32, Value)>,
        answers: Vec<(u32, Value)>,
        closed: bool,
    }

    thread_local! {
        static DISCORD: RefCell<Option<Rc<RefCell<Fake>>>> = const { RefCell::new(None) };
    }

    struct End(Rc<RefCell<Fake>>, Vec<u8>);

    impl Write for End {
        fn write(&mut self, frame: &[u8]) -> io::Result<usize> {
            let mut fake = self.0.borrow_mut();
            if fake.closed {
                return Err(io::Error::other("closed"));
            }
            let op = u32::from(frame[0]);
            fake.sent.push((op, serde_json::from_slice(&frame[8..])?));
            let (op, answer) = fake.answers.pop().unwrap_or_else(|| (1, json!({})));
            let answer = answer.to_string();
            self.1 = op.to_le_bytes().to_vec();
            self.1
                .extend(u32::try_from(answer.len()).unwrap_or(0).to_le_bytes());
            self.1.extend(answer.as_bytes());
            Ok(frame.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Read for End {
        fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
            let count = into.len().min(self.1.len());
            into[..count].copy_from_slice(&self.1[..count]);
            self.1.drain(..count);
            Ok(count)
        }
    }

    pub(super) fn open() -> Option<Box<dyn Pipe>> {
        let fake = DISCORD.with_borrow(Clone::clone)?;
        Some(Box::new(End(fake, Vec::new())))
    }

    #[test]
    fn a_refused_socket_is_told_apart_from_none() {
        assert!(unreachable(true).to_string().contains("administrator"));
        assert_eq!(unreachable(false).to_string(), "Discord isn't open.");
    }

    fn discord() -> Rc<RefCell<Fake>> {
        let fake = Rc::<RefCell<Fake>>::default();
        DISCORD.set(Some(Rc::clone(&fake)));
        fake
    }

    fn playing(playing: bool) {
        Report {
            playback: Some(Playback {
                uri: "spotify:track:abc1".to_owned(),
                title: "T".to_owned(),
                artist: "Artist".to_owned(),
                album: "Album".to_owned(),
                image: "https://i.scdn.co/image/x".to_owned(),
                duration_ms: 200_000,
                playing,
                ..Playback::default()
            }),
            fetched_at_ms: now_ms(),
            ..Report::default()
        }
        .save();
    }

    fn share() -> Share {
        Share {
            discord: true,
            app: "1234567890123456789".to_owned(),
            file: true,
            ..Share::default()
        }
    }

    #[test]
    fn discord_is_told_once_and_the_status_taken_away() {
        let fake = discord();
        playing(true);
        let mut connection = Discord::default();
        assert!(step(&mut connection, &share()));
        assert!(step(&mut connection, &share()));
        // The hello, and one status.
        assert_eq!(fake.borrow().sent.len(), 2);
        let status = fake.borrow().sent[1].1["args"]["activity"].clone();
        assert_eq!(
            (&status["type"], &status["name"], &status["details"]),
            (&json!(2), &json!("T "), &json!("Artist"))
        );
        assert_eq!(status["state"], "via Jukebox in Rex");
        assert_eq!(status["assets"]["large_text"], "Album");
        assert_eq!(
            status["buttons"][0]["url"],
            "https://open.spotify.com/track/abc1"
        );
        assert!(status["timestamps"]["end"].is_u64());
        playing(false);
        assert!(!step(&mut connection, &share()));
        assert!(fake.borrow().sent[2].1["args"]["activity"].is_null());
        assert!(Status::load().running() && Status::load().problem.is_none());
    }

    #[test]
    fn what_has_not_changed_is_not_written_again_and_wakes_no_pane() {
        let _fake = discord();
        playing(true);
        let mut connection = Discord::default();
        step(&mut connection, &share());
        let changed = || fs::read_to_string(store::path(store::CHANGED)).unwrap_or_default();
        let (before, data) = (changed(), store::path("nowplaying.json"));
        let past = std::time::SystemTime::UNIX_EPOCH;
        let file = fs::File::options().write(true).open(&data);
        assert!(file.and_then(|file| file.set_modified(past)).is_ok());
        step(&mut connection, &share());
        assert_eq!(changed(), before);
        let written = fs::metadata(&data).and_then(|data| data.modified());
        assert_eq!(written.ok(), Some(past));
        assert!(Status::load().running());
    }

    #[test]
    fn files_that_are_turned_off_are_emptied() {
        let _fake = discord();
        playing(true);
        let written = || fs::read_to_string(store::path("nowplaying.txt")).unwrap_or_default();
        let mut connection = Discord::default();
        step(&mut connection, &share());
        assert_ne!(written(), "");
        let off = Share {
            file: false,
            ..share()
        };
        step(&mut connection, &off);
        assert_eq!(written(), "");
    }

    #[test]
    fn says_only_what_was_chosen() {
        playing(false);
        let chosen = Share {
            album: true,
            cover: false,
            link: false,
            paused: true,
            ..share()
        };
        // Timed from when it was saved: a paused song is shown for only 20 ms under test.
        let report = Report::load();
        let now = report.fetched_at_ms;
        let (song, at) = now_playing(&report, &chosen, now).unwrap_or_default();
        let status = activity(&song, at, &chosen, now);
        assert_eq!(status["details"], "Artist · Album");
        assert_eq!(status["state"], "via Jukebox in Rex (paused)");
        assert!(status["assets"].is_null() && status["buttons"].is_null());
        assert!(status["timestamps"].is_null());
        write_files(Some(&(song, at)), &chosen);
        let text = fs::read_to_string(store::path("nowplaying.txt")).unwrap_or_default();
        assert_eq!(text, "Artist - T");
        let data: Value = store::load("nowplaying.json").unwrap_or_default();
        assert!(data["cover"].is_null() && data["url"].is_null());
        assert_eq!(data["album"], "Album");
    }

    #[test]
    fn a_song_past_its_end_no_longer_plays() {
        playing(true);
        let late = now_ms() + 200_000 + LATE_MS + 1000;
        assert!(now_playing(&Report::load(), &share(), late).is_none());
    }

    #[test]
    fn says_why_discord_could_not_be_told() {
        playing(true);
        let problem = |share: &Share, connection: &mut Discord| {
            step(connection, share);
            Status::load().problem.unwrap_or_default()
        };
        DISCORD.set(None);
        assert_eq!(
            problem(&share(), &mut Discord::default()),
            "Discord isn't open."
        );
        let fake = discord();
        fake.borrow_mut().answers = vec![(2, json!({ "message": "Invalid Client ID" }))];
        let said = problem(&share(), &mut Discord::default());
        assert_eq!(said, "Discord said: Invalid Client ID");
        fake.borrow_mut().answers = vec![
            (1, json!({ "evt": "ERROR", "data": { "message": "no" } })),
            (1, json!({})),
        ];
        assert_eq!(
            problem(&share(), &mut Discord::default()),
            "Discord said: no"
        );
        fake.borrow_mut().closed = true;
        assert_eq!(problem(&share(), &mut Discord::default()), "closed");
        let none = Share {
            app: String::new(),
            ..share()
        };
        assert!(problem(&none, &mut Discord::default()).contains("application ID"));
    }

    #[test]
    fn keeps_an_application_id() {
        assert!(set_app("abc").is_err());
        assert!(set_app("1234567890123456789").is_ok());
        assert_eq!(settings::get().share.app, "1234567890123456789");
    }

    #[test]
    fn runs_while_there_is_something_to_say() {
        testing::login();
        let fake = discord();
        playing(false);
        assert!(settings::update(|settings| settings.share = share()).is_ok());
        run();
        // Nothing played, so it ended without a word.
        assert_eq!(fake.borrow().sent, []);
        assert!(!Status::load().running());
        // Another is there already.
        let here = Status {
            at_ms: now_ms(),
            problem: None,
        };
        assert!(store::save("presence.json", &here).is_ok());
        run();
        assert!(Status::load().running());
    }
}
