//! The cover. Where Rex can show pictures, it is Spotify's own picture, as it is. Elsewhere, such as
//! on Windows, it is drawn with characters: `▀` paints the top half of a cell in one color, and the
//! rest in another.
//!
//! The pane can't send a picture itself. It puts a marker before the rows of characters, and the
//! block's Lua shows the picture in their place, if it can (see `install`).

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{api, picture::Picture, settings, store};
use base64::{engine::general_purpose::STANDARD, Engine};
use rexkit_block::{Frame, Span, Style};
use serde::{Deserialize, Serialize};
use std::io::Read;

pub(crate) const COLUMNS: u16 = 32;
/// Pixels down, two to a row. Cells are about twice as tall as wide, so the cover stays square.
const PIXELS: u16 = COLUMNS;
/// Columns of the small cover, which has half as many rows.
pub(crate) const TINY: u16 = 4;
/// Red, green and blue for each pixel.
const BYTES: usize = COLUMNS as usize * PIXELS as usize * 3;
/// How the marker starts. No text from Spotify has control characters.
pub(crate) const MARKER: &str = "\u{1}cover";

/// The cover of what is playing. Only one is kept.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Cover {
    pub(crate) url: String,
    /// The bytes of the pixels, row by row from the top left, in Base64.
    pixels: String,
    /// Whether `cover.png` has this picture.
    #[serde(default)]
    png: bool,
    /// Whether this is the photo of an artist's page, which is kept apart from the song's cover.
    #[serde(default)]
    photo: bool,
    /// Whether this is the cover of a search's top result, kept apart too. Both this and `photo`
    /// are set for the picture of the page in view, which is drawn at a size of its own.
    #[serde(skip)]
    top: bool,
}

/// Whether to get covers as pictures. On unless the user turned it off.
pub(crate) fn pictures() -> bool {
    !settings::get().pictures_off
}

/// Turns pictures on or off, and says what that does here.
pub(crate) fn set_pictures(on: bool) -> Result<String, String> {
    let done = settings::update(|settings| settings.pictures_off = !on);
    done.map_err(|err| err.to_string())?;
    Ok(format!("Pictures are {}.", if on { "on" } else { "off" }))
}

/// Whether Spotify serves this picture. Nothing else is fetched. Albums are on `i.scdn.co`; playlist
/// grids and covers of the user's own are on other hosts of the same two domains.
pub(crate) fn from_spotify(url: &str) -> bool {
    let rest = url.strip_prefix("https://").unwrap_or_default();
    let host = rest.split_once('/').map_or("", |(host, _)| host);
    host.ends_with(".scdn.co") || host.ends_with(".spotifycdn.com")
}

/// The end of the address, which tells one picture from another.
pub(crate) fn key(url: &str) -> String {
    let end = url.rsplit('/').next().unwrap_or_default();
    let key: String = end.chars().filter(char::is_ascii_alphanumeric).collect();
    // A grid's name is four long ids, too long for a file name in a deep folder.
    if key.len() > 64 {
        store::digest(key)
    } else if key.is_empty() {
        "0".to_owned()
    } else {
        key
    }
}

impl Cover {
    pub(crate) fn load() -> Self {
        Self::load_as(false)
    }

    pub(crate) fn load_as(photo: bool) -> Self {
        Self::read((photo, false))
    }

    /// The picture of the page of a song or an artist.
    pub(crate) fn load_page() -> Self {
        Self::read((true, true))
    }

    pub(crate) fn load_top() -> Self {
        Self::read((false, true))
    }

    fn read((photo, top): (bool, bool)) -> Self {
        let file = format!("{}.json", name((photo, top)));
        let kept: Self = store::read(&store::path(&file)).unwrap_or_default();
        Self { top, ..kept }
    }

    /// `shows_pictures` says that the block's Lua can, and understands the marker.
    pub(crate) fn draw(&self, frame: &mut Frame, x: u16, y: u16, shows_pictures: bool) {
        self.draw_sized(frame, x, y, COLUMNS, shows_pictures);
    }

    /// The same, `columns` wide and half as many rows. `columns` is even, and at most `COLUMNS`.
    pub(crate) fn draw_sized(
        &self,
        frame: &mut Frame,
        x: u16,
        y: u16,
        columns: u16,
        shows_pictures: bool,
    ) {
        let rgb = self.rgb();
        if rgb.len() != BYTES || columns == 0 {
            return;
        }
        // The rows of characters that the picture replaces, and the space it has.
        let rows = columns / 2;
        // A picture that would reach past the view would lie over the bar.
        let fits = y + rows <= frame.height;
        if shows_pictures && self.png && pictures() && fits {
            let path = store::path(&format!("{}.png", name((self.photo, self.top))));
            let marker = format!(
                "{MARKER} {rows} {columns} {rows} {} {}",
                key(&self.url),
                path.display()
            );
            frame.print(x, y, vec![Span::raw(marker)]);
        }
        draw_pixels(frame, x, y, &shrunk(&rgb, usize::from(columns)));
    }

