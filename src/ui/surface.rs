//! The dark panels of the Spotify layout: the library, the view and the now-playing panel, each with
//! round corners, on a darker canvas that shows between them.
//!
//! They are painted over the finished parts, so no part has to know of them.

use super::layout::Rect;
use crate::settings::{self, Layout, Settings};
use rexkit_block::{DrawOp, Frame, Span, Style};

/// The color between the panels. `None` where there are none.
pub(super) fn canvas(set: &Settings) -> Option<&'static str> {
    let shown = set.layout == Layout::Spotify && !set.terminal_colors && !set.high_contrast;
    set.palette().canvas.filter(|_| shown)
}

/// The background that the last fill of a row gave the cell.
fn behind(frame: &Frame, x: u16, y: u16) -> Option<String> {
    let fills = |op: &&DrawOp| {
        let [span] = op.spans.as_slice() else {
            return false;
        };
        let cells = span.text.len();
        let blank = span.text.bytes().all(|byte| byte == b' ');
        op.y == y
            && blank
            && (usize::from(op.x)..usize::from(op.x) + cells).contains(&usize::from(x))
    };
    let fill = frame.ops.iter().rev().find(fills)?;
    fill.spans[0].style.as_ref()?.bg.clone()
}

/// Puts each card under what is drawn in it, and rounds its corners.
pub(super) fn paint(frame: &mut Frame, cards: &[Rect]) {
    let set = settings::get();
    let Some(canvas) = canvas(&set) else {
        return;
    };
    let palette = set.palette();
    let (Some(surface), Some(text), Some(muted)) =
        (palette.background, palette.text, palette.muted)
    else {
        return;
    };
    let cards = || {
        cards
            .iter()
            .filter(|card| card.width > 1 && card.height > 1)
    };
    for op in &mut frame.ops {
        let inside = cards().any(|card| card.contains(op.x, op.y));
        if !inside {
            continue;
        }
        for span in &mut op.spans {
            // What the Lua reads is left as it is.
            if span.text.starts_with('\u{1}') {
                continue;
            }
            let style = span.style.get_or_insert_with(Style::plain);
            if style.bg.is_some() {
                continue;
            }
            style.bg = Some(surface.to_owned());
            if style.fg.is_none() {
                let words = if style.dim { muted } else { text };
                style.fg = Some(words.to_owned());
                style.dim = false;
            }
        }
    }
    // First, so that the tint of a cover stays over it.
    let fills = cards().flat_map(|card| {
        let blank = " ".repeat(usize::from(card.width));
        (card.y..card.y + card.height).map(move |y| DrawOp {
            x: card.x,
            y,
            spans: vec![Span::styled(blank.clone(), Style::plain().bg(surface))],
        })
    });
    frame.ops.splice(0..0, fills);
    for card in cards() {
        let (right, bottom) = (card.x + card.width - 1, card.y + card.height - 1);
        let corners = [
            (card.x, card.y, "▗"),
            (right, card.y, "▖"),
            (card.x, bottom, "▝"),
            (right, bottom, "▘"),
        ];
        for (x, y, glyph) in corners {
            let color = behind(frame, x, y).unwrap_or_else(|| surface.to_owned());
            frame.print_styled(x, y, glyph, Style::plain().fg(color).bg(canvas));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{testing, theme::Theme};

    const CARD: Rect = Rect {
        x: 3,
        y: 1,
        width: 10,
        height: 3,
    };

    fn painted(change: impl FnOnce(&mut Settings)) -> Frame {
        testing::login();
        assert!(settings::update(change).is_ok());
        let mut frame = Frame::new(20, 5);
        frame.print_text(4, 2, "in");
        frame.print_styled(4, 3, "faint", Style::plain().dim());
        frame.print_text(1, 5, "out");
        paint(&mut frame, &[CARD]);
        frame
    }

    fn style_of(frame: &Frame, text: &str) -> Style {
        let span = frame
            .ops
            .iter()
            .flat_map(|op| &op.spans)
            .find(|span| span.text == text);
        span.and_then(|span| span.style.clone()).unwrap_or_default()
    }

    #[test]
    fn what_is_in_a_card_gets_its_colors_and_corners() {
        let frame = painted(|set| {
            set.layout = Layout::Spotify;
            set.set_theme(Theme::Spotify);
        });
        assert_eq!(style_of(&frame, "in").bg.as_deref(), Some("#121212"));
        assert_eq!(style_of(&frame, "faint").fg.as_deref(), Some("#b3b3b3"));
        assert_eq!(style_of(&frame, "out"), Style::plain());
        let corner = style_of(&frame, "▘");
        assert_eq!(corner.fg.as_deref(), Some("#121212"));
        assert_eq!(corner.bg.as_deref(), Some("#000000"));
    }

    #[test]
    fn there_are_none_in_other_layouts_or_without_colors() {
        for change in [
            |set: &mut Settings| set.set_theme(Theme::Spotify),
            |set: &mut Settings| set.layout = Layout::Spotify,
            |set: &mut Settings| {
                set.layout = Layout::Spotify;
                set.set_theme(Theme::Spotify);
                set.terminal_colors = true;
            },
        ] {
            let fresh = |set: &mut Settings| {
                *set = Settings::default();
                change(set);
            };
            assert_eq!(painted(fresh).ops.len(), 3);
        }
    }
}
