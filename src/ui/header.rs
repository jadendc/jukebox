//! What goes above the rows of a playlist, an album or an artist, under the header of the page: its
//! cover, its name, how much is in it, and buttons to play or shuffle it. An artist's has buttons to
//! follow them and to read about them too. It only draws what the list has loaded.

use super::{
    chrome::{accent_fill, print_to, quiet_fill},
    deck, Spotify, View,
};
use crate::{
    api::Source,
    art::{self, Button, Icon, Place},
    state::Listing,
    thumbs,
};
use rexkit_block::{
    widgets::{truncate, width},
    Frame, MouseEvent, MouseKind, Style,
};

/// Its lines: the name, the count, the buttons and an empty one.
const ROWS: u16 = 4;
/// With a large cover: the cover, an empty line, the buttons and another.
const TALL_ROWS: u16 = TALL_COVER / 2 + 3;
/// The columns of the large cover.
const TALL_COVER: u16 = 16;
/// The rows of the name in large letters.
const NAME_ROWS: u16 = 3;
/// The round buttons under the cover, each four columns wide.
const PLAY_AT: u16 = 3;
const SHUFFLE_AT: u16 = 8;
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
/// An artist's buttons, after those: where they start beside worded and beside round ones.
const FOLLOW_X: u16 = 25;
const ROUND_FOLLOW_X: u16 = 14;
const FOLLOW: &str = " follow ";
const FOLLOWING: &str = " following ";
const ABOUT: &str = " about › ";
const ARTIST: &str = "Artist";
/// What stands for Liked Songs where a list has an address.
pub(crate) const LIKED_SONGS: &str = "liked";
/// What the header is of.
pub(super) struct Head<'a> {
    uri: &'a str,
    name: &'a str,
    kind: &'static str,
}

