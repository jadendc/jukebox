//! What is playing, right of the view in a wide pane: its cover and names, the lyrics, its artist,
//! who it is by, and what comes next.

use super::{
    accent, cells,
    chrome::{accent_fill, quiet_fill},
    deck,
    info::lines_by,
    layout::RAIL,
    Spotify, View,
};
use crate::art::{Button, Icon};
use crate::{
    api::{Found, Source},
    cover::Cover,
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
/// The column of the names that head the panel, after its button.
const HEAD: u16 = LEFT + 2;
/// The rows that are kept in view under the cover, as far as it can shrink.
const UNDER: u16 = 6;
const SMALLEST: u16 = 8;
const PHOTO: u16 = 10;
/// The rows that all of the panel is laid out on, to be scrolled through.
const TALL: u16 = 200;
/// The rows that a turn of the wheel moves it.
pub(super) const STEP: u16 = 4;
/// How long after a turn of the wheel a frame also holds the panel scrolled to the steps around,
/// and how many of them each way.
const KEEP_MS: u64 = 1000;
/// The lines of the lyrics and of the biography.
const WORDS: usize = 7;
/// The rows the lyrics take, wrapped. Always as many, so that what is under them stays put.
const WORD_ROWS: usize = 19;
const BIO: usize = 10;
const NEXT: usize = 10;
/// Time before asking about the same artist again.
const RETRY_MS: u64 = 60_000;

/// What a click on a part of the panel does.
#[derive(Debug, Clone)]
enum Hit {
    Song,
    /// The button that collapses the panel.
    Collapse,
    Page(String),
    Album,
    /// What the music plays from.
    From(Source),
    Lyrics,
    /// A line of the lyrics, with when it is sung.
    Line(u64),
    /// The lyrics, with the window to themselves.
    FullLyrics,
    Follow(String),
    Next(usize),
}

/// What may be clicked: each row, its columns and what a click on them does.
type Hits = Vec<(u16, Range<u16>, Hit)>;

/// The panel as it is drawn: down from the top, noting what may be clicked.
struct Sheet<'a> {
    frame: &'a mut Frame,
    y: u16,
    /// The first row that scrolls: those above it stay.
    head: u16,
    /// Columns that rows stand in from each side of their card.
    inset: u16,
    hits: Hits,
}

