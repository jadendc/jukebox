//! The accent color taken from the cover of what plays, when the user asks for that.
//!
//! The strongest color of the cover is made lighter or darker until text in it reads on the
//! background. A cover that is mostly white, gray or black gives its average instead.
//!
//! The same color, mixed into the background, is put behind what plays.

use crate::{
    cover::Cover,
    settings::{self, Layout, Settings},
    store::{self, now_ms},
};
use rexkit_block::{DrawOp, Frame, Span, Style};
use serde::{Deserialize, Serialize};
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
        return chosen(settings);
    }
    let background = settings.palette().background.unwrap_or(DARK);
    let tint = TINT.with_borrow_mut(|tint| {
        let read = || color_of(&Cover::load().rgb()).map(|color| readable(color, background));
        tint.get_or_insert_with(|| Read(read())).0.clone()
    });
    tint.unwrap_or_else(|| chosen(settings))
}

/// The theme's accent, or the user's own, shifted where it can't be read on the theme's
/// background. A theme without one shows on the terminal's, which isn't known.
fn chosen(settings: &Settings) -> String {
    let background = settings.palette().background;
    match background.filter(|_| settings.chose_accent()) {
        Some(background) => readable(channels(&settings.accent()), background),
        None => settings.accent(),
    }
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
    // The fading background colors the whole pane instead.
    let off = set.layout == Layout::Classic || plain(&set) || set.fade_background;
    if off || rows == 0 {
        return;
    }
    let Some(color) = color_of(&Cover::load().rgb()) else {
        return;
    };
    fade_down(frame, &set, color, (1, rows), width);
}

/// The same behind rows `first` to `last`, in the color of the picture whose colors `rgb` are, as
/// behind the head of an album or playlist.
pub(super) fn head(frame: &mut Frame, rgb: &[u8], (first, last): (u16, u16)) {
    let set = settings::get();
    if let Some(color) = color_of(rgb).filter(|_| !plain(&set)) {
        let width = frame.width;
        fade_down(frame, &set, color, (first, last), width);
    }
}

