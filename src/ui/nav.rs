//! Going back to where a page, the settings or the lyrics were opened from: the same view and
//! list, with its selection and scroll, through any number of pages.

use rexkit_block::{Frame, MouseEvent, MouseKind};
use serde::{Deserialize, Serialize};

use super::{chrome::accent_fill, Mode, Spotify, View};
use crate::api::Source;
use rexkit_block::widgets::List;

/// The places kept.
const DEEPEST: usize = 10;
const BACK: &str = " ‹ back ";
/// The column of the button, and the first one after it.
const BACK_X: u16 = 2;
pub(super) const AFTER_BACK: u16 = 12;

/// Where the user was.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Spot {
    view: View,
    mode: Mode,
    trail: Vec<Source>,
    list: List,
    returns: Option<usize>,
    pages: Vec<String>,
    page_top: u16,
    picked: usize,
}

/// Draws the button, at the start of the first row. Rows count from 1.
pub(super) fn draw_back(frame: &mut Frame) {
    frame.print_styled(BACK_X, 1, BACK, accent_fill());
}

/// Whether `event` is a click on it.
pub(super) fn over_back(event: &MouseEvent) -> bool {
    let columns = BACK_X..BACK_X + 8;
    event.kind == MouseKind::Down && event.y == 1 && columns.contains(&event.x)
}

impl Spotify {
    /// Notes where the user is, before going somewhere that goes back.
    pub(super) fn remember(&mut self) {
        let screen = &mut self.screen;
        screen.past.push(Spot {
            view: screen.view,
            mode: screen.mode.clone(),
            trail: screen.trail.clone(),
            list: screen.list.clone(),
            returns: screen.returns,
            pages: screen.pages.clone(),
            page_top: screen.page_top,
            picked: screen.picked,
        });
        if screen.past.len() > DEEPEST {
            screen.past.remove(0);
        }
    }

    /// Opens a list that goes back to here.
    pub(super) fn open_from(&mut self, source: Source) {
        self.remember();
        if self.screen.view != View::List {
            self.screen.trail.clear();
        }
        let depth = self.screen.trail.len();
        self.open(source);
        self.screen.returns = Some(depth);
    }

    /// The column of the button of a list that goes back, at the right of its title.
    pub(super) fn list_back(&self) -> Option<u16> {
        self.screen.returns?;
        self.body().0.checked_sub(9).filter(|&x| x > 0)
    }

    pub(super) fn go_back(&mut self) {
        self.forget_note();
        let Some(spot) = self.screen.past.pop() else {
            return self.show(View::Player);
        };
        let screen = &mut self.screen;
        screen.view = spot.view;
        screen.mode = spot.mode;
        screen.trail = spot.trail;
        screen.returns = spot.returns;
        screen.pages = spot.pages;
        screen.page_top = spot.page_top;
        screen.picked = spot.picked;
        screen.list = spot.list.clone();
        match spot.view {
            View::List => self.restore_list(spot.list),
            View::Info => self.want_info(),
            View::Lyrics => self.want_lyrics(),
            View::Player | View::Settings => {}
        }
    }

    /// Loads the list again where another one took its place since.
    fn restore_list(&mut self, list: List) {
        let source = self.screen.trail.last();
        if source.is_none() || self.listing().source.as_ref() == source {
            return;
        }
        let filter = self.screen.mode.clone();
        self.load_at(list);
        self.screen.mode = filter;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        api::{Found, Playback, Tab},
        state::{Listing, Report},
        testing,
    };
    use rexkit_block::RexBlock;

    fn rows() -> Vec<Found> {
        let row = |at: u32| Found {
            kind: "song".to_owned(),
            name: format!("Song {at}"),
            uri: format!("spotify:track:{at}"),
            ..Found::default()
        };
        (0..60).map(row).collect()
    }

    fn arrive() {
        Listing::update(|listing| {
            listing.loading = false;
            listing.rows = rows();
        });
    }

    fn pane() -> Spotify {
        let mut pane = testing::pane();
        Report::update(|report| {
            report.playback = Some(Playback {
                title: "So Long".to_owned(),
                artist: "Ann".to_owned(),
                artists: vec![("Ann".to_owned(), "spotify:artist:a".to_owned())],
                uri: "spotify:track:t".to_owned(),
                duration_ms: 100_000,
                ..Playback::default()
            });
            report.fetched_at_ms = u64::MAX / 2;
        });
        pane.report = Report::load();
        pane.on_resize(100, 30);
        pane
    }

    fn click_back(pane: &mut Spotify) {
        assert!(
            testing::screen(pane).contains(BACK),
            "{}",
            testing::screen(pane)
        );
        pane.on_mouse(testing::mouse(MouseKind::Down, BACK_X + 2, 1));
    }

    #[test]
    fn goes_back_through_pages_to_the_same_row_of_the_same_search() {
        let mut pane = pane();
        pane.open(Source::Search {
            query: "so".to_owned(),
            tab: Tab::default(),
        });
        arrive();
        for _ in 0..40 {
            pane.on_key(testing::key("Down"));
        }
        let (list, trail) = (pane.screen.list.clone(), pane.screen.trail.clone());
        pane.open_info("spotify:track:t");
        pane.screen.picked = 1;
        pane.screen.page_top = 2;
        pane.open_info("spotify:artist:a");
        click_back(&mut pane);
        assert_eq!(pane.page_uri(), "spotify:track:t");
        assert_eq!((pane.screen.picked, pane.screen.page_top), (1, 2));
        // Through the settings and the lyrics, too.
        pane.open_settings();
        click_back(&mut pane);
        assert_eq!(pane.screen.view, View::Info);
        click_back(&mut pane);
        assert_eq!(pane.screen.view, View::List);
        assert_eq!((pane.screen.list, pane.screen.trail), (list, trail));
    }

    #[test]
    fn loads_a_list_again_where_a_page_opened_another() {
        let mut pane = pane();
        pane.open(Source::Liked);
        arrive();
        for _ in 0..40 {
            pane.on_key(testing::key("Down"));
        }
        let list = pane.screen.list.clone();
        pane.open_info("spotify:track:t");
        pane.remember();
        pane.open(Source::Recent);
        pane.screen.returns = Some(1);
        arrive();
        pane.on_key(testing::key("Esc"));
        assert_eq!(pane.screen.view, View::Info);
        pane.on_key(testing::key("Esc"));
        arrive();
        pane.on_tick(1000);
        assert_eq!(pane.screen.trail, [Source::Liked]);
        assert_eq!(pane.screen.list, list);
    }

    #[test]
    fn the_lyrics_go_back_to_the_list_they_came_from() {
        let mut pane = pane();
        pane.open(Source::Liked);
        arrive();
        pane.on_key(testing::key("Down"));
        let list = pane.screen.list.clone();
        pane.player_key("l");
        click_back(&mut pane);
        assert_eq!(
            (pane.screen.view, pane.screen.list.clone()),
            (View::List, list)
        );
        pane.screen.view = View::Player;
        pane.go_back();
        assert_eq!(pane.screen.view, View::Player);
    }
}
