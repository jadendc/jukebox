//! Home: what was played lately, the top artists and songs, and the playlists, as tiles.

use super::{
    chrome::credits_on_tabs,
    sidebar::{about, liked},
    Spotify, View,
};
use crate::{
    api::Found,
    library::source_of,
    played,
    settings::{self, Layout},
    thumbs,
};
use rexkit_block::{widgets::truncate, Frame, KeyEvent, MouseEvent, MouseKind, Style};

/// The first line under the tabs.
const FROM: u16 = 3;
/// The fewest columns of a tile.
const TILE: u16 = 32;
/// The most tiles of what was played, of the top artists and of the top songs.
const MOST: usize = 8;
/// The most songs sent to be played, one after another.
const SENT: usize = 50;

/// A heading, a tile or a card, at its column and its line from the top of all of Home.
struct Item {
    x: u16,
    y: u16,
    wide: u16,
    tall: u16,
    tile: Option<Found>,
    heading: &'static str,
    part: Part,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Heading,
    /// The chips, and "Show all": a click shows only this kind of part, or all again.
    Filter(u8),
    Tile,
    /// A tile on a raised bar, for what was played lately.
    Shortcut,
    Card,
}

/// The chips, the first for all of Home. Each other one is the part of that number.
const CHIPS: [&str; 5] = [
    " All ",
    " Jump back in ",
    " Artists ",
    " Songs ",
    " Playlists ",
];
/// The columns of a card's cover, and of the smaller one of a small view.
const CARD: u16 = 16;
const SMALL_CARD: u16 = 12;
/// The fewest columns of a shortcut.
const SHORTCUT: u16 = 30;

/// Whether Home has cards, as it does with panels.
fn carded() -> bool {
    super::surface::canvas(&settings::get()).is_some()
}

/// The lines of a tile, and whether it has a cover.
fn tall() -> (u16, bool) {
    if settings::get().layout == Layout::Spotify {
        (thumbs::ROWS, true)
    } else {
        (1, false)
    }
}

