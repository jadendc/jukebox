//! The columns of a row: kind, title, by, year and time, as many as the pane's width allows.

use crate::api::Found;
use rexkit_block::widgets::{truncate, width};

/// The pane widths from which there is room for more columns.
pub(super) const NARROW: u16 = 44;
const MEDIUM: u16 = 60;
const WIDE: u16 = 80;

const KIND: usize = 9;
const YEAR: usize = 4;
/// As in `1:02:03`.
const TIME: usize = 7;

/// `text` cut or filled to `cells` as a terminal shows them.
fn pad(text: &str, cells: usize) -> String {
    let mut out = truncate(text, cells);
    let room = cells.saturating_sub(width(&out));
    out.extend(std::iter::repeat_n(' ', room));
    out
}

fn time(ms: u64) -> String {
    let seconds = ms / 1000;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    match (ms, hours) {
        (0, _) => String::new(),
        (_, 0) => format!("{minutes}:{seconds:02}"),
        _ => format!("{hours}:{minutes:02}:{seconds:02}"),
    }
}

/// The text of a row in a pane this wide.
pub(super) fn row(found: &Found, pane: u16) -> String {
    // As much as the list leaves at both sides.
    let cells = usize::from(pane.saturating_sub(4));
    let Found { kind, name, by, .. } = found;
    if kind.is_empty() {
        return pad(&format!("▸ {name}"), cells);
    }
    if pane < NARROW {
        return pad(name, cells);
    }
    let time = format!("{:>TIME$}", time(found.duration_ms));
    if pane < MEDIUM {
        let text = if by.is_empty() {
            name.clone()
        } else {
            format!("{name} · {by}")
        };
        return format!("{} {time}", pad(&text, cells.saturating_sub(TIME + 1)));
    }
    let year = if pane < WIDE {
        String::new()
    } else {
        let year = found.year.map_or_else(String::new, |year| year.to_string());
        format!("  {year:<YEAR$}")
    };
    // The title and who it is by share what the others leave, with two spaces between.
    let shared = cells.saturating_sub(KIND + 2 + year.len() + 1 + TIME);
    let by_cells = shared * 2 / 5;
    format!(
        "{}{}  {}{year} {time}",
        pad(kind, KIND),
        pad(name, shared - by_cells),
        pad(by, by_cells),
    )
}

/// The two lines of a row that has a small cover: the title and time, and below them who it is by,
/// and its kind, album and year where they fit.
pub(super) fn two_lines(found: &Found, cells: usize) -> (String, String) {
    let Found {
        kind,
        name,
        by,
        album,
        ..
    } = found;
    if kind.is_empty() {
        return (pad(&format!("▸ {name}"), cells), pad("", cells));
    }
    let time = format!("{:>TIME$}", time(found.duration_ms));
    let title = format!("{} {time}", pad(name, cells.saturating_sub(TIME + 1)));
    let year = found.year.map_or_else(String::new, |year| year.to_string());
    // A song is what most rows are, so only the others say what they are.
    let kind = if kind == "song" { "" } else { kind };
    let mut under = String::new();
    for (part, must) in [(kind, true), (by, true), (album, false), (&year, false)] {
        let joint = if under.is_empty() { "" } else { " · " };
        let fits = width(&under) + width(joint) + width(part) <= cells;
        if !part.is_empty() && (must || fits) {
            under = under + joint + part;
        }
    }
    (title, pad(&under, cells))
}

/// A row of what plays next: as in a list, without the kind and year.
pub(super) fn queued(found: &Found, pane: u16) -> String {
    if pane < MEDIUM {
        return row(found, pane);
    }
    let cells = usize::from(pane.saturating_sub(4));
    let shared = cells.saturating_sub(2 + 1 + TIME);
    let by_cells = shared * 2 / 5;
    format!(
        "{}  {} {:>TIME$}",
        pad(&found.name, shared - by_cells),
        pad(&found.by, by_cells),
        time(found.duration_ms),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song() -> Found {
        Found {
            kind: "song".to_owned(),
            name: "日本語の歌".to_owned(),
            by: "Band".to_owned(),
            year: Some(1997),
            duration_ms: 65_000,
            ..Found::default()
        }
    }

    #[test]
    fn narrower_panes_drop_columns() {
        for pane in [100, 80, 79, 60, 59, 44, 43, 20] {
            let text = row(&song(), pane);
            assert_eq!(width(&text), usize::from(pane) - 4, "{pane}: {text:?}");
            assert_eq!(text.starts_with("song "), pane >= 60, "{pane}");
            assert_eq!(text.contains("1997"), pane >= 80, "{pane}");
            assert_eq!(text.ends_with("1:05"), pane >= 44, "{pane}");
            assert_eq!(text.contains(" · Band"), (44..60).contains(&pane), "{pane}");
        }
    }

    #[test]
    fn two_lines_add_what_fits() {
        let album = Found {
            album: "Long Album Name".to_owned(),
            ..song()
        };
        let (title, under) = two_lines(&album, 40);
        assert_eq!(width(&title), 40);
        assert!(title.ends_with("1:05"));
        assert_eq!(under.trim_end(), "Band · Long Album Name · 1997");
        assert_eq!(two_lines(&album, 20).1.trim_end(), "Band · 1997");
        let show = Found {
            kind: "episode".to_owned(),
            album: "Show".to_owned(),
            ..Found::default()
        };
        assert_eq!(two_lines(&show, 20).1.trim_end(), "episode · Show");
        let part = Found {
            name: "Liked".to_owned(),
            ..Found::default()
        };
        let (title, under) = two_lines(&part, 20);
        assert_eq!((title.trim_end(), under.trim_end()), ("▸ Liked", ""));
    }

    #[test]
    fn long_and_missing_values_keep_the_columns_in_place() {
        let long = Found {
            name: "語".repeat(80),
            duration_ms: 3_723_000,
            ..song()
        };
        let text = row(&long, 80);
        assert_eq!(width(&text), 76);
        assert!(text.contains('…') && text.ends_with("1997 1:02:03"));
        let bare = Found {
            kind: "artist".to_owned(),
            name: "A".to_owned(),
            ..Found::default()
        };
        assert_eq!(row(&bare, 50).trim_end(), "A");
        let part = Found {
            name: "Liked".to_owned(),
            ..Found::default()
        };
        assert_eq!(row(&part, 80).trim_end(), "▸ Liked");
    }
}
