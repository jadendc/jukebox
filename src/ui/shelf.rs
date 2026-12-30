//! What the library has above its rows: chips that show one type, and what was played lately.
//! Also the order that the library keeps.
//!
//! ```text
//!   [Playlists] [Albums] [Artists]
//!   Recent: Mix · An album · Liked Songs
//! ```

use super::{
    chrome::{accent_fill, quiet_fill},
    line,
    view::Sort,
    Mode, Spotify, View,
};
use crate::{api::Source, played, state::Listing, store};
use rexkit_block::{
    widgets::{truncate, width},
    Frame, KeyEvent, MouseEvent, MouseKind, Span, Style,
};
use serde::{Deserialize, Serialize};

/// The row of the chips, where a search has its tabs.
const CHIPS_ROW: u16 = 4;
/// The row of what was played, above the rows of the library.
const RECENT_ROW: u16 = 5;
/// A shorter view keeps its lines for the rows.
const LEAST_HEIGHT: u16 = 14;
/// The most of what was played that shows.
const MOST: usize = 5;
const LABEL: &str = "Recent: ";
const GAP: &str = " · ";
const ORDER: &str = "library.json";

/// The one type that shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Chip {
    Playlists,
    Albums,
    Artists,
}

/// None stands for all of the library.
const CHIPS: [Option<Chip>; 4] = [
    None,
    Some(Chip::Playlists),
    Some(Chip::Albums),
    Some(Chip::Artists),
];

const fn label(chip: Chip) -> &'static str {
    match chip {
        Chip::Playlists => " Playlists ",
        Chip::Albums => " Albums ",
        Chip::Artists => " Artists ",
    }
}

/// The order of the library, as it was left.
#[derive(Default, Serialize, Deserialize)]
struct Order {
    sort: Sort,
    reverse: bool,
}

/// Each chip with its column.
fn chips() -> impl Iterator<Item = (u16, Chip)> {
    CHIPS.into_iter().flatten().scan(3, |x, chip| {
        let at = *x;
        *x += u16::try_from(width(label(chip))).unwrap_or(0) + 1;
        Some((at, chip))
    })
}

impl Spotify {
    /// Whether the list is the library, or one of the types that a chip shows.
    pub(super) fn chipped(&self) -> bool {
        self.screen.view == View::List
            && !matches!(self.screen.mode, Mode::Edit(_))
            && self.screen.returns.is_none()
            && matches!(
                self.screen.trail.as_slice(),
                [Source::Library | Source::SavedAlbums | Source::FollowedArtists]
            )
    }

    fn chip(&self) -> Option<Chip> {
        match self.screen.trail.last() {
            Some(Source::SavedAlbums) => Some(Chip::Albums),
            Some(Source::FollowedArtists) => Some(Chip::Artists),
            _ => self.screen.playlists_only.then_some(Chip::Playlists),
        }
    }

    fn set_chip(&mut self, chip: Option<Chip>) {
        self.screen.playlists_only = chip == Some(Chip::Playlists);
        let source = match chip {
            Some(Chip::Albums) => Source::SavedAlbums,
            Some(Chip::Artists) => Source::FollowedArtists,
            Some(Chip::Playlists) | None => Source::Library,
        };
        if self.screen.trail.last() == Some(&source) {
            self.screen.list = rexkit_block::widgets::List::default();
            self.screen.shelf = None;
        } else {
            self.screen.trail = vec![source];
            self.load_top();
        }
    }

    /// The chips that fit, the one that is on filled, and after them what there is to say.
    pub(super) fn chip_bar(&self, cells: usize, status: Option<Vec<Span>>) -> Vec<Span> {
        let on = self.chip();
        let mut spans = Vec::new();
        let mut used = 0;
        for (_, chip) in chips() {
            used += width(label(chip)) + 1;
            if used > cells + 1 {
                break;
            }
            let style = if on == Some(chip) {
                accent_fill()
            } else {
                quiet_fill()
            };
            spans.push(Span::styled(label(chip), style));
            spans.push(Span::raw(" "));
        }
        for mut span in status.into_iter().flatten() {
            span.text = truncate(&span.text, cells.saturating_sub(used));
            used += width(&span.text);
            spans.push(span);
        }
        spans
    }

    /// What was played that can be opened, with the names of the playlists from the rows.
    fn recent_shelf(&self) -> Vec<(String, Source)> {
        let library = matches!(self.screen.trail.as_slice(), [Source::Library]);
        if !library || !self.chipped() || self.body().1 < LEAST_HEIGHT {
            return Vec::new();
        }
        let played = played::all();
        if played.is_empty() {
            return Vec::new();
        }
        let listing = self.listing();
        let room = usize::from(self.body().0).saturating_sub(3 + LABEL.len());
        let mut used = 0;
        let found = played.iter().filter_map(|one| {
            let uri = one.uri.clone();
            let row = listing.rows.iter().find(|row| row.uri == uri);
            let name = row.map_or_else(|| one.name.clone(), |row| row.name.clone());
            let source = if uri.ends_with(":collection") {
                Source::Liked
            } else if uri.starts_with("spotify:album:") {
                Source::Album {
                    uri,
                    name: name.clone(),
                }
            } else if uri.starts_with("spotify:artist:") {
                Source::Artist {
                    uri,
                    name: name.clone(),
                }
            } else if uri.contains(":playlist:") {
                Source::Playlist {
                    uri,
                    name: name.clone(),
                }
            } else {
                return None;
            };
            (!name.is_empty()).then_some((name, source))
        });
        found
            .take(MOST)
            .take_while(|(name, _)| {
                used += width(name) + width(GAP);
                used <= room + width(GAP)
            })
            .collect()
    }

