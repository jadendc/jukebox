//! What tells the user how things go: short confirmations, dots while waiting, another try after
//! an error, and notice that what shows is old.

use rexkit_block::{KeyEvent, MouseEvent, MouseKind};

use super::{Mode, Spotify, View};
use crate::{
    sleep,
    state::{Listing, Report},
    store::now_ms,
};

/// What shows is called old after this long without an answer.
const OLD_MS: u64 = 30_000;
/// The time for each dot. Not a part of a second, so that looks a second apart differ.
const DOT_MS: u64 = 350;
/// The row of what a list says about itself.
const STATUS_ROW: u16 = 4;

/// `word` with one to three dots that move each time it is drawn. As wide every time.
pub(super) fn waiting(word: &str) -> String {
    super::wake::animated();
    let dots = usize::try_from(now_ms() / DOT_MS % 3).unwrap_or(0) + 1;
    format!("{word}{:<3}", ".".repeat(dots))
}

/// What a list with a problem says in place of its keys.
pub(super) const fn retry_hint(listing: &Listing) -> &'static str {
    if listing.stale {
        "rows from before · r or click the message: try again"
    } else {
        "r or click the message: try again · ? help"
    }
}

impl Spotify {
    /// Says shortly what was just done, where the view says such things.
    pub(super) fn say(&mut self, text: impl Into<String>) {
        let text = text.into();
        // A pane too small for the list shows the player's note.
        if self.screen.view == View::List && !self.is_mini(self.size) {
            self.update_listing(|listing| listing.note = Some(text));
        } else {
            self.report = Report::update(|report| report.note = Some(text));
        }
    }

    /// Says what the sleep timer was set to.
    pub(super) fn say_sleep(&mut self) {
        let minutes = sleep::minutes_left(now_ms()).map(|minutes| format!("in {minutes} min"));
        let end = || sleep::ending(now_ms()).map(|end| format!("at the end of this {end}"));
        let says = minutes.or_else(end).map_or_else(
            || "Sleep timer off.".to_owned(),
            |when| format!("Pausing {when}."),
        );
        self.say(says);
    }

    /// How long Spotify has asked to be left alone, when that is long enough to tell.
    pub(super) fn limited(&self) -> Option<String> {
        let left = self.report.wait_until_ms.saturating_sub(now_ms()) / 60_000;
        let time = match (left / 60, left % 60) {
            (0, 0) => return None,
            (0, minutes) => format!("{minutes} min"),
            (hours, minutes) => format!("{hours} h {minutes} min"),
        };
        Some(format!(
            "Spotify limits requests: queue and lists back in {time}."
        ))
    }

    /// What just happened, or else what went wrong, with what can be done about that.
    pub(super) fn said(&self) -> Option<String> {
        let report = &self.report;
        if let Some(note) = &report.note {
            return Some(note.clone());
        }
        if let Some(limited) = self.limited() {
            return Some(limited);
        }
        let problem = report.problem.as_ref()?;
        if report.failures == 0 {
            return Some(problem.clone());
        }
        let age = now_ms().saturating_sub(report.fetched_at_ms);
        let old = if report.fetched_at_ms > 0 && age >= OLD_MS {
            match age / 60_000 {
                0 => " · shown as of under a minute ago".to_owned(),
                minutes => format!(" · shown as of {minutes} min ago"),
            }
        } else {
            String::new()
        };
        Some(format!("{problem}{old} · r retries"))
    }

    /// Asks what plays again. The problem goes until the answer is here.
    pub(super) fn retry_playing(&mut self) {
        self.report = Report::update(|report| report.problem = None);
        self.command("poll");
    }

    /// Loads again what failed: the next page, or else the whole list.
    fn retry_list(&mut self) {
        let listing = self.listing();
        match (&listing.source, listing.next) {
            (Some(source), Some(next)) if !listing.stale && !listing.rows.is_empty() => {
                self.update_listing(|listing| listing.problem = None);
                self.load_rows(source, next);
            }
            _ => {
                // Another try has to reach Spotify.
                crate::kept_lists::expire();
                self.load_top();
            }
        }
    }

    fn can_retry_list(&self) -> bool {
        let browsing = matches!(self.screen.mode, Mode::Browse);
        browsing && !self.screen.trail.is_empty() && self.listing().problem.is_some()
    }

