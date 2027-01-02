//! The songs around the one that plays, under the player where a tall pane would be blank.
//!
//! They are those of the playlist, album or Liked Songs, in its own order, so that the ones before
//! can be gone back to. With shuffle off the ones after follow in the same order, and where it ends
//! a line says so. With shuffle on that order isn't what plays, so the queue follows instead, under
//! a heading of its own. Without a playlist there is only the queue.
//!
//! The wheel or `j` and `k` scroll until another song plays. It is asked for only when another song
//! plays, a pane is opened or the queue was changed, and only by a player with room to show it.

use super::{
    accent,
    chrome::{accent_fill, clicked, quiet_fill},
    columns, line,
    list::{counted, NUMBER, TEXT_X},
    scrollbar, table, Spotify, View,
};
use crate::{
    api::{Found, Playback, Window},
    background::{self, MOST, UP_NEXT},
    held,
    state::UpNext,
    store::{self, now_ms},
    thumbs,
};
use rexkit_block::{
    widgets::{truncate, width},
    Frame, MouseEvent, Style,
};

/// From this width, songs may have small covers.
const COVERS_FROM_WIDTH: u16 = 60;
/// With fewer lines, nothing shows.
const FEWEST: u16 = 3;
/// With this few items left below the first one shown, the next page is asked for.
const NEARLY: usize = 12;
/// The most songs that a click has played one after another.
const SENT: usize = 30;
/// From this many lines, columns have their names, and sections a heading and a row before it.
const HEADED: u16 = 10;
/// The button back to the song that plays, the roomy one first.
const JUMP: [&str; 2] = [" jump to now ", " now "];

/// Where a song stands to the one that plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    Before,
    Now,
    Next,
    /// Past the end of the playlist or album, so not part of it.
    Beyond,
}

pub(super) enum Item {
    Song(Place, Box<Found>),
    /// The line under the last song.
    End(&'static str),
    /// The heading of the queue, where it doesn't go on in the order above.
    Shuffled,
    /// After the last song that was sent, of a list with more.
    Stops,
    /// The line that the songs before fold into, with how many they are.
    Earlier(usize),
    Heading(&'static str),
    Gap,
}

/// The part of the timeline that shows.
pub(super) struct Section {
    /// The row of the heading.
    pub(super) top: u16,
    /// The columns left of it, and its own.
    left: u16,
    width: u16,
    /// Whether songs take two lines, with a small cover.
    two: bool,
    items: Vec<Item>,
    name: String,
    /// Whether the songs above the one that plays are in an order that shuffle leaves.
    shuffled: bool,
    /// The items that show, each with its row.
    shown: Vec<(u16, usize)>,
    /// The first item shown unscrolled, and the last that may be scrolled to the top.
    start: usize,
    furthest: usize,
    /// Whether it was scrolled from where it starts.
    away: bool,
    /// The first row of the items and how many lines they may take.
    rows: (u16, u16),
    /// The columns, where songs have them.
    plan: Option<table::Plan>,
    /// The columns that songs move right by for their numbers.
    indent: u16,
}

impl Section {
    /// Says whose the songs at the top are, where they aren't what comes next.
    fn heading(&self) -> String {
        let first = self.shown.first().map(|&(_, at)| &self.items[at]);
        if self.shuffled && matches!(first, Some(Item::Song(Place::Before, _))) {
            format!("Earlier in {}", self.name)
        } else {
            "Queue".to_owned()
        }
    }

    /// What goes in front of the song at `at`: its turn among those that are coming, and a note
    /// for the one that plays. Those before have none.
    fn number(&self, at: usize) -> String {
        let coming = |item: &Item| matches!(item, Item::Song(Place::Next | Place::Beyond, _));
        match &self.items[at] {
            Item::Song(Place::Now, _) => "♪".to_owned(),
            item if coming(item) => {
                let so_far = self.items[..=at].iter().filter(|item| coming(item));
                so_far.count().to_string()
            }
            _ => String::new(),
        }
    }

    /// The button back to the song that plays, after the heading, once scrolled away from it.
    fn jump(&self, columns: u16) -> Option<(u16, &'static str, ())> {
        let x = u16::try_from(3 + width(&self.heading()) + 1).ok()?;
        let fits = |label: &&str| usize::from(x) + width(label) <= usize::from(columns);
        let label = JUMP.into_iter().find(fits).filter(|_| self.away)?;
        Some((x, label, ()))
    }

    /// The columns of the heading's row that are used, with its button.
    fn taken(&self, columns: u16) -> usize {
        self.jump(columns).map_or_else(
            || 3 + width(&self.heading()),
            |(x, label, ())| usize::from(x) + width(label),
        )
    }

    fn height(&self, at: usize) -> u16 {
        match self.items[at] {
            Item::Song(..) if self.two => thumbs::ROWS,
            _ => 1,
        }
    }

    /// Whether the columns have their names, in a row between the heading and the items.
    const fn head(&self) -> bool {
        self.rows.0 > self.top + 1
    }

    /// The item that row `y` is of.
    fn at(&self, y: u16) -> Option<usize> {
        let hit = |&&(row, at): &&(u16, usize)| (row..row + self.height(at)).contains(&y);
        self.shown.iter().find(hit).map(|&(_, at)| at)
    }

    /// The first row below it.
    fn end(&self) -> u16 {
        let last = self.shown.last();
        last.map_or(self.top + 1, |&(y, at)| y + self.height(at))
    }

    /// The addresses of the small covers that show.
    pub(super) fn covers(&self) -> Vec<&str> {
        let image = |&(_, at): &(u16, usize)| match &self.items[at] {
            Item::Song(_, found) if self.two => Some(found.image.as_str()),
            _ => None,
        };
        self.shown.iter().filter_map(image).collect()
    }
}

/// What tells the song at `at` of the timeline from the other rows that can be clicked.
fn clicked_song(at: usize, found: &Found) -> String {
    format!("next {at} {}", found.uri)
}

/// A song as shown: with its place in the playlist, and the cover of the album that plays.
fn numbered(found: &Found, number: bool, width: u16, image: &str) -> Box<Found> {
    let mut found = found.clone();
    if number && width >= columns::NARROW {
        found.name = format!("{}. {}", found.at + 1, found.name);
    }
    if found.image.is_empty() {
        image.clone_into(&mut found.image);
    }
    Box::new(found)
}

/// The window, if it is of what plays and has the song.
fn around<'a>(next: &'a UpNext, playing: &Playback) -> Option<&'a Window> {
    let window = &next.window;
    let held = window
        .rows
        .iter()
        .any(|row| row.at == window.at && row.uri == playing.uri);
    (held && (playing.context.is_empty() || playing.context == window.context)).then_some(window)
}

