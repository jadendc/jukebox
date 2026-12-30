//! The accent color taken from the cover of what plays, when the user asks for that.
//!
//! The strongest color of the cover is made lighter or darker until text in it reads on the
//! background. A cover without color leaves the color that was chosen.
//!
//! The same color, mixed into the background, is put behind what plays.

use crate::{
    cover::Cover,
    settings::{self, Layout, Settings},
};
use rexkit_block::{DrawOp, Frame, Span, Style};
use std::cell::RefCell;

/// Pixels with less between their strongest and weakest channel count as gray.
const GRAY: u8 = 48;
/// The least share of the pixels, in percent, that makes a color of the cover.
const ENOUGH: usize = 3;
/// Text reads well from this contrast on.
const CONTRAST: f32 = 4.5;
/// Where the theme paints none, the terminal is taken to be dark.
const DARK: &str = "#181818";
/// The text on a tint, where the theme leaves it to the terminal, which may be light.
const LIGHT: (&str, &str) = ("#ffffff", "#c0c0c0");
/// Muted text and the accent color need less than the text.
const FAINT: f32 = 3.0;

thread_local! {
    /// Read once for each frame, as many things are drawn in the accent color.
    static TINT: RefCell<Option<Read>> = const { RefCell::new(None) };
}

/// What the cover gave, which may be no color.
struct Read(Option<String>);

/// Has the cover read anew.
pub(super) fn forget() {
    TINT.set(None);
}

/// The accent color to draw in.
pub(super) fn accent(settings: &Settings) -> String {
    if !settings.accent_from_cover {
        return settings.accent();
    }
    let background = settings.palette().background.unwrap_or(DARK);
    let tint = TINT.with_borrow_mut(|tint| {
        let read = || strongest(&Cover::load().rgb()).map(|color| readable(color, background));
        tint.get_or_insert_with(|| Read(read())).0.clone()
    });
    tint.unwrap_or_else(|| settings.accent())
}

fn channels(color: &str) -> [u8; 3] {
    [1, 3, 5].map(|at| {
        let pair = color.get(at..at + 2).unwrap_or_default();
        u8::from_str_radix(pair, 16).unwrap_or_default()
    })
}

/// How light `#rrggbb` looks, from 0 to 1.
pub(super) fn lightness(color: &str) -> f32 {
    luminance(channels(color))
}

fn contrast(one: f32, other: f32) -> f32 {
    (one.max(other) + 0.05) / (one.min(other) + 0.05)
}

/// `percent` of `over` in `under`.
fn mix(under: [u8; 3], over: [u8; 3], percent: u16) -> [u8; 3] {
    std::array::from_fn(|at| {
        let sum = u16::from(under[at]) * (100 - percent) + u16::from(over[at]) * percent;
        u8::try_from(sum / 100).unwrap_or(u8::MAX)
    })
}

fn hex([red, green, blue]: [u8; 3]) -> String {
    format!("#{red:02x}{green:02x}{blue:02x}")
}

/// Puts the color of the cover behind the first `rows` rows and `width` columns, fading downward,
/// as strong as the text stays readable.
pub(super) fn wash(frame: &mut Frame, width: u16, rows: u16) {
    let set = settings::get();
    let rows = rows.min(frame.height.saturating_sub(1));
    let off = set.layout == Layout::Classic || set.terminal_colors || set.high_contrast;
    if off || rows == 0 {
        return;
    }
    let Some(color) = strongest(&Cover::load().rgb()) else {
        return;
    };
    let palette = set.palette();
    let under = channels(palette.background.unwrap_or(DARK));
    let text = palette.text.unwrap_or(LIGHT.0);
    let muted = palette.muted.unwrap_or(LIGHT.1);
    let accent = accent(&set);
    let needs = [(text, CONTRAST), (muted, FAINT), (&accent, FAINT)];
    let reads = |percent: &u16| {
        let behind = luminance(mix(under, color, *percent));
        let enough = |&(words, least): &(&str, f32)| contrast(lightness(words), behind) >= least;
        needs.iter().all(enough)
    };
    let Some(top) = (1..=8).rev().map(|step| step * 5).find(reads) else {
        return;
    };
    // From `top` at the first row to half of it at the last.
    let at = |y: u16| hex(mix(under, color, top - top * (y - 1) / (rows * 2)));
    for op in &mut frame.ops {
        if op.y > rows || op.x > width {
            continue;
        }
        for span in &mut op.spans {
            // What the Lua reads is left as it is.
            if span.text.starts_with('\u{1}') {
                continue;
            }
            let style = span.style.get_or_insert_with(Style::plain);
            if style.bg.is_some() {
                continue;
            }
            style.bg = Some(at(op.y));
            if style.fg.is_none() {
                let words = if style.dim { muted } else { text };
                style.fg = Some(words.to_owned());
                style.dim = false;
            }
        }
    }
    // First, because what follows a picture's marker is left out in its favor.
    let blank = " ".repeat(usize::from(width));
    let behind = (1..=rows).map(|y| DrawOp {
        x: 1,
        y,
        spans: vec![Span::styled(blank.clone(), Style::plain().bg(at(y)))],
    });
    frame.ops.splice(0..0, behind);
}