    /// The rows that what was played takes above the list.
    pub(super) fn shelf_rows(&self) -> u16 {
        u16::from(!self.recent_shelf().is_empty())
    }

    pub(super) fn draw_shelf(&self, frame: &mut Frame) {
        let all = self.recent_shelf();
        if all.is_empty() {
            return;
        }
        let dim = Style::plain().dim();
        line(frame, 3, RECENT_ROW, LABEL, dim.clone());
        let mut x = 3 + u16::try_from(LABEL.len()).unwrap_or(0);
        for (at, (name, _)) in all.iter().enumerate() {
            if at > 0 {
                line(frame, x, RECENT_ROW, GAP, dim.clone());
                x += u16::try_from(width(GAP)).unwrap_or(0);
            }
            let style = if self.screen.shelf == Some(at) {
                accent_fill()
            } else {
                Style::plain()
            };
            line(frame, x, RECENT_ROW, name, style);
            x += u16::try_from(width(name)).unwrap_or(0);
        }
    }

    /// Left and right change the chip. Up from the first row goes to what was played, where left
    /// and right choose. `true` if the key was for either.
    pub(super) fn shelf_key(&mut self, event: &KeyEvent) -> bool {
        if !self.chipped() || event.ctrl || event.alt {
            return false;
        }
        let all = self.recent_shelf();
        let key = event.key.as_str();
        if let Some(at) = self.screen.shelf.filter(|_| !all.is_empty()) {
            let at = at.min(all.len() - 1);
            match key {
                "Left" => self.screen.shelf = Some(at.saturating_sub(1)),
                "Right" => self.screen.shelf = Some((at + 1).min(all.len() - 1)),
                "Enter" => self.open(all[at].1.clone()),
                "Down" | "j" | "Esc" => self.screen.shelf = None,
                "Up" | "k" => {}
                // Anything else is for the rows.
                _ => {
                    self.screen.shelf = None;
                    return false;
                }
            }
            return true;
        }
        let step = match key {
            "Right" => 1,
            "Left" => CHIPS.len() - 1,
            "Up" | "k" if self.screen.list.selected == 0 && !all.is_empty() => {
                self.screen.shelf = Some(0);
                return true;
            }
            _ => return false,
        };
        self.disarm();
        let on = self.chip();
        let at = CHIPS.iter().position(|&chip| chip == on).unwrap_or(0);
        self.set_chip(CHIPS[(at + step) % CHIPS.len()]);
        true
    }

    /// `true` if the click was on a chip or on what was played.
    pub(super) fn shelf_mouse(&mut self, event: &MouseEvent) -> bool {
        if !self.chipped() || event.kind != MouseKind::Down {
            return false;
        }
        let over = |x: u16, text: &str| {
            (usize::from(x)..usize::from(x) + width(text)).contains(&usize::from(event.x))
        };
        if event.y == CHIPS_ROW {
            let Some((_, chip)) = chips().find(|&(x, chip)| over(x, label(chip))) else {
                return false;
            };
            // A second click shows all again.
            let next = (self.chip() != Some(chip)).then_some(chip);
            self.set_chip(next);
            return true;
        }
        let all = self.recent_shelf();
        if event.y != RECENT_ROW || all.is_empty() {
            return false;
        }
        let mut x = 3 + u16::try_from(LABEL.len()).unwrap_or(0);
        for (name, source) in all {
            if over(x, &name) {
                self.open(source);
                break;
            }
            x += u16::try_from(width(&name) + width(GAP)).unwrap_or(0);
        }
        true
    }

    /// Puts the library in the order that it was left in.
    pub(super) fn restore_order(&mut self, source: &Source) {
        if *source != Source::Library {
            return;
        }
        let order: Order = store::read(&store::path(ORDER)).unwrap_or_default();
        self.screen.sort = order.sort;
        self.screen.reverse = order.reverse;
    }

