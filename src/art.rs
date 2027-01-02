//! Pictures that the pane draws for itself: round buttons with icons, and large names. A terminal
//! has one size of text, so what is to be larger than it has to be a picture.
//!
//! Each is made once, kept as a PNG file, and shown the way the covers are.

// The lint and `unreachable_pub` want opposite things here.
#![allow(clippy::redundant_pub_crate)]

use crate::store;
use ab_glyph::{point, Font, FontVec, PxScale, ScaleFont};
use rexkit_block::{Frame, Span, Style};
use sha2::{Digest, Sha256};
use std::{
    fmt::Write as _,
    fs,
    path::PathBuf,
    time::{Duration, SystemTime},
};

/// How the marker starts. No text from Spotify has control characters.
pub(crate) const MARKER: &str = "\u{1}art";
/// The pixels of a cell that pictures are made for: enough that a sharp screen shows them sharp.
const CELL: (usize, usize) = (20, 40);
/// Points across and down each pixel that are tried, which is what smooths the edges.
const SAMPLES: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Icon {
    Back,
    Forward,
    Home,
    Note,
    /// A ring with a curl at its top right, for the DJ.
    Dj,
    /// The same on a square, which stands for a cover.
    DjCover,
    Help,
    Gear,
    Shuffle,
    Repeat,
    RepeatOne,
    Previous,
    Play,
    Pause,
    Next,
    Lyrics,
    Queue,
    Devices,
    Volume,
    /// Filled for what is liked, and else its outline.
    Heart,
    HeartOff,
    /// Three dots, for the menu.
    More,
    /// A head and shoulders, for the artist.
    Artist,
    /// The microphone of `Lyrics`, level with the others of its row.
    Sing,
    /// Four corners, for the whole window.
    Full,
    /// Two arrows toward each other, to close.
    Shrink,
    /// For a card, smaller: `Full`, and two arrows apart, to open.
    CardFull,
    CardExpand,
}

/// A part of an icon, in a square that is 1 wide.
enum Shape {
    /// A line with round ends, of this width.
    Line((f32, f32), (f32, f32), f32),
    Disc((f32, f32), f32),
    /// The part of a circle's edge from one angle to another, clockwise from 3 o'clock.
    Arc((f32, f32), f32, f32, (f32, f32)),
    Poly(Vec<(f32, f32)>),
}

impl Shape {
    fn has(&self, (x, y): (f32, f32)) -> bool {
        let from = |(ax, ay): (f32, f32)| (x - ax).hypot(y - ay);
        match self {
            Self::Line(a, b, width) => {
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let along = f32::mul_add(y - a.1, dy, (x - a.0) * dx)
                    / f32::mul_add(dy, dy, dx * dx).max(1e-6);
                let along = along.clamp(0.0, 1.0);
                from((f32::mul_add(along, dx, a.0), f32::mul_add(along, dy, a.1))) <= width / 2.0
            }
            Self::Disc(center, radius) => from(*center) <= *radius,
            Self::Arc(center, radius, width, (start, end)) => {
                let angle = (y - center.1).atan2(x - center.0).to_degrees();
                (from(*center) - radius).abs() <= width / 2.0
                    && (angle - start).rem_euclid(360.0) <= end - start
            }
            Self::Poly(points) => {
                // Inside if a ray to the right crosses the edge an odd number of times.
                let mut inside = false;
                let mut last = points.last().copied().unwrap_or_default();
                for &(px, py) in points {
                    if (py > y) != (last.1 > y) && x < (last.0 - px) * (y - py) / (last.1 - py) + px
                    {
                        inside = !inside;
                    }
                    last = (px, py);
                }
                inside
            }
        }
    }
}

fn rect(left: f32, top: f32, right: f32, bottom: f32) -> Shape {
    Shape::Poly(vec![
        (left, top),
        (right, top),
        (right, bottom),
        (left, bottom),
    ])
}

