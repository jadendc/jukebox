use super::*;
use crate::{
    api::{Playback, Quality},
    state::{Report, UpNext},
    testing,
    theme::Theme,
};
use rexkit_block::RexBlock;

fn pane(columns: u16) -> Spotify {
    let mut pane = testing::pane();
    assert!(settings::update(|set| {
        set.layout = Layout::Spotify;
        set.set_theme(Theme::Spotify);
    })
    .is_ok());
    pane.logged_in = true;
    pane.report = Report {
        playback: Some(Playback {
            title: "Song".to_owned(),
            artist: "Band".to_owned(),
            uri: "spotify:track:now".to_owned(),
            device: "Rex".to_owned(),
            ..Playback::default()
        }),
        ..Report::default()
    };
    pane.on_resize(columns, 40);
    pane
}

fn row(name: &str, uri: &str, by: &str) -> Found {
    Found {
        kind: "song".to_owned(),
        name: name.to_owned(),
        by: by.to_owned(),
        uri: uri.to_owned(),
        ..Found::default()
    }
}

fn keep(of: Drawer, rows: Vec<Found>) {
    let kept = Kept {
        after: "at spotify:track:now".to_owned(),
        rows,
        ..Kept::default()
    };
    assert!(store::save(file(of), &kept).is_ok());
}

fn shown(pane: &Spotify) -> String {
    let mut frame = Frame::new(pane.panel_width(), pane.body().1);
    pane.draw_panel(&mut frame);
    let texts = frame.ops.iter().map(testing::text_of);
    texts.collect::<Vec<_>>().join("\n")
}

/// Clicks the part of the drawer that says `says`.
fn click(pane: &mut Spotify, says: &str) {
    let mut frame = Frame::new(pane.panel_width(), pane.body().1);
    pane.draw_panel(&mut frame);
    let found = frame
        .ops
        .iter()
        .find(|op| testing::text_of(op).contains(says));
    let (x, y) = found.map(|op| (op.x, op.y)).unwrap_or_default();
    assert!(y > 0, "{says} is not shown");
    pane.panel_mouse(&testing::mouse(MouseKind::Down, x, y));
}

#[test]
fn its_keys_open_it_beside_the_view_and_shut_it_again() {
    let mut pane = pane(180);
    pane.player_key("q");
    assert_eq!(pane.screen.drawer, Some(Drawer::Queue));
    assert_eq!(pane.screen.trail, []);
    let says = shown(&pane);
    assert!(
        says.contains("Now playing") && says.contains("Song"),
        "{says}"
    );
    assert!(says.contains("Nothing is queued."), "{says}");
    pane.player_key("q");
    assert_eq!(pane.screen.drawer, None);
}

#[test]
fn a_narrow_pane_lists_the_queue_in_the_view() {
    let mut pane = pane(100);
    pane.player_key("q");
    assert_eq!(pane.screen.drawer, None);
    assert_eq!(pane.screen.trail.last(), Some(&Source::Queue));
}

#[test]
fn a_hidden_panel_still_makes_way_for_it() {
    let mut pane = pane(180);
    assert!(settings::update(|set| set.hide_panel = true).is_ok());
    pane.player_key("h");
    assert!(pane.panel_width() > 0);
}

#[test]
fn its_tabs_and_cross_are_clicked() {
    let mut pane = pane(180);
    pane.player_key("q");
    click(&mut pane, RECENT);
    assert_eq!(pane.screen.drawer, Some(Drawer::Recent));
    assert!(shown(&pane).contains("Looking"));
    click(&mut pane, CLOSE);
    assert_eq!(pane.screen.drawer, None);
}

#[test]
fn a_song_played_lately_plays_with_those_after_it() {
    let mut pane = pane(180);
    pane.player_key("h");
    keep(
        Drawer::Recent,
        vec![
            row("One", "spotify:track:1", "A"),
            row("Two", "spotify:track:2", "B"),
        ],
    );
    click(&mut pane, "Two");
    let playing = pane.report.playback.as_ref();
    assert_eq!(playing.map(|now| now.title.as_str()), Some("Two"));
    assert_eq!(pane.screen.drawer, Some(Drawer::Recent));
}

