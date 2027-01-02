//! The type tabs above search results.

use super::{Mode, Spotify};
use crate::api::{Source, Tab};
use rexkit_block::{widgets::width, KeyEvent, MouseEvent, MouseKind, Span, Style};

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
/// Where the names are drawn.
pub(super) const COLUMN: u16 = 3;
pub(super) const ROW: u16 = 4;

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
        self.pick_tab(TABS[(self.tab_at() + step) % TABS.len()].0);
        true
    }

    /// Asks for one type of what was searched for.
    fn pick_tab(&mut self, tab: Tab) {
        self.disarm();
        self.screen.tab = tab;
        // What was searched for, and not what has been typed since.
        match self.screen.trail.last() {
            Some(Source::Search { query, .. }) => {
                let query = query.clone();
                self.screen.trail = vec![Source::Search { query, tab }];
                self.load_top();
            }
            _ => self.load_search(),
        }
    }

    /// A click on the name of a tab. `false` if it was on none.
    pub(super) fn tab_mouse(&mut self, event: &MouseEvent) -> bool {
        if event.kind != MouseKind::Down || event.y != ROW || !self.tabs_show() {
            return false;
        }
        let cells = usize::from(self.body().0.saturating_sub(4));
        let mut x = usize::from(COLUMN);
        for span in self.tab_bar(cells) {
            let end = x + width(&span.text);
            let named = TABS.iter().find(|(_, name)| *name == span.text);
            if let Some(&(tab, _)) = named.filter(|_| (x..end).contains(&usize::from(event.x))) {
                self.pick_tab(tab);
                return true;
            }
            x = end;
        }
        false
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
                super::chrome::chip_fill()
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
    fn a_click_on_a_tab_asks_for_its_type() {
        let mut pane = testing::pane();
        press(&mut pane, &["/", "q", "Enter"]);
        Listing::update(|listing| listing.loading = false);
        let click = |pane: &mut Spotify, x| {
            pane.on_mouse(testing::mouse(rexkit_block::MouseKind::Down, x, ROW));
        };
        // Between two names there is nothing.
        click(&mut pane, COLUMN + 3);
        assert_eq!(pane.screen.tab, Tab::All);
        click(&mut pane, COLUMN + 5);
        assert_eq!((pane.screen.tab, asked()), (Tab::Songs, Some(Tab::Songs)));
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
