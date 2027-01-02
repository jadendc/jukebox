//! The Now page, the panel and the bar of the Spotify-like layout.

use super::{Spotify, View};
use crate::{
    api::{Found, Playback, Quality},
    info::{self, Fact, Info},
    lyrics::Lyrics,
    settings::{self, Layout},
    soloist::Player,
    state::{Queue, Report, UpNext},
    store, testing,
};
use rexkit_block::{Frame, MouseKind, RexBlock};

const ARTIST: &str = "spotify:artist:a";
const PHOTO: &str = "https://i.scdn.co/image/p";

fn song() -> Playback {
    Playback {
        title: "Song".to_owned(),
        artist: "Ann, Bob".to_owned(),
        artist_name: "Ann".to_owned(),
        artists: vec![
            ("Ann".to_owned(), ARTIST.to_owned()),
            ("Bob".to_owned(), "spotify:artist:b".to_owned()),
        ],
        artist_uri: ARTIST.to_owned(),
        album: "Record".to_owned(),
        album_uri: "spotify:album:r".to_owned(),
        year: Some(1997),
        explicit: true,
        playing: true,
        progress_ms: 61_000,
        duration_ms: 215_000,
        device: "Rex".to_owned(),
        quality: Some(Quality {
            tier: "HI_RES".to_owned(),
            bit_depth: Some(24),
        }),
        uri: "spotify:track:1".to_owned(),
        image: "url".to_owned(),
        volume: Some(60),
        repeat: "off".to_owned(),
        ..Playback::default()
    }
}

fn set(layout: Layout, lyrics: bool, wikipedia: bool) {
    let done = settings::update(|settings| {
        settings.layout = layout;
        settings.lyrics = lyrics;
        settings.musicbrainz = wikipedia;
        settings.wikipedia = wikipedia;
    });
    assert!(done.is_ok());
}

/// A pane of this size that shows the song, with all that goes with it kept.
fn pane(columns: u16, rows: u16) -> Spotify {
    let mut pane = testing::pane();
    Report {
        playback: Some(song()),
        fetched_at_ms: u64::MAX,
        ..Report::default()
    }
    .save();
    let pixels = "A".repeat(32 * 32 * 4);
    for (file, url) in [("cover.json", "url"), ("photo.json", PHOTO)] {
        let picture = serde_json::json!({ "url": url, "pixels": pixels });
        assert!(store::save(file, &picture).is_ok());
    }
    let next = |number| Found {
        kind: "song".to_owned(),
        name: format!("Later {number}"),
        by: "Cat".to_owned(),
        uri: format!("spotify:track:n{number}"),
        ..Found::default()
    };
    UpNext {
        after: song().uri,
        rows: (1..40).map(next).collect(),
        ..UpNext::default()
    }
    .save();
    let words = ["one", "two", "three", "four", "five", "six"];
    let lyrics = Lyrics {
        uri: song().uri,
        lines: (0u64..)
            .zip(words)
            .map(|(at, words)| (Some(at * 30_000), format!("words {words}")))
            .collect(),
        problem: None,
    };
    assert!(store::save("lyrics.json", &lyrics).is_ok());
    let followers = Fact {
        label: "Followers".to_owned(),
        value: "1,234".to_owned(),
        uri: String::new(),
    };
    let card = Info {
        uri: ARTIST.to_owned(),
        image: PHOTO.to_owned(),
        bio: "Ann sings.".to_owned(),
        facts: vec![followers],
        whole: true,
        asked: info::may_ask(),
        ..Info::default()
    };
    assert!(store::save("info.json", &vec![card]).is_ok());
    pane.report = Report::load();
    pane.screen.player = Some(Player::App);
    pane.on_resize(columns, rows);
    pane
}

fn lines(pane: &Spotify) -> Vec<String> {
    let mut frame = Frame::new(pane.size.0, pane.size.1);
    pane.render(&mut frame);
    let mut cells = vec![vec![' '; usize::from(frame.width)]; usize::from(frame.height)];
    let mut taken = std::collections::BTreeSet::new();
    // Blank rows, such as the tint's, are there to be drawn over.
    let words = |op: &&rexkit_block::DrawOp| !testing::text_of(op).trim().is_empty();
    for op in frame.ops.iter().filter(words) {
        for (x, c) in (op.x..).zip(testing::text_of(op).chars()) {
            assert!(taken.insert((x, op.y)), "drawn twice at {x},{}", op.y);
            cells[usize::from(op.y - 1)][usize::from(x - 1)] = c;
        }
    }
    cells.iter().map(|row| row.iter().collect()).collect()
}

