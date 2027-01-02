//! The library, left of the view in a wide pane.
//!
//! ```text
//!  Your Library            ‹
//!   Playlists   Albums
//!   Podcasts
//!
//!  ▓▓▓▓ Liked Songs
//!  ▓▓▓▓ Playlist
//! ```

use super::{
    accent,
    chrome::{clicked, quiet_fill},
    deck,
    layout::FOLDED,
    Spotify, View,
};
use crate::{
    api::{Found, Source},
    art::{Button, Icon},
    library::source_of,
    settings::{self, Layout},
    state::UpNext,
    stations, thumbs,
};
use rexkit_block::{widgets::truncate, Frame, MouseEvent, MouseKind, Style};
use serde::{Deserialize, Serialize};

/// What Liked Songs has for an address: the end of what Spotify says plays it.
const LIKED: &str = ":collection";

/// The one kind that the sidebar shows.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Shelf {
    #[default]
    // Where artists were shown, by one who had chosen them.
    #[serde(alias = "Artists")]
    Playlists,
    Albums,
    Podcasts,
}

const CHIPS: [(&str, Shelf); 3] = [
    (" Playlists ", Shelf::Playlists),
    (" Albums ", Shelf::Albums),
    (" Podcasts ", Shelf::Podcasts),
];

/// Where the sidebar and Home are.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(super) struct Browse {
    shelf: Shelf,
    /// The first row of the sidebar that shows.
    top: usize,
    /// The lines that Home is scrolled by.
    pub(super) home_top: u16,
    /// The one part of Home that shows, or 0 for all.
    pub(super) home_only: u8,
}

/// The chips as they wrap in a sidebar this wide, each with its column and row.
fn chips(wide: u16, tall: u16) -> impl Iterator<Item = (u16, u16, &'static str, Shelf)> {
    CHIPS
        .into_iter()
        // From the third column: Rex's padding takes the color of what starts in the second.
        .scan((3, 2), move |(x, y), (label, shelf)| {
            if *x > 3 && *x + super::cells(label) > wide {
                (*x, *y) = (3, *y + tall);
            }
            let at = (*x, *y, label, shelf);
            *x += super::cells(label) + 1;
            Some(at)
        })
}

/// Liked Songs, as a row.
pub(super) fn liked() -> Found {
    Found {
        name: "Liked Songs".to_owned(),
        uri: LIKED.to_owned(),
        opens: Some(Source::Liked),
        ..Found::default()
    }
}

/// Behind the ring where it stands for a cover.
const DJ_TILE: &str = "#1246b8";

/// The DJ's own cover, which Soloist names while it plays. The Web API doesn't show the list.
const DJ_COVER: &str = "https://lexicon-assets.spotifycdn.com/Your-DJ-Cover-Art-300.png";

/// The DJ, as a row.
fn dj() -> Found {
    Found {
        name: "DJ".to_owned(),
        image: DJ_COVER.to_owned(),
        uri: stations::DJ.to_owned(),
        ..Found::default()
    }
}

/// What a row is, under its name.
pub(super) fn about(found: &Found) -> String {
    if found.uri == stations::DJ {
        return "Click to listen".to_owned();
    }
    let kind = match found.kind.as_str() {
        "song" => return found.by.clone(),
        "artist" => "Artist",
        "album" => "Album",
        "podcast" => "Podcast",
        _ => "Playlist",
    };
    if found.by.is_empty() {
        kind.to_owned()
    } else {
        format!("{kind} • {}", found.by)
    }
}

/// Where the rows of a sidebar start, the lines of each, and the empty ones after it.
struct Places {
    folded: bool,
    covers: bool,
    from: u16,
    tall: u16,
    gap: u16,
}

impl Places {
    fn new(wide: u16, chip_rows: u16) -> Self {
        let set = settings::get();
        // Folded by hand, or for lack of room.
        let folded = set.fold_side || wide <= FOLDED;
        let covers = folded || set.layout == Layout::Spotify;
        let last = chips(wide, chip_rows).last();
        let chips_end = last.map_or(2, |chip| chip.1 + chip_rows - 1);
        Self {
            folded,
            covers,
            from: if folded { 3 } else { chips_end + 2 },
            tall: if covers { thumbs::ROWS } else { 1 },
            gap: u16::from(covers),
        }
    }