fn triangle(a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> Shape {
    Shape::Poly(vec![a, b, c])
}

fn path(width: f32, points: &[(f32, f32)]) -> Vec<Shape> {
    let lines = points.windows(2);
    lines
        .map(|pair| Shape::Line(pair[0], pair[1], width))
        .collect()
}

/// A square of the whole picture, with corners of this radius.
fn rounded(radius: f32) -> Vec<Shape> {
    let far = 1.0 - radius;
    let mut all = vec![rect(radius, 0.0, far, 1.0), rect(0.0, radius, 1.0, far)];
    for corner in [(radius, radius), (far, radius), (radius, far), (far, far)] {
        all.push(Shape::Disc(corner, radius));
    }
    all
}

/// What an icon is made of, and what is cut out of that.
/// A heart about the middle, `size` of its usual one.
fn heart(size: f32) -> Vec<Shape> {
    let at = |x: f32, y: f32| (size.mul_add(x, 0.5), size.mul_add(y, 0.51));
    vec![
        Shape::Disc(at(-0.11, -0.07), 0.125 * size),
        Shape::Disc(at(0.11, -0.07), 0.125 * size),
        Shape::Poly(vec![
            at(-0.224, -0.02),
            at(0.0, -0.1),
            at(0.224, -0.02),
            at(0.0, 0.23),
        ]),
    ]
}

fn shapes(icon: Icon) -> (Vec<Shape>, Vec<Shape>) {
    const W: f32 = 0.085;
    let mut cut = Vec::new();
    let drawn = match icon {
        Icon::Back => path(W, &[(0.57, 0.29), (0.38, 0.5), (0.57, 0.71)]),
        Icon::Forward => path(W, &[(0.43, 0.29), (0.62, 0.5), (0.43, 0.71)]),
        Icon::Home => {
            cut.push(rect(0.43, 0.56, 0.57, 0.8));
            vec![Shape::Poly(vec![
                (0.5, 0.2),
                (0.78, 0.44),
                (0.78, 0.76),
                (0.22, 0.76),
                (0.22, 0.44),
            ])]
        }
        Icon::Heart => heart(1.0),
        Icon::HeartOff => {
            cut = heart(0.68);
            heart(1.0)
        }
        Icon::More => [0.28, 0.5, 0.72]
            .map(|x| Shape::Disc((x, 0.5), 0.065))
            .into(),
        Icon::Note => vec![
            Shape::Disc((0.39, 0.69), 0.11),
            Shape::Line((0.47, 0.69), (0.47, 0.26), 0.07),
            Shape::Line((0.47, 0.27), (0.69, 0.35), 0.1),
        ],
        Icon::Dj | Icon::DjCover => vec![
            Shape::Arc((0.5, 0.5), 0.23, 0.085, (0.0, 360.0)),
            // From the top of the ring to its right, bowed toward the middle.
            Shape::Arc((0.73, 0.27), 0.23, 0.075, (90.0, 180.0)),
        ],
        Icon::Help => vec![
            Shape::Arc((0.5, 0.39), 0.15, W, (180.0, 450.0)),
            Shape::Line((0.5, 0.54), (0.5, 0.6), W),
            Shape::Disc((0.5, 0.75), 0.055),
        ],
        Icon::Gear => {
            cut.push(Shape::Disc((0.5, 0.5), 0.1));
            let mut all = vec![Shape::Disc((0.5, 0.5), 0.22)];
            for tooth in 0..8_u8 {
                let (sin, cos) = (f32::from(tooth) * 45.0).to_radians().sin_cos();
                let at = |far: f32| (far.mul_add(cos, 0.5), far.mul_add(sin, 0.5));
                all.push(Shape::Line(at(0.18), at(0.3), 0.1));
            }
            all
        }
        Icon::Shuffle => {
            let mut all = path(W, &[(0.2, 0.34), (0.35, 0.34), (0.6, 0.66), (0.7, 0.66)]);
            all.extend(path(
                W,
                &[(0.2, 0.66), (0.35, 0.66), (0.6, 0.34), (0.7, 0.34)],
            ));
            all.push(triangle((0.68, 0.22), (0.68, 0.46), (0.84, 0.34)));
            all.push(triangle((0.68, 0.54), (0.68, 0.78), (0.84, 0.66)));
            all
        }
        Icon::Repeat | Icon::RepeatOne => {
            let mut all = vec![
                Shape::Line((0.36, 0.32), (0.62, 0.32), W),
                Shape::Arc((0.62, 0.44), 0.12, W, (270.0, 360.0)),
                Shape::Line((0.74, 0.44), (0.74, 0.56), W),
                Shape::Arc((0.62, 0.56), 0.12, W, (0.0, 90.0)),
                Shape::Line((0.62, 0.68), (0.38, 0.68), W),
                Shape::Arc((0.38, 0.56), 0.12, W, (90.0, 180.0)),
                Shape::Line((0.26, 0.56), (0.26, 0.44), W),
                Shape::Arc((0.38, 0.44), 0.12, W, (180.0, 270.0)),
                triangle((0.58, 0.19), (0.58, 0.45), (0.75, 0.32)),
            ];
            if icon == Icon::RepeatOne {
                all.extend(path(0.06, &[(0.46, 0.46), (0.52, 0.42), (0.52, 0.59)]));
            }
            all
        }
        Icon::Previous => vec![
            Shape::Line((0.31, 0.31), (0.31, 0.69), W),
            triangle((0.72, 0.27), (0.72, 0.73), (0.35, 0.5)),
        ],
        Icon::Next => vec![
            Shape::Line((0.69, 0.31), (0.69, 0.69), W),
            triangle((0.28, 0.27), (0.28, 0.73), (0.65, 0.5)),
        ],
        Icon::Play => vec![triangle((0.38, 0.27), (0.38, 0.73), (0.76, 0.5))],
        Icon::Pause => vec![rect(0.34, 0.29, 0.45, 0.71), rect(0.55, 0.29, 0.66, 0.71)],
        // A microphone held at a slant, in outline as the app draws it: the round head with a
        // band across it, and a handle that narrows.
        Icon::Lyrics | Icon::Sing => {
            const LINE: f32 = 0.06;
            let mut all = vec![Shape::Arc((0.61, 0.39), 0.14, LINE, (0.0, 360.0))];
            all.extend(path(
                LINE,
                &[(0.51, 0.29), (0.27, 0.66), (0.34, 0.73), (0.71, 0.49)],
            ));
            all.push(Shape::Line((0.51, 0.29), (0.71, 0.49), LINE));
            all
        }
        Icon::Artist => vec![
            Shape::Disc((0.5, 0.36), 0.14),
            Shape::Arc((0.5, 0.8), 0.23, W, (180.0, 360.0)),
        ],
        Icon::Full | Icon::CardFull => {
            let mut all = Vec::new();
            for (x, y) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75_f32)] {
                let toward = |from: f32| if from < 0.5 { from + 0.17 } else { from - 0.17 };
                all.extend(path(W, &[(toward(x), y), (x, y), (x, toward(y))]));
            }
            all
        }
        Icon::CardExpand => {
            let mut all = path(W, &[(0.57, 0.24), (0.76, 0.24), (0.76, 0.43)]);
            all.extend(path(W, &[(0.43, 0.76), (0.24, 0.76), (0.24, 0.57)]));
            all.push(Shape::Line((0.74, 0.26), (0.58, 0.42), W));
            all.push(Shape::Line((0.26, 0.74), (0.42, 0.58), W));
            all
        }
        Icon::Shrink => {
            let mut all = path(W, &[(0.58, 0.23), (0.58, 0.42), (0.77, 0.42)]);
            all.extend(path(W, &[(0.42, 0.77), (0.42, 0.58), (0.23, 0.58)]));
            all.push(Shape::Line((0.6, 0.4), (0.76, 0.24), W));
            all.push(Shape::Line((0.4, 0.6), (0.24, 0.76), W));
            all
        }
        Icon::Queue => vec![
            rect(0.24, 0.24, 0.76, 0.4),
            Shape::Line((0.27, 0.56), (0.73, 0.56), 0.07),
            Shape::Line((0.27, 0.72), (0.73, 0.72), 0.07),
        ],
        Icon::Devices => {
            let mut all = path(
                0.075,
                &[
                    (0.22, 0.27),
                    (0.78, 0.27),
                    (0.78, 0.62),
                    (0.22, 0.62),
                    (0.22, 0.27),
                ],
            );
            all.push(Shape::Line((0.5, 0.63), (0.5, 0.74), 0.075));
            all.push(Shape::Line((0.36, 0.76), (0.64, 0.76), 0.075));
            all
        }
        Icon::Volume => vec![
            Shape::Poly(vec![
                (0.18, 0.39),
                (0.32, 0.39),
                (0.49, 0.24),
                (0.49, 0.76),
                (0.32, 0.61),
                (0.18, 0.61),
            ]),
            Shape::Arc((0.49, 0.5), 0.15, 0.07, (-50.0, 50.0)),
            Shape::Arc((0.49, 0.5), 0.29, 0.07, (-50.0, 50.0)),
        ],
    };
    (drawn, cut)
}

