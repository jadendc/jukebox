use super::{Spotify, View};
use crate::{
    api::Found,
    settings::{self, Layout},
    store, testing,
    theme::Theme,
};
use rexkit_block::{MouseKind, RexBlock};
use serde_json::json;

fn entry(kind: &str, name: String) -> Found {
    Found {
        kind: kind.to_owned(),
        uri: format!("spotify:{kind}:{name}"),
        name,
        ..Found::default()
    }
}

fn pane() -> Spotify {
    let mut pane = testing::pane();
    assert!(settings::update(|set| {
        set.layout = Layout::Spotify;
        set.set_theme(Theme::Spotify);
    })
    .is_ok());
    let many = |kind: &str| -> Vec<Found> {
        (0..12)
            .map(|n| entry(kind, format!("{kind} {n}")))
            .collect()
    };
    let shelves = json!({ "at_ms": u64::MAX, "hide_explicit": false,
        "playlists": many("playlist"), "albums": [], "artists": [], "podcasts": [],
        "top_artists": many("artist"), "top_songs": [] });
    assert!(store::save("shelves.json", &shelves).is_ok());
    pane.on_resize(100, 40);
    pane.go_home();
    pane
}

/// Presses the first cell of `text`.
fn press(pane: &mut Spotify, text: &str) {
    let mut frame = rexkit_block::Frame::new(pane.size.0, pane.size.1);
    pane.render(&mut frame);
    let found = frame
        .ops
        .iter()
        .find(|op| testing::text_of(op).starts_with(text));
    let (x, y) = found.map(|op| (op.x, op.y)).unwrap_or_default();
    pane.on_mouse(testing::mouse(MouseKind::Down, x, y));
}

#[test]
fn each_part_is_a_row_of_cards_with_the_rest_behind_show_all() {
    let mut pane = pane();
    let shown = testing::screen_of(&pane, 100, 40);
    assert!(
        shown.contains(" All ") && shown.contains("Show all"),
        "{shown}"
    );
    assert!(
        shown.contains("artist 0") && !shown.contains("artist 11"),
        "{shown}"
    );
    press(&mut pane, " Show all ");
    let shown = testing::screen_of(&pane, 100, 40);
    assert!(
        shown.contains("artist 8") && !shown.contains("playlist 0"),
        "{shown}"
    );
    press(&mut pane, " All ");
    assert!(testing::screen_of(&pane, 100, 40).contains("playlist 0"));
}

#[test]
fn a_chip_shows_one_part_and_a_card_opens_it() {
    let mut pane = pane();
    press(&mut pane, " Playlists ");
    let shown = testing::screen_of(&pane, 100, 40);
    assert!(!shown.contains("artist 0"), "{shown}");
    press(&mut pane, "playlist 0");
    assert_eq!(pane.screen.view, View::List);
}

#[test]
fn a_narrow_view_has_smaller_cards_and_fewer_of_them() {
    let mut pane = pane();
    pane.on_resize(60, 24);
    let shown = testing::screen_of(&pane, 60, 24);
    assert!(
        shown.contains(" All ") && !shown.contains("artist 7"),
        "{shown}"
    );
}
