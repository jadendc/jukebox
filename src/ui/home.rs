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

/// A heading or a tile, at its column and its line from the top of all of Home.
struct Item {
    x: u16,
    y: u16,
    wide: u16,
    tile: Option<Found>,
    heading: &'static str,
}

/// The lines of a tile, and whether it has a cover.
fn tall() -> (u16, bool) {
    if settings::get().layout == Layout::Spotify {
        (thumbs::ROWS, true)
    } else {
        (1, false)
    }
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
            tile: None,
            heading,
        });
        y += 2;
        for (at, row) in (0..).zip(rows) {
            let line: u16 = at / columns;
            items.push(Item {
                x: 3 + at % columns * tile,
                y: y + line * (tall + gap),
                wide: tile.saturating_sub(1),
                tile: Some(row),
                heading,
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
        let most = |rows: &[Found]| rows.iter().take(MOST).cloned().collect();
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
        let (items, lines) = place(wide, self.home_parts());
        let room = height.saturating_sub(FROM + Self::credit_rows(wide));
        let last = lines.saturating_sub(room);
        let top = self.screen.browse.home_top.min(last);
        let shown = items.into_iter().filter_map(|item| {
            let y = FROM + item.y.checked_sub(top)?;
            let takes = if item.tile.is_some() { tall().0 } else { 1 };
            (y + takes <= height - Self::credit_rows(wide)).then_some((y, item))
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
            let Some(row) = item.tile else {
                frame.print_styled(item.x, y, item.heading, Style::plain().bold());
                continue;
            };
            let (x, taken) = if covers {
                self.draw_cover(frame, (item.x, y), &row);
                (item.x + thumbs::COLUMNS + 1, thumbs::COLUMNS + 1)
            } else {
                (item.x, 0)
            };
            let room = usize::from(item.wide.saturating_sub(taken));
            let plays = row.uri == self.uri() || !from.is_empty() && row.uri == from;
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

    /// The tile at column `x` of row `y`.
    pub(super) fn home_tile(&self, x: u16, y: u16) -> Option<Found> {
        let (shown, _) = self.home_shown(self.body());
        let over = |(top, item): &(u16, Item)| {
            (*top..*top + tall().0).contains(&y) && (item.x..item.x + item.wide).contains(&x)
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
