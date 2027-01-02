//! What was picked from searches, listed as in Spotify: in a box that drops from the search box of
//! the top bar, and on the empty search screen. It is kept on this computer only, can be cleared,
//! and can be turned off in the settings.

use super::suggest;
use super::{
    chrome::{accent_fill, on_text, quiet_fill},
    list::TEXT_X,
    popup::lighter,
    Mode, Spotify, View,
};
use crate::store::now_ms;
use crate::{
    api::{Found, Source},
    library, settings, store,
};
use rexkit_block::{
    widgets::{truncate, width},
    Frame, KeyEvent, MouseEvent, MouseKind, Style,
};
use std::fs;

const FILE: &str = "recent.json";
const MOST: usize = 10;
const CLEAR: &str = " Clear recent searches ";
/// What that says after one click. As wide, so the second lands on it.
const SURE: &str = " Click again to clear  ";
const FORGET: &str = " × ";
/// What the box says with nothing to list, and while the searches aren't kept.
const NONE_YET: &str = "Your picks will show here.";
const OFF: &str = "Type to search, or paste a link.";
/// The empty line above the heading, and its own.
const ABOVE: u16 = 2;
const HINT: &str = "↑↓ Navigate · Enter Search";
/// The widths of the box that drops from the search box.
const BOX: (u16, u16) = (40, 72);

/// Where a list of them is drawn.
struct Place {
    /// The column of the covers, and the one that everything ends before.
    left: u16,
    right: u16,
    /// The row above the heading.
    top: u16,
    /// The empty lines between rows.
    gap: u16,
    /// The color under it, where it isn't the pane's.
    ground: Option<String>,
}

impl Place {
    /// The column of the button that forgets a row.
    const fn forget_at(&self) -> u16 {
        self.right.saturating_sub(5)
    }

    fn on(&self, style: Style) -> Style {
        match &self.ground {
            Some(ground) => style.bg(ground.clone()),
            None => style,
        }
    }
}

/// What of a list a click was on.
enum Hit {
    Row(usize),
    Forget(usize),
    Clear,
}

/// The picks, the latest first. None while they are off.
pub(super) fn kept() -> Vec<Found> {
    if settings::get().recent_off {
        return Vec::new();
    }
    stored()
}

/// What is on disk, which turning them off doesn't remove. An older file, of the words that were
/// searched for, reads as empty.
pub(super) fn stored() -> Vec<Found> {
    store::read(&store::path(FILE)).unwrap_or_default()
}

fn save(all: &[Found]) {
    // If this fails, the list is as it was.
    let _ = store::write(&store::path(FILE), &all);
}

/// Notes what was picked.
pub(super) fn keep(found: &Found) {
    if settings::get().recent_off || found.uri.is_empty() {
        return;
    }
    let mut all = kept();
    all.retain(|one| one.uri != found.uri);
    all.insert(0, found.clone());
    all.truncate(MOST);
    save(&all);
}

/// Forgets them all, also while they are off.
pub(super) fn clear() {
    let _ = fs::remove_file(store::path(FILE));
}

/// The line under a name, such as `Song · Cuco`.
fn about(found: &Found) -> String {
    let mut kind = found.kind.clone();
    if let Some(first) = kind.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    if found.by.is_empty() {
        kind
    } else {
        format!("{kind} · {}", found.by)
    }
}

impl Spotify {
    /// Notes `found` where it was picked from a search.
    pub(super) fn note_search_pick(&self, found: &Found) {
        if matches!(self.screen.trail.last(), Some(Source::Search { .. })) {
            keep(found);
        }
    }

    /// Those that fit in `lines`, from the row above the heading to the button.
    fn fitting(&self, lines: u16, gap: u16) -> Vec<Found> {
        let mut all = kept();
        // The heading, and below the rows a gap and the button.
        let room = lines.saturating_sub(ABOVE + 2);
        all.truncate(usize::from((room + gap) / (self.row_height() + gap)));
        all
    }

    /// The picks that the screen lists: only before anything was searched for.
    fn listed(&self) -> Vec<Found> {
        let empty = self.screen.view == View::List
            && self.screen.trail.is_empty()
            && self.listing().source.is_none();
        if !empty {
            return Vec::new();
        }
        // A line is left under the rows.
        self.fitting(self.body().1.saturating_sub(self.rows_from() + 1), 0)
    }

