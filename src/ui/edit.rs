//! The form of a playlist: its name, and for one that exists, its description, who sees it, and a
//! new cover.

use super::{
    accent,
    chrome::on_text,
    line,
    nav::{draw_page_header, over_back},
    Mode, Spotify,
};
use crate::api::{self, About, Details, Source};
use rexkit_block::{
    process::home_dir,
    widgets::{truncate, TextInput},
    Frame, KeyEvent, MouseEvent, MouseKind, Span, Style,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The fields, from the top.
const NAME: usize = 0;
const DESCRIPTION: usize = 1;
const VISIBILITY: usize = 2;
const COVER: usize = 3;
const LABELS: [&str; 4] = [
    "Playlist name: ",
    "Description:   ",
    "Visibility:    ",
    "Cover (JPEG):  ",
];
/// The row of the first field.
const FIELDS_FROM: u16 = 4;

/// What is being edited. The name is typed into `Screen::input`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct Form {
    /// The playlist's URI, or nothing for a new one.
    uri: String,
    /// The field that has the keys.
    field: usize,
    description: TextInput,
    /// `None` when it isn't known, and stays as it is.
    public: Option<bool>,
    cover: TextInput,
    /// What was there when the form opened, to save only what changed.
    was_name: String,
    was_description: String,
    was_public: Option<bool>,
    /// Why it wasn't saved.
    problem: Option<String>,
    /// The songs that a new playlist is made with, with commas between.
    #[serde(default)]
    adds: Option<String>,
}

impl Form {
    /// How many fields show. A playlist is made with a name only.
    const fn fields(&self) -> usize {
        if self.uri.is_empty() {
            1
        } else {
            LABELS.len()
        }
    }

    const fn step(&mut self, back: bool) {
        let by = if back { self.fields() - 1 } else { 1 };
        self.field = (self.field + by) % self.fields();
    }

    fn toggle(&mut self) {
        self.public = match self.public {
            None => Some(true),
            Some(true) => Some(false),
            // Back to leaving it alone, if that is how it started.
            Some(false) => self.was_public.map(|_| true),
        };
    }

    /// What to save, with `name` as typed. `None` if nothing changed.
    fn changes(&self, name: &str) -> Result<Option<Details>, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("A playlist needs a name.".to_owned());
        }
        let description = self.description.text().trim();
        if description.is_empty() && !self.was_description.is_empty() {
            return Err("A description can't be emptied here.".to_owned());
        }
        let cover = cover_path(self.cover.text(), home_dir().as_deref())?;
        if let Some(path) = &cover {
            api::check_cover(path)?;
        }
        let details = Details {
            name: (name != self.was_name).then(|| name.to_owned()),
            description: (description != self.was_description).then(|| description.to_owned()),
            public: self.public.filter(|_| self.public != self.was_public),
            cover: cover.map(|path| path.to_string_lossy().into_owned()),
        };
        Ok(Some(details).filter(|details| *details != Details::default()))
    }
}

/// The file that was typed or pasted, without the quotes that terminals and file managers add.
/// `None` when nothing was.
fn cover_path(typed: &str, home: Option<&Path>) -> Result<Option<PathBuf>, String> {
    let mut text = typed.trim();
    for quote in ['"', '\''] {
        if let Some(inner) = text
            .strip_prefix(quote)
            .and_then(|rest| rest.strip_suffix(quote))
        {
            text = inner;
        }
    }
    if text.is_empty() {
        return Ok(None);
    }
    let in_home = text
        .strip_prefix('~')
        .filter(|rest| rest.is_empty() || rest.starts_with(['/', '\\']));
    let path = match (in_home, home) {
        (Some(rest), Some(home)) => home.join(rest.trim_start_matches(['/', '\\'])),
        _ => PathBuf::from(text),
    };
    // The background process may run in another folder.
    if !path.is_absolute() {
        return Err("Give the cover's full path.".to_owned());
    }
    Ok(Some(path))
}

/// Spotify gives a description with HTML's escapes.
fn unescape(text: &str) -> String {
    [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&#x27;", "'"),
        ("&#39;", "'"),
        ("&#x2F;", "/"),
        // Last, so that what it frees isn't read again.
        ("&amp;", "&"),
    ]
    .iter()
    .fold(text.to_owned(), |text, (from, to)| text.replace(from, to))
}

impl Spotify {
    /// Shows the form of the playlist at `uri`, which is `name` now. `about` is what is known of
    /// the rest.
    pub(super) fn edit_form(&mut self, uri: String, name: String, about: Option<About>) {
        let about = about.unwrap_or_default();
        let mut form = Form {
            uri,
            was_description: unescape(&about.description).trim().to_owned(),
            was_public: about.public,
            public: about.public,
            was_name: name.clone(),
            ..Form::default()
        };
        form.description.set(form.was_description.clone());
        self.screen.input.set(name);
        self.screen.mode = Mode::Edit(form);
    }

