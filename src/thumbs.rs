//! The small covers beside songs: four cells wide and two rows tall, drawn with characters like the
//! big cover, and marked so that the block's Lua can show the picture in their place (see
//! `install`).
//!
//! Only those on screen are downloaded, each once, by a background process. They are kept in
//! `thumbs.json`, with their colors, and as PNG files for Rex to show. The oldest go first. One
//! file for all the colors means one read for each event, however many rows show.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{
    cover,
    picture::Picture,
    store::{self, Lock},
};
use rexkit_block::{Frame, Span, Style};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fmt::Write,
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Mutex, PoisonError,
    },
    thread,
};

/// Covers got at the same time. A screen has about a dozen, and each is small. Tests fake the
/// network and the folder per thread, so there all is done on the caller's.
pub(crate) const AT_ONCE: usize = if cfg!(test) { 1 } else { 4 };
/// The most kept, some 80 MB. A long list such as Liked Songs has hundreds of covers, and with
/// fewer, scrolling through it would get and write them over and over.
const KEPT: usize = 1000;
pub(crate) const COLUMNS: u16 = 4;
pub(crate) const ROWS: u16 = 2;
/// Pixels along a side: one for each column, and two for each row.
const SIDE: usize = COLUMNS as usize;
/// Six hex digits for each pixel.
const COLORS: usize = SIDE * SIDE * 6;
/// The pixels along a side of the picture beside a row, and of the one on a card. Each is a file of
/// its own, as the Lua keeps one size for each.
const ROW_PIXELS: usize = 64;
const CARD_PIXELS: usize = 160;
/// How the marker starts. No text from Spotify has control characters.
pub(crate) const MARKER: &str = "\u{1}thumb";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Thumb {
    key: String,
    /// Each pixel as `rrggbb`, row by row from the top left.
    colors: String,
    /// Whether there is a PNG file of it.
    png: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Thumbs {
    /// The oldest first.
    kept: Vec<Thumb>,
    /// Asked for and not kept: on their way, or failed. Not asked again for the same list.
    asked: HashSet<String>,
    /// The list that `asked` is about.
    list: String,
}

fn png_path(key: &str) -> PathBuf {
    store::path("thumbs").join(format!("{key}.png"))
}

fn card_path(key: &str) -> PathBuf {
    store::path("thumbs").join(format!("{key}.card.png"))
}

/// The card's picture again, as the Lua keeps one size for each file.
fn bar_path(key: &str) -> PathBuf {
    store::path("thumbs").join(format!("{key}.bar.png"))
}

fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::copy(from, to).map(drop)
}

impl Thumbs {
    pub(crate) fn load() -> Self {
        store::load("thumbs.json").unwrap_or_default()
    }

    /// Changes the saved index, while no other process does.
    fn update(change: impl FnOnce(&mut Self)) -> Self {
        let _lock = Lock::brief("thumbs.lock");
        let mut thumbs = Self::load();
        change(&mut thumbs);
        let _ = store::save("thumbs.json", &thumbs);
        thumbs
    }

    fn get(&self, key: &str) -> Option<&Thumb> {
        let kept = self.kept.iter().find(|thumb| thumb.key == key);
        kept.filter(|thumb| thumb.colors.len() == COLORS && thumb.colors.is_ascii())
    }

    /// Whether nothing more is to be got of this one.
    fn complete(&self, key: &str, pictures: bool) -> bool {
        // Those kept before cards had pictures of their own are got again.
        let both = |thumb: &Thumb| thumb.png && card_path(key).exists();
        self.get(key).is_some_and(|thumb| !pictures || both(thumb))
    }

