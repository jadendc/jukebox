//! Who gets which part of the pane: the view, the lyrics over it, and below both the bar.
//!
//! The lyrics take room of their own, so that nothing of a view, and no picture, is under them.
//! Views are drawn from the top left corner into a smaller frame, and ask `body` how large it is.
//!
//! ```text
//! side            full            strip
//! view  │ lyrics  lyrics          view
//! ──────┴───────  ──────          ──────
//!                                 lyrics
//! bar             bar             bar
//! ```
//!
//! Columns and rows count from 1.

use super::{
    edges::{PANEL_LIMITS, SIDE_LIMITS},
    Spotify,
};
use crate::settings::{self, Layout, LyricLook, LyricMode, Settings};
use rexkit_block::Frame;

/// The columns that a view keeps beside the panel, or else the lyrics take all.
const BESIDE: u16 = 44;
/// The rows that a view keeps above the strip.
const ABOVE: u16 = 10;
/// The fewest rows of a strip: its title and two more.
const STRIP: u16 = 3;
/// The rows of a line of large letters.
const LARGE: u16 = 3;

/// A part of the pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Rect {
    pub(super) x: u16,
    pub(super) y: u16,
    pub(super) width: u16,
    pub(super) height: u16,
}

impl Rect {
    pub(super) fn contains(self, x: u16, y: u16) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Areas {
    /// The width and height of the frame that the view is drawn into. Its last row is the first
    /// that is not its own.
    pub(super) view: (u16, u16),
    pub(super) overlay: Option<Rect>,
    /// The lyrics take all, so no view is drawn or clicked.
    pub(super) hidden: bool,
    /// The columns of the sidebar left of the view, and of the panel right of it.
    pub(super) side: u16,
    pub(super) panel: u16,
    /// The rows of the top bar, above all of these.
    pub(super) top: u16,
}

/// The pane widths from which there is room for the sidebar, and for the panel too.
const SIDE_FROM: u16 = 110;
pub(super) const PANEL_FROM: u16 = 150;
const SIDE: u16 = 28;
const PANEL: u16 = 40;
/// The pane width from which there is room for the sidebar's covers alone.
const RAIL_FROM: u16 = 80;
/// The panel when it is collapsed: a strip with the button that opens it.
pub(super) const RAIL: u16 = 3;
/// Folded, the sidebar shows covers only.
pub(super) const FOLDED: u16 = 7;
/// The columns that the view keeps, however wide the others are asked to be.
pub(super) const MIDDLE: u16 = 70;

/// The columns of the sidebar and the panel in a pane this wide.
fn beside(width: u16, set: &Settings) -> (u16, u16) {
    // The file can be edited by hand.
    let or = |own: u16, usual: u16, (least, most): (u16, u16)| {
        let width = if own == 0 { usual } else { own };
        width.clamp(least, most)
    };
    let shows = |from: u16, hidden: bool| width >= from && !hidden;
    if set.layout == Layout::Classic {
        return (0, 0);
    }
    let left = if shows(SIDE_FROM, set.hide_side) {
        let asked = if set.fold_side {
            FOLDED
        } else {
            or(set.side_width, SIDE, SIDE_LIMITS)
        };
        asked.min(width.saturating_sub(MIDDLE))
    } else if super::surface::canvas(set).is_some() && shows(RAIL_FROM, set.hide_side) {
        FOLDED
    } else {
        0
    };
    let panel = if shows(PANEL_FROM, set.hide_panel) && set.layout == Layout::Spotify {
        or(set.panel_width, PANEL, PANEL_LIMITS).min(width.saturating_sub(MIDDLE + left))
    } else if super::surface::canvas(set).is_some() && shows(PANEL_FROM, false) {
        RAIL
    } else {
        0
    };
    (left, panel)
}

/// The columns of a drawer in a pane this wide, which takes the place of the panel.
fn drawer_width(width: u16) -> u16 {
    let mut set = (*settings::get()).clone();
    set.hide_panel = false;
    beside(width, &set).1
}

/// The rows that the strip asks for: a title, and its lines with the space between them.
fn strip_rows(look: &LyricLook) -> u16 {
    let lines = u16::from(look.strip_lines());
    // Plain symbols have no half blocks.
    let large = look.large && !settings::get().plain;
    let tall = if large { LARGE } else { 1 };
    1 + lines * tall + lines.saturating_sub(1) * u16::from(look.spacing())
}

/// Parts a pane of `width` columns, whose bar starts at row `footer`.
fn split(width: u16, footer: u16, look: &LyricLook) -> Areas {
    // The rows above the bar.
    let rows = footer.saturating_sub(1);
    let full = Areas {
        view: (width, footer),
        overlay: Some(Rect {
            x: 1,
            y: 1,
            width,
            height: rows,
        }),
        hidden: true,
        side: 0,
        panel: 0,
        top: 0,
    };
    match look.mode {
        LyricMode::Full => full,
        LyricMode::Side => {
            let panel = look.panel_width();
            if width < panel + BESIDE {
                return full;
            }
            let left = width - panel;
            Areas {
                view: (left, footer),
                overlay: Some(Rect {
                    x: left + 1,
                    y: 1,
                    width: panel,
                    height: rows,
                }),
                hidden: false,
                side: 0,
                panel: 0,
                top: 0,
            }
        }
        LyricMode::Strip => {
            let room = footer.saturating_sub(ABOVE);
            if room < STRIP {
                return full;
            }
            let strip = strip_rows(look).min(room);
            Areas {
                view: (width, footer - strip),
                overlay: Some(Rect {
                    x: 1,
                    y: footer - strip,
                    width,
                    height: strip,
                }),
                hidden: false,
                side: 0,
                panel: 0,
                top: 0,
            }
        }
    }
}

/// With panels, lyrics at the side or in a strip leave the top bar and the library where they are,
/// as the app does. At the side they take the place of what is playing.
fn dock(width: u16, top: u16, areas: Areas, set: &Settings) -> Areas {
    let Some(words) = areas.overlay.filter(|_| !areas.hidden) else {
        return areas;
    };
    let (left, panel) = beside(width, set);
    if words.x == 1 {
        return Areas {
            view: (width - left - panel, areas.view.1 - top),
            side: left,
            panel,
            top,
            ..areas
        };
    }
    // The library gives way, to its covers and then altogether, before the view does.
    let fits = |left: &u16| width - left >= words.width + BESIDE;
    let left = [left, left.min(FOLDED)].into_iter().find(fits).unwrap_or(0);
    Areas {
        view: (width - left - words.width, areas.view.1 - top),
        // Its first column parts it from the view.
        overlay: Some(Rect {
            x: words.x + 1,
            y: top + 1,
            width: words.width - 1,
            height: words.height - top,
        }),
        side: left,
        top,
        ..areas
    }
}

impl Spotify {
    /// The first row of the bar, or the last of the pane where there is none.
    fn footer_of(&self, size: (u16, u16)) -> u16 {
        size.1 - self.bar_rows(size).saturating_sub(1)
    }

