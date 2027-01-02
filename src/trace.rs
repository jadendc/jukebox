//! A line for each run of the program in the file that `JUKEBOX_LOG` names, to count what runs and
//! for how long. Nothing is written without it. Only the first word of a command is kept, as what
//! follows can be a password, an address or what someone searched for.

// Shared with the other modules, as in `store`.
#![allow(clippy::redundant_pub_crate)]

use rexkit_block::Frame;
use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Mutex, OnceLock, PoisonError,
    },
    time::{Duration, Instant},
};

/// What the pane was asked to do in this run.
static OPS: Mutex<Vec<&str>> = Mutex::new(Vec::new());
static BYTES: AtomicUsize = AtomicUsize::new(0);

fn file() -> Option<&'static Path> {
    static FILE: OnceLock<Option<PathBuf>> = OnceLock::new();
    FILE.get_or_init(|| env::var_os("JUKEBOX_LOG").map(PathBuf::from))
        .as_deref()
}

pub(crate) fn op(name: &'static str) {
    if file().is_some() {
        OPS.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(name);
    }
}

/// Counts what a frame takes to send to Rex.
pub(crate) fn frame(frame: &Frame) {
    if file().is_some() {
        BYTES.fetch_add(size(frame), Ordering::Relaxed);
    }
}

fn size(frame: &Frame) -> usize {
    serde_json::to_vec(&frame.ops).map_or(0, |bytes| bytes.len())
}

/// Says that the run of `command` that began at `started` is over.
pub(crate) fn write(command: &str, started: Instant) {
    if let Some(file) = file() {
        let ops = OPS.lock().unwrap_or_else(PoisonError::into_inner);
        append(
            file,
            &line(
                command,
                &ops,
                BYTES.load(Ordering::Relaxed),
                started.elapsed(),
            ),
        );
    }
}

fn line(command: &str, ops: &[&str], bytes: usize, took: Duration) -> String {
    let at = crate::store::now_ms();
    let took = took.as_secs_f64() * 1000.0;
    let line = serde_json::json!(
        { "at": at, "run": command, "ops": ops, "bytes": bytes, "ms": took }
    );
    format!("{line}\n")
}

fn append(file: &Path, line: &str) {
    let open = fs::OpenOptions::new().create(true).append(true).open(file);
    // In one write, so that lines of runs that end together don't mix. A log that can't be written
    // is no reason to fail.
    let _ = open.and_then(|mut log| log.write_all(line.as_bytes()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use rexkit_block::Style;

    #[test]
    fn a_run_is_a_line_of_its_own() {
        let mut drawn = Frame::new(10, 1);
        drawn.print_styled(1, 1, "Hello", Style::plain());
        assert!(size(&drawn) > "Hello".len());
        let path = crate::testing::dir().join("runs.log");
        assert!(fs::create_dir_all(crate::testing::dir()).is_ok());
        for command in ["pane", "login"] {
            append(&path, &line(command, &["key"], 7, Duration::from_millis(2)));
        }
        let text = fs::read_to_string(&path).unwrap_or_default();
        let runs: Vec<serde_json::Value> = text
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect();
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[1]["run"], "login");
        assert_eq!(runs[0]["ops"][0], "key");
        assert_eq!(runs[0]["bytes"], 7);
        assert!(runs[0]["ms"].as_f64().is_some_and(|ms| ms >= 2.0));
    }
}
