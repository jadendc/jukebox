//! The files that the block and its background processes share.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use rexkit_block::process::home_dir;
use serde::{de::DeserializeOwned, Serialize};
use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process,
    time::{SystemTime, UNIX_EPOCH},
};

/// Milliseconds since 1970.
pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| {
            u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
        })
}

/// Where the block's folder is kept: `%APPDATA%` on Windows and `~/.config` elsewhere.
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

/// Writes a file that only this user can read, in one step, so no reader sees half of it.
pub(crate) fn write<T: Serialize>(file: &Path, value: &T) -> io::Result<()> {
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    let partial = file.with_extension(format!("{}.new", process::id()));
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
        .open(&partial)?
        .write_all(&serde_json::to_vec(value)?)?;
    fs::rename(partial, file)
}