    /// Those of `urls` to ask for, while `list` is on screen.
    pub(crate) fn missing<'a>(&self, list: &str, urls: &[&'a str], pictures: bool) -> Vec<&'a str> {
        let mut seen = HashSet::new();
        urls.iter()
            .copied()
            .filter(|url| {
                let key = cover::key(url);
                cover::from_spotify(url)
                    && !self.complete(&key, pictures)
                    && !(self.list == list && self.asked.contains(&key))
                    && seen.insert(key)
            })
            .collect()
    }

    /// Notes that `urls` are asked for, so that the next events don't ask too.
    pub(crate) fn ask(list: &str, urls: &[&str]) -> Self {
        Self::update(|thumbs| {
            if thumbs.list != list {
                list.clone_into(&mut thumbs.list);
                thumbs.asked.clear();
            }
            thumbs.asked.extend(urls.iter().map(|url| cover::key(url)));
        })
    }

    /// The few colors that stand for the cover of `url`, as bytes. Empty if it isn't kept.
    pub(crate) fn rgb(&self, url: &str) -> Vec<u8> {
        let thumb = self.get(&cover::key(url)).filter(|_| !url.is_empty());
        let colors = thumb.map_or("", |thumb| thumb.colors.as_str());
        let byte = |at: usize| u8::from_str_radix(colors.get(at..at + 2)?, 16).ok();
        (0..colors.len()).step_by(2).filter_map(byte).collect()
    }

    /// Draws the cover of `url` as large as a card has it: `columns` cells wide and half as many
    /// rows. `false` if it isn't kept.
    pub(crate) fn draw_card(
        &self,
        frame: &mut Frame,
        (x, y): (u16, u16),
        columns: u16,
        url: &str,
        pictures: bool,
    ) -> bool {
        let key = cover::key(url);
        let Some(thumb) = self.get(&key).filter(|_| !url.is_empty()) else {
            return false;
        };
        let rows = columns / 2;
        let path = card_path(&key);
        if pictures && thumb.png && path.exists() {
            let marker = format!("{MARKER} {rows} {columns} {}", path.display());
            frame.print(x, y, vec![Span::raw(marker)]);
        }
        // Until the picture shows, its few colors in blocks.
        let color = |column: u16, pixel_row: u16| {
            let across = usize::from(column) * SIDE / usize::from(columns);
            let down = usize::from(pixel_row) * SIDE / usize::from(rows * 2);
            let at = (down * SIDE + across) * 6;
            format!("#{}", &thumb.colors[at..at + 6])
        };
        for row in 0..rows {
            let cells: Vec<_> = (0..columns)
                .map(|column| (color(column, row * 2), color(column, row * 2 + 1)))
                .collect();
            let spans: Vec<Span> = cells
                .chunk_by(|one, next| one == next)
                .map(|run| {
                    let (top, bottom) = run[0].clone();
                    Span::styled("▀".repeat(run.len()), Style::plain().fg(top).bg(bottom))
                })
                .collect();
            frame.print(x, y + row, spans);
        }
        true
    }

    /// The same for the bar, from a file of its own: the Lua keeps one size for each file, and the
    /// cover in the bar may show in another size above the list of its album.
    pub(crate) fn draw_bar(
        &self,
        frame: &mut Frame,
        at: (u16, u16),
        columns: u16,
        url: &str,
        pictures: bool,
    ) -> bool {
        let from = frame.ops.len();
        let drawn = self.draw_card(frame, at, columns, url, pictures);
        let key = cover::key(url);
        let (card, bar) = (card_path(&key), bar_path(&key));
        let marked = frame.ops[from..]
            .iter_mut()
            .filter_map(|op| op.spans.first_mut())
            .find(|span| span.text.starts_with(MARKER));
        if let Some(span) = marked {
            // The same bytes under a second name, so that they take the room only once. A copy
            // where the disk can't do that.
            let second = || std::fs::hard_link(&card, &bar).or_else(|_| copy(&card, &bar));
            if bar.exists() || second().is_ok() {
                span.text = span
                    .text
                    .replace(&*card.to_string_lossy(), &bar.to_string_lossy());
            }
        }
        drawn
    }

    /// Draws the small cover of `url`, if it is kept. With `pictures`, marks its place for the Lua.
    pub(crate) fn draw(
        &self,
        frame: &mut Frame,
        x: u16,
        y: u16,
        url: &str,
        pictures: bool,
    ) -> bool {
        if url.is_empty() {
            return false;
        }
        let key = cover::key(url);
        let Some(thumb) = self.get(&key) else {
            return false;
        };
        if pictures && thumb.png {
            let path = png_path(&key);
            let marker = format!("{MARKER} {ROWS} {COLUMNS} {}", path.display());
            frame.print(x, y, vec![Span::raw(marker)]);
        }
        let color = |pixel: usize| format!("#{}", &thumb.colors[pixel * 6..pixel * 6 + 6]);
        for row in 0..usize::from(ROWS) {
            let cells: Vec<_> = (0..SIDE)
                .map(|column| {
                    let top = row * 2 * SIDE + column;
                    (color(top), color(top + SIDE))
                })
                .collect();
            // Cells of the same colors go as one span, which makes the reply to Rex smaller.
            let spans: Vec<Span> = cells
                .chunk_by(|one, next| one == next)
                .map(|run| {
                    let (top, bottom) = run[0].clone();
                    Span::styled("▀".repeat(run.len()), Style::plain().fg(top).bg(bottom))
                })
                .collect();
            // There are only two rows.
            frame.print(x, y + u16::from(row > 0), spans);
        }
        true
    }
}

