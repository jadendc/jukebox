//! The bar at the right of a long list, which can be clicked and dragged.

use super::{accent, table, Spotify};
use rexkit_block::{Frame, MouseEvent, MouseKind, Style};

/// Draws it in the last column, over the rows from `top`, where `page` of `total` show from `first`.
pub(super) fn draw(
    frame: &mut Frame,
    (top, height): (u16, u16),
    first: usize,
    page: usize,
    total: usize,
) {
    let rows = usize::from(height);
    if rows == 0 || total <= page {
        return;
    }
    let thumb = (rows * page / total).max(1);
    let from = (rows - thumb) * first.min(total - page) / (total - page);
    let x = frame.width;
    for (row, y) in (top..top + height).enumerate() {
        let (mark, style) = if (from..from + thumb).contains(&row) {
            ("┃", Style::plain().fg(accent()))
        } else {
            ("│", Style::plain().dim())
        };
        frame.print_styled(x, y, mark, style);
    }
}

impl Spotify {
    /// The first item to show for a press or drag on the bar in column `x`. `None` if the event is
    /// not for it.
    pub(super) fn scrollbar_mouse(
        &mut self,
        event: &MouseEvent,
        x: u16,
        (top, height): (u16, u16),
        page: usize,
        total: usize,
    ) -> Option<usize> {
        let on = match event.kind {
            MouseKind::Down => {
                event.x == x && (top..top + height).contains(&event.y) && total > page
            }
            MouseKind::Drag => self.screen.scrolling,
            _ => false,
        };
        self.screen.scrolling = on && table::on();
        if !self.screen.scrolling {
            return None;
        }
        let last = usize::from(height.saturating_sub(1)).max(1);
        let row = usize::from(event.y.saturating_sub(top)).min(last);
        Some(row * total.saturating_sub(page) / last)
    }
}
