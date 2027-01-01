//! Helpers for tests. Every test runs on a thread of its own, and all that is faked here belongs to
//! that thread, so tests don't see each other, the user's files, the network or other programs.
//!
//! ```ignore
//! let mut pane = testing::pane();                     // logged in, with an empty folder
//! testing::reply(200, r#"{"devices":[]}"#);           // Spotify's next answer
//! pane.on_key(testing::key("d"));                     // press a key
//! assert_eq!(testing::started(), [["list", "\"Devices\"", "0"]]);
//! background::run(&["poll"]);                         // do a background process's work here
//! assert_eq!(testing::requests()[0].method, "GET");
//! assert!(testing::screen(&pane).contains("Devices"));
//! ```
//!
//! A request without a queued answer fails as if there were no network.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]
// Not every helper has a test yet.
#![allow(dead_code)]

use crate::{store, ui::Spotify};
use rexkit_block::{Frame, KeyEvent, MouseEvent, MouseKind, RexBlock};
use serde_json::{json, Value};
use std::{cell::RefCell, collections::VecDeque, env, fs, io, path::PathBuf, process, thread};

/// A request that was sent.
#[derive(Debug, Clone)]
pub(crate) struct Request {
    pub(crate) method: String,
    pub(crate) url: String,
    /// The `Authorization` header.
    pub(crate) authorization: Option<String>,
    /// The `User-Agent` header.
    pub(crate) agent: Option<String>,
    /// The JSON body of a request to the Web API.
    pub(crate) body: Option<Value>,
}

#[derive(Default)]
struct Fake {
    /// Whole HTTP responses, or `None` for a failure to connect.
    replies: VecDeque<Option<String>>,
    requests: Vec<Request>,
    /// What was started in the background.
    started: Vec<Vec<String>>,
    opened: Vec<String>,
    /// Every other program that was run, with its path first.
    ran: Vec<Vec<String>>,
    outputs: VecDeque<(bool, String)>,
    /// What was written to the standard input of programs.
    piped: Vec<String>,
    processes: VecDeque<sys::Process>,
    /// Makes starting anything fail.
    broken: bool,
    /// Run while the next request is in flight.
    during: Option<Box<dyn FnOnce()>>,
}

