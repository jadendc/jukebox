//! The lyrics over the views: whether they are open, and what they take of the keys and the mouse.
//! `layout` says where they go, and `lyrics` draws them.

use super::{deck, extras::THIS_BLOCK, layout::Rect, nav::over_back_in, Mode, Spotify, View};
use crate::art::{Button, Icon};
use rexkit_block::{Frame, KeyEvent, MouseEvent, MouseKind, RexCall};
use serde_json::json;

/// The icons at the top right of lyrics that take all, left to right.
const CONTROLS: [Icon; 5] = [
    Icon::Artist,
    Icon::Sing,
    Icon::More,
    Icon::Full,
    Icon::Shrink,
];
/// The narrowest that still has room for the title beside them.
const ROOMY: u16 = 60;

/// Each icon with its column. None where the lyrics take only a part, or a narrow one.
fn controls(area: Rect) -> impl Iterator<Item = (u16, Icon)> {
    let shown = area.x == 1 && area.y == 1 && area.width >= ROOMY;
    let first = (area.x + area.width).saturating_sub(controls_width() + 1);
    let icons = CONTROLS
        .into_iter()
        .take(if shown { CONTROLS.len() } else { 0 });
    (0..)
        .zip(icons)
        .map(move |(at, icon)| (first + at * deck::BUTTON.0, icon))
}

const fn controls_width() -> u16 {
    5 * deck::BUTTON.0
}

/// `area` without what the icons take, for the title beside them.
pub(super) fn beside_controls(mut area: Rect) -> Rect {
    if controls(area).next().is_some() {
        area.width -= controls_width() + 2;
    }
    area
}

/// Draws the icons over words on `ground`.
pub(super) fn draw_controls(frame: &mut Frame, area: Rect, ground: &str) {
    for (x, icon) in controls(area) {
        let on = icon == Icon::Sing;
        let ink = if on {
            super::accent()
        } else {
            "#ffffff".to_owned()
        };
        let what = Button {
            icon,
            ink,
            ground: ground.to_owned(),
            disc: None,
            dot: on,
        };
        deck::draw_button(frame, (x, area.y), &what, deck::says(icon));
    }
}

impl Spotify {
    pub(super) fn toggle_overlay(&mut self) {
        self.screen.lyrics_top = 0;
        if self.screen.lyrics_open {
            self.leave_lyrics();
        } else {
            self.screen.lyrics_open = true;
            self.screen.drawer = None;
            self.want_lyrics();
        }
    }

    pub(super) const fn close_overlay(&mut self) {
        self.screen.lyrics_open = false;
    }

    /// Closes them as asked to, and gives the window back if they took all of it.
    pub(super) fn leave_lyrics(&mut self) {
        self.close_overlay();
        if self.screen.lyrics_zoomed {
            self.zoom(false);
        }
    }

    /// Has Rex show this pane alone in its window, or among the others again.
    pub(super) fn zoom(&mut self, on: bool) {
        self.screen.lyrics_zoomed = on;
        let params = json!({ "session_id": RexCall::HERE, "block_id": THIS_BLOCK, "zoom": on });
        self.calls.push(RexCall::new("session.zoom_block", params));
    }

    fn press_control(&mut self, icon: Icon, area: Rect) {
        match icon {
            Icon::Full => self.zoom(!self.screen.lyrics_zoomed),
            // Opening a page closes the lyrics over it.
            Icon::Artist => self.artist_page(),
            // Over the lyrics, which stay, and under the icons.
            Icon::More => {
                self.playing_menu(false);
                if let Some((_, y)) = self
                    .screen
                    .menu
                    .as_mut()
                    .and_then(|menu| menu.anchor.as_mut())
                {
                    *y = area.y + deck::BUTTON.1;
                }
            }
            _ => self.leave_lyrics(),
        }
    }

    /// Closes lyrics that take all, so that what was asked for doesn't open out of sight.
    pub(super) fn uncover(&mut self) {
        if self.view_hidden() {
            self.leave_lyrics();
        }
    }

