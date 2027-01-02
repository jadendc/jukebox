//! The help screen: every key, on cards that stand side by side where there is room.

use super::{accent, cells, chrome::quiet_fill, info, nav::draw_page_header, Spotify};
use crate::settings;
use rexkit_block::{
    widgets::{truncate, width},
    Frame, KeyEvent, Style,
};

/// A key and what it does. Without a key, it is the heading of a card. Keys that are apart by two
/// spaces show as caps of their own.
const KEYS: &[(&str, &str)] = &[
    ("", "Playback"),
    ("space", "play or pause"),
    ("n  p", "next, previous"),
    ("left  right", "seek 10 s, or 15 s in episodes and chapters"),
    ("up  down  +  -", "volume"),
    ("s  x", "shuffle, repeat"),
    ("0 - 9", "seek to 0% - 90%, also in lists and pages"),
    ("U", "back to what played before, same spot"),
    ("z", "sleep timer: 15 to 60 min, end of song or album"),
    ("D", "start DJ"),
    ("", "Go to"),
    ("/  b  q", "search, library, queue"),
    ("H", "home, in the spotify-like and compact layouts"),
    ("h", "history"),
    ("u", "back to the playing list"),
    ("l", "lyrics, on every screen"),
    ("d", "devices"),
    (",", "settings"),
    ("tab", "in settings: next section"),
    ("r", "refresh"),
    ("", "This song"),
    (".", "actions: like, add, album, artist, copy"),
    ("g  w  click name", "about the song, about the artist"),
    ("f  i", "save, add to a playlist"),
    ("a  t", "album, artist"),
    ("o", "open in the Spotify app, or on the web"),
    ("y", "copy the link"),
    ("Y", "copy artist, song and link"),
    ("", "Panels"),
    ("B  N", "hide or show sidebar, now-playing panel"),
    ("drag a line", "resize the sidebar or now-playing panel"),
    (
        "j  k  wheel",
        "scroll the songs under the player, home back",
    ),
    ("", "Mouse"),
    ("click", "tabs, buttons, progress bar, device"),
    ("click wheel", "set or step the volume slider"),
    ("click − +", "volume by one step, set in settings"),
    ("click ♪", "mute, or back to the volume before"),
    ("click end time", "show the time left, or the length"),
    ("click ? ⚙", "help, settings: top right"),
    ("right click", "actions for what is under it"),
    ("double click", "play a row, outside the classic layout"),
    ("", "List"),
    ("enter  esc", "open or play, go back"),
    ("<  >", "back, forward through screens; anywhere"),
    ("tab  shift+tab", "next, previous tab on top"),
    ("up  down  j  k", "move; also PgUp PgDn Home End"),
    ("/", "search"),
    ("p  e", "play, add to the queue"),
    ("f", "save or follow; unfollowing yours deletes it"),
    ("i", "add to a playlist"),
    ("x  [ ]", "remove from the playlist, move up or down"),
    ("c  m", "new playlist, edit playlist"),
    ("a  t", "album, first artist of the row"),
    ("P", "pin or unpin a playlist in your library"),
    ("down  x", "recent searches: choose one, forget it"),
    ("delete", "in the box under the search box, forget one"),
    ("q  h  d", "in a wide pane: a drawer, again to shut it"),
    ("o  y", "open in Spotify, copy the link"),
    ("s  S", "sort, reverse"),
    ("O", "sort and view menu of a playlist"),
    ("v", "filter: enter keeps it, esc clears it"),
    ("' letter", "jump to the next row that starts with it"),
    ("left  right", "type of search result, or of your library"),
    ("up", "from the top of your library: recently played"),
    ("paste", "in search: open a Spotify link or URI"),
    ("z", "sleep timer"),
    (
        "space  click left",
        "pick songs; e queues, i adds, esc clears",
    ),
    ("click a column", "sort by it, reverse, back"),
    ("r", "try again, when a list failed"),
    ("", "Typing"),
    ("ctrl+w  ctrl+u", "delete a word, delete to the start"),
    ("ctrl+a  ctrl+e", "go to the start, the end"),
    ("down", "leave the search box"),
    ("", "Lyrics"),
    ("l  esc", "open and close, close"),
    ("wheel", "scroll words that have no times"),
    ("up  down", "scroll in full view; also PgUp PgDn"),
    ("lyrics icons", "full screen, expand, menu, artist, close"),
];
/// The first row of the cards.
const TOP: u16 = 3;
/// The narrowest that a column of cards is, where there is more than one.
const COLUMN: u16 = 50;
const COLUMNS: u16 = 3;
/// Columns left at each side of the page, and between two cards.
const EDGE: u16 = 2;
/// The fewest columns for words beside their keys. With less, the keys have a row of their own.
const WORDS: usize = 14;
/// The rows that the keys of the arrows and the wheel move by.
const STEP: usize = 3;