    fn screen_place(&self) -> Place {
        Place {
            left: 3,
            right: self.body().0.saturating_sub(1),
            top: self.rows_from(),
            gap: 0,
            ground: None,
        }
    }

    /// The covers of those that show.
    pub(super) fn recent_thumbs(&self) -> Vec<String> {
        let all = if self.screen.dropdown.is_some() {
            self.dropped().0
        } else {
            self.listed()
        };
        all.into_iter().map(|found| found.image).collect()
    }

    /// Draws them from row `top`, where the rows of a search would be.
    pub(super) fn draw_recent(&self, frame: &mut Frame, top: u16) {
        let all = self.listed();
        let browsing = matches!(self.screen.mode, Mode::Browse);
        let selected = browsing.then(|| self.screen.recent_at.min(all.len().saturating_sub(1)));
        let place = Place {
            top,
            ..self.screen_place()
        };
        self.draw_picks(frame, &place, &all, selected);
    }

    fn draw_picks(&self, frame: &mut Frame, place: &Place, all: &[Found], selected: Option<usize>) {
        if all.is_empty() {
            return;
        }
        let bold = place.on(Style::plain().bold());
        let heading = truncate("Recent searches", usize::from(place.right - place.left));
        frame.print_styled(place.left, place.top + 1, heading, bold);
        let y = self.draw_rows(frame, place, all, selected, true);
        let button = place
            .ground
            .as_ref()
            .map_or_else(quiet_fill, |ground| quiet_fill().bg(lighter(ground, 32)));
        let says = if self.screen.clearing { SURE } else { CLEAR };
        frame.print_styled(place.left, y - place.gap + 1, says, button);
    }

    /// Draws a row for each of `all`, with a button to forget it where `forgets`. Returns the row
    /// under them and their gap.
    fn draw_rows(
        &self,
        frame: &mut Frame,
        place: &Place,
        all: &[Found],
        selected: Option<usize>,
        forgets: bool,
    ) -> u16 {
        let bold = place.on(Style::plain().bold());
        let dim = place.on(Style::plain().dim());
        let tall = self.row_height();
        let covers = (tall > 1).then(|| (self.thumbs(), self.marks_pictures()));
        let x = place.left + if tall > 1 { TEXT_X - 3 } else { 0 };
        let room = usize::from(place.forget_at().saturating_sub(x + 1));
        let mut y = place.top + ABOVE;
        for (at, found) in all.iter().enumerate() {
            let style = if selected == Some(at) {
                accent_fill()
            } else {
                bold.clone()
            };
            if let Some((thumbs, pictures)) = &covers {
                if !thumbs.draw(frame, place.left, y, &found.image, *pictures) {
                    for row in y..y + tall {
                        frame.print_styled(place.left, row, "░░░░", dim.clone());
                    }
                }
                frame.print_styled(x, y, truncate(&found.name, room), style);
                frame.print_styled(x, y + 1, truncate(&about(found), room), dim.clone());
            } else {
                let says = format!("{} · {}", found.name, about(found));
                frame.print_styled(x, y, truncate(&says, room), style);
            }
            if forgets {
                frame.print_styled(place.forget_at(), y, FORGET, dim.clone());
            }
            y += tall + place.gap;
        }
        y
    }

    /// The button under what was found, and the row that it is on.
    fn all_button(place: &Place, query: &str) -> String {
        let room = usize::from(place.right - place.left);
        truncate(&format!(" View all results for ‘{query}’ "), room)
    }

    /// The row of that button, under `count` rows.
    fn all_row(&self, place: &Place, count: usize) -> u16 {
        let count = u16::try_from(count).unwrap_or(0);
        let rows = (count * (self.row_height() + place.gap)).max(1 + place.gap);
        place.top + ABOVE + rows + 1 - place.gap
    }

    /// What was found for the typed words, as far as it fits in `lines`.
    fn found_rows(&self, query: &str, lines: u16, gap: u16) -> Vec<Found> {
        let mut all = suggest::found(query).map_or_else(Vec::new, |listing| listing.rows);
        let room = lines.saturating_sub(ABOVE + 2);
        all.truncate(usize::from((room + gap) / (self.row_height() + gap)));
        all
    }