    /// Whether there is a box to type into, in view or not.
    fn boxed(&self) -> bool {
        self.screen.view == View::List && !matches!(self.screen.mode, Mode::Browse)
    }

    /// Whether the keys are being typed into one. Nothing is typed into what can't be seen.
    fn typing(&self) -> bool {
        self.boxed() && !self.view_hidden()
    }

    /// `l` opens and closes them on every screen. `true` if the key did.
    pub(super) fn lyrics_toggle_key(&mut self, event: &KeyEvent) -> bool {
        if event.key != "l" || event.ctrl || event.alt || self.typing() {
            return false;
        }
        // What lies over the view hides them, so it goes, and they show.
        if self.screen.help || self.screen.menu.is_some() {
            self.screen.help = false;
            self.screen.menu = None;
            self.close_overlay();
        }
        self.toggle_overlay();
        true
    }

    /// Moves words that have no times by `by` lines, or by pages of them.
    fn scroll_lyrics(&mut self, by: isize, pages: bool) {
        let area = self.areas_for(self.size).overlay;
        let Some(page) = area.and_then(|area| self.lyric_page(area)) else {
            return;
        };
        let top = self.lyric_top().min(page.last_top());
        let step = if pages { page.shown(top) } else { 1 };
        let by = by.saturating_mul(isize::try_from(step).unwrap_or(1));
        self.screen.lyrics_top = top.saturating_add_signed(by).min(page.last_top());
        let song = self.uri().to_owned();
        self.screen.lyrics_of = song;
    }

    /// `true` if the key was for the lyrics, or would act on a view that they hide.
    pub(super) fn overlay_key(&mut self, event: &KeyEvent) -> bool {
        if !self.screen.lyrics_open || self.typing() {
            return false;
        }
        if matches!(event.key.as_str(), "Esc" | "Backspace") {
            self.leave_lyrics();
            return true;
        }
        if !self.view_hidden() {
            return false;
        }
        match event.key.as_str() {
            "Space" | " " => self.toggle(),
            "Up" => self.scroll_lyrics(-1, false),
            "Down" => self.scroll_lyrics(1, false),
            "Pageup" => self.scroll_lyrics(-1, true),
            "Pagedown" => self.scroll_lyrics(1, true),
            // The settings are under them already.
            "," if self.screen.view == View::Settings => self.close_overlay(),
            // These open something, which closes the lyrics or lies over them.
            "?" if !self.boxed() => return false,
            "," | "g" | "w" if !self.boxed() && self.screen.view != View::Settings => return false,
            _ => {}
        }
        true
    }