    /// Takes `r` in a list that has a problem.
    pub(super) fn retry_key(&mut self, event: &KeyEvent) -> bool {
        let takes = event.key == "r" && !event.ctrl && !event.alt && self.can_retry_list();
        if takes {
            self.retry_list();
        }
        takes
    }

    /// Takes a click on the problem of a list.
    pub(super) fn click_retry(&mut self, event: &MouseEvent) -> bool {
        let takes = event.kind == MouseKind::Down && event.y == STATUS_ROW && self.can_retry_list();
        if takes {
            self.retry_list();
        }
        takes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        api::{Found, Source},
        testing,
    };
    use rexkit_block::RexBlock;

    #[test]
    fn dots_keep_their_width() {
        let text = waiting("loading");
        assert_eq!(text.len(), "loading...".len());
        assert!(text.starts_with("loading."));
    }

    fn failed(rows: usize, next: Option<u32>) -> Spotify {
        let mut pane = testing::pane();
        pane.open(Source::Liked);
        Listing::update(|listing| {
            listing.loading = false;
            listing.rows = vec![Found::default(); rows];
            listing.next = next;
            listing.problem = Some("No answer.".to_owned());
        });
        pane
    }

    /// The offset of the rows that were asked for last, and how often any were.
    fn asked() -> (String, usize) {
        let all = testing::started();
        let last = all.last().map(|words| words[2].clone());
        (last.unwrap_or_default(), all.len())
    }

    #[test]
    fn a_list_that_failed_is_asked_for_again() {
        let mut pane = failed(0, None);
        assert!(testing::screen(&pane).contains("try again"));
        let (_, before) = asked();
        pane.on_key(testing::key("r"));
        assert_eq!(asked(), ("0".to_owned(), before + 1));
        // The next page, by a click.
        let mut pane = failed(3, Some(3));
        pane.on_mouse(testing::mouse(MouseKind::Down, 5, STATUS_ROW));
        assert_eq!(asked().0, "3");
        assert_eq!(Listing::load().problem, None);
        // Without a problem, `r` asks for nothing.
        let (_, before) = asked();
        pane.on_key(testing::key("r"));
        assert_eq!(asked().1, before);
    }

    #[test]
    fn a_click_on_what_went_wrong_asks_again() {
        let mut pane = testing::pane();
        pane.on_resize(80, 30);
        pane.report.problem = Some("Offline.".to_owned());
        pane.report.failures = 1;
        let mut frame = rexkit_block::Frame::new(80, 30);
        pane.render(&mut frame);
        let says =
            |op: &&rexkit_block::DrawOp| op.spans.iter().any(|s| s.text.contains("r retries"));
        let y = frame.ops.iter().find(says).map_or(0, |op| op.y);
        pane.on_mouse(testing::mouse(MouseKind::Down, 40, y));
        assert_eq!(testing::started(), [["poll"]]);
    }

    #[test]
    fn says_how_long_spotify_asked_to_wait() {
        let mut pane = testing::pane();
        pane.report.wait_until_ms = now_ms() + 30_000;
        assert_eq!(pane.limited(), None);
        pane.report.wait_until_ms = now_ms() + 5 * 60_000 + 500;
        assert!(pane.said().is_some_and(|s| s.contains("back in 5 min")));
        pane.report.wait_until_ms = now_ms() + 330 * 60_000 + 500;
        assert!(pane
            .said()
            .is_some_and(|s| s.contains("back in 5 h 30 min")));
    }

    #[test]
    fn says_that_what_shows_is_old_and_how_to_try_again() {
        let mut pane = testing::pane();
        pane.report.problem = Some("Offline.".to_owned());
        assert_eq!(pane.said().as_deref(), Some("Offline."));
        pane.report.failures = 2;
        assert_eq!(pane.said().as_deref(), Some("Offline. · r retries"));
        pane.report.fetched_at_ms = now_ms() - 40_000;
        assert!(pane
            .said()
            .is_some_and(|s| s.contains("under a minute ago")));
        pane.report.fetched_at_ms = now_ms() - 200_000;
        assert!(pane.said().is_some_and(|s| s.contains("as of 3 min ago")));
        pane.retry_playing();
        assert_eq!(pane.report.problem, None);
        assert_eq!(testing::started(), [["poll"]]);
    }
}
