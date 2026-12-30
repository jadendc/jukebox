//! The cover. Where Rex can show pictures, it is Spotify's own picture, as it is. Elsewhere, such as
//! on Windows, it is drawn with characters: `▀` paints the top half of a cell in one color, and the
//! rest in another.
//!
//! The pane can't send a picture itself. It puts a marker before the rows of characters, and the
//! block's Lua shows the picture in their place, if it can (see `install`).

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{api, store};
use image::{
    imageops::{resize, FilterType},
    RgbImage,
};
use rexkit_block::{Frame, Span, Style};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read},
};

pub(crate) const COLUMNS: u16 = 32;
/// Pixels down, two to a row. Cells are about twice as tall as wide, so the cover stays square.
const PIXELS: u32 = COLUMNS as u32;
/// Where Spotify keeps its pictures. Nothing else is fetched.
const HOST: &str = "https://i.scdn.co/";
/// How the marker starts. No text from Spotify has control characters.
pub(crate) const MARKER: &str = "\u{1}cover";
/// Whether this system's Rex can show pictures. Tests cover that on every system.
const CAN_SHOW: bool = cfg!(any(not(windows), test));

/// The cover of what is playing. Only one is kept.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Cover {
    pub(crate) url: String,
    /// Row by row, from the top left.
    pixels: Vec<[u8; 3]>,
    /// Whether `cover.png` has this picture.
    #[serde(default)]
    png: bool,
}

/// Whether to get covers as pictures. On unless the user turned it off.
pub(crate) fn pictures() -> bool {
    CAN_SHOW && !store::path("pictures-off").is_file()
}

/// Turns pictures on or off, and says what that does here.
pub(crate) fn set_pictures(on: bool) -> Result<String, String> {
    let off = store::path("pictures-off");
    let done = if on {
        match fs::remove_file(off) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
            _ => Ok(()),
        }
    } else {
        store::write(&off, &true)
    };
    done.map_err(|err| err.to_string())?;
    Ok(if cfg!(windows) {
        "Rex can't show pictures on Windows, so the cover is drawn with characters.".to_owned()
    } else {
        format!("Pictures are {}.", if on { "on" } else { "off" })
    })
}

/// The end of the address, which tells one picture from another.
fn key(url: &str) -> String {
    let end = url.rsplit('/').next().unwrap_or_default();
    let key: String = end.chars().filter(char::is_ascii_alphanumeric).collect();
    if key.is_empty() {
        "0".to_owned()
    } else {
        key
    }
}

impl Cover {
    pub(crate) fn load() -> Self {
        store::read(&store::path("cover.json")).unwrap_or_default()
    }

    /// `shows_pictures` says that the block's Lua can, and understands the marker.
    pub(crate) fn draw(&self, frame: &mut Frame, x: u16, y: u16, shows_pictures: bool) {
        let columns = usize::from(COLUMNS);
        if self.pixels.len() != columns * PIXELS as usize {
            return;
        }
        if shows_pictures && self.png && pictures() {
            // The rows of characters that the picture replaces, and the space it has.
            let rows = PIXELS / 2;
            let path = store::path("cover.png");
            let marker = format!(
                "{MARKER} {rows} {COLUMNS} {rows} {} {}",
                key(&self.url),
                path.display()
            );
            frame.print(x, y, vec![Span::raw(marker)]);
        }
        let color = |[red, green, blue]: [u8; 3]| format!("#{red:02x}{green:02x}{blue:02x}");
        for (row, pair) in (y..).zip(self.pixels.chunks_exact(columns * 2)) {
            let (top, bottom) = pair.split_at(columns);
            let spans: Vec<Span> = top
                .iter()
                .zip(bottom)
                .map(|(&top, &bottom)| {
                    Span::styled("▀", Style::plain().fg(color(top)).bg(color(bottom)))
                })
                .collect();
            frame.print(x, row, spans);
        }
    }
}

fn shrink(picture: &RgbImage) -> Vec<[u8; 3]> {
    let small = resize(picture, u32::from(COLUMNS), PIXELS, FilterType::Triangle);
    small.pixels().map(|pixel| pixel.0).collect()
}

/// Writes the picture at its full size, for Rex to show. Says whether it did.
#[cfg(any(not(windows), test))]
fn save_png(picture: &RgbImage) -> bool {
    let mut png = io::Cursor::new(Vec::new());
    picture.write_to(&mut png, image::ImageFormat::Png).is_ok()
        && store::write_bytes(&store::path("cover.png"), png.get_ref()).is_ok()
}

#[cfg(all(windows, not(test)))]
const fn save_png(_: &RgbImage) -> bool {
    false
}

/// Gets the cover, unless it is the one already kept. Without it, the player has no picture.
pub(crate) fn fetch(url: &str) {
    let kept = Cover::load();
    let whole = kept.pixels.len() == usize::from(COLUMNS) * PIXELS as usize;
    let complete = whole && (kept.png || !pictures());
    if !url.starts_with(HOST) || (kept.url == url && complete) {
        return;
    }
    let Ok(agent) = api::agent() else {
        return;
    };
    let Ok(response) = agent.get(url).call() else {
        return;
    };
    let mut jpeg = Vec::new();
    if response
        .into_reader()
        .take(1 << 20)
        .read_to_end(&mut jpeg)
        .is_err()
    {
        return;
    }
    keep(url, &jpeg);
}

fn keep(url: &str, jpeg: &[u8]) {
    let Ok(picture) = image::load_from_memory(jpeg) else {
        return;
    };
    let picture = picture.to_rgb8();
    let cover = Cover {
        url: url.to_owned(),
        pixels: shrink(&picture),
        // Before `cover.json`, which says that it is there.
        png: pictures() && save_png(&picture),
    };
    let _ = store::write(&store::path("cover.json"), &cover);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use image::codecs::jpeg::JpegEncoder;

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
    fn keeps_a_picture_shrunk_and_ignores_other_bytes() {
        keep("url", b"not a picture");
        assert_eq!(Cover::load().url, "");
        keep("url", &jpeg(64));
        let cover = Cover::load();
        assert_eq!(
            (cover.url.as_str(), cover.pixels.len()),
            ("url", usize::from(COLUMNS) * PIXELS as usize)
        );
    }

    #[test]
    fn draws_a_row_for_each_two_rows_of_pixels() {
        let cover = Cover {
            url: String::new(),
            pixels: vec![[255, 0, 16]; usize::from(COLUMNS) * PIXELS as usize],
            png: false,
        };
        let mut frame = Frame::new(80, 24);
        cover.draw(&mut frame, 3, 1, true);
        assert_eq!(frame.ops.len(), usize::from(COLUMNS / 2));
        assert_eq!(frame.ops[0].spans.len(), usize::from(COLUMNS));
        assert_eq!(
            frame.ops[0].spans[0]
                .style
                .as_ref()
                .and_then(|s| s.fg.as_deref()),
            Some("#ff0010")
        );
    }

    #[test]
    fn keeps_the_picture_at_full_size_and_marks_its_place() {
        keep("https://i.scdn.co/image/ab12", &jpeg(300));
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
        keep("url", &jpeg(64));
        assert!(!store::path("cover.png").exists());
        assert!(set_pictures(true).is_ok());
        assert!(set_pictures(true).is_ok());
        assert!(pictures());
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
        keep(url, &jpeg(64));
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
