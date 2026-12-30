//! The best of a search for everything, which leads its rows.

use super::Found;

/// How well a name fits, the best first: the same, its start, part of it, or not at all.
fn fit(name: &str, query: &str) -> u8 {
    let name = name.to_lowercase();
    if name == query {
        0
    } else if name.starts_with(query) {
        1
    } else if name.contains(query) {
        2
    } else {
        3
    }
}

fn rank(kind: &str) -> u8 {
    match kind {
        "artist" => 0,
        "song" => 1,
        "album" => 2,
        "playlist" => 3,
        _ => 4,
    }
}

/// Moves to the front the one of the first of each kind whose name fits `query` best. Among
/// those that fit alike, an artist goes first. Where none does, Spotify's first stays.
pub(super) fn lead(rows: &mut [Found], query: &str) {
    let query = query.to_lowercase();
    let first = |at: usize, kind: &str| rows.iter().position(|row| row.kind == kind) == Some(at);
    let best = rows
        .iter()
        .enumerate()
        .filter(|&(at, row)| first(at, &row.kind))
        .min_by_key(|&(at, row)| match fit(&row.name, &query) {
            3 => (3, 0, at),
            fit => (fit, rank(&row.kind), at),
        });
    if let Some((at, _)) = best {
        rows[..=at].rotate_right(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn led(rows: &[(&str, &str)], query: &str) -> String {
        let mut rows: Vec<Found> = rows
            .iter()
            .map(|&(kind, name)| Found {
                kind: kind.to_owned(),
                name: name.to_owned(),
                ..Found::default()
            })
            .collect();
        lead(&mut rows, query);
        rows.iter()
            .map(|row| row.name.as_str())
            .collect::<Vec<_>>()
            .join(",")
    }

    #[test]
    fn the_closest_name_leads() {
        let rows = [
            ("song", "Opus"),
            ("song", "Eric"),
            ("artist", "Eric Prydz"),
            ("album", "Opus"),
        ];
        assert_eq!(led(&rows, "eric prydz"), "Eric Prydz,Opus,Eric,Opus");
        assert_eq!(led(&rows, "opus"), "Opus,Eric,Eric Prydz,Opus");
        assert_eq!(led(&rows, "eric"), "Eric Prydz,Opus,Eric,Opus");
        assert_eq!(led(&rows, "none"), "Opus,Eric,Eric Prydz,Opus");
        assert_eq!(led(&[], "none"), "");
    }
}
