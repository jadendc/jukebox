//! The settings as an app has them: the sections down the left, and beside them cards of settings,
//! each with its switch or choice at the right and what it does under it. For the wider layouts.

use super::{Key, Line, Section, SECTIONS};
use crate::settings::{self, Layout};
use crate::ui::{
    cells,
    chrome::{accent_fill, quiet_fill},
    info, Spotify,
};
use rexkit_block::{widgets::truncate, Frame, Style};

/// The least room for the sections beside their settings.
const LEAST: (u16, u16) = (64, 16);
/// The column of the sections, and of the settings beside them.
const RAIL: u16 = 3;
const LEFT: u16 = 22;
/// The columns of a section's name.
const NAMES: u16 = 15;
/// A row is no wider than this, so that a switch stays near its name.
const WIDEST: u16 = 84;
/// The first row under the page's header.
pub(super) const TOP: u16 = 4;

/// Whether a page this large is laid out this way.
pub(super) fn fits(columns: u16, height: u16) -> bool {
    settings::get().layout != Layout::Classic && columns >= LEAST.0 && height >= LEAST.1
}

/// The section at this place in the list at the left.
pub(super) fn section_at(x: u16, y: u16) -> Option<Section> {
    let row = y.checked_sub(TOP)?;
    let on = (RAIL..RAIL + NAMES).contains(&x) || settings::get().big_targets && x < LEFT - 2;
    let at = (on && row % 2 == 0).then_some(usize::from(row / 2))?;
    SECTIONS.get(at).map(|one| one.0)
}

/// The color of a card, where the theme paints the pane.
fn card() -> Option<String> {
    let set = settings::get();
    crate::ui::surface::canvas(&set)?;
    set.palette()
        .background
        .map(|under| crate::ui::popup::lighter(under, 14))
}

pub(super) fn draw_rail(frame: &mut Frame, on: Section) {
    let fill = card();
    for (y, (section, name, _)) in (TOP..).step_by(2).zip(SECTIONS) {
        let chosen = section == on;
        let style = match (&fill, chosen) {
            (Some(fill), true) => Style::plain().bg(fill.as_str()).bold(),
            (None, true) => crate::ui::chrome::chip_fill(),
            (_, false) => Style::plain().dim(),
        };
        frame.print_styled(
            RAIL,
            y,
            format!("{name:<width$}", width = usize::from(NAMES)),
            style,
        );
        if chosen {
            let accent = Style::plain().fg(settings::get().accent());
            frame.print_styled(RAIL - 2, y, "▌", accent);
        }
    }
}

/// How a value shows: a switch, a button, or a choice to turn.
fn control(key: Key, value: &str) -> (String, Style) {
    match (key, value) {
        (_, "on") => ("    ● ".to_owned(), accent_fill()),
        (_, "off") => (" ○    ".to_owned(), quiet_fill()),
        (Key::Defaults, "") => (" restore ".to_owned(), quiet_fill()),
        (Key::Forget, kept) => (format!(" clear · {kept} "), quiet_fill()),
        (Key::Defaults | Key::Sleep, value) => (format!(" {value} "), quiet_fill()),
        (_, value) => (format!(" ‹ {value} › "), quiet_fill()),
    }
}

impl Spotify {
    /// The lines of the settings beside the sections, and the chosen row's.
    pub(super) fn page_lines(&self, columns: u16) -> (Vec<Line>, (usize, usize)) {
        let dim = Style::plain().dim();
        let width = columns.saturating_sub(LEFT + 1).min(WIDEST);
        let accented = Style::plain().fg(settings::get().accent());
        let mut lines: Vec<Line> = Vec::new();
        let mut chosen = (0, 0);
        for (at, one) in self.setting_rows().into_iter().enumerate() {
            let from = lines.len();
            let picked = one.key.is_some() && self.picked_setting() == one.key;
            if let Some(key) = one.key {
                let typed = &self.screen.hex;
                let typing = picked && matches!(key, Key::Lyric(_)) && !typed.is_empty();
                let (shown, style) = control(key, if typing { typed } else { &one.value });
                let name = if picked {
                    Style::plain().fg(settings::get().accent()).bold()
                } else {
                    Style::plain().bold()
                };
                let after = LEFT + cells(one.label) + 2;
                let x = (LEFT + width).saturating_sub(cells(&shown)).max(after);
                let mut line = vec![
                    (LEFT, one.label.to_owned(), name, at),
                    (x, shown, style, at),
                ];
                // The color itself, beside what it is typed as.
                if key == Key::Custom && x >= after + 3 {
                    line.push((x - 3, "██".to_owned(), accented.clone(), at));
                }
                if picked {
                    line.push((LEFT - 2, "▌".to_owned(), accented.clone(), at));
                }
                if lines.is_empty() {
                    lines.push(vec![(LEFT, String::new(), Style::plain(), at)]);
                }
                lines.push(line);
            } else {
                if at > 0 {
                    lines.push(Vec::new());
                }
                lines.push(vec![(
                    LEFT - 2,
                    one.label.to_owned(),
                    accented.clone().bold(),
                    at,
                )]);
                // The top of the card under it.
                lines.push(vec![(LEFT, String::new(), Style::plain(), at)]);
            }
            for note in &one.notes {
                for part in info::lines(note, usize::from(width.saturating_sub(10)).max(1)) {
                    lines.push(vec![(LEFT, part, dim.clone(), at)]);
                }
            }
            if picked {
                chosen = (from, lines.len());
            }
            if one.key.is_some() {
                // Room between settings.
                lines.push(vec![(LEFT, String::new(), Style::plain(), at)]);
            }
        }
        (lines, chosen)
    }

