//! What the cover needs of a picture: read a JPEG or a PNG, make it small and, for Rex to show,
//! write a PNG.
//! The `image` crate does all of it, but adds much more to the program.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use zune_jpeg::{
    zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions},
    JpegDecoder,
};

/// No cover comes near this many pixels along a side.
const LARGEST: usize = 4096;

/// Pixels of three bytes, row by row from the top left.
pub(crate) struct Picture {
    width: usize,
    height: usize,
    rgb: Vec<u8>,
}

/// For each of `to` pixels along a side of `from` pixels: the first that it is made of, and the share
/// of that one and of each next one. This is a triangle filter, as in `image`.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn shares(from: usize, to: usize) -> impl Iterator<Item = (usize, Vec<f32>)> {
    let ratio = from as f32 / to as f32;
    let reach = ratio.max(1.0);
    (0..to).map(move |at| {
        let centre = (at as f32 + 0.5) * ratio;
        let first = ((centre - reach).floor().max(0.0) as usize).min(from - 1);
        let end = ((centre + reach).ceil() as usize).clamp(first + 1, from);
        let mut weights: Vec<f32> = (first..end)
            .map(|i| (1.0 - ((i as f32 - (centre - 0.5)) / reach).abs()).max(0.0))
            .collect();
        let sum: f32 = weights.iter().sum();
        for weight in &mut weights {
            *weight /= sum;
        }
        (first, weights)
    })
}

impl Picture {
    pub(crate) fn decode(file: &[u8]) -> Option<Self> {
        // Covers are JPEG, but for a few that Spotify draws itself, such as the DJ's.
        if file.starts_with(b"\x89PNG") {
            Self::decode_png(file)
        } else {
            Self::decode_jpeg(file)
        }
    }

