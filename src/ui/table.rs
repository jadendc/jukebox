//! Song rows of the layouts that aren't Classic: aligned columns, and bars across the pane.

use super::{
    cells,
    columns::{pad, time},
    view::Sort,
};
use crate::{
    api::Found,
    settings::{self, Layout},
    thumbs,
};
use rexkit_block::{widgets::width, Frame, Style};

const GAP: usize = 2;

/// Whether rows are drawn this way.
pub(super) fn on() -> bool {
    settings::get().layout != Layout::Classic
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Col {
    Title,
    Artist,
    Album,
    Year,
    Added,
    Time,
}

/// Each column that shows, with where it starts in the row's text and how many cells it has.
pub(super) type Plan = Vec<(Col, usize, usize)>;

/// The columns of `rows` in `room` cells. `two` rows have the artist under the title. A column that
/// no row has anything for is left out.
pub(super) fn plan<'a>(room: usize, two: bool, rows: impl Iterator<Item = &'a Found>) -> Plan {
    let (mut album, mut year, mut added, mut long) = (false, false, false, false);
    for row in rows {
        album |= !row.album.is_empty();
        year |= row.year.is_some();
        added |= !row.added.is_empty();
        long |= row.duration_ms > 0;
    }
    let fixed = [
        (Col::Year, 4, year && room >= 48),
        (Col::Added, 10, added && room >= 90),
        (Col::Time, 7, long && room >= 24),
    ];
    let shared = [
        (Col::Title, if two { 3 } else { 4 }, true),
        (Col::Artist, 3, !two && room >= 34),
        (
            Col::Album,
            if two { 2 } else { 3 },
            album && room >= if two { 40 } else { 64 },
        ),
    ];
    let fixed: Vec<_> = fixed.into_iter().filter(|one| one.2).collect();
    let shared: Vec<_> = shared.into_iter().filter(|one| one.2).collect();
    let taken: usize = fixed.iter().map(|one| one.1 + GAP).sum();
    let free = room.saturating_sub(taken + GAP * (shared.len() - 1));
    let parts: usize = shared.iter().map(|one| one.1).sum();
    let rest: usize = shared[1..].iter().map(|one| free * one.1 / parts).sum();
    let widths = shared.iter().map(|&(col, weight, _)| {
        let title = col == Col::Title;
        (
            col,
            if title {
                free - rest
            } else {
                free * weight / parts
            },
        )
    });
    let mut from = 0;
    widths
        .chain(fixed.iter().map(|&(col, cells, _)| (col, cells)))
        .map(|(col, cells)| {
            let at = from;
            from += cells + GAP;
            (col, at, cells)
        })
        .collect()
}

/// Who a row is by, after what it is where that isn't a song.
pub(super) fn who(found: &Found) -> String {
    let kind = if found.kind == "song" {
        ""
    } else {
        &found.kind
    };
    let parts = [kind, &found.by]
        .into_iter()
        .filter(|part| !part.is_empty());
    parts.collect::<Vec<_>>().join(" · ")
}

/// The line of a row that has its columns.
pub(super) fn text(plan: &[(Col, usize, usize)], found: &Found) -> String {
    let mut out = String::new();
    for &(col, from, cells) in plan {
        let value = match col {
            Col::Title => found.name.clone(),
            Col::Artist => who(found),
            Col::Album => found.album.clone(),
            Col::Year => found.year.map_or_else(String::new, |year| year.to_string()),
            Col::Added => found.added.clone(),
            Col::Time => format!("{:>cells$}", time(found.duration_ms)),
        };
        out.extend(std::iter::repeat_n(' ', from.saturating_sub(width(&out))));
        out += &pad(&value, cells);
    }
    out
}

/// The names of the columns of a row whose text starts at `x`, each with its column and what a click
/// on it sorts by. `Sort::List` for none.
pub(super) fn heads(plan: &[(Col, usize, usize)], x: u16) -> Vec<(u16, &'static str, Sort)> {
    let head = |&(col, from, room): &(Col, usize, usize)| {
        let (name, sort, from) = match col {
            Col::Title => ("Title", Sort::Title, from),
            Col::Artist => ("Artist", Sort::By, from),
            Col::Album => ("Album", Sort::List, from),
            Col::Year => ("Year", Sort::Year, from),
            Col::Added => ("Added", Sort::Added, from),
            // At the right edge, as the times are.
            Col::Time => ("Time", Sort::Time, from + room.saturating_sub(4)),
        };
        (x + u16::try_from(from).unwrap_or(u16::MAX), name, sort)
    };
    plan.iter().map(head).collect()
}

/// Puts row `y` on a bar up to column `end`, around its cover if it has one. `over` gives all of
/// its text the bar's colors; without it the text keeps its own.
pub(super) fn bar(frame: &mut Frame, y: u16, style: &Style, over: bool, cover: bool, end: u16) {
    let art = if cover { 3..3 + thumbs::COLUMNS } else { 0..0 };
    let mut taken = vec![(art.start, art.end)];
    for op in frame.ops.iter_mut().filter(|op| op.y == y) {
        if art.contains(&op.x) {
            continue;
        }
        let used: u16 = op.spans.iter().map(|span| cells(&span.text)).sum();
        taken.push((op.x, op.x + used));
        for span in &mut op.spans {
            let own = span.style.get_or_insert_with(Style::plain);
            if over {
                *own = style.clone();
            } else {
                own.bg.clone_from(&style.bg);
                own.dim = false;
                if own.fg.is_none() {
                    own.fg.clone_from(&style.fg);
                }
            }
        }
    }
    taken.sort_unstable();
    taken.push((end + 1, end + 1));
    let mut x = 1;
    for (from, to) in taken {
        let gap = from.min(end + 1).saturating_sub(x);
        if gap > 0 {
            let fill = " ".repeat(usize::from(gap));
            frame.print_styled(x, y, fill, style.clone());
        }
        x = x.max(to);
    }
}

#[cfg(test)]
#[path = "table_tests.rs"]
mod tests;
