//! The bar over the panels of the Spotify layout: back and forward, Home, the search box, and the
//! help and settings.

use super::{
    cells,
    chrome::{accent_fill, clicked, quiet_fill},
    travel::Move,
    Spotify, View,
};
use rexkit_block::{Frame, KeyEvent, MouseEvent, MouseKind, Style};

/// A shorter pane keeps the row for its view.
const LEAST_HEIGHT: u16 = 14;
/// The widest the search box gets, and the pane width under which it only says what it is.
const WIDEST: u16 = 48;
const NARROW: u16 = 72;
const SAYS: &str = " ⌕  What do you want to play?";
const SHORT: &str = " ⌕ Search";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Act {
    Back,
    Forward,
    Home,
    Now,
    Library,
    Search,
    Help,
    Settings,
}

/// What is on the bar of a pane this wide, each with its column and label. `library` where the
/// sidebar doesn't show.
fn places(width: u16, library: bool) -> Vec<(u16, String, Act)> {
    let mut left = vec![(" ‹ ", Act::Back), (" › ", Act::Forward)];
    if library {
        left.push((" Library ", Act::Library));
    }
    let mut x = 3;
    let mut all = Vec::new();
    for (label, act) in left {
        all.push((x, label.to_owned(), act));
        x += cells(label);
    }
    let right = width.saturating_sub(8);
    all.push((right + 1, " ? ".to_owned(), Act::Help));
    all.push((right + 4, " ⚙ ".to_owned(), Act::Settings));

    // Home and the box, in the middle of the pane where there is room.
    let says = if width < NARROW { SHORT } else { SAYS };
    let buttons = [(" ⌂ ", Act::Home), (" ♪ ", Act::Now)];
    let before: u16 = buttons.iter().map(|one| cells(one.0) + 1).sum();
    let room = right.saturating_sub(x + 2 + before);
    let search = (width / 3).clamp(cells(says) + 1, WIDEST).min(room);
    if search < cells(SHORT) {
        return all;
    }
    let centered = (width.saturating_sub(search + before)) / 2;
    let mut at = centered.clamp(x + 1, right.saturating_sub(search + before));
    for (label, act) in buttons {
        all.push((at, label.to_owned(), act));
        at += cells(label) + 1;
    }
    let says = if search < cells(SAYS) { SHORT } else { says };
    let pad = usize::from(search);
    all.push((at, format!("{says:<pad$}"), Act::Search));
    all
}

impl Spotify {
    /// The rows that the bar takes over everything else.
    pub(super) fn top_rows(&self, size: (u16, u16)) -> u16 {
        let shows = super::surface::canvas(&crate::settings::get()).is_some()
            && self.logged_in
            && self.screen.tour.is_none()
            && !self.is_mini(size)
            && size.1 >= LEAST_HEIGHT;
        u16::from(shows)
    }

    /// Whether the bar shows, in place of the tabs of each screen.
    pub(super) fn has_topbar(&self) -> bool {
        self.areas_for(self.size).top > 0
    }

    pub(super) fn draw_topbar(&self, frame: &mut Frame) {
        let library = self.side_width() == 0;
        let home = self.screen.view == View::Home;
        let now = self.screen.view == View::Player;
        for (x, label, act) in places(frame.width, library) {
            let style = match act {
                Act::Home if home => accent_fill(),
                Act::Now if now => accent_fill(),
                Act::Search | Act::Home | Act::Now => quiet_fill(),
                _ => Style::plain(),
            };
            frame.print_styled(x, 1, label, style);
        }
    }

    /// Takes a press on the bar. `false` if the event was below it.
    pub(super) fn topbar_mouse(&mut self, event: &MouseEvent) -> bool {
        if !self.has_topbar() || event.y > 1 || event.kind != MouseKind::Down {
            return false;
        }
        let row = places(self.size.0, self.side_width() == 0);
        let row: Vec<_> = row
            .iter()
            .map(|(x, label, act)| (*x, &**label, *act))
            .collect();
        let Some(act) = clicked(&row, event.x) else {
            return true;
        };
        let step = match act {
            Act::Back => "<",
            Act::Forward => ">",
            _ => "",
        };
        self.tracked(Move::of_key(step), |pane| pane.press_top(act, step));
        true
    }

    fn press_top(&mut self, act: Act, step: &str) {
        if !step.is_empty() {
            self.travel_key(&KeyEvent {
                key: step.to_owned(),
                ctrl: false,
                alt: false,
                shift: false,
            });
            return;
        }
        self.screen.help = act == Act::Help && !self.screen.help;
        self.screen.help_top = 0;
        self.screen.menu = None;
        match act {
            Act::Home => self.go_home(),
            Act::Now => {
                self.screen.trail.clear();
                self.show(View::Player);
            }
            Act::Library => self.player_key("b"),
            Act::Search => self.search(),
            Act::Settings => self.open_settings(),
            Act::Back | Act::Forward | Act::Help => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        settings::{self, Layout},
        testing,
        theme::Theme,
    };
    use rexkit_block::RexBlock;

    fn pane(width: u16) -> Spotify {
        let mut pane = testing::pane();
        assert!(settings::update(|set| {
            set.layout = Layout::Spotify;
            set.set_theme(Theme::Spotify);
        })
        .is_ok());
        pane.on_resize(width, 30);
        pane
    }

    fn press(pane: &mut Spotify, act: Act) {
        let row = places(pane.size.0, pane.side_width() == 0);
        let found = row.into_iter().find(|one| one.2 == act);
        let x = found.map(|one| one.0 + 1).unwrap_or_default();
        pane.on_mouse(testing::mouse(MouseKind::Down, x, 1));
    }

    #[test]
    fn it_stands_in_for_the_tabs() {
        let pane = pane(120);
        let shown = testing::screen_of(&pane, 120, 30);
        assert!(shown.contains("What do you want to play?"), "{shown}");
        assert!(!shown.contains(" History "), "{shown}");
        assert!(testing::screen_of(&self::pane(60), 60, 30).contains(SHORT));
        assert_eq!(pane.top_rows((120, 10)), 0);
    }

    #[test]
    fn its_buttons_go_where_they_say() {
        let mut pane = pane(120);
        press(&mut pane, Act::Home);
        assert_eq!(pane.screen.view, View::Home);
        press(&mut pane, Act::Now);
        assert_eq!(pane.screen.view, View::Player);
        press(&mut pane, Act::Back);
        assert_eq!(pane.screen.view, View::Home);
        press(&mut pane, Act::Forward);
        assert_eq!(pane.screen.view, View::Player);
        press(&mut pane, Act::Help);
        assert!(pane.screen.help);
        press(&mut pane, Act::Help);
        assert!(!pane.screen.help);
        press(&mut pane, Act::Search);
        assert_eq!(pane.screen.view, View::List);
        press(&mut pane, Act::Settings);
        assert_eq!(pane.screen.view, View::Settings);
    }

    #[test]
    fn a_pane_without_the_sidebar_has_a_button_for_the_library() {
        let mut pane = pane(76);
        press(&mut pane, Act::Library);
        assert_eq!(pane.screen.view, View::List);
        assert!(places(120, false).iter().all(|one| one.2 != Act::Library));
    }
}