/// `#rrggbb` as bytes. Black for anything else.
fn rgb(color: &str) -> [u8; 3] {
    let byte = |at| {
        color
            .get(at..at + 2)
            .and_then(|hex| u8::from_str_radix(hex, 16).ok())
    };
    [1, 3, 5].map(|at| byte(at).unwrap_or(0))
}

/// Where the picture that `what` describes is kept, and whether it is there.
fn kept(what: &str) -> (PathBuf, bool) {
    let digest = Sha256::digest(what.as_bytes());
    let name: String = digest.iter().take(8).fold(String::new(), |mut all, byte| {
        let _ = write!(all, "{byte:02x}");
        all
    });
    let path = store::path("art").join(format!("{name}.png"));
    let used = fs::metadata(&path).and_then(|file| file.modified()).ok();
    match used {
        // Marked as used, at most once a day, so that it isn't trimmed while it shows.
        Some(used) if older(used, DAY) => touch(&path),
        _ => {}
    }
    (path, used.is_some())
}

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// A picture that no pane has drawn for this long is removed.
const UNUSED: Duration = Duration::from_secs(30 * 24 * 60 * 60);

fn older(time: SystemTime, age: Duration) -> bool {
    time.elapsed().is_ok_and(|since| since > age)
}

fn touch(path: &PathBuf) {
    // If this fails, the picture is only made again some day.
    if let Ok(file) = fs::File::options().write(true).open(path) {
        let _ = file.set_modified(SystemTime::now());
    }
}

/// Removes the pictures that have gone unused, and what was left of one that was never finished.
fn trim() {
    let files = fs::read_dir(store::path("art")).into_iter().flatten();
    for file in files.flatten() {
        let used = file.metadata().and_then(|data| data.modified());
        if used.is_ok_and(|used| older(used, UNUSED)) {
            let _ = fs::remove_file(file.path());
        }
    }
}

/// Removes all that is kept, as some of it names what the account listens to.
pub(crate) fn forget() {
    let _ = fs::remove_dir_all(store::path("art"));
}

/// How many pixels wide the kept picture at `path` is.
fn width_of(path: &PathBuf) -> Option<usize> {
    let file = std::io::BufReader::new(fs::File::open(path).ok()?);
    let reader = png::Decoder::new(file).read_info().ok()?;
    usize::try_from(reader.info().width).ok()
}