    fn draw_found(&self, frame: &mut Frame, place: &Place, query: &str, at: usize) {
        let (all, ..) = self.dropped();
        let dim = place.on(Style::plain().dim());
        frame.print_styled(place.left, place.top + 1, HINT, dim.clone());
        if all.is_empty() {
            let says = match suggest::found(query) {
                _ if suggest::unasked(query).is_some() => {
                    suggest::unasked(query).unwrap_or_default().to_owned()
                }
                Some(listing) if !listing.loading => {
                    listing.problem.unwrap_or_else(|| "No results.".to_owned())
                }
                // Nothing is asked while Spotify limits requests.
                _ => self.limited().unwrap_or_else(|| "Looking…".to_owned()),
            };
            let room = usize::from(place.right - place.left);
            frame.print_styled(place.left, place.top + ABOVE, truncate(&says, room), dim);
        } else {
            self.draw_rows(frame, place, &all, at.checked_sub(1), false);
        }
        let button = place
            .ground
            .as_ref()
            .map_or_else(quiet_fill, |ground| quiet_fill().bg(lighter(ground, 32)));
        let row = self.all_row(place, all.len());
        frame.print_styled(place.left, row, Self::all_button(place, query), button);
    }

    /// What of the list at `place` is under the pointer.
    fn hit(&self, place: &Place, all: &[Found], event: &MouseEvent) -> Option<Hit> {
        let line = event.y.checked_sub(place.top + ABOVE)?;
        let tall = self.row_height();
        let step = tall + place.gap;
        let row = usize::from(line / step);
        let column = usize::from(event.x);
        let under = (u16::try_from(all.len()).unwrap_or(0) * step + 1).saturating_sub(place.gap);
        let Some(found) = all.get(row).filter(|_| line % step < tall) else {
            let left = usize::from(place.left);
            let on = line == under && (left..left + width(CLEAR)).contains(&column);
            return on.then_some(Hit::Clear);
        };
        let forget = usize::from(place.forget_at());
        if (forget..forget + width(FORGET)).contains(&column) {
            return Some(Hit::Forget(row));
        }
        let text = if tall > 1 {
            let longest = width(&found.name).max(width(&about(found)));
            usize::from(TEXT_X - 3) + longest
        } else {
            width(&found.name) + 3 + width(&about(found))
        };
        on_text(event.x, place.left, &" ".repeat(text)).then_some(Hit::Row(row))
    }

    /// The box that drops from the search box: what it lists, where, and its own corner and size.
    fn dropped(&self) -> (Vec<Found>, Place, (u16, u16, u16, u16)) {
        let pane = self.size.0;
        let (at, wide) = self.search_place().unwrap_or((1, pane));
        let wide = wide.clamp(BOX.0.min(pane), BOX.1.min(pane));
        let x = at.min((pane + 1).saturating_sub(wide));
        let y = self.areas_for(self.size).top + 1;
        // A line of the box is left under the button.
        let lines = self.size.1.saturating_sub(y + 1);
        let query = self.suggesting();
        let all = query.as_ref().map_or_else(
            || self.fitting(lines, 1),
            |query| self.found_rows(query, lines, 1),
        );
        let count = u16::try_from(all.len()).unwrap_or(0);
        // The rows with the gaps between them, then a gap, the button and the edge. Or one line
        // that says there is none, and the edge.
        let tall = if count > 0 {
            ABOVE + count * (self.row_height() + 1) - 1 + 3
        } else {
            // The button to view all is under the line that says there is nothing yet.
            ABOVE + 2 + 2 * u16::from(query.is_some())
        };
        let place = Place {
            left: x + 2,
            right: x + wide - 1,
            top: y,
            gap: 1,
            ground: Some(settings::get().palette().button.to_owned()),
        };
        (all, place, (x, y, wide, tall))
    }

