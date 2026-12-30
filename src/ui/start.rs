//! What the player offers while nothing plays: to go on with the last song, to pick a device, or to
//! open Liked Songs.

use super::{accent, chrome::accent_fill, line, Spotify};
use crate::{
    api::{Found, Source},
    settings,
};
use rexkit_block::{widgets::width, Frame, Style};

#[derive(Clone, Copy)]
enum Choice {
    Resume,
    Device,
    Liked,
}

const CHOICES: [Choice; 3] = [Choice::Resume, Choice::Device, Choice::Liked];

/// The rows from one choice to the next: with bigger targets, an empty one between.
fn step() -> u16 {
    1 + u16::from(settings::get().big_targets)
}

/// The row of the first choice, under a title at row `title`.
const fn from(title: u16) -> u16 {
    title + 2
}

impl Spotify {
    fn says(&self, choice: Choice) -> String {
        match choice {
            Choice::Resume => self.report.last.as_ref().map_or_else(
                || "Resume".to_owned(),
                |last| format!("Resume {} · {}", last.title, last.artist),
            ),
            Choice::Device => "Pick a device".to_owned(),
            Choice::Liked => "Open Liked Songs".to_owned(),
        }
    }

    /// Draws from the title's row down to `end`, at column `x`.
    pub(super) fn draw_start(&self, frame: &mut Frame, (x, title): (u16, u16), end: u16) {
        let dim = Style::plain().dim();
        let mut text = |y: u16, text: &str, style: Style| {
            if y < end {
                line(frame, x, y, text, style);
            }
        };
        text(title, "Nothing is playing.", Style::plain().bold());
        let mut y = from(title);
        for (at, choice) in CHOICES.into_iter().enumerate() {
            let style = if at == self.screen.start_at {
                accent_fill()
            } else {
                Style::plain().fg(accent())
            };
            text(y, &format!(" {} ", self.says(choice)), style);
            y += step();
        }
        text(y + 1, "/ searches, o opens Spotify.", dim);
    }

    /// Goes on with the song that played last, where it was.
    fn resume_last(&mut self) {
        let Some(last) = self.report.last.clone() else {
            return self.command("play");
        };
        // Only these can be started from a song within them.
        let kept = ["spotify:playlist:", "spotify:album:"];
        let within = if kept.iter().any(|kind| last.context.starts_with(kind)) {
            last.context.clone()
        } else {
            last.album_uri.clone()
        };
        self.show_picked(&Found {
            name: last.title,
            by: last.artist,
            uri: last.uri.clone(),
            duration_ms: last.duration_ms,
            resume_ms: last.progress_ms,
            album: last.album,
            album_uri: last.album_uri,
            image: last.image,
            context: Some(within.clone()),
            ..Found::default()
        });
        let at = last.progress_ms.to_string();
        self.start_playing(&["start", &last.uri, &within, &at]);
    }

    fn choose_start(&mut self, at: usize) {
        match CHOICES.get(at) {
            Some(Choice::Resume) => self.resume_last(),
            Some(Choice::Device) => self.player_key("d"),
            Some(Choice::Liked) => {
                self.screen.trail.clear();
                self.open(Source::Liked);
            }
            None => {}
        }
    }

    /// Takes the keys that choose, while nothing plays. `false` for any other.
    pub(super) fn start_key(&mut self, key: &str) -> bool {
        // A small pane shows none of the choices.
        if self.report.playback.is_some() || self.is_mini(self.size) {
            return false;
        }
        let at = self.screen.start_at.min(CHOICES.len() - 1);
        match key {
            "Up" | "k" => self.screen.start_at = at.saturating_sub(1),
            "Down" | "j" => self.screen.start_at = (at + 1).min(CHOICES.len() - 1),
            "Enter" => self.choose_start(at),
            _ => return false,
        }
        true
    }

    /// Chooses what is at `column` of the player on row `y`, the title being on row `title`.
    pub(super) fn click_start(&mut self, column: u16, y: u16, title: u16) {
        if let Some(row) = y.checked_sub(from(title)) {
            let at = usize::from(row / step());
            let on = |&choice: &Choice| {
                (3..3 + width(&self.says(choice)) + 2).contains(&usize::from(column))
            };
            if CHOICES.get(at).is_some_and(on) {
                self.screen.start_at = at;
                self.choose_start(at);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{api::Playback, state::Report, testing};
    use rexkit_block::{MouseKind, RexBlock};

    fn pane(context: &str) -> Spotify {
        let mut pane = testing::pane();
        Report {
            last: Some(Playback {
                title: "So Long".to_owned(),
                artist: "Ann".to_owned(),
                uri: "spotify:track:t".to_owned(),
                album_uri: "spotify:album:a".to_owned(),
                context: context.to_owned(),
                progress_ms: 5000,
                duration_ms: 100_000,
                ..Playback::default()
            }),
            ..Report::default()
        }
        .save();
        pane.report = Report::load();
        pane
    }

    #[test]
    fn resumes_the_last_song_within_what_it_played_in() {
        for (context, within) in [
            ("spotify:playlist:p", "spotify:playlist:p"),
            ("spotify:user:u:collection", "spotify:album:a"),
        ] {
            let mut pane = pane(context);
            // Each is asked for anew.
            crate::once::forget();
            assert!(testing::screen(&pane).contains("Resume So Long · Ann"));
            pane.on_key(testing::key("Enter"));
            let started = testing::started();
            assert_eq!(
                started.last().map(Vec::as_slice),
                Some(&["start", "spotify:track:t", within, "5000"].map(str::to_owned)[..])
            );
        }
    }

    #[test]
    fn keys_and_clicks_open_the_devices_and_liked_songs() {
        let mut first = pane("");
        for key in ["Down", "Down", "Down", "k", "Enter"] {
            first.on_key(testing::key(key));
        }
        assert_eq!(first.screen.trail, [Source::Devices]);
        let mut second = pane("");
        let row = from(super::super::player::title_row(second.body().1));
        // Right of the cover, on the third.
        let x = crate::cover::COLUMNS + 2 + 5;
        second.on_mouse(testing::mouse(MouseKind::Down, x, row + 2));
        assert_eq!(second.screen.trail, [Source::Liked]);
        let mut third = pane("");
        third.on_mouse(testing::mouse(MouseKind::Down, x, row + 9));
        // Beside a choice, and on the cover.
        third.on_mouse(testing::mouse(MouseKind::Down, x + 40, row + 2));
        third.on_mouse(testing::mouse(MouseKind::Down, 5, row + 2));
        assert_eq!(third.screen.trail, [] as [Source; 0]);
    }

    #[test]
    fn without_a_last_song_it_just_plays() {
        let mut pane = testing::pane();
        pane.on_key(testing::key("Enter"));
        assert_eq!(testing::started(), [["queued"]]);
    }
}