/// Writes pixels of red, green, blue and alpha as a PNG, whole or not at all, as another process
/// may be reading.
pub(crate) fn save(path: &PathBuf, (width, height): (usize, usize), pixels: &[u8]) -> Option<()> {
    fs::create_dir_all(path.parent()?).ok()?;
    // A picture is being made, which is the time to make room. Not where one is only looked for,
    // as some can't be drawn and are looked for on every run.
    trim();
    let part = path.with_extension(format!("{}.part", std::process::id()));
    let file = fs::File::create(&part).ok()?;
    let size = (u32::try_from(width).ok()?, u32::try_from(height).ok()?);
    let mut encoder = png::Encoder::new(file, size.0, size.1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(pixels).ok()?;
    writer.finish().ok()?;
    fs::rename(part, path).ok()
}

/// An icon, ready to show.
pub(crate) struct Button {
    pub(crate) icon: Icon,
    pub(crate) ink: String,
    /// The color around it, or empty where what is behind shows through.
    pub(crate) ground: String,
    /// The color of a circle behind it.
    pub(crate) disc: Option<String>,
    /// A dot under it, for what is on.
    pub(crate) dot: bool,
}

/// The file of `button`, square.
pub(crate) fn button(button: &Button) -> Option<PathBuf> {
    let side = CELL.1 * 2;
    let Button {
        icon,
        ink,
        ground,
        disc,
        dot,
    } = button;
    let (path, there) = kept(&format!("9 {icon:?} {ink} {ground} {disc:?} {dot}"));
    if there {
        return Some(path);
    }
    let (mut drawn, cut) = shapes(*icon);
    if *dot {
        drawn.push(Shape::Disc((0.5, 0.92), 0.05));
    }
    let clear = ground.is_empty();
    let (ink, ground) = (rgb(ink), rgb(ground));
    let disc = disc.as_deref().map(rgb);
    // Without a circle around it, an icon may be larger. A cover's fills more of its square.
    let scale = match (icon, disc) {
        (Icon::DjCover, _) => 1.15,
        (Icon::Dj, Some(_)) => 0.93,
        (Icon::Dj, None) => 1.05,
        (Icon::CardFull | Icon::CardExpand, _) => 0.68,
        (_, Some(_)) | (Icon::Back | Icon::Forward, None) => 0.72,
        (_, None) => 0.86,
    };
    // The icons beside the volume sit lower, level with its line, which is on their second row.
    let low = matches!(
        icon,
        Icon::Lyrics | Icon::Queue | Icon::Devices | Icon::Volume | Icon::Dj
    );
    let drop = if low { 0.2 } else { 0.0 };
    // Inside the picture, which fills the bar, so that they don't touch its edges.
    let back = match icon {
        Icon::DjCover => rounded(0.08),
        // Down with its icon, and small enough to stay whole there.
        Icon::Dj => vec![Shape::Disc((0.5, 0.5 + drop), 0.3)],
        _ => vec![Shape::Disc((0.5, 0.5), 0.41)],
    };
    let mut pixels = Vec::with_capacity(side * side * 4);
    let points = SAMPLES * side;
    #[allow(clippy::cast_precision_loss)] // A picture is a few hundred pixels wide.
    let place = |pixel: usize, sample: usize| {
        (pixel * SAMPLES + sample) as f32 / points as f32 + 0.5 / points as f32
    };
    for y in 0..side {
        for x in 0..side {
            let mut sum = [0_usize; 3];
            let mut covered = 0;
            for down in 0..SAMPLES {
                for across in 0..SAMPLES {
                    let at = (place(x, across), place(y, down));
                    let near = (
                        0.5 + (at.0 - 0.5) / scale,
                        0.5 + (at.1 - drop - 0.5) / scale,
                    );
                    let color = if drawn.iter().any(|shape| shape.has(near))
                        && !cut.iter().any(|shape| shape.has(near))
                    {
                        Some(ink)
                    } else {
                        disc.filter(|_| back.iter().any(|shape| shape.has(at)))
                            .or_else(|| (!clear).then_some(ground))
                    };
                    let Some(color) = color else {
                        continue;
                    };
                    covered += 1;
                    for (total, part) in sum.iter_mut().zip(color) {
                        *total += usize::from(part);
                    }
                }
            }
            let byte = |total: usize| u8::try_from(total).unwrap_or(255);
            let mean = sum.map(|total| byte(total / covered.max(1)));
            pixels.extend_from_slice(&mean);
            pixels.push(byte(covered * 255 / (SAMPLES * SAMPLES)));
        }
    }
    save(&path, (side, side), &pixels)?;
    Some(path)
}

/// The bold fonts of the systems, the first that is there being used.
const FONTS: [&str; 5] = [
    "C:/Windows/Fonts/segoeuib.ttf",
    "C:/Windows/Fonts/arialbd.ttf",
    "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
];

/// The bold font of the system, if it has all the letters of `text`.
fn font(text: &str) -> Option<FontVec> {
    let found = FONTS.iter().find(|path| fs::metadata(path).is_ok())?;
    // Reads each letter when it is drawn: reading them all at once takes some 19 MB.
    let font = FontVec::try_from_vec(fs::read(found).ok()?).ok()?;
    let has_all = text
        .chars()
        .all(|letter| letter == ' ' || font.glyph_id(letter).0 != 0);
    (has_all && !text.trim().is_empty()).then_some(font)
}

/// The scale at which `size` pixels make an em, which is how sizes are meant here.
fn scale(font: &FontVec, size: f32) -> PxScale {
    let em = font.units_per_em().unwrap_or(1000.0);
    PxScale::from(size * font.height_unscaled() / em)
}

/// How wide `text` is at `size`, in pixels.
fn advance(font: &FontVec, text: &str, size: f32) -> f32 {
    let sized = font.as_scaled(scale(font, size));
    let letters = text.chars();
    letters
        .map(|letter| sized.h_advance(font.glyph_id(letter)))
        .sum()
}

/// How much of each pixel of a picture the letters cover, from column `left`, on `baseline`.
fn letters(
    font: &FontVec,
    (text, size): (&str, f32),
    (wide, height): (usize, usize),
    (left, baseline): (f32, i64),
) -> Vec<u8> {
    let mut all = vec![0; wide * height];
    let scale = scale(font, size);
    let sized = font.as_scaled(scale);
    let mut pen = left;
    for letter in text.chars() {
        let id = font.glyph_id(letter);
        #[allow(clippy::cast_precision_loss)]
        let glyph = id.with_scale_and_position(scale, point(pen.round(), baseline as f32));
        pen += sized.h_advance(id);
        // A space has no shape.
        let Some(shape) = font.outline_glyph(glyph) else {
            continue;
        };
        let corner = shape.px_bounds().min;
        shape.draw(|across, down, cover| {
            #[allow(clippy::cast_possible_truncation)]
            let (x, y) = (
                corner.x as i64 + i64::from(across),
                corner.y as i64 + i64::from(down),
            );
            let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else {
                return;
            };
            if x < wide && y < height {
                let pixel = &mut all[y * wide + x];
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let alpha = (cover.clamp(0.0, 1.0) * 255.0).round() as u8;
                *pixel = (*pixel).max(alpha);
            }
        });
    }
    all
}

/// `text` in large letters, `rows` rows high and no wider than `room` columns: its file and the
/// columns it takes. `None` without a font that has all its letters, or where it doesn't fit.
pub(crate) fn name(text: &str, color: &str, (room, rows): (u16, u16)) -> Option<(PathBuf, u16)> {
    // The pane is drawn by a new program each time, and reading a system font is most of what
    // that costs: look for the picture first.
    let (path, there) = kept(&format!("name 1 {text} {color} {rows}"));
    if there {
        let columns = u16::try_from(width_of(&path)? / CELL.0).ok()?;
        return (columns <= room).then_some((path, columns));
    }
    let font = font(text)?;
    let height = CELL.1 * usize::from(rows);
    #[allow(clippy::cast_precision_loss)]
    let size = height as f32 * 0.78;
    let width = advance(&font, text, size);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let columns = u16::try_from((width.ceil() as usize + 4).div_ceil(CELL.0)).ok()?;
    if columns > room {
        return None;
    }
    let wide = usize::from(columns) * CELL.0;
    #[allow(clippy::cast_possible_truncation)]
    let baseline = (size * 0.98) as i64;
    let covered = letters(&font, (text, size), (wide, height), (0.0, baseline));
    let [red, green, blue] = rgb(color);
    // Clear around the letters, so that the color behind the page shows.
    let pixels: Vec<u8> = covered
        .iter()
        .flat_map(|&alpha| [red, green, blue, alpha])
        .collect();
    save(&path, (wide, height), &pixels)?;
    Some((path, columns))
}

/// The pixels of the PNG at `path`, its size and how many bytes each pixel has.
fn decoded(path: &std::path::Path) -> Option<(Vec<u8>, (usize, usize), usize)> {
    let file = std::io::BufReader::new(fs::File::open(path).ok()?);
    let mut decoder = png::Decoder::new(file);
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut read = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut read).ok()?;
    let size = (
        usize::try_from(info.width).ok()?,
        usize::try_from(info.height).ok()?,
    );
    read.truncate(info.buffer_size());
    Some((read, size, info.color_type.samples()))
}