impl Sheet<'_> {
    fn room(&self) -> usize {
        // One column is left free at the right of a card, inside and out.
        usize::from(self.frame.width.saturating_sub(LEFT + 2 + 2 * self.inset))
    }

    /// Text at column `x` of this row, which stays the row.
    fn at(&mut self, x: u16, text: &str, style: Style, hit: Option<Hit>) {
        // The last row of a part is not its own.
        if self.y >= self.frame.height {
            return;
        }
        let room = usize::from(self.frame.width.saturating_sub(x + 2 + self.inset));
        let text = truncate(text, room);
        if let Some(hit) = hit {
            self.hits.push((self.y, x..x + cells(&text), hit));
        }
        self.frame.print_styled(x, self.y, text, style);
    }

    fn row(&mut self, text: &str, style: Style, hit: Option<Hit>) {
        self.at(LEFT + self.inset, text, style, hit);
        self.y += 1;
    }

    fn heading(&mut self, text: &str) {
        self.y += 1;
        let words = Style::plain().bold();
        let style = if paneled() { words } else { words.fg(accent()) };
        self.row(text, style, None);
    }

    /// The buttons at the right of the heading of the lyrics, on row `y` of a card of `ground`.
    fn corner(&mut self, y: u16, ground: &str) {
        // Over the heading and the empty row under it.
        if y + deck::BUTTON.1 > self.frame.height {
            return;
        }
        let right = self.frame.width.saturating_sub(self.inset + 1);
        let buttons = [
            (Icon::CardFull, Hit::FullLyrics),
            (Icon::CardExpand, Hit::Lyrics),
        ];
        for (nth, (icon, hit)) in (0..).zip(buttons.into_iter().rev()) {
            let Some(x) = right.checked_sub((nth + 1) * deck::BUTTON.0) else {
                return;
            };
            let what = Button {
                icon,
                ink: "#ffffff".to_owned(),
                ground: ground.to_owned(),
                disc: None,
                dot: false,
            };
            deck::draw_button(self.frame, (x, y), &what, deck::says(icon));
            for row in y..y + deck::BUTTON.1 {
                // Before the row's own, so that a click finds the button first.
                self.hits
                    .insert(0, (row, x..x + deck::BUTTON.0, hit.clone()));
            }
        }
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

/// The panel as laid out from its top, however far down that reaches.
struct Laid {
    frame: Frame,
    hits: Hits,
    head: u16,
    /// The first row with nothing on it or under it.
    end: u16,
}

/// The rows that the picture marked by `op` takes. `None` if it marks none.
fn picture_rows(op: &DrawOp) -> Option<u16> {
    let marker = op.spans.first()?.text.strip_prefix('\u{1}')?;
    let mut words = marker.split(' ');
    let kind = words.next()?;
    let rows = words.next()?.parse().ok()?;
    matches!(kind, "cover" | "art" | "thumb").then_some(rows)
}

/// Has the marker `op` of a picture `rows` high show only `shown` of them, from `skip` down, as the
/// app cuts off what is scrolled out of view. `false` where that can't be, which leaves its
/// characters.
fn cut(op: &mut DrawOp, (skip, shown, rows): (u16, u16, u16)) -> bool {
    let Some(span) = op.spans.first_mut() else {
        return false;
    };
    let mut words: Vec<String> = span.text.splitn(6, ' ').map(str::to_owned).collect();
    // Only a cover's marker is read for the rows to leave out.
    if words.len() < 6 || words[0] != crate::cover::MARKER {
        return false;
    }
    // The picture stays whole: the Lua prints only these rows of it, so nothing is made again.
    words[1] = shown.to_string();
    words[3] = format!("{rows}:{skip}");
    span.text = words.join(" ");
    true
}

impl Laid {
    /// The most that it can be scrolled in `height` rows.
    const fn most(&self, height: u16) -> u16 {
        self.end.saturating_sub(height)
    }

    /// Moves what is under the head up by `by` rows, and drops what leaves the `height` rows.
    fn scroll(mut self, by: u16, height: u16) -> Self {
        let head = self.head;
        let moved = |y: u16| {
            if y < head {
                return Some(y);
            }
            y.checked_sub(by).filter(|&y| y >= head)
        };
        self.frame.ops.retain_mut(|op| {
            let Some(rows) = picture_rows(op).filter(|_| op.y >= head) else {
                let y = moved(op.y).filter(|&y| y < height);
                op.y = y.unwrap_or(op.y);
                return y.is_some();
            };
            // The part of the picture that is between the head and the last row.
            let top = i32::from(op.y) - i32::from(by);
            let from = top.max(i32::from(head));
            let to = (top + i32::from(rows)).min(i32::from(height));
            let (Ok(y), Ok(shown)) = (u16::try_from(from), u16::try_from(to - from)) else {
                return false;
            };
            let skip = u16::try_from(from - top).unwrap_or(0);
            op.y = y;
            shown == rows || shown > 0 && cut(op, (skip, shown, rows))
        });
        self.hits.retain_mut(|hit| {
            let shown = moved(hit.0).filter(|&y| y < height);
            hit.0 = shown.unwrap_or(hit.0);
            shown.is_some()
        });
        self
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
    /// The panel for a part `width` columns wide and `height` rows high, not yet scrolled.
    fn laid(&self, width: u16, height: u16) -> Laid {
        let mut frame = Frame::new(width, TALL);
        let (hits, head, end) = self.panel(&mut frame, height);
        Laid {
            frame,
            hits,
            head,
            end,
        }
    }

    /// Draws all of the panel. Returns what may be clicked, the first row that scrolls and the
    /// first that is free.
    fn panel(&self, frame: &mut Frame, view: u16) -> (Hits, u16, u16) {
        let Some(now) = &self.report.playback else {
            return (Vec::new(), 1, 1);
        };
        let dim = Style::plain().dim();
        let plain = Style::plain();
        let bold = Style::plain().bold();
        let mut sheet = Sheet {
            frame,
            // The first row is left empty, as the app has room above its cover.
            y: if paneled() { 2 } else { 1 },
            head: 1,
            inset: 0,
            hits: Vec::new(),
        };
        // A large cover in the view has its file, which is drawn at one size only. The box of a
        // right click has no cover of its own.
        let menu = self.screen.menu.is_some() && !self.popup();
        let pictures = self.shows_pictures;

        let width = sheet.frame.width;
        // As wide as the panel, as far as it and a little under it stay in view.
        let tall = view.saturating_sub(UNDER).saturating_mul(2);
        let columns = width.saturating_sub(LEFT + 1).min(tall.max(SMALLEST * 2)) & !1;
        let cover = Cover::load();
        // What the music plays from heads the panel, as in the app, with the album under it.
        if paneled() {
            let from = self
                .came_from()
                // An album that plays is named once, by the line for the album.
                .filter(|(_, source)| !matches!(source, Source::Album { uri, .. } if *uri == now.album_uri));
            let named = from.is_some();
            sheet.at(LEFT, "›", bold.clone(), Some(Hit::Collapse));
            if let Some((name, source)) = from {
                sheet.at(HEAD, &name, bold.clone(), Some(Hit::From(source)));
                sheet.y += 1;
            }
            if !now.album.is_empty() {
                let album = (!now.album_uri.is_empty()).then_some(Hit::Album);
                let style = if named { dim.clone() } else { bold.clone() };
                sheet.at(HEAD, &now.album, style, album);
                sheet.y += 1;
            }
            // The button's row, where nothing names what plays, and the one under the names.
            sheet.y = sheet.y.max(3) + 1;
            sheet.head = sheet.y;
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
            sheet.inset = if paneled() { 2 } else { 0 };
            sheet.heading("Lyrics");
            let top = sheet.y - 1;
            let mut words = self.snippet(WORDS);
            let sings = !words.is_empty();
            if !sings {
                let looked = self.lyrics().uri == now.uri;
                let says = if looked {
                    "No lyrics found."
                } else {
                    "Looking…"
                };
                words.push((says.to_owned(), false));
            }
            let tones = super::tint::tones(&cover.rgb());
            let color = tones.as_ref().map(|tones| tones.card.clone());
            // The sung line is white, and the others are lighter shades of the card.
            let shade = |ink: &str| Style::plain().fg(ink).bold();
            let (marked, over, coming) = match (&tones, &raised) {
                (Some(tones), Some(_)) => {
                    (shade("#ffffff"), shade(&tones.over), shade(&tones.coming))
                }
                (None, Some(_)) => (shade("#ffffff"), shade("#6e6e6e"), shade("#c4c4c4")),
                _ => (Style::plain().fg(accent()).bold(), dim.clone(), dim.clone()),
            };
            let sung = words.iter().position(|line| line.1);
            let mut rows = Vec::new();
            let lyrics = self.lyrics();
            if lyrics.uri == now.uri && lyrics.untimed() {
                let says = lyrics::UNTIMED;
                if paneled() {
                    let lines = lines_by(says, sheet.room(), 1, rexkit_block::widgets::width);
                    let lines = lines.into_iter();
                    rows.extend(lines.map(|line| (line, dim.clone(), Some(Hit::Lyrics))));
                } else {
                    rows.push((says.to_owned(), dim.clone(), Some(Hit::Lyrics)));
                }
            }
            // Where lines have times, a click on one goes there, and beside them on nothing.
            let timed = lyrics.uri == now.uri && lyrics.lines.iter().any(|(at, _)| at.is_some());
            // The snippet starts a line before the one that is sung.
            let from = sung.map_or(0, |_| {
                let current = lyrics.current(self.lyrics_ms()).unwrap_or(0);
                current.saturating_sub(1)
            });
            let beside = (!timed).then_some(Hit::Lyrics);
            for (at, (words, current)) in words.into_iter().enumerate() {
                let time = lyrics.lines.get(from + at).and_then(|line| line.0);
                let hit = if timed {
                    time.map(Hit::Line)
                } else {
                    Some(Hit::Lyrics)
                };
                let style = if current {
                    &marked
                } else if sung.is_some_and(|sung| at < sung) {
                    &over
                } else {
                    &coming
                };
                if paneled() {
                    // Room between lines, and under the heading.
                    rows.push((String::new(), style.clone(), beside.clone()));
                    let lines = lines_by(&words, sheet.room(), 1, rexkit_block::widgets::width);
                    let lines = lines.into_iter();
                    rows.extend(lines.map(|line| (line, style.clone(), hit.clone())));
                } else {
                    rows.push((words, style.clone(), hit));
                }
            }
            // A card that only says there are none stays small.
            if paneled() && sings {
                rows.resize(WORD_ROWS, (String::new(), coming, beside));
            }
            for (words, style, hit) in rows {
                sheet.row(&words, style, hit);
            }
            if let Some(raised) = &raised {
                let words = color.is_some().then_some("#f0f0f0");
                let ground = color.as_deref().unwrap_or(raised);
                sheet.card(top, ground, words);
                sheet.corner(top, ground);
            }
            sheet.inset = 0;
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
        (sheet.hits, sheet.head, sheet.y)
    }

    /// The photo of the artist, their name, the button to follow them, and the biography.
    fn artist_card(&self, sheet: &mut Sheet<'_>, uri: &str, name: &str) {
        let page = info::load(uri).unwrap_or_default();
        let link = Some(Hit::Page(uri.to_owned()));
        let photo = Cover::load_as(true);
        // With cards, as wide as the cover, with the name under it, as in the app.
        let wide = if paneled() {
            sheet.frame.width.saturating_sub(LEFT + 1) & !1
        } else {
            PHOTO
        };
        let rows = wide / 2;
        let shown = !page.image.is_empty() && photo.url == page.image;
        let mut x = LEFT;
        // The heading lies on the photo where that can be, as in the app, and over it otherwise.
        let titled = paneled()
            && shown
            && sheet.y + 1 + rows < sheet.frame.height
            && photo.draw_titled(
                sheet.frame,
                (LEFT, sheet.y + 1, wide),
                "About the artist",
                self.shows_pictures,
            );
        if titled {
            sheet.y += 1;
        } else {
            sheet.heading("About the artist");
        }
        let top = sheet.y;
        if shown && top + rows < sheet.frame.height {
            if !titled {
                photo.draw_sized(sheet.frame, LEFT, top, wide, self.shows_pictures);
            }
            if paneled() {
                sheet.y = top + rows;
            } else {
                x += PHOTO + 1;
            }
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

    /// The rows that the panel is scrolled down by, and the most that it can be, while the wheel
    /// is turning it. `None` otherwise.
    pub(super) fn wheeled_panel(&self) -> Option<(u16, u16)> {
        let since = crate::store::now_ms().saturating_sub(self.screen.wheeled_ms);
        let width = self.panel_width();
        if since >= KEEP_MS || width <= RAIL || self.screen.drawer.is_some() {
            return None;
        }
        let height = self.body().1;
        let most = self.laid(width, height).most(height);
        (most > 0).then(|| (self.screen.panel_top.min(most), most))
    }

    pub(super) fn draw_panel(&self, frame: &mut Frame) {
        if let Some(drawer) = self.screen.drawer {
            return self.draw_drawer(drawer, frame);
        }
        if frame.width == RAIL {
            frame.print_styled(2, 2, "‹", Style::plain().bold());
            return;
        }
        super::edges::draw(frame, 1);
        let height = frame.height;
        let laid = self.laid(frame.width, height);
        let (most, head) = (laid.most(height), laid.head);
        let by = super::wake::panel_at()
            .unwrap_or(self.screen.panel_top)
            .min(most);
        let laid = laid.scroll(by, height);
        frame.ops.extend(laid.frame.ops);
        // The cover, the title and the artist.
        let song = laid.hits.iter().find(|hit| matches!(hit.2, Hit::Song));
        if let Some(&(y, ..)) = song {
            super::tint::wash(frame, frame.width, y + 1);
        }
        if most > 0 {
            let rows = height.saturating_sub(head);
            let (by, page) = (usize::from(by), usize::from(rows));
            let total = page + usize::from(most);
            super::scrollbar::draw(frame, (head, rows), by, page, total);
        }
    }

    pub(super) fn panel_mouse(&mut self, event: &MouseEvent) {
        let down = match event.kind {
            MouseKind::Down => None,
            MouseKind::ScrollUp => Some(false),
            MouseKind::ScrollDown => Some(true),
            _ => return,
        };
        // Anywhere on the strip opens the panel again.
        if self.panel_width() == 0 {
            // Folded because nothing plays, there is nothing to open.
            if down.is_none() && self.report.playback.is_some() {
                self.hide_key("N");
            }
            return;
        }
        if let Some(drawer) = self.screen.drawer {
            return self.drawer_mouse(drawer, event);
        }
        let height = self.body().1;
        let laid = self.laid(self.panel_width(), height);
        let by = self.screen.panel_top.min(laid.most(height));
        if let Some(down) = down {
            // Always to a whole step, which the Lua counts on.
            let to = if down {
                by / STEP + 1
            } else {
                by.div_ceil(STEP).saturating_sub(1)
            };
            self.screen.panel_top = (to * STEP).min(laid.most(height));
            self.screen.wheeled_ms = crate::store::now_ms();
            return;
        }
        let hit = laid
            .scroll(by, height)
            .hits
            .into_iter()
            .find(|(y, x, _)| *y == event.y && x.contains(&event.x));
        if event.button.as_deref() == Some("right") {
            return self.panel_menu(hit.map(|hit| hit.2));
        }
        match hit.map(|hit| hit.2) {
            Some(Hit::Collapse) => self.hide_key("N"),
            Some(Hit::Song) => self.song_page(),
            Some(Hit::Page(uri)) => self.open_info(&uri),
            Some(Hit::Album) => self.open_album(),
            Some(Hit::From(source)) => self.open(source),
            Some(Hit::Lyrics) => self.toggle_overlay(),
            Some(Hit::Line(at)) => self.seek(at),
            Some(Hit::FullLyrics) => {
                self.toggle_overlay();
                self.zoom(true);
            }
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
        // The drawer covers what is playing, so nothing is asked about that.
        if self.screen.drawer.is_some() {
            return self.want_drawer();
        }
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
        let frame = pane.laid(40, 30).frame;
        let text = |op: &DrawOp| (op.y, testing::text_of(op));
        frame.ops.iter().map(text).collect()
    }

    #[test]
    fn it_is_headed_by_what_plays_and_the_album() {
        let liked = pane("spotify:user:me:collection");
        let shown = lines(&liked);
        assert!(shown.contains(&(2, "Liked Songs".to_owned())), "{shown:?}");
        assert!(shown.contains(&(3, "Record".to_owned())), "{shown:?}");
        // Playing from the album itself, it is named once.
        let album = lines(&pane("spotify:album:r"));
        assert!(album.contains(&(2, "Record".to_owned())), "{album:?}");
        assert!(!album.contains(&(3, "Record".to_owned())), "{album:?}");
    }

    #[test]
    fn the_lyrics_stand_in_from_the_edges_of_their_card() {
        let pane = pane("spotify:user:me:collection");
        assert!(crate::lyrics::set_enabled(true).is_ok());
        let frame = pane.laid(40, 60).frame;
        let column = |text: &str| {
            let found = frame.ops.iter().find(|op| testing::text_of(op) == text);
            found.map(|op| op.x)
        };
        assert_eq!(column("Lyrics"), Some(LEFT + 2));
        assert_eq!(column("No lyrics found."), Some(LEFT + 2));
    }

    #[test]
    fn the_buttons_of_the_lyrics_open_them() {
        assert!(crate::lyrics::set_enabled(true).is_ok());
        for (hit, zooms) in [(0, 1), (1, 0)] {
            let mut pane = pane("spotify:user:me:collection");
            let laid = pane.laid(pane.panel_width(), pane.body().1);
            // Full screen is the left one of the two.
            let found = laid
                .hits
                .iter()
                .filter(|one| matches!(one.2, Hit::FullLyrics | Hit::Lyrics) && one.1.len() == 4);
            let mut spots: Vec<_> = found.map(|one| (one.1.start, one.0)).collect();
            spots.sort_unstable();
            spots.dedup_by_key(|spot| spot.0);
            let (x, y) = spots[hit];
            pane.panel_mouse(&testing::mouse(MouseKind::Down, x, y));
            assert!(pane.screen.lyrics_open);
            let calls = pane.take_calls();
            let asked = calls
                .iter()
                .filter(|call| call.method == "session.zoom_block");
            assert_eq!(asked.count(), zooms);
        }
    }

    #[test]
    fn a_click_on_a_line_of_the_lyrics_goes_there() {
        assert!(crate::lyrics::set_enabled(true).is_ok());
        let mut pane = pane("spotify:user:me:collection");
        if let Some(now) = &mut pane.report.playback {
            now.uri = "spotify:track:s".to_owned();
            now.duration_ms = 100_000;
        }
        pane.report.fetched_at_ms = u64::MAX;
        pane.report.save();
        let lines = [(0, "First line"), (42_000, "Second line")];
        let lyrics = crate::lyrics::Lyrics {
            uri: "spotify:track:s".to_owned(),
            lines: lines.map(|(at, says)| (Some(at), says.to_owned())).to_vec(),
            problem: None,
        };
        assert!(store::save("lyrics.json", &lyrics).is_ok());
        let laid = pane.laid(pane.panel_width(), pane.body().1);
        let found = laid
            .hits
            .iter()
            .find(|one| matches!(one.2, Hit::Line(42_000)));
        let (y, x) = found.map_or((0, 0), |one| (one.0, one.1.start));
        while crate::state::Queue::pop().is_some() {}
        pane.panel_mouse(&testing::mouse(MouseKind::Down, x, y));
        assert!(!pane.screen.lyrics_open);
        let asked = crate::state::Queue::pop().unwrap_or_default();
        assert_eq!(asked, ["seek", "42000"]);
    }

    #[test]
    fn a_click_on_what_plays_opens_it() {
        let mut pane = pane("spotify:user:me:collection");
        let hits = pane.laid(pane.panel_width(), pane.body().1).hits;
        assert!(matches!(&hits[1].2, Hit::From(Source::Liked)));
        pane.panel_mouse(&testing::mouse(MouseKind::Down, HEAD, 2));
        assert_eq!(pane.screen.trail.last(), Some(&Source::Liked));
    }

    #[test]
    fn its_button_collapses_it_to_a_strip_that_opens_it_again() {
        let mut pane = pane("spotify:user:me:collection");
        let open = pane.panel_width();
        assert!(open > RAIL);
        pane.panel_mouse(&testing::mouse(MouseKind::Down, LEFT, 2));
        assert_eq!(pane.areas_for(pane.size).panel, RAIL);
        assert_eq!(pane.panel_width(), 0);
        let mut strip = Frame::new(RAIL, 30);
        pane.draw_panel(&mut strip);
        let texts: Vec<_> = strip.ops.iter().map(testing::text_of).collect();
        assert_eq!(texts, ["‹"]);
        pane.panel_mouse(&testing::mouse(MouseKind::Down, 2, 2));
        assert_eq!(pane.panel_width(), open);
    }

    #[test]
    fn a_frame_holds_the_panel_scrolled_around_only_while_the_wheel_turns() {
        let mut pane = pane("spotify:user:me:collection");
        pane.on_resize(160, 24);
        let lines = |pane: &Spotify, starts: &str| {
            let mut frame = Frame::new(160, 24);
            pane.draw(&mut frame);
            pane.end_frame(&mut frame);
            let texts = frame.ops.iter().map(testing::text_of);
            texts.filter(|text| text.starts_with(starts)).count()
        };
        assert_eq!(lines(&pane, "\u{1}panel "), 0);
        pane.panel_mouse(&testing::mouse(MouseKind::ScrollDown, 5, 8));
        assert_eq!(pane.screen.panel_top, STEP);
        assert_eq!(lines(&pane, "\u{1}panel "), 1);
        assert!(lines(&pane, "\u{1}scroll ") > 1);
    }

    #[test]
    fn the_wheel_scrolls_what_is_under_its_names() {
        let mut pane = pane("spotify:user:me:collection");
        pane.on_resize(160, 24);
        let wheel = |pane: &mut Spotify, kind| pane.panel_mouse(&testing::mouse(kind, 5, 8));
        let drawn = |pane: &Spotify| {
            let mut frame = Frame::new(pane.panel_width(), pane.body().1);
            pane.draw_panel(&mut frame);
            let texts = frame.ops.iter().map(testing::text_of);
            texts.collect::<Vec<_>>().join("\n")
        };
        assert!(!drawn(&pane).contains("Credits"));
        for _ in 0..60 {
            wheel(&mut pane, MouseKind::ScrollDown);
        }
        let end = drawn(&pane);
        // The names stay, over the last of it.
        assert!(
            end.contains("Credits") && end.contains("Liked Songs"),
            "{end}"
        );
        let most = pane.screen.panel_top;
        wheel(&mut pane, MouseKind::ScrollUp);
        assert!(pane.screen.panel_top < most);
    }

    #[test]
    fn a_picture_partly_in_view_is_cut_to_it() {
        testing::login();
        let from = store::path("cover.png");
        let marker = format!("{} 10 20 10 key {}", crate::cover::MARKER, from.display());
        let mut frame = Frame::new(40, TALL);
        frame.print(1, 3, vec![Span::raw(marker.clone())]);
        let laid = |frame: &Frame| Laid {
            frame: frame.clone(),
            hits: Vec::new(),
            head: 2,
            end: 25,
        };
        let says = |laid: Laid| {
            laid.frame
                .ops
                .first()
                .map(|op| (op.y, testing::text_of(op)))
        };
        // All of it in view, as it was.
        assert_eq!(says(laid(&frame).scroll(1, 20)), Some((2, marker)));
        // Four rows have left by the top.
        let (y, cut) = says(laid(&frame).scroll(5, 20)).unwrap_or_default();
        assert_eq!(y, 2);
        assert!(cut.contains(" 6 20 10:4 key "), "{cut}");
        assert!(cut.ends_with("cover.png"), "{cut}");
        // And the last seven by the bottom.
        let (y, cut) = says(laid(&frame).scroll(0, 6)).unwrap_or_default();
        assert_eq!(y, 3);
        assert!(cut.contains(" 3 20 10:0 key "), "{cut}");
        assert_eq!(says(laid(&frame).scroll(20, 20)), None);
    }
}