fn luminance(rgb: [u8; 3]) -> f32 {
    let [red, green, blue] = rgb.map(|byte| {
        let value = f32::from(byte) / 255.0;
        if value <= 0.040_45 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    });
    0.0722_f32.mul_add(blue, 0.2126_f32.mul_add(red, 0.7152 * green))
}

/// Which twelfth of the color wheel.
fn hue([red, green, blue]: [u8; 3], most: u8, spread: u8) -> usize {
    let [red, green, blue] = [red, green, blue].map(i32::from);
    let spread = i32::from(spread);
    // In sixths of the wheel, times `spread`.
    let at = if i32::from(most) == red {
        (green - blue).rem_euclid(6 * spread)
    } else if i32::from(most) == green {
        blue - red + 2 * spread
    } else {
        red - green + 4 * spread
    };
    usize::try_from(at * 2 / spread).unwrap_or(0) % 12
}

/// The mean of the pixels of the hue that has the most color. `None` for a gray cover.
fn strongest(rgb: &[u8]) -> Option<[u8; 3]> {
    /// How many pixels, how much color, and the sums of the channels.
    #[derive(Clone, Copy, Default)]
    struct Hue(usize, usize, [usize; 3]);
    let mut hues = [Hue::default(); 12];
    let pixels = rgb.as_chunks::<3>().0;
    for &pixel in pixels {
        let most = pixel.into_iter().max().unwrap_or(0);
        let spread = most - pixel.into_iter().min().unwrap_or(0);
        if spread < GRAY {
            continue;
        }
        let one = &mut hues[hue(pixel, most, spread)];
        one.0 += 1;
        one.1 += usize::from(spread);
        for (sum, byte) in one.2.iter_mut().zip(pixel) {
            *sum += usize::from(byte);
        }
    }
    let best = hues.into_iter().max_by_key(|hue| hue.1)?;
    let enough = best.0 > 0 && best.0 * 100 >= pixels.len() * ENOUGH;
    enough.then(|| {
        best.2
            .map(|sum| u8::try_from(sum / best.0).unwrap_or(u8::MAX))
    })
}

/// `color`, moved toward white or black until text in it reads on `background`.
fn readable(color: [u8; 3], background: &str) -> String {
    let under = lightness(background);
    let toward: u16 = if under < 0.18 { 255 } else { 0 };
    let mixed = |tenths: u16| {
        color.map(|byte| {
            let mixed = (u16::from(byte) * (10 - tenths) + toward * tenths) / 10;
            u8::try_from(mixed).unwrap_or(u8::MAX)
        })
    };
    let reads = |color: &[u8; 3]| contrast(luminance(*color), under) >= CONTRAST;
    hex((0..=10).map(mixed).find(reads).unwrap_or_else(|| mixed(10)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{store, testing, theme::Theme};
    use base64::{engine::general_purpose::STANDARD, Engine};

    fn cover(pixel: [u8; 3]) {
        let pixels = STANDARD.encode(pixel.repeat(32 * 32));
        let cover = serde_json::json!({ "url": "url", "pixels": pixels });
        assert!(store::save("cover.json", &cover).is_ok());
        forget();
    }

    #[test]
    fn takes_the_color_of_the_cover_when_asked() {
        testing::login();
        let mut settings = Settings::default();
        cover([200, 40, 60]);
        assert_eq!(accent(&settings), settings.accent());
        settings.accent_from_cover = true;
        let red = accent(&settings);
        assert!(red.starts_with("#d") || red.starts_with("#e"), "{red}");
        // A gray one has none to give.
        cover([120, 120, 130]);
        assert_eq!(accent(&settings), settings.accent());
    }

    #[test]
    fn reads_on_dark_and_light_backgrounds() {
        for theme in [Theme::Default, Theme::Nord, Theme::Paper] {
            let background = theme.palette().background.unwrap_or(DARK);
            let under = lightness(background);
            for color in [[10, 10, 90], [250, 240, 60], [0, 200, 0], [255, 0, 255]] {
                let over = lightness(&readable(color, background));
                let contrast = (over.max(under) + 0.05) / (over.min(under) + 0.05);
                assert!(contrast >= CONTRAST, "{color:?} on {background}");
            }
        }
    }

    #[test]
    fn tells_the_hues_apart() {
        let hues = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 0, 10]];
        assert_eq!(hues.map(|pixel| hue(pixel, 255, 255)), [0, 4, 8, 11]);
        assert_eq!(strongest(&[]), None);
    }
}