/// The square picture at `from` with `says` written near its top left, for a picture shown `rows`
/// rows high. `of` tells one picture from another, so that it is written once. `None` without a
/// font or a picture to write on.
pub(crate) fn titled(from: &std::path::Path, of: &str, says: &str, rows: u16) -> Option<PathBuf> {
    let (path, stamp) = (store::path("about.png"), store::path("about.json"));
    let what = format!("2 {of} {says} {rows}");
    if path.exists() && store::read::<String>(&stamp).as_ref() == Some(&what) {
        return Some(path);
    }
    let font = font(says)?;
    let (read, (wide, height), channels) = decoded(from)?;
    // As high as a row of the text around it.
    let row = height / usize::from(rows.max(1));
    #[allow(clippy::cast_precision_loss)]
    let (size, margin) = (row as f32 * 0.95, row as f32);
    #[allow(clippy::cast_possible_truncation)]
    let baseline = (size * 1.75) as i64;
    let covered = letters(
        &font,
        (says, size),
        (wide, height),
        (margin * 0.5, baseline),
    );
    let mut pixels = Vec::with_capacity(wide * height * 4);
    for (at, pixel) in read.chunks_exact(channels).take(wide * height).enumerate() {
        // Darker towards the top, so that the letters show on a pale photo.
        #[allow(clippy::cast_precision_loss)]
        let light = ((at / wide) as f32 / (row * 4).max(1) as f32).mul_add(0.5, 0.5);
        let light = light.min(1.0);
        let letter = f32::from(covered[at]) / 255.0;
        for channel in 0..3 {
            let under = f32::from(pixel[if channels < 3 { 0 } else { channel }]) * light;
            let over = (255.0 - under).mul_add(letter, under);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            pixels.push(over.round() as u8);
        }
        pixels.push(255);
    }
    save(&path, (wide, height), &pixels)?;
    store::write(&stamp, &what).ok()?;
    Some(path)
}