    /// The rows that fit above line `end`.
    fn fit(&self, end: u16) -> usize {
        usize::from((end.saturating_sub(self.from) + self.gap) / (self.tall + self.gap))
    }

    fn line(&self, at: usize) -> u16 {
        self.from + u16::try_from(at).unwrap_or(0) * (self.tall + self.gap)
    }
}

impl Spotify {
    /// The address of what music is playing from.
    pub(super) fn playing_from(&self) -> String {
        let told = self.report.playback.as_ref();
        let context = told.map_or("", |now| now.context.as_str());
        if !context.is_empty() {
            return context.to_owned();
        }
        // Liked Songs and songs sent by themselves play in nothing that Spotify names.
        match self.playing_list().map(|(source, _)| source) {
            Some(Source::Liked) => LIKED.to_owned(),
            Some(Source::Playlist { uri, .. } | Source::Album { uri, .. }) => uri,
            _ => String::new(),
        }
    }

    /// What music is playing from, by name, with where that opens. From what is kept: nothing is
    /// asked for it. `None` where its name isn't known.
    pub(super) fn came_from(&self) -> Option<(String, Source)> {
        let now = self.report.playback.as_ref()?;
        let uri = self.playing_from();
        if uri.ends_with(LIKED) {
            return Some(("Liked Songs".to_owned(), Source::Liked));
        }
        let library = self.shelves();
        let kept = |rows: &[Found]| {
            let row = rows.iter().find(|row| row.uri == uri);
            row.map(|row| row.name.clone())
        };
        let name = if uri.contains(":playlist:") {
            // One that isn't saved is named by what is up next.
            kept(&library.playlists).or_else(|| {
                let window = UpNext::load().window;
                (window.context == uri && !window.name.is_empty()).then_some(window.name)
            })
        } else if uri.starts_with("spotify:album:") {
            (uri == now.album_uri)
                .then(|| now.album.clone())
                .or_else(|| kept(&library.albums))
        } else if uri.starts_with("spotify:artist:") {
            (uri == now.artist_uri)
                .then(|| now.artist_name.clone())
                .or_else(|| kept(&library.artists))
        } else {
            None
        }?;
        let source = if uri.contains(":playlist:") {
            Source::Playlist {
                uri,
                name: name.clone(),
            }
        } else if uri.starts_with("spotify:album:") {
            Source::Album {
                uri,
                name: name.clone(),
            }
        } else {
            Source::Artist {
                uri,
                name: name.clone(),
            }
        };
        Some((name, source))
    }

    /// Whether music is playing from this row.
    fn plays(found: &Found, from: &str) -> bool {
        !from.is_empty() && (found.uri == from || found.uri == LIKED && from.ends_with(LIKED))
    }

    /// The rows of the chip that is on, the pinned ones first.
    fn side_rows(&self) -> Vec<Found> {
        let library = self.shelves();
        let on = self.screen.browse.shelf;
        let mut rows = match on {
            Shelf::Playlists => &library.playlists,
            Shelf::Albums => &library.albums,
            Shelf::Podcasts => &library.podcasts,
        }
        .clone();
        rows.sort_by_key(|row| !super::pins::is_pinned(&row.uri));
        if on == Shelf::Playlists {
            rows.retain(|row| row.uri != stations::DJ);
            rows.insert(0, liked());
            if settings::get().dj {
                rows.insert(1, dj());
            }
        }
        rows
    }

    /// The rows of each chip: two where it is a picture with round ends.
    fn chip_rows(&self) -> u16 {
        let round = self.marks_pictures() && super::surface::canvas(&settings::get()).is_some();
        1 + u16::from(round)
    }

    /// The rows that show in a sidebar `wide` columns wide, each with its line.
    fn side_shown(&self, wide: u16) -> (Places, Vec<(u16, Found)>) {
        let places = Places::new(wide, self.chip_rows());
        let rows = self.side_rows();
        let fit = places.fit(self.body().1);
        let top = self.screen.browse.top.min(rows.len().saturating_sub(fit));
        let shown = rows.into_iter().skip(top).take(fit).enumerate();
        let shown = shown.map(|(at, row)| (places.line(at), row)).collect();
        (places, shown)
    }