/// Folds the songs before the one that plays into a line, which `open` keeps above them, and parts
/// the sections where there is room.
fn arrange(items: &mut Vec<Item>, open: bool, roomy: bool) {
    let earlier = items
        .iter()
        .take_while(|item| matches!(item, Item::Song(Place::Before, _)))
        .count();
    if earlier > 0 {
        if !open {
            items.drain(..earlier);
        }
        items.insert(0, Item::Earlier(earlier));
    }
    if !roomy {
        return;
    }
    let mut parted = Vec::new();
    let mut next = false;
    for item in items.drain(..) {
        let heading = match item {
            Item::Song(Place::Now, _) => Some(Some("Now playing")),
            Item::Song(Place::Next, _)
                if !next && !matches!(parted.last(), Some(Item::Heading(_))) =>
            {
                Some(Some("Next up"))
            }
            // These have a line of their own that says what they are.
            Item::Shuffled | Item::End(_) => Some(None),
            _ => None,
        };
        next |= matches!(item, Item::Song(Place::Next, _) | Item::Shuffled);
        if let Some(heading) = heading {
            if !parted.is_empty() {
                parted.push(Item::Gap);
            }
            parted.extend(heading.map(Item::Heading));
        }
        parted.push(item);
    }
    *items = parted;
}

/// The queue with a heading where the reason for its songs changes.
fn grouped(next: &UpNext, song: impl Fn(Place, &Found, bool) -> Item) -> Vec<Item> {
    let mut items = Vec::new();
    let mut last = "context";
    for (row, source) in next.rows.iter().zip(&next.sources) {
        if source != last {
            items.push(Item::Heading(match source.as_str() {
                "queue" => "Your queue",
                "autoplay" => "Autoplay",
                _ => "Next up",
            }));
            last = source;
        }
        items.push(song(Place::Next, row, false));
    }
    items
}

/// What shows, from the top: the songs before the one that plays, it, and those after.
fn items(next: &UpNext, playing: &Playback, width: u16) -> Vec<Item> {
    let window = around(next, playing);
    let album = window.filter(|window| window.context.starts_with("spotify:album:"));
    let image = album.map_or("", |_| playing.thumb.as_str());
    let shuffled = playing.shuffle;
    let song =
        |place, found: &Found, number| Item::Song(place, numbered(found, number, width, image));
    let mut items = Vec::new();
    let rows = window.map_or(&[][..], |window| &window.rows);
    let at = window.map_or(0, |window| window.at);
    let before = rows.iter().filter(|row| row.at < at);
    items.extend(before.map(|row| song(Place::Before, row, true)));
    match rows.iter().find(|row| row.at == at) {
        Some(row) => items.push(song(Place::Now, row, !shuffled)),
        None => items.push(Item::Song(Place::Now, Box::new(background::found(playing)))),
    }
    let queue = || next.rows.iter().map(|row| song(Place::Next, row, false));
    // Where Soloist tells of the queue and it isn't just what the list goes on with.
    let told = !next.sources.is_empty();
    let queued = next.sources.iter().any(|source| source != "context");
    if told && (window.is_none() || (queued && !shuffled)) {
        if window.is_none() {
            let earlier = next.before.iter();
            let earlier = earlier.map(|row| song(Place::Before, row, false));
            items.splice(0..0, earlier);
        }
        items.extend(grouped(next, song));
        return items;
    }
    let Some(window) = window else {
        items.extend(queue());
        return items;
    };
    if shuffled {
        if !next.rows.is_empty() {
            items.push(Item::Shuffled);
            items.extend(queue());
        }
        return items;
    }
    // Only while what plays is among the songs sent, and doesn't go around.
    let goes_on = !matches!(playing.repeat.as_str(), "context" | "track");
    let stops = window.stops.filter(|&last| goes_on && at <= last);
    for row in rows.iter().filter(|row| row.at > at) {
        items.push(song(Place::Next, row, true));
        if stops == Some(row.at) && row.at + 1 < window.total {
            items.push(Item::Stops);
        }
    }
    // Only where the last song is in sight, and playing doesn't go around one.
    let whole = rows.last().is_some_and(|last| last.at + 1 == window.total);
    if whole && playing.repeat != "track" {
        let repeats = playing.repeat == "context";
        // What the queue has that is not of the playlist, such as what Spotify adds after it.
        let beyond: Vec<Item> = next
            .rows
            .iter()
            .filter(|one| !repeats && rows.iter().all(|row| row.uri != one.uri))
            .map(|one| song(Place::Beyond, one, false))
            .collect();
        items.push(Item::End(if repeats {
            " · repeat is on, so it starts over"
        } else if beyond.is_empty() {
            ""
        } else {
            " · what follows isn't in it"
        }));
        items.extend(beyond);
    }
    items
}

impl Spotify {
    /// The heading's row and how many lines fit under it, above an empty row and the links.
    pub(super) fn up_next_room(&self, size: (u16, u16)) -> Option<(u16, u16)> {
        self.report.playback.as_ref()?;
        let top = self.queue_place(size).2;
        let room = size.1.saturating_sub(2).saturating_sub(top + 1);
        (room >= FEWEST).then_some((top, room))
    }

    /// What of the timeline shows. The file is only read when there is room.
    pub(super) fn section(&self, size: (u16, u16)) -> Option<Section> {
        let (top, lines) = self.up_next_room(size)?;
        let next = self.up_next();
        let playing = self.report.playback.as_ref()?;
        if next.after != playing.uri {
            return None;
        }
        let (left, width, _) = self.queue_place(size);
        let mut items = items(&next, playing, width);
        if items.len() < 2 {
            return None;
        }
        let modern = table::on();
        let roomy_rows = modern && lines >= HEADED;
        if modern {
            arrange(&mut items, self.screen.earlier, roomy_rows);
        }
        let head = roomy_rows && width >= columns::NARROW;
        // Their names, and a rule that parts them from the songs.
        let named = 2 * u16::from(head);
        let below = top + 1 + named;
        let lines = lines - named;
        // As many songs with covers as the fewest without.
        let roomy = width >= COVERS_FROM_WIDTH && lines >= FEWEST * thumbs::ROWS;
        let now = crate::settings::get();
        let two = roomy && !now.one_line() && !now.low_power;
        let paneled = super::surface::canvas(&now).is_some();
        let indent = if paneled && two { NUMBER } else { 0 };
        let plan = modern.then(|| {
            let room = width.saturating_sub(if two { TEXT_X } else { 3 } + indent + 1);
            let songs = items.iter().filter_map(|item| match item {
                Item::Song(_, found) => Some(&**found),
                _ => None,
            });
            table::plan(usize::from(room), two, songs)
        });
        let mut section = Section {
            top,
            left,
            width,
            two,
            items,
            name: next.window.name.clone(),
            shuffled: playing.shuffle && around(&next, playing).is_some(),
            shown: Vec::new(),
            start: 0,
            furthest: 0,
            away: false,
            rows: (below, lines),
            plan,
            indent,
        };
        let songs: Vec<usize> = (0..section.items.len())
            .filter(|&at| matches!(section.items[at], Item::Song(..)))
            .collect();
        let fits = lines / if two { thumbs::ROWS } else { 1 };
        // Up to three of those before, as there is room.
        let lead = match fits {
            0 | 1 => 0,
            2..=4 => 1,
            5 | 6 => 2,
            _ => 3,
        };
        let now = |&at: &usize| matches!(section.items[at], Item::Song(Place::Now, _));
        let current = songs.iter().position(now).unwrap_or(0);
        // From the very top where that leaves out no song, for the line of the earlier ones.
        section.start = if modern && current <= lead {
            0
        } else {
            songs[current.saturating_sub(lead)]
        };
        let mut used = 0;
        let fitting = (0..section.items.len()).rev().take_while(|&at| {
            used += section.height(at);
            used <= lines
        });
        section.furthest = fitting.last().unwrap_or(0).max(section.start);
        let scrolled = if self.screen.scrolled == playing.uri {
            self.screen.scroll
        } else {
            0
        };
        let first = section
            .start
            .saturating_add_signed(isize::from(scrolled))
            .min(section.furthest);
        section.away = first != section.start;
        let mut y = below;
        for at in first..section.items.len() {
            let height = section.height(at);
            if y + height > below + lines {
                break;
            }
            section.shown.push((y, at));
            y += height;
        }
        Some(section)
    }