    pub(super) fn draw_dropdown(&self, frame: &mut Frame) {
        let Some(at) = self.screen.dropdown else {
            return;
        };
        let (all, place, (x, y, wide, tall)) = self.dropped();
        let blank = " ".repeat(usize::from(wide));
        for row in y..y + tall {
            frame.print_styled(x, row, blank.clone(), place.on(Style::plain()));
        }
        if let Some(query) = self.suggesting() {
            return self.draw_found(frame, &place, &query, at);
        }
        if all.is_empty() {
            let (says, row) = if settings::get().recent_off {
                (OFF, y + 1)
            } else {
                let bold = place.on(Style::plain().bold());
                frame.print_styled(place.left, y + 1, "Recent searches", bold);
                (NONE_YET, y + ABOVE)
            };
            let room = usize::from(place.right - place.left);
            let dim = place.on(Style::plain().dim());
            frame.print_styled(place.left, row, truncate(says, room), dim);
        }
        self.draw_picks(frame, &place, &all, at.checked_sub(1));
    }

    /// Opens the box under the search box, over what shows. Where there is no top bar, the search
    /// screen opens instead.
    pub(super) fn drop_or_search(&mut self) {
        self.screen.help = false;
        self.screen.menu = None;
        if self.has_topbar() {
            // Words searched for stay with their results; anywhere else the box starts empty.
            let searched = self.screen.view == View::List
                && matches!(self.screen.trail.last(), Some(Source::Search { .. }));
            if !searched {
                self.screen.input.set(String::new());
            }
            self.screen.typed_ms = 0;
            self.screen.dropdown = Some(0);
        } else {
            self.search();
        }
    }

    /// Takes every key while the box is open. Typing stays in it, over what shows.
    pub(super) fn dropdown_key(&mut self, event: &KeyEvent) {
        let all = self.dropped().0;
        let at = self.screen.dropdown.unwrap_or(0).min(all.len());
        let typed = self.suggesting();
        self.screen.clearing = false;
        match event.key.as_str() {
            "Esc" => self.screen.dropdown = None,
            "Up" => self.screen.dropdown = Some(at.saturating_sub(1)),
            "Down" => self.screen.dropdown = Some((at + 1).min(all.len())),
            "Enter" => match at.checked_sub(1) {
                Some(row) => {
                    self.screen.dropdown = None;
                    self.pick_recent(&all[row], false);
                }
                None if typed.is_some() => self.view_all(),
                None => {
                    self.screen.dropdown = None;
                    self.search();
                }
            },
            "Delete" if at > 0 && typed.is_none() => {
                Self::forget(at - 1);
                self.screen.dropdown = Some(at.min(kept().len()));
            }
            // It is open already.
            "/" if typed.is_none() => {}
            _ => {
                let before = self.screen.input.text().to_string();
                self.screen.input.on_key(event);
                if self.screen.input.text() != before {
                    self.screen.typed_ms = now_ms();
                    self.screen.dropdown = Some(0);
                }
            }
        }
    }

    /// A press while the box is open. One outside of it closes it.
    pub(super) fn dropdown_mouse(&mut self, event: &MouseEvent) {
        if event.kind != MouseKind::Down {
            return;
        }
        let (all, place, (x, y, wide, tall)) = self.dropped();
        let inside = (x..x + wide).contains(&event.x) && (y..y + tall).contains(&event.y);
        if !inside {
            // The search box keeps it open. The other buttons of the top bar do their own.
            if !self.on_search_box(event) {
                self.screen.dropdown = None;
                self.topbar_mouse(event);
            }
            return;
        }
        let found = self.suggesting();
        if let Some(query) = &found {
            let left = usize::from(place.left);
            let button = left..left + width(&Self::all_button(&place, query));
            if event.y == self.all_row(&place, all.len()) && button.contains(&usize::from(event.x))
            {
                return self.view_all();
            }
        }
        let sure = std::mem::take(&mut self.screen.clearing);
        match self.hit(&place, &all, event) {
            // Nothing found is there to forget.
            Some(Hit::Forget(row)) if found.is_some() => {
                self.screen.dropdown = None;
                self.pick_recent(&all[row], false);
            }
            Some(Hit::Clear) if found.is_some() => {}
            Some(Hit::Row(row)) => {
                self.screen.dropdown = None;
                self.pick_recent(&all[row], false);
            }
            Some(Hit::Forget(row)) => Self::forget(row),
            Some(Hit::Clear) => self.clear_picks(sure),
            None => {}
        }
    }