/// Lays the parts out as the app does: chips, what was played lately as shortcuts, and each other
/// part as a row of cards. With `only` one part, all of that one.
fn shelves(
    (wide, height): (u16, u16),
    only: u8,
    parts: Vec<(&'static str, Vec<Found>)>,
) -> (Vec<Item>, u16) {
    let cover = if wide >= 100 && height >= 30 {
        CARD
    } else {
        SMALL_CARD
    };
    let item = |x, y, width, tall, tile, heading, part| Item {
        x,
        y,
        wide: width,
        tall,
        tile,
        heading,
        part,
    };
    let mut items = Vec::new();
    let mut x = 3;
    for (number, label) in (0..).zip(CHIPS) {
        let width = super::cells(label);
        if x + width <= wide {
            items.push(item(x, 0, width, 1, None, label, Part::Filter(number)));
        }
        x += width + 1;
    }
    let mut y = 2;
    let parts = (1..)
        .zip(parts)
        .filter(|(number, part)| !part.1.is_empty() && (only == 0 || only == *number));
    for (number, (heading, rows)) in parts {
        let shortcuts = number == 1;
        let (columns, step, tall) = if shortcuts {
            let columns = (wide.saturating_sub(2) / SHORTCUT).clamp(1, 4);
            (columns, wide.saturating_sub(2) / columns, thumbs::ROWS)
        } else {
            let step = cover + 2;
            ((wide.saturating_sub(2) / step).max(1), step, cover / 2 + 2)
        };
        let shown = if only == 0 && !shortcuts {
            usize::from(columns)
        } else {
            rows.len()
        };
        if !shortcuts {
            items.push(item(3, y, wide, 1, None, heading, Part::Heading));
            let all = " Show all ";
            let width = super::cells(all);
            if only == 0 && rows.len() > shown && wide > width + 30 {
                let part = Part::Filter(number);
                items.push(item(wide - width, y, width, 1, None, all, part));
            }
            y += 2;
        }
        for (at, row) in (0..).zip(rows.into_iter().take(shown)) {
            let line: u16 = at / columns;
            let place = 3 + at % columns * step;
            let part = if shortcuts {
                Part::Shortcut
            } else {
                Part::Card
            };
            let width = step.saturating_sub(if shortcuts { 1 } else { 2 });
            let top = y + line * (tall + 1);
            items.push(item(place, top, width, tall, Some(row), heading, part));
        }
        y = items.last().map_or(y, |last| last.y + last.tall + 1);
    }
    (items, y)
}

/// Lays the parts out in a view this wide, and says how many lines they take.
fn place(wide: u16, parts: Vec<(&'static str, Vec<Found>)>) -> (Vec<Item>, u16) {
    let (tall, covers) = tall();
    let columns = (wide / TILE).max(1);
    let tile = wide.saturating_sub(2) / columns;
    let gap = u16::from(covers);
    let mut items = Vec::new();
    let mut y = 0;
    for (heading, rows) in parts.into_iter().filter(|part| !part.1.is_empty()) {
        items.push(Item {
            x: 3,
            y,
            wide,
            tall: 1,
            tile: None,
            heading,
            part: Part::Heading,
        });
        y += 2;
        for (at, row) in (0..).zip(rows) {
            let line: u16 = at / columns;
            items.push(Item {
                x: 3 + at % columns * tile,
                y: y + line * (tall + gap),
                wide: tile.saturating_sub(1),
                tall,
                tile: Some(row),
                heading,
                part: Part::Tile,
            });
        }
        // Under the last line of them, and one more to part them from the next.
        y = items.last().map_or(y, |last| last.y + tall + 1);
    }
    (items, y)
}

impl Spotify {
    /// The playlists and albums that were played lately.
    fn jump_back(&self) -> Vec<Found> {
        let library = self.shelves();
        let known = |rows: &[Found], uri: &str| rows.iter().find(|row| row.uri == uri).cloned();
        let played = played::all();
        let found = played.iter().filter_map(|one| {
            if one.uri.ends_with(":collection") {
                return Some(liked());
            }
            if one.uri.contains(":playlist:") {
                return known(&library.playlists, &one.uri);
            }
            if !one.uri.starts_with("spotify:album:") || one.name.is_empty() {
                return None;
            }
            known(&library.albums, &one.uri).or_else(|| {
                Some(Found {
                    kind: "album".to_owned(),
                    name: one.name.clone(),
                    uri: one.uri.clone(),
                    image: one.image.clone(),
                    ..Found::default()
                })
            })
        });
        found.take(MOST).collect()
    }

    fn home_parts(&self) -> Vec<(&'static str, Vec<Found>)> {
        let library = self.shelves();
        // A part that shows by itself has room for all that was loaded of it.
        let cap = if self.screen.browse.home_only == 0 {
            MOST
        } else {
            usize::MAX
        };
        let most = |rows: &[Found]| rows.iter().take(cap).cloned().collect();
        let mut playlists = library.playlists.clone();
        if library.read() {
            playlists.insert(0, liked());
        }
        vec![
            ("Jump back in", self.jump_back()),
            ("Your top artists", most(&library.top_artists)),
            ("Your top songs", most(&library.top_songs)),
            ("Your playlists", playlists),
        ]
    }

    /// What shows in a view of this size, each with its line on screen, and how far down the
    /// rest may be scrolled.
    fn home_shown(&self, (wide, height): (u16, u16)) -> (Vec<(u16, Item)>, u16) {
        let (items, lines) = if carded() {
            let only = self.screen.browse.home_only;
            shelves((wide, height), only, self.home_parts())
        } else {
            place(wide, self.home_parts())
        };
        let room = height.saturating_sub(FROM + Self::credit_rows(wide));
        let last = lines.saturating_sub(room);
        let top = self.screen.browse.home_top.min(last);
        let shown = items.into_iter().filter_map(|item| {
            let y = FROM + item.y.checked_sub(top)?;
            (y + item.tall <= height - Self::credit_rows(wide)).then_some((y, item))
        });
        (shown.collect(), last)
    }

    /// The line at the bottom that says where all this comes from, where the tabs have no room.
    fn credit_rows(wide: u16) -> u16 {
        u16::from(!credits_on_tabs(wide))
    }

    /// The addresses of the covers that Home shows.
    pub(super) fn home_thumbs(&self) -> Vec<String> {
        let (shown, _) = self.home_shown(self.body());
        let tiles = shown.into_iter().filter_map(|(_, item)| item.tile);
        tiles.filter(|_| tall().1).map(|row| row.image).collect()
    }

    pub(super) fn draw_home(&self, frame: &mut Frame) {
        self.draw_tabs(frame);
        let dim = Style::plain().dim();
        if Self::credit_rows(frame.width) > 0 {
            let y = frame.height.saturating_sub(1);
            frame.print_styled(3, y, "Content from Spotify", dim.clone());
        }
        let (shown, _) = self.home_shown((frame.width, frame.height));
        if shown.is_empty() {
            frame.print_styled(3, FROM, "Loading your library…", dim);
            return;
        }
        let (tall, covers) = tall();
        let from = self.playing_from();
        for (y, item) in shown {
            if let Part::Filter(number) = item.part {
                let chip = item.heading != " Show all ";
                let on = chip && number == self.screen.browse.home_only;
                let style = match (on, chip) {
                    (true, _) => super::chrome::chip_fill(),
                    (false, true) => super::chrome::quiet_fill(),
                    (false, false) => dim.clone(),
                };
                frame.print_styled(item.x, y, item.heading, style);
                continue;
            }
            let Some(row) = item.tile else {
                frame.print_styled(item.x, y, item.heading, Style::plain().bold());
                continue;
            };
            let plays = row.uri == self.uri() || !from.is_empty() && row.uri == from;
            match item.part {
                Part::Card => {
                    self.draw_home_card(frame, (item.x, y), item.wide, &row, plays);
                    continue;
                }
                Part::Shortcut => {
                    self.draw_shortcut(frame, (item.x, y), item.wide, &row, plays);
                    continue;
                }
                _ => {}
            }
            let (x, taken) = if covers {
                self.draw_cover(frame, (item.x, y), &row);
                (item.x + thumbs::COLUMNS + 1, thumbs::COLUMNS + 1)
            } else {
                (item.x, 0)
            };
            let room = usize::from(item.wide.saturating_sub(taken));
            let style = if plays {
                Style::plain().fg(super::accent()).bold()
            } else {
                Style::plain()
            };
            frame.print_styled(x, y, truncate(&row.name, room), style);
            if tall > 1 {
                frame.print_styled(x, y + 1, truncate(&about(&row), room), dim.clone());
            }
        }
    }

    /// A cover with its name and what it is under it.
    fn draw_home_card(
        &self,
        frame: &mut Frame,
        (x, y): (u16, u16),
        wide: u16,
        row: &Found,
        plays: bool,
    ) {
        let rows = wide / 2;
        if row.uri == liked().uri {
            let blank = " ".repeat(usize::from(wide));
            for line in y..y + rows {
                let heart = if line == y + rows / 2 {
                    format!("{:^1$}", "♥", usize::from(wide))
                } else {
                    blank.clone()
                };
                frame.print_styled(x, line, heart, super::chrome::accent_fill());
            }
        } else if !self
            .thumbs()
            .draw_card(frame, (x, y), wide, &row.image, self.marks_pictures())
        {
            let blank = "░".repeat(usize::from(wide));
            for line in y..y + rows {
                frame.print_styled(x, line, blank.clone(), Style::plain().dim());
            }
        }
        let name = if plays {
            Style::plain().fg(super::accent()).bold()
        } else {
            Style::plain().bold()
        };
        let room = usize::from(wide);
        frame.print_styled(x, y + rows, truncate(&row.name, room), name);
        let says = truncate(&about(row), room);
        frame.print_styled(x, y + rows + 1, says, Style::plain().dim());
    }

    /// A small cover and a name on a raised bar.
    fn draw_shortcut(
        &self,
        frame: &mut Frame,
        (x, y): (u16, u16),
        wide: u16,
        row: &Found,
        plays: bool,
    ) {
        self.draw_cover(frame, (x, y), row);
        let raised = super::chrome::quiet_fill();
        let name = if plays {
            raised.clone().fg(super::accent()).bold()
        } else {
            raised.clone().bold()
        };
        let left = x + thumbs::COLUMNS;
        let room = usize::from(wide.saturating_sub(thumbs::COLUMNS));
        let said = format!(" {}", truncate(&row.name, room.saturating_sub(1)));
        frame.print_styled(left, y, format!("{said:room$}"), name);
        frame.print_styled(left, y + 1, " ".repeat(room), raised);
    }

    pub(super) fn go_home(&mut self) {
        if settings::get().layout != Layout::Classic {
            self.screen.trail.clear();
            self.show(View::Home);
        }
    }

    /// `H` goes Home from every screen where letters aren't typed.
    pub(super) fn home_tab_key(&mut self, event: &KeyEvent) -> bool {
        let shifted = event.key == "H" || event.key == "h" && event.shift;
        let typing = self.screen.view == View::Settings
            || self.screen.view == View::List && !matches!(self.screen.mode, super::Mode::Browse);
        if !shifted || event.ctrl || event.alt || typing {
            return false;
        }
        if settings::get().layout == Layout::Classic {
            return false;
        }
        self.go_home();
        true
    }

    fn scroll_home(&mut self, lines: i16) {
        let (_, last) = self.home_shown(self.body());
        let top = self.screen.browse.home_top.min(last);
        self.screen.browse.home_top = top.saturating_add_signed(lines).min(last);
    }

    /// The lines of one row of tiles.
    fn step() -> i16 {
        if tall().1 {
            3
        } else {
            1
        }
    }

    pub(super) fn home_key(&mut self, key: &str) {
        let page = i16::try_from(self.body().1 / 2).unwrap_or(0);
        match key {
            "Up" | "k" => self.scroll_home(-Self::step()),
            "Down" | "j" => self.scroll_home(Self::step()),
            "Pageup" => self.scroll_home(-page),
            "Pagedown" => self.scroll_home(page),
            "Esc" => self.show(View::Player),
            // Nothing is selected.
            "Enter" => {}
            _ => self.player_key(key),
        }
    }

    /// Plays a top song, with those after it.
    fn play_top(&mut self, row: &Found) {
        let library = self.shelves();
        let uris: Vec<&str> = library
            .top_songs
            .iter()
            .map(|one| one.uri.as_str())
            .skip_while(|&uri| uri != row.uri)
            .take(SENT)
            .collect();
        // Sent without their albums, so those are not what plays.
        self.show_picked(&Found {
            context: Some(String::new()),
            ..row.clone()
        });
        self.start_playing(&["songs", &uris.join(",")]);
    }

    /// Shows only the part of a chip under column `x` of row `y`. `false` if none is there.
    fn home_filter(&mut self, x: u16, y: u16) -> bool {
        let (shown, _) = self.home_shown(self.body());
        let number = shown.into_iter().find_map(|(top, item)| match item.part {
            Part::Filter(number) if top == y && (item.x..item.x + item.wide).contains(&x) => {
                Some(number)
            }
            _ => None,
        });
        if let Some(number) = number {
            self.screen.browse.home_only = number;
            self.screen.browse.home_top = 0;
        }
        number.is_some()
    }

    /// The tile at column `x` of row `y`.
    pub(super) fn home_tile(&self, x: u16, y: u16) -> Option<Found> {
        let (shown, _) = self.home_shown(self.body());
        let over = |(top, item): &(u16, Item)| {
            (*top..*top + item.tall).contains(&y) && (item.x..item.x + item.wide).contains(&x)
        };
        shown.into_iter().find(over).and_then(|(_, item)| item.tile)
    }

    pub(super) fn home_mouse(&mut self, event: &MouseEvent) {
        match event.kind {
            MouseKind::ScrollUp => return self.scroll_home(-Self::step()),
            MouseKind::ScrollDown => return self.scroll_home(Self::step()),
            MouseKind::Down => {}
            _ => return,
        }
        if self.home_filter(event.x, event.y) {
            return;
        }
        let Some(row) = self.home_tile(event.x, event.y) else {
            return;
        };
        if row.kind == "song" {
            self.play_top(&row);
        } else if let Some(source) = source_of(&row) {
            self.browse_to(source);
        }
    }
}
