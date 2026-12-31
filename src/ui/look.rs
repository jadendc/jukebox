//! The colors and symbols that the user chose, given to a finished frame. In one place, so that no
//! view can miss them.

use crate::settings;
use rexkit_block::{DrawOp, Frame, Span, Style};

/// A special glyph in ASCII, as wide as it was.
const fn ascii(glyph: char) -> char {
    match glyph {
        '▸' | '›' | '→' => '>',
        '◂' | '‹' => '<',
        '▮' | '│' => '|',
        '━' | '╾' => '=',
        '─' | '·' | '−' => '-',
        '●' => 'O',
        '♪' => 'V',
        '♥' => '*',
        '♡' => '+',
        '⌕' => '/',
        '⋯' => ':',
        '░' | '…' => '.',
        '↓' => 'v',
        '↑' | '⌂' => '^',
        '⇄' => 'x',
        '↻' => '@',
        other => other,
    }
}

/// Whether the span is part of a cover drawn with characters, whose colors are the picture.
fn art(span: &Span) -> bool {
    let colored = |style: &Style| style.fg.is_some() && style.bg.is_some();
    span.text.starts_with('▀') && span.style.as_ref().is_some_and(colored)
}

/// Leaves every color to the terminal. What was filled is marked by its letters instead.
fn terminal_colors(span: &mut Span) {
    let words = !span.text.trim().is_empty();
    if let Some(style) = &mut span.style {
        if style.bg.take().is_some() && words {
            style.bold = true;
            style.underline = true;
        }
        style.fg = None;
    }
}

/// Makes a finished frame look as asked.
pub(super) fn adapt(frame: &mut Frame) {
    let now = settings::get();
    let palette = now.palette();
    if !now.plain && !now.high_contrast && !now.terminal_colors && palette.text.is_none() {
        return;
    }
    // Under the panels, and behind what isn't in one.
    let under = super::surface::canvas(&now).or(palette.background);
    for span in frame.ops.iter_mut().flat_map(|op| &mut op.spans) {
        // What the Lua reads, such as a picture's path, is left as it is.
        if span.text.starts_with('\u{1}') {
            continue;
        }
        if now.high_contrast {
            if let Some(style) = &mut span.style {
                style.dim = false;
            }
        }
        if !art(span) {
            if now.terminal_colors {
                terminal_colors(span);
            } else if let Some(text) = palette.text {
                let style = span.style.get_or_insert_with(Style::plain);
                if style.fg.is_none() && style.bg.is_none() {
                    let color = if style.dim { palette.muted } else { None };
                    style.fg = Some(color.unwrap_or(text).to_owned());
                    style.dim = false;
                }
                if style.bg.is_none() {
                    style.bg = under.map(str::to_owned);
                }
            }
        }
        if now.plain {
            span.text = span.text.chars().map(ascii).collect();
        }
    }
    if let Some(background) = under.filter(|_| !now.terminal_colors) {
        // Under all else.
        let blank = " ".repeat(usize::from(frame.width));
        let rows = (1..=frame.height).map(|y| DrawOp {
            x: 1,
            y,
            spans: vec![Span::styled(blank.clone(), Style::plain().bg(background))],
        });
        frame.ops.splice(0..0, rows);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{cover, testing, theme::Theme};

    fn drawn() -> Frame {
        let mut frame = Frame::new(20, 3);
        frame.print_text(1, 1, "text · more");
        frame.print_styled(1, 2, "faint", Style::plain().dim());
        frame.print_styled(1, 3, " Play ", Style::plain().fg("#000000").bg("#f5a623"));
        frame.print_styled(8, 3, "▀", Style::plain().fg("#111111").bg("#222222"));
        frame.print_text(10, 3, format!("{} 1 1 1 a b", cover::MARKER));
        frame
    }

    fn after(change: impl FnOnce(&mut settings::Settings)) -> Vec<(String, Style)> {
        testing::login();
        assert!(settings::update(change).is_ok());
        let mut frame = drawn();
        adapt(&mut frame);
        let spans = frame.ops.into_iter().flat_map(|op| op.spans);
        spans
            .map(|span| (span.text, span.style.unwrap_or_default()))
            .collect()
    }

    #[test]
    fn plain_symbols_stay_apart() {
        assert_eq!(['·', '─', '−', '●'].map(ascii), ['-', '-', '-', 'O']);
        assert_eq!(['♥', '♡'].map(ascii), ['*', '+']);
    }

    #[test]
    fn the_usual_look_is_left_alone() {
        testing::login();
        let mut frame = drawn();
        adapt(&mut frame);
        assert_eq!(frame, drawn());
    }

    #[test]
    fn a_theme_paints_the_pane_and_its_text() {
        let spans = after(|now| now.set_theme(Theme::Nord));
        // A row of the background for each row of the pane.
        assert_eq!(spans.len(), 3 + drawn().ops.len());
        assert_eq!(spans[0].0.len(), 20);
        let style = |at: usize| {
            let style = &spans[3 + at].1;
            (style.fg.as_deref(), style.bg.as_deref(), style.dim)
        };
        assert_eq!(style(0), (Some("#d8dee9"), Some("#2e3440"), false));
        assert_eq!(style(1), (Some("#8f9bb3"), Some("#2e3440"), false));
        // Fills and covers keep their own, and a marker is not touched.
        assert_eq!(style(2), (Some("#000000"), Some("#f5a623"), false));
        assert_eq!(style(3), (Some("#111111"), Some("#222222"), false));
        assert_eq!(style(4), (None, None, false));
    }

    #[test]
    fn high_contrast_is_white_on_black() {
        let spans = after(|now| now.high_contrast = true);
        let style = &spans[4].1;
        assert_eq!(
            (style.fg.as_deref(), style.bg.as_deref(), style.dim),
            (Some("#ffffff"), Some("#000000"), false)
        );
    }

    #[test]
    fn the_terminals_colors_take_every_color_but_the_covers() {
        let spans = after(|now| {
            now.set_theme(Theme::Paper);
            now.terminal_colors = true;
            now.plain = true;
        });
        assert_eq!(spans.len(), drawn().ops.len());
        assert_eq!(spans[0].0, "text - more");
        let fill = &spans[2].1;
        assert_eq!((&fill.fg, &fill.bg), (&None, &None));
        assert!(fill.bold && fill.underline);
        assert_eq!(spans[3].1.fg.as_deref(), Some("#111111"));
    }
}
