//! The help screen: every key, a page at a time.

use super::{accent, line, nav::draw_page_header, Spotify};
use rexkit_block::{Frame, KeyEvent, Style};

/// A key and what it does. Without a key, it is the heading of a part.
const KEYS: &[(&str, &str)] = &[
    ("", "Player"),
    ("space", "play or pause"),
    ("n  p", "next, previous"),
    ("left  right", "seek 10 s, or 15 s in episodes and chapters"),
    ("up down + -", "volume"),
    ("s  x", "shuffle, repeat"),
    (
        "j  k  wheel",
        "scroll the songs under the player, home back",
    ),
    ("h", "history"),
    ("H", "home, in the spotify-like and compact layouts"),
    ("B  N", "hide or show sidebar, now-playing panel"),
    ("drag a line", "resize the sidebar or now-playing panel"),
    ("u", "back to the playing list"),
    (".", "actions: like, add, album, artist, copy"),
    ("g  w  click name", "about the song, about the artist"),
    (",", "settings"),
    ("tab", "in settings: next section"),
    ("d", "devices"),
    ("D", "start DJ"),
    ("r", "refresh"),
    ("o", "open in the Spotify app, or on the web"),
    ("y", "copy the link"),
    ("Y", "copy artist, song and link"),
    ("z", "sleep timer: 15 to 60 min, end of song or album"),
    ("0 - 9", "seek to 0% - 90%, also in lists and pages"),
    ("U", "back to what played before, same spot"),
    ("/  b  q", "search, library, queue"),
    ("l", "lyrics, on every screen"),
    ("click", "tabs, buttons, progress bar, device"),
    ("click wheel", "set or step the volume slider"),
    ("click − +", "volume by one step, set in settings"),
    ("click ♪", "mute, or back to the volume before"),
    ("click end time", "show the time left, or the length"),
    ("click ? ⚙", "help, settings: top right"),
    ("f  i", "save, add to a playlist"),
    ("a  t", "album, artist"),
    ("", "List"),
    ("enter  esc", "open or play, go back"),
    ("<  >", "back, forward through screens; anywhere"),
    ("tab  shift+tab", "next, previous tab on top"),
    ("up down j k", "move; also PgUp PgDn Home End"),
    ("/", "search"),
    ("p  e", "play, add to the queue"),
    ("f", "save or follow; unfollowing yours deletes it"),
    ("i", "add to a playlist"),
    ("x  [ ]", "remove from the playlist, move up or down"),
    ("c  m", "new playlist, edit playlist"),
    ("a  t", "album, first artist of the row"),
    ("P", "pin or unpin a playlist in your library"),
    ("down  x", "recent searches: choose one, forget it"),
    ("o  y", "open in Spotify, copy the link"),
    ("s  S", "sort, reverse"),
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
    ("up down", "scroll in full view; also PgUp PgDn"),
];
/// The first row of the keys.
const KEYS_ROW: u16 = 3;
/// Where the words about each key start.
const ABOUT_COLUMN: u16 = 20;

impl Spotify {
    /// How many keys fit, with a row to spare and one for how to leave.
    fn help_rows(height: u16) -> usize {
        usize::from(height.saturating_sub(KEYS_ROW + 1)).max(1)
    }

    pub(super) fn draw_help(&self, frame: &mut Frame) {
        let rows = Self::help_rows(frame.height);
        let keys = if rows < KEYS.len() {
            "esc back · PgUp PgDn for more"
        } else {
            "esc back"
        };
        draw_page_header(frame, "Help", keys);
        let shown = KEYS.iter().skip(self.screen.help_top).take(rows);
        for (row, &(key, about)) in (KEYS_ROW..).zip(shown) {
            if key.is_empty() {
                line(frame, 3, row, about, Style::plain().bold());
            } else {
                line(frame, 3, row, key, Style::plain().fg(accent()));
                line(frame, ABOUT_COLUMN, row, about, Style::plain());
            }
        }
    }

    pub(super) fn help_key(&mut self, event: &KeyEvent) {
        let page = Self::help_rows(self.body().1);
        let top = self.screen.help_top;
        match event.key.as_str() {
            "?" | "Esc" => self.screen.help = false,
            "Pageup" => self.screen.help_top = top.saturating_sub(page),
            "Pagedown" if top + page < KEYS.len() => self.screen.help_top = top + page,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use rexkit_block::RexBlock;

    #[test]
    fn pages_through_every_key() {
        testing::hints();
        let mut pane = testing::pane();
        testing::hints();
        pane.on_key(testing::key("?"));
        let mut seen = String::new();
        let pages = KEYS.len().div_ceil(Spotify::help_rows(24));
        for _ in 0..pages {
            seen += &testing::screen(&pane);
            pane.on_key(testing::key("Pagedown"));
        }
        assert!(seen.contains("PgUp PgDn for more"));
        for (key, about) in KEYS {
            assert!(seen.contains(key) && seen.contains(about), "{about}");
        }
        assert!(pane.screen.help_top < KEYS.len());
        for _ in 0..pages {
            pane.on_key(testing::key("Pageup"));
        }
        assert_eq!(pane.screen.help_top, 0);
        pane.on_key(testing::key("Pagedown"));
        pane.on_key(testing::key("?"));
        assert!(!pane.screen.help);
        pane.on_key(testing::key("?"));
        assert_eq!(pane.screen.help_top, 0);
    }

    #[test]
    fn a_tall_pane_needs_no_pages() {
        let mut pane = testing::pane();
        pane.on_key(testing::key("?"));
        let mut frame = Frame::new(80, 60);
        pane.draw_help(&mut frame);
        assert!(frame.ops.len() > KEYS.len());
    }
}
