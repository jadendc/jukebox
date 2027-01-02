//! The tall bars of a roomy pane that shows pictures: at the bottom a large cover, round buttons
//! with icons and the progress under them. Elsewhere the bar is drawn in text, by `chrome.rs`.

use super::{
    cells,
    chrome::{clicked, print_to, progress_spans},
    drawer::Drawer,
    player::{allowed, disallows, repeats},
    volume::Slider,
    Spotify,
};
use crate::{
    api::Playback,
    art::{self, Button, Icon, Place},
    cover::Cover,
};
use rexkit_block::{Frame, MouseEvent, Style};

/// The smallest pane that has them: the buttons on the right need the width.
const LEAST: (u16, u16) = (116, 24);
/// The rows of the bar: one of canvas, the buttons, the progress, one more of canvas, so that the
/// cover doesn't touch the device, and the device.
pub(super) const ROWS: u16 = 6;
/// The columns and rows of a button.
pub(super) const BUTTON: (u16, u16) = (4, 2);
/// Where the title and the artist start, after the cover.
pub(super) const TEXT: u16 = 10;
/// The columns of the cover, which takes half as many rows.
const COVER: u16 = 6;
/// The cells of the volume.
const VOLUME: u16 = 8;
/// The DJ's ring, and the disc behind it while the DJ plays. Its own, whatever the accent is.
pub(super) const DJ_RING: &str = "#1ed760";
pub(super) const DJ_DISC: &str = "#1565d8";

/// What a button does: a key of the player, or a command for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Does {
    Key(&'static str),
    Command(&'static str),
    /// Shows, but Spotify doesn't allow it now.
    /// Silences, or brings the volume back.
    Mute,
    Dj,
    Nothing,
}

struct Spot {
    x: u16,
    icon: Icon,
    does: Does,
}

/// The canvas, and the colors of what is on it.
pub(super) fn colors() -> (String, String, String) {
    let palette = crate::settings::get().palette();
    let canvas = palette.canvas.unwrap_or("#000000");
    let text = palette.text.unwrap_or("#ffffff");
    let muted = palette.muted.unwrap_or("#a7a7a7");
    (canvas.to_owned(), text.to_owned(), muted.to_owned())
}

/// Draws an icon button from row `y`, two rows high. `says` stands for it until the picture shows.
pub(super) fn draw_button(frame: &mut Frame, (x, y): (u16, u16), what: &Button, says: &str) {
    // Until the picture shows, a disc's color is that of its letters: what is behind them must be
    // the ground, which also fills the cells that the picture doesn't reach.
    let style = Style::plain()
        .fg(what.disc.as_ref().unwrap_or(&what.ink).as_str())
        .bg(what.ground.as_str());
    let place = Place {
        x,
        y,
        columns: BUTTON.0,
        rows: BUTTON.1,
    };
    match art::button(what) {
        Some(path) => art::show(frame, &place, &path, Some(&what.ground), (says, style)),
        None => {
            frame.print_styled(x + 1, y, says, style);
        }
    }
}

/// What stands for an icon in characters.
pub(super) const fn says(icon: Icon) -> &'static str {
    match icon {
        Icon::Back => "‹",
        Icon::Forward => "›",
        Icon::Home => "⌂",
        Icon::Note => "♪",
        Icon::Dj | Icon::DjCover => "DJ",
        Icon::Help => "?",
        Icon::Gear => "⚙",
        Icon::Shuffle => "⇄",
        Icon::Repeat => "↻",
        Icon::RepeatOne => "↻1",
        Icon::Previous => "◂◂",
        Icon::Play => "▸",
        Icon::Pause => "▮▮",
        Icon::Next => "▸▸",
        Icon::Lyrics | Icon::Sing => "lyr",
        Icon::Artist => "by",
        Icon::Full | Icon::CardFull => "[ ]",
        Icon::CardExpand => "↗",
        Icon::Shrink => "↙",
        Icon::Queue => "que",
        Icon::Devices => "dev",
        Icon::Volume => "vol",
        Icon::Heart => "♥",
        Icon::HeartOff => "♡",
        Icon::More => "⋯",
    }
}

