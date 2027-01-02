//! What opens right of the view in a wide pane, in place of what is playing, as in the app: the
//! queue, the songs played lately, the devices, and the quality of what the device plays.

use super::{accent, cells, layout::PANEL_FROM, list::TEXT_X, player::quality, Spotify};
use crate::{
    api::{self, Found, Source},
    settings::{self, Layout},
    soloist::Player,
    store::{self, now_ms},
    thumbs,
};
use rexkit_block::{widgets::truncate, Frame, MouseEvent, MouseKind, Style};
use serde::{Deserialize, Serialize};

/// The column that everything starts at, which leaves one empty beside the view.
const LEFT: u16 = 2;
/// Where a song's names start, after its cover.
const NAMES: u16 = LEFT + TEXT_X - 3;
/// The row of the tabs, or of the name, and the first that scrolls.
const HEAD: u16 = 1;
const ROWS_FROM: u16 = 3;
/// The most songs of the queue that are listed.
const NEXT: usize = 20;
/// The most songs that a click has played one after another.
const SENT: usize = 30;
const CLOSE: &str = " × ";
const QUEUE: &str = "Queue";
const RECENT: &str = "Recently played";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Drawer {
    Queue,
    Recent,
    Devices,
    /// What the device that plays is playing at.
    Quality,
}

/// The songs played lately or the devices, as last asked for, shared by panes.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct Kept {
    /// The song or device that it was asked at.
    after: String,
    loading: bool,
    rows: Vec<Found>,
    problem: Option<String>,
}

/// One file for each list, or panes that show different ones would ask over and over.
pub(crate) const fn file(of: Drawer) -> &'static str {
    match of {
        Drawer::Recent => "drawer-recent.json",
        _ => "drawer-devices.json",
    }
}

fn kept(of: Drawer) -> Kept {
    store::load(file(of)).unwrap_or_default()
}