    /// Shows the form of a new playlist that starts with the songs of `uris`.
    pub(super) fn new_with(&mut self, name: String, uris: String) {
        self.edit_form(String::new(), name, None);
        if let Mode::Edit(form) = &mut self.screen.mode {
            form.adds = Some(uris);
        }
    }

    pub(super) fn draw_edit(&self, frame: &mut Frame) {
        let Mode::Edit(form) = &self.screen.mode else {
            return;
        };
        let (accent, dim) = (Style::plain().fg(accent()), Style::plain().dim());
        let (title, help) = if form.uri.is_empty() {
            ("New playlist", "esc back · enter saves")
        } else {
            (
                "Edit playlist",
                "esc back · tab moves · space public/private · enter saves",
            )
        };
        draw_page_header(frame, title, help);
        let problem = form.problem.as_deref().unwrap_or_default();
        line(frame, 3, 3, problem, Style::plain().bold());

        for (field, row) in (0..form.fields()).zip(FIELDS_FROM..) {
            let focused = field == form.field;
            let label = LABELS[field];
            let style = if focused { &accent } else { &dim };
            let mut spans = vec![Span::styled(label, style.clone())];
            let cells = usize::from(frame.width)
                .saturating_sub(label.len() + 4)
                .max(1);
            let input = match field {
                NAME => &self.screen.input,
                DESCRIPTION => &form.description,
                COVER => &form.cover,
                _ => {
                    let value = match form.public {
                        Some(true) => "public",
                        Some(false) => "private",
                        None => "unchanged",
                    };
                    let value = if focused {
                        format!("[{value}]")
                    } else {
                        value.to_owned()
                    };
                    spans.push(Span::raw(truncate(&value, cells)));
                    frame.print(3, row, spans);
                    continue;
                }
            };
            if focused {
                // Shows the row with the cursor, so long text scrolls.
                let (rows, at) = input.rows(cells);
                spans.extend(rows.into_iter().nth(at).unwrap_or_default());
            } else {
                spans.push(Span::raw(truncate(input.text(), cells)));
            }
            frame.print(3, row, spans);
        }
    }

    pub(super) fn edit_key(&mut self, event: &KeyEvent) {
        self.disarm();
        let Mode::Edit(form) = &mut self.screen.mode else {
            return;
        };
        form.problem = None;
        match event.key.as_str() {
            "Esc" => self.screen.mode = Mode::Browse,
            "Enter" => self.submit_form(),
            "Tab" => form.step(event.shift),
            "BackTab" | "Up" => form.step(true),
            "Down" => form.step(false),
            key => match form.field {
                NAME => {
                    self.screen.input.on_key(event);
                }
                DESCRIPTION => {
                    form.description.on_key(event);
                }
                COVER => {
                    form.cover.on_key(event);
                }
                _ if key == "Space" => form.toggle(),
                _ => {}
            },
        }
    }

    pub(super) fn edit_mouse(&mut self, event: &MouseEvent) {
        if over_back(event) {
            self.screen.mode = Mode::Browse;
            return;
        }
        let Mode::Edit(form) = &mut self.screen.mode else {
            return;
        };
        let field = event.y.checked_sub(FIELDS_FROM).map(usize::from);
        let Some(field) = field.filter(|&field| field < form.fields()) else {
            return;
        };
        if event.kind == MouseKind::Down {
            form.field = field;
            // The label and the longest value, in its brackets.
            let value = format!("{}[unchanged]", LABELS[VISIBILITY]);
            if field == VISIBILITY && on_text(event.x, 3, &value) {
                form.toggle();
            }
        }
    }

    pub(super) fn edit_paste(&mut self, text: &str) {
        let Mode::Edit(form) = &mut self.screen.mode else {
            return;
        };
        // None of the fields takes a line break.
        let text = text.trim_end_matches(['\r', '\n']).replace("\r\n", " ");
        let text = text.replace(['\r', '\n'], " ");
        match form.field {
            NAME => self.screen.input.insert(&text),
            DESCRIPTION => form.description.insert(&text),
            COVER => form.cover.insert(&text),
            _ => {}
        }
    }

