//! The right end of a playlist's buttons, as in the app: the search within it, and the menu that
//! sorts it and chooses how its rows look.

use super::{accent, cells, view::Sort, Mode, Spotify, View};
use crate::{api::Source, settings};
use rexkit_block::{
    widgets::{truncate, width, List},
    Frame, MouseEvent, MouseKind, Style,
};

const SEARCH: &str = " ⌕ ";
const HINT: &str = "Search in playlist";
/// The columns of the open search box.
const BOX: u16 = 24;
/// The columns of the menu, and the fewest rows that the view needs for the toolbar.
const MENU: u16 = 22;
const LEAST_WIDTH: u16 = 60;

/// What the menu offers, from its top: the orders, then the views.
const ORDERS: [(Sort, bool, &str); 6] = [
    (Sort::List, false, "Custom order"),
    (Sort::Title, false, "Title"),
    (Sort::By, false, "Artist"),
    (Sort::Album, false, "Album"),
    // The last added first.
    (Sort::Added, true, "Recently added"),
    (Sort::Time, false, "Duration"),
];
const VIEWS: [(bool, &str); 2] = [(true, "≡ Compact"), (false, "☰ List")];

/// A line of the menu.
#[derive(Debug, Clone, Copy)]
enum Line {
    Heading(&'static str),
    Order(Sort, bool, &'static str),
    View(bool, &'static str),
}

/// The menu's lines. Liked Songs have no order of their own: theirs is the last added first.
fn lines(liked: bool) -> impl Iterator<Item = Line> {
    let orders = ORDERS
        .into_iter()
        .filter(move |one| !(liked && one.0 == Sort::Added))
        .map(move |(sort, reverse, name)| {
            let name = if liked && sort == Sort::List {
                "Recently added"
            } else {
                name
            };
            Line::Order(sort, reverse, name)
        });
    let views = VIEWS.map(|(compact, name)| Line::View(compact, name));
    std::iter::once(Line::Heading("Sort by"))
        .chain(orders)
        .chain(std::iter::once(Line::Heading("View as")))
        .chain(views)
}

/// Where the toolbar's parts are.
struct Place {
    y: u16,
    /// The search button or box, and its columns.
    search: (u16, u16),
    /// The sort button and what it says.
    sort: (u16, String),
}

impl Spotify {
    fn on_liked(&self) -> bool {
        matches!(self.screen.trail.last(), Some(Source::Liked))
    }

    /// `None` where no playlist's header shows, or it has no room.
    fn toolbar(&self) -> Option<Place> {
        let playlist = matches!(
            self.screen.trail.last(),
            Some(Source::Playlist { .. } | Source::Liked)
        );
        let pane = self.body().0;
        if self.screen.view != View::List || !playlist || pane < LEAST_WIDTH {
            return None;
        }
        let y = self.header_buttons()?;
        let sorted = lines(self.on_liked()).find_map(|line| match line {
            Line::Order(sort, _, name) if sort == self.screen.sort => Some(name),
            _ => None,
        });
        let says = format!("{} ≡", sorted.unwrap_or("Custom order"));
        let sort = pane.saturating_sub(cells(&says) + 2);
        let open = matches!(self.screen.mode, Mode::Filter) || !self.screen.filter.is_empty();
        let wide = if open { BOX } else { cells(SEARCH) };
        Some(Place {
            y,
            search: (sort.saturating_sub(wide + 1), wide),
            sort: (sort, says),
        })
    }

    /// Whether the search box stands for the status line that would say what is typed.
    pub(super) fn has_search_box(&self) -> bool {
        self.toolbar().is_some()
    }

    /// Draws it over the rows, which the menu covers.
    pub(super) fn draw_toolbar(&self, frame: &mut Frame) {
        let Some(place) = self.toolbar() else {
            return;
        };
        let palette = settings::get().palette();
        let dim = Style::plain().dim();
        let (x, wide) = place.search;
        if wide == BOX {
            let typed = self.screen.filter.text().to_string();
            let typing = matches!(self.screen.mode, Mode::Filter);
            let (says, style) = match (typed.as_str(), typing) {
                ("", false) => (HINT.to_owned(), dim.clone()),
                ("", true) => (format!("▏{HINT}"), dim.clone()),
                (typed, typing) => {
                    let cursor = if typing { "▏" } else { "" };
                    (format!("{typed}{cursor}"), Style::plain())
                }
            };
            // The end of what is typed stays in view.
            let room = usize::from(BOX - cells(SEARCH));
            let skip = width(&says).saturating_sub(room);
            let says = if typed.is_empty() {
                truncate(&says, room)
            } else {
                says.chars().skip(skip).collect()
            };
            let line = format!("{SEARCH}{says:<room$}");
            frame.print_styled(x, place.y, line, style.bg(palette.button));
        } else {
            frame.print_styled(x, place.y, SEARCH, dim.clone());
        }
        let (x, says) = place.sort;
        frame.print_styled(x, place.y, says, dim);
        if self.screen.sort_menu {
            self.draw_sort_menu(frame, place.y);
        }
    }

    fn draw_sort_menu(&self, frame: &mut Frame, button: u16) {
        let palette = settings::get().palette();
        let x = self.body().0.saturating_sub(MENU + 1);
        let compact = settings::get().compact_rows;
        for (y, line) in (button + 1..).zip(lines(self.on_liked())) {
            if y >= frame.height {
                break;
            }
            let (says, chosen) = match line {
                Line::Heading(says) => (says, false),
                Line::Order(sort, _, says) => (says, self.screen.sort == sort),
                Line::View(rows, says) => (says, compact == rows),
            };
            let style = match line {
                Line::Heading(_) => Style::plain().dim().bold(),
                _ if chosen => Style::plain().fg(accent()),
                _ => Style::plain(),
            };
            let mark = if chosen { "✓" } else { "" };
            let room = usize::from(MENU - 4);
            let row = format!(" {says:<room$}{mark:<2} ");
            frame.print_styled(x, y, row, style.bg(palette.button));
        }
    }

    /// Takes a click on the toolbar or its menu. `false` if it is for something else.
    pub(super) fn toolbar_mouse(&mut self, event: &MouseEvent) -> bool {
        if event.kind != MouseKind::Down {
            return false;
        }
        let Some(place) = self.toolbar() else {
            self.screen.sort_menu = false;
            return false;
        };
        let (column, row) = (event.x, event.y);
        if self.screen.sort_menu {
            self.screen.sort_menu = false;
            let x = self.body().0.saturating_sub(MENU + 1);
            let picked = (place.y + 1..)
                .zip(lines(self.on_liked()))
                .find(|&(y, _)| y == row && (x..x + MENU).contains(&column));
            match picked.map(|(_, line)| line) {
                Some(Line::Order(sort, reverse, _)) => self.sort_by(sort, reverse),
                Some(Line::View(compact, _)) => {
                    // A setting that can't be kept leaves the rows as they are.
                    let _ = settings::update(|set| set.compact_rows = compact);
                    self.screen.list = List::default();
                }
                Some(Line::Heading(_)) => self.screen.sort_menu = true,
                None => {}
            }
            return true;
        }
        if row != place.y {
            return false;
        }
        let (x, wide) = place.search;
        if (x..x + wide).contains(&column) {
            self.screen.mode = Mode::Filter;
            self.load_all();
            return true;
        }
        let (x, says) = place.sort;
        if (x..x + cells(&says)).contains(&column) {
            self.screen.sort_menu = true;
            return true;
        }
        false
    }

    /// Sorts by what the menu names. Named again, it turns around.
    fn sort_by(&mut self, sort: Sort, reverse: bool) {
        self.screen.reverse = if self.screen.sort == sort && sort != Sort::List {
            !self.screen.reverse
        } else {
            reverse
        };
        self.screen.sort = sort;
        self.screen.list = List::default();
        self.disarm();
        self.keep_order(&self.listing());
        self.load_all();
    }
}

#[cfg(test)]
#[path = "toolbar_tests.rs"]
mod tests;