    /// What a click on a song does, or on anything else that was found.
    fn pick_recent(&mut self, found: &Found, to_player: bool) {
        keep(found);
        self.screen.mode = Mode::Browse;
        if let Some(source) = library::source_of(found) {
            return self.open(source);
        }
        self.show_picked(found);
        let context = found.context.as_deref().unwrap_or_default();
        let from = found.resume_ms.to_string();
        self.start_playing(&["start", &found.uri, context, &from]);
        if to_player {
            self.show(View::Player);
        }
    }

    fn clear_picks(&mut self, sure: bool) {
        if sure {
            clear();
        } else {
            self.screen.clearing = true;
        }
    }

    fn forget(at: usize) {
        let mut rest = kept();
        if at < rest.len() {
            rest.remove(at);
            save(&rest);
        }
    }

    /// `true` if the key was for them.
    pub(super) fn recent_key(&mut self, event: &KeyEvent) -> bool {
        let all = self.listed();
        if all.is_empty() || event.ctrl || event.alt {
            return false;
        }
        let last = all.len() - 1;
        let at = self.screen.recent_at.min(last);
        if matches!(self.screen.mode, Mode::Search) {
            // From the box down into them.
            if event.key != "Down" {
                return false;
            }
            self.screen.mode = Mode::Browse;
            self.screen.recent_at = 0;
            return true;
        }
        match event.key.as_str() {
            "Up" | "k" if at == 0 => self.screen.mode = Mode::Search,
            "Up" | "k" => self.screen.recent_at = at - 1,
            "Down" | "j" => self.screen.recent_at = (at + 1).min(last),
            "Enter" => self.pick_recent(&all[at], true),
            "x" => Self::forget(at),
            _ => return false,
        }
        true
    }

