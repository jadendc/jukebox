//! The columns of a wide pane.

use crate::{
    settings::{self, Layout},
    testing,
};
use rexkit_block::{MouseKind, RexBlock};

fn columns(layout: Layout, width: u16) -> (u16, u16, u16) {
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
fn a_click_in_the_view_is_counted_from_its_own_edge() {
    assert!(settings::update(|settings| settings.layout = Layout::Spotify).is_ok());
    let mut pane = testing::pane();
    pane.on_resize(120, 40);
    // The first tab after Now, which is right of the sidebar.
    pane.on_mouse(testing::mouse(MouseKind::Down, 28 + 10, 1));
    assert_eq!(pane.current_tab(), "/");
}
