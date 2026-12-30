//! What is playing, right of the view in a wide pane: its cover and names, the lyrics, its artist,
//! who it is by, and what comes next.

use super::{
    accent, cells,
    chrome::{accent_fill, quiet_fill},
    info::lines_by,
    Spotify, View,
};
use crate::{
    api::Found,
    cover::{self, Cover},
    hearts::Hearts,
    info, lyrics, sleep,
    store::{self, now_ms},
};
use rexkit_block::{
    widgets::{truncate, width},
    Frame, MouseEvent, MouseKind, Style,
};
use std::ops::Range;

/// The column that everything starts at, which leaves one empty beside the view.
const LEFT: u16 = 2;
/// The rows that are kept for what goes under the cover, as far as it can shrink.
const UNDER: u16 = 30;
const SMALLEST: u16 = 8;
const PHOTO: u16 = 10;
/// The lines of the lyrics and of the biography.
const WORDS: usize = 5;
const BIO: usize = 3;
const NEXT: usize = 3;
/// Time before asking about the same artist again.
const RETRY_MS: u64 = 60_000;

/// What a click on a part of the panel does.
#[derive(Debug, Clone)]
enum Hit {
    Song,
    Page(String),
    Album,
    Lyrics,
    Follow(String),
    Next(usize),
}

/// The panel as it is drawn: down from the top, noting what may be clicked.
struct Sheet<'a> {
    frame: &'a mut Frame,
    y: u16,
    hits: Vec<(u16, Range<u16>, Hit)>,
}

impl Sheet<'_> {
    fn room(&self) -> usize {
        usize::from(self.frame.width.saturating_sub(LEFT + 1))
    }

    /// Text at column `x` of this row, which stays the row.
    fn at(&mut self, x: u16, text: &str, style: Style, hit: Option<Hit>) {
        // The last row of a part is not its own.
        if self.y >= self.frame.height {
            return;
        }
        let room = usize::from(self.frame.width.saturating_sub(x));
        let text = truncate(text, room);
        if let Some(hit) = hit {
            self.hits.push((self.y, x..x + cells(&text), hit));
        }
        self.frame.print_styled(x, self.y, text, style);
    }

    fn row(&mut self, text: &str, style: Style, hit: Option<Hit>) {
        self.at(LEFT, text, style, hit);
        self.y += 1;
    }

    fn heading(&mut self, text: &str) {
        self.y += 1;
        self.row(text, Style::plain().fg(accent()).bold(), None);
    }
}

impl Spotify {
    fn panel(&self, frame: &mut Frame) -> Vec<(u16, Range<u16>, Hit)> {
        let Some(now) = &self.report.playback else {
            return Vec::new();
        };
        let dim = Style::plain().dim();
        let plain = Style::plain();
        let bold = Style::plain().bold();
        let mut sheet = Sheet {
            frame,
            y: 1,
            hits: Vec::new(),
        };
        // A large cover in the view has its file, which is drawn at one size only.
        let menu = self.screen.menu.is_some();
        let pictures = self.shows_pictures;

        let width = sheet.frame.width;
        let tall = sheet.frame.height.saturating_sub(UNDER).saturating_mul(2);
        let columns = width
            .saturating_sub(LEFT + 1)
            .min(cover::COLUMNS)
            .min(tall.max(SMALLEST * 2))
            & !1;
        let cover = Cover::load();
        if columns >= SMALLEST && columns / 2 < sheet.frame.height && cover.url == now.image {
            let x = LEFT + (width.saturating_sub(LEFT + 1) - columns) / 2;
            cover.draw_sized(sheet.frame, x, 1, columns, pictures && !menu);
            sheet.y += columns / 2 + 1;
        }
        sheet.row(&now.title, bold, Some(Hit::Song));
        let artist = Some(Hit::Page(now.artist_uri.clone()));
        sheet.row(&now.artist, dim.clone(), artist);
        if let Some(minutes) = sleep::minutes_left(now_ms()) {
            sheet.row(&format!("sleep {minutes}m"), dim.clone(), None);
        } else if let Some(end) = sleep::ending(now_ms()) {
            sheet.row(&format!("sleep: end of {end}"), dim.clone(), None);
        }

        if lyrics::enabled() {
            sheet.heading("Lyrics");
            let mut words = self.snippet(WORDS);
            if words.is_empty() {
                let looked = self.lyrics().uri == now.uri;
                let says = if looked {
                    "No lyrics found."
                } else {
                    "Looking…"
                };
                words.push((says.to_owned(), false));
            }
            for (words, current) in words {
                let marked = Style::plain().fg(accent()).bold();
                let style = if current { marked } else { dim.clone() };
                sheet.row(&words, style, Some(Hit::Lyrics));
            }
        }

        if !now.artist_uri.is_empty() {
            self.artist_card(&mut sheet, &now.artist_uri, &now.artist_name);
        }

        sheet.heading("Credits");
        let first = [(now.artist_name.clone(), now.artist_uri.clone())];
        let artists = if now.artists.is_empty() {
            &first[..]
        } else {
            &now.artists
        };
        for (name, uri) in artists.iter().filter(|one| !one.0.is_empty()) {
            sheet.row(name, plain.clone(), Some(Hit::Page(uri.clone())));
        }
        if !now.album.is_empty() {
            let album = (!now.album_uri.is_empty()).then_some(Hit::Album);
            sheet.row(&now.album, dim, album);
        }

        // The Now page has the queue beside this.
        let listed = self.screen.view == View::Player && !menu && !self.screen.help;
        let coming = if listed {
            Vec::new()
        } else {
            self.coming(NEXT)
        };
        if !coming.is_empty() {
            sheet.heading("Next in queue");
            for (nth, next) in coming.iter().enumerate() {
                let says = format!("{} · {}", next.name, next.by);
                sheet.row(&says, plain.clone(), Some(Hit::Next(nth)));
            }
        }
        sheet.hits
    }

