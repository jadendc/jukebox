//! What is playing, right of the view in a wide pane: its cover and names, the lyrics, its artist,
//! who it is by, and what comes next.

use super::{
    accent, cells,
    chrome::{accent_fill, quiet_fill},
    info::lines_by,
    Spotify, View,
};
use crate::{
    api::{Found, Source},
    cover::{self, Cover},
    hearts::Hearts,
    info, lyrics, sleep,
    store::{self, now_ms},
};
use rexkit_block::{
    widgets::{truncate, width},
    DrawOp, Frame, MouseEvent, MouseKind, Span, Style,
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
/// The rows the lyrics take, wrapped. Always as many, so that what is under them stays put.
const WORD_ROWS: usize = 8;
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
    /// What the music plays from.
    From(Source),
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
        // One column is left free at the right of a card, inside and out.
        usize::from(self.frame.width.saturating_sub(LEFT + 2))
    }

    /// Text at column `x` of this row, which stays the row.
    fn at(&mut self, x: u16, text: &str, style: Style, hit: Option<Hit>) {
        // The last row of a part is not its own.
        if self.y >= self.frame.height {
            return;
        }
        let room = usize::from(self.frame.width.saturating_sub(x + 2));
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
        let words = Style::plain().bold();
        let style = if paneled() { words } else { words.fg(accent()) };
        self.row(text, style, None);
    }

    /// Puts what is from row `top` on a card of `color`, with `words` for text of no color.
    fn card(&mut self, top: u16, color: &str, words: Option<&str>) {
        let rows = top..self.y.min(self.frame.height);
        for op in &mut self.frame.ops {
            if !rows.contains(&op.y) {
                continue;
            }
            for span in &mut op.spans {
                // What the Lua reads is left as it is.
                if span.text.starts_with('\u{1}') {
                    continue;
                }
                let style = span.style.get_or_insert_with(Style::plain);
                if style.bg.is_none() {
                    style.bg = Some(color.to_owned());
                    if let (None, Some(words)) = (&style.fg, words) {
                        style.fg = Some(words.to_owned());
                        style.dim = false;
                    }
                }
            }
        }
        let blank = " ".repeat(usize::from(self.frame.width.saturating_sub(2)));
        let behind = rows.map(|y| DrawOp {
            x: 1,
            y,
            spans: vec![Span::styled(blank.clone(), Style::plain().bg(color))],
        });
        // First, so that the words go over it.
        self.frame.ops.splice(0..0, behind);
    }
}

/// Whether the layout is the one with panels.
fn paneled() -> bool {
    super::surface::canvas(&crate::settings::get()).is_some()
}

