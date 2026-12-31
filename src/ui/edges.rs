//! The lines that set the sidebar and the panel apart, which are dragged to resize them, and the
//! keys that hide them.

use super::Spotify;
use crate::settings::{self, Settings};
use rexkit_block::{Frame, MouseEvent, MouseKind, Style};
use serde::{Deserialize, Serialize};

/// The least and most columns that each can be given.
pub(super) const SIDE_LIMITS: (u16, u16) = (20, 50);
pub(super) const PANEL_LIMITS: (u16, u16) = (30, 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Edge {
    Side,
    Panel,
}

/// A line down column `x`, to the last row of the frame's own.
pub(super) fn draw(frame: &mut Frame, x: u16) {
    // Between panels, the canvas parts them.
    if super::surface::canvas(&settings::get()).is_some() {
        return;
    }
    for y in 1..frame.height {
        frame.print_styled(x, y, "│", Style::plain().dim());
    }
}

impl Spotify {
    fn change_settings(&mut self, change: impl FnOnce(&mut Settings)) {
        if let Err(err) = settings::update(change) {
            self.report.problem = Some(err.to_string());
        }
    }

    pub(super) fn hide_key(&mut self, key: &str) {
        self.change_settings(|set| {
            let hidden = if key == "B" {
                &mut set.hide_side
            } else {
                &mut set.hide_panel
            };
            *hidden = !*hidden;
        });
    }

    fn edge_at(&self, event: &MouseEvent) -> Option<Edge> {
        let areas = self.areas_for(self.size);
        if !self.logged_in || event.y >= areas.view.1 + areas.top {
            return None;
        }
        // Folded, the sidebar has one width.
        if areas.side > 0 && event.x == areas.side && !settings::get().fold_side {
            Some(Edge::Side)
        } else {
            let panel =
                areas.panel > super::layout::RAIL && event.x == areas.side + areas.view.0 + 1;
            panel.then_some(Edge::Panel)
        }
    }

    /// `true` if the event was for a line that is pressed or dragged.
    pub(super) fn edge_mouse(&mut self, event: &MouseEvent) -> bool {
        let held = match event.kind {
            MouseKind::Down => {
                self.screen.resizing = self.edge_at(event);
                self.screen.resizing
            }
            MouseKind::Drag => self.screen.resizing,
            MouseKind::Up => self.screen.resizing.take(),
            _ => None,
        };
        let Some(edge) = held else {
            return false;
        };
        self.thrown_away = true;
        if event.kind == MouseKind::Drag {
            self.resize_to(edge, event.x);
        }
        true
    }

    /// Moves the line to column `x`, as far as the limits and the view let it.
    fn resize_to(&mut self, edge: Edge, x: u16) {
        let areas = self.areas_for(self.size);
        let (asked, other, (least, most)) = match edge {
            Edge::Side => (x, areas.panel, SIDE_LIMITS),
            Edge::Panel => (
                (self.size.0 + 1).saturating_sub(x),
                areas.side,
                PANEL_LIMITS,
            ),
        };
        let room = self.size.0.saturating_sub(super::layout::MIDDLE + other);
        let width = asked.min(room).clamp(least, most);
        self.change_settings(|set| match edge {
            Edge::Side => set.side_width = width,
            Edge::Panel => set.panel_width = width,
        });
    }
}
