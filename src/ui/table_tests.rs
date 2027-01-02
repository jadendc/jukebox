use super::*;
use crate::{
    api::{Playback, Source, Window},
    state::{Listing, Report, UpNext},
    store, testing,
    ui::{Spotify, View},
};
use rexkit_block::{DrawOp, MouseKind, RexBlock};

fn layout(layout: Layout) {
    assert!(settings::update(|now| now.layout = layout).is_ok());
}

fn song(at: u32) -> Found {
    Found {
        kind: "song".to_owned(),
        name: format!("Song {at:02}"),
        by: "Band".to_owned(),
        album: "Record".to_owned(),
        album_uri: "spotify:album:r".to_owned(),
        uri: format!("spotify:track:{at}"),
        year: Some(1997),
        duration_ms: 65_000,
        at,
        ..Found::default()
    }
}

fn listed(source: Source, songs: u32, columns: u16, rows: u16) -> Spotify {
    layout(Layout::Spotify);
    let mut pane = testing::pane();
    pane.on_resize(columns, rows);
    pane.open(source);
    Listing::update(|listing| {
        listing.loading = false;
        listing.rows = (0..songs).map(song).collect();
    });
    pane
}

fn frame(pane: &Spotify) -> Frame {
    let mut frame = Frame::new(pane.size.0, pane.size.1);
    pane.render(&mut frame);
    frame
}

/// The first op that has `text`.
fn find(pane: &Spotify, text: &str) -> Option<DrawOp> {
    let mut ops = frame(pane).ops.into_iter();
    ops.find(|op| testing::text_of(op).contains(text))
}

fn click(pane: &mut Spotify, x: u16, y: u16) {
    pane.on_mouse(testing::mouse(MouseKind::Down, x, y));
}

/// No two things are printed over one another, and none past the edge.
fn fits(frame: &Frame) {
    let mut taken = std::collections::BTreeSet::new();
    for op in &frame.ops {
        let end = op.x + cells(&testing::text_of(op));
        assert!(end <= frame.width + 1, "{op:?}");
        for x in op.x..end {
            assert!(taken.insert((x, op.y)), "{}: {op:?}", frame.width);
        }
    }
}

fn names(plan: &[(Col, usize, usize)]) -> Vec<Col> {
    plan.iter().map(|one| one.0).collect()
}

#[test]
fn columns_go_as_the_room_does_and_end_at_its_edge() {
    use Col::{Added, Album, Artist, Time, Title, Year};
    let mut row = song(0);
    row.added = "2024-01-02".to_owned();
    let of = |room, two| plan(room, two, std::iter::once(&row));
    assert_eq!(
        names(&of(100, false)),
        [Title, Artist, Album, Year, Added, Time]
    );
    assert_eq!(names(&of(60, false)), [Title, Artist, Year, Time]);
    assert_eq!(names(&of(60, true)), [Title, Album, Year, Time]);
    assert_eq!(names(&of(30, false)), [Title, Time]);
    for room in [20, 30, 45, 60, 80, 120] {
        for two in [false, true] {
            assert_eq!(width(&text(&of(room, two), &row)), room, "{room} {two}");
        }
    }
    let bare = Found::default();
    assert_eq!(
        names(&plan(100, false, std::iter::once(&bare))),
        [Title, Artist]
    );
}

#[test]
fn rows_line_up_under_their_names_at_every_width() {
    for columns in [44, 60, 90, 130] {
        let pane = listed(Source::Liked, 40, columns, 30);
        fits(&frame(&pane));
        let head = find(&pane, "Time").map(|op| op.x + 4);
        let row = find(&pane, "1:05").map(|op| {
            let text = testing::text_of(&op);
            op.x + cells(&text[..text.find("1:05").unwrap_or(0) + 4])
        });
        assert_eq!(head, row, "{columns}");
        assert!(head.is_some(), "{columns}");
    }
}

#[test]
fn compact_has_one_line_and_the_queue_names_that_do_not_sort() {
    let mut pane = listed(Source::Queue, 3, 90, 30);
    assert_eq!(pane.row_height(), thumbs::ROWS);
    let album = find(&pane, "Album").map(|op| (op.x, op.y));
    let (x, y) = album.unwrap_or_default();
    click(&mut pane, x, y);
    assert_eq!(pane.screen.sort, Sort::List);
    layout(Layout::Compact);
    assert_eq!(pane.row_height(), 1);
    assert!(find(&pane, "Artist").is_some());
}

#[test]
fn a_click_on_the_album_column_opens_it() {
    let mut pane = listed(Source::Liked, 3, 90, 30);
    let y = pane.rows_from();
    let plan = pane.plan(&Listing::load(), 90);
    let from = plan.iter().find(|one| one.0 == Col::Album).map(|one| one.1);
    let x = 8 + u16::try_from(from.unwrap_or(0)).unwrap_or(0);
    click(&mut pane, x, y);
    assert!(matches!(
        pane.screen.trail.last(),
        Some(Source::Album { .. })
    ));
}

