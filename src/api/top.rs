//! The best of a search for everything, which leads its rows.

use super::Found;
use crate::cover;
use serde_json::Value;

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

/// Puts Spotify's own best match first, and only there.
pub(super) fn put_first(rows: &mut Vec<Found>, best: Found) {
    rows.retain(|row| row.uri != best.uri);
    rows.insert(0, best);
}

/// The least width of a picture that is good shown large.
const LARGE: u64 = 200;

/// Gives the first row a picture large enough for its card, of those that `body` has for it.
pub(super) fn sharpen(rows: &mut [Found], body: &Value) {
    let Some(row) = rows.first_mut() else {
        return;
    };
    let groups = body.as_object().into_iter().flat_map(|all| all.values());
    let mut items = groups.flat_map(|group| group["items"].as_array().into_iter().flatten());
    let Some(item) = items.find(|item| item["uri"] == row.uri.as_str()) else {
        return;
    };
    let images = if item["album"]["images"].is_array() {
        &item["album"]["images"]
    } else {
        &item["images"]
    };
    let images = images.as_array().into_iter().flatten();
    let urls = images.filter_map(|one| Some((one["width"].as_u64(), one["url"].as_str()?)));
    let mut all: Vec<_> = urls.filter(|one| cover::from_spotify(one.1)).collect();
    // Without sizes, as playlists have them, the first is the large one.
    all.sort_by_key(|&(width, _)| width.map_or((true, 0), |width| (width < LARGE, width)));
    if let Some(&(_, url)) = all.first() {
        url.clone_into(&mut row.image);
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
    fn the_first_row_gets_a_large_picture() {
        let image = |width: Value, name: &str| serde_json::json!({ "width": width, "url": format!("https://i.scdn.co/{name}") });
        let sharp = |images: Vec<Value>| {
            let mut rows = [Found {
                uri: "u".to_owned(),
                image: "small".to_owned(),
                ..Found::default()
            }];
            let item = serde_json::json!({ "uri": "u", "album": { "images": images } });
            sharpen(
                &mut rows,
                &serde_json::json!({ "tracks": { "items": [null, item] } }),
            );
            rows[0].image.clone()
        };
        let all = vec![
            image(640.into(), "a"),
            image(300.into(), "b"),
            image(64.into(), "c"),
        ];
        assert_eq!(sharp(all), "https://i.scdn.co/b");
        let unsized_ones = vec![image(Value::Null, "d"), image(Value::Null, "e")];
        assert_eq!(sharp(unsized_ones), "https://i.scdn.co/d");
        assert_eq!(sharp(Vec::new()), "small");
        sharpen(&mut [], &Value::Null);
    }

    #[test]
    fn spotifys_best_match_leads_and_shows_once() {
        let row = |uri: &str| Found {
            uri: uri.to_owned(),
            ..Found::default()
        };
        let mut rows = vec![row("a"), row("b")];
        put_first(&mut rows, row("b"));
        put_first(&mut rows, row("c"));
        let uris: Vec<&str> = rows.iter().map(|row| row.uri.as_str()).collect();
        assert_eq!(uris, ["c", "b", "a"]);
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