    /// The columns of the sidebar, if it shows.
    pub(super) fn side_width(&self) -> u16 {
        self.areas_for(self.size).side
    }

    /// The addresses of the covers that the sidebar shows.
    pub(super) fn side_thumbs(&self) -> Vec<String> {
        let wide = self.side_width();
        if wide == 0 {
            return Vec::new();
        }
        let (places, shown) = self.side_shown(wide);
        let images = shown.into_iter().map(|(_, row)| row.image);
        images.filter(|_| places.covers).collect()
    }

    /// The small cover of a row, or what stands for it.
    pub(super) fn draw_cover(&self, frame: &mut Frame, (x, y): (u16, u16), found: &Found) {
        if found.uri == LIKED {
            self.draw_heart(frame, (x, y, thumbs::COLUMNS, thumbs::ROWS));
        } else if self
            .thumbs()
            .draw(frame, x, y, &found.image, self.marks_pictures())
        {
        } else if found.uri == stations::DJ {
            // Until its cover is here.
            self.draw_dj(frame, (x, y));
        } else {
            for y in y..y + thumbs::ROWS {
                frame.print_styled(x, y, "░░░░", Style::plain().dim());
            }
        }
    }

    /// The DJ's ring on a square, which stands for its cover.
    fn draw_dj(&self, frame: &mut Frame, at: (u16, u16)) {
        if !self.marks_pictures() {
            let style = Style::plain().fg(deck::DJ_RING).bg(deck::DJ_DISC);
            frame.print_styled(at.0, at.1, " DJ ", style.clone());
            frame.print_styled(at.0, at.1 + 1, "    ", style);
            return;
        }
        let (canvas, ..) = deck::colors();
        let ground = settings::get().palette().background;
        let what = Button {
            icon: Icon::DjCover,
            ink: deck::DJ_RING.to_owned(),
            ground: ground.map_or(canvas, str::to_owned),
            disc: Some(DJ_TILE.to_owned()),
            dot: false,
        };
        deck::draw_button(frame, at, &what, deck::says(Icon::DjCover));
    }

    pub(super) fn draw_sidebar(&self, frame: &mut Frame) {
        let wide = frame.width;
        super::edges::draw(frame, wide);
        let (places, shown) = self.side_shown(wide);
        let dim = Style::plain().dim();
        let fold = Style::plain().fg(accent());
        if places.folded {
            frame.print_styled(3, 1, "›", fold);
        } else {
            frame.print_styled(3, 1, "Your Library", Style::plain().bold());
            frame.print_styled(wide.saturating_sub(2), 1, "‹", fold);
            let rows = self.chip_rows();
            for (x, y, label, shelf) in chips(wide, rows) {
                let on = self.screen.browse.shelf == shelf;
                let style = if on {
                    super::chrome::chip_fill()
                } else {
                    quiet_fill()
                };
                let round = (rows > 1)
                    .then(|| super::chrome::chip_ops((x, y, rows), label, &style))
                    .flatten();
                match round {
                    Some(ops) => frame.ops.extend(ops),
                    None => frame.print_styled(x, y, label, style),
                }
            }
        }
        if !self.shelves().read() {
            frame.print_styled(2, places.line(shown.len()), "Loading…", dim.clone());
        }
        let from = self.playing_from();
        // From the third column, as the chips are.
        let text = if places.covers { 8 } else { 3 };
        let open = self.open_list();
        for (y, row) in shown {
            let plays = Self::plays(&row, &from);
            let name = if plays {
                Style::plain().fg(accent()).bold()
            } else {
                Style::plain().bold()
            };
            // The row whose list shows stands out, as far as its words go.
            let lit = open.is_some() && source_of(&row) == open;
            let raised = settings::get().palette().button;
            let on = |style: Style| if lit { style.bg(raised) } else { style };
            let name = on(name);
            if places.covers {
                self.draw_cover(frame, (3, y), &row);
            }
            if places.folded {
                if plays {
                    frame.print_styled(1, y, "▸", name);
                }
                continue;
            }
            // Two columns at the right for the marks.
            let room = usize::from(wide.saturating_sub(text + 3));
            // Lit, the words fill their room, so that the row reads as one bar.
            let fill = if lit { room } else { 0 };
            let said = |words: &str| format!("{:fill$}", truncate(words, room));
            frame.print_styled(text, y, said(&row.name), name);
            let mark = wide.saturating_sub(2);
            if places.covers {
                frame.print_styled(text, y + 1, said(&about(&row)), on(dim.clone()));
            }
            if plays {
                let x = if places.covers { mark } else { mark - 2 };
                frame.print_styled(x, y, "♪", on(Style::plain().fg(accent())));
            }
            if row.uri != LIKED && super::pins::is_pinned(&row.uri) {
                let style = on(Style::plain().fg(accent()));
                frame.print_styled(mark, y + places.tall - 1, "*", style);
            }
        }
    }

