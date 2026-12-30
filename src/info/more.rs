//! More by the artist of a song, under its credits: their albums and singles, to open.

use super::{list, spotify, text, Info};
use crate::{api, auth::encode};

/// The most shown.
const MOST: usize = 6;

/// Adds them to the page of a song. One request. Without an answer, the page is as it was.
pub(super) fn add(info: &mut Info) {
    let of = |label: &str| info.facts.iter().find(|fact| fact.label == label);
    let Some(artist) = of("Artist").cloned() else {
        return;
    };
    let album = of("Album").map(|fact| fact.uri.clone()).unwrap_or_default();
    let id = encode(artist.uri.rsplit(':').next().unwrap_or_default());
    let path = format!("artists/{id}/albums?include_groups=album,single&limit=10");
    let Ok(body) = spotify(&path) else {
        return;
    };
    let others: Vec<(String, String, String)> = list(&body["items"])
        .map(|one| {
            let year = api::year(one).map_or_else(String::new, |year| year.to_string());
            (year, text(&one["name"]), text(&one["uri"]))
        })
        .filter(|(_, name, uri)| !name.is_empty() && *uri != album)
        .take(MOST)
        .collect();
    if others.is_empty() {
        return;
    }
    info.heading(&format!("More by {}", artist.value));
    for (year, name, uri) in others {
        let year = if year.is_empty() { "Album" } else { &year };
        info.fact(year, &name, &uri);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    #[test]
    fn lists_other_albums_of_the_artist() {
        testing::login();
        let mut info = Info::default();
        add(&mut info);
        assert_eq!(testing::requests().len(), 0);
        info.fact("Artist", "Ann", "spotify:artist:a");
        info.fact("Album", "This", "spotify:album:this");
        add(&mut info);
        testing::reply(200, r#"{"items":[]}"#);
        add(&mut info);
        assert_eq!(info.facts.len(), 2);
        testing::reply(
            200,
            r#"{"items":[{"name":"This","uri":"spotify:album:this"},
            {"name":"Old","uri":"spotify:album:old","release_date":"1999-01-01"},
            {"name":"Odd","uri":"spotify:album:odd"}]}"#,
        );
        add(&mut info);
        let shown: Vec<(&str, &str)> = info.facts[2..]
            .iter()
            .map(|fact| (fact.label.as_str(), fact.value.as_str()))
            .collect();
        assert_eq!(
            shown,
            [("More by Ann", ""), ("1999", "Old"), ("Album", "Odd")]
        );
    }
}