/// Gets each of `urls` that isn't kept. This is the background process's work.
pub(crate) fn fetch(urls: &[&str]) {
    let pictures = cover::pictures();
    // The index is long, so it is written for several covers at once. Few enough that they still
    // show as they come.
    let made = Mutex::new(Vec::new());
    each_at_once(urls, AT_ONCE, |url| {
        let key = cover::key(url);
        // Read anew for each, as another process may have got it since.
        let got = (!Thumbs::load().complete(&key, pictures))
            .then(|| cover::download(url))
            .flatten()
            .and_then(|jpeg| Picture::decode(&jpeg));
        if let Some(picture) = got {
            let thumb = make(key, &picture, pictures);
            let mut made = made.lock().unwrap_or_else(PoisonError::into_inner);
            made.push(thumb);
            if made.len() >= AT_ONCE {
                add(std::mem::take(&mut *made), pictures);
            }
        }
    });
    add(
        made.into_inner().unwrap_or_else(PoisonError::into_inner),
        pictures,
    );
}

/// Does `work` for each of `items`, `workers` at a time, the caller being one of them. They are
/// taken in order, so those that show first are got first.
fn each_at_once<T: Sync>(items: &[T], workers: usize, work: impl Fn(&T) + Sync) {
    let next = AtomicUsize::new(0);
    let worker = || {
        while let Some(item) = items.get(next.fetch_add(1, Ordering::Relaxed)) {
            work(item);
        }
    };
    thread::scope(|scope| {
        for _ in 1..workers.min(items.len()) {
            // Where no thread can be had, the others do its share.
            let _ = thread::Builder::new().spawn_scoped(scope, worker);
        }
        worker();
    });
}

#[cfg(test)]
fn keep(key: String, picture: &Picture, pictures: bool) {
    add(vec![make(key, picture, pictures)], pictures);
}

/// Writes the pictures of a cover. It is kept once it is in the index.
fn make(key: String, picture: &Picture, pictures: bool) -> Thumb {
    let mut colors = String::with_capacity(COLORS);
    for byte in picture.resized(SIDE, SIDE) {
        let _ = write!(colors, "{byte:02x}");
    }
    // Before the index, which says that it is there.
    let write = |path: PathBuf, side: usize| {
        picture
            .within(side)
            .png()
            .is_some_and(|png| store::write_bytes(&path, &png).is_ok())
    };
    let png = pictures && write(png_path(&key), ROW_PIXELS) && write(card_path(&key), CARD_PIXELS);
    Thumb { key, colors, png }
}

/// Puts `new` in the index, and takes out the oldest where there are too many.
fn add(new: Vec<Thumb>, pictures: bool) {
    if new.is_empty() {
        return;
    }
    Thumbs::update(|thumbs| {
        for thumb in new {
            thumbs.kept.retain(|old| old.key != thumb.key);
            // What didn't get its picture stays asked for, or it would be got again and again.
            if thumb.png || !pictures {
                thumbs.asked.remove(&thumb.key);
            }
            thumbs.kept.push(thumb);
        }
        let over = thumbs.kept.len().saturating_sub(KEPT);
        for old in thumbs.kept.drain(..over) {
            let _ = fs::remove_file(png_path(&old.key));
            let _ = fs::remove_file(card_path(&old.key));
            let _ = fs::remove_file(bar_path(&old.key));
        }
    });
}

