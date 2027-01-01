//! The library sidebar and Home.

use super::{Spotify, View};
use crate::{
    api::{Playback, Source},
    background,
    library::Library,
    settings::{self, Layout},
    state::{Listing, Report},
    testing,
};
use rexkit_block::{MouseKind, RexBlock};

/// The columns of the sidebar.
const SIDE: u16 = 28;

fn item(kind: &str, name: &str) -> String {
    format!(
        r#"{{"type":"{kind}","name":"{name}","uri":"spotify:{kind}:{name}",
        "owner":{{"display_name":"Me"}},"images":[{{"url":"https://i.scdn.co/image/{name}"}}]}}"#
    )
}

fn page(items: &[String]) -> String {
    format!(r#"{{"items":[{}]}}"#, items.join(","))
}

/// Answers as Spotify does when the shelves are asked for.
fn answer() {
    let saved = |field: &str, one: String| page(&[format!(r#"{{"{field}":{one}}}"#)]);
    testing::reply(
        200,
        &page(&[item("playlist", "Mix"), item("playlist", "Run")]),
    );
    testing::reply(200, &saved("album", item("album", "Ex")));
    testing::reply(
        200,
        &format!(r#"{{"artists":{}}}"#, page(&[item("artist", "Ann")])),
    );
    testing::reply(200, &saved("show", item("show", "Cast")));
    testing::reply(200, &page(&[item("artist", "Bo")]));
    testing::reply(200, &page(&[item("track", "One"), item("track", "Two")]));
    testing::reply(
        200,
        r#"{"items":[{"context":{"uri":"spotify:playlist:Run"}},
        {"context":{"uri":"spotify:album:Old"},"track":{"album":{"uri":"spotify:album:Old","name":"Old",
        "images":[{"url":"https://i.scdn.co/image/Old"}]}}},
        {"context":{"uri":"spotify:user:u:collection"}}]}"#,
    );
}

fn pane(layout: Layout) -> Spotify {
    assert!(settings::update(|set| set.layout = layout).is_ok());
    let mut pane = testing::pane();
    answer();
    assert!(background::run(&["shelves"]));
    pane.on_resize(120, 40);
    pane
}

fn click(pane: &mut Spotify, x: u16, y: u16) {
    pane.on_mouse(testing::mouse(MouseKind::Down, x, y));
    pane.on_resize(120, 40);
}

fn screen(pane: &Spotify) -> String {
    testing::screen_of(pane, 120, 40)
}

/// Where `text` is on screen.
fn at(pane: &Spotify, text: &str, from: u16) -> (u16, u16) {
    let mut frame = rexkit_block::Frame::new(120, 40);
    pane.render(&mut frame);
    let found = frame
        .ops
        .iter()
        .find(|op| op.x >= from && testing::text_of(op).starts_with(text));
    let found = found.map(|op| (op.x, op.y));
    assert!(found.is_some(), "{text}: {}", screen(pane));
    found.unwrap_or_default()
}

fn open(pane: &Spotify) -> Option<Source> {
    pane.screen.trail.last().cloned()
}

fn playing(context: &str) {
    Report::update(|report| {
        report.playback = Some(Playback {
            title: "So".to_owned(),
            uri: "spotify:track:s".to_owned(),
            context: context.to_owned(),
            duration_ms: 1000,
            ..Playback::default()
        });
        report.fetched_at_ms = u64::MAX / 2;
    });
}

#[test]
fn the_shelves_are_asked_for_once_an_hour() {
    assert!(settings::update(|set| set.layout = Layout::Spotify).is_ok());
    let mut pane = testing::pane();
    pane.on_resize(120, 40);
    assert!(screen(&pane).contains("Loading…"));
    pane.on_tick(1000);
    pane.on_tick(1000);
    let asked = |all: Vec<Vec<String>>| all.iter().filter(|one| one[0] == "shelves").count();
    assert_eq!(asked(testing::started()), 1);
    answer();
    assert!(background::run(&["shelves"]));
    assert_eq!(testing::requests().len(), 7);
    let kept = Library::load();
    assert_eq!((kept.playlists.len(), kept.due()), (2, false));
    crate::library::stale();
    assert!(Library::load().due());
    // A wait is heeded, and what was kept stays.
    testing::reply_with(429, &["Retry-After: 9"], "");
    assert!(background::run(&["shelves"]));
    assert!(Report::load().wait_until_ms > 0);
    assert_eq!(Library::load().playlists.len(), 2);
    // Any other failure leaves it too.
    assert!(background::run(&["shelves"]));
    assert_eq!(
        (Library::load().albums.len(), Library::load().due()),
        (1, false)
    );
}

#[test]
fn the_sidebar_opens_lists_and_marks_what_plays() {
    playing("spotify:playlist:Run");
    let mut pane = pane(Layout::Spotify);
    let shown = screen(&pane);
    for text in ["Your Library", "Liked Songs", "Mix", "Playlist • Me", "♪"] {
        assert!(shown.contains(text), "{text}");
    }
    let (_, y) = at(&pane, "Mix", 1);
    click(&mut pane, 10, y);
    assert!(matches!(open(&pane), Some(Source::Playlist { name, .. }) if name == "Mix"));
    assert!(pane.is_page());
    // Another click on it goes nowhere new, and esc comes back.
    click(&mut pane, 10, y);
    pane.on_key(testing::key("Esc"));
    assert_eq!(pane.screen.view, View::Player);
    let (x, y) = at(&pane, " Albums ", 1);
    click(&mut pane, x + 1, y);
    let (_, y) = at(&pane, "Ex", 1);
    click(&mut pane, 3, y);
    assert!(matches!(open(&pane), Some(Source::Album { .. })));
    for (chip, name) in [(" Artists ", "Ann"), (" Podcasts ", "Cast")] {
        let (x, y) = at(&pane, chip, 1);
        click(&mut pane, x + 1, y);
        assert!(screen(&pane).contains(name), "{name}");
    }
}

#[test]
fn pins_go_first_and_the_wheel_scrolls() {
    let mut pane = pane(Layout::Spotify);
    let first = at(&pane, "Liked Songs", 1).1;
    let (_, run) = at(&pane, "Run", 1);
    // The sign beside it.
    click(&mut pane, SIDE - 2, run + 1);
    assert!(at(&pane, "Run", 1).1 < at(&pane, "Mix", 1).1);
    assert_eq!(at(&pane, "Liked Songs", 1).1, first);
    // A right click unpins.
    let mut event = testing::mouse(MouseKind::Down, 8, at(&pane, "Run", 1).1);
    event.button = Some("right".to_owned());
    pane.on_mouse(event);
    assert!(!super::pins::is_pinned("spotify:playlist:Run"));
    // Too low for all three, with the bar under it.
    playing("");
    pane.report = Report::load();
    pane.open(Source::Queue);
    pane.on_resize(120, 14);
    let shows = |pane: &Spotify| {
        testing::screen_of(pane, 120, 14)
            .lines()
            .any(|one| one == "Liked Songs")
    };
    let down = testing::mouse(MouseKind::ScrollDown, 5, 6);
    for _ in 0..5 {
        pane.on_mouse(down.clone());
    }
    assert!(!shows(&pane));
    for _ in 0..5 {
        pane.on_mouse(testing::mouse(MouseKind::ScrollUp, 5, 6));
    }
    assert!(shows(&pane));
    // Elsewhere and other events do nothing.
    pane.on_mouse(testing::mouse(MouseKind::Up, 5, 6));
    click(&mut pane, 5, 37);
}

#[test]
fn the_sidebar_has_the_dj_under_liked_songs() {
    crate::testing::allow();
    playing("");
    let mut pane = pane(Layout::Spotify);
    let row = at(&pane, "DJ", 1);
    assert!(at(&pane, "Liked Songs", 1).1 < row.1, "{}", screen(&pane));
    assert!(screen(&pane).contains("Click to listen"));
    let cover = "lexicon-assets.spotifycdn.com/Your-DJ-Cover-Art";
    assert!(pane.side_thumbs().iter().any(|url| url.contains(cover)));
    // A right click doesn't pin it, and no list of it opens.
    let view = pane.screen.view;
    let mut event = testing::mouse(MouseKind::Down, row.0, row.1);
    event.button = Some("right".to_owned());
    pane.on_mouse(event);
    assert!(!super::pins::is_pinned(crate::stations::DJ));
    let words = testing::started().into_iter();
    let starts = words.filter(|words| words.iter().any(|word| word == crate::stations::DJ));
    assert_eq!(starts.count(), 1);
    assert_eq!(pane.screen.view, view);
    // While it plays here, a click moves it on.
    playing(crate::stations::DJ);
    Report::update(|report| {
        if let Some(now) = report.playback.as_mut() {
            now.playing = true;
        }
    });
    pane.report = Report::load();
    let before = testing::started().len();
    assert!(settings::update(|set| set.player = crate::soloist::Player::Soloist).is_ok());
    click(&mut pane, row.0, row.1);
    let since = testing::started().split_off(before);
    assert!(since.iter().any(|words| words == &["dj-next"]), "{since:?}");
}

#[test]
fn the_sidebar_folds_to_covers() {
    playing("spotify:user:u:collection");
    let mut pane = pane(Layout::Spotify);
    click(&mut pane, SIDE - 2, 1);
    assert_eq!(pane.side_width(), 7);
    let shown = screen(&pane);
    assert!(!shown.contains("Your Library") && shown.contains('▸') && shown.contains('♥'));
    click(&mut pane, 3, 3);
    assert_eq!(open(&pane), Some(Source::Liked));
    click(&mut pane, 3, 1);
    assert_eq!(pane.side_width(), SIDE);
}

#[test]
fn home_opens_first_and_on_h() {
    let mut pane = pane(Layout::Spotify);
    pane.on_init(None);
    assert_eq!(pane.screen.view, View::Home);
    pane.screen.tour = None;
    let shown = screen(&pane);
    for text in [
        " Home ",
        "Jump back in",
        "Old",
        "Your top artists",
        "Your top songs",
        "Your playlists",
    ] {
        assert!(shown.contains(text), "{text}: {shown}");
    }
    // An artist, from there and back.
    let (x, y) = at(&pane, "Bo", SIDE);
    click(&mut pane, x, y);
    assert!(matches!(open(&pane), Some(Source::Artist { .. })));
    pane.on_key(testing::key("Esc"));
    assert_eq!(pane.screen.view, View::Home);
    // A song plays, with those after it.
    let (x, y) = at(&pane, "One", SIDE);
    click(&mut pane, x, y);
    assert!(testing::started().contains(&vec![
        "songs".to_owned(),
        "spotify:track:One,spotify:track:Two".to_owned()
    ]));
    // The tab and the key, from a list.
    pane.open(Source::Liked);
    pane.on_key(testing::key("H"));
    assert_eq!((pane.screen.view, pane.current_tab()), (View::Home, "H"));
    pane.on_key(testing::key("Tab"));
    assert_eq!(open(&pane), Some(Source::Library));
    pane.on_key(testing::key("Esc"));
    let (x, y) = at(&pane, " Home ", SIDE);
    click(&mut pane, x + 1, y);
    assert_eq!(pane.screen.view, View::Home);
    pane.on_key(testing::key("Esc"));
    assert_eq!(pane.screen.view, View::Player);
}

#[test]
fn home_scrolls_and_has_one_line_tiles_in_compact() {
    let mut pane = pane(Layout::Compact);
    pane.go_home();
    pane.on_resize(120, 16);
    let shown = |pane: &Spotify| testing::screen_of(pane, 120, 16);
    assert!(shown(&pane).contains("Jump back in"));
    for key in ["Down", "j", "Pagedown", "Pagedown", "Pagedown", "Enter"] {
        pane.on_key(testing::key(key));
    }
    assert!(!shown(&pane).contains("Jump back in"));
    for key in ["Up", "k", "Pageup", "Pageup", "Pageup"] {
        pane.on_key(testing::key(key));
    }
    pane.on_mouse(testing::mouse(MouseKind::ScrollDown, 40, 6));
    pane.on_mouse(testing::mouse(MouseKind::ScrollUp, 40, 6));
    pane.on_mouse(testing::mouse(MouseKind::Up, 40, 6));
    assert!(shown(&pane).contains("Jump back in"));
    // Between the tiles.
    click(&mut pane, 119, 14);
    assert_eq!(pane.screen.view, View::Home);
    Listing::default().save();
}

#[test]
fn the_classic_layout_has_no_home() {
    let mut pane = pane(Layout::Classic);
    pane.on_key(testing::key("H"));
    pane.go_home();
    assert_eq!(pane.screen.view, View::Player);
    assert!(!screen(&pane).contains(" Home "));
}
