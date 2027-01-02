//! The spans of time above your top songs and top artists, to choose with Tab, the arrows or a click.

use super::{accent, chrome::accent_fill, Spotify};
use crate::api::Source;
use rexkit_block::{KeyEvent, MouseEvent, MouseKind, Span, Style};

type Ranges = [(Source, &'static str); 3];
const ARTISTS: Ranges = [
    (Source::TopMonth, "4 weeks"),
    (Source::TopArtists, "6 months"),
    (Source::TopYear, "1 year"),
];
const SONGS: Ranges = [
    (Source::TopSongsMonth, "4 weeks"),
    (Source::TopSongs, "6 months"),
    (Source::TopSongsYear, "1 year"),
];
/// What saves the top songs that show.
const SAVE: &str = "+ Save as playlist";
/// The row of the tabs, above the status and the column names.
pub(super) const ROW: u16 = 3;
const GAP: u16 = 2;

impl Spotify {
    /// The spans of the list that shows, and which of them it is.
    fn range_at(&self) -> Option<(&'static Ranges, usize)> {
        let last = self.screen.trail.last()?;
        [&SONGS, &ARTISTS].into_iter().find_map(|ranges| {
            let at = ranges.iter().position(|range| range.0 == *last)?;
            Some((ranges, at))
        })
    }

    /// The span of the top songs, where they show.
    pub(super) fn top_songs_span(&self) -> Option<&'static str> {
        let (ranges, at) = self.range_at()?;
        (ranges[0].0 == SONGS[0].0).then(|| ranges[at].1)
    }

    pub(super) fn range_bar(&self) -> Option<Vec<Span>> {
        let (ranges, on) = self.range_at()?;
        let mut spans = Vec::new();
        for (at, (_, name)) in ranges.iter().enumerate() {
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
        if self.top_songs_span().is_some() {
            spans.push(Span::raw("    "));
            spans.push(Span::styled(SAVE, Style::plain().fg(accent())));
        }
        Some(spans)
    }

    fn choose_range(&mut self, to: usize) {
        self.disarm();
        let Some((ranges, _)) = self.range_at().filter(|&(_, at)| at != to) else {
            return;
        };
        {
            self.screen.trail.pop();
            self.screen.trail.push(ranges[to].0.clone());
            self.load_top();
        }
    }

    pub(super) fn range_key(&mut self, event: &KeyEvent) -> bool {
        let Some((ranges, on)) = self.range_at().filter(|_| !event.ctrl && !event.alt) else {
            return false;
        };
        let back = ranges.len() - 1;
        let step = match event.key.as_str() {
            "Tab" if event.shift => back,
            "Left" | "BackTab" => back,
            "Right" | "Tab" => 1,
            _ => return false,
        };
        self.choose_range((on + step) % ranges.len());
        true
    }

    /// `true` if the event was a click on one.
    pub(super) fn range_mouse(&mut self, event: &MouseEvent) -> bool {
        let Some((ranges, _)) = self.range_at() else {
            return false;
        };
        if event.kind != MouseKind::Down || event.y != ROW {
            return false;
        }
        let mut x = 3;
        let hit = ranges.iter().position(|(_, name)| {
            let cells = super::cells(name);
            let here = (x..x + cells).contains(&event.x);
            x += cells + GAP;
            here
        });
        // Two more columns part it from the spans.
        let save = self.top_songs_span().is_some()
            && (x + 2..x + 2 + super::cells(SAVE)).contains(&event.x);
        if save {
            self.save_top();
        }
        hit.map(|to| self.choose_range(to)).is_some() || save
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
            pane.on_mouse(testing::mouse(MouseKind::Down, x, ROW));
            assert_eq!(shows(&pane), Some(range), "{x}");
            Listing::update(|listing| listing.loading = false);
        }
        pane.on_key(testing::key("Esc"));
        assert_eq!(pane.screen.view, super::super::View::Player);
    }

    #[test]
    fn top_songs_can_be_saved_as_a_playlist() {
        let mut pane = testing::pane();
        pane.on_resize(120, 30);
        pane.open(Source::TopSongsYear);
        let song = |uri: &str| crate::api::Found {
            kind: "song".to_owned(),
            name: uri.to_owned(),
            uri: uri.to_owned(),
            ..Default::default()
        };
        Listing::update(|listing| {
            listing.loading = false;
            listing.rows = vec![song("spotify:track:1"), song("spotify:track:2")];
        });
        for key in ["c", "Enter"] {
            pane.on_key(testing::key(key));
        }
        let asked = testing::started();
        let made = [
            "create",
            "Top songs · 1 year",
            "spotify:track:1,spotify:track:2",
        ];
        assert!(asked.iter().any(|words| words[..] == made), "{asked:?}");
        let shown = testing::screen_of(&pane, 120, 30);
        assert!(shown.contains(SAVE), "{shown}");
        // After "4 weeks  6 months  1 year" and four columns.
        pane.on_mouse(testing::mouse(MouseKind::Down, 3 + 25 + 4 + 1, ROW));
        assert!(matches!(pane.screen.mode, super::super::Mode::Edit(_)));
    }

    #[test]
    fn top_songs_have_the_spans_above_their_column_names() {
        let mut pane = testing::pane();
        pane.on_resize(120, 30);
        pane.open(Source::TopSongs);
        let song = crate::api::Found {
            kind: "song".to_owned(),
            name: "One".to_owned(),
            album: "Album".to_owned(),
            uri: "spotify:track:1".to_owned(),
            ..Default::default()
        };
        Listing::update(|listing| {
            listing.loading = false;
            listing.rows = vec![song];
        });
        let shown = testing::screen_of(&pane, 120, 30);
        assert!(
            shown.contains("4 weeks") && shown.contains("Title"),
            "{shown}"
        );
        pane.on_mouse(testing::mouse(MouseKind::Down, 3, ROW));
        assert_eq!(pane.screen.trail.last(), Some(&Source::TopSongsMonth));
    }
}