    /// The row that the view gives up for the key hints. The tall bar and a pane without a bar
    /// have an empty one already.
    fn hint_rows(&self, size: (u16, u16)) -> u16 {
        let bar = self.bar_rows(size);
        u16::from(settings::get().key_hints && bar > 0 && !self.tall(size))
    }

    pub(super) fn footer_top(&self) -> u16 {
        self.footer_of(self.size)
    }

    /// The parts of a pane of this size. Help and the actions menu are not shared with the lyrics.
    pub(super) fn areas_for(&self, size: (u16, u16)) -> Areas {
        let footer = self.footer_of(size) - self.hint_rows(size);
        let away = self.screen.help || self.screen.menu.is_some() && !self.popup();
        if !self.screen.lyrics_open || away {
            // The tour and the smallest layout have the pane to themselves.
            let alone = self.screen.tour.is_some() || self.is_mini(size);
            let (left, panel) = if alone {
                (0, 0)
            } else {
                beside(size.0, &settings::get())
            };
            // With nothing playing it has nothing to tell, and is folded.
            let panel = match panel {
                0 => 0,
                _ if self.report.playback.is_some() => panel,
                _ if super::surface::canvas(&settings::get()).is_some() => RAIL,
                _ => 0,
            };
            // A drawer opens however the panel was left.
            let panel = match self.screen.drawer {
                Some(_) if !alone => drawer_width(size.0),
                _ => panel,
            };
            let top = self.top_rows(size);
            return Areas {
                view: (size.0 - left - panel, footer - top),
                overlay: None,
                hidden: false,
                side: left,
                panel,
                top,
            };
        }
        let set = settings::get();
        let areas = split(size.0, footer, &set.lyric_look);
        match self.top_rows(size) {
            0 => areas,
            top => dock(size.0, top, areas, &set),
        }
    }

    /// The width and height that the view has.
    pub(super) fn body(&self) -> (u16, u16) {
        self.areas_for(self.size).view
    }

    /// Draws a part of its own, `width` columns from column `x`, down to the bar.
    pub(super) fn draw_part(
        &self,
        frame: &mut Frame,
        (x, width): (u16, u16),
        draw: impl FnOnce(&Self, &mut Frame),
    ) {
        let areas = self.areas_for((frame.width, frame.height));
        let (height, top) = (areas.view.1, areas.top);
        let mut part = Frame::new(width, height);
        draw(self, &mut part);
        let inside = part
            .ops
            .into_iter()
            .filter(|op| op.y < height && op.x <= width);
        frame.ops.extend(inside.map(|mut op| {
            op.x += x - 1;
            op.y += top;
            op
        }));
    }

    pub(super) fn view_hidden(&self) -> bool {
        self.areas_for(self.size).hidden
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(mode: LyricMode) -> LyricLook {
        let mut look = LyricLook::default();
        look.mode = mode;
        look
    }

    const fn rect(x: u16, y: u16, width: u16, height: u16) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn each_mode_leaves_the_view_its_own_part() {
        let side = split(100, 27, &look(LyricMode::Side));
        assert_eq!((side.view, side.hidden), ((66, 27), false));
        assert_eq!(side.overlay, Some(rect(67, 1, 34, 26)));
        // Too narrow for both.
        let narrow = split(77, 27, &look(LyricMode::Side));
        assert_eq!(narrow, split(77, 27, &look(LyricMode::Full)));
        assert_eq!(
            (narrow.overlay, narrow.hidden),
            (Some(rect(1, 1, 77, 26)), true)
        );

        let strip = split(100, 27, &look(LyricMode::Strip));
        assert_eq!(
            (strip.view, strip.overlay),
            ((100, 23), Some(rect(1, 23, 100, 4)))
        );
        let mut large = look(LyricMode::Strip);
        large.large = true;
        large.set_spacing(1);
        assert_eq!(split(100, 27, &large).view, (100, 15));
        // Cut to leave the view its rows, and given up where nothing would be left.
        assert_eq!(split(100, 15, &large).view, (100, 10));
        assert!(split(100, 12, &large).hidden);
        let area = rect(1, 23, 100, 4);
        let at = [(1, 23), (100, 26), (1, 22), (1, 27), (101, 23)];
        assert_eq!(
            at.map(|(x, y)| area.contains(x, y)),
            [true, true, false, false, false]
        );
    }
}
