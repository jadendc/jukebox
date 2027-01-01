use super::*;
use crate::api::Found;
use crate::{
    api::{Playback, Window},
    settings::{self, Layout},
    state::{Report, UpNext},
    store, testing,
    ui::View,
};
use rexkit_block::{Frame, RexBlock};

fn song(name: &str, at: u32) -> Found {
    Found {
        kind: "song".to_owned(),
        name: name.to_owned(),
        uri: format!("spotify:track:{name}"),
        at,
        ..Found::default()
    }
}

fn playlist() -> Source {
    Source::Playlist {
        uri: "spotify:playlist:p".to_owned(),
        name: "P".to_owned(),
    }
}

fn pane(source: Source, songs: usize) -> Spotify {
    assert!(settings::update(|set| set.layout = Layout::Spotify).is_ok());
    let mut pane = testing::pane();
    pane.open(source);
    Listing::update(|listing| {
        listing.loading = false;
        listing.rows = (0..songs)
            .zip(0..)
            .map(|(n, at)| song(&format!("S{n}"), at))
            .collect();
    });
    pane.on_resize(100, 30);
    pane
}

/// Where the first thing that holds `text` is, and whether it is on a bar.
fn at(pane: &Spotify, text: &str) -> (u16, u16, bool) {
    let mut frame = Frame::new(pane.size.0, pane.size.1);
    pane.render(&mut frame);
    let found = frame
        .ops
        .iter()
        .find(|op| testing::text_of(op).contains(text));
    assert!(found.is_some(), "{text}");
    found.map_or((0, 0, false), |op| {
        let barred = op.spans[0]
            .style
            .as_ref()
            .is_some_and(|style| style.bg.is_some());
        (op.x, op.y, barred)
    })
}

fn mouse(pane: &mut Spotify, kind: MouseKind, y: u16) {
    pane.on_mouse(testing::mouse(kind, 10, y));
}

fn right(pane: &mut Spotify, x: u16, y: u16) {
    let mut event = testing::mouse(MouseKind::Down, x, y);
    event.button = Some("right".to_owned());
    pane.on_mouse(event);
}

fn done(what: &str) -> Vec<String> {
    let started = testing::started().into_iter();
    started
        .filter(|words| words[0] == what)
        .map(|words| words.join(" "))
        .collect()
}

fn names() -> Vec<String> {
    Listing::load()
        .rows
        .iter()
        .map(|row| row.name.clone())
        .collect()
}

#[test]
fn a_song_plays_at_the_second_click() {
    let mut pane = pane(Source::Liked, 3);
    let y = at(&pane, "S1").1;
    mouse(&mut pane, MouseKind::Down, y);
    mouse(&mut pane, MouseKind::Up, y);
    assert_eq!(pane.screen.list.selected, 1);
    assert!(at(&pane, "S1").2);
    assert!(done("start").is_empty() && done("songs").is_empty());
    let before = testing::started().len();
    mouse(&mut pane, MouseKind::Down, y);
    assert!(testing::started().len() > before);
    // Too late for a double click.
    pane.screen.click = Some(("1 spotify:track:S1".to_owned(), 0));
    let before = testing::started().len();
    mouse(&mut pane, MouseKind::Down, y);
    assert_eq!(testing::started().len(), before);
    // A key between two clicks keeps them apart.
    pane.on_key(testing::key("Down"));
    assert!(pane.screen.click.is_none());
}

#[test]
fn a_click_on_a_result_leaves_the_search_box() {
    let mut pane = pane(Source::Liked, 2);
    pane.screen.mode = Mode::Search;
    let y = at(&pane, "S1").1;
    mouse(&mut pane, MouseKind::Down, y);
    assert!(matches!(pane.screen.mode, Mode::Browse));
}

#[test]
fn a_dragged_song_moves_in_its_playlist() {
    let mut pane = pane(playlist(), 4);
    let [first, third] = ["S0", "S2"].map(|name| at(&pane, name).1);
    mouse(&mut pane, MouseKind::Down, first);
    mouse(&mut pane, MouseKind::Drag, third);
    // It shows where it would land, and nothing has moved yet.
    assert_eq!(at(&pane, "S0").1, third);
    assert_eq!(at(&pane, "↕").1, third);
    assert_eq!(names()[0], "S0");
    mouse(&mut pane, MouseKind::Up, third);
    assert_eq!(names(), ["S1", "S2", "S0", "S3"]);
    assert_eq!(done("queued").len(), 1);
    assert_eq!(pane.screen.list.selected, 2);
    // And up again, let go over the sidebar.
    mouse(&mut pane, MouseKind::Down, third);
    mouse(&mut pane, MouseKind::Drag, 1);
    pane.on_mouse(testing::mouse(MouseKind::Up, 1, 1));
    assert_eq!(names(), ["S0", "S1", "S2", "S3"]);
    assert!(pane.screen.drag.is_none());
    let places: Vec<u32> = Listing::load().rows.iter().map(|row| row.at).collect();
    assert_eq!(places, [0, 1, 2, 3]);
}