/// One row of a column of cards: what is printed on it, each at its column of the card.
type Row = Vec<(u16, String, Style)>;

/// The card of `title`, `wide` columns wide, and the gap under it.
fn card(title: &str, keys: &[(&str, &str)], wide: u16) -> Vec<Row> {
    let set = settings::get();
    let fill = super::surface::canvas(&set)
        .and_then(|_| set.palette().background)
        .map(|under| super::popup::lighter(under, 14));
    let on_card = |style: Style| match &fill {
        Some(fill) if style.bg.is_none() => style.bg(fill.as_str()),
        _ => style,
    };
    let cap = if fill.is_some() {
        quiet_fill()
    } else {
        Style::plain().fg(accent())
    };
    let room = usize::from(wide.saturating_sub(4)).max(1);
    let heading = Style::plain().fg(accent()).bold();
    let mut rows = vec![Row::new(), Row::new(), Row::new()];
    rows[1].push((2, truncate(title, room), on_card(heading)));
    for &(key, about) in keys {
        let caps: Vec<String> = key.split("  ").map(|one| format!(" {one} ")).collect();
        let taken: usize = caps.iter().map(|one| width(one) + 1).sum();
        let beside = room.saturating_sub(taken) >= WORDS;
        let words = info::lines(about, if beside { room - taken } else { room });
        let mut of_key: Vec<Row> = words
            .into_iter()
            .map(|part| vec![(2, part, on_card(Style::plain()))])
            .collect();
        if !beside || of_key.is_empty() {
            of_key.insert(0, Row::new());
        }
        let mut x = wide
            .saturating_sub(u16::try_from(taken + 1).unwrap_or(wide))
            .max(2);
        for one in caps {
            let over = usize::from(wide.saturating_sub(x));
            let next = x + cells(&one) + 1;
            of_key[0].push((x, truncate(&one, over), on_card(cap.clone())));
            x = next;
        }
        rows.append(&mut of_key);
    }
    rows.push(Row::new());
    // What nothing is printed on is the card's too.
    for row in &mut rows {
        row.sort_by_key(|part| part.0);
        let mut at = 0;
        let mut gaps = Vec::new();
        for (x, text, _) in row.iter() {
            gaps.extend((*x > at).then(|| (at, *x - at)));
            at = x + cells(text);
        }
        gaps.extend((wide > at).then(|| (at, wide - at)));
        for (x, long) in gaps {
            let space = " ".repeat(usize::from(long));
            row.push((x, space, on_card(Style::plain())));
        }
    }
    rows.push(Row::new());
    rows
}

/// The cards for a page `columns` wide, each put in the column that is shortest so far: how wide
/// they are, and the rows of each column.
fn laid(columns: u16) -> (u16, Vec<Vec<Row>>) {
    let count = (columns / COLUMN).clamp(1, COLUMNS);
    let wide = (columns.saturating_sub(EDGE * (count + 1)) / count).max(1);
    let mut all: Vec<Vec<Row>> = (0..count).map(|_| Vec::new()).collect();
    let mut rest = KEYS;
    while let Some((&(_, title), after)) = rest.split_first() {
        let end = after.iter().position(|one| one.0.is_empty());
        let (keys, next) = after.split_at(end.unwrap_or(after.len()));
        if let Some(shortest) = all.iter_mut().min_by_key(|column| column.len()) {
            shortest.append(&mut card(title, keys, wide));
        }
        rest = next;
    }
    (wide, all)
}

/// How many rows the longest column takes, without the gap at its end.
fn tall(columns: &[Vec<Row>]) -> usize {
    let longest = columns.iter().map(Vec::len).max().unwrap_or(0);
    longest.saturating_sub(1)
}

impl Spotify {
    /// How many rows of cards fit, with one to spare for how to leave.
    fn help_rows(height: u16) -> usize {
        usize::from(height.saturating_sub(TOP)).max(1)
    }

