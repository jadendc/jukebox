//! What goes above the rows of a playlist or an album, under the header of the page: its cover, its name, how
//! much is in it, and buttons to play or shuffle it. It only draws what the list has loaded.

use super::{
    big,
    chrome::{accent_fill, print_to, quiet_fill},
    Spotify, View,
};
use crate::{api::Source, state::Listing, thumbs};
use rexkit_block::{widgets::width, Frame, MouseEvent, MouseKind, Style};

/// Its lines: the name, the count, the buttons and an empty one.
const ROWS: u16 = 4;
/// With a large cover: the cover, an empty line, the buttons and another.
const TALL_ROWS: u16 = TALL_COVER / 2 + 3;
/// The columns of the large cover.
const TALL_COVER: u16 = 16;
/// The smallest view that has the large one.
const TALL_FROM: (u16, u16) = (70, 28);
/// A shorter view keeps its lines for the songs.
const LEAST_HEIGHT: u16 = 14;
/// A narrower one has no room for the cover, as its rows don't either.
const COVER_FROM_WIDTH: u16 = 60;
const PLAY: &str = " ▸ play ";
const SHUFFLE: &str = " ⇄ shuffle ";
/// The columns of the two buttons.
const PLAY_X: u16 = 3;
const SHUFFLE_X: u16 = 12;
/// What the header is of.
struct Head<'a> {
    uri: &'a str,
    name: &'a str,
    kind: &'static str,
}

