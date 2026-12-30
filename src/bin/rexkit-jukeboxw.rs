//! The program that Rex runs. It is as `rexkit-jukebox`, but on Windows it has no console.

#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() -> std::process::ExitCode {
    rexkit_jukebox::run()
}
