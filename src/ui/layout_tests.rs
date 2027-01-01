//! The columns of a wide pane.

use super::Spotify;
use crate::{
    api::Playback,
    settings::{self, Layout},
    state::Report,
    store, testing,
    theme::THEMES,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use rexkit_block::{DrawOp, Frame, MouseKind, RexBlock};

/// The panel is folded while nothing plays.
fn playing() {
    Report::update(|report| report.playback = Some(Playback::default()));
}

fn columns(layout: Layout, width: u16) -> (u16, u16, u16) {
    playing();
    assert!(settings::update(|settings| settings.layout = layout).is_ok());
    let areas = testing::pane().areas_for((width, 40));
    (areas.side, areas.view.0, areas.panel)
}

#[test]
fn each_layout_takes_the_columns_that_fit() {
    assert_eq!(columns(Layout::Classic, 200), (0, 200, 0));
    assert_eq!(columns(Layout::Spotify, 109), (0, 109, 0));
    assert_eq!(columns(Layout::Spotify, 120), (28, 92, 0));
    assert_eq!(columns(Layout::Spotify, 200), (28, 132, 40));
    assert_eq!(columns(Layout::Compact, 200), (28, 172, 0));
}

#[test]
fn the_panel_is_folded_while_nothing_plays() {
    assert!(settings::update(|set| set.layout = Layout::Spotify).is_ok());
    let areas = testing::pane().areas_for((200, 40));
    assert!(areas.panel < 5, "{areas:?}");
    playing();
    assert_eq!(testing::pane().areas_for((200, 40)).panel, 40);
}

#[test]
fn a_click_in_the_view_is_counted_from_its_own_edge() {
    assert!(settings::update(|settings| settings.layout = Layout::Spotify).is_ok());
    let mut pane = testing::pane();
    pane.on_resize(120, 40);
    // The first tab after Now, which is right of the sidebar.
    pane.on_mouse(testing::mouse(MouseKind::Down, 28 + 10, 1));
    assert_eq!(pane.current_tab(), "/");
}

fn wide(layout: Layout) -> Spotify {
    playing();
    assert!(settings::update(|set| set.layout = layout).is_ok());
    let mut pane = testing::pane();
    pane.on_resize(200, 40);
    pane
}

fn sizes(pane: &Spotify) -> (u16, u16) {
    let areas = pane.areas_for((200, 40));
    (areas.side, areas.panel)
}

#[test]
fn keys_hide_and_show_the_sidebar_and_panel() {
    let mut pane = wide(Layout::Spotify);
    pane.on_key(testing::key("B"));
    assert_eq!(sizes(&pane), (0, 40));
    pane.on_key(testing::key("N"));
    assert_eq!(sizes(&pane), (0, 0));
    pane.on_key(testing::key("B"));
    pane.on_key(testing::key("N"));
    assert_eq!(sizes(&pane), (28, 40));
    // Classic has neither, and takes no notice.
    let mut pane = wide(Layout::Classic);
    pane.on_key(testing::key("B"));
    assert!(!settings::get().hide_side);
}

#[test]
fn a_line_is_dragged_within_limits_and_kept() {
    let mut pane = wide(Layout::Spotify);
    let mut drag = |from: u16, to: u16| {
        pane.on_mouse(testing::mouse(MouseKind::Down, from, 5));
        pane.on_mouse(testing::mouse(MouseKind::Drag, to, 39));
        pane.on_mouse(testing::mouse(MouseKind::Up, to, 39));
        assert!(pane.screen.resizing.is_none());
        sizes(&pane)
    };
    assert_eq!(drag(28, 35), (35, 40));
    assert_eq!(drag(35, 2), (20, 40));
    assert_eq!(drag(20, 190), (50, 40));
    // The panel's line is its first column.
    assert_eq!(drag(161, 151), (50, 50));
    assert_eq!(drag(151, 1), (50, 60));
    assert_eq!(drag(141, 200), (50, 30));
    let set = settings::get();
    assert_eq!((set.side_width, set.panel_width), (50, 30));
    // Hand-edited widths are held to the limits, and a folded sidebar isn't resized.
    assert!(settings::update(|set| (set.side_width, set.panel_width) = (99, 1)).is_ok());
    assert_eq!(sizes(&pane), (50, 30));
    assert!(settings::update(|set| set.fold_side = true).is_ok());
    pane.on_mouse(testing::mouse(MouseKind::Down, 7, 5));
    assert!(pane.screen.resizing.is_none());
}

#[test]
fn lines_set_the_columns_apart_and_the_cover_tints_the_top() {
    let pixels = STANDARD.encode([200, 40, 60].repeat(32 * 32));
    let cover = serde_json::json!({ "url": "url", "pixels": pixels });
    assert!(store::save("cover.json", &cover).is_ok());
    Report {
        playback: Some(Playback {
            title: "So".to_owned(),
            uri: "spotify:track:s".to_owned(),
            image: "url".to_owned(),
            duration_ms: 1000,
            ..Playback::default()
        }),
        fetched_at_ms: u64::MAX / 2,
        ..Report::default()
    }
    .save();
    let drawn = |pane: &Spotify| {
        let mut frame = Frame::new(200, 40);
        pane.render(&mut frame);
        frame
    };
    // Where the tint is behind the first row.
    let tinted = |frame: &Frame| -> Vec<u16> {
        // Under the top bar, where the theme has one.
        let first = if crate::settings::get().palette().canvas.is_some() {
            2
        } else {
            1
        };
        let blank = |op: &&DrawOp| {
            let text = testing::text_of(op);
            op.y == first
                && op.x > 1
                && text.len() > 1
                && text.trim().is_empty()
                && op.spans[0].style.is_some()
        };
        frame.ops.iter().filter(blank).map(|op| op.x).collect()
    };
    let lines = |frame: &Frame, x: u16| {
        let line = |op: &&DrawOp| op.x == x && testing::text_of(op) == "│";
        frame.ops.iter().filter(line).count()
    };
    let pane = wide(Layout::Spotify);
    let frame = drawn(&pane);
    assert_eq!(tinted(&frame), [29, 161]);
    let footer = usize::from(pane.footer_top());
    assert_eq!(lines(&frame, 28), footer - 1);
    assert!(lines(&frame, 161) >= footer - 1);
    // Every theme takes it, but not the terminal's colors or high contrast.
    for theme in THEMES {
        assert!(settings::update(|set| set.set_theme(theme)).is_ok());
        assert!(!tinted(&drawn(&pane)).is_empty(), "{}", theme.name());
    }
    assert!(settings::update(|set| set.terminal_colors = true).is_ok());
    assert_eq!(tinted(&drawn(&pane)), [] as [u16; 0]);
    assert!(settings::update(|set| {
        set.terminal_colors = false;
        set.high_contrast = true;
    })
    .is_ok());
    assert_eq!(tinted(&drawn(&pane)), [] as [u16; 0]);
    assert!(settings::update(|set| {
        set.high_contrast = false;
        set.plain = true;
    })
    .is_ok());
    assert!(!testing::screen_of(&pane, 200, 40).contains('│'));
    assert_eq!(tinted(&drawn(&wide(Layout::Classic))), [] as [u16; 0]);
}
