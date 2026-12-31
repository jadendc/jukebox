//! What the Now page and the bar of the Spotify-like and Compact layouts have of their own.
//!
//! ```text
//! panel shown    wide, no panel       else
//! up next        cover  player │ up   cover  player
//!                cover  lyrics │ next cover  lyrics
//!                                     up next
//! ```

use super::layout::RAIL;
use super::{
    accent, cells,
    chrome::slim,
    line,
    player::{self, clock},
    tint,
    volume::Slider,
    Spotify, View,
};
use crate::{
    lyrics,
    settings::{self, Layout},
};
use rexkit_block::{widgets::truncate, Frame, Style};

/// From this width, the queue goes beside the player.
const SPLIT_FROM: u16 = 130;
/// The columns that the player then asks for, which have room for the whole cover, and the fewest
/// that are left to the queue.
const PLAYER: u16 = 78;
const QUEUE: u16 = 44;
/// The lines of the lyrics right of the cover.
const PREVIEW: usize = 3;

pub(super) fn modern() -> bool {
    settings::get().layout != Layout::Classic
}

/// How the Now page is shared by the player and the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Spread {
    Stacked,
    /// The columns of the player, left of the queue.
    Split(u16),
    /// The panel has the player.
    Queue,
}

/// A word at the right of the bar, clicked for the player's `key`.
pub(super) struct Word {
    pub(super) x: u16,
    /// The line of the bar, from 0.
    pub(super) line: u16,
    pub(super) text: String,
    pub(super) key: &'static str,
}

impl Spotify {
    /// The columns of the panel, where it is open.
    pub(super) fn panel_width(&self) -> u16 {
        let panel = self.areas_for(self.size).panel;
        if panel == RAIL {
            0
        } else {
            panel
        }
    }

    /// Whether something stands right of the view: the panel, or the lyrics in its place.
    fn has_right_part(&self) -> bool {
        let areas = self.areas_for(self.size);
        let words = areas.overlay.filter(|words| words.x > 1);
        // Collapsed, the panel still counts: the view widens, as it was, and the bar has the player.
        areas.panel > 0 || areas.top > 0 && words.is_some()
    }

    /// `size` is the view's.
    pub(super) fn spread(&self, (width, _): (u16, u16)) -> Spread {
        if !modern() || self.report.playback.is_none() || self.is_mini(self.size) {
            Spread::Stacked
        } else if self.has_right_part() {
            Spread::Queue
        } else if width >= SPLIT_FROM {
            Spread::Split((width / 2).max(PLAYER).min(width - QUEUE))
        } else {
            Spread::Stacked
        }
    }

    /// Tints what is above the queue of the Now page from the cover.
    pub(super) fn wash_view(&self, frame: &mut Frame) {
        let size = (frame.width, frame.height);
        let away = self.screen.help || self.screen.menu.is_some() || self.is_mini(self.size);
        if self.screen.view != View::Player || away || self.report.playback.is_none() {
            return;
        }
        let (width, rows) = match self.spread(size) {
            Spread::Split(left) => (left, self.player_end((left, size.1))),
            _ => (size.0, self.queue_place(size).2 - 1),
        };
        tint::wash(frame, width, rows);
    }

    pub(super) fn queue_only(&self) -> bool {
        self.spread(self.body()) == Spread::Queue
    }

    /// The size that the player has.
    pub(super) fn player_size(&self) -> (u16, u16) {
        let body = self.body();
        match self.spread(body) {
            Spread::Split(width) => (width, body.1),
            _ => body,
        }
    }

    /// The columns left of the queue, its own, and the row of its heading.
    pub(super) fn queue_place(&self, size: (u16, u16)) -> (u16, u16, u16) {
        match self.spread(size) {
            Spread::Stacked => (0, size.0, self.player_end(size) + 1),
            Spread::Split(left) => (left, size.0 - left, player::rows(size.1).title),
            Spread::Queue => {
                let under = self.message(size).map_or(0, |message| message.rows().end);
                (0, size.0, under.max(3))
            }
        }
    }

    /// The Now page without the player, but for what it says.
    pub(super) fn draw_queue(&self, frame: &mut Frame, credit: bool) {
        self.draw_message(frame);
        let size = (frame.width, frame.height);
        if self.section(size).is_none() {
            let y = self.queue_place(size).2;
            line(frame, 3, y, "Queue", Style::plain().fg(accent()));
            // Known to be empty, not still on its way: a blank page would look broken.
            let next = self.up_next();
            if next.after == self.uri() && next.rows.is_empty() {
                line(frame, 3, y + 2, "Nothing is queued.", Style::plain().dim());
            }
        }
        if credit {
            let y = frame.height.saturating_sub(1);
            line(frame, 3, y, "Content from Spotify", Style::plain().dim());
        }
    }

    pub(super) fn bar_says_device(&self) -> bool {
        modern() && !slim(self.size) && self.bar_rows(self.size) > 0
    }

    /// The row of the sleep timer, under the device where the player names that.
    pub(super) fn sleep_row(&self, size: (u16, u16)) -> u16 {
        player::rows(size.1).device + u16::from(!self.bar_says_device())
    }

    /// Whether lyrics show without being opened, in the panel or beside the cover.
    pub(super) fn words_beside(&self) -> bool {
        let now = self.panel_width() > 0 || self.screen.view == View::Player;
        modern() && lyrics::enabled() && now
    }