/// The color of a card that has none of the cover's. `None` without panels.
fn raised() -> Option<String> {
    let palette = crate::settings::get().palette();
    let under = palette.background.filter(|_| paneled())?;
    Some(super::tint::halfway(under, palette.button))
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
        // What the music plays from heads the panel, as in the app, with the album under it.
        if paneled() {
            let from = self
                .came_from()
                // An album that plays is named once, by the line for the album.
                .filter(|(_, source)| !matches!(source, Source::Album { uri, .. } if *uri == now.album_uri));
            let named = from.is_some();
            if let Some((name, source)) = from {
                sheet.row(&name, bold.clone(), Some(Hit::From(source)));
            }
            if !now.album.is_empty() {
                let album = (!now.album_uri.is_empty()).then_some(Hit::Album);
                let style = if named { dim.clone() } else { bold.clone() };
                sheet.row(&now.album, style, album);
            }
            if sheet.y > 1 {
                sheet.y += 1;
            }
        }
        let top = sheet.y;
        if columns >= SMALLEST && top + columns / 2 <= sheet.frame.height && cover.url == now.image
        {
            let x = LEFT + (width.saturating_sub(LEFT + 1) - columns) / 2;
            cover.draw_sized(sheet.frame, x, top, columns, pictures && !menu);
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

        let bold_name = Style::plain().bold();
        let raised = raised();
        if lyrics::enabled() {
            sheet.heading("Lyrics");
            let top = sheet.y - 1;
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
            let marked = if paneled() {
                Style::plain().fg("#ffffff").bold()
            } else {
                Style::plain().fg(accent()).bold()
            };
            // Without cards there is no room to spare for a line's second row.
            // Cards are dark enough for white words: the sung line is the bold one.
            let other = if paneled() {
                Style::plain().fg("#d0d0d0")
            } else {
                dim.clone()
            };
            let mut rows = Vec::new();
            for (words, current) in words {
                let style = if current { &marked } else { &other };
                if paneled() {
                    let lines = lines_by(&words, sheet.room(), 1, rexkit_block::widgets::width);
                    rows.extend(lines.into_iter().map(|line| (line, style.clone())));
                } else {
                    rows.push((words, style.clone()));
                }
            }
            if paneled() {
                rows.resize(WORD_ROWS, (String::new(), other));
            }
            for (words, style) in rows {
                sheet.row(&words, style, Some(Hit::Lyrics));
            }
            if let Some(raised) = &raised {
                let color = super::tint::card(&cover.rgb());
                let words = color.is_some().then_some("#f0f0f0");
                sheet.card(top, color.as_deref().unwrap_or(raised), words);
            }
        }

        if !now.artist_uri.is_empty() {
            let top = sheet.y + 1;
            self.artist_card(&mut sheet, &now.artist_uri, &now.artist_name);
            if let Some(color) = &raised {
                sheet.card(top, color, None);
            }
        }

        sheet.heading("Credits");
        let top = sheet.y - 1;
        let first = [(now.artist_name.clone(), now.artist_uri.clone())];
        let artists = if now.artists.is_empty() {
            &first[..]
        } else {
            &now.artists
        };
        for (name, uri) in artists.iter().filter(|one| !one.0.is_empty()) {
            sheet.row(name, bold_name.clone(), Some(Hit::Page(uri.clone())));
        }
        if !now.album.is_empty() {
            let album = (!now.album_uri.is_empty()).then_some(Hit::Album);
            sheet.row(&now.album, dim, album);
        }
        if let Some(color) = &raised {
            sheet.card(top, color, None);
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
            let top = sheet.y - 1;
            for (nth, next) in coming.iter().enumerate() {
                let says = format!("{} · {}", next.name, next.by);
                sheet.row(&says, plain.clone(), Some(Hit::Next(nth)));
            }
            if let Some(color) = &raised {
                sheet.card(top, color, None);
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
                let style = if paneled() {
                    Style::plain().dim()
                } else {
                    Style::plain()
                };
                sheet.row(&words, style, link.clone());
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
        let mut frame = Frame::new(self.panel_width(), self.body().1);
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
            Some(Hit::From(source)) => self.open(source),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        api::Playback,
        settings::{self, Layout},
        state::Report,
        testing,
        theme::Theme,
    };
    use rexkit_block::RexBlock;

    fn pane(context: &str) -> Spotify {
        let mut pane = testing::pane();
        assert!(settings::update(|set| {
            set.layout = Layout::Spotify;
            set.set_theme(Theme::Spotify);
        })
        .is_ok());
        pane.report = Report {
            playback: Some(Playback {
                title: "Song".to_owned(),
                artist: "Band".to_owned(),
                album: "Record".to_owned(),
                album_uri: "spotify:album:r".to_owned(),
                context: context.to_owned(),
                ..Playback::default()
            }),
            ..Report::default()
        };
        pane.on_resize(160, 40);
        pane
    }

    fn lines(pane: &Spotify) -> Vec<(u16, String)> {
        let mut frame = Frame::new(40, 30);
        pane.panel(&mut frame);
        let text = |op: &DrawOp| (op.y, testing::text_of(op));
        frame.ops.iter().map(text).collect()
    }

    #[test]
    fn it_is_headed_by_what_plays_and_the_album() {
        let liked = pane("spotify:user:me:collection");
        let shown = lines(&liked);
        assert!(shown.contains(&(1, "Liked Songs".to_owned())), "{shown:?}");
        assert!(shown.contains(&(2, "Record".to_owned())), "{shown:?}");
        // Playing from the album itself, it is named once.
        let album = lines(&pane("spotify:album:r"));
        assert!(album.contains(&(1, "Record".to_owned())), "{album:?}");
        assert!(!album.contains(&(2, "Record".to_owned())), "{album:?}");
    }

    #[test]
    fn a_click_on_what_plays_opens_it() {
        let mut pane = pane("spotify:user:me:collection");
        let mut frame = Frame::new(pane.panel_width(), pane.body().1);
        let hits = pane.panel(&mut frame);
        assert!(matches!(&hits[0].2, Hit::From(Source::Liked)));
        pane.panel_mouse(&testing::mouse(MouseKind::Down, LEFT, 1));
        assert_eq!(pane.screen.trail.last(), Some(&Source::Liked));
    }
}
