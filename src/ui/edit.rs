//! The edit form of a playlist. So far it only asks for the name.

use super::{Mode, Spotify, ACCENT};
use rexkit_block::{Frame, KeyEvent, MouseEvent, Span, Style};
use serde::{Deserialize, Serialize};

/// What is being edited. The name is typed into `Screen::input`.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(super) struct Form {
    /// The playlist's URI, or nothing for a new one.
    pub(super) uri: String,
}

impl Spotify {
    /// Asks for the name of the playlist at `uri`, which is `name` now.
    pub(super) fn edit_name(&mut self, uri: String, name: String) {
        self.screen.input.set(name);
        self.screen.mode = Mode::Edit(Form { uri });
    }

    pub(super) fn draw_edit(&self, frame: &mut Frame) {
        let cells = usize::from(frame.width.saturating_sub(4));
        let mut title = vec![Span::styled("Playlist name: ", Style::plain().fg(ACCENT))];
        let (rows, at) = self.screen.input.rows(cells.saturating_sub(15).max(1));
        title.extend(rows.into_iter().nth(at).unwrap_or_default());
        let help = "enter to save the name · esc to cancel";
        self.draw_list_under(frame, Some((title, help)));
    }

    pub(super) fn edit_key(&mut self, event: &KeyEvent) {
        self.disarm();
        match event.key.as_str() {
            "Esc" => self.screen.mode = Mode::Browse,
            "Enter" => self.submit_name(),
            _ => {
                self.screen.input.on_key(event);
            }
        }
    }

    pub(super) fn edit_mouse(&mut self, event: &MouseEvent) {
        self.list_mouse(event);
    }

    pub(super) fn edit_paste(&mut self, text: &str) {
        self.screen.input.insert(&text.replace(['\r', '\n'], " "));
    }

    fn submit_name(&mut self) {
        let name = self.screen.input.text().trim().to_owned();
        let Mode::Edit(form) = &self.screen.mode else {
            return;
        };
        if name.is_empty() {
            return;
        }
        let uri = form.uri.clone();
        self.screen.mode = Mode::Browse;
        if uri.is_empty() {
            self.start(&["create", &name]);
        } else {
            self.start(&["rename", &uri, &name]);
        }
    }
}