#[test]
fn the_selected_and_playing_rows_are_on_bars_across_the_pane() {
    let mut pane = listed(Source::Liked, 3, 90, 30);
    pane.report.playback = Some(Playback {
        uri: "spotify:track:1".to_owned(),
        ..Playback::default()
    });
    let top = pane.rows_from();
    let drawn = frame(&pane);
    fits(&drawn);
    for y in top..top + 4 {
        let filled: u16 = drawn
            .ops
            .iter()
            .filter(|op| op.y == y)
            .filter(|op| op.spans[0].style.as_ref().is_some_and(|s| s.bg.is_some()))
            .map(|op| cells(&testing::text_of(op)))
            .sum();
        // All but the cover.
        assert_eq!(filled, 90 - thumbs::COLUMNS, "{y}");
    }
}

#[test]
fn the_bar_of_a_device_has_no_hole_for_a_cover() {
    let mut pane = listed(Source::Devices, 0, 90, 30);
    Listing::update(|listing| {
        listing.rows = vec![Found {
            kind: "device".to_owned(),
            name: "Speaker".to_owned(),
            uri: "d".to_owned(),
            ..Found::default()
        }];
    });
    pane.screen.list.selected = 0;
    let top = pane.rows_from();
    let drawn = frame(&pane);
    fits(&drawn);
    for y in top..top + 2 {
        let filled: u16 = drawn
            .ops
            .iter()
            .filter(|op| op.y == y)
            .filter(|op| op.spans[0].style.as_ref().is_some_and(|s| s.bg.is_some()))
            .map(|op| cells(&testing::text_of(op)))
            .sum();
        assert_eq!(filled, 90, "{y}");
    }
}

#[test]
fn a_long_list_has_a_scrollbar_to_click_and_drag() {
    let mut pane = listed(Source::Liked, 40, 90, 30);
    let top = pane.rows_from();
    let bottom = top + pane.lines() - 1;
    assert!(find(&pane, "┃").is_some_and(|op| op.x == 90 && op.y == top));
    let shown = pane.page();
    click(&mut pane, 90, bottom);
    assert_eq!(pane.screen.list.selected, 39);
    assert!(pane.screen.scrolling);
    pane.on_mouse(testing::mouse(MouseKind::Drag, 40, top));
    assert_eq!(pane.screen.list.selected, 0);
    pane.on_mouse(testing::mouse(MouseKind::Drag, 90, top + pane.lines() / 2));
    let first = pane.screen.list.visible(40, shown).start;
    assert!(first > 0 && first < 39 - shown, "{first}");
    assert_eq!(first, pane.screen.list.selected);
    pane.on_mouse(testing::mouse(MouseKind::Up, 90, top));
    assert!(!pane.screen.scrolling);
    // A list that fits has none.
    assert!(find(&listed(Source::Liked, 2, 90, 30), "┃").is_none());
}

/// A pane that plays song 20 of a playlist of 40.
fn timeline(columns: u16, rows: u16, shuffle: bool) -> Spotify {
    layout(Layout::Spotify);
    let mut pane = testing::pane();
    let mix = "spotify:playlist:p";
    Report::update(|report| {
        report.playback = Some(Playback {
            title: "Song 20".to_owned(),
            uri: "spotify:track:20".to_owned(),
            context: mix.to_owned(),
            duration_ms: 65_000,
            shuffle,
            ..Playback::default()
        });
        report.fetched_at_ms = u64::MAX / 2;
    });
    assert!(store::save("polled.json", &(u64::MAX / 2)).is_ok());
    pane.report = Report::load();
    pane.on_resize(columns, rows);
    UpNext {
        after: "spotify:track:20".to_owned(),
        context: mix.to_owned(),
        rows: vec![song(77)],
        sources: Vec::new(),
        before: Vec::new(),
        window: Window {
            stops: None,
            context: mix.to_owned(),
            name: "Mix".to_owned(),
            total: 40,
            at: 20,
            rows: (0..40).map(song).collect(),
        },
    }
    .save();
    pane
}

