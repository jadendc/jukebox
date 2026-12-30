//! A list seen before shows at once, and the fresh rows take its place without moving the
//! selection.

use super::Spotify;
use crate::{
    api::Source,
    background, kept_lists,
    state::Listing,
    testing::{self, key},
};
use rexkit_block::RexBlock;

fn liked(ids: &[usize]) -> String {
    let item = |id: &usize| {
        format!(r#"{{"track":{{"type":"track","name":"Song {id}","uri":"spotify:track:{id}"}}}}"#)
    };
    let items: Vec<String> = ids.iter().map(item).collect();
    format!(r#"{{"items":[{}]}}"#, items.join(","))
}

/// Does what the pane last asked for, as its background process would.
fn answer(body: &str) {
    testing::reply(200, body);
    let words = testing::started().pop().unwrap_or_default();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    assert!(background::run(&words));
}

fn selected(pane: &Spotify) -> Option<String> {
    let listing = pane.listing();
    let row = listing.rows.get(pane.screen.list.selected)?;
    Some(row.name.clone())
}

/// Liked Songs opened once, and then again with song 5 selected.
fn opened_again(songs: &[usize]) -> Spotify {
    let mut pane = testing::pane();
    pane.on_resize(80, 24);
    pane.open(Source::Liked);
    answer(&liked(songs));
    pane.open(Source::Liked);
    for _ in 0..5 {
        pane.on_key(key("Down"));
        pane.on_resize(80, 24);
    }
    pane
}

fn above(pane: &Spotify) -> usize {
    let shown = pane.listing().rows.len();
    pane.screen.list.selected - pane.screen.list.visible(shown, pane.page()).start
}

#[test]
fn kept_rows_show_at_once_and_give_way_in_place() {
    let songs: Vec<usize> = (0..30).collect();
    let mut pane = opened_again(&songs);
    let listing = pane.listing();
    assert!(listing.stale && listing.loading);
    assert_eq!(listing.rows.len(), 30);
    assert!(testing::screen(&pane).contains("updating."));
    let before = above(&pane);
    // Three new songs on top.
    let newer: Vec<usize> = (100..103).chain(0..30).collect();
    answer(&liked(&newer));
    pane.on_resize(80, 24);
    let listing = pane.listing();
    assert!(!listing.stale && !listing.loading);
    assert_eq!(listing.rows.len(), 33);
    assert_eq!(selected(&pane).as_deref(), Some("Song 5"));
    assert_eq!(above(&pane), before);
    assert!(pane.screen.mark.is_none());
    // And kept for the next time.
    let next = kept_lists::show(&Source::Liked, 0);
    assert_eq!(next.map(|list| list.rows.len()), Some(33));
}

#[test]
fn a_row_that_is_gone_leaves_the_selection_where_it_was() {
    let songs: Vec<usize> = (0..30).collect();
    let mut pane = opened_again(&songs);
    let without: Vec<usize> = songs.iter().copied().filter(|&id| id != 5).collect();
    answer(&liked(&without));
    pane.on_resize(80, 24);
    assert_eq!(selected(&pane).as_deref(), Some("Song 6"));
}

#[test]
fn kept_rows_stay_when_the_answer_fails() {
    let mut pane = opened_again(&(0..30).collect::<Vec<_>>());
    let words = testing::started().pop().unwrap_or_default();
    testing::reply_nothing();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    assert!(background::run(&words));
    pane.on_resize(80, 24);
    let listing = pane.listing();
    assert!(listing.stale && !listing.loading && listing.next.is_none());
    assert_eq!(listing.rows.len(), 30);
    assert!(testing::screen(&pane).contains("no network"));
    assert!(pane.waits_for_fresh());
}

#[test]
fn nothing_is_removed_or_moved_by_kept_rows() {
    let source = Source::Playlist {
        uri: "spotify:playlist:p".to_owned(),
        name: "P".to_owned(),
    };
    let mut pane = testing::pane();
    let row = |id: usize| crate::api::Found {
        kind: "song".to_owned(),
        name: format!("Song {id}"),
        uri: format!("spotify:track:{id}"),
        ..crate::api::Found::default()
    };
    kept_lists::keep(&Listing {
        source: Some(source.clone()),
        rows: (0..3).map(row).collect(),
        first: 3,
        ..Listing::default()
    });
    pane.open(source);
    for press in ["x", "x", "]", "m"] {
        pane.on_key(key(press));
    }
    let done = testing::started();
    assert!(done.iter().all(|words| words[0] == "list"), "{done:?}");
    assert_eq!(pane.listing().rows[0].name, "Song 0");
    assert!(Listing::load()
        .note
        .is_some_and(|note| note.contains("still updating")));
}