    /// The photo of the artist, their name, the button to follow them, and the biography.
    fn artist_card(&self, sheet: &mut Sheet<'_>, uri: &str, name: &str) {
        let page = info::load(uri).unwrap_or_default();
        let link = Some(Hit::Page(uri.to_owned()));
        sheet.heading("About the artist");
        let photo = Cover::load_as(true);
        let top = sheet.y;
        let rows = PHOTO / 2;
        let shown = !page.image.is_empty() && photo.url == page.image;
        let mut x = LEFT;
        if shown && top + rows < sheet.frame.height {
            // The page of an artist has the photo large, in the same file.
            let pictures = self.shows_pictures && self.screen.view != View::Info;
            photo.draw_sized(sheet.frame, LEFT, top, PHOTO, pictures);
            x += PHOTO + 1;
        }
        sheet.at(x, name, Style::plain().bold(), link.clone());
        sheet.y += 1;
        let followers = page.facts.iter().find(|fact| fact.label == "Followers");
        if let Some(followers) = followers {
            let says = format!("{} followers", followers.value);
            sheet.at(x, &says, Style::plain().dim(), None);
            sheet.y += 1;
        }
        let (label, style) = if self.hearts().liked(uri) {
            (" following ", accent_fill())
        } else {
            (" follow ", quiet_fill())
        };
        sheet.at(x, label, style, Some(Hit::Follow(uri.to_owned())));
        sheet.y += 1;
        if x > LEFT {
            sheet.y = sheet.y.max(top + rows);
        }
        if info::may_ask().1 && !page.bio.is_empty() {
            let lines = lines_by(&page.bio, sheet.room(), 1, width);
            for words in lines.into_iter().take(BIO) {
                sheet.row(&words, Style::plain(), link.clone());
            }
        }
    }

    pub(super) fn draw_panel(&self, frame: &mut Frame) {
        super::edges::draw(frame, 1);
        let hits = self.panel(frame);
        // The cover, the title and the artist.
        let song = hits.iter().find(|hit| matches!(hit.2, Hit::Song));
        if let Some(&(y, ..)) = song {
            super::tint::wash(frame, frame.width, y + 1);
        }
    }

    pub(super) fn panel_mouse(&mut self, event: &MouseEvent) {
        if event.kind != MouseKind::Down {
            return;
        }
        let mut frame = Frame::new(self.panel_width(), self.footer_top());
        let hit = self
            .panel(&mut frame)
            .into_iter()
            .find(|(y, x, _)| *y == event.y && x.contains(&event.x));
        if event.button.as_deref() == Some("right") {
            return self.panel_menu(hit.map(|hit| hit.2));
        }
        match hit.map(|hit| hit.2) {
            Some(Hit::Song) => self.song_page(),
            Some(Hit::Page(uri)) => self.open_info(&uri),
            Some(Hit::Album) => self.open_album(),
            Some(Hit::Lyrics) => self.toggle_overlay(),
            Some(Hit::Follow(uri)) => self.like(&uri),
            Some(Hit::Next(nth)) => self.play_coming(nth),
            None => {}
        }
    }

    /// The menu of the artist, album or coming song under the right button, and else of the song
    /// that plays.
    fn panel_menu(&mut self, hit: Option<Hit>) {
        if self.screen.menu.is_some() || self.screen.help {
            return;
        }
        let playing = self.report.playback.clone().unwrap_or_default();
        let row = |kind: &str, name: String, uri: String| Found {
            kind: kind.to_owned(),
            name,
            uri,
            ..Found::default()
        };
        let item = match hit {
            Some(Hit::Next(nth)) => self.coming(NEXT).into_iter().nth(nth),
            Some(Hit::Page(uri) | Hit::Follow(uri)) => {
                let mut artists = playing.artists.into_iter();
                let name = artists.find(|one| one.1 == uri).map(|one| one.0);
                let name = name.unwrap_or(playing.artist_name);
                Some(row("artist", name, uri))
            }
            Some(Hit::Album) => Some(row("album", playing.album, playing.album_uri)),
            _ => None,
        };
        match item {
            Some(item) => self.menu_of(item, String::new()),
            None => self.playing_menu(false),
        }
    }

    /// Asks for what the artist card shows and isn't kept.
    pub(super) fn want_panel(&mut self) {
        let playing = self.report.playback.as_ref();
        let Some(uri) = playing.map(|now| now.artist_uri.clone()) else {
            return;
        };
        if uri.is_empty() {
            return;
        }
        if !self
            .hearts()
            .unknown(std::iter::once(uri.as_str()))
            .is_empty()
        {
            self.hearts.set(Hearts::ask(&[&uri]));
            self.start(&["hearts", &uri]);
        }
        // The page that shows asks for itself, and draws the photo.
        if self.screen.view == View::Info {
            return;
        }
        let kept = info::load(&uri).is_some_and(|page| {
            let photo = page.image.is_empty() || Cover::load_as(true).url == page.image;
            page.whole && photo && (page.asked.1 || !info::may_ask().1)
        });
        if kept {
            return;
        }
        let stamp = store::path("panel-asked.json");
        let now = now_ms();
        let asked: Option<(String, u64)> = store::read(&stamp);
        if asked.is_some_and(|(last, at)| last == uri && now < at + RETRY_MS) {
            return;
        }
        if store::write(&stamp, &(uri.clone(), now)).is_ok() {
            self.start(&["info", &uri, "card"]);
        }
    }
}