    /// What plays after this song, as far as that is known.
    pub(super) fn following(&self) -> Option<Found> {
        self.coming(1).pop()
    }

    /// The next `most` songs.
    pub(super) fn coming(&self, most: usize) -> Vec<Found> {
        let Some(playing) = &self.report.playback else {
            return Vec::new();
        };
        let next = self.up_next();
        if next.after != playing.uri || playing.repeat == "track" {
            return Vec::new();
        }
        // Without a width, so that no number goes in front of its name.
        let items = items(&next, playing, 0).into_iter();
        let later = items.filter_map(|item| match item {
            Item::Song(Place::Next | Place::Beyond, found) => Some(*found),
            _ => None,
        });
        later.take(most).collect()
    }

    /// Plays the song of `coming` at `nth`, counted from 0.
    pub(super) fn play_coming(&mut self, nth: usize) {
        let Some(playing) = &self.report.playback else {
            return;
        };
        let items = items(&self.up_next(), playing, 0);
        let later = |item: &Item| matches!(item, Item::Song(Place::Next | Place::Beyond, _));
        let at = (0..items.len()).filter(|&at| later(&items[at])).nth(nth);
        if let Some(at) = at {
            self.play_item(&items, at);
        }
    }

    /// Shows the song that plays where it was before scrolling.
    pub(super) const fn jump_to_now(&mut self) {
        self.screen.scroll = 0;
    }

    /// Scrolls the timeline by one song or line.
    pub(super) fn scroll_up_next(&mut self, later: bool) {
        let Some(section) = self.section(self.body()) else {
            return;
        };
        let first = section.shown.first().map_or(section.start, |&(_, at)| at);
        let to = if later {
            (first + 1).min(section.furthest)
        } else {
            first.saturating_sub(1)
        };
        // No timeline is near the limits of `i16`.
        let by = |at: usize| i16::try_from(at).unwrap_or(0);
        self.screen.scroll = by(to) - by(section.start);
        self.screen.scrolled = self.uri().to_owned();
        if later && to + NEARLY >= section.items.len() {
            self.want_more();
        }
    }

    /// Scrolls for a press or drag on the scrollbar. `false` if the event is not for it.
    pub(super) fn up_next_bar(&mut self, event: &MouseEvent) -> bool {
        let Some(section) = self.section(self.body()) else {
            return false;
        };
        let (page, all) = (section.shown.len(), section.items.len());
        let total = section.furthest + page;
        let x = section.left + section.width;
        let Some(first) = self.scrollbar_mouse(event, x, section.rows, page, total.min(all)) else {
            return false;
        };
        let by = |at: usize| i16::try_from(at).unwrap_or(0);
        self.screen.scroll = by(first) - by(section.start);
        self.screen.scrolled = self.uri().to_owned();
        if first + NEARLY >= all {
            self.want_more();
        }
        true
    }

    /// Asks for the songs after the last one kept of the playlist or album, if it has more.
    fn want_more(&mut self) {
        let next = self.up_next();
        let playing = self.report.playback.as_ref();
        // A held list gets its pages as the songs go by.
        let held = held::is(&next.window.context);
        if held || playing.is_none_or(|now| now.shuffle) || next.window.rows.len() >= MOST {
            return;
        }
        let last = next.window.rows.last();
        let Some(from) = last
            .map(|row| row.at + 1)
            .filter(|&end| end < next.window.total)
        else {
            return;
        };
        self.start(&["more", &next.window.context, &from.to_string()]);
    }

    /// Whether column `x` of row `y` is of the timeline.
    pub(super) fn over_up_next(&self, x: u16, y: u16) -> bool {
        self.section(self.body())
            .is_some_and(|section| x > section.left && (section.top..section.end()).contains(&y))
    }

    /// Asks for the queue if the one kept is not of this song.
    pub(super) fn want_up_next(&mut self) {
        // While asks go unanswered, only the poll tries again.
        let waits = self.report.failures > 0 || now_ms() < self.report.wait_until_ms;
        // Not before Spotify plays what was picked, or it tells of the queue before.
        let switching = self.report.picked.is_some();
        // The panel names the next songs beside every view.
        let panel = self.panel_width() > 0;
        if self.screen.view != View::Player && !panel || self.screen.help || waits || switching {
            return;
        }
        let size = self.body();
        let named = self.next_row(size).is_some() || self.mini_has_next();
        if !panel && self.up_next_room(size).is_none() && !named {
            return;
        }
        let uri = self.uri().to_owned();
        let kept = self.up_next();
        let playing = self.report.playback.as_ref();
        let context = playing.map(|now| now.context.clone()).unwrap_or_default();
        // Another list may be told for the same song only later.
        if uri.is_empty() || kept.after == uri && kept.context == context {
            return;
        }
        // Noted first, so that the next ticks and other panes don't ask too.
        let asked = UpNext {
            after: uri.clone(),
            context,
            rows: Vec::with_capacity(UP_NEXT),
            ..(*kept).clone()
        };
        if store::save("upnext.json", &asked).is_ok() {
            self.up_next.set(asked);
            self.start(&["up-next", &uri]);
        }
    }

    /// The button back to the list that plays, where there are no songs to head.
    pub(super) fn lone_back(&self, size: (u16, u16)) -> Option<(u16, u16, String)> {
        if self.section(size).is_some() {
            return None;
        }
        self.up_next_room(size)?;
        let (left, width, top) = self.queue_place(size);
        let (x, label) = self.back_button(width, "Queue".len() + 3)?;
        Some((left + x, top, label))
    }