#[test]
fn the_devices_lead_to_the_quality_of_the_one_that_plays() {
    let mut pane = pane(180);
    pane.player_key("d");
    keep(
        Drawer::Devices,
        vec![
            row("Rex", "a", "playing here"),
            row("Phone", "b", ""),
            row("Play with the Spotify app", "player:app", ""),
        ],
    );
    let says = shown(&pane);
    assert!(
        says.contains("Rex  ›") && says.contains("This computer"),
        "{says}"
    );
    if let Some(now) = &mut pane.report.playback {
        now.quality = Some(Quality {
            tier: "HIGH".to_owned(),
            bit_depth: Some(16),
        });
    }
    click(&mut pane, "Rex  ›");
    assert_eq!(pane.screen.drawer, Some(Drawer::Quality));
    let says = shown(&pane);
    assert!(says.contains("High") && says.contains("160 kbps"), "{says}");
    assert!(says.contains("16-bit"), "{says}");
    click(&mut pane, "Connect");
    assert_eq!(pane.screen.drawer, Some(Drawer::Devices));
    click(&mut pane, "Phone");
    let says = shown(&pane);
    assert!(says.contains("Phone  ›"), "{says}");
}

#[test]
fn quality_that_is_not_told_is_not_made_up() {
    let mut pane = pane(180);
    pane.screen.drawer = Some(Drawer::Quality);
    let says = shown(&pane);
    assert!(says.contains("Not told"), "{says}");
    assert!(!says.contains("kbps"), "{says}");
}

#[test]
fn the_wheel_scrolls_a_long_list() {
    let mut pane = pane(180);
    pane.player_key("h");
    let rows = (0..40).map(|at| row(&format!("Song {at}"), "spotify:track:x", "A"));
    keep(Drawer::Recent, rows.collect());
    let wheel = |pane: &mut Spotify, kind| pane.panel_mouse(&testing::mouse(kind, 5, 8));
    wheel(&mut pane, MouseKind::ScrollDown);
    wheel(&mut pane, MouseKind::ScrollDown);
    assert_eq!(pane.screen.drawer_top, 2);
    assert!(!shown(&pane).contains("Song 0\n"));
    wheel(&mut pane, MouseKind::ScrollUp);
    assert_eq!(pane.screen.drawer_top, 1);
    assert_ne!(pane.drawer_thumbs().len(), 0);
}

#[test]
fn what_is_fetched_is_kept_for_the_drawer() {
    let _pane = pane(180);
    assert!(store::save("upnext.json", &UpNext::default()).is_ok());
    // Nothing answers, so the problem is kept.
    fetch("recent");
    let kept = kept(Drawer::Recent);
    assert!(!kept.loading);
    assert!(kept.problem.is_some());
}

#[test]
fn panes_that_show_different_lists_ask_for_each_once() {
    let mut pane = pane(180);
    pane.player_key("h");
    pane.screen.drawer = Some(Drawer::Devices);
    pane.want_drawer();
    pane.screen.drawer = Some(Drawer::Recent);
    pane.want_drawer();
    pane.screen.drawer = Some(Drawer::Devices);
    pane.want_drawer();
    let asked = testing::started();
    let recent = asked.iter().filter(|run| run.ends_with(&["recent".into()]));
    assert_eq!(recent.count(), 1, "{asked:?}");
}

#[test]
fn a_list_that_failed_is_asked_for_again_by_a_click() {
    let mut pane = pane(180);
    pane.player_key("h");
    let kept = Kept {
        after: "at spotify:track:now".to_owned(),
        problem: Some("Spotify is down.".to_owned()),
        ..Kept::default()
    };
    assert!(store::save(file(Drawer::Recent), &kept).is_ok());
    let before = testing::started().len();
    pane.want_drawer();
    assert_eq!(testing::started().len(), before);
    click(&mut pane, "Spotify is down.");
    assert_eq!(testing::started().len(), before + 1);
    assert!(super::kept(Drawer::Recent).problem.is_none());
}

#[test]
fn the_panel_keeps_its_place_under_the_drawer() {
    let mut pane = pane(180);
    pane.screen.panel_top = 3;
    pane.player_key("h");
    let rows = (0..40).map(|at| row(&format!("Song {at}"), "spotify:track:x", "A"));
    keep(Drawer::Recent, rows.collect());
    pane.panel_mouse(&testing::mouse(MouseKind::ScrollDown, 5, 8));
    assert_eq!((pane.screen.drawer_top, pane.screen.panel_top), (1, 3));
}