    fn submit_form(&mut self) {
        let Mode::Edit(form) = &mut self.screen.mode else {
            return;
        };
        let name = self.screen.input.text().trim().to_owned();
        if form.uri.is_empty() {
            if !name.is_empty() {
                let adds = form.adds.take();
                self.screen.mode = Mode::Browse;
                match adds {
                    Some(uris) => self.start(&["create", &name, &uris]),
                    None => self.start(&["create", &name]),
                }
            }
            return;
        }
        let details = match form.changes(&name) {
            Ok(details) => details,
            Err(problem) => {
                form.problem = Some(problem);
                return;
            }
        };
        let uri = std::mem::take(&mut form.uri);
        self.screen.mode = Mode::Browse;
        let Some(details) = details else {
            return;
        };
        if let Some(name) = &details.name {
            self.show_new_name(&uri, name);
        }
        if let Ok(details) = serde_json::to_string(&details) {
            self.start(&["details", &uri, &details]);
        }
    }

    /// Renames the list on screen at once, if it is this playlist. Loading its rows again doesn't
    /// ask for its name.
    fn show_new_name(&mut self, uri: &str, new: &str) {
        let rename = |source: Option<&mut Source>| match source {
            Some(Source::Playlist { uri: at, name }) if at == uri => new.clone_into(name),
            _ => {}
        };
        rename(self.screen.trail.last_mut());
        self.update_listing(|listing| rename(listing.source.as_mut()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        state::Listing,
        testing::{self, key, mouse},
    };
    use rexkit_block::RexBlock;
    use std::fs;

    const URI: &str = "spotify:playlist:p";

    /// A pane on the playlist "Old", with its form open.
    #[test]
    fn a_new_playlist_from_the_picker_takes_the_songs() {
        for keys in [&["c"][..], &["Up", "Enter"][..]] {
            let mut pane = testing::pane();
            let uri = "spotify:track:1,spotify:track:2".to_owned();
            pane.open(Source::AddTo { uri: uri.clone() });
            assert_eq!(pane.screen.list.selected, 1);
            crate::state::Listing::update(|listing| {
                let row = |name: &str, uri: &str| crate::api::Found {
                    name: name.to_owned(),
                    uri: uri.to_owned(),
                    ..Default::default()
                };
                listing.loading = false;
                listing.rows = vec![row("New playlist…", ""), row("Mix", "spotify:playlist:m")];
            });
            let _ = testing::started();
            for key in keys.iter().chain(&["M", "Enter"]) {
                pane.on_key(testing::key(key));
            }
            assert_eq!(
                testing::started().last(),
                Some(&vec!["create".into(), "M".into(), uri])
            );
        }
    }

    fn editing(description: &str, public: Option<bool>) -> Spotify {
        let mut pane = testing::pane();
        pane.open(Source::Playlist {
            uri: URI.to_owned(),
            name: "Old".to_owned(),
        });
        let about = About {
            description: description.to_owned(),
            public,
            ..About::default()
        };
        pane.edit_form(URI.to_owned(), "Old".to_owned(), Some(about));
        pane
    }

    fn press(pane: &mut Spotify, keys: &[&str]) {
        for name in keys {
            pane.on_key(key(name));
        }
    }

    fn form(pane: &Spotify) -> Option<&Form> {
        match &pane.screen.mode {
            Mode::Edit(form) => Some(form),
            _ => None,
        }
    }

    fn saved() -> Option<Details> {
        let words = testing::started()
            .into_iter()
            .find(|words| words[0] == "details")?;
        assert_eq!(words[1], URI);
        serde_json::from_str(&words[2]).ok()
    }

    #[test]
    fn saves_what_changed_and_renames_the_list() {
        let mut pane = editing("", None);
        press(&mut pane, &["2", "Tab", "h", "i", "Down", "Space", "Enter"]);
        let expected = Details {
            name: Some("Old2".to_owned()),
            description: Some("hi".to_owned()),
            public: Some(true),
            cover: None,
        };
        assert_eq!(saved(), Some(expected));
        assert!(form(&pane).is_none());
        let named = |source: Option<&Source>| matches!(source, Some(Source::Playlist { name, .. }) if name == "Old2");
        assert!(named(pane.screen.trail.last()));
        assert!(named(Listing::load().source.as_ref()));
    }

    #[test]
    fn saves_nothing_when_nothing_changed_or_on_esc() {
        for last in ["Enter", "Esc"] {
            let mut pane = editing("D", Some(false));
            press(&mut pane, &[last]);
            assert!(form(&pane).is_none());
            assert_eq!(saved(), None);
        }
    }

    #[test]
    fn says_why_it_does_not_save() {
        let mut pane = editing("D", Some(false));
        let ctrl_u = KeyEvent {
            ctrl: true,
            ..key("u")
        };
        pane.on_key(ctrl_u.clone());
        press(&mut pane, &["Enter"]);
        assert!(testing::screen(&pane).contains("needs a name"));
        press(&mut pane, &["N", "Tab"]);
        assert!(!testing::screen(&pane).contains("needs a name"));
        pane.on_key(ctrl_u.clone());
        press(&mut pane, &["Enter"]);
        assert!(testing::screen(&pane).contains("can't be emptied"));
        press(&mut pane, &["D", "Up", "Up"]);
        pane.on_paste("cover.jpg");
        press(&mut pane, &["Enter"]);
        assert!(testing::screen(&pane).contains("full path"));
        pane.on_key(ctrl_u);
        pane.on_paste(&testing::dir().join("none.jpg").display().to_string());
        press(&mut pane, &["Enter"]);
        assert!(testing::screen(&pane).contains("Can't open"));
        assert_eq!(saved(), None);
    }

    #[test]
    fn takes_a_pasted_cover_in_quotes() {
        let mut pane = editing("", Some(true));
        let path = testing::dir().join("my cover.jpg");
        assert!(fs::create_dir_all(testing::dir()).is_ok());
        assert!(fs::write(&path, [0xff, 0xd8, 0xff]).is_ok());
        press(&mut pane, &["Up"]);
        pane.on_paste(&format!("\"{}\"\r\n", path.display()));
        press(&mut pane, &["Enter"]);
        let cover = saved().and_then(|details| details.cover);
        assert_eq!(cover, Some(path.display().to_string()));
    }

    #[test]
    fn reads_the_paths_that_people_give() {
        let home = testing::dir();
        let read = |typed: &str| cover_path(typed, Some(&home));
        assert_eq!(read("  "), Ok(None));
        assert_eq!(read("''"), Ok(None));
        assert_eq!(read("~/a.jpg"), Ok(Some(home.join("a.jpg"))));
        assert_eq!(read("'~\\a.jpg'"), Ok(Some(home.join("a.jpg"))));
        assert_eq!(read("~"), Ok(Some(home.join(""))));
        assert!(read("~other/a.jpg").is_err());
        assert!(cover_path("~/a.jpg", None).is_err());
    }

    #[test]
    fn moves_between_fields_and_changes_who_sees_it() {
        let mut pane = editing("", None);
        let shift_tab = KeyEvent {
            shift: true,
            ..key("Tab")
        };
        pane.on_key(shift_tab);
        assert_eq!(form(&pane).map(|form| form.field), Some(COVER));
        press(&mut pane, &["Tab", "BackTab", "Up", "x"]);
        assert_eq!(form(&pane).map(|form| form.field), Some(VISIBILITY));
        // Unknown can be left alone again.
        for shows in ["[public]", "[private]", "[unchanged]"] {
            press(&mut pane, &["Space"]);
            assert!(testing::screen(&pane).contains(shows));
        }
        pane.on_paste("ignored");
        let mut pane = editing("", Some(true));
        press(&mut pane, &["Down", "Down", "Space", "Space"]);
        assert_eq!(form(&pane).and_then(|form| form.public), Some(true));
    }

    #[test]
    fn a_click_picks_a_field() {
        let mut pane = editing("Words", Some(false));
        pane.on_mouse(mouse(MouseKind::Down, 5, FIELDS_FROM + 2));
        assert_eq!(form(&pane).and_then(|form| form.public), Some(true));
        pane.on_mouse(mouse(MouseKind::Down, 5, FIELDS_FROM + 1));
        pane.on_mouse(mouse(MouseKind::ScrollDown, 5, FIELDS_FROM));
        for outside in [2, FIELDS_FROM + 4] {
            pane.on_mouse(mouse(MouseKind::Down, 5, outside));
        }
        assert_eq!(form(&pane).map(|form| form.field), Some(DESCRIPTION));
        let screen = testing::screen(&pane);
        assert!(screen.contains("Words") && screen.contains("public"));
        pane.on_mouse(mouse(MouseKind::Down, 4, 1));
        assert!(matches!(pane.screen.mode, Mode::Browse));
    }

    #[test]
    fn a_new_playlist_has_only_a_name() {
        let mut pane = testing::pane();
        pane.open(Source::Library);
        press(&mut pane, &["c", "Enter", "Tab"]);
        assert_eq!(form(&pane).map(|form| form.field), Some(NAME));
        assert!(!testing::screen(&pane).contains("Description"));
        press(&mut pane, &["M", "Enter"]);
        assert_eq!(
            testing::started().last(),
            Some(&vec!["create".into(), "M".into()])
        );
    }

    #[test]
    fn the_form_is_kept_between_events() {
        let mut pane = editing("Kept", Some(true));
        press(&mut pane, &["Tab"]);
        let mut again = Spotify::load();
        again.on_init(pane.save_state());
        assert_eq!(
            form(&again).map(|form| (form.field, form.description.text())),
            Some((DESCRIPTION, "Kept"))
        );
    }

    #[test]
    fn reads_escapes_once() {
        assert_eq!(unescape("a &amp;lt; &#x27;b&#x27;"), "a &lt; 'b'");
    }
}
