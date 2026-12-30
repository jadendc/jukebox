//! The type tabs above search results.

use super::chrome::accent_fill;
use super::{Mode, Spotify};
use crate::api::{Source, Tab};
use rexkit_block::{widgets::width, KeyEvent, Span, Style};

const TABS: [(Tab, &str); 8] = [
    (Tab::All, "All"),
    (Tab::Songs, "Songs"),
    (Tab::Albums, "Albums"),
    (Tab::Artists, "Artists"),
    (Tab::Playlists, "Playlists"),
    (Tab::Podcasts, "Podcasts"),
    (Tab::Episodes, "Episodes"),
    (Tab::Audiobooks, "Audiobooks"),
];
const GAP: &str = "  ";

impl Spotify {
    /// Where the tab of the search is in `TABS`.
    fn tab_at(&self) -> usize {
        TABS.iter()
            .position(|&(tab, _)| tab == self.screen.tab)
            .unwrap_or_default()
    }

    /// Takes left and right, which change the type, but move the cursor while a search is typed.
    /// `false` if it isn't one, and then does nothing.
    pub(super) fn tab_key(&mut self, event: &KeyEvent) -> bool {
        let search = matches!(self.screen.trail.last(), None | Some(Source::Search { .. }));
        let browsing = matches!(self.screen.mode, Mode::Browse);
        if !search || !browsing || event.ctrl || event.alt {
            return false;
        }
        let back = TABS.len() - 1;
        let step = match event.key.as_str() {
            "Left" => back,
            "Right" => 1,
            _ => return false,
        };
        self.disarm();
        self.screen.tab = TABS[(self.tab_at() + step) % TABS.len()].0;
        self.load_search();
        true
    }

    /// The names of the tabs. In a narrow pane, starts late enough to show the one that is on.
    pub(super) fn tab_bar(&self, cells: usize) -> Vec<Span> {
        let on = self.tab_at();
        let wide = |from: usize| {
            let names = TABS[from..=on].iter().map(|(_, name)| width(name));
            names.sum::<usize>() + GAP.len() * (on - from)
        };
        let first = (0..on).find(|&from| wide(from) <= cells).unwrap_or(on);
        let mut used = 0;
        let mut spans = Vec::new();
        for (at, (_, name)) in TABS.iter().enumerate().skip(first) {
            used += width(name) + if at > first { GAP.len() } else { 0 };
            if used > cells && at > on {
                break;
            }
            if at > first {
                spans.push(Span::raw(GAP));
            }
            let style = if at == on {
                accent_fill()
            } else {
                Style::plain().dim()
            };
            spans.push(Span::styled(*name, style));
        }
        spans
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{state::Listing, testing};
    use rexkit_block::RexBlock;

    fn press(pane: &mut Spotify, keys: &[&str]) {
        for key in keys {
            pane.on_key(testing::key(key));
        }
    }

    fn asked() -> Option<Tab> {
        match Listing::load().source {
            Some(Source::Search { tab, .. }) => Some(tab),
            _ => None,
        }
    }

    fn text(spans: &[Span]) -> String {
        spans.iter().map(|span| span.text.as_str()).collect()
    }

    #[test]
    fn arrows_ask_for_another_type() {
        let mut pane = testing::pane();
        // While typing, they move the cursor.
        press(&mut pane, &["/", "q", "Left", "Right"]);
        assert_eq!((pane.screen.tab, asked()), (Tab::All, None));
        press(&mut pane, &["Enter", "Right"]);
        assert_eq!(asked(), Some(Tab::Songs));
        press(&mut pane, &["Left", "Left"]);
        assert_eq!(asked(), Some(Tab::Audiobooks));
        Listing::update(|listing| listing.loading = false);
        let screen = testing::screen(&pane);
        assert!(screen.contains("Audiobooks") && screen.contains("Nothing here."));
    }

    #[test]
    fn other_lists_have_no_tabs() {
        let mut pane = testing::pane();
        pane.open(Source::Liked);
        press(&mut pane, &["Tab", "Right"]);
        assert_eq!(testing::started().len(), 1);
    }

    #[test]
    fn a_narrow_pane_still_shows_the_tab_that_is_on() {
        let mut pane = testing::pane();
        assert!(text(&pane.tab_bar(76)).ends_with("Audiobooks"));
        assert_eq!(text(&pane.tab_bar(12)), "All  Songs");
        pane.screen.tab = Tab::Audiobooks;
        assert_eq!(text(&pane.tab_bar(22)), "Episodes  Audiobooks");
        assert_eq!(text(&pane.tab_bar(3)), "Audiobooks");
    }
}
