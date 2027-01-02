//! Song rows of the layouts that aren't Classic: aligned columns, and bars across the pane.

use super::{
    cells,
    columns::{pad, time},
    view::Sort,
};
use crate::{
    api::Found,
    settings::{self, Layout},
    store::now_ms,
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
    /// When an episode came out, where nothing says when it was added.
    Released,
    Time,
}

/// Each column that shows, with where it starts in the row's text and how many cells it has.
pub(super) type Plan = Vec<(Col, usize, usize)>;

/// The columns of `rows` in `room` cells. `two` rows have the artist under the title. A column that
/// no row has anything for is left out.
pub(super) fn plan<'a>(room: usize, two: bool, rows: impl Iterator<Item = &'a Found>) -> Plan {
    let (mut album, mut year, mut added, mut long) = (false, false, false, false);
    let mut released = false;
    for row in rows {
        album |= !row.album.is_empty();
        year |= row.year.is_some();
        added |= !row.added.is_empty();
        released |= !row.released.is_empty();
        long |= row.duration_ms > 0;
    }
    let fixed = [
        (Col::Year, 4, year && !released && room >= 48),
        (Col::Added, 12, added && room >= 90),
        (Col::Released, 10, released && !added && room >= 48),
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

/// The days from the first of 1970 to a date of the calendar.
fn days(year: i64, month: i64, day: i64) -> i64 {
    // Counted from March, so that the leap day ends the year.
    let year = year - i64::from(month <= 2);
    let (era, of_era) = (year.div_euclid(400), year.rem_euclid(400));
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

/// How the app says when a song was added: how long ago, and the date once that is over a month.
fn ago(added: &str, now_ms: u64) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let mut parts = added.splitn(3, '-').map(str::parse::<i64>);
    let (Some(Ok(year)), Some(Ok(month)), Some(Ok(day))) =
        (parts.next(), parts.next(), parts.next())
    else {
        return added.to_owned();
    };
    let Some(name) = usize::try_from(month - 1)
        .ok()
        .and_then(|at| MONTHS.get(at))
    else {
        return added.to_owned();
    };
    let today = i64::try_from(now_ms / 86_400_000).unwrap_or(0);
    match today - days(year, month, day) {
        0 => "Today".to_owned(),
        1 => "1 day ago".to_owned(),
        since @ 2..=13 => format!("{since} days ago"),
        since @ 14..=31 => format!("{} weeks ago", since / 7),
        _ => format!("{name} {day}, {year}"),
    }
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
            Col::Added => ago(&found.added, now_ms()),
            Col::Released => found.released.clone(),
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
            Col::Album => ("Album", Sort::Album, from),
            Col::Year => ("Year", Sort::Year, from),
            Col::Added => ("Date added", Sort::Added, from),
            Col::Released => ("Released", Sort::List, from),
            // At the right edge, as the times are.
            Col::Time => ("Time", Sort::Time, from + room.saturating_sub(4)),
        };
        (x + u16::try_from(from).unwrap_or(u16::MAX), name, sort)
    };
    plan.iter().map(head).collect()
}

/// Puts row `y` on a bar up to column `end`, around its cover if it has one. `over` gives all of
/// its text the bar's colors; without it the text keeps its own.
pub(super) fn bar(
    frame: &mut Frame,
    y: u16,
    style: &Style,
    over: bool,
    cover: Option<u16>,
    end: u16,
) {
    let art = cover.map_or(0..0, |from| from..from + thumbs::COLUMNS);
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
