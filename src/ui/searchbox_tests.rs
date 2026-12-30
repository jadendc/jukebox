use super::*;
use crate::{
    api::Source,
    settings::{self, Layout},
    state::Listing,
    testing,
    ui::find::rest_ms,
};
use rexkit_block::RexBlock;

fn pane(layout: Layout, width: u16) -> Spotify {
    let mut pane = testing::pane();
    assert!(settings::update(|settings| {
        settings.layout = layout;
        settings.tour_seen = true;
    })
    .is_ok());
    pane.on_resize(width, 30);
    pane
}

fn shown(pane: &Spotify) -> String {
    testing::screen_of(pane, pane.size.0, pane.size.1)
}

/// Clicks the box, wherever the view starts.
fn click(pane: &mut Spotify) {
    let areas = pane.areas_for(pane.size);
    let (x, _) = place(areas.view.0).unwrap_or_default();
    pane.on_mouse(testing::mouse(MouseKind::Down, areas.side + x + 1, 1));
}

#[test]
fn every_screen_has_the_box_and_a_click_opens_the_search() {
    for (layout, width) in [(Layout::Spotify, 80), (Layout::Compact, 160)] {
        let mut pane = pane(layout, width);
        for key in ["", "H", "b", "q", ",", "?"] {
            if !key.is_empty() {
                pane.on_key(testing::key(key));
            }
            assert!(shown(&pane).contains("/ Search"), "{width} {key}");
            click(&mut pane);
            assert!(pane.searching(), "{width} {key}");
            assert!(matches!(pane.screen.mode, Mode::Search));
            // Its own line is the box there.
            assert!(!shown(&pane).contains("/ Search"));
            pane.on_key(testing::key("Esc"));
        }
    }
}

#[test]
fn a_slash_searches_and_the_line_of_the_search_takes_typing_again() {
    let mut pane = pane(Layout::Spotify, 100);
    for key in [",", "/"] {
        pane.on_key(testing::key(key));
    }
    assert!(pane.searching());
    for key in ["a", "/", "Enter"] {
        pane.on_key(testing::key(key));
    }
    assert_eq!(pane.screen.input.text(), "a/");
    assert!(matches!(pane.screen.mode, Mode::Browse));
    pane.on_mouse(testing::mouse(MouseKind::Down, 5, 2));
    assert!(matches!(pane.screen.mode, Mode::Search));
}

#[test]
fn classic_and_narrow_panes_have_no_box() {
    for (layout, width) in [(Layout::Classic, 100), (Layout::Spotify, 50)] {
        let mut pane = pane(layout, width);
        pane.on_key(testing::key("b"));
        assert!(!shown(&pane).contains("/ Search"), "{width}");
    }
}

#[test]
fn a_typed_search_wakes_when_rested_and_waits_when_spotify_says() {
    let mut pane = pane(Layout::Spotify, 100);
    for key in ["/", "a", "b", "c"] {
        pane.on_key(testing::key(key));
    }
    let wake = |pane: &Spotify| {
        let mut frame = Frame::new(100, 30);
        pane.begin_frame();
        pane.end_frame(&mut frame);
        let said = &frame.ops[0].spans[0].text;
        let ms = said.split(' ').nth(1).and_then(|ms| ms.parse::<u64>().ok());
        ms.unwrap_or_default()
    };
    assert!(wake(&pane) <= rest_ms());
    pane.report.wait_until_ms = crate::store::now_ms() + 8000;
    assert!(wake(&pane) > 7000);
    pane.screen.typed_ms -= rest_ms();
    pane.on_tick(1000);
    assert_eq!(Listing::load().source, None);
    pane.report.wait_until_ms = 0;
    pane.on_tick(1000);
    assert!(matches!(
        Listing::load().source,
        Some(Source::Search { query, .. }) if query == "abc"
    ));
}