impl Spotify {
    /// Whether a pane of this size has the tall bars. Words in place of glyphs keep the short ones.
    pub(super) fn tall(&self, (width, height): (u16, u16)) -> bool {
        let set = crate::settings::get();
        width >= LEAST.0
            && height >= LEAST.1
            && super::surface::canvas(&set).is_some()
            && !set.labels
            && !set.plain
            && self.marks_pictures()
    }

    /// The volume of the tall bar.
    pub(super) fn deck_slider(&self, size: (u16, u16)) -> Option<Slider> {
        let volume = self.report.playback.as_ref()?.volume?;
        let mut slider = Slider {
            x: 0,
            y: size.1 - ROWS + 3,
            cells: VOLUME,
            volume,
            buttons: true,
        };
        slider.x = size.0.saturating_sub(slider.width() + 1);
        Some(slider)
    }

    /// The buttons of the bar, on the two rows under its empty first one.
    fn spots(&self, size: (u16, u16), playback: &Playback) -> Vec<Spot> {
        let middle = size.0 / 2 - BUTTON.0 / 2;
        let command = |name: &'static str| {
            // With nothing playing, there is only something to start.
            if allowed(playback, name) && (self.report.playback.is_some() || name == "play") {
                Does::Command(name)
            } else {
                Does::Nothing
            }
        };
        let (icon, toggle) = if self.playing() {
            (Icon::Pause, "pause")
        } else {
            (Icon::Play, "play")
        };
        let shuffle = if disallows(playback, "toggling_shuffle") {
            Does::Nothing
        } else {
            Does::Key("s")
        };
        let repeat = if repeats(playback) {
            Does::Key("x")
        } else {
            Does::Nothing
        };
        let repeat_icon = if playback.repeat == "track" {
            Icon::RepeatOne
        } else {
            Icon::Repeat
        };
        let spot = |x, icon, does| Spot { x, icon, does };
        let mut spots = vec![
            spot(middle.saturating_sub(10), Icon::Shuffle, shuffle),
            spot(
                middle.saturating_sub(5),
                Icon::Previous,
                command("previous"),
            ),
            spot(middle, icon, command(toggle)),
            spot(middle + 5, Icon::Next, command("next")),
            spot(middle + 10, repeat_icon, repeat),
        ];
        // From the volume leftwards.
        let mut x = self
            .deck_slider(size)
            .map_or_else(|| size.0.saturating_sub(1), |slider| slider.x);
        let right = [
            (Icon::Volume, Does::Mute),
            (Icon::Devices, Does::Key("d")),
            (Icon::Queue, Does::Key("q")),
            (Icon::Lyrics, Does::Key("l")),
            (Icon::Dj, Does::Dj),
        ];
        let dj = crate::settings::get().dj;
        for (icon, does) in right.into_iter().filter(|one| dj || one.0 != Icon::Dj) {
            x = x.saturating_sub(BUTTON.0);
            spots.push(spot(x, icon, does));
        }
        spots
    }

    fn look(spot: &Spot, playback: &Playback) -> Button {
        let (canvas, text, muted) = colors();
        let main = matches!(spot.icon, Icon::Play | Icon::Pause);
        let on = match spot.icon {
            Icon::Shuffle => playback.shuffle,
            Icon::Repeat | Icon::RepeatOne => {
                playback.repeat == "context" || playback.repeat == "track"
            }
            _ => false,
        };
        let ink = if main {
            "#000000".to_owned()
        } else if on {
            super::accent()
        } else if spot.does == Does::Nothing {
            // Greyed, as the app has what it doesn't allow.
            "#535353".to_owned()
        } else {
            muted
        };
        Button {
            icon: spot.icon,
            ink,
            ground: canvas,
            disc: main.then_some(text),
            dot: on,
        }
    }

    /// The heart and the menu after the names, each with its column, its label and its key. Each is
    /// a picture as wide as a button, on both rows of the names.
    pub(super) fn deck_marks(&self, size: (u16, u16)) -> Vec<(u16, &'static str, &'static str)> {
        let Some(playback) = &self.report.playback else {
            return Vec::new();
        };
        let heart = self.liked();
        let taken = heart.map_or(0, |_| BUTTON.0) + BUTTON.0;
        let Some(room) = Self::deck_text_end(size).checked_sub(TEXT + taken) else {
            return Vec::new();
        };
        let longest = cells(&playback.title).max(cells(&playback.artist));
        let mut x = TEXT + longest.min(room) + 1;
        let mut marks = Vec::new();
        if let Some(liked) = heart {
            marks.push((x, if liked { " ♥  " } else { " ♡  " }, "f"));
            x += BUTTON.0;
        }
        marks.push((x, " ⋯  ", "."));
        marks
    }

    /// Draws the tall bar at the bottom of the pane.
    pub(super) fn draw_deck(&self, frame: &mut Frame) {
        let size = (frame.width, frame.height);
        let idle = self.report.playback.is_none();
        let playback = &self.report.playback.clone().unwrap_or_default();
        // A row of canvas stays above, so that nothing touches the panels.
        let y = frame.height - ROWS + 2;
        for spot in self.spots(size, playback) {
            let mut what = Self::look(&spot, playback);
            let open = match self.screen.drawer {
                Some(Drawer::Queue) => spot.icon == Icon::Queue,
                Some(Drawer::Devices | Drawer::Quality) => spot.icon == Icon::Devices,
                Some(Drawer::Recent) | None => false,
            };
            if open {
                what.ink = super::accent();
                what.dot = true;
            }
            if spot.icon == Icon::Dj && self.dj_on() {
                DJ_RING.clone_into(&mut what.ink);
                what.disc = Some(DJ_DISC.to_owned());
            }
            draw_button(frame, (spot.x, y), &what, says(spot.icon));
        }
        let end = Self::deck_text_end(size);
        let marks = self.deck_marks(size);
        let (canvas, _, muted) = colors();
        for &(x, label, key) in &marks {
            let icon = match key {
                "." => Icon::More,
                _ if label.contains('♥') => Icon::Heart,
                _ => Icon::HeartOff,
            };
            let what = Button {
                icon,
                ink: if icon == Icon::Heart {
                    super::accent()
                } else {
                    muted.clone()
                },
                ground: canvas.clone(),
                disc: None,
                dot: false,
            };
            draw_button(frame, (x, y), &what, says(icon));
        }
        let names_end = marks.first().map_or(end, |mark| mark.0 - 1);
        let bold = Style::plain().bold();
        print_to(frame, (TEXT, y), names_end, &playback.title, bold);
        let dim = Style::plain().dim();
        print_to(
            frame,
            (TEXT, y + 1),
            names_end,
            &playback.artist,
            dim.clone(),
        );
        if idle {
            print_to(
                frame,
                (2, y),
                names_end,
                "Nothing playing",
                Style::plain().dim(),
            );
            let across = (size.0 / 3).min(48);
            let line = format!("-:--  {}  -:--", "─".repeat(usize::from(across)));
            let from = (size.0.saturating_sub(across + 12)) / 2 + 1;
            frame.print_styled(from, y + BUTTON.1, line, dim);
        }
        if let Some(bar) = self.now_bar_progress(size) {
            let time = super::cells(&super::player::clock(playback.duration_ms));
            let from = bar.x.saturating_sub(time + 1);
            let progress = self.shown_progress();
            let left = self.screen.remaining;
            let spans = progress_spans(progress, playback.duration_ms, bar.cells, left);
            frame.print(from, bar.y, spans);
        }
        if let Some(slider) = self.deck_slider(size) {
            slider.draw(frame);
            // The speaker beside it says what the note did.
            frame.print_text(slider.x, slider.y, " ");
        }
        if let Some(says) = self.device_strip(frame.width) {
            let style = super::chrome::accent_fill();
            frame.print_styled(1, frame.height, says, style);
        }
        let url = &playback.thumb;
        let drawn = !url.is_empty()
            && self
                .thumbs()
                .draw_bar(frame, (2, y), COVER, url, self.marks_pictures());
        // Until then, the big cover made small.
        if !drawn && !playback.image.is_empty() {
            let cover = Cover::load();
            if cover.url == playback.image {
                cover.draw_tiny(frame, 3, y);
            }
        }
    }

    /// Where the title and the artist of the tall bar must end: before the first button.
    pub(super) const fn deck_text_end(size: (u16, u16)) -> u16 {
        (size.0 / 2).saturating_sub(BUTTON.0 / 2 + 11)
    }

    /// Takes a press on the tall bar, `line` rows down it.
    pub(super) fn click_deck(&mut self, event: &MouseEvent, line: u16) {
        let playback = self.report.playback.clone().unwrap_or_default();
        if line == ROWS - 1 {
            if self.device_strip(self.size.0).is_some() {
                self.player_key("d");
            }
            return;
        }
        // The first row is padding.
        let Some(line) = line.checked_sub(1) else {
            return;
        };
        if line < BUTTON.1 {
            if event.x < TEXT - 1 {
                self.playing_menu(true);
                return;
            }
            let spots = self.spots(self.size, &playback);
            // All are as wide as a button.
            let row: Vec<_> = spots
                .iter()
                .map(|spot| (spot.x, "    ", spot.does))
                .collect();
            match clicked(&row, event.x) {
                Some(Does::Key(key)) => return self.player_key(key),
                Some(Does::Command(command)) => return self.command(command),
                Some(Does::Mute) => return self.toggle_mute(),
                Some(Does::Dj) => return self.dj_button(),
                Some(Does::Nothing) => return,
                None => {}
            }
        }
        if line < BUTTON.1 {
            let marks = self.deck_marks(self.size);
            if let Some(key) = clicked(&marks, event.x) {
                return self.player_key(key);
            }
        }
        if line < BUTTON.1 && event.x < Self::deck_text_end(self.size) {
            self.click_bar_names(event.x, event.y);
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::{
        settings::{self, Layout},
        state::Report,
        testing,
        theme::Theme,
    };
    use rexkit_block::{MouseKind, RexBlock};

    fn pane(disallows: &[&str]) -> Spotify {
        let mut pane = testing::pane();
        assert!(settings::update(|set| {
            set.layout = Layout::Spotify;
            set.set_theme(Theme::Spotify);
        })
        .is_ok());
        let playback = Playback {
            uri: "spotify:track:t".to_owned(),
            title: "Song".to_owned(),
            artist: "Band".to_owned(),
            duration_ms: 60_000,
            volume: Some(50),
            device: "PC".to_owned(),
            shuffle: true,
            repeat: "track".to_owned(),
            disallows: disallows.iter().map(|&no| no.to_owned()).collect(),
            ..Playback::default()
        };
        Report::update(|report| report.playback = Some(playback.clone()));
        pane.report.playback = Some(playback);
        pane.shows_pictures = true;
        pane.on_resize(160, 40);
        pane
    }

    #[test]
    fn a_roomy_pane_has_tall_bars_with_pictured_buttons() {
        let pane = pane(&[]);
        assert_eq!(pane.bar_rows((160, 40)), ROWS);
        assert_eq!(pane.top_rows((160, 40)), BUTTON.1 + 1);
        let mut frame = Frame::new(160, 40);
        pane.draw(&mut frame);
        let marks = frame
            .ops
            .iter()
            .filter(|op| testing::text_of(op).starts_with(art::MARKER));
        // Six on top, the search box where there is a font for it, and nine below.
        assert!(marks.count() >= 15);
        let shown = testing::screen_of(&pane, 160, 40);
        assert!(shown.contains("Song") && shown.contains("Band"), "{shown}");
        assert!(shown.contains("Playing on PC"), "{shown}");
        // Each says what is behind it, or strips of another color show around it.
        let bottom = frame.ops.iter().filter(|op| op.y > 40 - ROWS);
        let pictures = bottom
            .map(testing::text_of)
            .filter(|text| text.starts_with(art::MARKER));
        let bare: Vec<_> = pictures.filter(|text| text.contains(" - ")).collect();
        assert_eq!(bare, Vec::<String>::new());
        // A smaller one keeps the short bars.
        assert!(!pane.tall((100, 40)) && !pane.tall((160, 20)));
    }

    #[test]
    fn its_dj_button_lights_up_while_the_dj_plays() {
        crate::testing::allow();
        let mut pane = pane(&[]);
        let spot = pane.spots((160, 40), &pane.report.playback.clone().unwrap());
        let x = spot.iter().find(|one| one.icon == Icon::Dj).unwrap().x;
        let ring = |pane: &Spotify| {
            let mut frame = Frame::new(160, 40);
            pane.draw_deck(&mut frame);
            let op = frame
                .ops
                .iter()
                .find(|op| op.x == x && op.y == 40 - ROWS + 2);
            testing::text_of(op.unwrap())
        };
        let off = ring(&pane);
        pane.on_mouse(testing::mouse(MouseKind::Down, x + 1, 40 - ROWS + 2));
        assert!(testing::started()
            .iter()
            .any(|words| words.iter().any(|word| word == crate::stations::DJ)));
        pane.report.playback.as_mut().unwrap().context = crate::stations::DJ.to_owned();
        assert_ne!(ring(&pane), off);
    }

    #[test]
    fn its_cover_has_a_file_of_its_own() {
        let pane = pane(&[]);
        let url = "https://i.scdn.co/image/abc";
        let key = crate::cover::key(url);
        let thumb = serde_json::json!({ "key": key, "colors": "0".repeat(96), "png": true });
        let kept = serde_json::json!({ "kept": [thumb], "asked": [], "list": "" });
        assert!(crate::store::save("thumbs.json", &kept).is_ok());
        let folder = crate::store::path("thumbs");
        assert!(std::fs::create_dir_all(&folder).is_ok());
        assert!(std::fs::write(folder.join(format!("{key}.card.png")), "png").is_ok());
        let mut frame = Frame::new(40, 5);
        assert!(pane.thumbs().draw_bar(&mut frame, (2, 1), COVER, url, true));
        let marker = testing::text_of(&frame.ops[0]);
        assert!(marker.ends_with(&format!("{key}.bar.png")), "{marker}");
        assert!(folder.join(format!("{key}.bar.png")).exists());
    }

    #[test]
    fn a_click_on_its_volume_stays_where_it_was_clicked() {
        let mut pane = pane(&[]);
        let slider = pane.deck_slider((160, 40)).unwrap();
        // The middle of its bar, pressed and let go.
        let x = slider.x + 2 + VOLUME / 2;
        // A song was grabbed and let go over this bar, so the list never heard of it.
        pane.screen.drag = serde_json::from_str(r#"{"from":0,"to":0,"uri":"u"}"#).ok();
        for kind in [MouseKind::Down, MouseKind::Up] {
            pane.on_mouse(testing::mouse(kind, x, slider.y));
            let volume = pane.report.playback.as_ref().and_then(|now| now.volume);
            assert!(volume.is_some_and(|now| now > 0), "{kind:?} {volume:?}");
        }
    }

    #[test]
    fn its_buttons_do_what_they_picture() {
        let mut pane = pane(&["skipping_prev"]);
        let playback = pane.report.playback.clone().unwrap_or_default();
        let spots = pane.spots((160, 40), &playback);
        let at = |icon| spots.iter().find(|spot| spot.icon == icon).unwrap();
        // What is not allowed shows greyed and does nothing.
        assert_eq!(at(Icon::Previous).does, Does::Nothing);
        assert_eq!(Spotify::look(at(Icon::Previous), &playback).ink, "#535353");
        assert!(Spotify::look(at(Icon::Shuffle), &playback).dot);
        assert_eq!(at(Icon::RepeatOne).does, Does::Key("x"));
        let top = pane.footer_top();
        let press = |pane: &mut Spotify, x, line| {
            pane.on_mouse(testing::mouse(MouseKind::Down, x, top + line));
        };
        press(&mut pane, at(Icon::Queue).x + 1, 0);
        assert_eq!(pane.screen.trail, []);
        press(&mut pane, at(Icon::Previous).x + 1, 2);
        press(&mut pane, at(Icon::Queue).x + 1, 1);
        assert_eq!(pane.screen.drawer, Some(Drawer::Queue));
        press(&mut pane, at(Icon::Devices).x + 1, 2);
        assert_eq!(pane.screen.drawer, Some(Drawer::Devices));
        press(&mut pane, at(Icon::Volume).x + 1, 1);
        let volume = pane.report.playback.as_ref().and_then(|now| now.volume);
        assert_eq!(volume, Some(0));
        press(&mut pane, at(Icon::Volume).x + 1, 2);
        let volume = pane.report.playback.as_ref().and_then(|now| now.volume);
        assert_eq!(volume, Some(50));
        press(&mut pane, 3, 1);
        assert!(pane.screen.menu.is_some());
    }
}