#[test]
fn earlier_songs_fold_into_a_line_that_a_click_opens() {
    for shuffle in [false, true] {
        let mut pane = timeline(90, 50, shuffle);
        fits(&frame(&pane));
        let of = if shuffle { " in Mix" } else { "" };
        let line = find(&pane, &format!("▸ Earlier{of} · 20 songs"));
        let y = line.map_or(0, |op| op.y);
        for says in ["Title", "Now playing", "Song 20"] {
            assert!(find(&pane, says).is_some(), "{says}");
        }
        let next = if shuffle {
            "Up next · shuffled"
        } else {
            "Next from: Mix"
        };
        assert!(find(&pane, next).is_some(), "{next}");
        assert!(find(&pane, "Song 19").is_none());
        click(&mut pane, 10, y);
        assert!(find(&pane, "▾ Earlier").is_some());
        assert!(find(&pane, "Song 00").is_some());
        assert!(find(&pane, "jump to now").is_some());
        click(&mut pane, 10, y);
        assert!(find(&pane, "Song 00").is_none());
        // The names of the columns are no button.
        let names = find(&pane, "Title").map_or(0, |op| op.y);
        click(&mut pane, 10, names);
        assert_eq!(pane.screen.view, View::Player);
    }
}

#[test]
fn a_short_pane_folds_them_without_headings() {
    let pane = timeline(90, 30, false);
    assert!(find(&pane, "▸ Earlier").is_some());
    assert!(find(&pane, "Now playing").is_none() && find(&pane, "Title").is_none());
}

#[test]
fn up_next_has_a_scrollbar_and_a_bar_under_what_plays() {
    let mut pane = timeline(90, 50, false);
    let playing = find(&pane, "Song 20  ").and_then(|op| op.spans[0].style.clone());
    let thumb = find(&pane, "┃").map(|op| (op.x, op.y));
    let (x, top) = thumb.unwrap_or_default();
    assert_eq!(x, 90);
    assert!(playing.is_some_and(|style| style.bg.is_some()));
    let bottom = frame(&pane)
        .ops
        .iter()
        .filter(|op| op.x == 90)
        .map(|op| op.y)
        .max()
        .unwrap_or(0);
    click(&mut pane, 90, bottom);
    assert!(find(&pane, "Song 39").is_some() && find(&pane, "Song 20  ").is_none());
    pane.on_mouse(testing::mouse(MouseKind::Drag, 90, top));
    assert!(find(&pane, "▸ Earlier").is_some());
}

#[test]
fn says_how_long_ago_a_song_was_added() {
    // Noon of the first of 2027.
    let now = 1_798_804_800_000;
    let says = |added| super::ago(added, now);
    assert_eq!(says("2027-01-01"), "Today");
    assert_eq!(says("2026-12-31"), "1 day ago");
    assert_eq!(says("2026-12-28"), "4 days ago");
    assert_eq!(says("2026-12-11"), "3 weeks ago");
    assert_eq!(says("2025-11-24"), "Nov 24, 2025");
    assert_eq!(says("soon"), "soon");
    assert_eq!(says("2025-13-01"), "2025-13-01");
}

#[test]
fn what_is_coming_is_numbered_and_what_plays_is_marked() {
    // Where there are panels, songs have a column for their numbers.
    assert!(crate::settings::update(|set| set.set_theme(crate::theme::Theme::Spotify)).is_ok());
    let pane = timeline(160, 50, false);
    let shown: Vec<_> = frame(&pane).ops.iter().map(testing::text_of).collect();
    for says in ["  ♪", "  1", "  2", "Next from: Mix"] {
        assert!(shown.iter().any(|one| one == says), "{says} {shown:?}");
    }
}

#[test]
fn an_episode_s_release_has_a_column_of_its_own() {
    let episode = crate::api::Found {
        kind: "episode".to_owned(),
        released: "2026-05-04".to_owned(),
        year: Some(2026),
        ..Default::default()
    };
    let plan = plan(100, false, std::iter::once(&episode));
    let names: Vec<_> = heads(&plan, 0).iter().map(|head| head.1).collect();
    assert!(
        names.contains(&"Released") && !names.contains(&"Year"),
        "{names:?}"
    );
}

#[test]
fn appears_on_shows_under_an_artist_s_header() {
    assert!(settings::update(|set| {
        set.layout = Layout::Spotify;
        set.set_theme(crate::theme::Theme::Spotify);
    })
    .is_ok());
    let mut pane = crate::testing::pane();
    rexkit_block::RexBlock::on_resize(&mut pane, 160, 45);
    pane.open(crate::api::Source::Artist {
        uri: "spotify:artist:a".to_owned(),
        name: "Ann".to_owned(),
    });
    let row = |kind: &str, name: &str, uri: &str| crate::api::Found {
        kind: kind.to_owned(),
        name: name.to_owned(),
        uri: uri.to_owned(),
        ..Default::default()
    };
    crate::state::Listing::update(|listing| {
        listing.loading = false;
        listing.rows = vec![
            row("artist", "Ann", "spotify:artist:a"),
            row("", "Appears on ›", ""),
        ];
    });
    let shown = crate::testing::screen_of(&pane, 160, 45);
    assert!(shown.contains("Appears on"), "{shown}");
    assert!(shown.contains("0 releases"), "{shown}");
}