    /// The first line that shows, so that the chosen setting does.
    pub(super) fn page_top(height: u16, (from, to): (usize, usize)) -> usize {
        let room = usize::from((height + 1).saturating_sub(TOP));
        to.saturating_sub(room).min(from)
    }

    pub(super) fn draw_page(&self, frame: &mut Frame) {
        draw_rail(frame, self.screen.section);
        let (lines, chosen) = self.page_lines(frame.width);
        let top = Self::page_top(frame.height, chosen);
        let rows = self.setting_rows();
        let fill = card();
        let wide = frame.width.saturating_sub(LEFT + 1).min(WIDEST) + 4;
        for (y, spans) in (TOP..=frame.height).zip(lines.into_iter().skip(top)) {
            // Headings, and the empty line over each, are between the cards.
            let at = spans.first().map(|span| (span.0, span.3));
            let on_card = at.is_some_and(|(x, at)| {
                x >= LEFT - 2 && rows[at].key.is_some()
                    || x == LEFT && spans[0].1.is_empty() && rows[at].key.is_none()
            });
            let fill = fill.as_deref().filter(|_| on_card);
            if let Some(fill) = fill {
                let blank = " ".repeat(usize::from(wide));
                frame.print_styled(LEFT - 2, y, blank, Style::plain().bg(fill));
            }
            for (x, text, mut style, _) in spans {
                if text.is_empty() {
                    continue;
                }
                if let Some(fill) = fill.filter(|_| style.bg.is_none()) {
                    style = style.bg(fill);
                }
                let room = usize::from(frame.width.saturating_sub(x));
                frame.print_styled(x, y, truncate(&text, room), style);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use rexkit_block::{MouseKind, RexBlock};

    fn pane() -> Spotify {
        testing::login();
        assert!(settings::update(|set| set.layout = Layout::Spotify).is_ok());
        let mut pane = testing::pane();
        pane.on_resize(100, 40);
        pane.on_key(testing::key(","));
        pane
    }

    fn click(pane: &mut Spotify, text: &str) {
        let mut frame = Frame::new(100, 40);
        pane.render(&mut frame);
        let found = frame
            .ops
            .iter()
            .find(|op| testing::text_of(op).contains(text))
            .map(|op| (op.x, op.y));
        assert!(found.is_some(), "{text}: {}", testing::screen(pane));
        let (x, y) = found.unwrap_or_default();
        pane.on_mouse(testing::mouse(MouseKind::Down, x + 1, y));
    }

    #[test]
    fn sections_are_down_the_left_and_switches_at_the_right() {
        let mut pane = pane();
        let shown = testing::screen_of(&pane, 100, 40);
        assert!(
            shown.contains("Sharing") && shown.contains("‹ spotify-like ›"),
            "{shown}"
        );
        assert!(shown.contains(" ○    ") && shown.contains('▌'));
        click(&mut pane, "Unofficial");
        assert_eq!(pane.screen.section, Section::Unofficial);
        // The first switch is that of the DJ.
        click(&mut pane, " ○    ");
        assert!(settings::get().dj);
        assert!(testing::screen_of(&pane, 100, 40).contains("    ● "));
        // Between the sections is nothing.
        pane.on_mouse(testing::mouse(MouseKind::Down, RAIL, TOP + 1));
        assert_eq!(pane.screen.section, Section::Unofficial);
    }

    #[test]
    fn only_a_click_on_the_control_changes_a_setting() {
        let mut pane = pane();
        click(&mut pane, "Unofficial");
        let mut frame = Frame::new(100, 40);
        pane.render(&mut frame);
        let name = frame
            .ops
            .iter()
            .find(|op| testing::text_of(op).contains("Saved stations"))
            .map(|op| (op.x, op.y));
        let (x, y) = name.unwrap_or_default();
        let before = settings::get().stations;
        // Its name, and the room between that and the switch.
        for column in [x + 1, x + 30] {
            pane.on_mouse(testing::mouse(MouseKind::Down, column, y));
        }
        assert_eq!(settings::get().stations, before);
        // Bigger targets take the whole line.
        assert!(settings::update(|set| set.big_targets = true).is_ok());
        pane.on_mouse(testing::mouse(MouseKind::Down, x + 30, y));
        assert_ne!(settings::get().stations, before);
    }

    #[test]
    fn the_arrow_that_points_back_goes_back() {
        let mut pane = pane();
        let click_on = |pane: &mut Spotify, part: &str, past: u16| {
            let mut frame = Frame::new(100, 40);
            pane.render(&mut frame);
            let found = frame
                .ops
                .iter()
                .find(|op| testing::text_of(op).contains(part))
                .map(|op| (op.x, op.y));
            let (x, y) = found.unwrap_or_default();
            pane.on_mouse(testing::mouse(MouseKind::Down, x + past, y));
        };
        let first = settings::get().layout;
        click_on(&mut pane, "spotify-like ›", 1);
        assert_ne!(settings::get().layout, first);
    }

    #[test]
    fn every_section_keeps_to_the_page_with_the_chosen_row() {
        let mut pane = pane();
        for (section, ..) in SECTIONS {
            pane.screen.section = section;
            pane.screen.setting = 0;
            for _ in 0..30 {
                pane.on_key(testing::key("Down"));
                let mut frame = Frame::new(100, 20);
                pane.draw_page(&mut frame);
                assert!(frame.ops.iter().all(|op| op.y <= 20));
                assert!(
                    testing::screen_of(&pane, 100, 40).contains('▌'),
                    "{section:?}"
                );
            }
        }
        assert_eq!(Spotify::page_top(20, (0, 3)), 0);
        assert_eq!(control(Key::Sleep, "off").0, " ○    ");
        assert_eq!(control(Key::Defaults, "").0, " restore ");
        assert_eq!(control(Key::Forget, "2 kept").0, " clear · 2 kept ");
    }
}