/// The line that says how much is in the list. The count and the time are only known once every
/// row is here.
pub(super) fn amount(listing: &Listing) -> String {
    let songs = listing.rows.len();
    if listing.next.is_some() {
        return format!("{songs}+ songs");
    }
    if listing.loading || listing.problem.is_some() {
        return String::new();
    }
    let minutes = listing.rows.iter().map(|row| row.duration_ms).sum::<u64>() / 60_000;
    let time = match (minutes / 60, minutes % 60) {
        (0, minutes) => format!("{minutes} min"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    };
    let s = if songs == 1 { "" } else { "s" };
    format!("{songs} song{s} · {time}")
}

impl Spotify {
    /// The playlist or album that has a header. `None` where none shows.
    fn headed(&self) -> Option<Head<'_>> {
        if self.screen.view != View::List || self.body().1 < LEAST_HEIGHT {
            return None;
        }
        let (uri, name, kind) = match self.screen.trail.last()? {
            Source::Playlist { uri, name } => (uri, name, "Playlist"),
            // Only the Spotify layout heads an album, as the app does.
            Source::Album { uri, name } if paneled() => (uri, name, "Album"),
            _ => return None,
        };
        Some(Head { uri, name, kind })
    }

    /// Whether the header is the tall one, with a large cover and name.
    pub(super) fn tall_header(&self) -> bool {
        let (wide, height) = self.body();
        let roomy = wide >= TALL_FROM.0 && height >= TALL_FROM.1;
        roomy && paneled() && !crate::settings::get().compact && self.headed().is_some()
    }

    fn header_has_cover(&self) -> bool {
        self.body().0 >= COVER_FROM_WIDTH && !crate::settings::get().compact
    }

    /// The rows that the header takes above the list. None without one.
    pub(super) fn header_rows(&self) -> u16 {
        let rows = if self.tall_header() { TALL_ROWS } else { ROWS };
        self.headed().map_or(0, |_| rows)
    }

    /// Draws it from row `top`, when `header_rows` isn't 0.
    pub(super) fn draw_header(&self, frame: &mut Frame, listing: &Listing, top: u16) {
        let Some(Head { name, kind, .. }) = self.headed() else {
            return;
        };
        if self.tall_header() {
            return self.draw_tall_header(frame, listing, top, (name, kind));
        }
        let mut x = 3;
        if self.header_has_cover() {
            let url = self.header_cover(listing).unwrap_or_default();
            if !self
                .thumbs()
                .draw(frame, x, top, url, self.marks_pictures())
            {
                for y in top..top + thumbs::ROWS {
                    frame.print_styled(x, y, "░░░░", Style::plain().dim());
                }
            }
            x += thumbs::COLUMNS + 1;
        }
        let end = frame.width;
        print_to(frame, (x, top), end, name, Style::plain().bold());
        let dim = Style::plain().dim();
        print_to(frame, (x, top + 1), end, &amount(listing), dim);
        frame.print_styled(PLAY_X, top + 2, PLAY, accent_fill());
        frame.print_styled(SHUFFLE_X, top + 2, SHUFFLE, quiet_fill());
    }

    fn draw_tall_header(
        &self,
        frame: &mut Frame,
        listing: &Listing,
        top: u16,
        (name, kind): (&str, &str),
    ) {
        let url = self.header_cover(listing).unwrap_or_default();
        let thumbs = self.thumbs();
        if !thumbs.draw_card(frame, (3, top), TALL_COVER, url, self.marks_pictures()) {
            let blank = "░".repeat(usize::from(TALL_COVER));
            for y in top..top + TALL_COVER / 2 {
                frame.print_styled(3, y, blank.clone(), Style::plain().dim());
            }
        }
        let x = 3 + TALL_COVER + 2;
        let end = frame.width;
        let plain = Style::plain();
        let bold = Style::plain().bold();
        // The words stand on the foot of the cover, as in the app.
        let foot = top + TALL_COVER / 2 - 1;
        let year = listing.about.as_ref().and_then(|about| about.year);
        let counted = match (year.filter(|_| kind == "Album"), amount(listing)) {
            (Some(year), songs) if !songs.is_empty() => format!("{year} · {songs}"),
            (_, songs) => songs,
        };
        print_to(frame, (x, foot), end, &counted, Style::plain().dim());
        let large = big::draws(name) && big::width(name) < usize::from(end.saturating_sub(x));
        let above = if large {
            let first = foot - 1 - u16::try_from(big::ROWS).unwrap_or(0);
            for (y, row) in (first..).zip(big::rows(name)) {
                frame.print_styled(x, y, row, bold.clone());
            }
            first - 1
        } else {
            print_to(frame, (x, foot - 2), end, name, bold);
            foot - 4
        };
        print_to(frame, (x, above), end, kind, plain);
        let buttons = top + TALL_COVER / 2 + 1;
        frame.print_styled(PLAY_X, buttons, PLAY, accent_fill());
        frame.print_styled(SHUFFLE_X, buttons, SHUFFLE, quiet_fill());
        let colors = thumbs.rgb(url);
        super::tint::head(frame, &colors, (top, buttons));
    }

    /// `true` if the event was for one of its buttons.
    pub(super) fn header_mouse(&mut self, event: &MouseEvent) -> bool {
        // Its first row is under those of the page's header.
        let below = if self.tall_header() {
            TALL_COVER / 2 + 1
        } else {
            2
        };
        let buttons = self.rows_from().saturating_sub(self.header_rows()) + below;
        let Some(Head { uri, .. }) = self.headed() else {
            return false;
        };
        if event.kind != MouseKind::Down || event.y != buttons {
            return false;
        }
        let over = |x: u16, label: &str| {
            (usize::from(x)..usize::from(x) + width(label)).contains(&usize::from(event.x))
        };
        let uri = uri.to_owned();
        if over(PLAY_X, PLAY) {
            self.start_playing(&["start", &uri, "", "0"]);
        } else if over(SHUFFLE_X, SHUFFLE) {
            self.start_playing(&["shuffled", &uri]);
        } else {
            return false;
        }
        self.screen.trail.clear();
        self.show(View::Player);
        true
    }

    /// The address of its cover, to have it downloaded.
    pub(super) fn header_cover<'a>(&self, listing: &'a Listing) -> Option<&'a str> {
        self.headed().filter(|_| self.header_has_cover())?;
        let image = listing.about.as_ref()?.image.as_str();
        Some(image).filter(|url| !url.is_empty())
    }
}