/// The column and row where `text` shows last, or first with `top`.
fn found(pane: &Spotify, text: &str, top: bool) -> (u16, u16) {
    let rows = lines(pane);
    let mut all = (1u16..).zip(&rows).filter_map(|(y, row)| {
        let at = row.find(text)?;
        let x = u16::try_from(row[..at].chars().count() + 1).ok()?;
        Some((x, y))
    });
    let found = if top { all.next() } else { all.last() };
    assert!(found.is_some(), "{text}\n{}", lines(pane).join("\n"));
    found.unwrap_or_default()
}

fn click(pane: &mut Spotify, (x, y): (u16, u16)) {
    pane.on_mouse(testing::mouse(MouseKind::Down, x, y));
}

fn sent() -> Vec<String> {
    let queued = std::iter::from_fn(Queue::pop);
    let others = testing::started().into_iter();
    let others = others.filter(|words| words != &["queued"]);
    others.chain(queued).map(|words| words.join(" ")).collect()
}

#[test]
fn nothing_overlaps_at_any_size() {
    for layout in [Layout::Spotify, Layout::Compact] {
        set(layout, true, true);
        for columns in [30, 60, 80, 100, 110, 130, 150, 180, 220] {
            for rows in [13, 16, 20, 24, 40, 60] {
                let mut pane = pane(columns, rows);
                lines(&pane);
                pane.report.note = Some("A note. ".repeat(20));
                lines(&pane);
            }
        }
    }
}

#[test]
fn prints_the_screens() {
    set(Layout::Spotify, true, true);
    for (columns, rows) in [(80, 30), (130, 30), (180, 45)] {
        println!("{}\n", lines(&pane(columns, rows)).join("\n"));
    }
}

#[test]
fn the_panel_takes_the_place_of_the_player() {
    set(Layout::Spotify, true, true);
    let pane = pane(180, 45);
    let shown = lines(&pane).join("\n");
    for says in [
        "Lyrics",
        "words three",
        "About the artist",
        "1,234 followers",
        " follow ",
        "Ann sings.",
        "Credits",
        "Record",
        "Later 1",
    ] {
        assert!(shown.contains(says), "{says}\n{shown}");
    }
    // The queue is in the middle, so it isn't named twice, and there is one set of buttons.
    assert!(!shown.contains("Next in queue"), "{shown}");
    assert_eq!(shown.matches("▮▮").count(), 1);
    assert_eq!(pane.player_bar(pane.body()).map(|bar| bar.y), None);
    assert!(pane.player_slider(pane.body()).is_none());
}

#[test]
fn a_click_on_the_panel_does_what_it_names() {
    set(Layout::Spotify, true, true);
    let on = |text: &str| {
        crate::once::forget();
        let mut pane = pane(180, 45);
        pane.on_key(testing::key("b"));
        // The panel is scrolled down to it.
        for _ in 0..40 {
            if lines(&pane).join("\n").contains(text) {
                break;
            }
            pane.on_mouse(testing::mouse(MouseKind::ScrollDown, 178, 20));
        }
        let at = found(&pane, text, false);
        click(&mut pane, at);
        pane
    };
    // A line goes to where it is sung, and leaves the view as it was.
    assert!(!on("words three").screen.lyrics_open);
    let asked = sent().join("\n");
    assert!(asked.contains("seek "), "{asked}");
    on(" follow ");
    assert_eq!(sent().last(), Some(&format!("save {ARTIST}")));
    assert_eq!(on("Ann sings.").page_uri(), ARTIST);
    assert_eq!(on("Bob").page_uri(), "spotify:artist:b");
    assert_eq!(on("Record").screen.view, View::List);
    on("Later 2");
    let asked = sent().join("\n");
    assert!(asked.contains("jump spotify:track:n2"), "{asked}");
}

#[test]
fn bio_and_lyrics_need_their_settings() {
    set(Layout::Spotify, false, false);
    let shown = lines(&pane(180, 45)).join("\n");
    assert!(shown.contains("About the artist"), "{shown}");
    for not in ["words three", "Ann sings."] {
        assert!(!shown.contains(not), "{not}\n{shown}");
    }
}

