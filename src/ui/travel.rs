//! Getting around: `<` and `>` go back and forward through the screens seen, as in a browser, Tab
//! and Shift+Tab go along the tabs on top, and a pane that is opened again shows the last screen.
//!
//! The screens are noted by comparing where the pane was before an event and after it, so that no
//! way of going somewhere has to say so. This is apart from `esc`, which goes up (see `nav`).

use super::{nav::Spot, Mode, Screen, Spotify, View};
use crate::{api::Source, settings, store};
use rexkit_block::KeyEvent;
use serde::{Deserialize, Serialize};

/// The screens kept each way. Few, as Rex keeps them in the state of every event.
const DEEPEST: usize = 8;
/// Where the last screen is kept for the next pane.
pub(crate) const FILE: &str = "screen.json";
/// The keys of the player that lead to the tabs, in their order. Now has none.
const TAB_KEYS: [&str; 6] = ["", "/", "H", "b", "q", "h"];

/// What an event does to the screens seen.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Move {
    /// `esc` or the back button: what is left this way, `>` returns to.
    Back,
    /// `<` or `>`, which keep the history themselves.
    Travel,
    Other,
}

impl Move {
    pub(super) fn of_key(key: &str) -> Self {
        match key {
            "Esc" | "Backspace" => Self::Back,
            "<" | ">" => Self::Travel,
            _ => Self::Other,
        }
    }
}

/// A screen, without the selection and scroll on it.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Place {
    view: View,
    trail: Vec<Source>,
    pages: Vec<String>,
}

impl Place {
    /// Only what shows of the view counts.
    fn new(view: View, trail: &[Source], pages: &[String]) -> Self {
        let list = view == View::List;
        let page = view == View::Info;
        Self {
            view,
            trail: if list { trail.to_vec() } else { Vec::new() },
            pages: if page { pages.to_vec() } else { Vec::new() },
        }
    }

    fn of(screen: &Screen) -> Self {
        Self::new(screen.view, &screen.trail, &screen.pages)
    }

    /// The types of a search's results are one screen.
    fn is(&self, other: &Self) -> bool {
        let same = |(a, b): (&Source, &Source)| match (a, b) {
            (Source::Search { query: a, .. }, Source::Search { query: b, .. }) => a == b,
            _ => a == b,
        };
        self.view == other.view
            && self.pages.last() == other.pages.last()
            && self.trail.len() == other.trail.len()
            && self.trail.iter().zip(&other.trail).all(same)
    }
}

/// A screen to return to, with what `esc` leads to from it.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Visit {
    spot: Spot,
    past: Vec<Spot>,
}