    /// `true` if the event is over the lyrics, so that no view gets it.
    pub(super) fn overlay_mouse(&mut self, event: &MouseEvent) -> bool {
        let areas = self.areas_for(self.size);
        let area = areas.overlay.map(|mut area| {
            // At the side, a click is counted as one in the view is: from under the top bar, and
            // from the view's left edge.
            if area.x > 1 {
                area.x -= areas.side;
                area.y -= areas.top;
            }
            area
        });
        let Some(area) = area.filter(|area| area.contains(event.x, event.y)) else {
            return false;
        };
        match event.kind {
            MouseKind::ScrollUp => self.scroll_lyrics(-1, false),
            MouseKind::ScrollDown => self.scroll_lyrics(1, false),
            _ if over_back_in(event, (area.x, area.y)) => self.leave_lyrics(),
            MouseKind::Down => {
                let on = |x: u16| (x..x + deck::BUTTON.0).contains(&event.x);
                let rows = area.y..area.y + deck::BUTTON.1;
                let hit = controls(area).find(|&(x, _)| on(x) && rows.contains(&event.y));
                if let Some((_, icon)) = hit {
                    self.press_control(icon, area);
                } else if event.button.as_deref() != Some("right") {
                    // A click on a line goes to where it is sung.
                    if let Some(at) = self.lyric_time(area, event.y) {
                        self.seek(at);
                    }
                }
            }
            _ => {}
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        api::{Found, Playback, Source},
        settings::{self, LyricMode},
        state::{Listing, Report},
        testing,
    };
    use rexkit_block::{widgets::width, Frame, MouseKind, RexBlock};

    fn pane(mode: LyricMode, size: (u16, u16)) -> Spotify {
        let mut pane = testing::pane();
        assert!(settings::update(|settings| settings.lyric_look.mode = mode).is_ok());
        Report {
            playback: Some(Playback {
                title: "A Fairly Long Song Title (Remastered)".to_owned(),
                artist: "Artist, Another Artist".to_owned(),
                album: "An Album With A Long Name".to_owned(),
                uri: "spotify:track:1".to_owned(),
                duration_ms: 215_000,
                volume: Some(60),
                ..Playback::default()
            }),
            fetched_at_ms: u64::MAX,
            ..Report::default()
        }
        .save();
        pane.report = Report::load();
        pane.on_resize(size.0, size.1);
        pane
    }

    fn fill() {
        Listing::update(|listing| {
            listing.loading = false;
            listing.rows = (0..40)
                .map(|at| Found {
                    kind: "song".to_owned(),
                    name: format!("A song with a very long name, number {at}"),
                    uri: format!("spotify:track:{at}"),
                    by: "Somebody with a long name too".to_owned(),
                    ..Found::default()
                })
                .collect();
        });
    }

    fn places(frame: &Frame) -> Vec<(u16, u16, String)> {
        let ops = frame.ops.iter();
        ops.map(|op| {
            let text = op.spans.iter().map(|span| span.text.as_str());
            (op.x, op.y, text.collect())
        })
        .collect()
    }

    /// The lyrics stay in their part, and everything else stays out of it.
    fn assert_keeps_out(pane: &Spotify) {
        let (columns, height) = pane.size;
        let mut frame = Frame::new(columns, height);
        pane.render(&mut frame);
        let Some(area) = pane.areas_for(pane.size).overlay else {
            panic!("no lyrics");
        };
        let mut theirs = Frame::new(columns, height);
        pane.draw_overlay(&mut theirs, area);
        let theirs = places(&theirs);
        let span = |x: u16, text: &str| {
            let cells = u16::try_from(width(text)).unwrap_or(u16::MAX);
            x..x.saturating_add(cells)
        };
        for (x, y, text) in &theirs {
            let inside = span(*x, text).all(|x| area.contains(x, *y));
            assert!(inside, "{text:?} at {x},{y} in {columns}x{height}");
        }
        for (x, y, text) in places(&frame) {
            if theirs.contains(&(x, y, text.clone())) {
                continue;
            }
            let over = span(x, &text).any(|x| area.contains(x, y));
            assert!(!over, "{text:?} at {x},{y} in {columns}x{height}");
        }
    }

    #[test]
    fn no_view_draws_under_the_lyrics() {
        for mode in [LyricMode::Side, LyricMode::Strip, LyricMode::Full] {
            for size in [(100, 30), (80, 24), (50, 16)] {
                let mut pane = pane(mode, size);
                pane.screen.lyrics_open = true;
                assert_keeps_out(&pane);
                pane.open(Source::Liked);
                fill();
                pane.screen.lyrics_open = true;
                assert_keeps_out(&pane);
                pane.open_settings();
                pane.screen.lyrics_open = true;
                assert_keeps_out(&pane);
                pane.open_info("spotify:track:1");
                pane.screen.lyrics_open = true;
                assert_keeps_out(&pane);
            }
        }
    }

    #[test]
    fn the_mouse_over_them_reaches_no_view() {
        let mut pane = pane(LyricMode::Side, (100, 30));
        pane.open(Source::Liked);
        fill();
        pane.toggle_overlay();
        assert_eq!(pane.body(), (66, pane.footer_top()));
        pane.on_mouse(testing::mouse(MouseKind::ScrollDown, 90, 8));
        pane.on_mouse(testing::mouse(MouseKind::Down, 90, 9));
        assert_eq!(pane.screen.list.selected, 0);
        pane.on_mouse(testing::mouse(MouseKind::ScrollDown, 10, 8));
        // A turn of the wheel moves three rows.
        assert_eq!(pane.screen.list.selected, 3);
        // Help takes the whole width, and gives it back.
        pane.on_key(testing::key("?"));
        assert_eq!(pane.body().0, 100);
        pane.on_key(testing::key("Esc"));
        pane.on_key(testing::key("Esc"));
        assert!(!pane.screen.lyrics_open);
        assert_eq!(pane.screen.view, View::List);
    }

    #[test]
    fn what_they_hide_takes_no_keys_and_opening_something_closes_them() {
        let mut pane = pane(LyricMode::Full, (80, 24));
        pane.open(Source::Liked);
        fill();
        pane.toggle_overlay();
        pane.on_key(testing::key("Down"));
        pane.on_key(testing::key("Enter"));
        assert_eq!(pane.screen.list.selected, 0);
        pane.on_key(testing::key(","));
        assert_eq!(
            (pane.screen.view, pane.screen.lyrics_open),
            (View::Settings, false)
        );
    }

    #[test]
    fn nothing_is_typed_or_done_where_they_hide_the_view() {
        // Opened from the bar while a search was being typed.
        let mut hidden = pane(LyricMode::Full, (80, 24));
        hidden.on_key(testing::key("/"));
        hidden.toggle_overlay();
        for key in ["a", ",", "g", "w", "?"] {
            hidden.on_key(testing::key(key));
        }
        hidden.on_paste("pasted");
        assert_eq!(hidden.screen.input.text(), "");
        assert!(hidden.screen.lyrics_open && !hidden.screen.help);
        hidden.on_key(testing::key("l"));
        assert!(!hidden.screen.lyrics_open);

        // Over the settings, the comma shows them rather than going back from them.
        let mut hidden = pane(LyricMode::Full, (80, 24));
        hidden.on_key(testing::key(","));
        hidden.on_key(testing::key("l"));
        hidden.on_key(testing::key("g"));
        hidden.on_paste("#112233");
        assert!(hidden.screen.lyrics_open && hidden.screen.hex.is_empty());
        hidden.on_key(testing::key(","));
        assert_eq!(
            (hidden.screen.view, hidden.screen.lyrics_open),
            (View::Settings, false)
        );
    }

    #[test]
    fn a_filter_never_runs_under_the_side_panel() {
        let mut pane = pane(LyricMode::Side, (80, 24));
        pane.open(Source::Liked);
        fill();
        pane.screen.mode = Mode::Filter;
        pane.screen.filter.set("very long ".repeat(12));
        pane.screen.lyrics_open = true;
        assert_keeps_out(&pane);
        assert!(testing::screen_of(&pane, 80, 24).contains("0 of 40"));
    }

    #[test]
    fn a_tick_asks_for_nothing_that_they_hide() {
        for (mode, asks) in [(LyricMode::Full, false), (LyricMode::Side, true)] {
            crate::once::forget();
            let mut pane = pane(mode, (100, 30));
            pane.toggle_overlay();
            let before = testing::started().len();
            pane.on_tick(1000);
            let next = testing::started().split_off(before);
            let up_next = next.iter().any(|words| words[0] == "up-next");
            assert_eq!(up_next, asks, "{mode:?} {next:?}");
        }
    }

    #[test]
    fn l_opens_and_closes_them_on_every_screen() {
        let mut pane = pane(LyricMode::Side, (100, 30));
        fill();
        for keys in [&[][..], &["b"], &[","], &["g"]] {
            for key in keys {
                pane.on_key(testing::key(key));
            }
            for open in [true, false] {
                pane.on_key(testing::key("l"));
                assert_eq!(pane.screen.lyrics_open, open, "{keys:?}");
            }
            pane.on_key(testing::key("Esc"));
        }
        // What lies over the view goes, and they show, whether or not they were open under it.
        for key in ["?", ".", "?"] {
            pane.on_key(testing::key(key));
            pane.on_key(testing::key("l"));
            assert!(pane.screen.lyrics_open && !pane.screen.help, "{key}");
            assert!(pane.screen.menu.is_none());
        }
        // A box takes the letter.
        pane.on_key(testing::key("/"));
        pane.on_key(testing::key("l"));
        assert_eq!(pane.screen.input.text(), "l");
    }

    #[test]
    fn the_wheel_scrolls_words_without_times_and_nothing_else() {
        let mut pane = pane(LyricMode::Side, (100, 12));
        assert!(crate::lyrics::set_enabled(true).is_ok());
        let lyrics = crate::lyrics::Lyrics {
            uri: "spotify:track:1".to_owned(),
            lines: (0..30).map(|at| (None, format!("line {at}"))).collect(),
            problem: None,
        };
        let path = crate::store::path("lyrics.json");
        assert!(crate::store::write(&path, &lyrics).is_ok());
        pane.toggle_overlay();
        pane.on_mouse(testing::mouse(MouseKind::ScrollDown, 90, 5));
        assert_eq!(pane.screen.lyrics_top, 1);
        assert!(!testing::screen_of(&pane, 100, 12).contains("line 0\n"));
        pane.on_mouse(testing::mouse(MouseKind::ScrollUp, 90, 5));
        pane.on_mouse(testing::mouse(MouseKind::Up, 90, 5));
        assert_eq!((pane.screen.lyrics_top, pane.screen.lyrics_open), (0, true));
    }

    fn paneled(mode: LyricMode, size: (u16, u16)) -> Spotify {
        let mut pane = pane(mode, size);
        assert!(settings::update(|set| {
            set.layout = settings::Layout::Spotify;
            set.set_theme(crate::theme::Theme::Spotify);
        })
        .is_ok());
        pane.on_resize(size.0, size.1);
        pane
    }

    #[test]
    fn with_panels_the_top_bar_and_library_stay_beside_the_lyrics() {
        for (mode, size) in [(LyricMode::Side, (160, 40)), (LyricMode::Strip, (160, 40))] {
            let mut pane = paneled(mode, size);
            pane.open(Source::Liked);
            fill();
            pane.toggle_overlay();
            let areas = pane.areas_for(size);
            assert!(areas.top == 1 && areas.side > 0, "{mode:?}");
            let shown = testing::screen_of(&pane, size.0, size.1);
            assert!(shown.contains("Your Library"), "{shown}");
            assert!(shown.contains("What do you want to play?"), "{shown}");
        }
    }

    #[test]
    fn a_narrow_pane_gives_up_the_library_before_the_view() {
        for (width, side) in [(160, 28), (112, 28), (100, 7), (80, 0)] {
            let mut pane = paneled(LyricMode::Side, (width, 30));
            pane.toggle_overlay();
            let areas = pane.areas_for((width, 30));
            assert_eq!((areas.side, areas.top), (side, 1), "{width}");
        }
    }

    #[test]
    fn a_click_finds_the_side_lyrics_where_they_are_drawn() {
        let mut pane = paneled(LyricMode::Side, (160, 40));
        pane.open(Source::Liked);
        fill();
        pane.toggle_overlay();
        let Some(area) = pane.areas_for(pane.size).overlay else {
            panic!("no lyrics");
        };
        // A click in the middle of them reaches no view, and one on their button closes them.
        pane.on_mouse(testing::mouse(MouseKind::Down, area.x + 5, area.y + 9));
        assert_eq!(pane.screen.list.selected, 0);
        assert!(pane.screen.lyrics_open);
        pane.on_mouse(testing::mouse(MouseKind::Down, area.x + 1, area.y));
        assert!(!pane.screen.lyrics_open);
    }

    #[test]
    fn side_lyrics_leave_the_queue_page_and_their_own_header() {
        testing::hints();
        let mut pane = paneled(LyricMode::Side, (160, 40));
        testing::hints();
        assert!(settings::update(|set| set.lyrics = true).is_ok());
        pane.toggle_overlay();
        assert_eq!(pane.spread(pane.body()), crate::ui::now::Spread::Queue);
        // What is said in place of the words is under the line that says where they are from.
        let mut frame = Frame::new(160, 40);
        pane.render(&mut frame);
        let row = |text: &str| {
            let op = frame
                .ops
                .iter()
                .find(|op| testing::text_of(op).contains(text));
            op.map(|op| op.y)
        };
        let source = row("lrclib.net");
        assert!(source.is_some() && source < row("looking"), "{source:?}");
    }

    /// A wide pane with the lyrics over it, and where their icon `nth` from the left is.
    fn full() -> (Spotify, impl Fn(u16) -> u16) {
        assert!(settings::update(|set| {
            set.layout = settings::Layout::Spotify;
            set.set_theme(crate::theme::Theme::Spotify);
        })
        .is_ok());
        let mut pane = pane(LyricMode::Full, (100, 30));
        pane.on_key(testing::key("l"));
        (pane, |nth| 100 - controls_width() + nth * deck::BUTTON.0)
    }

    /// What Rex is asked to zoom to, if it is.
    fn zooms(pane: &mut Spotify) -> Option<bool> {
        let calls = pane.take_calls().into_iter();
        let mut zooms = calls.filter(|call| call.method == "session.zoom_block");
        zooms.next().and_then(|call| call.params["zoom"].as_bool())
    }

    #[test]
    fn the_icons_of_lyrics_that_take_all_do_what_they_show() {
        let (mut pane, at) = full();
        let click = |pane: &mut Spotify, x| pane.on_mouse(testing::mouse(MouseKind::Down, x, 2));
        // The whole window, and back.
        click(&mut pane, at(3));
        assert_eq!(zooms(&mut pane), Some(true));
        click(&mut pane, at(3));
        assert_eq!(zooms(&mut pane), Some(false));
        // Closing gives the window back only if it was taken.
        click(&mut pane, at(4));
        assert!(!pane.screen.lyrics_open);
        assert_eq!(zooms(&mut pane), None);
        pane.on_key(testing::key("l"));
        click(&mut pane, at(3));
        assert_eq!(zooms(&mut pane), Some(true));
        pane.on_key(testing::key("Esc"));
        assert_eq!(zooms(&mut pane), Some(false));
        // So does the key that closes them.
        pane.on_key(testing::key("l"));
        click(&mut pane, at(3));
        assert_eq!(zooms(&mut pane), Some(true));
        pane.on_key(testing::key("l"));
        assert_eq!(zooms(&mut pane), Some(false));
        // The menu of the song, over the lyrics and under the icons.
        pane.on_key(testing::key("l"));
        click(&mut pane, at(2));
        assert!(pane.screen.lyrics_open && pane.popup());
        let anchor = pane.screen.menu.as_ref().and_then(|menu| menu.anchor);
        assert_eq!(anchor.map(|at| at.1), Some(1 + deck::BUTTON.1));
        assert!(testing::screen(&pane).contains("Add to queue"));
        pane.on_key(testing::key("Esc"));
        assert!(pane.screen.lyrics_open && pane.screen.menu.is_none());
        // The artist.
        let (mut pane, at) = full();
        let playing = pane.report.playback.as_mut();
        if let Some(playing) = playing {
            playing.artist_uri = "spotify:artist:a".to_owned();
        }
        click(&mut pane, at(0));
        assert!(!pane.screen.lyrics_open);
    }

    #[test]
    fn a_narrow_pane_has_no_icons_over_its_lyrics() {
        let narrow = Rect {
            x: 1,
            y: 1,
            width: ROOMY - 1,
            height: 20,
        };
        assert_eq!(controls(narrow).count(), 0);
        assert_eq!(beside_controls(narrow).width, narrow.width);
        let wide = Rect {
            width: ROOMY,
            ..narrow
        };
        assert_eq!(controls(wide).count(), CONTROLS.len());
    }
}