    /// The list in the middle, if one shows.
    fn open_list(&self) -> Option<Source> {
        let listed = self.screen.view == View::List;
        self.screen.trail.last().filter(|_| listed).cloned()
    }

    /// Opens a list in the middle, from which `esc` comes back to here.
    pub(super) fn browse_to(&mut self, source: Source) {
        if self.screen.view == View::List && self.screen.trail.last() == Some(&source) {
            return;
        }
        self.remember();
        self.screen.trail.clear();
        self.open(source);
        self.screen.returns = Some(0);
    }

    fn scroll_side(&mut self, down: bool) {
        let places = Places::new(self.side_width(), self.chip_rows());
        let fit = places.fit(self.body().1);
        let last = self.side_rows().len().saturating_sub(fit);
        let top = self.screen.browse.top.min(last);
        self.screen.browse.top = if down {
            (top + 1).min(last)
        } else {
            top.saturating_sub(1)
        };
    }

    pub(super) fn sidebar_mouse(&mut self, event: &MouseEvent) {
        let acts = matches!(
            event.kind,
            MouseKind::Down | MouseKind::ScrollUp | MouseKind::ScrollDown
        );
        if !acts || !self.logged_in {
            return;
        }
        self.thrown_away = true;
        self.take_aim();
        self.keep_place();
        self.screen.aim = None;
        match event.kind {
            MouseKind::ScrollUp => return self.scroll_side(false),
            MouseKind::ScrollDown => return self.scroll_side(true),
            _ => {}
        }
        let wide = self.side_width();
        let (places, shown) = self.side_shown(wide);
        // The button that folds it, and unfolds it.
        let fold = if places.folded {
            event.x <= wide
        } else {
            event.x + 3 >= wide
        };
        if event.y == 1 && fold {
            // Folded for lack of room, it has no room to unfold in: the library opens instead.
            if places.folded && !settings::get().fold_side {
                return self.player_key("b");
            }
            if let Err(err) = settings::update(|set| set.fold_side = !set.fold_side) {
                self.report.problem = Some(err.to_string());
            }
            return;
        }
        let rows = self.chip_rows();
        let on_row: Vec<_> = chips(wide, rows)
            .filter(|chip| !places.folded && (chip.1..chip.1 + rows).contains(&event.y))
            .map(|(x, _, label, shelf)| (x, label, shelf))
            .collect();
        if let Some(shelf) = clicked(&on_row, event.x) {
            self.screen.browse.shelf = shelf;
            self.screen.browse.top = 0;
            return;
        }
        let at = |line: u16| (line..line + places.tall).contains(&event.y);
        let Some((line, row)) = shown.into_iter().find(|&(line, _)| at(line)) else {
            return;
        };
        if row.uri == stations::DJ {
            self.screen.help = false;
            self.screen.menu = None;
            return self.dj_button();
        }
        let right = event.button.as_deref() == Some("right");
        let marked = !places.folded
            && super::pins::is_pinned(&row.uri)
            && event.x + 3 >= wide
            && event.y == line + places.tall - 1;
        if (right || marked) && row.uri != LIKED {
            self.flip_pin(&row.uri);
            return;
        }
        self.screen.help = false;
        self.screen.menu = None;
        if let Some(source) = source_of(&row) {
            self.browse_to(source);
        }
    }
}
