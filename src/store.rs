//! The files that the block and its background processes share.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::sys;
#[cfg(test)]
use crate::testing::dir as base;
#[cfg(not(test))]
use rexkit_block::process::home_dir;
use serde::{de::DeserializeOwned, Serialize};
use sha2::{Digest, Sha256};
#[cfg(not(test))]
use std::env;
use std::{
    fmt::Write as _,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Times to try to put a written file in its place.
const RENAMES: u32 = 5;

/// Holds something new after a background process changed what may show. The block's Lua reads it.
pub(crate) const CHANGED: &str = "changed";
/// Written over and over, without changing what shows. The last three are for other programs, or
/// say that the sharing process is alive.
const UNSEEN: [&str; 7] = [
    "live.json",
    "limits.json",
    "polled.json",
    CHANGED,
    "presence.json",
    "nowplaying.json",
    "nowplaying.txt",
];
/// Set in the pane's own process: its frame already shows what it writes.
static HUSHED: AtomicBool = AtomicBool::new(false);

/// Has `write` say nothing of changes from now on.
pub(crate) fn hush() {
    HUSHED.store(true, Ordering::Relaxed);
}

/// Says that `file` changed, where that may change what shows.
fn tell(file: &Path) {
    let unseen = file
        .file_name()
        .is_some_and(|name| UNSEEN.iter().any(|one| name == *one));
    if unseen || HUSHED.load(Ordering::Relaxed) {
        return;
    }
    let at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let _ = fs::write(
        path(CHANGED),
        format!("{} {}", at.as_nanos(), process::id()),
    );
}

/// The SHA-256 of `bytes` in hexadecimal, to name a file after what it holds.
pub(crate) fn digest(bytes: impl AsRef<[u8]>) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().fold(String::new(), |mut all, byte| {
        let _ = write!(all, "{byte:02x}");
        all
    })
}

/// Milliseconds since 1970.
pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| {
            u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
        })
}

/// Where the block's folder is kept: `%APPDATA%` on Windows and `~/.config` elsewhere.
#[cfg(not(test))]
fn base() -> PathBuf {
    let var = if cfg!(windows) {
        "APPDATA"
    } else {
        "XDG_CONFIG_HOME"
    };
    env::var_os(var)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| home_dir().map(|home| home.join(".config")))
        .unwrap_or_else(env::temp_dir)
}

/// A file in the block's own folder.
pub(crate) fn path(name: &str) -> PathBuf {
    base().join("rexkit-jukebox").join(name)
}

/// Takes over the folder from the block's earlier name, so that the login stays.
pub(crate) fn migrate() {
    let (old, new) = (base().join("rexkit-spotify"), base().join("rexkit-jukebox"));
    if old.is_dir() && !new.exists() {
        let _ = fs::rename(old, new);
    }
}

pub(crate) fn read<T: DeserializeOwned>(file: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(file).ok()?).ok()
}

/// `read` of a file in the block's own folder.
pub(crate) fn load<T: DeserializeOwned>(name: &str) -> Option<T> {
    read(&path(name))
}

/// `write` of a file in the block's own folder.
pub(crate) fn save<T: Serialize>(name: &str, value: &T) -> io::Result<()> {
    write(&path(name), value)
}

pub(crate) fn write<T: Serialize>(file: &Path, value: &T) -> io::Result<()> {
    write_bytes(file, &serde_json::to_vec(value)?)
}

/// Writes a file that only this user can read, in one step, so no reader sees half of it.
pub(crate) fn write_bytes(file: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    let partial = file.with_extension(format!("{}.new", process::id()));
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let written = options
        .open(&partial)
        .and_then(|mut out| out.write_all(bytes))
        .and_then(|()| rename(&partial, file));
    // What is left may hold tokens.
    if written.is_err() {
        let _ = fs::remove_file(partial);
    } else {
        tell(file);
    }
    written
}

/// Windows refuses to replace a file while another process reads it, so tries a few times.
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    for _ in 1..RENAMES {
        if fs::rename(from, to).is_ok() {
            return Ok(());
        }
        sys::sleep(Duration::from_millis(10));
    }
    fs::rename(from, to)
}