    /// `true` if the event was for them.
    pub(super) fn recent_mouse(&mut self, event: &MouseEvent) -> bool {
        let all = self.listed();
        if all.is_empty() || event.kind != MouseKind::Down {
            return false;
        }
        let sure = std::mem::take(&mut self.screen.clearing);
        match self.hit(&self.screen_place(), &all, event) {
            Some(Hit::Row(row)) => self.pick_recent(&all[row], true),
            Some(Hit::Forget(row)) => Self::forget(row),
            Some(Hit::Clear) => self.clear_picks(sure),
            None => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        state::Listing,
        testing::{self, key},
    };
    use rexkit_block::RexBlock;

    fn press(pane: &mut Spotify, keys: &[&str]) {
        for key in keys {
            pane.on_key(testing::key(key));
        }
    }

    fn found(kind: &str, name: &str) -> Found {
        Found {
            kind: kind.to_owned(),
            name: name.to_owned(),
            by: "Who".to_owned(),
            uri: format!("spotify:{kind}:{name}"),
            ..Found::default()
        }
    }

    fn names() -> Vec<String> {
        kept().into_iter().map(|found| found.name).collect()
    }

    /// The empty search screen, after albums of these names were picked.
    fn pane(picks: &[&str]) -> Spotify {
        let mut pane = testing::pane();
        pane.on_resize(80, 30);
        for name in picks {
            keep(&found("album", name));
        }
        press(&mut pane, &["/"]);
        pane
    }

    #[test]
    fn keeps_the_last_ten_once_each() {
        testing::login();
        for at in 0..12 {
            keep(&found("song", &format!("q{at}")));
        }
        keep(&found("song", "q5"));
        keep(&Found::default());
        let all = names();
        assert_eq!(
            (all.len(), all[0].as_str(), all[1].as_str()),
            (10, "q5", "q11")
        );
    }

    #[test]
    fn the_words_of_an_older_file_are_left_out() {
        testing::login();
        assert!(store::write(&store::path(FILE), &["words"]).is_ok());
        assert_eq!(stored(), Vec::new());
    }

    #[test]
    fn nothing_is_kept_or_shown_while_off() {
        let pane = pane(&["old"]);
        assert!(testing::screen_of(&pane, 80, 30).contains("Album · Who"));
        assert!(settings::update(|settings| settings.recent_off = true).is_ok());
        keep(&found("song", "new"));
        assert!(!testing::screen_of(&pane, 80, 30).contains("Recent searches"));
        assert!(settings::update(|settings| settings.recent_off = false).is_ok());
        assert_eq!(names(), ["old"]);
    }

    #[test]
    fn what_is_picked_from_a_search_is_noted_and_can_be_picked_again() {
        let mut pane = testing::pane();
        pane.on_resize(80, 30);
        pane.open(Source::Search {
            query: "al".to_owned(),
            tab: crate::api::Tab::All,
        });
        Listing::update(|listing| {
            listing.loading = false;
            listing.rows = vec![found("album", "Al")];
        });
        pane.screen.mode = Mode::Browse;
        press(&mut pane, &["Enter"]);
        assert_eq!(names(), ["Al"]);
        keep(&found("album", "Be"));
        let mut pane = self::pane(&[]);
        press(&mut pane, &["Down", "Down", "Down", "Up", "Down", "Enter"]);
        assert_eq!(names(), ["Al", "Be"]);
        assert!(matches!(
            pane.screen.trail.last(),
            Some(Source::Album { .. })
        ));
    }

    #[test]
    fn keys_move_through_them_and_forget_one() {
        let mut pane = pane(&["a", "b"]);
        // Up from the first goes back to the box, and other keys pass.
        press(&mut pane, &["Down", "k"]);
        assert!(matches!(pane.screen.mode, Mode::Search));
        press(&mut pane, &["Down", "j", "x"]);
        assert_eq!(names(), ["b"]);
        assert!(!pane.recent_key(&key("q")));
    }

    #[test]
    fn a_song_that_is_picked_plays() {
        let mut pane = testing::pane();
        pane.on_resize(80, 30);
        keep(&found("song", "s"));
        press(&mut pane, &["/", "Down", "Enter"]);
        assert_eq!(pane.screen.view, View::Player);
        assert!(testing::started().iter().any(|words| words[0] == "start"));
    }

    #[test]
    fn a_click_picks_forgets_or_clears() {
        for width in [80, 40] {
            let mut pane = pane(&["a", "b"]);
            pane.on_resize(width, 30);
            let click = |pane: &mut Spotify, x, y| {
                pane.on_mouse(testing::mouse(MouseKind::Down, x, y));
            };
            let top = pane.rows_from() + ABOVE;
            let tall = pane.row_height();
            // Beside a row, above them, and under the button is nothing.
            click(&mut pane, width - 12, top);
            click(&mut pane, 3, top - 1);
            click(&mut pane, 3, top + 2 * tall + 2);
            assert_eq!(names(), ["b", "a"]);
            let forget = pane.screen_place().forget_at() + 1;
            click(&mut pane, forget, top);
            assert_eq!(names(), ["a"]);
            // Clearing takes a second click.
            click(&mut pane, 4, top + tall + 1);
            assert_eq!(names(), ["a"]);
            click(&mut pane, 4, top + tall + 1);
            assert_eq!(names(), Vec::<String>::new());
            keep(&found("album", "c"));
            click(&mut pane, 3, top);
            assert!(matches!(
                pane.screen.trail.last(),
                Some(Source::Album { .. })
            ));
            clear();
        }
    }

    /// A wide pane with the top bar, whose box has dropped over the home screen.
    fn dropped(picks: &[&str]) -> Spotify {
        assert!(settings::update(|set| {
            set.layout = settings::Layout::Spotify;
            set.set_theme(crate::theme::Theme::Spotify);
        })
        .is_ok());
        let mut pane = testing::pane();
        pane.on_resize(120, 40);
        for name in picks {
            keep(&found("album", name));
        }
        pane.screen.view = View::Home;
        press(&mut pane, &["/"]);
        pane
    }

    fn click_on(pane: &mut Spotify, text: &str, right: u16) {
        let mut frame = Frame::new(120, 40);
        pane.render(&mut frame);
        let mut ops = frame.ops.iter().rev();
        let op = ops.find(|op| testing::text_of(op).contains(text));
        let (x, y) = op.map_or((0, 0), |op| (op.x, op.y));
        pane.on_mouse(testing::mouse(MouseKind::Down, x + right, y));
    }

    #[test]
    fn the_box_drops_over_what_shows() {
        let pane = dropped(&["a"]);
        assert_eq!(
            (pane.screen.view, pane.screen.dropdown),
            (View::Home, Some(0))
        );
        let shown = testing::screen_of(&pane, 120, 40);
        assert!(shown.contains("Album · Who"), "{shown}");
        assert_eq!(pane.recent_thumbs().len(), 1);
    }

    #[test]
    fn keys_in_the_box_pick_forget_and_close() {
        let mut pane = dropped(&["a", "b"]);
        press(&mut pane, &["Down", "Down", "Down", "Up", "Delete"]);
        assert_eq!(names(), ["a"].map(str::to_owned).to_vec());
        press(&mut pane, &["Esc"]);
        assert_eq!((pane.screen.view, pane.screen.dropdown), (View::Home, None));
        press(&mut pane, &["/", "Down", "Enter"]);
        assert!(matches!(
            pane.screen.trail.last(),
            Some(Source::Album { .. })
        ));
        // A second `/` does nothing. Typing stays in the box, over what shows, and `enter` with
        // nothing typed or chosen goes on to the search screen.
        let mut pane = dropped(&[]);
        press(&mut pane, &["/"]);
        assert_eq!(pane.screen.dropdown, Some(0));
        press(&mut pane, &["q"]);
        assert_eq!(
            (pane.screen.input.text().to_string(), pane.screen.dropdown),
            ("q".to_owned(), Some(0))
        );
        assert_eq!(pane.screen.view, View::Home);
        let mut pane = dropped(&[]);
        press(&mut pane, &["Enter"]);
        assert!(matches!(pane.screen.mode, Mode::Search));
        // With the last one forgotten it stays, and says that there is none.
        clear();
        let mut pane = dropped(&["c"]);
        press(&mut pane, &["Down", "Delete"]);
        assert_eq!(pane.screen.dropdown, Some(0));
        pane.on_resize(120, 40);
        let shown = testing::screen_of(&pane, 120, 40);
        assert!(shown.contains(NONE_YET), "{shown}");
        assert!(settings::update(|set| set.recent_off = true).is_ok());
        pane.on_resize(120, 40);
        let shown = testing::screen_of(&pane, 120, 40);
        assert!(shown.contains(OFF) && !shown.contains("Recent searches"));
    }

    #[test]
    fn clicks_in_the_box_and_beside_it() {
        let mut pane = dropped(&["a", "b"]);
        // Its own empty part does nothing, and neither does the wheel.
        click_on(&mut pane, "Recent searches", 0);
        pane.on_mouse(testing::mouse(MouseKind::ScrollDown, 60, 10));
        assert_eq!(pane.screen.dropdown, Some(0));
        click_on(&mut pane, FORGET, 1);
        assert_eq!(names().len(), 1);
        pane.on_mouse(testing::mouse(MouseKind::Down, 2, 30));
        assert_eq!((pane.screen.view, pane.screen.dropdown), (View::Home, None));
        press(&mut pane, &["/"]);
        click_on(&mut pane, "What do you want", 1);
        click_on(&mut pane, "What do you want", 1);
        assert_eq!(
            (pane.screen.view, pane.screen.dropdown),
            (View::Home, Some(0))
        );
        click_on(&mut pane, "Album · Who", 0);
        assert!(matches!(
            pane.screen.trail.last(),
            Some(Source::Album { .. })
        ));
        press(&mut pane, &["/"]);
        click_on(&mut pane, CLEAR, 2);
        assert_ne!(names().len(), 0);
        click_on(&mut pane, SURE, 2);
        assert_eq!((names().len(), pane.screen.dropdown), (0, Some(0)));
    }

    #[test]
    fn the_settings_turn_them_off_and_clear_them() {
        let mut pane = pane(&["a"]);
        press(&mut pane, &["Down", ",", "BackTab"]);
        // Down until it shows, then a click on its line.
        let click = |pane: &mut Spotify, label: &str| {
            for _ in 0..30 {
                let mut frame = Frame::new(80, 30);
                pane.render(&mut frame);
                let row = frame
                    .ops
                    .iter()
                    .find(|op| op.spans.iter().any(|span| span.text == label));
                if let Some(y) = row.map(|op| op.y) {
                    return pane.on_mouse(testing::mouse(MouseKind::Down, 6, y));
                }
                pane.on_key(testing::key("Down"));
            }
        };
        click(&mut pane, "Recent searches");
        assert!(settings::get().recent_off);
        click(&mut pane, "Recent searches");
        assert_eq!(names(), ["a"]);
        click(&mut pane, "Clear searches");
        assert_eq!(names(), Vec::<String>::new());
    }
}