/// The line that says how much is in the list. The count and the time are only known once every
/// row is here.
pub(super) fn amount(listing: &Listing) -> String {
    if matches!(listing.source, Some(Source::Artist { .. })) {
        // The artist's own row is no release of theirs, nor is the way to what they appear on.
        let releases = listing.rows.iter();
        let releases = releases.filter(|row| !matches!(row.kind.as_str(), "" | "artist"));
        let count = releases.count();
        let more = if listing.next.is_some() { "+" } else { "" };
        let s = if count == 1 { "" } else { "s" };
        let loading = listing.loading && count == 0;
        return if loading {
            String::new()
        } else {
            format!("{count}{more} release{s}")
        };
    }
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
    pub(super) fn headed(&self) -> Option<Head<'_>> {
        if self.screen.view != View::List {
            return None;
        }
        let short = self.body().1 < LEAST_HEIGHT;
        let (uri, name, kind) = match self.screen.trail.last()? {
            // In place of their row, so at any height.
            Source::Artist { uri, name } if paneled() => (uri, name, ARTIST),
            _ if short => return None,
            // Only the Spotify layout heads them, as the app does.
            Source::Liked if crate::settings::get().layout == crate::settings::Layout::Spotify => {
                return Some(Head {
                    uri: LIKED_SONGS,
                    name: "Liked Songs",
                    kind: "Playlist",
                })
            }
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
        let rows = if self.tall_header() {
            // Round buttons take a row more than worded ones.
            TALL_ROWS + u16::from(self.round_buttons())
        } else {
            ROWS
        };
        self.headed().map_or(0, |_| rows)
    }

    /// Whether the tall header's buttons and name are pictures.
    fn round_buttons(&self) -> bool {
        let set = crate::settings::get();
        !set.labels && !set.plain && self.marks_pictures()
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
        if self.header_has_cover() && self.liked_head() {
            self.draw_heart(frame, (x, top, thumbs::COLUMNS, thumbs::ROWS));
            x += thumbs::COLUMNS + 1;
        } else if self.header_has_cover() {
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
        frame.print_styled(SHUFFLE_X, top + 2, SHUFFLE, self.shuffle_style());
        self.draw_artist_buttons(frame, FOLLOW_X, top + 2);
    }

    /// Whether the header is that of Liked Songs.
    fn liked_head(&self) -> bool {
        self.headed().is_some_and(|head| head.uri == LIKED_SONGS)
    }

    /// The cover of Liked Songs, over a heart in one color until the picture shows.
    pub(super) fn draw_heart(
        &self,
        frame: &mut Frame,
        (x, y, columns, rows): (u16, u16, u16, u16),
    ) {
        let style = Style::plain().fg("#ffffff").bg("#5038a0");
        let place = Place {
            x,
            y,
            columns,
            rows,
        };
        if let Some(path) = self
            .marks_pictures()
            .then(|| art::liked_cover(rows))
            .flatten()
        {
            return art::show(frame, &place, &path, None, ("♥", style));
        }
        let room = usize::from(columns);
        for row in 0..rows {
            let says = if row == rows / 2 { "♥" } else { "" };
            frame.print_styled(x, y + row, format!("{says:^room$}"), style.clone());
        }
    }

    /// The artist whose page has the header.
    pub(super) fn headed_artist(&self) -> Option<&str> {
        let head = self.headed().filter(|head| head.kind == ARTIST)?;
        Some(head.uri)
    }

    fn follow_says(&self, uri: &str) -> &'static str {
        if self.hearts().liked(uri) {
            FOLLOWING
        } else {
            FOLLOW
        }
    }

    fn draw_artist_buttons(&self, frame: &mut Frame, x: u16, y: u16) {
        let Some(uri) = self.headed_artist() else {
            return;
        };
        let says = self.follow_says(uri);
        frame.print_styled(x, y, says, quiet_fill());
        frame.print_styled(x + super::cells(says) + 1, y, ABOUT, quiet_fill());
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
        let liked = self.liked_head();
        if liked {
            self.draw_heart(frame, (3, top, TALL_COVER, TALL_COVER / 2));
        } else if !thumbs.draw_card(frame, (3, top), TALL_COVER, url, self.marks_pictures()) {
            let blank = "░".repeat(usize::from(TALL_COVER));
            for y in top..top + TALL_COVER / 2 {
                frame.print_styled(3, y, blank.clone(), Style::plain().dim());
            }
        }
        let x = 3 + TALL_COVER + 2;
        let end = frame.width;
        let year = listing.about.as_ref().and_then(|about| about.year);
        let by = listing.about.as_ref().map_or("", |about| about.by.as_str());
        let album = kind == "Album";
        let counted = [
            by.to_owned(),
            year.filter(|_| album)
                .map_or_else(String::new, |year| year.to_string()),
            amount(listing),
        ];
        let counted: Vec<_> = counted.into_iter().filter(|one| !one.is_empty()).collect();
        // The words stand on the foot of the cover, as in the app.
        let foot = top + TALL_COVER / 2 - 1;
        let dim = Style::plain().dim();
        print_to(frame, (x, foot), end, &counted.join(" • "), dim);
        print_to(frame, (x, top + 2), end, kind, Style::plain());
        self.draw_name(frame, (x, top + 3), name);
        let buttons = top + TALL_COVER / 2 + 1;
        let last = if self.round_buttons() {
            Self::draw_round(frame, buttons, self.shuffle_on());
            self.draw_artist_buttons(frame, ROUND_FOLLOW_X, buttons);
            buttons + 1
        } else {
            frame.print_styled(PLAY_X, buttons, PLAY, accent_fill());
            frame.print_styled(SHUFFLE_X, buttons, SHUFFLE, self.shuffle_style());
            self.draw_artist_buttons(frame, FOLLOW_X, buttons);
            buttons
        };
        // The wash under Liked Songs is its cover's blue.
        let colors = if liked {
            [80, 56, 160].repeat(4)
        } else {
            thumbs.rgb(url)
        };
        // From the top of the panel, behind the button back too, as in the app.
        super::tint::head(frame, &colors, (1, last));
    }

    /// The name in large letters where it can be, from row `y`, and else in bold.
    fn draw_name(&self, frame: &mut Frame, (x, y): (u16, u16), name: &str) {
        let bold = Style::plain().bold();
        let palette = crate::settings::get().palette();
        let white = palette.text.unwrap_or("#ffffff");
        let room = frame.width.saturating_sub(x + 1);
        let large = self
            .marks_pictures()
            .then(|| art::name(name, white, (room, NAME_ROWS)))
            .flatten();
        let Some((path, columns)) = large else {
            return print_to(frame, (x, y + 1), frame.width, name, bold);
        };
        let place = Place {
            x,
            y,
            columns,
            rows: NAME_ROWS,
        };
        // Until the picture shows, the name in the middle row, from the left.
        let says = format!(
            "{:<1$}",
            truncate(name, usize::from(columns)),
            usize::from(columns)
        );
        art::show(frame, &place, &path, palette.background, (&says, bold));
    }

    /// The text button to shuffle stands out while shuffle is on.
    fn shuffle_style(&self) -> Style {
        if self.shuffle_on() {
            accent_fill()
        } else {
            quiet_fill()
        }
    }

    /// The round buttons to play and shuffle, from row `y`.
    fn draw_round(frame: &mut Frame, y: u16, shuffled: bool) {
        let (_, _, muted) = deck::colors();
        let palette = crate::settings::get().palette();
        let behind = palette.background;
        let buttons = [
            (
                PLAY_AT,
                Icon::Play,
                "#000000".to_owned(),
                Some(super::accent()),
            ),
            (
                SHUFFLE_AT,
                Icon::Shuffle,
                if shuffled { super::accent() } else { muted },
                None,
            ),
        ];
        for (x, icon, ink, disc) in buttons {
            let what = Button {
                icon,
                ink,
                // The header's color shows around it.
                ground: String::new(),
                disc,
                dot: shuffled && icon == Icon::Shuffle,
            };
            let place = Place {
                x,
                y,
                columns: deck::BUTTON.0,
                rows: deck::BUTTON.1,
            };
            let says = format!("{:^1$}", deck::says(icon), usize::from(place.columns));
            if let Some(path) = art::button(&what) {
                let style = Style::plain().fg(&what.ink);
                art::show(frame, &place, &path, behind, (&says, style));
            }
        }
    }

    /// `true` if the event was for one of its buttons.
    pub(super) fn header_mouse(&mut self, event: &MouseEvent) -> bool {
        if self.artist_mouse(event) {
            return true;
        }
        let (Some(Head { uri, .. }), Some(buttons)) = (self.headed(), self.header_buttons()) else {
            return false;
        };
        let round = self.tall_header() && self.round_buttons();
        let row = event.y == buttons || (round && event.y == buttons + 1);
        if event.kind != MouseKind::Down || !row {
            return false;
        }
        let over = |x: u16, wide: usize| {
            (usize::from(x)..usize::from(x) + wide).contains(&usize::from(event.x))
        };
        let (play, shuffle) = if round {
            (over(PLAY_AT, 4), over(SHUFFLE_AT, 4))
        } else {
            (over(PLAY_X, width(PLAY)), over(SHUFFLE_X, width(SHUFFLE)))
        };
        let uri = uri.to_owned();
        // The page stays, as in the app.
        if play && self.shuffle_on() {
            self.start_playing(&["shuffled", &uri]);
        } else if play {
            self.start_playing(&["start", &uri, "", "0"]);
        } else if shuffle {
            self.toggle_shuffle();
        } else {
            return false;
        }
        true
    }

    /// The first row of the header's buttons. `None` without a header.
    pub(super) fn header_buttons(&self) -> Option<u16> {
        self.headed()?;
        // Its first row is under those of the page's header.
        let below = if self.tall_header() {
            TALL_COVER / 2 + 1
        } else {
            2
        };
        Some(self.rows_from().saturating_sub(self.header_rows()) + below)
    }

    /// A click on an artist's photo, name or own buttons.
    fn artist_mouse(&mut self, event: &MouseEvent) -> bool {
        let Some(uri) = self.headed_artist().map(str::to_owned) else {
            return false;
        };
        if event.kind != MouseKind::Down {
            return false;
        }
        let Some(row) = event
            .y
            .checked_sub(self.rows_from().saturating_sub(self.header_rows()))
        else {
            return false;
        };
        let tall = self.tall_header();
        let x = usize::from(event.x);
        let name = self.headed().map_or("", |head| head.name);
        let (named, buttons, follow) = if tall {
            // The photo, and the name beside it, large or not.
            let photo = row < TALL_COVER / 2 && (3..3 + usize::from(TALL_COVER)).contains(&x);
            let beside =
                (2..2 + NAME_ROWS + 1).contains(&row) && x >= 3 + usize::from(TALL_COVER) + 2;
            let follow = if self.round_buttons() {
                ROUND_FOLLOW_X
            } else {
                FOLLOW_X
            };
            (photo || beside, TALL_COVER / 2 + 1, follow)
        } else {
            let from = if self.header_has_cover() {
                3 + usize::from(thumbs::COLUMNS) + 1
            } else {
                3
            };
            let over = row == 0 && (3..from + width(name)).contains(&x);
            (over, 2, FOLLOW_X)
        };
        let says = self.follow_says(&uri);
        let over = |from: u16, says: &str| {
            (usize::from(from)..usize::from(from) + width(says)).contains(&x)
        };
        let about = follow + super::cells(says) + 1;
        if named || row == buttons && over(about, ABOUT) {
            self.open_info(&uri);
        } else if row == buttons && over(follow, says) {
            self.like(&uri);
        } else {
            return false;
        }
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
    fn play_starts_it_and_stays_on_its_page() {
        let mut pane = pane(3, None);
        click(&mut pane, 40);
        click(&mut pane, PLAY_X);
        assert_eq!(pane.screen.view, View::List);
        let started = testing::started();
        let last = started.last().map(|words| words[..2].join(" "));
        assert_eq!(last, Some("start spotify:playlist:p".to_owned()));
    }

    #[test]
    fn shuffle_only_turns_it_on_and_play_then_mixes() {
        let mut pane = pane(3, None);
        click(&mut pane, 40);
        let before = testing::started().len();
        click(&mut pane, SHUFFLE_X);
        assert_eq!(testing::started().len(), before);
        assert!(pane.shuffle_on());
        assert_eq!(pane.screen.view, View::List);
        click(&mut pane, PLAY_X);
        let started = testing::started();
        let last = started.last().map(|words| words[..2].join(" "));
        assert_eq!(last, Some("shuffled spotify:playlist:p".to_owned()));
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
    fn a_roomy_pane_heads_an_album_with_a_large_cover_and_its_name() {
        let pane = tall(Source::Album {
            uri: "spotify:album:1".to_owned(),
            name: "Tides".to_owned(),
        });
        assert!(pane.tall_header());
        assert_eq!(pane.header_rows(), TALL_ROWS);
        let shown = testing::screen_of(&pane, 120, 40);
        assert!(shown.contains("Album") && shown.contains("play"), "{shown}");
        assert!(shown.contains("Tides"), "{shown}");
    }

    /// An artist's page with their row and two releases, as it is loaded.
    fn artist(height: u16) -> Spotify {
        let source = Source::Artist {
            uri: "spotify:artist:a".to_owned(),
            name: "Who".to_owned(),
        };
        let mut pane = tall(source.clone());
        pane.on_resize(120, height);
        Listing::update(|listing| {
            listing.source = Some(source);
            listing.rows = [("artist", "Who"), ("album", "One"), ("album", "Two")]
                .into_iter()
                .map(|(kind, name)| Found {
                    kind: kind.to_owned(),
                    name: name.to_owned(),
                    uri: if kind == "artist" {
                        "spotify:artist:a".to_owned()
                    } else {
                        format!("spotify:album:{name}")
                    },
                    ..Found::default()
                })
                .collect();
        });
        pane
    }

    #[test]
    fn an_artist_is_headed_in_place_of_their_row() {
        for height in [40, 12] {
            let shown = testing::screen_of(&artist(height), 120, height);
            assert!(shown.contains("2 releases"), "{shown}");
            assert!(shown.contains(FOLLOW) && shown.contains(ABOUT), "{shown}");
            assert!(!shown.contains("About ›"), "{shown}");
        }
    }

    #[test]
    fn a_click_on_the_artists_name_photo_or_about_opens_their_page() {
        let top = |pane: &Spotify| pane.rows_from() - pane.header_rows();
        // The photo, the name, and the button after follow.
        let about = ROUND_FOLLOW_X + super::super::cells(FOLLOW) + 2;
        for (x, row) in [(5, 2), (25, 4), (about, TALL_COVER / 2 + 1)] {
            let mut pane = artist(40);
            pane.shows_pictures = true;
            let follow = if pane.round_buttons() {
                ROUND_FOLLOW_X
            } else {
                FOLLOW_X
            };
            let x = if x == about {
                follow + super::super::cells(FOLLOW) + 2
            } else {
                x
            };
            let y = top(&pane) + row;
            assert!(pane.header_mouse(&testing::mouse(MouseKind::Down, x, y)));
            assert_eq!(pane.screen.view, View::Info, "{x} {row}");
        }
        let mut pane = artist(12);
        let y = top(&pane);
        assert!(pane.header_mouse(&testing::mouse(MouseKind::Down, 10, y)));
        assert_eq!(pane.screen.view, View::Info);
    }

    #[test]
    fn an_artists_buttons_play_and_follow_them() {
        let mut pane = artist(12);
        let y = pane.rows_from() - 2;
        assert!(pane.header_mouse(&testing::mouse(MouseKind::Down, FOLLOW_X + 1, y)));
        assert_eq!(pane.screen.view, View::List);
        let asked = testing::started();
        assert!(
            asked
                .iter()
                .any(|words| words.contains(&"spotify:artist:a".to_owned())),
            "{asked:?}"
        );
        assert!(pane.header_mouse(&testing::mouse(MouseKind::Down, PLAY_X, y)));
        assert_eq!(pane.screen.view, View::List);
        let last = testing::started().pop().unwrap_or_default();
        assert_eq!(last[..2], ["start", "spotify:artist:a"]);
    }

    #[test]
    fn an_album_has_round_buttons_and_numbered_songs() {
        let mut pane = tall(Source::Album {
            uri: "spotify:album:1".to_owned(),
            name: "Tides".to_owned(),
        });
        Listing::update(|listing| {
            listing.source = Some(Source::Album {
                uri: "spotify:album:1".to_owned(),
                name: "Tides".to_owned(),
            });
            listing.about = Some(About {
                by: "The Band".to_owned(),
                year: Some(2021),
                ..About::default()
            });
            for (at, row) in (0..).zip(&mut listing.rows) {
                row.at = at;
                row.album = "Tides".to_owned();
            }
        });
        pane.shows_pictures = true;
        assert_eq!(pane.header_rows(), TALL_ROWS + 1);
        let shown = testing::screen_of(&pane, 120, 40);
        assert!(shown.contains("The Band • 2021 • 3 songs"), "{shown}");
        assert!(shown.contains('#') && shown.contains("  3"), "{shown}");
        assert!(!shown.contains("  Album "), "{shown}");
        let y = pane.rows_from() - pane.header_rows() + TALL_COVER / 2 + 2;
        // The view starts beside the library and under the top bar.
        let areas = pane.areas_for(pane.size);
        let at = (SHUFFLE_AT + 1 + areas.side, y + areas.top);
        pane.on_mouse(testing::mouse(MouseKind::Down, at.0, at.1));
        assert!(pane.shuffle_on());
    }

    #[test]
    fn a_long_name_is_cut_off_at_the_edge() {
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