/// The folder that stands in for the block's own. Removed when the test's thread ends.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let name = thread::current().name().unwrap_or("test").replace(':', "-");
        // No folder is shared: removing one that another test creates in fails on Windows.
        let dir = env::temp_dir().join(format!("rexkit-jukebox-test-{}-{name}", process::id()));
        let _ = fs::remove_dir_all(&dir);
        Self(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

thread_local! {
    static FAKE: RefCell<Fake> = RefCell::default();
    static FOLDER: Folder = Folder::new();
    /// Set on a thread made by `elsewhere`: the folder of the test that made it.
    static SHARED: RefCell<Option<PathBuf>> = RefCell::default();
}

fn fake<T>(with: impl FnOnce(&mut Fake) -> T) -> T {
    FAKE.with_borrow_mut(with)
}

/// Where `store::path` puts files under test.
pub(crate) fn dir() -> PathBuf {
    SHARED
        .with_borrow(Clone::clone)
        .unwrap_or_else(|| FOLDER.with(|folder| folder.0.clone()))
}

/// Runs `work` on another thread, as another process would: it shares this test's folder, its
/// sleeps are real, so that it can wait for a lock, and the rest of its fakes are its own.
pub(crate) fn elsewhere<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> thread::JoinHandle<T> {
    let shared = dir();
    thread::spawn(move || {
        SHARED.set(Some(shared));
        work()
    })
}

/// Runs `during` while the next request is in flight.
pub(crate) fn while_sending(during: impl FnOnce() + 'static) {
    fake(|fake| fake.during = Some(Box::new(during)));
}

/// Saves tokens that are good for a long time: the access token is `token`.
pub(crate) fn login() {
    let tokens = json!({ "client_id": "client", "access_token": "token",
        "refresh_token": "refresh", "expires_at_ms": u64::MAX });
    let _ = store::save("tokens.json", &tokens);
}

/// Turns on what is off until chosen, as Jukebox doesn't back it.
pub(crate) fn allow() {
    let turned = crate::settings::update(|set| {
        set.dj = true;
        set.stations = true;
        set.scrobble = true;
    });
    assert!(turned.is_ok());
}

/// The key hints are off unless chosen.
pub(crate) fn hints() {
    assert!(crate::settings::update(|set| set.key_hints = true).is_ok());
}

/// A logged-in pane, as Rex starts it.
pub(crate) fn pane() -> Spotify {
    login();
    // Looked for already, so that a tick doesn't start the search.
    let _ = store::save("app.json", &json!({ "installed": false }));
    Spotify::load()
}

pub(crate) fn key(key: &str) -> KeyEvent {
    KeyEvent {
        key: key.to_owned(),
        ctrl: false,
        alt: false,
        shift: false,
    }
}

pub(crate) const fn mouse(kind: MouseKind, x: u16, y: u16) -> MouseEvent {
    MouseEvent {
        x,
        y,
        kind,
        button: None,
    }
}

/// The text that the pane draws at 80 by 24, a line for each thing printed.
pub(crate) fn screen(pane: &Spotify) -> String {
    screen_of(pane, 80, 24)
}

/// The same for a pane of another size.
pub(crate) fn text_of(op: &rexkit_block::DrawOp) -> String {
    op.spans.iter().map(|span| span.text.as_str()).collect()
}

/// What the pane draws, as the lines of a screen.
pub(crate) fn screen_of(pane: &Spotify, columns: u16, rows: u16) -> String {
    let mut frame = Frame::new(columns, rows);
    pane.render(&mut frame);
    let line = |op: &rexkit_block::DrawOp| op.spans.iter().map(|span| span.text.as_str()).collect();
    let lines: Vec<String> = frame.ops.iter().map(line).collect();
    lines.join("\n")
}

/// Queues an answer. `headers` are lines such as `Retry-After: 7`.
pub(crate) fn reply_with(status: u16, headers: &[&str], body: &str) {
    let headers = headers
        .iter()
        .fold(String::new(), |all, one| all + one + "\r\n");
    let response = format!("HTTP/1.1 {status} Fake\r\n{headers}\r\n{body}");
    fake(|fake| fake.replies.push_back(Some(response)));
}

/// Queues an answer.
pub(crate) fn reply(status: u16, body: &str) {
    reply_with(status, &[], body);
}

/// Queues a failure to connect.
pub(crate) fn reply_nothing() {
    fake(|fake| fake.replies.push_back(None));
}

/// The requests sent so far.
pub(crate) fn requests() -> Vec<Request> {
    fake(|fake| fake.requests.clone())
}

/// The middleware that answers in place of the network.
// The signature is ureq's.
#[allow(clippy::result_large_err, clippy::needless_pass_by_value)]
pub(crate) fn http(
    request: ureq::Request,
    _: ureq::MiddlewareNext<'_>,
) -> Result<ureq::Response, ureq::Error> {
    // Taken out first, because it may use the fakes itself.
    if let Some(during) = fake(|fake| fake.during.take()) {
        during();
    }
    let reply = fake(|fake| {
        fake.requests.push(Request {
            method: request.method().to_owned(),
            url: request.url().to_owned(),
            authorization: request.header("Authorization").map(str::to_owned),
            agent: request.header("User-Agent").map(str::to_owned),
            body: None,
        });
        fake.replies.pop_front().flatten()
    });
    reply.map_or_else(
        || Err(io::Error::other("no network").into()),
        |response| response.parse(),
    )
}

/// Notes the body of the request that is about to be sent.
pub(crate) fn sending(body: &Value) {
    // The request itself isn't recorded yet.
    let at = fake(|fake| fake.requests.len());
    BODY.with_borrow_mut(|bodies| bodies.push((at, body.clone())));
}

thread_local! {
    static BODY: RefCell<Vec<(usize, Value)>> = RefCell::default();
}

/// The body of the request at `index` of `requests`.
pub(crate) fn body(index: usize) -> Option<Value> {
    BODY.with_borrow(|bodies| {
        bodies
            .iter()
            .find(|(at, _)| *at == index)
            .map(|(_, body)| body.clone())
    })
}

/// What was started in the background.
pub(crate) fn started() -> Vec<Vec<String>> {
    fake(|fake| fake.started.clone())
}

/// The pages opened in the browser.
pub(crate) fn opened() -> Vec<String> {
    fake(|fake| fake.opened.clone())
}

/// The other programs that were run, each with its path and then its arguments.
pub(crate) fn ran() -> Vec<Vec<String>> {
    fake(|fake| fake.ran.clone())
}

/// What programs got on their standard input.
pub(crate) fn piped() -> Vec<String> {
    fake(|fake| fake.piped.clone())
}

/// What the next program that is run to its end prints.
pub(crate) fn program_says(success: bool, stdout: &str) {
    fake(|fake| fake.outputs.push_back((success, stdout.to_owned())));
}

/// The next program that is started. It has ended already if there is an `exit` code.
pub(crate) fn next_process(exit: Option<i32>, stdout: &str) {
    let process = sys::Process {
        exit,
        stdout: Some(stdout.to_owned()),
    };
    fake(|fake| fake.processes.push_back(process));
}

/// Makes it fail to start a process or the browser.
pub(crate) fn break_starting() {
    fake(|fake| fake.broken = true);
}

/// Stands in for `crate::sys`.
pub(crate) mod sys {
    use super::{fake, Fake, SHARED};
    use std::{
        io::{self, Read},
        path::Path,
        thread,
        time::Duration,
    };

    /// No test waits, except on a thread made by `elsewhere`.
    pub(crate) fn sleep(time: Duration) {
        if SHARED.with_borrow(Option::is_some) {
            thread::sleep(time);
        } else {
            thread::yield_now();
        }
    }

    fn check(fake: &Fake) -> io::Result<()> {
        if fake.broken {
            return Err(io::Error::other("can't start"));
        }
        Ok(())
    }

    fn owned(words: &[&str]) -> Vec<String> {
        words.iter().map(ToString::to_string).collect()
    }

    pub(crate) fn run_in_background(words: &[&str]) -> io::Result<()> {
        fake(|fake| {
            check(fake)?;
            fake.started.push(owned(words));
            Ok(())
        })
    }

    pub(crate) fn open_url(url: &str) -> io::Result<()> {
        fake(|fake| {
            check(fake)?;
            fake.opened.push(url.to_owned());
            Ok(())
        })
    }

    fn note(fake: &mut Fake, program: &Path, args: &[&str]) {
        let mut ran = vec![program.display().to_string()];
        ran.extend(owned(args));
        fake.ran.push(ran);
    }

    pub(crate) fn output(program: &Path, args: &[&str]) -> io::Result<(bool, Vec<u8>)> {
        fake(|fake| {
            check(fake)?;
            note(fake, program, args);
            let (success, stdout) = fake.outputs.pop_front().unwrap_or_default();
            Ok((success, stdout.into_bytes()))
        })
    }

    /// Succeeds as `program_says`, which has no output here.
    pub(crate) fn interactive(program: &Path, args: &[&str]) -> io::Result<bool> {
        fake(|fake| {
            check(fake)?;
            note(fake, program, args);
            Ok(fake.outputs.pop_front().unwrap_or_default().0)
        })
    }

    /// Succeeds as `program_says`, which has no output here.
    pub(crate) fn pipe(program: &Path, args: &[&str], input: &[u8]) -> io::Result<bool> {
        fake(|fake| {
            check(fake)?;
            note(fake, program, args);
            fake.piped.push(String::from_utf8_lossy(input).into_owned());
            Ok(fake.outputs.pop_front().unwrap_or_default().0)
        })
    }

    #[derive(Debug)]
    pub(crate) struct Process {
        pub(super) exit: Option<i32>,
        pub(super) stdout: Option<String>,
    }

    pub(crate) fn spawn(program: &Path, args: &[&str], _listen: bool) -> io::Result<Process> {
        fake(|fake| {
            check(fake)?;
            note(fake, program, args);
            fake.processes
                .pop_front()
                .ok_or_else(|| io::Error::other("no fake process"))
        })
    }

    impl Process {
        pub(crate) fn ended(&mut self) -> Option<(Option<i32>, String)> {
            self.exit
                .map(|code| (Some(code), format!("exit code: {code}")))
        }

        pub(crate) fn stdout(&mut self) -> Option<Box<dyn Read + Send>> {
            let out = self.stdout.take()?;
            Some(Box::new(io::Cursor::new(out.into_bytes())))
        }

        pub(crate) fn kill(&mut self) {
            self.exit.get_or_insert(1);
        }

        pub(crate) fn wait(&mut self) {
            self.exit.get_or_insert(0);
        }
    }
}
