//! What touches the rest of the computer: other programs, the browser and waiting. Tests get a fake
//! instead (`testing::sys`), so that they never start anything.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

#[cfg(test)]
pub(crate) use crate::testing::sys::{
    interactive, open_url, output, pipe, run_in_background, sleep, spawn, Process,
};
#[cfg(not(test))]
pub(crate) use real::{
    interactive, open_url, output, pipe, run_in_background, sleep, spawn, Process,
};

#[cfg(not(test))]
mod real {
    use std::{
        io::{self, Read, Write},
        path::Path,
        process::{Child, Command, Stdio},
    };

    pub(crate) use std::thread::sleep;

    /// Starts this program again.
    pub(crate) fn run_in_background(words: &[&str]) -> io::Result<()> {
        // For `scripts/replay.py`, whose made-up account must not reach Spotify. Rex only starts
        // the work itself on Windows.
        if std::env::var_os("JUKEBOX_NO_BACKGROUND").is_some() {
            return Ok(());
        }
        rexkit_block::process::run_in_background(words).map(drop)
    }

    /// Opens a page in the default browser, without a shell that would read the `&` in it.
    pub(crate) fn open_url(url: &str) -> io::Result<()> {
        let mut command = if cfg!(windows) {
            let mut command = Command::new("rundll32");
            command.arg("url.dll,FileProtocolHandler");
            command
        } else if cfg!(target_os = "macos") {
            Command::new("open")
        } else {
            Command::new("xdg-open")
        };
        command
            .arg(url)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(drop)
    }

    fn command(program: &Path, args: &[&str]) -> Command {
        let mut command = Command::new(program);
        command
            .args(args)
            .stdin(Stdio::null())
            .stderr(Stdio::null());
        // No console window.
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
        command
    }

    /// Runs a program to its end. Returns whether it succeeded, and what it printed.
    pub(crate) fn output(program: &Path, args: &[&str]) -> io::Result<(bool, Vec<u8>)> {
        let output = command(program, args).output()?;
        Ok((output.status.success(), output.stdout))
    }

    /// Runs a program to its end with `input` on its standard input. Returns whether it succeeded.
    pub(crate) fn pipe(program: &Path, args: &[&str], input: &[u8]) -> io::Result<bool> {
        let mut child = command(program, args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()?;
        // Closed after writing, so that the program sees the end.
        let written = child.stdin.take().map(|mut stdin| stdin.write_all(input));
        let status = child.wait()?;
        written.transpose()?;
        Ok(status.success())
    }

    /// Runs a program that talks with the user in this terminal. Returns whether it succeeded.
    pub(crate) fn interactive(program: &Path, args: &[&str]) -> io::Result<bool> {
        Ok(Command::new(program).args(args).status()?.success())
    }

    /// A program that is still running.
    pub(crate) struct Process(Child);

    /// Starts a program. With `listen`, what it prints can be read.
    pub(crate) fn spawn(program: &Path, args: &[&str], listen: bool) -> io::Result<Process> {
        let out = if listen {
            Stdio::piped()
        } else {
            Stdio::null()
        };
        command(program, args).stdout(out).spawn().map(Process)
    }

    impl Process {
        /// The exit code and a description, once it has ended.
        pub(crate) fn ended(&mut self) -> Option<(Option<i32>, String)> {
            let status = self.0.try_wait().ok().flatten()?;
            Some((status.code(), status.to_string()))
        }

        pub(crate) fn stdout(&mut self) -> Option<Box<dyn Read + Send>> {
            let out = self.0.stdout.take()?;
            Some(Box::new(out))
        }

        pub(crate) fn kill(&mut self) {
            let _ = self.0.kill();
        }

        pub(crate) fn wait(&mut self) {
            let _ = self.0.wait();
        }
    }
}