/// Removes what processes that were stopped in the middle of a write left behind.
pub(crate) fn remove_partial() {
    let files = fs::read_dir(path("")).into_iter().flatten().flatten();
    for file in files.map(|entry| entry.path()) {
        if file.extension().is_some_and(|end| end == "new") {
            let _ = fs::remove_file(file);
        }
    }
}

/// A file that only one process at a time can make, held until dropped.
pub(crate) struct Lock {
    file: PathBuf,
    /// Written in the file, to tell it from the lock of one who took it over.
    owner: String,
}

impl Lock {
    /// Tries `tries` times, `wait` apart. A lock older than `stale` was left behind by a process
    /// that was stopped.
    pub(crate) fn take(name: &str, stale: Duration, tries: u32, wait: Duration) -> Option<Self> {
        static TAKEN: AtomicU64 = AtomicU64::new(0);
        let file = path(name);
        if let Some(dir) = file.parent() {
            let _ = fs::create_dir_all(dir);
        }
        // No two locks of one process, nor of two that run at once, are alike.
        let count = TAKEN.fetch_add(1, Ordering::Relaxed);
        let owner = format!("{} {count}", process::id());
        for _ in 0..tries {
            let mut options = fs::OpenOptions::new();
            if let Ok(mut made) = options.write(true).create_new(true).open(&file) {
                // Unwritten, the file is left to turn stale, as no drop would know it.
                made.write_all(owner.as_bytes()).ok()?;
                return Some(Self { file, owner });
            }
            let old = fs::metadata(&file)
                .and_then(|data| data.modified())
                .is_ok_and(|at| at.elapsed().is_ok_and(|age| age > stale));
            if old {
                let _ = fs::remove_file(&file);
            }
            sys::sleep(wait);
        }
        None
    }

    /// For the moment it takes to change one of the shared files.
    pub(crate) fn brief(name: &str) -> Option<Self> {
        Self::take(name, Duration::from_secs(2), 300, Duration::from_millis(10))
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        // Another process may have taken it for stale, and hold it now.
        if fs::read_to_string(&self.file).is_ok_and(|owner| owner == self.owner) {
            let _ = fs::remove_file(&self.file);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Files kept under these names by an earlier version must still be found.
    #[test]
    fn a_digest_is_lowercase_hex() {
        assert_eq!(
            digest("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn the_folder_of_the_old_name_is_taken_over() {
        let old = base().join("rexkit-spotify");
        assert!(write(&old.join("tokens.json"), &1).is_ok());
        migrate();
        assert_eq!(read::<u8>(&path("tokens.json")), Some(1));
        assert!(!old.exists());
    }

    #[test]
    fn a_lock_is_held_until_dropped_or_left_behind() {
        let held = Lock::brief("a.lock");
        assert!(held.is_some());
        assert!(Lock::brief("a.lock").is_none());
        // Stale at once.
        assert!(Lock::take("a.lock", Duration::ZERO, 20, Duration::from_millis(1)).is_some());
        drop(held);
        assert!(Lock::brief("a.lock").is_some());
    }

    #[test]
    fn a_lock_that_was_taken_over_stays_with_its_new_holder() {
        let first = Lock::brief("a.lock");
        // Stale at once, so this one takes it over.
        let second = Lock::take("a.lock", Duration::ZERO, 20, Duration::from_millis(1));
        assert!(second.is_some());
        drop(first);
        assert!(Lock::brief("a.lock").is_none());
        drop(second);
        assert!(!path("a.lock").exists());
    }

    #[test]
    fn says_that_a_file_changed_unless_it_shows_nothing() {
        let said = || fs::read_to_string(path(CHANGED)).ok();
        assert!(write(&path("polled.json"), &1).is_ok());
        assert_eq!(said(), None);
        assert!(write(&path("report.json"), &1).is_ok());
        let first = said();
        assert!(first.is_some());
        sys::sleep(Duration::from_millis(2));
        assert!(write(&path("live.json"), &1).is_ok());
        assert_eq!(said(), first);
    }

    #[test]
    fn a_write_that_fails_leaves_nothing_behind() {
        let dir = path("");
        // A folder can't be replaced by a file.
        let taken = dir.join("taken.json");
        assert!(fs::create_dir_all(&taken).is_ok());
        assert!(write(&taken, &1).is_err());
        assert_eq!(fs::read_dir(&dir).map(Iterator::count).ok(), Some(1));
    }
}