    /// As `draw_sized`, with `says` written on the picture. `false`, having drawn nothing, where
    /// there is no picture to write it on.
    pub(crate) fn draw_titled(
        &self,
        frame: &mut Frame,
        (x, y, columns): (u16, u16, u16),
        says: &str,
        shows_pictures: bool,
    ) -> bool {
        let rgb = self.rgb();
        let rows = columns / 2;
        let shows = shows_pictures && self.png && pictures() && y + rows <= frame.height;
        if !shows || rgb.len() != BYTES || columns == 0 {
            return false;
        }
        let from = store::path(&format!("{}.png", name((self.photo, self.top))));
        let Some(path) = crate::art::titled(&from, &self.url, says, rows) else {
            return false;
        };
        let marker = format!(
            "{MARKER} {rows} {columns} {rows} {}t{rows} {}",
            key(&self.url),
            path.display()
        );
        frame.print(x, y, vec![Span::raw(marker)]);
        draw_pixels(frame, x, y, &shrunk(&rgb, usize::from(columns)));
        true
    }

    /// Draws the cover `TINY` cells wide, always with characters.
    pub(crate) fn draw_tiny(&self, frame: &mut Frame, x: u16, y: u16) {
        self.draw_sized(frame, x, y, TINY, false);
    }

    /// The bytes of the pixels. None if the file was not as expected.
    pub(crate) fn rgb(&self) -> Vec<u8> {
        STANDARD.decode(&self.pixels).unwrap_or_default()
    }
}

/// The kept pixels as a square `side` pixels along, each the mean of those it stands for.
fn shrunk(rgb: &[u8], side: usize) -> Vec<[u8; 3]> {
    let kept = usize::from(COLUMNS);
    // At least one, for a cover that is wider than it has pixels.
    let span = |at: usize| {
        let from = at * kept / side;
        from..((at + 1) * kept / side).max(from + 1)
    };
    let mean = |left: usize, top: usize| {
        let mut sum = [0_usize; 3];
        let mut count = 0;
        for down in span(top) {
            for across in span(left) {
                let from = (down * kept + across) * 3;
                for (sum, &byte) in sum.iter_mut().zip(&rgb[from..from + 3]) {
                    *sum += usize::from(byte);
                }
                count += 1;
            }
        }
        sum.map(|sum| u8::try_from(sum / count.max(1)).unwrap_or(u8::MAX))
    };
    (0..side)
        .flat_map(|top| (0..side).map(move |left| (left, top)))
        .map(|(left, top)| mean(left, top))
        .collect()
}

/// Draws a square of pixels, two rows of them to a row of cells.
fn draw_pixels(frame: &mut Frame, x: u16, y: u16, pixels: &[[u8; 3]]) {
    let side = pixels.len().isqrt();
    for (row, pair) in (y..).zip(pixels.chunks_exact(side * 2)) {
        let (top, bottom) = pair.split_at(side);
        let cells: Vec<_> = top.iter().zip(bottom).collect();
        // Cells of the same colors go as one span, which makes the reply to Rex smaller.
        let spans: Vec<Span> = cells
            .chunk_by(|one, next| one == next)
            .map(|run| {
                let (top, bottom) = run[0];
                let style = Style::plain().fg(color(*top)).bg(color(*bottom));
                Span::styled("▀".repeat(run.len()), style)
            })
            .collect();
        frame.print(x, row, spans);
    }
}

fn color([red, green, blue]: [u8; 3]) -> String {
    format!("#{red:02x}{green:02x}{blue:02x}")
}

/// The name of the files that a picture is kept in.
const fn name((photo, top): (bool, bool)) -> &'static str {
    if top && photo {
        "page"
    } else if top {
        "top"
    } else if photo {
        "photo"
    } else {
        "cover"
    }
}

/// Writes the picture at its full size, for Rex to show. Says whether it did.
fn save_png(picture: &Picture, which: (bool, bool)) -> bool {
    picture.png().is_some_and(|png| {
        store::write_bytes(&store::path(&format!("{}.png", name(which))), &png).is_ok()
    })
}

/// Gets the cover, unless it is the one already kept. Without it, the player has no picture.
pub(crate) fn fetch(url: &str) {
    fetch_as(url, (false, false));
}

/// The same for the page of a song or an artist. Apart from the panel's, as a picture file shows at
/// one size at a time.
pub(crate) fn fetch_page(url: &str) {
    fetch_as(url, (true, true));
}

