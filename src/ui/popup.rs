//! The actions menu as a small box over what shows, where the pointer is, as Spotify's app has it.
//! Small panes and the classic layout give it the whole view instead.

use super::{
    chrome::accent_fill,
    menu::{Act, Menu},
    truncate, Spotify,
};
use crate::settings::{self, Layout};
use rexkit_block::{widgets::width, Frame, MouseEvent, MouseKind, Style};

/// The smallest pane that has room for a box beside what it is about.
const LEAST: (u16, u16) = (60, 24);
/// The narrowest and the widest box.
const WIDTHS: (u16, u16) = (30, 48);

/// A row of the box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    Top,
    Name,
    By,
    Rule,
    /// The choice with this number, and whether it is the empty row of a bigger target under it.
    Choice(usize, bool),
    Bottom,
}

struct Box_ {
    x: u16,
    y: u16,
    wide: u16,
    rows: Vec<Row>,
}

/// Choices of one kind stand together, with a rule between kinds.
const fn kind(act: Act) -> u8 {
    match act {
        Act::Play | Act::Previous => 0,
        Act::Like | Act::Queue | Act::Add | Act::Pin | Act::Station => 1,
        Act::Album | Act::Artist | Act::Info | Act::Cover => 2,
        Act::Open | Act::Browse | Act::Copy | Act::CopySong | Act::CopyImage => 3,
        Act::Remove | Act::Close => 4,
    }
}

const fn sign(act: Act) -> &'static str {
    match act {
        Act::Play => "▸",
        Act::Previous => "«",
        Act::Like => "♥",
        Act::Queue => "≡",
        Act::Add => "+",
        Act::Pin => "*",
        Act::Station => "◦",
        Act::Album => "●",
        Act::Artist => "○",
        Act::Info => "i",
        Act::Cover => "□",
        Act::Open | Act::Browse => "↗",
        Act::Copy | Act::CopySong | Act::CopyImage => "»",
        Act::Remove | Act::Close => "×",
    }
}

/// `color` with `by` added to each part, to stand out on itself.
pub(super) fn lighter(color: &str, by: u8) -> String {
    let part = |at: usize| {
        let read = color.get(at..at + 2);
        let byte = read.and_then(|hex| u8::from_str_radix(hex, 16).ok());
        byte.unwrap_or(0).saturating_add(by)
    };
    format!("#{:02x}{:02x}{:02x}", part(1), part(3), part(5))
}

impl Spotify {
    /// Whether the open menu is a box over the view, and not the whole of it.
    pub(super) fn popup(&self) -> bool {
        let set = settings::get();
        let menu = self.screen.menu.as_ref();
        menu.is_some_and(|menu| !menu.cover)
            && set.layout != Layout::Classic
            && super::surface::canvas(&set).is_some()
            && !self.screen.help
            && self.size.0 >= LEAST.0
            && self.size.1 >= LEAST.1
    }

    fn boxed_menu(&self, menu: &Menu) -> Box_ {
        let choices = self.choices(menu);
        let longest = choices.iter().map(|one| width(&one.1)).max().unwrap_or(0);
        let named = width(&menu.item.name);
        let wide = u16::try_from((longest + 8).max(named + 4)).unwrap_or(WIDTHS.1);
        let wide = wide.clamp(WIDTHS.0, WIDTHS.1);
        let big = settings::get().big_targets;
        let mut rows = vec![Row::Top, Row::Name];
        if !menu.item.by.is_empty() {
            rows.push(Row::By);
        }
        let mut last = None;
        for (at, &(act, _)) in choices.iter().enumerate() {
            if last != Some(kind(act)) {
                rows.push(Row::Rule);
                last = Some(kind(act));
            }
            rows.push(Row::Choice(at, false));
            if big {
                rows.push(Row::Choice(at, true));
            }
        }
        rows.push(Row::Bottom);
        // Too many for the pane: the ends of the list go, about the chosen one.
        let room = usize::from(self.size.1);
        while rows.len() > room {
            let head = rows.iter().position(|row| matches!(row, Row::Choice(..)));
            let first = head.filter(|&at| rows[at] != Row::Choice(menu.at, false));
            rows.remove(first.unwrap_or(rows.len() - 2));
        }
        let tall = u16::try_from(rows.len()).unwrap_or(self.size.1);
        let (x, y) = menu.anchor.map_or_else(
            || {
                (
                    (self.size.0.saturating_sub(wide)) / 2 + 1,
                    (self.size.1.saturating_sub(tall)) / 2 + 1,
                )
            },
            |(x, y)| {
                (
                    x.min((self.size.0 + 1).saturating_sub(wide)),
                    y.min((self.size.1 + 1).saturating_sub(tall)),
                )
            },
        );
        Box_ {
            x: x.max(1),
            y: y.max(1),
            wide,
            rows,
        }
    }

