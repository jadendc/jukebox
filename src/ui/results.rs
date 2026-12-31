//! The results of a search for everything, in the layouts that aren't Classic: the best match as
//! a card with a large cover, then the rest under a heading for each kind.

use super::{accent, chrome::accent_fill, line, table, Spotify};
use crate::{
    api::{Found, Source, Tab},
    cover::{self, Cover},
    state::Listing,
};
use rexkit_block::{widgets::truncate, Frame, Style};

/// The columns of the card's cover, which has half as many rows.
const ART: u16 = 12;
/// The lines of the card, under its title.
const CARD: u16 = ART / 2;
/// The room that the card needs, so that rows still show under it.
const FROM_WIDTH: u16 = 60;
const FROM_LINES: u16 = CARD + 5;
/// The empty line above a heading, and its own.
const HEADING: u16 = 2;

fn plural(kind: &str) -> &'static str {
    match kind {
        "song" => "Songs",
        "album" => "Albums",
        "artist" => "Artists",
        "playlist" => "Playlists",
        "show" | "podcast" => "Podcasts",
        "episode" => "Episodes",
        "audiobook" => "Audiobooks",
        _ => "More",
    }
}

impl Spotify {
    fn sectioned(&self, listing: &Listing) -> bool {
        let all = matches!(listing.source, Some(Source::Search { tab: Tab::All, .. }));
        all && table::on() && !self.screen.reordered()
    }

    /// Whether the row at `n` of those that show is drawn as the card.
    pub(super) fn is_card(&self, listing: &Listing, rows: &[usize], n: usize) -> bool {
        let roomy = self.body().0 >= FROM_WIDTH && self.lines() >= FROM_LINES;
        rows[n] == 0 && self.sectioned(listing) && roomy
    }

    /// The heading above the row, where a kind begins.
    fn heading(&self, listing: &Listing, rows: &[usize], n: usize) -> Option<&'static str> {
        let kind = &listing.rows[rows[n]].kind;
        let begins = n == 0 || rows[n - 1] == 0 || listing.rows[rows[n - 1]].kind != *kind;
        (rows[n] > 0 && begins && self.sectioned(listing)).then(|| plural(kind))
    }

    /// The lines above the row that are its own: its heading, or the title of the top result.
    pub(super) fn above(&self, listing: &Listing, rows: &[usize], n: usize) -> u16 {
        if self.heading(listing, rows, n).is_some() {
            HEADING
        } else {
            u16::from(self.is_top(listing, rows, n))
        }
    }

    /// The lines of the card, where the row is one.
    pub(super) fn card_lines(&self, listing: &Listing, rows: &[usize], n: usize) -> Option<u16> {
        self.is_card(listing, rows, n).then_some(CARD)
    }

    /// The lines at the top of the row that a click doesn't choose it by.
    pub(super) fn dead_lines(&self, listing: &Listing, rows: &[usize], n: usize) -> u16 {
        u16::from(self.heading(listing, rows, n).is_some()) * HEADING
    }

    pub(super) fn draw_above(
        &self,
        frame: &mut Frame,
        y: u16,
        (listing, rows, n): (&Listing, &[usize], usize),
    ) {
        if let Some(heading) = self.heading(listing, rows, n) {
            line(frame, 3, y + 1, heading, Style::plain().bold());
        } else if self.is_top(listing, rows, n) {
            line(
                frame,
                3,
                y,
                "Top result",
                Style::plain().fg(accent()).bold(),
            );
        }
    }

    /// Draws the top result from row `y`.
    pub(super) fn draw_card(
        &self,
        frame: &mut Frame,
        y: u16,
        found: &Found,
        (selected, plays): (bool, bool),
    ) {
        let dim = Style::plain().dim();
        let art = Cover::load_top();
        if art.url == found.image && !art.url.is_empty() {
            art.draw_sized(frame, 3, y, ART, self.marks_pictures());
        } else {
            for row in y..y + ART / 2 {
                frame.print_styled(3, row, "░".repeat(usize::from(ART)), dim.clone());
            }
        }
        let x = 3 + ART + 2;
        let room = usize::from(frame.width.saturating_sub(x + 2));
        let paneled = super::surface::canvas(&crate::settings::get()).is_some();
        let name = if selected && paneled {
            super::chrome::quiet_fill().bold()
        } else if selected {
            accent_fill()
        } else if plays {
            Style::plain().fg(accent()).bold()
        } else {
            Style::plain().bold()
        };
        let mut kind = found.kind.clone();
        if let Some(first) = kind.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        if !found.by.is_empty() {
            kind = format!("{kind} · {}", found.by);
        }
        frame.print_styled(x, y + 1, truncate(&found.name, room), name);
        frame.print_styled(x, y + 2, truncate(&kind, room), dim.clone());
        frame.print_styled(x, y + 3, truncate(&found.album, room), dim);
    }

    /// Has the card's cover downloaded, where it isn't the one kept.
    pub(super) fn want_top_cover(&mut self) {
        if self.screen.view != super::View::List || !self.searching() || self.view_hidden() {
            return;
        }
        let listing = self.listing();
        let Some(top) = listing.rows.first() else {
            return;
        };
        let shows = self.is_card(&listing, &[0], 0) && !self.is_mini(self.size);
        if shows && cover::from_spotify(&top.image) && Cover::load_top().url != top.image {
            let url = top.image.clone();
            self.start(&["top-cover", &url]);
        }
    }
}

#[cfg(test)]
#[path = "results_tests.rs"]
mod tests;