/// Whether the layout is the one with panels.
fn paneled() -> bool {
    super::surface::canvas(&crate::settings::get()).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        api::{About, Found},
        settings, testing,
    };
    use rexkit_block::RexBlock;

    fn pane(songs: u32, next: Option<u32>) -> Spotify {
        let mut pane = testing::pane();
        pane.on_resize(80, 30);
        pane.open(Source::Playlist {
            uri: "spotify:playlist:p".to_owned(),
            name: "Mix".to_owned(),
        });
        let row = |at| Found {
            kind: "song".to_owned(),
            name: format!("Song {at}"),
            uri: format!("spotify:track:{at}"),
            duration_ms: 25 * 60_000,
            ..Found::default()
        };
        Listing::update(|listing| {
            listing.loading = false;
            listing.next = next;
            listing.rows = (0..songs).map(row).collect();
            listing.about = Some(About {
                image: "https://i.scdn.co/image/x".to_owned(),
                ..About::default()
            });
        });
        pane
    }

    fn click(pane: &mut Spotify, x: u16) {
        let y = pane.rows_from() - 2;
        pane.on_mouse(testing::mouse(MouseKind::Down, x, y));
    }

    #[test]
    fn says_how_much_is_in_it_once_all_is_loaded() {
        let shown = testing::screen_of(&pane(3, None), 80, 30);
        assert!(shown.contains("3 songs · 1 h 15 min"), "{shown}");
        assert!(shown.contains(PLAY) && shown.contains(SHUFFLE) && shown.contains("Mix"));
        assert!(testing::screen_of(&pane(1, None), 80, 30).contains("1 song · 25 min"));
        let more = testing::screen_of(&pane(2, Some(50)), 80, 30);
        assert!(more.contains("2+ songs") && !more.contains("min"), "{more}");
    }

    #[test]
    fn has_a_cover_where_rows_have_one_and_goes_in_a_short_pane() {
        let mut pane = pane(3, None);
        let listing = Listing::load();
        assert_eq!(
            pane.header_cover(&listing),
            Some("https://i.scdn.co/image/x")
        );
        assert!(settings::update(|settings| settings.compact = true).is_ok());
        assert_eq!(pane.header_cover(&listing), None);
        pane.on_resize(80, 10);
        assert_eq!(pane.header_rows(), 0);
        assert!(!testing::screen_of(&pane, 80, 10).contains(SHUFFLE));
    }

    #[test]
    fn its_buttons_play_and_shuffle_it() {
        for (x, command) in [(PLAY_X, "start"), (SHUFFLE_X, "shuffled")] {
            let mut pane = pane(3, None);
            click(&mut pane, 70);
            assert_eq!(pane.screen.view, View::List);
            click(&mut pane, x);
            assert_eq!(pane.screen.view, View::Player);
            let started = testing::started();
            let last = started.last().map(|words| words[..2].join(" "));
            assert_eq!(last, Some(format!("{command} spotify:playlist:p")));
        }
    }

    fn tall(source: Source) -> Spotify {
        let mut pane = pane(3, None);
        assert!(settings::update(|set| {
            set.layout = settings::Layout::Spotify;
            set.set_theme(crate::theme::Theme::Spotify);
        })
        .is_ok());
        pane.screen.trail = vec![source];
        pane.on_resize(120, 40);
        pane
    }

    #[test]
    fn a_roomy_pane_heads_an_album_with_a_large_cover_and_name() {
        let pane = tall(Source::Album {
            uri: "spotify:album:1".to_owned(),
            name: "Tides".to_owned(),
        });
        assert!(pane.tall_header());
        assert_eq!(pane.header_rows(), TALL_ROWS);
        let shown = testing::screen_of(&pane, 120, 40);
        assert!(shown.contains("Album") && shown.contains("play"), "{shown}");
        assert!(shown.contains(&big::rows("Tides")[0]), "{shown}");
    }

    #[test]
    fn a_name_too_long_for_large_letters_stays_small() {
        let name = "A name that goes on and on well past the edge of any pane".to_owned();
        let pane = tall(Source::Playlist {
            uri: "spotify:playlist:1".to_owned(),
            name,
        });
        let shown = testing::screen_of(&pane, 120, 40);
        assert!(
            shown.contains("Playlist") && shown.contains("A name that"),
            "{shown}"
        );
    }
}