    pub(super) fn draw_up_next(&self, frame: &mut Frame) {
        let size = (frame.width, frame.height);
        let Some(section) = self.section(size) else {
            if let Some((x, y, label)) = self.lone_back(size) {
                frame.print_styled(x, y, label, Style::plain().fg(accent()));
            }
            return;
        };
        let mut part = Frame::new(section.width, frame.height);
        self.draw_section(&mut part, &section);
        frame.ops.extend(part.ops.into_iter().map(|mut op| {
            op.x += section.left;
            op
        }));
    }

    fn draw_section(&self, frame: &mut Frame, section: &Section) {
        let accent = Style::plain().fg(accent());
        let dim = Style::plain().dim();
        let title = Style::plain().bold();
        line(frame, 3, section.top, &section.heading(), title);
        if let Some((x, label, ())) = section.jump(frame.width) {
            frame.print_styled(x, section.top, label, quiet_fill());
        }
        if let Some((x, label)) = self.back_button(frame.width, section.taken(frame.width)) {
            frame.print_styled(x, section.top, label, accent.clone());
        }
        let thumbs = section.two.then(|| self.thumbs());
        let x = if section.two { TEXT_X } else { 3 } + section.indent;
        if let (true, Some(plan)) = (section.head(), &section.plan) {
            if section.indent > 0 {
                frame.print_styled(5, section.top + 1, "#", dim.clone());
            }
            for (at, name, _) in table::heads(plan, x) {
                frame.print_styled(at, section.top + 1, name, dim.clone());
            }
            let rule = "─".repeat(usize::from(frame.width.saturating_sub(4)));
            frame.print_styled(3, section.top + 2, rule, dim.clone());
        }
        let (all, page) = (section.items.len(), section.shown.len());
        let total = (section.furthest + page).min(all);
        let scrolls = section.plan.is_some() && total > page;
        let end = frame.width - u16::from(scrolls);
        let bold = Style::plain().bold();
        for &(y, at) in &section.shown {
            let marker = match &section.items[at] {
                Item::Song(place, found) => Ok((*place, found)),
                Item::End(more) => Err((
                    format!("── End of {}{more} ──", section.name),
                    accent.clone(),
                )),
                Item::Shuffled => Err((
                    "Up next · shuffled".to_owned(),
                    section
                        .plan
                        .as_ref()
                        .map_or_else(|| accent.clone(), |_| bold.clone()),
                )),
                Item::Stops => Err((
                    "── Stops here · click a song below to go on ──".to_owned(),
                    accent.clone(),
                )),
                Item::Earlier(songs) => {
                    let mark = if self.screen.earlier { "▾" } else { "▸" };
                    let of = if section.shuffled {
                        format!(" in {}", section.name)
                    } else {
                        String::new()
                    };
                    let s = if *songs == 1 { "" } else { "s" };
                    let says = format!("{mark} Earlier{of} · {songs} song{s}");
                    Err((says, accent.clone()))
                }
                Item::Heading(says) => {
                    // As the app says it, where the list has a name.
                    let named = *says == "Next up" && !section.name.is_empty();
                    let says = if named {
                        format!("Next from: {}", section.name)
                    } else {
                        (*says).to_owned()
                    };
                    Err((says, bold.clone()))
                }
                Item::Gap => continue,
            };
            let (place, found) = match marker {
                Ok(song) => song,
                Err((says, style)) => {
                    line(frame, 3, y, &says, style);
                    continue;
                }
            };
            let style = match place {
                Place::Now => {
                    // Where songs are numbered, it is marked in the numbers' place.
                    if section.indent == 0 {
                        frame.print_styled(1, y, "▸", accent.clone());
                    }
                    Some(accent.clone())
                }
                Place::Next => None,
                Place::Before | Place::Beyond => Some(dim.clone()),
            };
            if let Some(thumbs) = &thumbs {
                let covers = (&**thumbs, self.marks_pictures());
                if let Some(plan) = &section.plan {
                    let room = usize::from(frame.width.saturating_sub(TEXT_X + 1));
                    let who = truncate(&table::who(found), plan[0].2.min(room));
                    if section.indent > 0 {
                        // The number that is in front of its name has a column of its own here.
                        let mut found = (**found).clone();
                        let plain = self.unnumbered(&found).name;
                        let number = found.name.strip_suffix(plain.as_str());
                        let number = number.and_then(|front| front.strip_suffix(". "));
                        if number.is_some() {
                            found.name = plain;
                        }
                        let number = section.number(at);
                        let lines = (table::text(plan, &found), who);
                        let ink = if place == Place::Now {
                            accent.clone()
                        } else {
                            dim.clone()
                        };
                        counted(frame, y, (number, ink), |part| {
                            Self::draw_covered(part, y, &found, covers, lines, (style, None));
                        });
                    } else {
                        let lines = (table::text(plan, found), who);
                        Self::draw_covered(frame, y, found, covers, lines, (style, None));
                    }
                } else {
                    Self::draw_song(frame, y, found, covers, style, None);
                }
            } else {
                let text = section.plan.as_ref().map_or_else(
                    || columns::queued(found, frame.width),
                    |plan| table::text(plan, found),
                );
                line(frame, 3, y, &text, style.unwrap_or_default());
            }
            let art = section.two.then_some(3 + section.indent);
            let selected = self.screen.click.as_ref();
            if selected.is_some_and(|(song, _)| *song == clicked_song(at, found)) {
                let fill = accent_fill();
                for y in y..y + section.height(at) {
                    table::bar(frame, y, &fill, true, art, end);
                }
            } else if section.plan.is_some() && place == Place::Now {
                let fill = quiet_fill().fg(crate::ui::accent());
                for y in y..y + section.height(at) {
                    table::bar(frame, y, &fill, false, art, end);
                }
            }
        }
        if scrolls {
            let first = section.shown.first().map_or(0, |&(_, at)| at);
            scrollbar::draw(frame, section.rows, first, page, total);
        }
    }

    /// Sends a held list anew from the song `clicked`, so that as many follow it as a send takes,
    /// and not only those that show. `false` where the song is not of one.
    fn send_held(&mut self, clicked: &Found) -> bool {
        let next = self.up_next();
        let window = &next.window;
        let same = |row: &Found| row.at == clicked.at && row.uri == clicked.uri;
        if !held::is(&window.context) || !window.rows.iter().any(same) {
            return false;
        }
        let rows = window.rows.iter().filter(|row| row.at >= clicked.at);
        let uris: Vec<&str> = rows.map(|row| row.uri.as_str()).take(held::SENT).collect();
        held::sent(clicked.at);
        let from = clicked.resume_ms.to_string();
        self.start_playing(&["songs", &uris.join(","), &from]);
        true
    }