/// Removes all that is kept.
pub(crate) fn forget() {
    let _ = fs::remove_file(store::path("thumbs.json"));
    let _ = fs::remove_dir_all(store::path("thumbs"));
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::testing;
    use image::{codecs::jpeg::JpegEncoder, Rgb, RgbImage};

    const URL: &str = "https://i.scdn.co/image/ab12";

    pub(crate) fn url(number: usize) -> String {
        format!("{URL}{number}")
    }

    /// Keeps a small cover for `url`, red above and blue below.
    pub(crate) fn kept(url: &str, pictures: bool) {
        let half = RgbImage::from_fn(64, 64, |_, y| {
            Rgb(if y < 32 { [255, 0, 0] } else { [0, 0, 255] })
        });
        let mut jpeg = Vec::new();
        assert!(half.write_with_encoder(JpegEncoder::new(&mut jpeg)).is_ok());
        let picture = Picture::decode(&jpeg);
        assert!(picture.is_some());
        if let Some(picture) = picture {
            keep(cover::key(url), &picture, pictures);
        }
    }

    fn drawn(url: &str, pictures: bool) -> (bool, Frame) {
        let mut frame = Frame::new(80, 24);
        let done = Thumbs::load().draw(&mut frame, 3, 5, url, pictures);
        (done, frame)
    }

    #[test]
    fn draws_two_rows_and_marks_them_only_for_pictures() {
        assert!(!drawn(URL, true).0 && !drawn("", true).0);
        kept(URL, true);
        let (done, frame) = drawn(URL, true);
        assert!(done);
        let path = png_path("ab12");
        assert_eq!(
            frame.ops[0].spans[0].text,
            format!("\u{1}thumb 2 4 {}", path.display())
        );
        assert_eq!(
            frame.ops.iter().map(|op| (op.x, op.y)).collect::<Vec<_>>(),
            [(3, 5), (3, 5), (3, 6)]
        );
        // One color all the way across is one span.
        assert_eq!(frame.ops[1].spans[0].text, "▀▀▀▀");
        // The picture is as it was.
        let png = image::open(path).map(|png| (png.width(), png.height()));
        assert_eq!(png.ok(), Some((64, 64)));
        assert_eq!(drawn(URL, false).1.ops.len(), 2);
    }

    #[test]
    fn asks_once_until_the_list_changes() {
        let urls = [URL, URL, "https://example.com/a", ""];
        let missing = |list: &str| Thumbs::load().missing(list, &urls, true).len();
        assert_eq!(missing("a"), 1);
        Thumbs::ask("a", &[URL]);
        assert_eq!((missing("a"), missing("b")), (0, 1));
        Thumbs::ask("b", &[]);
        assert_eq!(missing("b"), 1);
    }

    #[test]
    fn gets_each_once_and_again_for_a_picture() {
        fetch(&["https://example.com/a"]);
        assert!(testing::requests().is_empty());
        // No network, then not a picture.
        fetch(&[URL]);
        testing::reply(200, "not a picture");
        fetch(&[URL]);
        assert_eq!(testing::requests().len(), 2);
        assert!(Thumbs::load().kept.is_empty());
        // Kept without a picture, which is enough only while pictures are off.
        kept(URL, false);
        assert!(cover::set_pictures(false).is_ok());
        fetch(&[URL]);
        assert_eq!(testing::requests().len(), 2);
        assert!(cover::set_pictures(true).is_ok());
        fetch(&[URL]);
        assert_eq!(testing::requests().len(), 3);
    }

    #[test]
    fn several_are_got_at_once_and_each_once() {
        // Each waits for the other three, so this ends only if four run together.
        let together = std::sync::Barrier::new(4);
        let done = std::sync::Mutex::new(Vec::new());
        each_at_once(&[0, 1, 2, 3, 4, 5, 6, 7], 4, |&item| {
            together.wait();
            if let Ok(mut done) = done.lock() {
                done.push(item);
            }
        });
        let mut done = done.into_inner().unwrap_or_default();
        done.sort_unstable();
        assert_eq!(done, [0, 1, 2, 3, 4, 5, 6, 7]);
    }

    #[test]
    fn keeps_no_more_than_fit_the_oldest_going_first() {
        for number in 0..KEPT + 2 {
            kept(&url(number), number < 3);
            if number == 0 {
                assert!(std::fs::write(bar_path("ab120"), "png").is_ok());
            }
        }
        let thumbs = Thumbs::load();
        assert_eq!(thumbs.kept.len(), KEPT);
        assert!(thumbs.get("ab120").is_none() && thumbs.get("ab122").is_some());
        assert!(!png_path("ab121").exists() && png_path("ab122").exists());
        assert!(!bar_path("ab120").exists());
        forget();
        assert!(!png_path("ab122").exists() && Thumbs::load().kept.is_empty());
    }

    #[test]
    fn a_picture_that_cannot_be_saved_is_not_asked_for_again() {
        // A file where the folder should be.
        assert!(store::save("thumbs", &1).is_ok());
        Thumbs::ask("a", &[URL]);
        kept(URL, true);
        assert!(drawn(URL, true).0);
        assert_eq!(drawn(URL, true).1.ops.len(), 2);
        assert_eq!(Thumbs::load().missing("a", &[URL], true).len(), 0);
    }
}
