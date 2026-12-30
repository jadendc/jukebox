//! The lyrics over the views: whether they are open, and what they take of the keys and the mouse.
//! `layout` says where they go. Nothing opens them yet; the lyrics view still does that work.

use super::{layout::Rect, Mode, Spotify, View};
use rexkit_block::{Frame, KeyEvent, MouseEvent};

impl Spotify {
    // Nothing opens them yet.
    #[allow(dead_code)]
    pub(super) fn toggle_overlay(&mut self) {
        self.screen.lyrics_open = !self.screen.lyrics_open;
        self.screen.lyrics_top = 0;
        if self.screen.lyrics_open {
            self.want_lyrics();
        }
    }

    pub(super) const fn close_overlay(&mut self) {
        self.screen.lyrics_open = false;
    }

    /// Closes lyrics that take all, so that what was asked for doesn't open out of sight.
    pub(super) fn uncover(&mut self) {
        if self.view_hidden() {
            self.close_overlay();
        }
    }

    // Nothing to draw yet.
    #[allow(clippy::unused_self, clippy::missing_const_for_fn)]
    pub(super) fn draw_overlay(&self, _frame: &mut Frame, _area: Rect) {}

    /// `true` if the key was for the lyrics, or would act on a view that they hide.
    pub(super) fn overlay_key(&mut self, event: &KeyEvent) -> bool {
        let typing = self.screen.view == View::List && !matches!(self.screen.mode, Mode::Browse);
        if !self.screen.lyrics_open || typing {
            return false;
        }
        if event.key == "Esc" {
            self.close_overlay();
            return true;
        }
        if !self.view_hidden() {
            return false;
        }
        match event.key.as_str() {
            "Space" | " " => self.toggle(),
            // These open something, which closes the lyrics.
            "," | "g" | "w" | "?" => return false,
            _ => {}
        }
        true
    }

    /// `true` if the event is over the lyrics, so that no view gets it.
    // Scrolling and closing will change the pane.
    #[allow(clippy::needless_pass_by_ref_mut)]
    pub(super) fn overlay_mouse(&mut self, event: &MouseEvent) -> bool {
        let area = self.areas_for(self.size).overlay;
        area.is_some_and(|area| area.contains(event.x, event.y))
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
    use rexkit_block::{widgets::width, MouseKind, RexBlock};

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

    /// Everything that the view draws stays out of the lyrics' part.
    fn assert_keeps_out(pane: &Spotify) {
        let (columns, height) = pane.size;
        let mut frame = Frame::new(columns, height);
        pane.render(&mut frame);
        let Some(area) = pane.areas_for(pane.size).overlay else {
            panic!("no lyrics");
        };
        for op in &frame.ops {
            let text: String = op.spans.iter().map(|span| span.text.as_str()).collect();
            let cells = u16::try_from(width(&text)).unwrap_or(u16::MAX);
            let over = (op.x..op.x.saturating_add(cells)).any(|x| area.contains(x, op.y));
            assert!(!over, "{text:?} at {},{} in {columns}x{height}", op.x, op.y);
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
}
