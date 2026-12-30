//! The cover, drawn with characters. A Rex block on Windows can't show pictures, but each cell can
//! have two colors: `▀` paints its top half in one, and the rest in the other.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{api, store};
use image::imageops::{resize, FilterType};
use rexkit_block::{Frame, Span, Style};
use serde::{Deserialize, Serialize};
use std::io::Read;

pub(crate) const COLUMNS: u16 = 32;
/// Pixels down, two to a row. Cells are about twice as tall as wide, so the cover stays square.
const PIXELS: u32 = COLUMNS as u32;
/// Where Spotify keeps its pictures. Nothing else is fetched.
const HOST: &str = "https://i.scdn.co/";

/// The cover of what is playing. Only one is kept.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Cover {
    pub(crate) url: String,
    /// Row by row, from the top left.
    pixels: Vec<[u8; 3]>,
}

impl Cover {
    pub(crate) fn load() -> Self {
        store::read(&store::path("cover.json")).unwrap_or_default()
    }

    pub(crate) fn draw(&self, frame: &mut Frame, x: u16, y: u16) {
        let columns = usize::from(COLUMNS);
        if self.pixels.len() != columns * PIXELS as usize {
            return;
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

fn shrink(jpeg: &[u8]) -> Option<Vec<[u8; 3]>> {
    let picture = image::load_from_memory(jpeg).ok()?.to_rgb8();
    let small = resize(&picture, u32::from(COLUMNS), PIXELS, FilterType::Triangle);
    Some(small.pixels().map(|pixel| pixel.0).collect())
}

/// Gets the cover, unless it is the one already kept. Without it, the player has no picture.
pub(crate) fn fetch(url: &str) {
    let kept = Cover::load();
    let whole = kept.pixels.len() == usize::from(COLUMNS) * PIXELS as usize;
    if !url.starts_with(HOST) || (kept.url == url && whole) {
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
    if let Some(pixels) = shrink(jpeg) {
        let url = url.to_owned();
        let _ = store::write(&store::path("cover.json"), &Cover { url, pixels });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{codecs::jpeg::JpegEncoder, RgbImage};

    #[test]
    fn keeps_a_picture_shrunk_and_ignores_other_bytes() {
        keep("url", b"not a picture");
        assert_eq!(Cover::load().url, "");
        let mut jpeg = Vec::new();
        let picture = RgbImage::new(64, 64);
        assert!(picture
            .write_with_encoder(JpegEncoder::new(&mut jpeg))
            .is_ok());
        keep("url", &jpeg);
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
        };
        let mut frame = Frame::new(80, 24);
        cover.draw(&mut frame, 3, 1);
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
}