#[test]
fn only_a_playlist_in_its_own_order_is_dragged() {
    for source in [Source::Liked, playlist()] {
        let sorted = source != Source::Liked;
        let mut pane = pane(source, 3);
        pane.screen.reverse = sorted;
        let [a, b] = ["S0", "S1"].map(|name| at(&pane, name).1);
        mouse(&mut pane, MouseKind::Down, a);
        assert!(pane.screen.drag.is_none());
        mouse(&mut pane, MouseKind::Drag, b);
        mouse(&mut pane, MouseKind::Up, b);
        assert_eq!(names(), ["S0", "S1", "S2"]);
    }
}

#[test]
fn a_drag_past_the_rows_scrolls_and_the_wheel_lets_go() {
    let mut pane = pane(playlist(), 40);
    let y = at(&pane, "S0").1;
    mouse(&mut pane, MouseKind::Down, y);
    let rows = pane.page();
    mouse(&mut pane, MouseKind::Drag, 29);
    mouse(&mut pane, MouseKind::Drag, 29);
    assert!(pane.screen.list.selected > rows);
    mouse(&mut pane, MouseKind::ScrollDown, y);
    assert!(pane.screen.drag.is_none());
}

fn playing() -> Spotify {
    assert!(settings::update(|set| set.layout = Layout::Spotify).is_ok());
    let mut pane = testing::pane();
    Report::update(|report| {
        report.playback = Some(Playback {
            title: "Now".to_owned(),
            artist: "Ann".to_owned(),
            artist_uri: "spotify:artist:a".to_owned(),
            artist_name: "Ann".to_owned(),
            album: "First".to_owned(),
            album_uri: "spotify:album:f".to_owned(),
            uri: "spotify:track:S0".to_owned(),
            context: "spotify:playlist:p".to_owned(),
            duration_ms: 1000,
            ..Playback::default()
        });
        report.fetched_at_ms = u64::MAX / 2;
    });
    let next = UpNext {
        after: "spotify:track:S0".to_owned(),
        context: "spotify:playlist:p".to_owned(),
        window: Window {
            context: "spotify:playlist:p".to_owned(),
            name: "P".to_owned(),
            total: 3,
            rows: (0..3).map(|at| song(&format!("S{at}"), at)).collect(),
            ..Window::default()
        },
        ..UpNext::default()
    };
    assert!(store::save("upnext.json", &next).is_ok());
    pane.report = Report::load();
    pane.on_resize(80, 40);
    pane
}

#[test]
fn up_next_selects_then_plays_and_has_a_menu() {
    testing::hints();
    let mut pane = playing();
    testing::hints();
    let (x, y, _) = at(&pane, "S2");
    pane.on_mouse(testing::mouse(MouseKind::Down, x, y));
    assert!(at(&pane, "S2").2);
    assert!(done("queued").is_empty() && done("jump").is_empty());
    pane.on_mouse(testing::mouse(MouseKind::Down, x, y));
    assert_eq!(done("jump"), ["jump spotify:track:S2"]);

    let mut pane = playing();
    let (x, y, _) = at(&pane, "S1");
    right(&mut pane, x, y);
    let shown = testing::screen_of(&pane, 80, 40);
    assert!(
        shown.contains("esc back") && shown.contains("S1"),
        "{shown}"
    );
}

#[test]
fn home_tiles_and_the_panel_have_menus() {
    testing::hints();
    let mut pane = playing();
    testing::hints();
    pane.on_resize(200, 50);
    let (x, y, _) = at(&pane, "First");
    right(&mut pane, x, y);
    assert!(testing::screen_of(&pane, 200, 50).contains("esc back"));
    assert!(testing::started().iter().all(|words| words[0] != "start"));
    for text in ["Ann", "Now"] {
        pane.screen.menu = None;
        let panel = pane.areas_for(pane.size);
        let left = panel.side + panel.view.0;
        let mut frame = Frame::new(200, 50);
        pane.render(&mut frame);
        let found = frame
            .ops
            .iter()
            .find(|op| op.x > left && testing::text_of(op).starts_with(text));
        let (x, y) = found.map_or((0, 0), |op| (op.x, op.y));
        right(&mut pane, x, y);
        assert!(pane.screen.menu.is_some(), "{text}");
    }

    let mut pane = pane_at_home();
    let (x, y, _) = at(&pane, "Mix");
    right(&mut pane, x, y);
    assert!(pane.screen.menu.is_some());
    assert_eq!(pane.screen.view, View::Home);
    // Between the tiles there is nothing to open.
    pane.screen.menu = None;
    right(&mut pane, 99, 2);
    assert!(pane.screen.menu.is_none());
}

fn pane_at_home() -> Spotify {
    let mut pane = testing::pane();
    let mut library = crate::library::Library::default();
    library.playlists = vec![Found {
        kind: "playlist".to_owned(),
        name: "Mix".to_owned(),
        uri: "spotify:playlist:mix".to_owned(),
        ..Found::default()
    }];
    assert!(store::save("shelves.json", &library).is_ok());
    pane.go_home();
    pane.on_resize(100, 30);
    pane
}