    /// Opens the queue for a click on the heading, and plays a song that is clicked. `false` if it
    /// was elsewhere.
    pub(super) fn click_up_next(&mut self, x: u16, y: u16) -> bool {
        let Some(section) = self.section(self.body()) else {
            let button = self.lone_back(self.body());
            let hit = button.is_some_and(|(from, top, _)| y == top && x >= from);
            if hit {
                self.player_key("u");
            }
            return hit;
        };
        let Some(x) = x.checked_sub(section.left).filter(|&x| x > 0) else {
            return false;
        };
        if y == section.top {
            let columns = section.width;
            if section
                .jump(columns)
                .and_then(|one| clicked(&[one], x))
                .is_some()
            {
                self.jump_to_now();
                return true;
            }
            let button = self.back_button(columns, section.taken(columns));
            let back = button.is_some_and(|(from, _)| x >= from);
            self.player_key(if back { "u" } else { "q" });
            return true;
        }
        if section.head() && y == section.top + 1 {
            return true;
        }
        let Some(at) = section.at(y) else {
            return false;
        };
        if let Item::Earlier(_) = section.items[at] {
            self.screen.earlier = !self.screen.earlier;
            // Opened, they show from the first, and "jump to now" goes back.
            self.screen.scroll = if self.screen.earlier { i16::MIN } else { 0 };
            self.screen.scrolled = self.uri().to_owned();
            return true;
        }
        // The first click on a song only selects it.
        if let Item::Song(place, found) = &section.items[at] {
            if table::on() && *place != Place::Now && !self.second_click(clicked_song(at, found)) {
                return true;
            }
        }
        self.play_item(&section.items, at);
        true
    }

    /// Opens the menu of the song of the timeline at column `x` of row `y`, if there is one.
    pub(super) fn up_next_menu(&mut self, x: u16, y: u16) -> bool {
        let Some(section) = self.section(self.body()) else {
            return false;
        };
        let song = section.at(y).filter(|_| x > section.left);
        let Some(Item::Song(place, found)) = song.map(|at| &section.items[at]) else {
            return false;
        };
        let mut row = self.unnumbered(found);
        // Played from the menu, it stays in the list that plays.
        if *place != Place::Beyond {
            row.context = self.report.playback.as_ref().map(|now| now.context.clone());
        }
        self.menu_of(row, String::new());
        true
    }

    /// The row of a song of the timeline, without the number in front of its name.
    fn unnumbered(&self, song: &Found) -> Found {
        let next = self.up_next();
        let mut rows = next.window.rows.iter().chain(&next.rows);
        rows.find(|row| row.uri == song.uri).unwrap_or(song).clone()
    }

