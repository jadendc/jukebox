//! A list seen before shows at once, and the fresh rows take its place without moving the
//! selection.

use super::Spotify;
use crate::{
    api::Source,
    background, kept_lists,
    state::Listing,
    store::now_ms,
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
    // As after a while, or a change.
    kept_lists::expire();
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

/// A page of Liked Songs with more after it.
fn first_of_more(ids: &[usize]) -> String {
    liked(ids).replacen('{', r#"{"next":"more","#, 1)
}

/// How many lists the pane has asked for.
fn asked() -> usize {
    let started = testing::started();
    started.iter().filter(|words| words[0] == "list").count()
}

/// Opens `source` and answers, then opens it again.
fn twice(source: &Source, body: &str) -> Spotify {
    let mut pane = testing::pane();
    pane.on_resize(80, 24);
    pane.open(source.clone());
    answer(body);
    pane.open(source.clone());
    pane
}

#[test]
fn a_young_list_is_not_asked_for_again() {
    let pane = twice(&Source::Liked, &liked(&[1, 2, 3]));
    assert_eq!(asked(), 1);
    let listing = pane.listing();
    assert!(!listing.stale && !listing.loading);
    assert_eq!(listing.rows.len(), 3);
}

#[test]
fn an_old_list_or_one_without_a_time_is_asked_for() {
    for read in [(now_ms() - 301_000, 0), (0, 0)] {
        let mut pane = testing::pane();
        kept_lists::keep(&Listing {
            source: Some(Source::Liked),
            rows: vec![crate::api::Found::default()],
            first: 1,
            read,
            ..Listing::default()
        });
        let before = asked();
        pane.open(Source::Liked);
        assert_eq!(asked(), before + 1);
        assert!(pane.listing().stale);
    }
}

#[test]
fn what_was_played_is_always_asked_for() {
    twice(
        &Source::Recent,
        r#"{"items":[{"track":{"type":"track","uri":"a"}}]}"#,
    );
    assert_eq!(asked(), 2);
}

#[test]
fn a_change_has_the_list_asked_for_again() {
    for words in [
        &["save", "spotify:track:9"][..],
        &["add", "spotify:playlist:p", "spotify:track:9"],
        &["create", "N"],
    ] {
        let mut pane = twice(&Source::Liked, &liked(&[1]));
        let before = asked();
        assert!(background::run(words));
        pane.open(Source::Liked);
        assert_eq!(asked(), before + 1, "{words:?}");
        answer(&liked(&[1]));
    }
}

#[test]
fn a_change_on_its_way_has_the_list_asked_for_already() {
    let mut pane = twice(&Source::Liked, &liked(&[1]));
    pane.start(&["add", "spotify:playlist:p", "spotify:track:9"]);
    pane.open(Source::Liked);
    assert_eq!(asked(), 2);
}

#[test]
fn a_change_while_rows_are_on_their_way_leaves_them_old() {
    let mut pane = testing::pane();
    pane.open(Source::Liked);
    testing::while_sending(kept_lists::expire);
    answer(&liked(&[1]));
    pane.open(Source::Liked);
    assert_eq!(asked(), 2);
}

#[test]
fn a_young_list_still_loads_further_pages() {
    let mut pane = twice(&Source::Liked, &first_of_more(&[1, 2, 3]));
    assert_eq!(asked(), 1);
    for _ in 0..2 {
        pane.on_key(key("Down"));
    }
    assert_eq!(asked(), 2);
    answer(&liked(&[4]));
    assert_eq!(pane.listing().rows.len(), 4);
    // And all of it is young.
    pane.open(Source::Liked);
    assert_eq!((asked(), pane.listing().rows.len()), (2, 4));
}

#[test]
fn a_young_list_gets_the_rows_that_it_lacks() {
    let mut pane = twice(&Source::Liked, &first_of_more(&[1]));
    for every in [false, true] {
        if every {
            pane.load_rest();
        } else {
            pane.load_until(2);
        }
        let started = testing::started().pop().unwrap_or_default();
        assert_ne!(started[2], "0");
        assert!(pane.listing().loading && !pane.listing().stale);
        Listing::update(|listing| listing.loading = false);
    }
    assert_eq!(asked(), 3);
}

#[test]
fn rows_cut_off_leave_a_list_old() {
    let mut pane = testing::pane();
    let source = Source::Playlist {
        uri: "spotify:playlist:p".to_owned(),
        name: "P".to_owned(),
    };
    kept_lists::keep(&Listing {
        source: Some(source.clone()),
        rows: vec![crate::api::Found::default(); 501],
        first: 50,
        next: Some(501),
        read: kept_lists::stamp(),
        ..Listing::default()
    });
    pane.open(source);
    assert!(pane.listing().stale);
}

#[test]
fn another_try_reaches_spotify_even_for_a_young_list() {
    let mut pane = twice(&Source::Liked, &liked(&[1]));
    pane.update_listing(|listing| listing.problem = Some("no".to_owned()));
    pane.on_key(key("r"));
    assert_eq!(asked(), 2);
}