    /// Up to `most` lines of the lyrics around the one being sung, which is marked.
    pub(super) fn snippet(&self, most: usize) -> Vec<(String, bool)> {
        let lyrics = self.lyrics();
        if !lyrics::enabled() || lyrics.uri != self.uri() {
            return Vec::new();
        }
        let current = lyrics.current(self.report.progress_ms(crate::store::now_ms()));
        let from = current.unwrap_or(0).saturating_sub(1);
        let lines = lyrics.lines.iter().enumerate().skip(from).take(most);
        lines
            .map(|(at, (_, words))| (words.clone(), current == Some(at)))
            .collect()
    }

    /// The lyrics and details of the song, on the rows that the cover leaves free right of it, and
    /// beside the queue on those below too, where nothing else is.
    /// Each with its row, and whether it is of the lyrics.
    fn beside(&self, size: (u16, u16)) -> Vec<(u16, String, Style, bool)> {
        let art = player::art(size);
        let Some(now) = self
            .report
            .playback
            .as_ref()
            .filter(|_| modern() && art > 0)
        else {
            return Vec::new();
        };
        let rows = player::rows(size.1);
        let message = self.message(size).map_or(0, |message| message.rows().end);
        let from = (rows.device + 2).max(message);
        let under = match self.spread(self.body()) {
            Spread::Split(_) => u16::MAX,
            _ => rows.title + art / 2,
        };
        let end = under.min(self.controls_end(size));
        let marked = Style::plain().fg(accent()).bold();
        let dim = Style::plain().dim();
        let words = self.snippet(PREVIEW).into_iter().map(|(words, current)| {
            let style = if current { &marked } else { &dim };
            (words, style.clone(), true)
        });
        let mut said: Vec<_> = words.collect();
        if !said.is_empty() {
            said.push((String::new(), dim.clone(), false));
        }
        let next = self.up_next();
        if next.after == now.uri && !now.context.is_empty() && next.window.context == now.context {
            let from = format!("From {}", next.window.name);
            said.push((from, dim.clone(), false));
        }
        let year = now.year.map(|year| format!("Released {year} · "));
        let explicit = if now.explicit { " · explicit" } else { "" };
        let details = format!(
            "{}{}{explicit}",
            year.unwrap_or_default(),
            clock(now.duration_ms)
        );
        said.push((details, dim, false));
        (from..end)
            .zip(said)
            .map(|(y, (text, style, words))| (y, text, style, words))
            .collect()
    }

    pub(super) fn draw_beside(&self, frame: &mut Frame) {
        let size = (frame.width, frame.height);
        let x = player::indent(size) + 3;
        let room = usize::from(size.0.saturating_sub(x + 1));
        for (y, text, style, _) in self.beside(size) {
            frame.print_styled(x, y, truncate(&text, room), style);
        }
    }

    /// A click on the lyrics there opens all of them.
    pub(super) fn click_beside(&mut self, x: u16, y: u16) -> bool {
        let size = self.player_size();
        let over = x >= player::indent(size) + 3
            && x < size.0
            && self.beside(size).iter().any(|one| one.0 == y && one.3);
        if over {
            self.toggle_overlay();
        }
        over
    }

    /// Lyrics, queue and device on the first line of the bar, and the volume under them. `after`
    /// is the first column free of the buttons, and of the progress bar.
    pub(super) fn spotify_right(
        &self,
        after: (u16, u16),
        edge: u16,
        y: u16,
    ) -> (Vec<Word>, Option<Slider>) {
        let Some(now) = &self.report.playback else {
            return (Vec::new(), None);
        };
        let device = if self.has_topbar() {
            // The strip under the bar names it.
            "devices".to_owned()
        } else if now.device.is_empty() {
            String::new()
        } else {
            player::device_text(now)
        };
        let short = device.split(" · ").next().unwrap_or_default().to_owned();
        let choices = [
            (true, true, &device),
            (true, true, &short),
            (false, true, &short),
            (false, false, &short),
        ];
        let words = choices.into_iter().find_map(|(lyrics, queue, device)| {
            let named = [
                lyrics.then_some(("lyrics", "l")),
                queue.then_some(("queue", "q")),
                (!device.is_empty()).then_some((device.as_str(), "d")),
            ];
            let named: Vec<_> = named.into_iter().flatten().collect();
            let taken: u16 = named.iter().map(|one| cells(one.0) + 2).sum();
            let mut x = edge.checked_sub(taken.saturating_sub(2))?;
            (x >= after.0).then(|| {
                let words = named.into_iter().map(|(text, key)| {
                    let at = x;
                    x += cells(text) + 2;
                    Word {
                        x: at,
                        line: 0,
                        text: text.to_owned(),
                        key,
                    }
                });
                words.collect::<Vec<_>>()
            })
        });
        let slider = now.volume.and_then(|volume| {
            [10, 8, 5, 0].into_iter().find_map(|length| {
                let mut slider = Slider {
                    x: 0,
                    y,
                    cells: length,
                    volume,
                    buttons: true,
                };
                slider.x = edge.checked_sub(slider.width())?;
                (slider.x >= after.1).then_some(slider)
            })
        });
        (words.unwrap_or_default(), slider)
    }
}