/// Both of an artist's, the panel's and the page's, from one download.
pub(crate) fn fetch_artist(url: &str) {
    let missing: Vec<_> = [(true, false), (true, true)]
        .into_iter()
        .filter(|which| !has(url, *which))
        .collect();
    if missing.is_empty() {
        return;
    }
    if let Some(jpeg) = download(url) {
        for which in missing {
            keep(url, &jpeg, which);
        }
    }
}

/// The same for the top result of a search.
pub(crate) fn fetch_top(url: &str) {
    fetch_as(url, (false, true));
}

fn fetch_as(url: &str, which: (bool, bool)) {
    if has(url, which) || reuse(url, which) {
        return;
    }
    if let Some(jpeg) = download(url) {
        keep(url, &jpeg, which);
    }
}

/// Whether the picture is kept, with its file where Rex is to show one.
fn has(url: &str, which: (bool, bool)) -> bool {
    let kept = Cover::read(which);
    kept.url == url && kept.rgb().len() == BYTES && (kept.png || !pictures())
}

/// Takes the picture from where another part of the pane keeps it, so that it is downloaded once.
fn reuse(url: &str, which: (bool, bool)) -> bool {
    let kept = [(false, false), (true, false), (true, true), (false, true)]
        .into_iter()
        .find(|other| *other != which && has(url, *other));
    let Some(other) = kept else {
        return false;
    };
    let file = |which, kind| store::path(&format!("{}.{kind}", name(which)));
    let (photo, top) = which;
    let mut cover = Cover {
        photo,
        top,
        ..Cover::read(other)
    };
    // The picture before `.json`, which says that it is there.
    cover.png = cover.png
        && std::fs::read(file(other, "png"))
            .is_ok_and(|png| store::write_bytes(&file(which, "png"), &png).is_ok());
    let complete = cover.png || !pictures();
    complete && store::write(&file(which, "json"), &cover).is_ok()
}

/// The bytes of a picture of Spotify's, and of no other host.
pub(crate) fn download(url: &str) -> Option<Vec<u8>> {
    if !from_spotify(url) {
        return None;
    }
    let response = api::agent().ok()?.get(url).call().ok()?;
    let mut jpeg = Vec::new();
    let mut body = response.into_reader().take(1 << 20);
    body.read_to_end(&mut jpeg).ok()?;
    Some(jpeg)
}

