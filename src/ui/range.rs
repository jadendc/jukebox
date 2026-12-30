//! The spans of time above your top artists, to choose with Tab, the arrows or a click.

use super::{chrome::accent_fill, Spotify};
use crate::api::Source;
use rexkit_block::{widgets::width, KeyEvent, MouseEvent, MouseKind, Span, Style};

const RANGES: [(Source, &str); 3] = [
    (Source::TopMonth, "4 weeks"),
    (Source::TopArtists, "6 months"),
    (Source::TopYear, "1 year"),
];
const GAP: u16 = 2;

impl Spotify {
    /// Which of them shows.
    fn range_at(&self) -> Option<usize> {
        let last = self.screen.trail.last()?;
        RANGES.iter().position(|range| range.0 == *last)
    }

    pub(super) fn range_bar(&self) -> Option<Vec<Span>> {
        let on = self.range_at()?;
        let mut spans = Vec::new();
        for (at, (_, name)) in RANGES.iter().enumerate() {
            if at > 0 {
                spans.push(Span::raw("  "));
            }
            let style = if at == on {
                accent_fill()
            } else {
                Style::plain().dim()
            };
            spans.push(Span::styled(*name, style));
        }
        Some(spans)
    }

    fn choose_range(&mut self, to: usize) {
        self.disarm();
        if self.range_at() != Some(to) {
            self.screen.trail.pop();
            self.screen.trail.push(RANGES[to].0.clone());
            self.load_top();
        }
    }

    pub(super) fn range_key(&mut self, event: &KeyEvent) -> bool {
        let Some(on) = self.range_at().filter(|_| !event.ctrl && !event.alt) else {
            return false;
        };
        let back = RANGES.len() - 1;
        let step = match event.key.as_str() {
            "Tab" if event.shift => back,
            "Left" | "BackTab" => back,
            "Right" | "Tab" => 1,
            _ => return false,
        };
        self.choose_range((on + step) % RANGES.len());
        true
    }

    /// `true` if the event was a click on one, on the status line.
    pub(super) fn range_mouse(&mut self, event: &MouseEvent) -> bool {
        if self.range_at().is_none() || event.kind != MouseKind::Down || event.y != 4 {
            return false;
        }
        let mut x = 3;
        let hit = RANGES.iter().position(|(_, name)| {
            let cells = u16::try_from(width(name)).unwrap_or(0);
            let here = (x..x + cells).contains(&event.x);
            x += cells + GAP;
            here
        });
        hit.map(|to| self.choose_range(to)).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{state::Listing, testing};
    use rexkit_block::RexBlock;

    #[test]
    fn tab_arrows_and_clicks_choose_the_span() {
        let mut pane = testing::pane();
        pane.open(Source::TopArtists);
        Listing::update(|listing| listing.loading = false);
        assert!(testing::screen(&pane).contains("6 months"));
        let shows = |pane: &Spotify| pane.screen.trail.last().cloned();
        for (key, range) in [
            ("Right", Source::TopYear),
            ("Tab", Source::TopMonth),
            ("Left", Source::TopYear),
            ("BackTab", Source::TopArtists),
        ] {
            pane.on_key(testing::key(key));
            assert_eq!(shows(&pane), Some(range), "{key}");
        }
        Listing::update(|listing| listing.loading = false);
        for (x, range) in [(3, Source::TopMonth), (25, Source::TopYear)] {
            pane.on_mouse(testing::mouse(MouseKind::Down, x, 4));
            assert_eq!(shows(&pane), Some(range), "{x}");
            Listing::update(|listing| listing.loading = false);
        }
        pane.on_key(testing::key("Esc"));
        assert_eq!(pane.screen.view, super::super::View::Player);
    }
}
