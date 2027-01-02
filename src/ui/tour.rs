//! The first-run tour: a few screens over a pane that was just opened, until it is seen once. Esc
//! skips all of it, for those who know their way already.

use super::{
    accent,
    chrome::{accent_fill, clicked, quiet_fill},
    line, Spotify,
};
use crate::settings;
use rexkit_block::{Frame, MouseEvent, MouseKind, Style};

/// Each screen: its heading, then each key with what it does.
type Page = (&'static str, &'static [(&'static str, &'static str)]);
const PAGES: [Page; 3] = [
    (
        "Welcome to Jukebox",
        &[
            ("", "It controls Spotify, on any device."),
            ("space", "play or pause"),
            ("n  p", "next, previous"),
            ("/  b", "search, your library"),
        ],
    ),
    (
        "Get around",
        &[
            ("q  h", "queue, history"),
            ("d", "choose where it plays"),
            (".", "actions for the song"),
            ("mouse", "right click for actions"),
            ("esc", "go back"),
        ],
    ),
    (
        "Make it yours",
        &[
            ("?", "every key"),
            (",", "settings: themes and more"),
            ("z", "sleep timer"),
            ("l", "lyrics"),
        ],
    ),
];
/// Where what a key does starts.
const ABOUT: u16 = 11;

/// The buttons, on the last line that has room for them.
const fn buttons(page: usize) -> [(u16, &'static str, bool); 2] {
    let next = if page + 1 < PAGES.len() {
        " next "
    } else {
        " done "
    };
    [(3, next, true), (11, " skip ", false)]
}

fn buttons_row(height: u16) -> u16 {
    let below = PAGES.iter().map(|page| page.1.len()).max().unwrap_or(0);
    // No page is near the limits of `u16`.
    let under = 4 + u16::try_from(below).unwrap_or(0);
    under.min(height.saturating_sub(1)).max(1)
}

impl Spotify {
    pub(super) fn draw_tour(&self, frame: &mut Frame) {
        let at = self.screen.tour.unwrap_or(0).min(PAGES.len() - 1);
        let (heading, keys) = PAGES[at];
        let row = buttons_row(frame.height);
        line(frame, 3, 1, heading, Style::plain().bold());
        for (y, &(key, about)) in (3..row).zip(keys) {
            if key.is_empty() {
                line(frame, 3, y, about, Style::plain());
            } else {
                line(frame, 3, y, key, Style::plain().fg(accent()));
                line(frame, ABOUT, y, about, Style::plain());
            }
        }
        for (x, label, main) in buttons(at) {
            let style = if main { accent_fill() } else { quiet_fill() };
            frame.print_styled(x, row, label, style);
        }
        let says = format!("{}/{} · esc skips", at + 1, PAGES.len());
        line(frame, 19, row, &says, Style::plain().dim());
    }

    /// Shows the next screen, or ends the tour after the last.
    fn tour_on(&mut self) {
        let next = self.screen.tour.map_or(0, |at| at + 1);
        if next < PAGES.len() {
            self.screen.tour = Some(next);
        } else {
            self.end_tour();
        }
    }

    fn end_tour(&mut self) {
        self.screen.tour = None;
        if let Err(err) = settings::update(|settings| settings.tour_seen = true) {
            self.report.problem = Some(err.to_string());
        }
    }

    /// Starts the tour in a pane that was just opened, if it was never seen.
    pub(super) fn offer_tour(&mut self) {
        self.screen.tour = (!settings::get().tour_seen).then_some(0);
    }

    pub(super) fn tour_key(&mut self, key: &str) {
        match key {
            "Esc" => self.end_tour(),
            "Enter" | "Space" | " " | "Right" => self.tour_on(),
            "Left" => {
                self.screen.tour = self.screen.tour.map(|at| at.saturating_sub(1));
            }
            _ => {}
        }
    }

    pub(super) fn tour_mouse(&mut self, event: &MouseEvent) {
        if event.kind != MouseKind::Down || event.y != buttons_row(self.size.1) {
            return;
        }
        match clicked(&buttons(self.screen.tour.unwrap_or(0)), event.x) {
            Some(true) => self.tour_on(),
            Some(false) => self.end_tour(),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use rexkit_block::RexBlock;

    /// A pane that was just opened, by someone who hasn't seen the tour.
    fn opened() -> Spotify {
        let mut pane = testing::pane();
        assert!(settings::update(|settings| settings.tour_seen = false).is_ok());
        pane.on_init(None);
        pane
    }

    #[test]
    fn one_key_skips_it_for_good() {
        let mut pane = opened();
        assert!(testing::screen(&pane).contains("Welcome to Jukebox"));
        pane.on_key(testing::key("b"));
        assert!(testing::screen(&pane).contains("Welcome"));
        pane.on_key(testing::key("Esc"));
        assert!(!testing::screen(&pane).contains("Welcome"));
        assert!(settings::get().tour_seen);
        pane.on_init(None);
        assert_eq!(pane.screen.tour, None);
        assert_eq!(testing::started().len(), 0);
    }

    #[test]
    fn keys_and_clicks_go_through_its_screens() {
        let mut pane = opened();
        for key in ["Enter", "Left", "Right", "Space"] {
            pane.on_key(testing::key(key));
        }
        assert!(testing::screen(&pane).contains("Make it yours"));
        assert!(testing::screen(&pane).contains(" done "));
        pane.on_key(testing::key("Enter"));
        assert!(pane.screen.tour.is_none() && settings::get().tour_seen);

        let mut pane = opened();
        let row = buttons_row(24);
        let click = |x| testing::mouse(MouseKind::Down, x, row);
        pane.on_mouse(testing::mouse(MouseKind::Down, 4, 1));
        pane.on_mouse(click(60));
        pane.on_mouse(click(4));
        assert_eq!(pane.screen.tour, Some(1));
        pane.on_mouse(click(12));
        assert!(pane.screen.tour.is_none() && settings::get().tour_seen);
    }

    #[test]
    fn a_small_pane_keeps_its_buttons() {
        let mut pane = opened();
        pane.on_resize(30, 5);
        let shown = testing::screen_of(&pane, 30, 5);
        assert!(shown.contains(" skip "), "{shown}");
        // One of two lines has the small player instead, which the tour doesn't hold.
        pane.on_resize(30, 2);
        pane.on_key(testing::key("Enter"));
        assert_eq!(pane.screen.tour, Some(0));
        assert!(!testing::screen_of(&pane, 30, 2).contains(" skip "));
    }
}