fn keep(url: &str, jpeg: &[u8], which: (bool, bool)) {
    let (photo, top) = which;
    let Some(picture) = Picture::decode(jpeg) else {
        return;
    };
    let small = picture.resized(usize::from(COLUMNS), usize::from(PIXELS));
    let cover = Cover {
        url: url.to_owned(),
        pixels: STANDARD.encode(small),
        // Before `cover.json`, which says that it is there.
        png: pictures() && save_png(&picture, which),
        photo,
        top,
    };
    let file = format!("{}.json", name(which));
    let _ = store::write(&store::path(&file), &cover);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use image::{codecs::jpeg::JpegEncoder, RgbImage};

    fn jpeg(side: u32) -> Vec<u8> {
        let mut jpeg = Vec::new();
        let picture = RgbImage::new(side, side);
        assert!(picture
            .write_with_encoder(JpegEncoder::new(&mut jpeg))
            .is_ok());
        jpeg
    }

    fn texts(frame: &Frame) -> Vec<&str> {
        frame
            .ops
            .iter()
            .map(|op| op.spans[0].text.as_str())
            .collect()
    }

    #[test]
    fn fetches_only_from_spotify() {
        for host in ["i.scdn.co", "mosaic.scdn.co", "image-cdn-ak.spotifycdn.com"] {
            assert!(from_spotify(&format!("https://{host}/a")), "{host}");
        }
        for url in [
            "http://i.scdn.co/a",
            "https://scdn.co.example.com/a",
            "https://example.com/.scdn.co/a",
            "https://notscdn.co/a",
            "",
        ] {
            assert!(!from_spotify(url), "{url}");
        }
        let grid = format!("https://mosaic.scdn.co/60/{}", "ab".repeat(80));
        assert_eq!(key(&grid).len(), 64);
    }

    #[test]
    fn keeps_a_picture_shrunk_and_ignores_other_bytes() {
        keep("url", b"not a picture", (false, false));
        assert_eq!(Cover::load().url, "");
        keep("url", &jpeg(64), (false, false));
        let cover = Cover::load();
        assert_eq!((cover.url.as_str(), cover.rgb().len()), ("url", BYTES));
    }

    #[test]
    fn the_top_result_is_kept_apart_from_the_song() {
        keep("url", &jpeg(64), (false, true));
        assert_eq!(Cover::load_top().url, "url");
        assert_eq!(Cover::load().url, "");
    }

    #[test]
    fn draws_a_row_for_each_two_rows_of_pixels() {
        let cover = Cover {
            url: String::new(),
            pixels: STANDARD.encode([255, 0, 16].repeat(BYTES / 3)),
            png: false,
            photo: false,
            top: false,
        };
        let mut frame = Frame::new(80, 24);
        cover.draw(&mut frame, 3, 1, true);
        assert_eq!(frame.ops.len(), usize::from(COLUMNS / 2));
        // One color all the way across is one span.
        assert_eq!(frame.ops[0].spans.len(), 1);
        assert_eq!(frame.ops[0].spans[0].text, "▀".repeat(usize::from(COLUMNS)));
        assert_eq!(
            frame.ops[0].spans[0]
                .style
                .as_ref()
                .and_then(|s| s.fg.as_deref()),
            Some("#ff0010")
        );
    }

    #[test]
    fn joins_only_cells_of_the_same_colors() {
        // The top row changes color after one pixel, the bottom row after two.
        let mut rgb = vec![0; BYTES];
        let across = usize::from(COLUMNS) * 3;
        rgb[..3].fill(255);
        rgb[across..across + 6].fill(255);
        let cover = Cover {
            url: String::new(),
            pixels: STANDARD.encode(rgb),
            png: false,
            photo: false,
            top: false,
        };
        let mut frame = Frame::new(80, 24);
        cover.draw(&mut frame, 1, 1, false);
        let runs: Vec<usize> = frame.ops[0]
            .spans
            .iter()
            .map(|span| span.text.chars().count())
            .collect();
        assert_eq!(runs, [1, 1, 30]);
    }

    #[test]
    fn draws_smaller_where_asked() {
        keep("https://i.scdn.co/image/ab12", &jpeg(64), (false, false));
        let cover = Cover::load();
        let mut frame = Frame::new(80, 24);
        cover.draw_sized(&mut frame, 3, 1, 10, true);
        let marker = format!(
            "\u{1}cover 5 10 5 ab12 {}",
            store::path("cover.png").display()
        );
        assert_eq!(texts(&frame)[0], marker);
        assert_eq!(frame.ops.len(), 6);
        assert_eq!(texts(&frame)[1].chars().count(), 10);
    }

    #[test]
    fn keeps_the_picture_at_full_size_and_marks_its_place() {
        keep("https://i.scdn.co/image/ab12", &jpeg(300), (false, false));
        let png = image::open(store::path("cover.png")).map(|png| (png.width(), png.height()));
        assert_eq!(png.ok(), Some((300, 300)));
        let cover = Cover::load();
        let mut frame = Frame::new(80, 24);
        cover.draw(&mut frame, 3, 1, true);
        let path = store::path("cover.png");
        let marker = format!("\u{1}cover 16 32 16 ab12 {}", path.display());
        assert_eq!(texts(&frame)[0], marker);
        assert_eq!(
            (frame.ops[0].x, frame.ops[0].y, frame.ops.len()),
            (3, 1, 17)
        );

        // Lua that can't show pictures gets no marker.
        let mut frame = Frame::new(80, 24);
        cover.draw(&mut frame, 3, 1, false);
        assert!(!texts(&frame).iter().any(|text| text.starts_with(MARKER)));
    }

    #[test]
    fn pictures_can_be_turned_off() {
        assert!(set_pictures(false).is_ok());
        assert!(set_pictures(false).is_ok());
        assert!(!pictures());
        keep("url", &jpeg(64), (false, false));
        assert!(!store::path("cover.png").exists());
        assert!(set_pictures(true).is_ok());
        assert!(set_pictures(true).is_ok());
        assert!(pictures());
    }

    #[test]
    fn downloads_a_picture_once_for_every_place_that_shows_it() {
        testing::login();
        let url = "https://i.scdn.co/image/a";
        keep(url, &jpeg(64), (false, false));
        fetch_page(url);
        assert_eq!(testing::requests().len(), 0);
        assert_eq!(Cover::load_page().url, url);
        assert!(store::path("page.png").is_file());
    }

    #[test]
    fn fetches_only_what_is_missing() {
        let url = "https://i.scdn.co/image/ab12";
        // Not Spotify's.
        fetch("https://example.com/a");
        assert!(testing::requests().is_empty());
        // No network, then an answer that is kept.
        fetch(url);
        testing::reply(200, "not a picture");
        fetch(url);
        assert_eq!(testing::requests().len(), 2);
        assert_eq!(Cover::load().url, "");

        // A cover kept while pictures were off has none, so it is fetched again when they are on.
        assert!(set_pictures(false).is_ok());
        keep(url, &jpeg(64), (false, false));
        fetch(url);
        assert_eq!(testing::requests().len(), 2);
        assert!(set_pictures(true).is_ok());
        fetch(url);
        assert_eq!(testing::requests().len(), 3);
    }

    #[test]
    fn a_key_has_no_spaces() {
        assert_eq!(key("https://i.scdn.co/image/a b?c"), "abc");
        assert_eq!(key(""), "0");
    }
}