    /// Plays the item at `at`, and those after it.
    fn play_item(&mut self, items: &[Item], at: usize) {
        let Item::Song(place, ref clicked) = items[at] else {
            return;
        };
        if place == Place::Now {
            return;
        }
        let uris: Vec<&str> = items[at..]
            .iter()
            .filter_map(|item| match item {
                Item::Song(_, found) => Some(found.uri.as_str()),
                _ => None,
            })
            .take(SENT)
            .collect();
        if let Some(&first) = uris.first() {
            self.pick_from_window(first);
        }
        let row = self.unnumbered(clicked);
        if place == Place::Beyond {
            self.show_picked(&row);
        } else {
            self.show_within(&row);
        }
        if self.send_held(clicked) {
            return;
        }
        // What is beyond is not in what plays, so there is no place in it to go to.
        if place == Place::Beyond {
            self.start(&["songs", &uris.join(",")]);
        } else {
            self.jump_to(&uris);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn soloists_queue_is_headed_by_why_its_songs_are_there() {
        let song = |id: &str| Found {
            uri: format!("spotify:track:{id}"),
            ..Found::default()
        };
        let next = UpNext {
            rows: vec![song("q"), song("c"), song("a")],
            sources: ["queue", "context", "autoplay"].map(str::to_owned).to_vec(),
            before: vec![song("p")],
            ..UpNext::default()
        };
        let playing = Playback {
            uri: "spotify:track:now".to_owned(),
            ..Playback::default()
        };
        let mut all = items(&next, &playing, 0);
        arrange(&mut all, true, true);
        let said: Vec<String> = all
            .iter()
            .filter_map(|item| match item {
                Item::Heading(name) => Some((*name).to_owned()),
                Item::Song(_, found) => Some(found.uri.replace("spotify:track:", "")),
                _ => None,
            })
            .collect();
        assert_eq!(
            said,
            [
                "p",
                "Now playing",
                "now",
                "Your queue",
                "q",
                "Next up",
                "c",
                "Autoplay",
                "a"
            ]
        );
    }

    #[test]
    fn scrolling_near_the_end_brings_the_next_page_once() {
        let mut pane = timeline(30, 300, &[], |_| {});
        for _ in 0..40 {
            pane.on_key(testing::key("j"));
        }
        let asked: Vec<String> = testing::started()
            .iter()
            .map(|words| words.join(" "))
            .filter(|words| words.starts_with("more"))
            .collect();
        assert_eq!(asked, [format!("more {MIX} 50")]);
        testing::login();
        let item = |n: u32| format!(r#"{{"item":{{"type":"track","uri":"spotify:track:{n}"}}}}"#);
        let items = [item(51), item(52)].join(",");
        testing::reply(200, &format!(r#"{{"total":300,"items":[{items}]}}"#));
        assert!(background::run(&["more", MIX, "50"]));
        let rows = UpNext::load().window.rows;
        assert_eq!(rows.last().map(|row| row.at), Some(51));
        assert!(testing::requests()[0].url.ends_with("limit=50&offset=50"));
        // Of another list, nothing is added.
        assert!(background::run(&["more", "spotify:playlist:other", "0"]));
        assert_eq!(testing::requests().len(), 1);
    }

    use super::*;
    use crate::{
        api::{Found, Playback, Source, Window},
        state::{Listing, Report},
        testing,
    };
    use rexkit_block::{MouseKind, RexBlock};

    fn song(uri: &str) -> Playback {
        Playback {
            title: "Now".to_owned(),
            playing: true,
            duration_ms: 200_000,
            uri: uri.to_owned(),
            image: "url".to_owned(),
            ..Playback::default()
        }
    }

    fn report(change: impl FnOnce(&mut Report)) {
        Report::update(change);
    }

    /// A pane of this size that plays a song, with nothing else to ask for.
    fn playing(columns: u16, height: u16) -> Spotify {
        let mut pane = testing::pane();
        report(|report| {
            report.playback = Some(song("spotify:track:1"));
            report.fetched_at_ms = u64::MAX / 2;
        });
        assert!(store::save("polled.json", &(u64::MAX / 2)).is_ok());
        pane.report = Report::load();
        // The bar at the bottom takes its lines on top of that.
        let bar = if columns < 60 { 1 } else { 2 };
        pane.on_resize(columns, height + bar);
        pane
    }

    fn queued(after: &str, songs: usize) {
        let rows = (0..songs)
            .map(|i| Found {
                kind: "song".to_owned(),
                uri: format!("spotify:track:next{i}"),
                name: format!("Next {i} 日本語の長い長い曲名 and more of it"),
                by: "Band".to_owned(),
                duration_ms: 65_000,
                ..Found::default()
            })
            .collect();
        let after = after.to_owned();
        UpNext {
            after,
            rows,
            ..UpNext::default()
        }
        .save();
    }

    /// The rows from the heading on, without the links.
    fn section(pane: &Spotify) -> Vec<(u16, u16, String)> {
        let (columns, height) = pane.size;
        let mut frame = Frame::new(columns, height);
        pane.render(&mut frame);
        let text = |op: &rexkit_block::DrawOp| {
            let spans = op.spans.iter().map(|span| span.text.as_str());
            (op.y, op.x, spans.collect::<String>())
        };
        // Below the tabs, one of which has the same name.
        let body = 2..pane.body().1;
        let all = frame.ops.iter().filter(|op| body.contains(&op.y)).map(text);
        all.skip_while(|(.., text)| text != "Queue" && !text.starts_with("Earlier"))
            .collect()
    }

    #[test]
    fn fits_under_the_player_at_every_width() {
        queued("spotify:track:1", 10);
        for columns in [100, 80, 60, 44, 30] {
            let pane = playing(columns, 40);
            queued("spotify:track:1", 10);
            let shown = section(&pane);
            // The cover ends above row 19, and without one the status above row 15.
            let top = if columns >= 80 { 20 } else { 16 };
            assert_eq!(shown[0], (top, 3, "Queue".to_owned()), "{columns}");
            // Two lines and a square for each cover from 60 columns, as many songs as fit.
            let (songs, x) = match columns {
                // The song that plays takes the first place.
                100 | 80 => (7, 8),
                60 => (9, 8),
                _ => (10, 3),
            };
            let titles: Vec<_> = shown
                .iter()
                .filter(|(_, at, text)| *at == x && text.starts_with("Next"))
                .collect();
            assert_eq!(titles.len(), songs, "{columns}");
            for (y, _, text) in &titles {
                assert!(*y < 38, "{columns}");
                assert!(width(text) <= usize::from(columns) - 4, "{columns}: {text}");
                assert_eq!(text.ends_with("1:05"), columns >= 44, "{columns}: {text}");
            }
            let by = shown.iter().filter(|(.., text)| text.contains("Band"));
            assert_eq!(
                by.count(),
                if columns >= 60 { songs } else { 0 },
                "{columns}"
            );
        }
    }

    #[test]
    fn takes_as_many_songs_as_fit_and_at_least_three() {
        for (columns, height, songs) in [
            (60, 22, 2),
            (60, 21, 0),
            (60, 24, 4),
            // Room for three songs of two lines.
            (60, 25, 2),
            (59, 25, 5),
            (100, 25, 0),
            (100, 26, 2),
            (100, 60, 12),
        ] {
            let pane = playing(columns, height);
            queued("spotify:track:1", 12);
            let shown = section(&pane);
            let titles = shown.iter().filter(|(.., text)| text.starts_with("Next"));
            assert_eq!(titles.count(), songs, "{columns}x{height}");
        }
        // A short queue shows what there is.
        let pane = playing(50, 30);
        queued("spotify:track:1", 1);
        assert_eq!(section(&pane).iter().filter(|(_, x, _)| *x == 3).count(), 3);
    }

    #[test]
    fn goes_below_a_message() {
        let mut pane = playing(100, 30);
        queued("spotify:track:1", 10);
        pane.report.note = Some("x".repeat(150));
        let top = section(&pane)[0].0;
        assert_eq!(top, 23);
    }

    #[test]
    fn shows_nothing_of_another_song_or_when_nothing_plays() {
        let mut pane = playing(100, 30);
        queued("spotify:track:2", 5);
        assert_eq!(section(&pane).len(), 0);
        queued("spotify:track:1", 0);
        assert_eq!(section(&pane).len(), 0);
        queued("spotify:track:1", 5);
        pane.report.playback = None;
        assert_eq!(section(&pane).len(), 0);
    }

    #[test]
    fn asks_once_for_each_song_however_many_ticks() {
        let mut pane = playing(100, 30);
        let asked = || {
            let started = testing::started().into_iter();
            started.filter(|words| words[0] == "up-next").count()
        };
        for _ in 0..30 {
            pane.on_tick(1000);
        }
        assert_eq!(asked(), 1);
        report(|report| report.playback = Some(song("spotify:track:2")));
        pane.report = Report::load();
        for _ in 0..30 {
            pane.on_tick(1000);
        }
        assert_eq!(asked(), 2);
        assert_eq!(testing::started()[1], ["up-next", "spotify:track:2"]);
        // The queue was changed.
        UpNext::forget();
        pane.on_tick(1000);
        pane.on_tick(1000);
        assert_eq!(asked(), 3);
    }

    #[test]
    fn does_not_ask_where_it_would_not_show_or_while_waiting() {
        for case in 0..6 {
            let mut pane = playing(100, 30);
            UpNext::forget();
            match case {
                // Too short for the queue and for the line that names the next song.
                0 => pane.on_resize(100, 4),
                1 => pane.screen.view = View::Settings,
                2 => pane.screen.help = true,
                3 => pane.report.failures = 1,
                4 => pane.report.wait_until_ms = u64::MAX,
                _ => pane.report.playback = None,
            }
            pane.on_tick(1000);
            assert!(
                !testing::started().iter().any(|words| words[0] == "up-next"),
                "{case}"
            );
        }
    }

    #[test]
    fn a_pane_too_short_for_the_queue_names_the_next_song() {
        let mut pane = playing(100, 20);
        pane.on_tick(1000);
        assert_eq!(testing::started()[0], ["up-next", "spotify:track:1"]);
        queued("spotify:track:1", 3);
        let shown = testing::screen_of(&pane, 100, 20);
        assert!(shown.contains("Next: "), "{shown}");
        // The queue itself shows it in a taller one.
        pane.on_resize(100, 32);
        assert!(!testing::screen_of(&pane, 100, 32).contains("Next: "));
    }

    #[test]
    fn a_button_and_home_go_back_to_the_song_that_plays() {
        let mut pane = playing(100, 30);
        queued("spotify:track:1", 20);
        assert!(!testing::screen_of(&pane, 100, 30).contains("jump to now"));
        for back in ["Home", "click"] {
            pane.on_key(testing::key("j"));
            pane.on_key(testing::key("j"));
            let section = pane
                .section(pane.body())
                .map(|one| (one.top, one.jump(100)));
            let Some((top, Some((x, label, ())))) = section else {
                panic!("no button");
            };
            assert!(testing::screen_of(&pane, 100, 30).contains(label));
            if back == "Home" {
                pane.on_key(testing::key(back));
            } else {
                pane.on_mouse(testing::mouse(MouseKind::Down, x + 1, top));
            }
            assert!(!testing::screen_of(&pane, 100, 30).contains("jump to now"));
            assert_eq!(pane.screen.view, View::Player);
        }
    }

    #[test]
    fn only_a_new_pane_forgets_what_was_kept() {
        let mut pane = playing(100, 30);
        queued("spotify:track:1", 5);
        pane.on_init(Some(serde_json::json!({})));
        assert_eq!(UpNext::load().rows.len(), 5);
        pane.on_init(None);
        assert_eq!(UpNext::load().after, "");
    }

    #[test]
    fn a_click_on_the_heading_opens_the_queue_and_on_a_song_jumps_to_it() {
        // Three songs of two lines.
        for (y, song) in [
            (19, None),
            (20, None),
            // The song that plays.
            (21, None),
            (23, Some(3)),
            (26, Some(2)),
        ]
        .into_iter()
        .chain([(27, None)])
        {
            let mut pane = playing(100, 30);
            queued("spotify:track:1", 3);
            Listing::default().save();
            crate::once::forget();
            let before = testing::started().len();
            // Also under the cover.
            pane.on_mouse(testing::mouse(MouseKind::Down, 4, y));
            let skip = testing::started()
                .split_off(before)
                .into_iter()
                .find(|words| words[0] == "jump")
                .map(|words| (words[0].clone(), words[1].split(',').count()));
            let left = song.map(|songs| ("jump".to_owned(), songs));
            assert_eq!(skip, left, "{y}");
            assert_eq!(pane.screen.view == View::List, y == 20, "{y}");
            if y == 20 {
                assert_eq!(pane.screen.trail, [Source::Queue]);
                assert!(Listing::load().loading);
            }
        }
    }

    #[test]
    fn a_jump_to_a_song_of_liked_songs_stays_in_them() {
        let liked = "spotify:user:me:collection";
        let mut pane = playing(100, 30);
        report(|report| {
            if let Some(now) = &mut report.playback {
                liked.clone_into(&mut now.context);
            }
        });
        pane.report = Report::load();
        queued("spotify:track:1", 3);
        let mut next = UpNext::load();
        liked.clone_into(&mut next.context);
        for row in &mut next.rows {
            row.context = Some("spotify:album:a".to_owned());
        }
        assert!(store::save("upnext.json", &next).is_ok());
        pane.on_mouse(testing::mouse(MouseKind::Down, 10, 23));
        let context = Report::load().playback.map(|now| now.context);
        assert_eq!(context.as_deref(), Some(liked));
    }

    #[test]
    fn thirty_clicks_on_a_song_ask_for_it_once() {
        drop(playing(100, 30));
        queued("spotify:track:1", 3);
        let before = testing::started().len();
        // Rex starts the program anew for each.
        for _ in 0..30 {
            let mut pane = playing(100, 30);
            queued("spotify:track:1", 3);
            pane.on_mouse(testing::mouse(MouseKind::Down, 4, 23));
        }
        assert_eq!(testing::started().len() - before, 1);
    }

    fn row(id: &str) -> Found {
        Found {
            kind: "song".to_owned(),
            name: format!("Song {id}"),
            uri: format!("spotify:track:{id}"),
            by: "Band".to_owned(),
            ..Found::default()
        }
    }

    const MIX: &str = "spotify:playlist:p";

    /// A pane that plays song 28 of a playlist of `total`, with a window around it and `queue`.
    fn timeline(
        height: u16,
        total: u32,
        queue: &[&str],
        change: impl FnOnce(&mut Playback),
    ) -> Spotify {
        let mut pane = playing(100, height);
        report(|report| {
            let mut now = song("spotify:track:28");
            now.title = "Song 28".to_owned();
            now.context = MIX.to_owned();
            change(&mut now);
            report.playback = Some(now);
        });
        pane.report = Report::load();
        let songs = (8..total.min(50)).map(|at| Found {
            at,
            ..row(&(at + 1).to_string())
        });
        UpNext {
            after: "spotify:track:28".to_owned(),
            context: MIX.to_owned(),
            rows: queue.iter().map(|id| row(id)).collect(),
            sources: Vec::new(),
            before: Vec::new(),
            window: Window {
                stops: None,
                context: MIX.to_owned(),
                name: "Mix".to_owned(),
                total,
                at: 27,
                rows: songs
                    .map(|mut one| {
                        // Song 28 is the one that plays.
                        if one.at == 27 {
                            one.uri = "spotify:track:28".to_owned();
                        }
                        one
                    })
                    .collect(),
            },
        }
        .save();
        pane
    }

    /// The headings, songs and marker of the section, from the top.
    fn titles(pane: &Spotify) -> Vec<String> {
        section(pane)
            .into_iter()
            .filter(|(_, x, text)| (*x == 3 || *x == 8) && !text.starts_with('░'))
            .map(|(.., text)| {
                text.split("  ")
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_owned()
            })
            .filter(|text| !text.is_empty() && text != "Band")
            .collect()
    }

    #[test]
    fn shows_the_playlist_around_the_song_that_plays_with_numbers() {
        let pane = timeline(44, 300, &["q"], |_| {});
        assert_eq!(
            titles(&pane)[..6],
            [
                "Queue",
                "25. Song 25",
                "26. Song 26",
                "27. Song 27",
                "28. Song 28",
                "29. Song 29"
            ]
        );
        let marked = section(&pane)
            .into_iter()
            .filter(|(_, x, text)| *x == 1 && text == "▸");
        assert_eq!(marked.count(), 1);
    }

    #[test]
    fn with_shuffle_on_the_queue_follows_under_its_own_heading() {
        let pane = timeline(44, 300, &["q", "r"], |now| now.shuffle = true);
        assert_eq!(
            titles(&pane),
            [
                "Earlier in Mix",
                "25. Song 25",
                "26. Song 26",
                "27. Song 27",
                "Song 28",
                "Up next · shuffled",
                "Song q",
                "Song r",
            ]
        );
    }

    #[test]
    fn without_a_playlist_there_is_only_the_queue() {
        for context in ["", "spotify:artist:a"] {
            let pane = timeline(44, 300, &["q"], |now| context.clone_into(&mut now.context));
            let mut next = UpNext::load();
            if context.is_empty() {
                next.window = Window::default();
                next.save();
            }
            assert_eq!(titles(&pane), ["Queue", "Song 28", "Song q"], "{context}");
        }
    }

    #[test]
    fn marks_the_end_where_its_last_song_is_in_sight() {
        let marker = |pane: &Spotify| titles(pane).into_iter().find(|text| text.contains("End"));
        let pane = timeline(44, 29, &["3", "y"], |_| {});
        let says = "── End of Mix · what follows isn't in it ──";
        assert_eq!(marker(&pane).as_deref(), Some(says));
        // The queue's "3" is not in the window, so it counts as not of it, as "y" does.
        assert_eq!(titles(&pane).last().map(String::as_str), Some("Song y"));
        let pane = timeline(44, 29, &["y"], |now| "context".clone_into(&mut now.repeat));
        let says = "── End of Mix · repeat is on, so it starts over ──";
        assert_eq!(marker(&pane).as_deref(), Some(says));
        assert_eq!(titles(&pane).last().map(String::as_str), Some(says));
        // Not in sight, or not in order.
        assert_eq!(marker(&timeline(44, 300, &[], |_| {})), None);
        let shuffled = timeline(44, 29, &[], |now| now.shuffle = true);
        assert_eq!(marker(&shuffled), None);
        let one = timeline(44, 29, &[], |now| "track".clone_into(&mut now.repeat));
        assert_eq!(marker(&one), None);
    }

    #[test]
    fn the_wheel_and_keys_scroll_until_the_song_changes() {
        // Room for three songs of two lines.
        let mut pane = timeline(30, 300, &[], |_| {});
        let at_start = ["27. Song 27", "28. Song 28", "29. Song 29"];
        assert_eq!(titles(&pane)[1..], at_start);
        let wheel = |pane: &mut Spotify, kind, y| pane.on_mouse(testing::mouse(kind, 10, y));
        wheel(&mut pane, MouseKind::ScrollDown, 22);
        assert_eq!(titles(&pane)[1], "28. Song 28");
        for _ in 0..40 {
            pane.on_key(testing::key("k"));
        }
        assert_eq!(titles(&pane)[1], "9. Song 9");
        pane.on_key(testing::key("j"));
        assert_eq!(titles(&pane)[1], "10. Song 10");
        // Not from above the section, such as over the volume.
        wheel(&mut pane, MouseKind::ScrollDown, 11);
        assert_eq!(titles(&pane)[1], "10. Song 10");
        // Another song brings it back.
        report(|report| {
            if let Some(now) = &mut report.playback {
                now.uri = "spotify:track:29".to_owned();
            }
        });
        pane.report = Report::load();
        let mut next = UpNext::load();
        next.after = "spotify:track:29".to_owned();
        next.window.at = 28;
        next.save();
        assert_eq!(titles(&pane)[1..3], ["28. Song 28", "29. Song 29"]);
    }

    #[test]
    fn a_click_jumps_to_a_song_before_or_after_and_not_to_the_one_that_plays() {
        let started = |y: u16| {
            let mut pane = timeline(44, 29, &["y"], |_| {});
            while crate::state::Queue::pop().is_some() {}
            let before = testing::started().len();
            pane.on_mouse(testing::mouse(MouseKind::Down, 10, y));
            let queued = crate::state::Queue::pop().map(|words| words.join(" "));
            queued.or_else(|| {
                let new = testing::started().split_off(before);
                new.first().map(|words| words.join(" "))
            })
        };
        let line = |name: &str| {
            let pane = timeline(44, 29, &["y"], |_| {});
            let found = section(&pane)
                .into_iter()
                .find(|(.., text)| text.contains(name));
            found.map_or(0, |(y, ..)| y)
        };
        let uri = |id: &str| row(id).uri;
        let from_26 = format!(
            "jump {},{},{},{},{}",
            uri("26"),
            uri("27"),
            uri("28"),
            uri("29"),
            uri("y")
        );
        assert_eq!(started(line("Song 26")), Some(from_26));
        // Either line of a row.
        let from_29 = format!("jump {},{}", uri("29"), uri("y"));
        assert_eq!(started(line("Song 29") + 1), Some(from_29));
        assert_eq!(started(line("Song 28")), None);
        assert_eq!(started(line("End of")), None);
        // Past the end is no part of the playlist.
        assert_eq!(started(line("Song y")), Some(format!("songs {}", uri("y"))));
    }

    /// The top songs, held by Jukebox, with the one at `at` playing.
    fn held_at(songs: u32, at: u32, next: Option<u32>) -> Spotify {
        let mut pane = playing(100, 80);
        let rows = (0..songs).map(|at| row(&at.to_string())).collect();
        held::keep(
            &Source::TopSongs,
            rows,
            usize::try_from(at).unwrap_or(0),
            next,
        );
        let uri = row(&at.to_string()).uri;
        report(|report| report.playback = Some(song(&uri)));
        pane.report = Report::load();
        UpNext {
            after: uri.clone(),
            window: held::window(&uri, at).unwrap_or_default(),
            ..UpNext::default()
        }
        .save();
        pane
    }

    fn click(pane: &mut Spotify, name: &str) -> Vec<String> {
        let (y, ..) = section(pane)
            .into_iter()
            .find(|(.., text)| text.ends_with(name) || text.contains(&format!("{name}  ")))
            .unwrap_or_default();
        pane.on_mouse(testing::mouse(MouseKind::Down, 10, y));
        let new = testing::started().pop().unwrap_or_default();
        new.get(1)
            .map(|uris| uris.split(',').map(ToOwned::to_owned).collect())
            .unwrap_or_default()
    }

    #[test]
    fn a_click_late_in_a_short_queue_leaves_only_what_showed() {
        // What Spotify tells of songs sent by themselves: twenty, and no list around them.
        let mut pane = playing(100, 80);
        queued("spotify:track:1", 20);
        assert_eq!(
            click(&mut pane, "Next 16 日本語の長い長い曲名 and more of it").len(),
            4
        );
    }

    #[test]
    fn a_held_list_shows_both_sides_and_a_click_sends_it_on_from_there() {
        let mut pane = held_at(100, 52, None);
        let shown = titles(&pane);
        assert_eq!(shown[..2], ["Queue", "50. Song 49"]);
        assert!(shown.contains(&"77. Song 76".to_owned()), "{shown:?}");
        // A later song, and an earlier one, with a whole send from there.
        let sent = click(&mut pane, "Song 55");
        assert_eq!((sent.len(), sent[0].as_str()), (45, "spotify:track:55"));
        let mut pane = held_at(100, 30, None);
        crate::once::forget();
        let sent = click(&mut pane, "Song 28");
        assert_eq!((sent.len(), sent[0].as_str()), (50, "spotify:track:28"));
        assert_eq!(sent[49], "spotify:track:77");
    }

    #[test]
    fn a_held_list_says_where_what_was_sent_stops() {
        // Whether the line shows once scrolled to the end, and what is above it.
        let above = |mut pane: Spotify| {
            for _ in 0..80 {
                pane.on_key(testing::key("j"));
            }
            let shown = titles(&pane);
            let at = shown.iter().position(|text| text.contains("Stops here"));
            at.map(|at| shown[at - 1].clone())
        };
        // Sent from 45, so up to 94.
        assert_eq!(
            above(held_at(100, 45, None)).as_deref(),
            Some("95. Song 94")
        );
        // Nothing comes after the last song sent here.
        assert_eq!(above(held_at(100, 50, None)), None);
        // With more to load, scrolling asks for nothing.
        assert!(!testing::started().iter().any(|words| words[0] == "more"));
    }
}