/// A button with round ends, `rows` high and `columns` wide, that says `says` in its middle, with
/// clear pixels around it. `None` without a font that has all its letters.
pub(crate) fn chip(
    says: &str,
    [ink, fill]: [&str; 2],
    (columns, rows): (u16, u16),
) -> Option<PathBuf> {
    let (path, there) = kept(&format!("chip 2 {says} {ink} {fill} {columns} {rows}"));
    if there {
        return Some(path);
    }
    let font = font(says)?;
    let (wide, height) = (CELL.0 * usize::from(columns), CELL.1 * usize::from(rows));
    #[allow(clippy::cast_precision_loss)]
    let (across, tall) = (wide as f32, height as f32);
    // How much of its rows the button fills, and its letters. Of one row, nearly all.
    let (round, letter_high) = if rows > 1 { (0.38, 0.36) } else { (0.45, 0.6) };
    // Smaller where a long word would reach the round ends.
    let usual = tall * letter_high;
    let room = tall.mul_add(-0.6, across);
    let size = usual * (room / advance(&font, says, usual)).min(1.0);
    let left = (across - advance(&font, says, size)) / 2.0;
    #[allow(clippy::cast_possible_truncation)]
    let baseline = size.mul_add(0.34, tall * 0.5) as i64;
    let covered = letters(&font, (says, size), (wide, height), (left, baseline));
    let [ink, fill] = [ink, fill].map(rgb);
    // Short of the rows' edges, so that buttons one over another stay apart.
    let radius = tall * round;
    let mut pixels = Vec::with_capacity(wide * height * 4);
    for y in 0..height {
        for x in 0..wide {
            #[allow(clippy::cast_precision_loss)]
            let at = (x as f32 + 0.5, y as f32 + 0.5);
            let along = at.0.clamp(radius, (across - radius).max(radius));
            let far = (at.0 - along).hypot(at.1 - tall / 2.0);
            let inside = (radius - far + 0.5).clamp(0.0, 1.0);
            let letter = f32::from(covered[y * wide + x]) / 255.0;
            for channel in 0..3 {
                let from = f32::from(fill[channel]);
                let mixed = (f32::from(ink[channel]) - from).mul_add(letter, from);
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                pixels.push(mixed.round() as u8);
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            pixels.push((inside * 255.0).round() as u8);
        }
    }
    save(&path, (wide, height), &pixels)?;
    Some(path)
}

/// The cover that stands for Liked Songs, as the app has it: a white heart on a wash from blue to
/// pale green.
pub(crate) fn liked_cover(rows: u16) -> Option<PathBuf> {
    // A file for each size, as Rex shows one file at one size only.
    let (path, there) = kept(&format!("liked 2 {rows}"));
    if there {
        return Some(path);
    }
    let side = CELL.1 * usize::from(rows);
    let mut pixels = Vec::with_capacity(side * side * 4);
    for y in 0..side {
        for x in 0..side {
            #[allow(clippy::cast_precision_loss)]
            let at = (
                (x as f32 + 0.5) / side as f32,
                (y as f32 + 0.5) / side as f32,
            );
            // A heart: two circles, and straight sides from them to the point under them.
            let across = (at.0 - 0.5).abs();
            let lobe = (across - 0.075).hypot(at.1 - 0.44) < 0.085;
            let sides = match at.1 {
                // Out to where the sides leave the circles, then in to the point.
                y if (0.44..0.499).contains(&y) => (y - 0.44).mul_add(1.034, 0.075),
                y if (0.499..0.64).contains(&y) => (0.64 - y) * 0.965,
                _ => 0.0,
            };
            let heart = lobe || across < sides;
            let down = f32::midpoint(at.0, at.1);
            for (from, to) in [(69.0, 196.0), (10.0, 239.0), (245.0, 217.0)] {
                let under: f32 = f32::mul_add(to - from, down, from);
                let over = if heart { 255.0 } else { under };
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                pixels.push(over.round() as u8);
            }
            pixels.push(255);
        }
    }
    save(&path, (side, side), &pixels)?;
    Some(path)
}

/// A box with round ends that says `says` halfway down it, after a magnifying glass: the search
/// box, in colors of ink, fill and what is around it.
pub(crate) fn pill(says: &str, colors: [&str; 3], size: (u16, u16)) -> Option<PathBuf> {
    part_of_pill(Part::Whole, says, colors, size)
}

/// One end of such a box while its list is open under it: open towards the other end, with words
/// typed between the two on cells, so that no picture is made for every key, and square at the
/// bottom, which runs into the list.
pub(crate) fn pill_end(left: bool, colors: [&str; 3], size: (u16, u16)) -> Option<PathBuf> {
    let part = if left { Part::Left } else { Part::Right };
    part_of_pill(part, "", colors, size)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Whole,
    Left,
    Right,
}

fn part_of_pill(
    part: Part,
    says: &str,
    colors: [&str; 3],
    (columns, rows): (u16, u16),
) -> Option<PathBuf> {
    let [ink, fill, ground] = colors;
    let (path, there) = kept(&format!(
        "pill 3 {part:?} {says} {ink} {fill} {ground} {columns} {rows}"
    ));
    if there {
        return Some(path);
    }
    let (wide, height) = (CELL.0 * usize::from(columns), CELL.1 * usize::from(rows));
    #[allow(clippy::cast_precision_loss)]
    let (across, tall) = (wide as f32, height as f32);
    let size = tall * 0.38;
    #[allow(clippy::cast_possible_truncation)]
    let baseline = size.mul_add(0.34, tall * 0.5) as i64;
    let covered = if part == Part::Whole {
        letters(
            &font(says)?,
            (says, size),
            (wide, height),
            (tall * 1.05, baseline),
        )
    } else {
        vec![0; wide * height]
    };
    // In units of the height.
    let glass = [
        Shape::Arc((0.6, 0.47), 0.13, 0.055, (0.0, 360.0)),
        Shape::Line((0.69, 0.56), (0.79, 0.67), 0.06),
    ];
    let [ink, fill, ground] = [ink, fill, ground].map(rgb);
    // As high as the cells that lie between two ends.
    let radius = tall * 0.5;
    // Where the line down the middle of the box starts and ends. An open end has none.
    let from = if part == Part::Right { -across } else { radius };
    let to = if part == Part::Left {
        across * 2.0
    } else {
        across - radius
    };
    let mut pixels = Vec::with_capacity(wide * height * 4);
    for y in 0..height {
        for x in 0..wide {
            #[allow(clippy::cast_precision_loss)]
            let at = (x as f32 + 0.5, y as f32 + 0.5);
            // How far the pixel is from the line down the middle of the box.
            let along = at.0.clamp(from, to.max(from));
            // The sides of an end run straight down from the middle, into the list.
            let down = if part != Part::Whole && at.1 > tall / 2.0 {
                0.0
            } else {
                at.1 - tall / 2.0
            };
            let far = (at.0 - along).hypot(down);
            let inside = (radius - far + 0.5).clamp(0.0, 1.0);
            // In an end the words are on the lower row, and the glass is level with them.
            let low = if part == Part::Whole { 0.0 } else { 0.23 };
            let lens = part != Part::Right
                && glass
                    .iter()
                    .any(|shape| shape.has((at.0 / tall, at.1 / tall - low)));
            let letter = if lens {
                1.0
            } else {
                f32::from(covered[y * wide + x]) / 255.0
            };
            for channel in 0..3 {
                let mix = |from: u8, to: u8, part: f32| {
                    (f32::from(to) - f32::from(from)).mul_add(part, f32::from(from))
                };
                let under = mix(ground[channel], fill[channel], inside);
                let over = (f32::from(ink[channel]) - under).mul_add(letter, under);
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                pixels.push(over.round() as u8);
            }
            pixels.push(255);
        }
    }
    save(&path, (wide, height), &pixels)?;
    Some(path)
}

/// Where a picture goes and how many cells it takes.
pub(crate) struct Place {
    pub(crate) x: u16,
    pub(crate) y: u16,
    pub(crate) columns: u16,
    pub(crate) rows: u16,
}

/// Marks the place for the Lua, over `says`, which shows in the middle row until the picture does.
/// `behind` is the color around a picture that has clear parts.
pub(crate) fn show(
    frame: &mut Frame,
    place: &Place,
    path: &std::path::Path,
    behind: Option<&str>,
    (says, style): (&str, Style),
) {
    let Place {
        x,
        y,
        columns,
        rows,
    } = *place;
    let behind = behind.unwrap_or("-");
    let marker = format!("{MARKER} {rows} {columns} {behind} {}", path.display());
    frame.print(x, y, vec![Span::raw(marker)]);
    // One line for each row, as the Lua leaves out that many once the picture is up.
    for row in 0..rows {
        let room = usize::from(columns);
        let text = if row == rows / 2 { says } else { "" };
        frame.print_styled(x, y + row, format!("{text:^room$.room$}"), style.clone());
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::testing;

    #[test]
    fn pictures_that_go_unused_are_removed() {
        let (used, unused) = (kept("one").0, kept("two").0);
        let part = used.with_extension("7.part");
        let aged = |path: &PathBuf, days: u32| {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            if !path.exists() {
                fs::write(path, "png").unwrap();
            }
            let file = fs::File::options().write(true).open(path).unwrap();
            file.set_modified(SystemTime::now() - DAY * days).unwrap();
        };
        aged(&used, 40);
        aged(&unused, 40);
        aged(&part, 40);
        // Drawn again, so it counts as used from now.
        assert!(kept("one").1);
        // Another is made.
        assert!(save(&kept("three").0, (1, 1), &[0; 4]).is_some());
        assert!(used.exists() && !unused.exists() && !part.exists());
        forget();
        assert!(!used.exists());
    }

    fn pixel(path: &PathBuf, x: usize, y: usize) -> [u8; 4] {
        let decoder = png::Decoder::new(std::io::BufReader::new(fs::File::open(path).unwrap()));
        let mut reader = decoder.read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut pixels).unwrap();
        let at = (y * info.width as usize + x) * 4;
        [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]]
    }

    #[test]
    fn a_title_is_written_on_a_picture_once() {
        testing::login();
        let from = store::path("plain.png");
        assert!(save(&from, (64, 64), &[200; 64 * 64 * 4]).is_some());
        let Some(path) = titled(&from, "one", "About", 4) else {
            assert!(font("About").is_none());
            return;
        };
        // Darkened at the top, as it was at the bottom, and written on in white.
        assert_eq!(pixel(&path, 0, 0), [100, 100, 100, 255]);
        assert_eq!(pixel(&path, 0, 63)[3], 255);
        assert!(pixel(&path, 0, 63)[0] > 100);
        let white = (0..64).any(|x| (0..40).any(|y| pixel(&path, x, y)[0] == 255));
        assert!(white);
        assert!(fs::remove_file(&from).is_ok());
        assert_eq!(titled(&from, "one", "About", 4), Some(path));
        assert_eq!(titled(&from, "two", "About", 4), None);
    }

    #[test]
    fn the_ends_of_a_box_are_open_towards_each_other() {
        testing::login();
        let colors = ["#ffffff", "#222222", "#000000"];
        let (Some(left), Some(right)) = (
            pill_end(true, colors, (5, 2)),
            pill_end(false, colors, (3, 2)),
        ) else {
            panic!("no picture");
        };
        let (wide, high) = (CELL.0, CELL.1 * 2);
        // Round at the top, square at the bottom and filled to the edge inside.
        assert_eq!(pixel(&left, 0, 0), [0, 0, 0, 255]);
        assert_eq!(pixel(&left, 0, high - 1), [34, 34, 34, 255]);
        assert_eq!(pixel(&right, wide * 3 - 1, high - 1), [34, 34, 34, 255]);
        assert_eq!(pixel(&left, wide * 5 - 1, 1), [34, 34, 34, 255]);
        assert_eq!(pixel(&right, 0, high - 2), [34, 34, 34, 255]);
        assert_eq!(pixel(&right, wide * 3 - 1, 0), [0, 0, 0, 255]);
    }

    #[test]
    fn a_chip_is_round_and_clear_around() {
        testing::login();
        let Some(path) = chip("Albums", ["#ffffff", "#222222"], (8, 1)) else {
            panic!("no picture");
        };
        assert_eq!(pixel(&path, 0, 0)[3], 0);
        assert_eq!(pixel(&path, CELL.0 * 4, 4), [34, 34, 34, 255]);
    }

    #[test]
    fn a_kept_picture_needs_no_font() {
        testing::login();
        // No font has this letter, so only a look at the kept files can answer for it.
        let text = "\u{10fffd}";
        let (named, _) = kept(&format!("name 1 {text} #ffffff 2"));
        save(&named, (CELL.0 * 3, 1), &[0; CELL.0 * 3 * 4]).unwrap();
        assert_eq!(name(text, "#ffffff", (3, 2)), Some((named, 3)));
        assert_eq!(name(text, "#ffffff", (2, 2)), None);
        let (boxed, _) = kept(&format!("pill 3 Whole {text} #000000 #111111 #222222 9 2"));
        save(&boxed, (1, 1), &[0; 4]).unwrap();
        let colors = ["#000000", "#111111", "#222222"];
        assert_eq!(pill(text, colors, (9, 2)), Some(boxed));
    }

    #[test]
    fn the_dj_sits_with_the_icons_beside_the_volume() {
        testing::login();
        let draw = |icon| {
            let what = Button {
                icon,
                ink: "#ffffff".to_owned(),
                ground: "#000000".to_owned(),
                disc: Some("#333333".to_owned()),
                dot: false,
            };
            button(&what).unwrap()
        };
        let lit = draw(Icon::Dj);
        // Its circle is about the line that the others are on, and whole above the bottom.
        assert_eq!(pixel(&lit, 18, 56), [51, 51, 51, 255]);
        assert_eq!(pixel(&lit, 40, 20), [0, 0, 0, 255]);
        // The cover's square reaches the middle of each edge, its corners rounded off.
        let cover = draw(Icon::DjCover);
        assert_eq!(pixel(&cover, 0, 40), [51, 51, 51, 255]);
        assert_eq!(pixel(&cover, 0, 0), [0, 0, 0, 255]);
    }

    #[test]
    fn every_icon_is_drawn_on_its_circle() {
        testing::login();
        let icons = [
            Icon::Back,
            Icon::Forward,
            Icon::Home,
            Icon::Note,
            Icon::Heart,
            Icon::HeartOff,
            Icon::More,
            Icon::Help,
            Icon::Gear,
            Icon::Shuffle,
            Icon::Repeat,
            Icon::RepeatOne,
            Icon::Previous,
            Icon::Play,
            Icon::Pause,
            Icon::Next,
            Icon::Lyrics,
            Icon::Queue,
            Icon::Devices,
            Icon::Volume,
        ];
        for icon in icons {
            let what = Button {
                icon,
                ink: "#ffffff".to_owned(),
                ground: "#000000".to_owned(),
                disc: Some("#333333".to_owned()),
                dot: icon == Icon::Shuffle,
            };
            let path = button(&what).unwrap();
            // Outside the circle, and inside it beside the icon.
            assert_eq!(pixel(&path, 0, 0), [0, 0, 0, 255], "{icon:?}");
            assert_eq!(pixel(&path, 10, 40), [51, 51, 51, 255], "{icon:?}");
            let (drawn, _) = shapes(icon);
            assert!(!drawn.is_empty());
            // The kept one is used again.
            assert_eq!(button(&what), Some(path));
            let through = Button {
                ground: String::new(),
                ..what
            };
            assert_eq!(pixel(&button(&through).unwrap(), 0, 0)[3], 0);
        }
    }

    #[test]
    fn a_name_is_drawn_where_there_is_a_font_and_room() {
        testing::login();
        if !FONTS.iter().any(|path| fs::metadata(path).is_ok()) {
            assert!(name("Band", "#ffffff", (80, 4)).is_none());
            return;
        }
        let (path, columns) = name("The Band", "#ffffff", (80, 4)).unwrap();
        assert!(columns > 8 && columns <= 80, "{columns}");
        assert_eq!(pixel(&path, 0, 0)[3], 0);
        assert_eq!(name("The Band", "#ffffff", (80, 4)), Some((path, columns)));
        assert!(name("The Band", "#ffffff", (3, 4)).is_none());
        assert!(name(" ", "#ffffff", (80, 4)).is_none());
        // A letter that the font lacks.
        assert!(name("\u{10ffff}", "#ffffff", (80, 4)).is_none());
    }

    #[test]
    fn the_search_box_has_round_ends() {
        testing::login();
        let colors = ["#ffffff", "#333333", "#000000"];
        match pill("Search", colors, (20, 2)) {
            Some(path) => {
                // Around its corner, and inside it.
                assert_eq!(pixel(&path, 0, 0), [0, 0, 0, 255]);
                assert_eq!(pixel(&path, 200, 5), [51, 51, 51, 255]);
                assert_eq!(pill("Search", colors, (20, 2)), Some(path));
            }
            None => assert!(font("Search").is_none()),
        }
    }

    #[test]
    fn a_picture_is_marked_over_what_stands_for_it() {
        let mut frame = Frame::new(20, 5);
        let place = Place {
            x: 2,
            y: 1,
            columns: 6,
            rows: 3,
        };
        show(
            &mut frame,
            &place,
            std::path::Path::new("a.png"),
            None,
            ("▸", Style::plain()),
        );
        let lines: Vec<_> = frame.ops.iter().map(testing::text_of).collect();
        assert_eq!(
            lines,
            ["\u{1}art 3 6 - a.png", "      ", "  ▸   ", "      "]
        );
    }
}