impl Visit {
    fn place(&self) -> Place {
        Place::new(self.spot.view, &self.spot.trail, &self.spot.pages)
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub(super) struct History {
    back: Vec<Visit>,
    forward: Vec<Visit>,
    /// The screen of the last pane is on, and hasn't been loaded.
    reopened: bool,
}

fn push(visits: &mut Vec<Visit>, visit: Visit) {
    visits.push(visit);
    if visits.len() > DEEPEST {
        visits.remove(0);
    }
}

impl Spotify {
    fn visit(&self) -> Visit {
        Visit {
            spot: self.spot(),
            past: self.screen.past.clone(),
        }
    }

    /// Handles an event with `handle`, and notes where it led.
    pub(super) fn tracked(&mut self, how: Move, handle: impl FnOnce(&mut Self)) {
        self.arrive();
        let from = Place::of(&self.screen);
        let typing = matches!(self.screen.mode, Mode::Search);
        let visit = self.visit();
        handle(self);
        let to = Place::of(&self.screen);
        if to == from {
            return;
        }
        // These belong to what was left.
        self.screen.sort_menu = false;
        self.screen.clearing = false;
        if to.view != View::Settings && self.logged_in && !settings::get().reopen_off {
            // Without it, the next pane starts on Now.
            let _ = store::write(&store::path(FILE), &to);
        }
        // Results that come while a search is typed are still the search screen.
        let typed = typing && matches!(self.screen.mode, Mode::Search) && to.view == View::List;
        if how == Move::Travel || to.is(&from) || typed {
            return;
        }
        let history = &mut self.screen.history;
        if how == Move::Back && history.back.last().is_some_and(|one| one.place().is(&to)) {
            history.back.pop();
            push(&mut history.forward, visit);
            return;
        }
        push(&mut history.back, visit);
        // Going the same way again keeps what is ahead.
        if history
            .forward
            .last()
            .is_some_and(|one| one.place().is(&to))
        {
            history.forward.pop();
        } else {
            history.forward.clear();
        }
    }

    /// Takes `<` and `>`. `false` if it was neither, or is being typed.
    pub(super) fn travel_key(&mut self, event: &KeyEvent) -> bool {
        let typing = self.screen.view == View::List && !matches!(self.screen.mode, Mode::Browse);
        let back = event.key == "<";
        if typing || event.ctrl || event.alt || !(back || event.key == ">") {
            return false;
        }
        let history = &mut self.screen.history;
        let next = if back {
            history.back.pop()
        } else {
            history.forward.pop()
        };
        if let Some(visit) = next {
            let left = self.visit();
            let history = &mut self.screen.history;
            let other = if back {
                &mut history.forward
            } else {
                &mut history.back
            };
            push(other, left);
            self.go_to(visit);
        }
        true
    }

    fn go_to(&mut self, visit: Visit) {
        self.screen.past = visit.past;
        self.screen.past.push(visit.spot);
        self.go_back();
        self.uncover();
        // Not back into the box, where `<` and `>` would be text.
        if matches!(self.screen.mode, Mode::Search) {
            self.screen.mode = Mode::Browse;
        }
        // The search screen from before anything was searched for.
        let bare = self.screen.view == View::List && self.screen.trail.is_empty();
        if bare && self.listing().source.is_some() {
            self.new_listing(crate::state::Listing::default());
        }
    }

    /// Takes Tab and Shift+Tab where the tabs are on top. Elsewhere they are the view's own.
    pub(super) fn top_tab_key(&mut self, event: &KeyEvent) -> bool {
        let back = match event.key.as_str() {
            "Tab" => event.shift,
            "BackTab" => true,
            _ => return false,
        };
        let filtering = matches!(self.screen.mode, Mode::Filter);
        if event.ctrl || event.alt || filtering || !self.has_tabs() {
            return false;
        }
        let classic = settings::get().layout == settings::Layout::Classic;
        let keys: Vec<&str> = TAB_KEYS
            .into_iter()
            .filter(|&key| !classic || key != "H")
            .collect();
        let on = self.current_tab();
        let on = keys.iter().position(|&key| key == on).unwrap_or(0);
        let step = if back { keys.len() - 1 } else { 1 };
        if self.screen.view == View::List {
            self.disarm();
        }
        match keys[(on + step) % keys.len()] {
            "" => {
                self.screen.trail.clear();
                self.show(View::Player);
            }
            // Their keys open the drawer in a wide pane, and Tab would stay where it was.
            "q" => self.tab_to(Source::Queue),
            "h" => self.tab_to(Source::Recent),
            key => self.player_key(key),
        }
        true
    }

    fn tab_to(&mut self, source: Source) {
        self.forget_note();
        self.open_anew(source);
    }

    /// For a pane that was just opened: the screen that the last one was on. Nothing is loaded yet,
    /// as Rex may only draw with this process.
    pub(super) fn reopen(&mut self) {
        if settings::get().reopen_off {
            return;
        }
        let Some(place) = store::read::<Place>(&store::path(FILE)) else {
            return;
        };
        self.screen.view = place.view;
        self.screen.trail = place.trail;
        self.screen.pages = place.pages;
        if self.screen.view == View::List && self.screen.trail.is_empty() {
            self.screen.mode = Mode::Search;
        }
        self.screen.history.reopened = true;
    }

    /// Loads what `reopen` put on screen, at the first event.
    pub(super) fn arrive(&mut self) {
        if !self.logged_in || !std::mem::take(&mut self.screen.history.reopened) {
            return;
        }
        match self.screen.view {
            View::List if self.screen.trail.is_empty() => {
                self.new_listing(crate::state::Listing::default());
            }
            View::List => self.load_top(),
            View::Info => self.want_info(),
            View::Player | View::Settings | View::Home => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{api::Tab, state::Listing, testing};
    use rexkit_block::{MouseKind, RexBlock};

    /// A pane that is opened again, by someone who has seen the tour.
    fn opened() -> Spotify {
        assert!(settings::update(|settings| settings.tour_seen = true).is_ok());
        let mut pane = Spotify::load();
        pane.on_init(None);
        pane
    }

    fn press(pane: &mut Spotify, keys: &[&str]) {
        for key in keys {
            pane.on_key(testing::key(key));
        }
    }

    fn at(pane: &Spotify) -> Option<&Source> {
        pane.screen
            .trail
            .last()
            .filter(|_| pane.screen.view == View::List)
    }

    /// Goes to a list as a click on a tab does.
    fn go(pane: &mut Spotify, source: Source) {
        pane.tracked(Move::Other, |pane| {
            pane.screen.trail.clear();
            pane.open(source);
        });
    }

    fn album() -> Source {
        Source::Album {
            uri: "spotify:album:1".to_owned(),
            name: "First".to_owned(),
        }
    }

    #[test]
    fn tab_reaches_the_queue_and_history_in_a_wide_pane() {
        assert!(settings::update(|set| set.layout = settings::Layout::Spotify).is_ok());
        let mut pane = testing::pane();
        pane.on_resize(180, 40);
        press(&mut pane, &["b", "Tab"]);
        assert_eq!(at(&pane), Some(&Source::Queue));
        press(&mut pane, &["Tab"]);
        assert_eq!(at(&pane), Some(&Source::Recent));
        press(&mut pane, &["Tab"]);
        assert_eq!(pane.screen.view, View::Player);
        press(&mut pane, &["BackTab"]);
        assert_eq!(at(&pane), Some(&Source::Recent));
        assert!(pane.screen.drawer.is_none());
    }

    #[test]
    fn goes_back_and_forward_through_the_screens_seen() {
        let mut pane = testing::pane();
        press(&mut pane, &["b"]);
        go(&mut pane, Source::Queue);
        press(&mut pane, &["<"]);
        assert_eq!(at(&pane), Some(&Source::Library));
        press(&mut pane, &["<"]);
        assert_eq!(pane.screen.view, View::Player);
        // Nothing before the first.
        press(&mut pane, &["<", ">"]);
        assert_eq!(at(&pane), Some(&Source::Library));
        press(&mut pane, &[">", ">"]);
        assert_eq!(at(&pane), Some(&Source::Queue));
        // Going somewhere else forgets what was ahead.
        press(&mut pane, &["<"]);
        go(&mut pane, Source::Recent);
        press(&mut pane, &[">"]);
        assert_eq!(at(&pane), Some(&Source::Recent));
        press(&mut pane, &["<"]);
        assert_eq!(at(&pane), Some(&Source::Library));
        // Going the same way by hand keeps it.
        go(&mut pane, Source::Recent);
        press(&mut pane, &["<"]);
        assert_eq!(at(&pane), Some(&Source::Library));
    }

    #[test]
    fn what_esc_left_is_ahead() {
        let mut pane = testing::pane();
        press(&mut pane, &["b"]);
        pane.tracked(Move::Other, |pane| pane.open_from(album()));
        press(&mut pane, &["Esc"]);
        assert_eq!(at(&pane), Some(&Source::Library));
        press(&mut pane, &[">"]);
        assert_eq!(at(&pane), Some(&album()));
        // The button too, and esc still goes up after `<`.
        pane.on_mouse(testing::mouse(MouseKind::Down, 4, 1));
        assert_eq!(at(&pane), Some(&Source::Library));
        press(&mut pane, &[">", "<", ">", "Esc"]);
        assert_eq!(at(&pane), Some(&Source::Library));
    }

    #[test]
    fn pages_and_settings_are_screens_too() {
        let mut pane = testing::pane();
        pane.tracked(Move::Other, |pane| pane.open_info("spotify:track:t"));
        press(&mut pane, &[",", "<"]);
        assert_eq!(pane.screen.view, View::Info);
        press(&mut pane, &[">"]);
        assert_eq!(pane.screen.view, View::Settings);
        press(&mut pane, &["<", "<"]);
        assert_eq!(pane.screen.view, View::Player);
    }

    #[test]
    fn the_types_of_a_search_are_one_screen_and_typing_is_text() {
        let mut pane = testing::pane();
        press(&mut pane, &["/", "a", "<", "Enter", "Right", "Right"]);
        assert_eq!(pane.screen.input.text(), "a<");
        press(&mut pane, &["<"]);
        assert!(pane.screen.view == View::List && pane.screen.trail.is_empty());
        assert_eq!(Listing::load().source, None);
        press(&mut pane, &["<"]);
        assert_eq!(pane.screen.view, View::Player);
        press(&mut pane, &[">", ">"]);
        assert!(matches!(at(&pane), Some(Source::Search { query, .. }) if query == "a<"));
        assert_eq!(pane.screen.tab, Tab::Albums);
    }

    #[test]
    fn only_a_few_screens_are_kept() {
        let mut pane = testing::pane();
        for _ in 0..DEEPEST {
            go(&mut pane, Source::Library);
            go(&mut pane, Source::Queue);
        }
        assert_eq!(pane.screen.history.back.len(), DEEPEST);
    }

    #[test]
    fn tab_goes_along_the_tabs() {
        let mut pane = testing::pane();
        let shift = KeyEvent {
            shift: true,
            ..testing::key("Tab")
        };
        press(&mut pane, &["Tab"]);
        assert!(matches!(pane.screen.mode, Mode::Search));
        press(&mut pane, &["Tab"]);
        assert_eq!(at(&pane), Some(&Source::Library));
        press(&mut pane, &["Tab", "Tab"]);
        assert_eq!(at(&pane), Some(&Source::Recent));
        press(&mut pane, &["Tab"]);
        assert_eq!(pane.screen.view, View::Player);
        pane.on_key(shift);
        assert_eq!(at(&pane), Some(&Source::Recent));
        press(&mut pane, &["BackTab"]);
        assert_eq!(at(&pane), Some(&Source::Queue));
        // A page has no tabs.
        pane.open(album());
        press(&mut pane, &["Tab"]);
        assert_eq!(at(&pane), Some(&album()));
    }

    #[test]
    fn a_new_pane_shows_the_last_screen() {
        let mut pane = testing::pane();
        press(&mut pane, &["b"]);
        Listing::default().save();
        let asked = testing::started().len();
        let mut next = opened();
        assert_eq!(at(&next), Some(&Source::Library));
        assert_eq!(testing::started().len(), asked);
        // The draws keep nothing; the first event loads.
        next.on_tick(1000);
        assert_eq!(Listing::load().source, Some(Source::Library));
        next.on_tick(1000);
        assert!(!next.screen.history.reopened);
        // Settings are not come back to.
        press(&mut next, &[","]);
        let third = opened();
        assert_eq!(at(&third), Some(&Source::Library));
    }

    #[test]
    fn a_search_screen_or_a_page_comes_back_too() {
        let mut pane = testing::pane();
        press(&mut pane, &["/"]);
        let mut next = opened();
        assert!(matches!(next.screen.mode, Mode::Search));
        press(&mut next, &["a"]);
        assert_eq!(next.screen.input.text(), "a");
        next.tracked(Move::Other, |pane| pane.open_info("spotify:track:t"));
        let mut third = opened();
        third.on_tick(1000);
        assert_eq!(third.page_uri(), "spotify:track:t");
    }

    #[test]
    fn can_be_turned_off() {
        let mut pane = testing::pane();
        press(&mut pane, &["b"]);
        assert!(settings::update(|settings| settings.reopen_off = true).is_ok());
        go(&mut pane, Source::Queue);
        let next = opened();
        assert_eq!(next.screen.view, View::Player);
    }
}
