//! The bar at the right of a long list, which can be clicked and dragged.

use super::{accent, table, Spotify};
use rexkit_block::{Frame, MouseEvent, MouseKind, Style};

/// The thumb on panels: gray, as the desktop app's, which a line of the accent color was not.
const THUMB: &str = "#5a5a5a";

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
    let paneled = super::surface::canvas(&crate::settings::get()).is_some();
    for (row, y) in (top..top + height).enumerate() {
        let (mark, style) = match (from..from + thumb).contains(&row) {
            true if paneled => ("│", Style::plain().fg(THUMB)),
            true => ("┃", Style::plain().fg(accent())),
            false if paneled => continue,
            false => ("│", Style::plain().dim()),
        };
        // On a tinted row it keeps the tint: Rex's padding takes the color of the last column, and
        // would otherwise show a dark bar beside the panel.
        let style = match super::chrome::washed(&frame.ops, (x, y)) {
            Some(behind) => style.bg(behind),
            None => style,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{settings, testing, theme::Theme};

    fn marks(theme: Theme) -> Vec<(String, Option<String>)> {
        assert!(settings::update(|set| {
            set.layout = settings::Layout::Spotify;
            set.set_theme(theme);
        })
        .is_ok());
        let mut frame = Frame::new(20, 10);
        // Rows count from 1.
        draw(&mut frame, (1, 10), 0, 5, 20);
        let mark = |op: &rexkit_block::DrawOp| {
            let style = op.spans.first().and_then(|span| span.style.clone());
            (testing::text_of(op), style.and_then(|style| style.fg))
        };
        frame.ops.iter().map(mark).collect()
    }

    #[test]
    fn the_thumb_keeps_the_tint_of_its_row() {
        let _pane = testing::pane();
        assert!(settings::update(|set| set.set_theme(Theme::Spotify)).is_ok());
        let mut frame = Frame::new(20, 10);
        frame.print_styled(1, 1, " ".repeat(20), Style::plain().bg("#351013"));
        draw(&mut frame, (1, 10), 0, 5, 20);
        let behind = |row: u16| {
            let thumb = frame.ops.iter().find(|op| (op.x, op.y) == (20, row));
            let style = thumb.and_then(|op| op.spans.first()?.style.clone());
            style.and_then(|style| style.bg)
        };
        assert_eq!(behind(1).as_deref(), Some("#351013"));
        assert_eq!(behind(2), None);
    }

    #[test]
    fn on_panels_it_is_a_quiet_thumb_without_a_track() {
        let _pane = testing::pane();
        let gray = Some(THUMB.to_owned());
        assert_eq!(marks(Theme::Spotify), vec![("│".to_owned(), gray); 2]);
        // Without panels the whole bar shows, in the accent color.
        assert_eq!(marks(Theme::Default).len(), 10);
    }
}
