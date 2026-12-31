//! The bar over the panels of the Spotify layout: back and forward, Home, the search box, and the
//! help and settings.

use super::{
    cells,
    chrome::{accent_fill, clicked, quiet_fill},
    deck::{self, BUTTON},
    travel::Move,
    Spotify, View,
};
use crate::art::{self, Button, Icon, Place};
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

/// The rows of the tall bar.
const TALL: u16 = BUTTON.1;

/// The label of a button: of a tall one, as wide as its picture.
fn label(short: &'static str, tall: bool) -> &'static str {
    match short {
        " ‹ " if tall => " ‹  ",
        " › " if tall => " ›  ",
        " ⌂ " if tall => " ⌂  ",
        " ♪ " if tall => " ♪  ",
        " ? " if tall => " ?  ",
        " ⚙ " if tall => " ⚙  ",
        _ => short,
    }
}

/// What is on the bar of a pane this wide, each with its column and label. `library` where the
/// sidebar doesn't show.
fn places(width: u16, library: bool, tall: bool) -> Vec<(u16, String, Act)> {
    let mut left = vec![
        (label(" ‹ ", tall), Act::Back),
        (label(" › ", tall), Act::Forward),
    ];
    if library {
        left.push((" Library ", Act::Library));
    }
    let mut x = 3;
    let mut all = Vec::new();
    for (label, act) in left {
        all.push((x, label.to_owned(), act));
        x += cells(label);
    }
    let (help, settings) = (label(" ? ", tall), label(" ⚙ ", tall));
    let right = width.saturating_sub(cells(help) + cells(settings) + 2);
    all.push((right + 1, help.to_owned(), Act::Help));
    all.push((right + 1 + cells(help), settings.to_owned(), Act::Settings));

    // Home and the box, in the middle of the pane where there is room.
    let says = if width < NARROW { SHORT } else { SAYS };
    let buttons = [
        (label(" ⌂ ", tall), Act::Home),
        (label(" ♪ ", tall), Act::Now),
    ];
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

/// The search box of the tall bar: a picture with round ends, its words halfway down it.
fn search_box(frame: &mut Frame, x: u16, label: &str) {
    let palette = crate::settings::get().palette();
    let (canvas, _, muted) = deck::colors();
    let columns = cells(label);
    let says = label.trim_start_matches([' ', '⌕']).trim_end();
    let style = quiet_fill();
    let colors = [muted.as_str(), palette.button, &canvas];
    if let Some(path) = art::pill(says, colors, (columns, TALL)) {
        let place = Place {
            x,
            y: 1,
            columns,
            rows: TALL,
        };
        art::show(frame, &place, &path, None, (says, style));
    } else {
        // Without a font, a filled box.
        frame.print_styled(x, 1, label, style.clone());
        let blank = " ".repeat(usize::from(columns));
        frame.print_styled(x, 2, blank, style);
    }
}

impl Spotify {
    /// The rows that the bar takes over everything else.
    pub(super) fn top_rows(&self, size: (u16, u16)) -> u16 {
        let shows = super::surface::canvas(&crate::settings::get()).is_some()
            && self.logged_in
            && self.screen.tour.is_none()
            && !self.is_mini(size)
            && size.1 >= LEAST_HEIGHT;
        match (shows, self.tall(size)) {
            (false, _) => 0,
            (true, false) => 1,
            (true, true) => TALL,
        }
    }

    /// Whether the bar shows, in place of the tabs of each screen.
    pub(super) fn has_topbar(&self) -> bool {
        self.areas_for(self.size).top > 0
    }

    pub(super) fn draw_topbar(&self, frame: &mut Frame) {
        let library = self.side_width() == 0;
        let home = self.screen.view == View::Home;
        let now = self.screen.view == View::Player;
        let tall = self.tall(self.size);
        let (canvas, text, muted) = deck::colors();
        let button = crate::settings::get().palette().button;
        for (x, label, act) in places(frame.width, library, tall) {
            let on = matches!(act, Act::Home if home) || matches!(act, Act::Now if now);
            let icon = match act {
                Act::Back => Some(Icon::Back),
                Act::Forward => Some(Icon::Forward),
                Act::Home => Some(Icon::Home),
                Act::Now => Some(Icon::Note),
                Act::Help => Some(Icon::Help),
                Act::Settings => Some(Icon::Gear),
                Act::Library | Act::Search => None,
            };
            if let Some(icon) = icon.filter(|_| tall) {
                let what = Button {
                    icon,
                    ink: if on {
                        "#000000".to_owned()
                    } else if matches!(act, Act::Home | Act::Now) {
                        text.clone()
                    } else {
                        muted.clone()
                    },
                    ground: canvas.clone(),
                    disc: Some(if on {
                        super::accent()
                    } else {
                        button.to_owned()
                    }),
                    dot: false,
                };
                deck::draw_button(frame, (x, 1), &what, deck::says(icon));
                continue;
            }
            let style = match act {
                _ if on => accent_fill(),
                Act::Search | Act::Home | Act::Now => quiet_fill(),
                _ => Style::plain(),
            };
            if tall {
                if act == Act::Search {
                    search_box(frame, x, &label);
                } else {
                    frame.print_styled(x, 1, label, style);
                }
            } else {
                frame.print_styled(x, 1, label, style);
            }
        }
    }

    /// Takes a press on the bar. `false` if the event was below it.
    pub(super) fn topbar_mouse(&mut self, event: &MouseEvent) -> bool {
        let rows = self.areas_for(self.size).top;
        if rows == 0 || event.y > rows || event.kind != MouseKind::Down {
            return false;
        }
        let row = places(self.size.0, self.side_width() == 0, self.tall(self.size));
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
        let row = places(pane.size.0, pane.side_width() == 0, pane.tall(pane.size));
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
        assert!(places(120, false, false)
            .iter()
            .all(|one| one.2 != Act::Library));
    }
}