    pub(super) fn draw_help(&self, frame: &mut Frame) {
        let rows = Self::help_rows(frame.height);
        let (wide, columns) = laid(frame.width);
        let more = tall(&columns);
        let keys = if rows < more {
            "esc back · PgUp PgDn or the wheel for more"
        } else {
            "esc back"
        };
        draw_page_header(frame, "Help", keys);
        let top = self.screen.help_top.min(more.saturating_sub(1));
        for (at, column) in (0..).zip(columns) {
            let left = 1 + EDGE + at * (wide + EDGE);
            for (y, row) in (TOP..).zip(column.into_iter().skip(top).take(rows)) {
                for (x, text, style) in row {
                    frame.print_styled(left + x, y, text, style);
                }
            }
        }
    }

    /// Moves the cards by `by` rows, no further than their last.
    pub(super) fn scroll_help(&mut self, by: isize) {
        let (width, height) = self.body();
        let last = tall(&laid(width).1).saturating_sub(Self::help_rows(height));
        let to = self.screen.help_top.saturating_add_signed(by);
        self.screen.help_top = to.min(last);
    }

    pub(super) fn help_key(&mut self, event: &KeyEvent) {
        let page = isize::try_from(Self::help_rows(self.body().1)).unwrap_or(1);
        let step = isize::try_from(STEP).unwrap_or(1);
        match event.key.as_str() {
            "?" | "Esc" | "Backspace" => self.screen.help = false,
            "Up" | "k" => self.scroll_help(-step),
            "Down" | "j" => self.scroll_help(step),
            "Pageup" => self.scroll_help(-page),
            "Pagedown" => self.scroll_help(page),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use rexkit_block::{MouseKind, RexBlock};

    #[test]
    fn scrolls_through_every_key() {
        testing::hints();
        let mut pane = testing::pane();
        testing::hints();
        pane.on_key(testing::key("?"));
        let mut seen = String::new();
        for _ in 0..KEYS.len() {
            seen += &testing::screen(&pane);
            pane.on_key(testing::key("Pagedown"));
        }
        assert!(seen.contains("for more"));
        for (key, about) in KEYS {
            for cap in key.split("  ") {
                assert!(seen.contains(cap), "{cap}");
            }
            assert!(seen.contains(about), "{about}");
        }
        // It stops with the last row at the bottom.
        let end = pane.screen.help_top;
        pane.on_key(testing::key("Down"));
        assert_eq!(pane.screen.help_top, end);
        pane.on_key(testing::key("Up"));
        assert_eq!(pane.screen.help_top, end - STEP);
        for _ in 0..KEYS.len() {
            pane.on_key(testing::key("Pageup"));
        }
        assert_eq!(pane.screen.help_top, 0);
        pane.on_mouse(testing::mouse(MouseKind::ScrollDown, 10, 10));
        assert_eq!(pane.screen.help_top, STEP);
        pane.on_mouse(testing::mouse(MouseKind::ScrollUp, 10, 10));
        assert_eq!(pane.screen.help_top, 0);
        pane.on_key(testing::key("Pagedown"));
        pane.on_key(testing::key("?"));
        assert!(!pane.screen.help);
        pane.on_key(testing::key("?"));
        assert_eq!(pane.screen.help_top, 0);
    }

    #[test]
    fn a_wide_pane_has_the_cards_side_by_side() {
        assert_eq!(laid(60).1.len(), 1);
        assert_eq!(laid(110).1.len(), 2);
        let (wide, columns) = laid(200);
        assert_eq!(columns.len(), 3);
        // No row reaches past its card.
        for (x, text, _) in columns.iter().flatten().flatten() {
            assert!(usize::from(*x) + width(text) <= usize::from(wide), "{text}");
        }
        // Too narrow for words beside their keys, they go under them.
        let (wide, columns) = laid(30);
        for (x, text, _) in columns.iter().flatten().flatten() {
            assert!(usize::from(*x) + width(text) <= usize::from(wide), "{text}");
        }
    }

    #[test]
    fn a_tall_pane_needs_no_scrolling() {
        testing::hints();
        let mut pane = testing::pane();
        testing::hints();
        pane.on_key(testing::key("?"));
        let mut frame = Frame::new(200, 90);
        pane.draw_help(&mut frame);
        assert!(frame.ops.len() > KEYS.len());
        assert!(!frame
            .ops
            .iter()
            .any(|op| testing::text_of(op).contains("for more")));
    }
}