    /// Keeps the order of the library, if that is what is sorted.
    pub(super) fn keep_order(&self, listing: &Listing) {
        if listing.source == Some(Source::Library) {
            let order = Order {
                sort: self.screen.sort,
                reverse: self.screen.reverse,
            };
            // If this fails, it opens as before.
            let _ = store::write(&store::path(ORDER), &order);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{api::Found, background, testing};
    use rexkit_block::RexBlock;

    fn playlist(name: &str) -> Found {
        Found {
            kind: "playlist".to_owned(),
            name: name.to_owned(),
            uri: format!("spotify:playlist:{name}"),
            ..Found::default()
        }
    }

    fn arrive() {
        Listing::update(|listing| {
            listing.loading = false;
            let part = Found {
                name: "Liked Songs".to_owned(),
                opens: Some(Source::Liked),
                ..Found::default()
            };
            listing.rows = vec![part, playlist("b"), playlist("a")];
        });
    }

    fn library() -> Spotify {
        let mut pane = testing::pane();
        pane.on_resize(80, 30);
        pane.open(Source::Library);
        arrive();
        pane
    }

    /// Opening the library in the background asks what was played.
    fn played() {
        testing::reply(200, r#"{"items":[]}"#);
        testing::reply(
            200,
            r#"{"items":[{"context":{"uri":"spotify:playlist:a"}},
            {"context":{"uri":"spotify:album:x"},"track":{"album":{"uri":"spotify:album:x","name":"Ex"}}}]}"#,
        );
        let generation = Listing::load().generation.to_string();
        assert!(background::run(&["list", "\"Library\"", "0", &generation]));
        assert!(testing::requests()[1].url.contains("recently-played"));
    }

    fn press(pane: &mut Spotify, keys: &[&str]) {
        for key in keys {
            pane.on_key(testing::key(key));
        }
    }

    fn shown(pane: &Spotify) -> Vec<String> {
        let listing = pane.listing();
        super::super::view::visible(&listing, &pane.screen)
            .iter()
            .map(|&at| listing.rows[at].name.clone())
            .collect()
    }

    #[test]
    fn chips_show_one_type_and_back() {
        let mut pane = library();
        assert!(testing::screen_of(&pane, 80, 30).contains(" Playlists "));
        press(&mut pane, &["Right"]);
        assert_eq!(shown(&pane), ["b", "a"]);
        press(&mut pane, &["Right"]);
        assert_eq!(pane.screen.trail, [Source::SavedAlbums]);
        // Still a screen of the tab, and not a page.
        assert!(!pane.is_page());
        assert!(testing::screen_of(&pane, 80, 30).contains(" Library "));
        press(&mut pane, &["Right"]);
        assert_eq!(pane.screen.trail, [Source::FollowedArtists]);
        press(&mut pane, &["Right"]);
        assert_eq!(pane.screen.trail, [Source::Library]);
        arrive();
        assert_eq!(shown(&pane).len(), 3);
        press(&mut pane, &["Left"]);
        assert_eq!(pane.screen.trail, [Source::FollowedArtists]);
        // A click turns one on, and a second one off.
        let click = |pane: &mut Spotify, x| {
            pane.on_mouse(testing::mouse(MouseKind::Down, x, CHIPS_ROW));
        };
        click(&mut pane, 16);
        assert_eq!(pane.screen.trail, [Source::SavedAlbums]);
        click(&mut pane, 16);
        assert_eq!(pane.screen.trail, [Source::Library]);
    }

    #[test]
    fn what_was_played_is_above_the_library() {
        let mut pane = library();
        assert_eq!(pane.shelf_rows(), 0);
        played();
        pane.open(Source::Library);
        pane.screen.trail = vec![Source::Library];
        arrive();
        assert_eq!(pane.shelf_rows(), 1);
        assert!(testing::screen_of(&pane, 80, 30).contains("Recent: "));
        press(&mut pane, &["Up", "Right", "Right", "Left", "Up", "Down"]);
        assert_eq!(pane.screen.shelf, None);
        press(&mut pane, &["Up", "Right", "Enter"]);
        assert!(matches!(
            pane.screen.trail.last(),
            Some(Source::Album { name, .. }) if name == "Ex"
        ));
        press(&mut pane, &["Esc"]);
        arrive();
        press(&mut pane, &["Up", "s"]);
        assert_eq!(pane.screen.shelf, None);
        // A click on the first name, which is that of the playlist's row.
        pane.on_mouse(testing::mouse(MouseKind::Down, 11, RECENT_ROW));
        assert!(matches!(
            pane.screen.trail.last(),
            Some(Source::Playlist { name, .. }) if name == "a"
        ));
    }

    #[test]
    fn the_library_keeps_its_order_and_sorts_by_what_was_played() {
        let mut pane = library();
        played();
        arrive();
        press(&mut pane, &["s", "s", "s"]);
        assert_eq!(shown(&pane), ["Liked Songs", "a", "b"]);
        assert!(testing::screen_of(&pane, 80, 30).contains("sort: recently played"));
        pane.open(Source::Liked);
        assert_eq!(pane.screen.sort, Sort::List);
        pane.screen.trail.clear();
        pane.open(Source::Library);
        assert_eq!(pane.screen.sort, Sort::Recent);
        assert!(Listing::load().all);
        arrive();
        press(&mut pane, &["s"]);
        assert_eq!(pane.screen.sort, Sort::List);
    }
}
