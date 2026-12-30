use super::*;
use crate::{
    background,
    settings::{self, Layout},
    testing,
};
use rexkit_block::{MouseKind, RexBlock};

const ART_URL: &str = "https://i.scdn.co/image/big";

fn found(kind: &str, name: &str) -> Found {
    Found {
        kind: kind.to_owned(),
        name: name.to_owned(),
        uri: format!("spotify:{kind}:{name}"),
        by: "Ann".to_owned(),
        image: ART_URL.to_owned(),
        ..Found::default()
    }
}

fn pane(layout: Layout, (width, height): (u16, u16), tab: Tab) -> Spotify {
    let mut pane = testing::pane();
    assert!(settings::update(|settings| settings.layout = layout).is_ok());
    pane.on_resize(width, height);
    pane.open(Source::Search {
        query: "so".to_owned(),
        tab,
    });
    Listing::update(|listing| {
        listing.loading = false;
        listing.rows = vec![
            found("artist", "Sona"),
            found("song", "Solo"),
            found("song", "Some"),
            found("album", "Soup"),
        ];
    });
    pane
}

fn shown(pane: &Spotify) -> String {
    testing::screen_of(pane, pane.size.0, pane.size.1)
}

/// The row under the tabs of types on which `text` shows, or 0.
fn row_of(pane: &Spotify, text: &str) -> u16 {
    let mut frame = Frame::new(pane.size.0, pane.size.1);
    pane.render(&mut frame);
    let has = |op: &&rexkit_block::DrawOp| {
        op.y > 4 && op.spans.iter().any(|span| span.text.contains(text))
    };
    frame.ops.iter().find(has).map_or(0, |op| op.y)
}

#[test]
fn the_best_match_is_a_card_and_the_rest_is_in_sections() {
    for layout in [Layout::Spotify, Layout::Compact] {
        let pane = pane(layout, (100, 30), Tab::All);
        let screen = shown(&pane);
        for text in ["Top result", "Artist · Ann", "Songs", "Albums", "░░░░"] {
            assert!(screen.contains(text), "{text} {screen}");
        }
        let card = row_of(&pane, "Top result");
        assert!(row_of(&pane, "Songs") > card + CARD);
        assert!(row_of(&pane, "Solo") > row_of(&pane, "Songs"));
    }
}

#[test]
fn only_the_all_results_of_the_new_layouts_have_them() {
    let songs = shown(&pane(Layout::Spotify, (100, 30), Tab::Songs));
    assert!(!songs.contains("Top result") && !songs.contains("\nAlbums\n"));
    let classic = pane(Layout::Classic, (100, 30), Tab::All);
    assert!(!shown(&classic).contains("Artist · Ann"));
    // Too short for the card, which leaves the row as it was.
    let short = pane(Layout::Spotify, (100, 16), Tab::All);
    assert!(shown(&short).contains("Top result"));
    assert!(!shown(&short).contains("Artist · Ann"));
}

#[test]
fn clicks_choose_the_card_and_rows_but_not_headings() {
    let click = |pane: &mut Spotify, text: &str| {
        let y = row_of(pane, text);
        pane.on_mouse(testing::mouse(MouseKind::Down, 20, y));
    };
    let mut first = pane(Layout::Spotify, (100, 30), Tab::All);
    click(&mut first, "Songs");
    assert_eq!(first.screen.trail.len(), 1);
    assert!(testing::started().iter().all(|words| words[0] != "start"));
    click(&mut first, "Artist · Ann");
    assert!(matches!(
        first.screen.trail.last(),
        Some(Source::Artist { .. })
    ));
    let mut second = pane(Layout::Spotify, (100, 30), Tab::All);
    // The first click of a song only selects it.
    click(&mut second, "Solo");
    click(&mut second, "Solo");
    let started = testing::started();
    assert!(started
        .iter()
        .any(|words| words.contains(&"spotify:song:Solo".to_owned())));
}

#[test]
fn the_cover_of_the_card_is_got_once_and_drawn() {
    let mut pane = pane(Layout::Spotify, (100, 30), Tab::All);
    crate::once::forget();
    let asked = || {
        let started = testing::started().into_iter();
        started.filter(|words| words[0] == "top-cover").count()
    };
    let before = asked();
    pane.on_resize(100, 30);
    pane.on_resize(100, 30);
    assert_eq!(asked(), before + 1);
    // Without a network there is nothing to keep.
    assert!(background::run(&["top-cover", ART_URL]));
    let kept = serde_json::json!({ "url": ART_URL, "pixels": "AAAA".repeat(1024) });
    assert!(crate::store::save("top.json", &kept).is_ok());
    pane.one_shot = false;
    assert!(!shown(&pane).contains(&"░".repeat(usize::from(ART))));
}