    pub(super) fn draw_popup(&self, frame: &mut Frame) {
        let Some(menu) = self.screen.menu.as_ref().filter(|_| self.popup()) else {
            return;
        };
        let it = self.boxed_menu(menu);
        let tall = u16::try_from(it.rows.len()).unwrap_or(frame.height);
        let palette = settings::get().palette();
        let ground = palette.button;
        let text = palette.text.unwrap_or("#ffffff");
        let muted = palette.muted.unwrap_or("#a7a7a7");
        let plain = Style::plain().fg(text).bg(ground);
        let faint = Style::plain().fg(muted).bg(ground);
        let edge = Style::plain().fg(lighter(ground, 48)).bg(ground);
        let raised = lighter(ground, 32);
        let inner = usize::from(it.wide - 2);
        let choices = self.choices(menu);
        let line =
            |left: &str, fill: &str, right: &str| format!("{left}{}{right}", fill.repeat(inner));
        for (y, row) in (it.y..).zip(&it.rows) {
            let (said, style) = match *row {
                Row::Top => {
                    frame.print_styled(it.x, y, line("╭", "─", "╮"), edge.clone());
                    continue;
                }
                Row::Bottom => {
                    frame.print_styled(it.x, y, line("╰", "─", "╯"), edge.clone());
                    continue;
                }
                Row::Rule => {
                    frame.print_styled(it.x, y, line("├", "─", "┤"), edge.clone());
                    continue;
                }
                Row::Name => (format!(" {}", menu.item.name), plain.clone().bold()),
                Row::By => (format!(" {}", menu.item.by), faint.clone()),
                Row::Choice(at, under) => {
                    let (act, says) = &choices[at];
                    let chosen = at == menu.at;
                    let style = if chosen {
                        plain.clone().bg(raised.clone()).bold()
                    } else {
                        plain.clone()
                    };
                    let said = if under {
                        String::new()
                    } else {
                        format!("  {}  {says}", sign(*act))
                    };
                    (said, style)
                }
            };
            let said = truncate(&said, inner);
            let pad = " ".repeat(inner.saturating_sub(width(&said)));
            frame.print_styled(it.x, y, "│", edge.clone());
            frame.print_styled(it.x + 1, y, format!("{said}{pad}"), style);
            frame.print_styled(it.x + it.wide - 1, y, "│", edge.clone());
        }
        if let Some(says) = self.report.note.as_deref() {
            let y = it.y + tall;
            if y <= frame.height {
                let says = truncate(says, inner);
                frame.print_styled(it.x + 1, y, says, accent_fill());
            }
        }
    }

