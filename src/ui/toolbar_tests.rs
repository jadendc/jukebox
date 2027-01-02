use super::*;
use crate::{api::Found, settings::Layout, state::Listing, testing, theme::Theme};
use rexkit_block::RexBlock;

fn pane() -> Spotify {
    let mut pane = testing::pane();
    assert!(settings::update(|set| {
        set.layout = Layout::Spotify;
        set.set_theme(Theme::Spotify);
    })
    .is_ok());
    pane.on_resize(180, 40);
    pane.open(Source::Playlist {
        uri: "spotify:playlist:p".to_owned(),
        name: "Mix".to_owned(),
    });
    Listing::update(|listing| {
        listing.loading = false;
        listing.rows = [("Beta", "Zed", 0), ("Alpha", "Why", 1)]
            .map(|(name, album, at)| Found {
                kind: "song".to_owned(),
                name: name.to_owned(),
                album: album.to_owned(),
                uri: format!("spotify:track:{name}"),
                at,
                ..Found::default()
            })
            .to_vec();
    });
    pane
}

fn drawn(pane: &Spotify) -> Frame {
    let (width, height) = pane.body();
    let mut frame = Frame::new(width, height);
    pane.draw_list(&mut frame);
    frame
}

fn click(pane: &mut Spotify, says: &str) {
    let frame = drawn(pane);
    let found = frame
        .ops
        .iter()
        .rev()
        .find(|op| testing::text_of(op).contains(says));
    let (x, y) = found.map(|op| (op.x, op.y)).unwrap_or_default();
    assert!(y > 0, "{says} is not shown");
    pane.list_mouse(&testing::mouse(MouseKind::Down, x + 1, y));
}

fn names(pane: &Spotify) -> Vec<String> {
    let texts = drawn(pane).ops.into_iter();
    let names = texts.filter_map(|op| {
        let says = testing::text_of(&op);
        ["Alpha", "Beta"]
            .into_iter()
            .find(|name| says.starts_with(name))
    });
    names.map(str::to_owned).collect()
}

#[test]
fn a_playlist_says_when_songs_were_added_and_not_their_year() {
    let pane = pane();
    Listing::update(|listing| {
        for row in &mut listing.rows {
            row.year = Some(1999);
            row.added = "2020-03-04".to_owned();
        }
    });
    let texts: Vec<_> = drawn(&pane).ops.iter().map(testing::text_of).collect();
    let shown = texts.join("\n");
    assert!(
        shown.contains("Date added") && shown.contains("Mar 4, 2020"),
        "{shown}"
    );
    assert!(
        !shown.contains("1999") && !shown.contains("Year"),
        "{shown}"
    );
}

#[test]
fn its_menu_sorts_and_turns_around() {
    let mut pane = pane();
    assert_eq!(names(&pane), ["Beta", "Alpha"]);
    click(&mut pane, "Custom order ≡");
    assert!(pane.screen.sort_menu);
    click(&mut pane, " Title");
    assert_eq!(names(&pane), ["Alpha", "Beta"]);
    assert!(!pane.screen.sort_menu);
    click(&mut pane, "Title ↑ ≡");
    click(&mut pane, " Title");
    assert_eq!(names(&pane), ["Beta", "Alpha"]);
}

#[test]
fn compact_rows_take_one_line_each_and_keep_the_header() {
    let mut pane = pane();
    let tall = pane.header_rows();
    assert_eq!(pane.row_height(), 2);
    click(&mut pane, "Custom order ≡");
    click(&mut pane, "Compact");
    assert_eq!(pane.row_height(), 1);
    assert_eq!(pane.header_rows(), tall);
    let frame = drawn(&pane);
    let texts: Vec<_> = frame.ops.iter().map(testing::text_of).collect();
    assert!(texts.iter().any(|says| says == "  1"), "{texts:?}");
    click(&mut pane, "Custom order ≡");
    click(&mut pane, "List");
    assert_eq!(pane.row_height(), 2);
}

#[test]
fn the_search_button_opens_a_box_that_filters() {
    let mut pane = pane();
    click(&mut pane, SEARCH);
    assert!(matches!(pane.screen.mode, Mode::Filter));
    for key in ["a", "l", "p"] {
        pane.on_key(testing::key(key));
    }
    assert_eq!(names(&pane), ["Alpha"]);
    let texts: Vec<_> = drawn(&pane).ops.iter().map(testing::text_of).collect();
    assert!(texts.iter().any(|says| says.contains("alp▏")), "{texts:?}");
    pane.on_key(testing::key("Esc"));
    assert_eq!(names(&pane), ["Beta", "Alpha"]);
}

#[test]
fn a_click_outside_the_menu_only_shuts_it() {
    let mut pane = pane();
    click(&mut pane, "Custom order ≡");
    pane.list_mouse(&testing::mouse(MouseKind::Down, 5, 5));
    assert!(!pane.screen.sort_menu);
    assert_eq!(pane.screen.trail.len(), 1);
}

#[test]
fn liked_songs_have_the_header_and_the_menu_too() {
    let mut pane = pane();
    pane.open(Source::Liked);
    pane.on_resize(160, 44);
    let texts = |pane: &Spotify| {
        let shown: Vec<_> = drawn(pane).ops.iter().map(testing::text_of).collect();
        shown.join("\n")
    };
    let shown = texts(&pane);
    for says in ["Liked Songs", "♥", "Recently added ≡"] {
        assert!(shown.contains(says), "{says}\n{shown}");
    }
    assert!(lines(true).count() < lines(false).count());
    // Play and shuffle name it in a way the background knows.
    let y = pane.header_buttons().unwrap_or_default();
    assert!(pane.header_mouse(&testing::mouse(rexkit_block::MouseKind::Down, 4, y)));
    let started = format!("{:?}", testing::started());
    assert!(started.contains(r#""start", "liked""#), "{started}");
}

#[test]
fn the_headers_color_reaches_the_top_of_its_panel() {
    let mut pane = pane();
    assert!(crate::settings::update(|set| set.set_theme(Theme::Spotify)).is_ok());
    pane.open(Source::Liked);
    pane.on_resize(160, 44);
    let frame = drawn(&pane);
    let washed = |y| {
        frame.ops.iter().any(|op| {
            let bg = op.spans.first().and_then(|span| span.style.clone()?.bg);
            op.y == y && op.x == 1 && bg.is_some_and(|bg| bg != "#121212")
        })
    };
    let first = pane.areas_for(pane.size).top + 1;
    assert!((first..first + 4).all(washed));
}

#[test]
fn its_menu_works_by_keys_and_shuts_on_the_way_out() {
    let mut pane = pane();
    pane.on_key(testing::key("O"));
    assert!(pane.screen.sort_menu);
    pane.on_key(testing::key("Esc"));
    assert!(!pane.screen.sort_menu);
    assert_eq!(pane.screen.trail.len(), 1);
    for key in ["O", "Down", "Up", "Up", "Down", "Down", "Enter"] {
        pane.on_key(testing::key(key));
    }
    assert!(!pane.screen.sort_menu);
    assert_eq!(names(&pane), ["Alpha", "Beta"]);
    click(&mut pane, "Title ↑ ≡");
    click(&mut pane, " Title");
    assert!(drawn(&pane)
        .ops
        .iter()
        .any(|op| testing::text_of(op).contains("Title ↓")));
    pane.on_key(testing::key("O"));
    pane.tracked(super::super::travel::Move::Other, |pane| {
        pane.open(Source::Liked);
    });
    assert!(!pane.screen.sort_menu);
}