    /// Where it is see-through, it is taken to lie on black.
    fn decode_png(file: &[u8]) -> Option<Self> {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(file));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().ok()?;
        let (width, height) = reader.info().size();
        let (width, height) = (width as usize, height as usize);
        if width == 0 || height == 0 || width > LARGEST || height > LARGEST {
            return None;
        }
        let mut pixels = vec![0; reader.output_buffer_size()?];
        let info = reader.next_frame(&mut pixels).ok()?;
        let each = info.color_type.samples();
        let rgb = pixels
            .get(..info.buffer_size())?
            .chunks_exact(each)
            .flat_map(|pixel| {
                // Gray has one channel for the three, and alpha comes last.
                let alpha = if each % 2 == 0 { pixel[each - 1] } else { 255 };
                let at = |channel: usize| if each < 3 { pixel[0] } else { pixel[channel] };
                [0, 1, 2].map(|channel| {
                    u8::try_from(u16::from(at(channel)) * u16::from(alpha) / 255).unwrap_or(255)
                })
            })
            .collect::<Vec<_>>();
        (rgb.len() == width * height * 3).then_some(Self { width, height, rgb })
    }

    fn decode_jpeg(jpeg: &[u8]) -> Option<Self> {
        let options = DecoderOptions::default()
            .jpeg_set_out_colorspace(ColorSpace::RGB)
            .set_max_width(LARGEST)
            .set_max_height(LARGEST);
        let mut decoder = JpegDecoder::new_with_options(ZCursor::new(jpeg), options);
        let rgb = decoder.decode().ok()?;
        let (width, height) = decoder.dimensions()?;
        let whole = width > 0 && height > 0 && rgb.len() == width * height * 3;
        whole.then_some(Self { width, height, rgb })
    }

    /// Itself, or a copy no longer than `side` pixels along either side.
    pub(crate) fn within(&self, side: usize) -> Self {
        let (width, height) = (self.width.min(side), self.height.min(side));
        Self {
            width,
            height,
            rgb: self.resized(width, height),
        }
    }

    /// The bytes of the picture at another size.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub(crate) fn resized(&self, width: usize, height: usize) -> Vec<u8> {
        let across = self.width * 3;
        // Down first, then across. The sums in between aren't rounded.
        let mut rows = Vec::with_capacity(height * across);
        for (top, weights) in shares(self.height, height) {
            rows.extend((0..across).map(|x| {
                let column = weights.iter().zip(top..);
                column
                    .map(|(weight, y)| f32::from(self.rgb[y * across + x]) * weight)
                    .sum::<f32>()
            }));
        }
        let columns: Vec<_> = shares(self.width, width).collect();
        let mut small = Vec::with_capacity(width * height * 3);
        for row in rows.chunks_exact(across) {
            for (left, weights) in &columns {
                small.extend((0..3).map(|color| {
                    let pixels = weights.iter().zip(*left..);
                    let sum: f32 = pixels.map(|(weight, x)| row[x * 3 + color] * weight).sum();
                    sum.round().clamp(0.0, 255.0) as u8
                }));
            }
        }
        small
    }

    /// The picture as it is, in a PNG file.
    pub(crate) fn png(&self) -> Option<Vec<u8>> {
        let side = |pixels: usize| u32::try_from(pixels).ok();
        let mut file = Vec::new();
        let mut encoder = png::Encoder::new(&mut file, side(self.width)?, side(self.height)?);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        // It is written once and read at once, so speed matters more than size.
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(&self.rgb).ok()?;
        writer.finish().ok()?;
        Some(file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{
        codecs::jpeg::JpegEncoder,
        imageops::{resize, FilterType},
        GrayImage, Rgb, RgbImage,
    };

    /// A JPEG with detail everywhere, so that a small difference in a filter shows.
    fn noisy(width: u32, height: u32) -> Vec<u8> {
        let picture = RgbImage::from_fn(width, height, |x, y| {
            let noise = ((x * 7919) ^ (y * 6421)).to_le_bytes();
            Rgb([noise[0], noise[1], (x + y).to_le_bytes()[0]])
        });
        let mut jpeg = Vec::new();
        assert!(picture
            .write_with_encoder(JpegEncoder::new(&mut jpeg))
            .is_ok());
        jpeg
    }

    #[test]
    fn reads_and_shrinks_as_the_image_crate_does() {
        for (width, height) in [(64, 64), (300, 300), (640, 480), (32, 32), (7, 90)] {
            let jpeg = noisy(width, height);
            let theirs = image::load_from_memory(&jpeg).map(|picture| picture.to_rgb8());
            let small = theirs.map(|it| resize(&it, 32, 32, FilterType::Triangle).into_raw());
            let ours = Picture::decode(&jpeg).map(|picture| picture.resized(32, 32));
            assert_eq!(ours, small.ok(), "{width}x{height}");
        }
    }

    #[test]
    fn a_gray_picture_has_three_colors_too() {
        let mut jpeg = Vec::new();
        assert!(GrayImage::new(8, 8)
            .write_with_encoder(JpegEncoder::new(&mut jpeg))
            .is_ok());
        let picture = Picture::decode(&jpeg);
        assert_eq!(picture.map(|picture| picture.rgb.len()), Some(8 * 8 * 3));
        assert!(Picture::decode(b"not a picture").is_none());
    }

    #[test]
    fn reads_a_png_of_any_kind() {
        use image::{ImageFormat, Rgba, RgbaImage};
        let file = |picture: image::DynamicImage| {
            let mut file = std::io::Cursor::new(Vec::new());
            assert!(picture.write_to(&mut file, ImageFormat::Png).is_ok());
            file.into_inner()
        };
        let half = RgbaImage::from_pixel(2, 2, Rgba([200, 100, 0, 128]));
        let read = Picture::decode(&file(half.into())).map(|picture| picture.rgb[..3].to_vec());
        assert_eq!(read, Some(vec![100, 50, 0]));
        let gray = GrayImage::from_pixel(3, 1, image::Luma([7]));
        let read = Picture::decode(&file(gray.into())).map(|picture| picture.rgb);
        assert_eq!(read, Some(vec![7; 9]));
        assert!(Picture::decode(b"\x89PNG but no more").is_none());
    }

    #[test]
    fn writes_every_pixel_to_the_png() {
        let picture = Picture::decode(&noisy(30, 20));
        let read = picture
            .as_ref()
            .and_then(Picture::png)
            .and_then(|png| image::load_from_memory(&png).ok())
            .map(|png| png.to_rgb8().into_raw());
        assert!(read.is_some());
        assert_eq!(read, picture.map(|picture| picture.rgb));
    }
}