    /// A click on a choice takes it, and one outside the box closes it.
    pub(super) fn popup_mouse(&mut self, event: &MouseEvent) {
        match event.kind {
            MouseKind::ScrollUp => return self.move_in_menu(-1),
            MouseKind::ScrollDown => return self.move_in_menu(1),
            MouseKind::Down => {}
            _ => return,
        }
        let Some(menu) = &self.screen.menu else {
            return;
        };
        let it = self.boxed_menu(menu);
        let row = event.y.checked_sub(it.y).map(usize::from);
        let row = row.and_then(|row| it.rows.get(row));
        if row.is_none() || !(it.x..it.x + it.wide).contains(&event.x) {
            self.screen.menu = None;
        } else if let Some(&Row::Choice(at, _)) = row {
            self.choose_in_menu(at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{api::Found, testing, theme::Theme};
    use rexkit_block::RexBlock;

    fn pane() -> Spotify {
        assert!(settings::update(|set| {
            set.layout = Layout::Spotify;
            set.set_theme(Theme::Spotify);
        })
        .is_ok());
        let mut pane = testing::pane();
        pane.on_resize(120, 40);
        pane
    }

    fn song() -> Found {
        Found {
            kind: "song".to_owned(),
            name: "So Long".to_owned(),
            by: "Ann".to_owned(),
            uri: "spotify:track:t".to_owned(),
            ..Found::default()
        }
    }

    #[test]
    fn is_a_box_over_the_view_where_the_pointer_was() {
        let mut pane = pane();
        pane.clicked = Some((20, 10));
        pane.menu_of(song(), String::new());
        assert!(pane.popup());
        let shown = testing::screen_of(&pane, 120, 40);
        assert!(
            shown.contains("╭") && shown.contains("Add to queue"),
            "{shown}"
        );
        let menu = pane.screen.menu.clone().map(|menu| menu.anchor);
        assert_eq!(menu, Some(Some((20, 10))));
        // At the edge it stays whole.
        pane.screen.menu = None;
        pane.clicked = Some((119, 39));
        pane.menu_of(song(), String::new());
        let it = pane.screen.menu.as_ref().map(|menu| pane.boxed_menu(menu));
        assert!(it.is_some_and(|it| it.x + it.wide <= 121));
    }

    #[test]
    fn a_click_outside_closes_it_and_one_on_a_choice_takes_it() {
        let mut pane = pane();
        pane.menu_of(song(), String::new());
        pane.on_mouse(testing::mouse(MouseKind::Down, 1, 1));
        assert!(pane.screen.menu.is_none());
        pane.menu_of(song(), String::new());
        let mut frame = Frame::new(120, 40);
        pane.render(&mut frame);
        let found = frame
            .ops
            .iter()
            .find(|op| testing::text_of(op).contains("Add to queue"));
        let (x, y) = found.map_or((0, 0), |op| (op.x, op.y));
        pane.on_mouse(testing::mouse(MouseKind::ScrollDown, x, y));
        pane.on_mouse(testing::mouse(MouseKind::Down, x + 4, y));
        assert!(pane.screen.menu.is_none());
        let started = testing::started();
        assert!(
            started.iter().any(|words| words[0] == "queue"),
            "{started:?}"
        );
    }

    #[test]
    fn the_panel_keeps_its_picture_beside_it() {
        let mut pane = pane();
        pane.shows_pictures = true;
        pane.on_resize(220, 50);
        crate::state::Report::update(|report| {
            report.playback = Some(crate::api::Playback {
                title: "So".to_owned(),
                uri: "spotify:track:t".to_owned(),
                image: "url".to_owned(),
                ..crate::api::Playback::default()
            });
        });
        let cover =
            serde_json::json!({ "url": "url", "pixels": "A".repeat(32 * 32 * 4), "png": true });
        assert!(crate::store::save("cover.json", &cover).is_ok());
        let mut pane = testing::pane();
        pane.shows_pictures = true;
        pane.on_resize(220, 50);
        let shown = || testing::screen_of(&pane, 220, 50).contains(crate::cover::MARKER);
        assert!(shown());
        pane.menu_of(song(), String::new());
        assert!(pane.popup());
        assert!(testing::screen_of(&pane, 220, 50).contains(crate::cover::MARKER));
    }

    /// A picture is made of cells, so the box printed after it hides only what it covers.
    #[test]
    fn it_is_drawn_after_what_it_covers() {
        let mut pane = pane();
        pane.clicked = Some((20, 10));
        pane.menu_of(song(), String::new());
        let mut frame = Frame::new(120, 40);
        pane.render(&mut frame);
        let last = frame.ops.last().map(testing::text_of).unwrap_or_default();
        assert!(last.contains('╯') || last.contains('│'), "{last}");
        assert_eq!(lighter("#102030", 16), "#203040");
    }
}