/// Asks Spotify for what the drawer lists. Runs in the background.
pub(crate) fn fetch(of: &str) {
    let (of, source) = match of {
        "recent" => (Drawer::Recent, Source::Recent),
        _ => (Drawer::Devices, Source::Devices),
    };
    let answer = api::list(&source, 0);
    let mut kept = kept(of);
    kept.loading = false;
    match answer {
        Ok(page) => {
            kept.rows = page.rows;
            kept.problem = None;
        }
        Err(err) => kept.problem = Some(err.to_string()),
    }
    let _ = store::save(file(of), &kept);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hit {
    Close,
    Tab(Drawer),
    Next(usize),
    Recent(usize),
    Device(usize),
}

/// A part of the drawer under its head.
enum Entry {
    Gap,
    Text(String, Style),
    /// A song with its cover, and whether it is the one that plays.
    Song(Box<Found>, bool, Option<Hit>),
    /// A name with a line under it, and whether it is where the music plays.
    Device(String, String, bool, Hit),
    /// What went wrong, which a click asks again about.
    Retry(String, Drawer),
}

impl Entry {
    const fn rows(&self, two: bool) -> u16 {
        match self {
            Self::Gap | Self::Text(..) | Self::Retry(..) => 1,
            Self::Song(..) | Self::Device(..) => {
                if two {
                    thumbs::ROWS
                } else {
                    1
                }
            }
        }
    }

    const fn hit(&self) -> Option<Hit> {
        match self {
            Self::Song(_, _, hit) => *hit,
            Self::Device(.., hit) => Some(*hit),
            Self::Retry(_, of) => Some(Hit::Tab(*of)),
            Self::Gap | Self::Text(..) => None,
        }
    }
}

/// Whether songs have two lines and a cover.
fn two() -> bool {
    let set = settings::get();
    !set.one_line() && !set.low_power
}

impl Spotify {
    /// Whether this pane has room for a drawer.
    fn has_drawer_room(&self) -> bool {
        settings::get().layout == Layout::Spotify
            && self.size.0 >= PANEL_FROM
            && self.screen.tour.is_none()
            && !self.is_mini(self.size)
    }

    /// Opens or shuts the drawer at `which`. `false` where there is no room for it.
    pub(super) fn toggle_drawer(&mut self, which: Drawer) -> bool {
        if !self.has_drawer_room() {
            return false;
        }
        let open = self.screen.drawer.map(|now| match now {
            Drawer::Quality => Drawer::Devices,
            other => other,
        });
        if open == Some(which) {
            self.screen.drawer = None;
            return true;
        }
        if self.screen.lyrics_open {
            self.leave_lyrics();
        }
        self.screen.help = false;
        self.show_drawer(which);
        true
    }

    fn show_drawer(&mut self, which: Drawer) {
        self.screen.drawer = Some(which);
        self.screen.drawer_top = 0;
        // Anew each time that it is opened, as it may be long since.
        if matches!(which, Drawer::Recent | Drawer::Devices) {
            let mut kept = kept(which);
            kept.after.clear();
            kept.loading = false;
            kept.problem = None;
            let _ = store::save(file(which), &kept);
        }
        self.want_drawer();
    }

    /// Asks for what the drawer lists, once for each song or device that plays.
    pub(super) fn want_drawer(&mut self) {
        let Some(of) = self.screen.drawer else {
            return;
        };
        let playing = self.report.playback.as_ref();
        let (name, after) = match of {
            Drawer::Recent => ("recent", playing.map(|now| now.uri.clone())),
            Drawer::Devices => ("devices", playing.map(|now| now.device.clone())),
            Drawer::Queue | Drawer::Quality => return,
        };
        // Never empty, which is what asks anew.
        let after = format!("at {}", after.unwrap_or_default());
        let waits = self.report.failures > 0 || now_ms() < self.report.wait_until_ms;
        let mut kept = kept(of);
        if !self.logged_in || waits || kept.after == after {
            return;
        }
        kept.after = after;
        kept.loading = true;
        if store::save(file(of), &kept).is_ok() {
            self.start(&["drawer", name]);
        }
    }

    /// What the drawer lists under its head.
    fn entries(&self, of: Drawer) -> Vec<Entry> {
        let bold = Style::plain().bold();
        let dim = Style::plain().dim();
        let heading = |says: &str| Entry::Text(says.to_owned(), bold.clone());
        let note = |says: &str| Entry::Text(says.to_owned(), dim.clone());
        let playing = self.report.playback.as_ref();
        let mut all = Vec::new();
        match of {
            Drawer::Queue => {
                let Some(now) = playing else {
                    return vec![note("Nothing is playing.")];
                };
                let mut song = crate::background::found(now);
                song.image.clone_from(&now.thumb);
                all.push(heading("Now playing"));
                all.push(Entry::Song(Box::new(song), true, None));
                all.push(Entry::Gap);
                let from = self.up_next().window.name.clone();
                all.push(heading(&if from.is_empty() {
                    "Next up".to_owned()
                } else {
                    format!("Next from: {from}")
                }));
                let coming = self.coming(NEXT);
                if coming.is_empty() {
                    all.push(note("Nothing is queued."));
                }
                all.extend(
                    coming.into_iter().enumerate().map(|(nth, found)| {
                        Entry::Song(Box::new(found), false, Some(Hit::Next(nth)))
                    }),
                );
            }
            Drawer::Recent => {
                let kept = kept(of);
                let now = playing.map(|now| now.uri.as_str());
                all.extend(kept.rows.into_iter().enumerate().map(|(nth, found)| {
                    let plays = now == Some(found.uri.as_str());
                    Entry::Song(Box::new(found), plays, Some(Hit::Recent(nth)))
                }));
                if let Some(problem) = kept.problem {
                    all.insert(0, Entry::Retry(problem, of));
                } else if all.is_empty() {
                    let says = if kept.loading {
                        "Looking…"
                    } else {
                        "Nothing yet."
                    };
                    all.push(note(says));
                }
            }
            Drawer::Devices => self.device_entries(&mut all),
            Drawer::Quality => self.quality_entries(&mut all),
        }
        all
    }

    /// The device that plays first, then the others, as the app's Connect has them.
    fn device_entries(&self, all: &mut Vec<Entry>) {
        let dim = Style::plain().dim();
        let kept = kept(Drawer::Devices);
        let playing = self.report.playback.as_ref();
        let device = playing.map(|now| now.device.as_str()).unwrap_or_default();
        let (choices, devices): (Vec<_>, Vec<_>) = kept
            .rows
            .iter()
            .enumerate()
            .partition(|(_, row)| row.uri.starts_with("player:"));
        let here = |row: &Found| row.by == "playing here";
        let current = devices.iter().find(|(_, row)| here(row));
        let name = current.map_or(device, |(_, row)| row.name.as_str());
        if !name.is_empty() {
            let says = playing
                .and_then(quality)
                .unwrap_or_else(|| "Playing here".to_owned());
            let hit = Hit::Tab(Drawer::Quality);
            all.push(Entry::Device(format!("{name}  ›"), says, true, hit));
            all.push(Entry::Gap);
        }
        for &(nth, row) in devices.iter().filter(|(_, row)| !here(row)) {
            let under = String::new();
            let hit = Hit::Device(nth);
            all.push(Entry::Device(row.name.clone(), under, false, hit));
        }
        if !choices.is_empty() {
            all.push(Entry::Gap);
            all.push(Entry::Text("This computer".to_owned(), dim.clone()));
            for (nth, row) in choices {
                let under = row.by.clone();
                let hit = Hit::Device(nth);
                all.push(Entry::Device(row.name.clone(), under, false, hit));
            }
        }
        if let Some(problem) = kept.problem {
            all.push(Entry::Retry(problem, Drawer::Devices));
        } else if kept.rows.is_empty() {
            let says = if kept.loading {
                "Looking…"
            } else {
                "No devices found."
            };
            all.push(Entry::Text(says.to_owned(), dim));
        }
    }

    /// Only what is told: Soloist tells the tier and the depth of the source, and nothing else
    /// does.
    fn quality_entries(&self, all: &mut Vec<Entry>) {
        let bold = Style::plain().bold();
        let dim = Style::plain().dim();
        let text = |says: &str, style: &Style| Entry::Text(says.to_owned(), style.clone());
        let told = self.report.playback.as_ref();
        let told = told.and_then(|now| now.quality.as_ref());
        all.push(text("Playing quality", &dim));
        if let Some(told) = told {
            let tier = told.tier.to_lowercase().replace('_', " ");
            let mut letters = tier.chars();
            let first = letters.next().map(|first| first.to_ascii_uppercase());
            let name: String = first.into_iter().chain(letters).collect();
            let loud = Style::plain().fg(accent()).bold();
            all.push(text(&name, &loud));
            // The rates that Spotify gives for its tiers. Lossless has no one rate.
            let rate = match tier.as_str() {
                "low" => "24 kbps • 0.01 GB/hour",
                "normal" => "96 kbps • 0.04 GB/hour",
                "high" => "160 kbps • 0.07 GB/hour",
                "very high" => "320 kbps • 0.14 GB/hour",
                _ => "",
            };
            if !rate.is_empty() {
                all.push(text(rate, &Style::plain().fg(accent())));
            }
            if let Some(depth) = told.bit_depth {
                all.push(Entry::Gap);
                all.push(text("Source of this track", &dim));
                all.push(text(&format!("{depth}-bit"), &bold));
            }
        } else {
            all.push(text("Not told", &bold));
            all.push(text("Only Soloist tells it.", &dim));
        }
        all.push(Entry::Gap);
        all.push(text("Change it in a Spotify app,", &dim));
        all.push(text("in the device's quality settings.", &dim));
    }

    /// Each entry that shows in `height` rows, with its row.
    fn laid_drawer(&self, of: Drawer, height: u16) -> (Vec<(u16, Entry)>, usize, usize) {
        let all = self.entries(of);
        let two = two();
        let count = all.len();
        let skip = usize::from(self.screen.drawer_top).min(count.saturating_sub(1));
        let mut y = ROWS_FROM;
        let mut shown = Vec::new();
        for entry in all.into_iter().skip(skip) {
            let rows = entry.rows(two);
            if y + rows > height {
                break;
            }
            shown.push((y, entry));
            // A row parts one cover from the next.
            y += rows + u16::from(rows > 1);
        }
        (shown, skip, count)
    }

    /// The parts of the head, each with its column.
    fn drawer_head(of: Drawer, pane: u16) -> Vec<(u16, String, Style, Option<Hit>)> {
        let bold = Style::plain().bold();
        let mut head = Vec::new();
        match of {
            Drawer::Queue | Drawer::Recent => {
                let mut x = LEFT;
                for (label, tab) in [(QUEUE, Drawer::Queue), (RECENT, Drawer::Recent)] {
                    let style = if tab == of {
                        Style::plain().fg(accent()).bold().underline()
                    } else {
                        Style::plain().dim()
                    };
                    head.push((x, label.to_owned(), style, Some(Hit::Tab(tab))));
                    x += cells(label) + 2;
                }
            }
            Drawer::Devices => {
                // A click looks again, for a speaker that has just been turned on.
                let again = Some(Hit::Tab(Drawer::Devices));
                head.push((LEFT, "Connect".to_owned(), bold.clone(), again));
            }
            Drawer::Quality => {
                let back = Some(Hit::Tab(Drawer::Devices));
                head.push((LEFT, "‹ Connect".to_owned(), bold.clone(), back));
            }
        }
        let close = pane.saturating_sub(cells(CLOSE) + 1);
        head.push((close, CLOSE.to_owned(), bold, Some(Hit::Close)));
        head
    }

    pub(super) fn draw_drawer(&self, of: Drawer, frame: &mut Frame) {
        super::edges::draw(frame, 1);
        let right = frame.width.saturating_sub(2);
        for (x, says, style, _) in Self::drawer_head(of, frame.width) {
            frame.print_styled(x, HEAD, says, style);
        }
        let (shown, skip, count) = self.laid_drawer(of, frame.height);
        let page = shown.len();
        let two = two();
        let dim = Style::plain().dim();
        let pictures = self.marks_pictures() && (self.screen.menu.is_none() || self.popup());
        let thumbs = two.then(|| self.thumbs());
        let room = |x: u16| usize::from(right.saturating_sub(x));
        for (y, entry) in shown {
            match entry {
                Entry::Gap => {}
                Entry::Retry(problem, _) => {
                    let says = format!("↻ {problem}");
                    frame.print_styled(LEFT, y, truncate(&says, room(LEFT)), dim.clone());
                }
                Entry::Text(says, style) => {
                    frame.print_styled(LEFT, y, truncate(&says, room(LEFT)), style);
                }
                Entry::Song(found, plays, _) => {
                    let name = if plays {
                        Style::plain().fg(accent()).bold()
                    } else {
                        Style::plain().bold()
                    };
                    let Some(thumbs) = &thumbs else {
                        let says = format!("{} · {}", found.name, found.by);
                        frame.print_styled(LEFT, y, truncate(&says, room(LEFT)), name);
                        continue;
                    };
                    if !thumbs.draw(frame, LEFT, y, &found.image, pictures) {
                        for row in y..y + thumbs::ROWS {
                            frame.print_styled(LEFT, row, "░░░░", dim.clone());
                        }
                    }
                    frame.print_styled(NAMES, y, truncate(&found.name, room(NAMES)), name);
                    let by = truncate(&found.by, room(NAMES));
                    frame.print_styled(NAMES, y + 1, by, dim.clone());
                }
                Entry::Device(name, under, current, _) => {
                    let style = if current {
                        Style::plain().fg(accent()).bold()
                    } else {
                        Style::plain().bold()
                    };
                    frame.print_styled(LEFT, y, truncate(&name, room(LEFT)), style);
                    if two {
                        let under = truncate(&under, room(LEFT));
                        frame.print_styled(LEFT, y + 1, under, dim.clone());
                    }
                }
            }
        }
        if skip > 0 || skip + page < count {
            let rows = (ROWS_FROM, frame.height.saturating_sub(ROWS_FROM));
            super::scrollbar::draw(frame, rows, skip, page, count);
        }
    }

    /// The covers of the songs that show.
    pub(super) fn drawer_thumbs(&self) -> Vec<String> {
        let Some(of) = self.screen.drawer.filter(|_| two()) else {
            return Vec::new();
        };
        if self.panel_width() == 0 {
            return Vec::new();
        }
        let shown = self.laid_drawer(of, self.body().1).0.into_iter();
        shown
            .filter_map(|(_, entry)| match entry {
                Entry::Song(found, ..) => Some(found.image),
                _ => None,
            })
            .collect()
    }

    pub(super) fn drawer_mouse(&mut self, of: Drawer, event: &MouseEvent) {
        match event.kind {
            MouseKind::ScrollDown => {
                let (shown, skip, count) = self.laid_drawer(of, self.body().1);
                if skip + shown.len() < count {
                    self.screen.drawer_top = u16::try_from(skip + 1).unwrap_or(u16::MAX);
                }
                return;
            }
            MouseKind::ScrollUp => {
                self.screen.drawer_top = self.screen.drawer_top.saturating_sub(1);
                return;
            }
            MouseKind::Down => {}
            _ => return,
        }
        let column = event.x;
        let head = Self::drawer_head(of, self.panel_width());
        let hit = if event.y == HEAD {
            let over = head
                .into_iter()
                .find(|(x, says, ..)| (*x..*x + cells(says)).contains(&column));
            over.and_then(|(.., hit)| hit)
        } else {
            let two = two();
            let shown = self.laid_drawer(of, self.body().1).0;
            let over = shown
                .into_iter()
                .find(|(y, entry)| (*y..*y + entry.rows(two)).contains(&event.y));
            over.and_then(|(_, entry)| entry.hit())
        };
        let right = event.button.as_deref() == Some("right");
        match hit {
            Some(Hit::Next(nth)) if right => {
                if let Some(found) = self.coming(NEXT).into_iter().nth(nth) {
                    self.menu_of(found, String::new());
                }
            }
            Some(Hit::Recent(nth)) if right => {
                if let Some(found) = kept(Drawer::Recent).rows.into_iter().nth(nth) {
                    self.menu_of(found, String::new());
                }
            }
            _ if right => {}
            Some(Hit::Close) => self.screen.drawer = None,
            Some(Hit::Tab(tab)) => self.show_drawer(tab),
            Some(Hit::Next(nth)) => self.play_coming(nth),
            Some(Hit::Recent(nth)) => self.play_recent(nth),
            Some(Hit::Device(nth)) => self.move_from_drawer(nth),
            None => {}
        }
    }

    /// Plays the song at `nth` of those played lately, with the ones listed after it.
    fn play_recent(&mut self, nth: usize) {
        let rows = kept(Drawer::Recent).rows;
        let Some(found) = rows.get(nth).cloned() else {
            return;
        };
        let uris: Vec<&str> = rows[nth..].iter().map(|row| row.uri.as_str()).collect();
        let uris = uris[..uris.len().min(SENT)].join(",");
        // Sent without their albums, so those are not what plays.
        self.show_picked(&Found {
            context: Some(String::new()),
            ..found
        });
        self.start_playing(&["songs", &uris]);
    }

    fn move_from_drawer(&mut self, nth: usize) {
        let mut kept = kept(Drawer::Devices);
        let Some(row) = kept.rows.get(nth).cloned() else {
            return;
        };
        if let Some(player) = row.uri.strip_prefix("player:").and_then(Player::parse) {
            self.use_player(player);
        } else {
            self.start(&["transfer", &row.uri]);
            self.say(format!("Moving to {}.", row.name));
            // Marked before Spotify says so, as a picked song is.
            for one in kept.rows.iter_mut().filter(|one| one.by == "playing here") {
                one.by.clear();
            }
            "playing here".clone_into(&mut kept.rows[nth].by);
            let _ = store::save(file(Drawer::Devices), &kept);
        }
    }
}

#[cfg(test)]
#[path = "drawer_tests.rs"]
mod tests;