#[test]
fn asks_for_the_artist_once_and_only_what_is_missing() {
    set(Layout::Spotify, false, false);
    let mut pane = pane(180, 45);
    pane.want_panel();
    assert_eq!(testing::started(), [["hearts", ARTIST]]);
    assert!(store::save("info.json", &Vec::<Info>::new()).is_ok());
    pane.want_panel();
    pane.want_panel();
    assert_eq!(testing::started()[1..], [["info", ARTIST, "card"]]);
    // On another view too, the queue is asked for.
    if let Some(now) = &mut pane.report.playback {
        now.playing = false;
    }
    pane.on_key(testing::key("b"));
    UpNext::forget();
    pane.up_next = super::Kept::default();
    pane.on_tick(1000);
    let asked = testing::started();
    assert!(asked.iter().any(|words| words[0] == "up-next"), "{asked:?}");
}

#[test]
fn the_card_asks_other_hosts_only_for_a_biography() {
    testing::login();
    assert!(settings::update(|settings| settings.musicbrainz = true).is_ok());
    testing::reply(200, r#"{"name":"Ann"}"#);
    assert!(crate::background::run(&["info", ARTIST, "card"]));
    assert_eq!(testing::requests().len(), 1);
    assert_eq!(
        info::load(ARTIST).map(|page| page.asked),
        Some((false, false))
    );
}

#[test]
fn a_wide_view_without_a_panel_has_the_queue_beside_the_player() {
    set(Layout::Compact, true, false);
    let mut pane = pane(170, 30);
    let (_, buttons) = found(&pane, "▮▮", true);
    let (x, y) = found(&pane, "Later 1", true);
    // Below its heading and column names.
    assert!(x > 78 && y <= buttons + 2, "{x} {y}");
    // The lyrics and details are right of the cover, and open the lyrics.
    let (from, row) = found(&pane, "words three", true);
    assert!(from > 12 && row > buttons);
    assert!(lines(&pane)
        .join("\n")
        .contains("Released 1997 · 3:35 · explicit"));
    click(&mut pane, (from, row));
    assert!(pane.screen.lyrics_open);
    pane.screen.lyrics_open = false;
    pane.on_mouse(testing::mouse(MouseKind::ScrollDown, x, y));
    assert_eq!(pane.screen.scroll, 1);
    pane.on_mouse(testing::mouse(MouseKind::ScrollDown, 10, y));
    assert_eq!(pane.screen.scroll, 1);
    let at = found(&pane, "Later 3", true);
    click(&mut pane, at);
    // A second click plays it.
    click(&mut pane, at);
    let asked = sent().join("\n");
    assert!(asked.contains("jump spotify:track:n3"), "{asked}");
}

#[test]
fn a_narrower_one_has_it_under_a_tighter_player() {
    set(Layout::Spotify, true, false);
    let pane = pane(80, 30);
    let (_, bar) = found(&pane, "1:01", true);
    assert_eq!(bar, 7);
    let (x, y) = found(&pane, "Later 1", true);
    assert!(x < 10 && y > bar);
}

#[test]
fn the_bar_names_the_device_in_place_of_the_player() {
    set(Layout::Spotify, false, false);
    let mut pane = pane(130, 30);
    let shown = lines(&pane);
    let all = shown.join("\n");
    assert_eq!(all.matches("on Rex").count(), 1, "{all}");
    let (x, y) = found(&pane, "on Rex", true);
    assert_eq!(y, pane.footer_top());
    assert!(shown[usize::from(y - 1)].contains("lyrics  queue  on Rex"));
    assert!(shown[usize::from(y)].contains("60%"));
    click(&mut pane, (x, y));
    assert_eq!(pane.screen.view, View::List);
    // Where the bar has one line, the player still names it.
    let narrow = self::pane(50, 30);
    assert!(lines(&narrow).join("\n").contains("on Rex"));
}

#[test]
fn a_message_goes_above_the_queue() {
    set(Layout::Spotify, false, false);
    let mut pane = pane(180, 45);
    pane.report.note = Some("Oops.".to_owned());
    assert_eq!(found(&pane, "Oops.", true).1, 2);
}
