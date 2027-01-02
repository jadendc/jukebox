use super::*;
use crate::{
    api::Found,
    settings::{self, Layout},
    testing::{self, key},
    ui::View,
};
use rexkit_block::{Frame, MouseKind, RexBlock};

fn pane() -> Spotify {
    let mut pane = testing::pane();
    assert!(settings::update(|set| {
        set.layout = Layout::Spotify;
        set.set_theme(crate::theme::Theme::Spotify);
    })
    .is_ok());
    pane.logged_in = true;
    pane.on_resize(160, 40);
    pane.drop_or_search();
    pane
}

fn type_in(pane: &mut Spotify, words: &str) {
    for letter in words.chars() {
        pane.on_key(key(&letter.to_string()));
    }
}

fn answer(query: &str, names: &[&str]) {
    let rows = names
        .iter()
        .map(|name| Found {
            kind: "artist".to_owned(),
            name: (*name).to_owned(),
            uri: format!("spotify:artist:{name}"),
            ..Found::default()
        })
        .collect();
    let listing = Listing {
        source: Some(source(query)),
        rows,
        ..Listing::default()
    };
    assert!(store::save(FILE, &listing).is_ok());
}

fn drawn(pane: &Spotify) -> Frame {
    let mut frame = Frame::new(160, 40);
    pane.draw_dropdown(&mut frame);
    frame
}

fn says(pane: &Spotify) -> String {
    let texts = drawn(pane).ops.into_iter();
    let texts = texts.map(|op| testing::text_of(&op));
    texts.collect::<Vec<_>>().join("\n")
}

fn click(pane: &mut Spotify, says: &str) {
    let frame = drawn(pane);
    let found = frame
        .ops
        .iter()
        .find(|op| testing::text_of(op).contains(says));
    let (x, y) = found.map(|op| (op.x, op.y)).unwrap_or_default();
    assert!(y > 0, "{says} is not shown");
    pane.on_mouse(testing::mouse(MouseKind::Down, x + 1, y));
}

#[test]
fn typing_stays_over_what_shows_and_asks_once_it_rests() {
    let mut pane = pane();
    let view = pane.screen.view;
    type_in(&mut pane, "hi");
    assert_eq!(pane.screen.view, view);
    assert_eq!(pane.suggesting().as_deref(), Some("hi"));
    assert!(says(&pane).contains("Looking"));
    let _ = testing::started();
    pane.want_suggest();
    assert_eq!(testing::started(), Vec::<Vec<String>>::new());
    pane.screen.typed_ms = 1;
    pane.want_suggest();
    assert_eq!(testing::started(), [["suggest", "hi"]]);
    // Not again for the same words.
    pane.screen.typed_ms = 1;
    pane.want_suggest();
    assert_eq!(testing::started(), [["suggest", "hi"]]);
}

#[test]
fn enter_goes_on_to_all_the_results() {
    let mut pane = pane();
    type_in(&mut pane, "hi");
    answer("hi", &["Hi-C"]);
    assert!(says(&pane).contains("Hi-C"), "{}", says(&pane));
    pane.on_key(key("Enter"));
    assert_eq!(pane.screen.dropdown, None);
    assert_eq!(pane.screen.view, View::List);
    assert_eq!(pane.screen.trail, [source("hi")]);
}

#[test]
fn the_button_under_them_does_too() {
    let mut pane = pane();
    type_in(&mut pane, "hi");
    answer("hi", &["Hi-C"]);
    click(&mut pane, "View all results");
    assert_eq!(pane.screen.trail, [source("hi")]);
}

#[test]
fn a_row_is_opened_by_a_click_or_by_keys() {
    for by_key in [false, true] {
        let mut pane = pane();
        type_in(&mut pane, "hi");
        answer("hi", &["Hi-C", "Him"]);
        if by_key {
            pane.on_key(key("Down"));
            pane.on_key(key("Down"));
            pane.on_key(key("Enter"));
        } else {
            click(&mut pane, "Him");
        }
        assert_eq!(pane.screen.dropdown, None);
        let opened = pane.screen.trail.last();
        assert!(matches!(opened, Some(Source::Artist { name, .. }) if name == "Him"));
    }
}

#[test]
fn what_is_fetched_is_dropped_once_more_is_typed() {
    let _pane = pane();
    answer("more", &[]);
    fetch("less");
    assert_eq!(found("more").map(|listing| listing.rows.len()), Some(0));
    fetch("more");
    assert!(found("more").is_some_and(|listing| !listing.loading));
}

#[test]
fn says_why_nothing_is_looked_for() {
    let mut pane = pane();
    type_in(&mut pane, "a");
    assert!(says(&pane).contains("Type one more letter."));
    pane.screen.typed_ms = 1;
    pane.want_suggest();
    assert_eq!(testing::started(), Vec::<Vec<String>>::new());
    pane.screen.input.set("");
    pane.on_paste("https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC");
    assert!(says(&pane).contains("open the link"));
    pane.screen.input.set("hi");
    pane.report.wait_until_ms = crate::store::now_ms() + 600_000;
    assert!(says(&pane).contains("limits requests"));
}