/// Colors what has no background yet, from `color` at its strongest down to half of it.
fn fade_down(
    frame: &mut Frame,
    set: &Settings,
    color: [u8; 3],
    (first, last): (u16, u16),
    width: u16,
) {
    let palette = set.palette();
    let under = channels(palette.background.unwrap_or(DARK));
    let text = palette.text.unwrap_or(LIGHT.0);
    let muted = palette.muted.unwrap_or(LIGHT.1);
    let Some(top) = strength(set, color) else {
        return;
    };
    let rows = last + 1 - first;
    let at = |y: u16| hex(mix(under, color, top - top * (y - first) / (rows * 2)));
    for op in &mut frame.ops {
        if op.y < first || op.y > last || op.x > width {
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
    let behind = (first..=last).map(|y| DrawOp {
        x: 1,
        y,
        spans: vec![Span::styled(blank.clone(), Style::plain().bg(at(y)))],
    });
    frame.ops.splice(0..0, behind);
}

/// The colors of the lyrics on a card of the cover's hue.
pub(super) struct Tones {
    pub(super) card: String,
    /// The lines that are over, and those still to come.
    pub(super) over: String,
    pub(super) coming: String,
}

/// The app's own way with lyrics: a deep, full color behind, and lighter ones of the same hue for
/// the words, so that the white of the sung line stands out from both.
pub(super) fn tones(rgb: &[u8]) -> Option<Tones> {
    let [red, green, blue] = color_of(rgb)?.map(|part| f32::from(part) / 255.0);
    let most = red.max(green).max(blue);
    let chroma = most - red.min(green).min(blue);
    // A cover without color of its own keeps the card gray.
    let colored = chroma >= 0.1;
    let sixth = if !colored {
        0.0
    } else if red >= most {
        ((green - blue) / chroma).rem_euclid(6.0)
    } else if green >= most {
        (blue - red) / chroma + 2.0
    } else {
        (red - green) / chroma + 4.0
    };
    let tone = |full: f32, light: f32| {
        let full = if colored { full } else { 0.0 };
        hex(from_hsl(sixth * 60.0, full, light))
    };
    Some(Tones {
        card: tone(0.85, 0.14),
        over: tone(0.45, 0.42),
        coming: tone(0.65, 0.68),
    })
}

/// A color from its hue in degrees, and its saturation and lightness from 0 to 1.
fn from_hsl(hue: f32, saturation: f32, light: f32) -> [u8; 3] {
    let reach = saturation * light.min(1.0 - light);
    [0.0_f32, 8.0, 4.0].map(|turn| {
        let at = (turn + hue / 30.0).rem_euclid(12.0);
        let part = reach.mul_add(-(at - 3.0).min(9.0 - at).clamp(-1.0, 1.0), light);
        // Between 0 and 255 by the clamp.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let byte = (part * 255.0).round().clamp(0.0, 255.0) as u8;
        byte
    })
}

/// The color of the card behind the lyrics of the picture whose colors `rgb` are.
pub(super) fn card(rgb: &[u8]) -> Option<String> {
    tones(rgb).map(|tones| tones.card)
}

/// Halfway from one `#rrggbb` to another.
pub(super) fn halfway(one: &str, other: &str) -> String {
    blend(one, other, 50)
}

/// `percent` of `over` on `under`, which is what `over` looks like at that opacity.
pub(super) fn blend(under: &str, over: &str, percent: u16) -> String {
    hex(mix(channels(under), channels(over), percent))
}

/// Whether the user asked for no colors of its own.
const fn plain(set: &Settings) -> bool {
    set.terminal_colors || set.high_contrast
}

/// The most of `color`, in percent, that the background takes with the text still readable on it.
fn strength(set: &Settings, color: [u8; 3]) -> Option<u16> {
    let palette = set.palette();
    let under = channels(palette.background.unwrap_or(DARK));
    let accent = accent(set);
    let needs = [
        (palette.text.unwrap_or(LIGHT.0), CONTRAST),
        (palette.muted.unwrap_or(LIGHT.1), FAINT),
        (&accent, FAINT),
    ];
    let reads = |percent: &u16| {
        let behind = luminance(mix(under, color, *percent));
        let enough = |&(words, least): &(&str, f32)| contrast(lightness(words), behind) >= least;
        needs.iter().all(enough)
    };
    (1..=8).rev().map(|step| step * 5).find(reads)
}

/// The last change of the background's color.
#[derive(Default, Serialize, Deserialize)]
struct Fade {
    from: String,
    to: String,
    at_ms: u64,
}

/// The line that has the Lua color columns `left` to `right` of rows `top` to `bottom` after the cover,
/// going over from the color before.
/// `None` when not asked for.
pub(super) fn fade_marker((left, right, top, bottom): (u16, u16, u16, u16)) -> Option<String> {
    let set = settings::get();
    if !set.fade_background || plain(&set) {
        return None;
    }
    let palette = set.palette();
    let base = palette.background.unwrap_or(DARK);
    let color = color_of(&Cover::load().rgb());
    let to = color
        .and_then(|color| Some(hex(mix(channels(base), color, strength(&set, color)?))))
        .unwrap_or_else(|| base.to_owned());
    let mut fade: Fade = store::load("fade.json").unwrap_or_default();
    if fade.to != to {
        let from = if fade.to.is_empty() {
            base.to_owned()
        } else {
            fade.to
        };
        fade = Fade {
            from,
            to,
            at_ms: now_ms(),
        };
        // Without it, the color comes at once.
        let _ = store::save("fade.json", &fade);
    }
    Some(format!(
        "\u{1}fade {} {} {base} {} {} {} {left} {right} {top} {bottom}",
        fade.from,
        fade.to,
        palette.text.unwrap_or(LIGHT.0),
        palette.muted.unwrap_or(LIGHT.1),
        now_ms().saturating_sub(fade.at_ms)
    ))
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

/// The color that stands for a cover. `None` without a cover.
fn color_of(rgb: &[u8]) -> Option<[u8; 3]> {
    let pixels = rgb.as_chunks::<3>().0;
    let mean = || {
        let sum = |at: usize| pixels.iter().map(|one| usize::from(one[at])).sum::<usize>();
        let part = |at| u8::try_from(sum(at) / pixels.len()).unwrap_or(u8::MAX);
        (!pixels.is_empty()).then(|| [part(0), part(1), part(2)])
    };
    strongest(rgb).or_else(mean)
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
    fn a_chosen_color_stays_readable_on_a_light_theme() {
        let mut settings = Settings::default();
        settings.set_theme(Theme::Paper);
        settings.set_accent("#ffffff");
        let background = settings.palette().background.unwrap_or(DARK);
        let shown = accent(&settings);
        assert!(contrast(lightness(&shown), lightness(background)) >= CONTRAST);
        settings.set_theme(Theme::Spotify);
        settings.set_accent("#ffffff");
        assert_eq!(accent(&settings), "#ffffff");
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
        // A white one gives white, and no cover nothing.
        cover([250, 250, 250]);
        assert_eq!(accent(&settings), "#fafafa");
        assert_eq!(color_of(&[]), None);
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
    fn the_background_goes_from_the_last_color_to_the_next_when_asked() {
        testing::login();
        cover([200, 40, 60]);
        assert_eq!(fade_marker((1, 80, 1, 24)), None);
        assert!(settings::update(|settings| settings.fade_background = true).is_ok());
        let words = || -> Vec<String> {
            let marker = fade_marker((1, 80, 1, 24)).unwrap_or_default();
            marker.split(' ').map(str::to_owned).collect()
        };
        let red = words();
        assert_eq!(
            (&red[0][..], &red[1], &red[3]),
            ("\u{1}fade", &red[3], &red[1])
        );
        cover([20, 60, 220]);
        let blue = words();
        assert_eq!(blue[1], red[2]);
        assert_ne!(blue[2], blue[1]);
        // A white cover lightens it, without a hue.
        cover([250, 250, 250]);
        let white = words();
        let [red, green, blue] = channels(&white[2]);
        assert!(
            red == green && green == blue && red > channels(&white[3])[0],
            "{}",
            white[2]
        );
    }

    #[test]
    fn tells_the_hues_apart() {
        let hues = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 0, 10]];
        assert_eq!(hues.map(|pixel| hue(pixel, 255, 255)), [0, 4, 8, 11]);
        assert_eq!(strongest(&[]), None);
    }
}
