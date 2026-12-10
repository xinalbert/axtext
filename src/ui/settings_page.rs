//! Owns the shared draft, the form and JSON views, and settings file actions.

use super::split::{Direction, Split};
use super::{App, Tab};
use crate::buffer::{Buffer, Pt};
use crate::cmd::{Cmd, PanelKind};
use crate::file_io::{self, Encoding, FileStamp};
use crate::i18n::Locale;
use crate::prefs::{self, form, Settings, DEFAULT_PREFERENCES};
use crate::syntax::Lang;
use egui::{Context, Id, RichText, Ui};
use serde_json::{Map, Value};
use std::io;
use std::path::{Path, PathBuf};

const DEFAULT_NAME: &str = "Preferences.default.jsonc";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Close {
    Page,
    NewTab,
    Window,
    Quit,
}

enum Pending {
    Close(Close),
    Import(String),
    SaveResult(Result<(), String>),
}

#[derive(Clone, Copy)]
enum Action {
    Back,
    ToggleView,
    Save,
    Import,
    Export,
    Discard,
    Cancel,
    SaveAndClose,
    AcknowledgeSave,
}

pub(super) struct SettingsPage {
    pub tabs: [u64; 2],
    pub previous_tab: Option<u64>,
    pub previous_split: Option<Split>,
    previous_panel: (bool, PanelKind),
    feedback: Option<(String, bool)>,
    pending: Option<Pending>,
    show_minimap: bool,
    json: bool,
    form: crate::view::settings::State,
    inherited: Map<String, Value>,
}

impl App {
    pub(crate) fn open_settings(&mut self, ctx: &Context) {
        if self.settings_open() || self.is_saving() || self.file_modal_visible() {
            return;
        }
        let Some(path) = self.preferences_path.clone() else {
            return;
        };
        let start = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let inherited = Settings::inherited_values(&start, &path);
        let user = match open_preferences(path, &self.settings) {
            Ok(buffer) => Tab::new(buffer),
            Err(error) => {
                self.set_status(&error_message(self.locale, error));
                return;
            }
        };
        let default_path = std::env::current_dir()
            .ok()
            .map(|dir| dir.join("data").join(DEFAULT_NAME))
            .filter(|path| path.is_file())
            .or_else(|| {
                let path = std::env::current_exe()
                    .ok()?
                    .parent()?
                    .join("data")
                    .join(DEFAULT_NAME);
                path.is_file().then_some(path)
            });
        let mut defaults = Tab::new(
            default_path
                .as_deref()
                .and_then(|path| Buffer::open(path, &self.settings, Some(Encoding::Utf8)).ok())
                .unwrap_or_else(|| {
                    named_buffer(
                        DEFAULT_PREFERENCES,
                        PathBuf::from(DEFAULT_NAME),
                        &self.settings,
                    )
                }),
        );
        defaults.locked = true;
        let ids = [defaults.id, user.id];
        self.settings_page = Some(SettingsPage {
            tabs: ids,
            previous_tab: self.tabs.get(self.cur).map(|tab| tab.id),
            previous_split: self.split.take(),
            previous_panel: (self.panel_open, self.panel.clone()),
            feedback: None,
            pending: None,
            show_minimap: !self.settings.hide_minimap,
            json: false,
            form: Default::default(),
            inherited,
        });
        self.overlay = None;
        self.cancel_composition();
        self.dragging = false;
        self.search.clear();
        self.panel_open = false;
        self.tabs.extend([defaults, user]);
        self.cur = self.tabs.len() - 1;
        self.split = Some(Split::new(Direction::Right, ids, 1));
        self.apply_pane_geometry(Default::default());
        self.focus_editor(ctx);
    }

    fn leave_settings(&mut self) {
        let Some(page) = self.settings_page.take() else {
            return;
        };
        self.tabs.retain(|tab| !page.tabs.contains(&tab.id));
        self.cur = self
            .tabs
            .iter()
            .position(|tab| Some(tab.id) == page.previous_tab)
            .unwrap_or(0);
        self.split = page.previous_split;
        self.sync_split();
        if let Some(split) = &self.split {
            self.apply_pane_geometry(split.panes[split.active]);
        }
        (self.panel_open, self.panel) = page.previous_panel;
        self.cancel_composition();
        self.dragging = false;
        self.layout_dirty = true;
    }

    pub(crate) fn settings_open(&self) -> bool {
        self.settings_page.is_some()
    }

    pub(crate) fn settings_form_open(&self) -> bool {
        self.settings_page.as_ref().is_some_and(|page| !page.json)
    }

    pub(crate) fn draw_settings_form(&mut self, ui: &mut Ui) {
        let Some(index) = self.user_settings_index() else { return };
        let page = self.settings_page.as_mut().expect("settings page");
        let tab = &mut self.tabs[index];
        let Some((key, edit)) = page.form.show(
            ui, self.locale, self.pal, &tab.buf, &page.inherited, !tab.is_read_only(),
        ) else { return };
        if let Some(inherited) = page.inherited.get(key) {
            page.feedback = form::update(&mut tab.buf, key, edit, inherited, self.time * 1000.0)
                .err().map(|error| (error_message(self.locale, error), true));
            ui.ctx().request_repaint();
        }
    }

    pub(crate) fn settings_prompt_open(&self) -> bool {
        self.settings_page
            .as_ref()
            .is_some_and(|page| page.pending.is_some())
    }

    fn user_settings_index(&self) -> Option<usize> {
        let page = self.settings_page.as_ref()?;
        self.tabs.iter().position(|tab| tab.id == page.tabs[1])
    }

    pub(super) fn settings_dirty(&self) -> bool {
        self.user_settings_index()
            .is_some_and(|index| self.tabs[index].buf.dirty)
    }

    pub(super) fn prepare_settings_close(&mut self, close: Close) -> bool {
        if self.settings_dirty() {
            let page = self.settings_page.as_mut().expect("settings page");
            if !matches!(page.pending, Some(Pending::Close(Close::Quit))) {
                page.pending = Some(Pending::Close(close));
            }
            return false;
        }
        self.leave_settings();
        true
    }

    pub(crate) fn close_settings_tab(&mut self, ctx: &Context) {
        self.settings_action(Action::Back, ctx);
    }

    pub(crate) fn new_tab_from_settings(&mut self, ctx: &Context) {
        if self.prepare_settings_close(Close::NewTab) {
            self.run(Cmd::New, ctx);
        }
        ctx.request_repaint();
    }

    pub(crate) fn run_settings_command(&mut self, cmd: &Cmd, ctx: &Context) -> bool {
        if !self.settings_open() {
            return false;
        }
        if self.settings_prompt_open() {
            return true;
        }
        match cmd {
            Cmd::Save | Cmd::SaveAll => self.settings_action(Action::Save, ctx),
            Cmd::Close => self.close_settings_tab(ctx),
            Cmd::CloseWindow | Cmd::Quit => return false,
            _ if self.settings_form_open() => {}
            _ => return !cmd.available_in_settings(),
        }
        true
    }

    pub(crate) fn settings_tab_ids(&self) -> Option<[u64; 2]> {
        self.settings_page.as_ref().map(|page| page.tabs)
    }

    pub(crate) fn tab_label(&self, tab: &Tab) -> String {
        if let Some(page) = &self.settings_page {
            let label = if tab.id == page.tabs[0] {
                "settings-default"
            } else if page.json {
                "settings-user"
            } else {
                "settings-form"
            };
            self.locale.text(label).into_owned()
        } else {
            tab.display_name(self.locale)
        }
    }

    pub(crate) fn show_minimap(&self) -> bool {
        self.settings_page
            .as_ref()
            .map_or(!self.settings.hide_minimap, |page| page.show_minimap)
    }

    pub(crate) fn draw_settings_toolbar(&mut self, ui: &mut Ui) {
        let Some(page) = &self.settings_page else {
            return;
        };
        let locale = self.locale;
        let mut show_minimap = page.show_minimap;
        let panel = egui::Panel::top("axtext.settings.actions").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button(locale.text("settings-back")).clicked() {
                    return Some(Action::Back);
                }
                ui.separator();
                let view = if page.json { "settings-view-form" } else { "settings-view-json" };
                if ui.button(locale.text(view)).clicked() {
                    return Some(Action::ToggleView);
                }
                if ui.button(locale.text("settings-import")).clicked() {
                    return Some(Action::Import);
                }
                if ui.button(locale.text("settings-export")).clicked() {
                    return Some(Action::Export);
                }
                let save = ui
                    .add_enabled(
                        self.user_settings_index()
                            .is_some_and(|index| !self.tabs[index].is_read_only()),
                        egui::Button::new(locale.text("cmd-save")),
                    )
                    .clicked();
                if page.json {
                    ui.separator();
                    ui.checkbox(&mut show_minimap, locale.text("settings-minimap"));
                }
                save.then_some(Action::Save)
            })
            .inner
            .or_else(|| {
                if let Some((message, error)) = &page.feedback {
                    ui.label(RichText::new(message).color(if *error {
                        self.pal.invalid
                    } else {
                        self.pal.text_dim
                    }));
                }
                None
            })
        });
        if let Some(page) = &mut self.settings_page {
            page.show_minimap = show_minimap;
        }
        if let Some(action) = panel.inner {
            self.settings_action(action, &ui.ctx().clone());
        }
    }

    pub(crate) fn draw_settings_confirmation(&mut self, ctx: &Context) {
        let Some(page) = &self.settings_page else {
            return;
        };
        let Some(pending) = &page.pending else { return };
        let locale = self.locale;
        let pal = self.pal;
        if let Pending::SaveResult(result) = pending {
            let title = if result.is_ok() { "settings-save-success" } else { "settings-save-failed" };
            let modal = crate::view::dialog::show(
                ctx, pal, Id::unique("axtext.settings.save_result"), locale.text(title),
                |ui| {
                    match result {
                        Ok(()) => { ui.label(locale.text("settings-saved")); }
                        Err(message) => { ui.label(RichText::new(message).color(pal.invalid)); }
                    }
                    crate::view::dialog::actions(ui, |ui| {
                        crate::view::dialog::primary(ui, pal, locale.text("settings-acknowledge"), true)
                    })
                },
            );
            if modal.inner || modal.should_close() {
                self.settings_action(Action::AcknowledgeSave, ctx);
            }
            return;
        }
        let (title, first, action) = match pending {
            Pending::Close(_) => ("settings-save-changes", "cmd-save", Action::SaveAndClose),
            Pending::Import(_) => ("settings-replace-draft", "settings-import", Action::Import),
            Pending::SaveResult(_) => unreachable!(),
        };
        let modal = crate::view::dialog::show(
            ctx,
            pal,
            Id::unique("axtext.settings.confirm"),
            locale.text(title),
            |ui| {
                if let Some((message, true)) = &page.feedback {
                    ui.label(RichText::new(message).color(pal.invalid));
                }
                crate::view::dialog::actions(ui, |ui| {
                    if crate::view::dialog::primary(ui, pal, locale.text(first), true) {
                        return Some(action);
                    }
                    if matches!(pending, Pending::Close(_))
                        && ui.button(locale.text("discard")).clicked()
                    {
                        return Some(Action::Discard);
                    }
                    ui.button(locale.text("cancel"))
                        .clicked()
                        .then_some(Action::Cancel)
                })
            },
        );
        if let Some(action) = modal
            .inner
            .or_else(|| modal.should_close().then_some(Action::Cancel))
        {
            self.settings_action(action, ctx);
        }
    }

    fn settings_action(&mut self, action: Action, ctx: &Context) {
        let Some(index) = self.user_settings_index() else {
            return;
        };
        let locale = self.locale;
        let result = match action {
            Action::Back => {
                if self.prepare_settings_close(Close::Page) {
                    self.focus_editor(ctx);
                }
                Ok(None)
            }
            Action::ToggleView => {
                let page = self.settings_page.as_mut().expect("settings page");
                page.json = !page.json;
                self.apply_pane_geometry(Default::default());
                self.focus_editor(ctx);
                Ok(None)
            }
            Action::Save => {
                let result = save(&mut self.tabs[index]).map_err(|error| error_message(locale, error));
                let page = self.settings_page.as_mut().expect("settings page");
                page.feedback = None;
                page.pending = Some(Pending::SaveResult(result));
                Ok(None)
            }
            Action::Import => self.import_settings(index, ctx).map(|()| None),
            Action::Export => self.export_settings(index),
            Action::SaveAndClose => save(&mut self.tabs[index]).map(|()| {
                self.complete_settings_close(ctx);
                None
            }),
            Action::Discard => {
                self.complete_settings_close(ctx);
                Ok(None)
            }
            Action::Cancel => {
                let page = self.settings_page.as_mut().expect("settings page");
                if matches!(page.pending.take(), Some(Pending::Close(Close::Quit))) {
                    self.window_request = Some(super::workspace::WindowRequest::CancelQuit);
                    ctx.request_repaint_of(egui::ViewportId::ROOT);
                }
                self.focus_editor(ctx);
                Ok(None)
            }
            Action::AcknowledgeSave => {
                self.settings_page.as_mut().expect("settings page").pending = None;
                self.focus_editor(ctx);
                Ok(None)
            }
        };
        if let Some(page) = &mut self.settings_page {
            match result {
                Ok(Some("settings-saved")) => {
                    page.feedback = None;
                    page.pending = Some(Pending::SaveResult(Ok(())));
                }
                Ok(Some(id)) => page.feedback = Some((locale.text(id).into_owned(), false)),
                Ok(None) => {}
                Err(error) => page.feedback = Some((error_message(locale, error), true)),
            }
        }
        ctx.request_repaint();
    }

    fn complete_settings_close(&mut self, ctx: &Context) {
        let pending = self
            .settings_page
            .as_mut()
            .and_then(|page| page.pending.take());
        self.leave_settings();
        self.focus_editor(ctx);
        match pending {
            Some(Pending::Close(Close::Window)) => self.request_close_window(ctx),
            Some(Pending::Close(Close::NewTab)) => self.run(Cmd::New, ctx),
            _ => {}
        }
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }

    fn import_settings(&mut self, index: usize, ctx: &Context) -> io::Result<()> {
        let page = self.settings_page.as_mut().expect("settings page");
        let text = if let Some(Pending::Import(text)) = page.pending.take() {
            text
        } else {
            let Some(path) = file_dialog(self.locale, "settings-import").pick_file() else {
                return Ok(());
            };
            let text = read_import(&path)?;
            if self.tabs[index].buf.dirty {
                page.pending = Some(Pending::Import(text));
                return Ok(());
            }
            text
        };
        if self.tabs[index].is_read_only() {
            return Err(io::Error::other("user settings are read-only"));
        }
        let buffer = &mut self.tabs[index].buf;
        let end = buffer.lines().len() - 1;
        buffer.replace_ranges(
            [(Pt::default()..Pt::new(end, buffer.line_len(end)), text)],
            self.time * 1000.0,
        );
        page.feedback = None;
        self.activate_split_pane(1, ctx);
        self.after_edit(ctx);
        Ok(())
    }

    fn export_settings(&mut self, index: usize) -> io::Result<Option<&'static str>> {
        let Some(path) = file_dialog(self.locale, "settings-export")
            .set_file_name("Preferences.json")
            .save_file()
        else {
            return Ok(None);
        };
        let tab = &mut self.tabs[index];
        let active = tab.buf.path.as_deref().expect("preferences path");
        if path == active
            || std::fs::canonicalize(&path)
                .ok()
                .zip(std::fs::canonicalize(active).ok())
                .is_some_and(|(export, active)| export == active)
        {
            save(tab)?;
            return Ok(Some("settings-saved"));
        }
        let stamp = FileStamp::at(&path)?;
        write(&tab.buf, &path, stamp.as_ref())?;
        Ok(Some("settings-exported"))
    }
}

fn named_buffer(text: &str, path: PathBuf, settings: &Settings) -> Buffer {
    let mut buffer = Buffer::from_text(text, settings);
    buffer.lang = Lang::from_path(&path.to_string_lossy());
    buffer.path = Some(path);
    buffer
}

fn open_preferences(path: PathBuf, settings: &Settings) -> io::Result<Buffer> {
    match Buffer::open(&path, settings, Some(Encoding::Utf8)) {
        Ok(buffer) => Ok(buffer),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            Ok(named_buffer("{\n}\n", path, settings))
        }
        Err(error) => Err(error),
    }
}

fn read_import(path: &Path) -> io::Result<String> {
    let (bytes, _, _) = file_io::read_file(path)?;
    let (text, _, _) = file_io::decode(&bytes, Some(Encoding::Utf8), Encoding::Utf8)?;
    prefs::validate_user_preferences(&text)?;
    Ok(text.into_owned())
}

fn save(tab: &mut Tab) -> io::Result<()> {
    if tab.is_read_only() {
        return Err(io::Error::other("user settings are read-only"));
    }
    let buffer = &mut tab.buf;
    let path = buffer.path.as_deref().expect("preferences path");
    let stamp = write(buffer, path, buffer.disk_stamp.as_ref())?;
    buffer.mark_saved(stamp);
    tab.external_change = false;
    Ok(())
}

fn write(buffer: &Buffer, path: &Path, expected: Option<&FileStamp>) -> io::Result<FileStamp> {
    let text = buffer.as_text(&Settings::default());
    prefs::validate_user_preferences(&text)?;
    file_io::create_parent(path)?;
    file_io::atomic_write(path, expected, |file| {
        file_io::encode(&text, &buffer.format, file)
    })
}

fn error_message(locale: Locale, error: io::Error) -> String {
    locale
        .with("settings-error", [("error", error.to_string().into())])
        .into_owned()
}

fn file_dialog(locale: Locale, title: &'static str) -> rfd::FileDialog {
    rfd::FileDialog::new()
        .set_title(locale.text(title))
        .add_filter("JSON / JSONC", &["json", "jsonc"])
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect};
    use std::fs;

    #[test]
    fn form_search_and_checkbox_edit_the_same_draft_as_json() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Preferences.json");
        let original = "{\n  \"show_line_numbers\": true, // keep\n  \"unknown\": 12,\n}";
        fs::write(&path, original).unwrap();
        let ctx = Context::default();
        let mut app = App::new(Settings::default(), &[], None, None);
        app.locale = Locale::English;
        app.preferences_path = Some(path.clone());
        app.run(Cmd::OpenSettings, &ctx);
        assert!(app.settings_form_open());
        let pass = |app: &mut App, events| {
            ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 700.0))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    app.process_input(&ctx);
                    crate::view::paint(app, ui);
                },
            )
        };
        let find = |output: &egui::FullOutput, label: &str| {
            output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == label => Some(text.visual_bounding_rect().center()),
                _ => None,
            })
        };
        let click = |app: &mut App, pos| {
            for pressed in [true, false] {
                pass(app, vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
                    },
                ]).drop_without_applying_deltas();
            }
        };
        let output = pass(&mut app, vec![]);
        let search = find(&output, "Search settings").unwrap();
        output.drop_without_applying_deltas();
        click(&mut app, search);
        pass(&mut app, vec![Event::Text("show_line_numbers".into())]).drop_without_applying_deltas();
        let output = pass(&mut app, vec![]);
        assert!(find(&output, "Line numbers").is_some());
        assert!(find(&output, "Font size").is_none());
        let checkbox = find(&output, "Enabled").unwrap();
        output.drop_without_applying_deltas();
        click(&mut app, checkbox);
        assert!(app.settings_dirty());
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        app.settings_action(Action::ToggleView, &ctx);
        let index = app.user_settings_index().unwrap();
        let expected = original.replace("true", "false");
        assert_eq!(form::source(&app.tabs[index].buf), expected);
        app.run(Cmd::Save, &ctx);
        assert_eq!(fs::read_to_string(path).unwrap(), expected);
    }

    #[test]
    fn invisible_checkboxes_save_independent_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("axtext/Preferences.json");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, r#"{"draw_white_space":"selection"}"#).unwrap();
        let ctx = Context::default();
        let mut app = App::new(Settings::default(), &[], None, None);
        app.locale = Locale::English;
        app.preferences_path = Some(path.clone());
        app.run(Cmd::OpenSettings, &ctx);
        let frame = |app: &mut App, events| {
            ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 700.0))),
                    events,
                    ..Default::default()
                },
                |ui| crate::view::paint(app, ui),
            )
        };
        let click = |app: &mut App, label| {
            let output = frame(app, vec![]);
            let pos = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == label => {
                    Some(text.visual_bounding_rect().center())
                }
                _ => None,
            }).unwrap_or_else(|| panic!("missing settings control {label}"));
            output.drop_without_applying_deltas();
            for pressed in [true, false] {
                frame(app, vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
                    },
                ]).drop_without_applying_deltas();
            }
        };
        click(&mut app, "Search settings");
        frame(&mut app, vec![Event::Text("invisible_character_visibility".into())])
            .drop_without_applying_deltas();
        click(&mut app, "Space");
        click(&mut app, "CRLF");
        click(&mut app, "Space");
        app.run(Cmd::Save, &ctx);
        let saved = prefs::parse_overrides(&fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(saved["draw_white_space"], "selection");
        assert_eq!(
            saved["invisible_character_visibility"],
            serde_json::json!({"U+0020": false, "CRLF": true}),
        );
    }

    #[test]
    fn settings_tabs_focus_panes_and_minimap_preview_leaves_preferences_intact() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Preferences.json");
        fs::write(&path, "{}").unwrap();
        let ctx = Context::default();
        let mut app = App::new(Settings::default(), &[], None, None);
        app.preferences_path = Some(path.clone());
        app.run(Cmd::OpenSettings, &ctx);
        let defaults = app.settings_tab_ids().unwrap()[0];
        app.settings_action(Action::ToggleView, &ctx);
        let minimap_label = app.locale.text("settings-minimap");

        let mut frame = |events| {
            ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 700.0))),
                    events,
                    ..Default::default()
                },
                |ui| crate::view::paint(&mut app, ui),
            )
        };
        let output = frame(vec![]);
        let minimap = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == minimap_label.as_ref() => {
                    Some(text.visual_bounding_rect().center())
                }
                _ => None,
            })
            .expect("minimap checkbox");
        output.drop_without_applying_deltas();
        let default_tab = ctx
            .read_response(Id::unique("axtext.tabs").with(("tab", defaults)))
            .expect("default settings tab")
            .interact_rect
            .center();
        for pos in [default_tab, minimap] {
            for pressed in [true, false] {
                frame(vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ])
                .drop_without_applying_deltas();
            }
        }

        assert_eq!(app.tabs[app.cur].id, defaults);
        assert!(app
            .split
            .as_ref()
            .unwrap()
            .panes
            .iter()
            .all(|pane| !pane.minimap.is_positive()));
        assert!(!app.settings.hide_minimap);
        assert_eq!(fs::read_to_string(path).unwrap(), "{}");
    }

    #[test]
    fn settings_uses_the_named_files_and_restores_the_original_split() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Preferences.json");
        fs::write(&path, r#"{"show_rulers": true}"#).unwrap();
        let ctx = Context::default();
        let mut app = App::new(Settings::default(), &[], None, None);
        app.preferences_path = Some(path.clone());
        app.run(Cmd::SplitDown, &ctx);
        let original = app.split.as_ref().unwrap().tabs;
        app.run(Cmd::OpenSettings, &ctx);
        let settings = app.split.as_ref().unwrap();
        assert_eq!(settings.direction, Direction::Right);
        let defaults = app
            .tabs
            .iter()
            .find(|tab| tab.id == settings.tabs[0])
            .unwrap();
        assert!(defaults.is_read_only());
        assert!(defaults.buf.path.as_ref().unwrap().ends_with(DEFAULT_NAME));
        assert_eq!(app.tabs[app.cur].buf.path.as_ref(), Some(&path));
        assert_eq!(
            app.tabs[app.cur].buf.line_text(0),
            r#"{"show_rulers": true}"#
        );

        app.tabs[app.cur].buf.insert(" ", 0.0);
        app.run(Cmd::Close, &ctx);
        assert!(app.settings_prompt_open());
        app.settings_action(Action::SaveAndClose, &ctx);
        assert!(!app.settings_open());
        let restored = app.split.as_ref().unwrap();
        assert_eq!(restored.direction, Direction::Down);
        assert_eq!(restored.tabs, original);
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            r#" {"show_rulers": true}"#
        );
    }

    #[test]
    fn preferences_transfer_validates_drafts_and_preserves_external_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Preferences.json");
        let transfer = dir.path().join("transfer.jsonc");
        fs::write(&path, "{}").unwrap();
        let mut tab = Tab::new(open_preferences(path.clone(), &Settings::default()).unwrap());
        fs::write(&transfer, r#"{"ruler_width": 0}"#).unwrap();
        assert!(read_import(&transfer).is_err());
        let draft = "{\n  // Keep the ruler comment\n  \"show_rulers\": false,\n}\n";
        fs::write(&transfer, draft).unwrap();
        let text = read_import(&transfer).unwrap();
        tab.buf
            .replace_ranges([(Pt::default()..Pt::new(0, 2), text)], 0.0);
        let export = dir.path().join("export.jsonc");
        write(&tab.buf, &export, None).unwrap();
        assert_eq!(fs::read_to_string(export).unwrap(), draft);
        assert!(tab.buf.dirty);
        fs::write(&path, r#"{"font_size": 16}"#).unwrap();
        assert!(save(&mut tab).is_err());
        assert!(tab.buf.dirty);
        assert_eq!(fs::read_to_string(path).unwrap(), r#"{"font_size": 16}"#);
    }

    #[test]
    fn settings_tab_close_button_checks_the_draft_in_both_views() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Preferences.json");
        fs::write(&path, "{}").unwrap();
        let ctx = Context::default();
        let mut app = App::new(Settings::default(), &[], None, None);
        app.preferences_path = Some(path.clone());
        let original_tab = app.tabs[app.cur].id;
        app.run(Cmd::OpenSettings, &ctx);
        let [defaults, user] = app.settings_tab_ids().unwrap();
        let pass = |app: &mut App, events| {
            ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 700.0))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    app.process_input(&ctx);
                    crate::view::paint(app, ui);
                },
            ).drop_without_applying_deltas();
        };
        let close_tab = |app: &mut App, tab| {
            pass(app, vec![]);
            let close = Id::unique("axtext.tabs").with(("tab", tab)).with("close");
            let pos = ctx.read_response(close).expect("settings tab close button").interact_rect.center();
            for pressed in [true, false] {
                pass(app, vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
                    },
                ]);
            }
        };

        app.tabs[app.cur].buf.insert(" ", 0.0);
        close_tab(&mut app, user);
        assert!(matches!(app.settings_page.as_ref().unwrap().pending, Some(Pending::Close(Close::Page))));
        app.settings_action(Action::Cancel, &ctx);
        assert!(app.settings_dirty());
        app.settings_action(Action::ToggleView, &ctx);
        close_tab(&mut app, defaults);
        assert!(matches!(app.settings_page.as_ref().unwrap().pending, Some(Pending::Close(Close::Page))));
        app.settings_action(Action::Discard, &ctx);
        assert!(!app.settings_open());
        assert_eq!(app.tabs[app.cur].id, original_tab);
        assert_eq!(fs::read_to_string(path).unwrap(), "{}");
    }

    #[test]
    fn settings_save_reports_success_and_errors_in_a_modal() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Preferences.json");
        fs::write(&path, "{}").unwrap();
        let ctx = Context::default();
        let mut app = App::new(Settings::default(), &[], None, None);
        app.locale = Locale::English;
        app.preferences_path = Some(path.clone());
        app.run(Cmd::OpenSettings, &ctx);
        let index = app.user_settings_index().unwrap();
        app.tabs[index].buf.insert("broken", 0.0);
        app.run(Cmd::Save, &ctx);

        let check_modal = |app: &mut App, title| {
            let input = || RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 700.0))),
                ..Default::default()
            };
            ctx.run_ui(input(), |ui| crate::view::paint(app, ui)).drop_without_applying_deltas();
            let output = ctx.run_ui(input(), |ui| crate::view::paint(app, ui));
            assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Text(text) if text.galley.text() == title)));
            output.drop_without_applying_deltas();
            let mut input = input();
            input.events.push(Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            });
            ctx.run_ui(input, |ui| {
                app.process_input(&ctx);
                crate::view::paint(app, ui);
            }).drop_without_applying_deltas();
            assert!(!app.settings_prompt_open());
            assert!(app.settings_open());
        };

        check_modal(&mut app, "Could not save settings");
        assert!(app.settings_dirty());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{}");
        app.tabs[index].buf.undo(1.0);
        app.tabs[index].buf.insert(" ", 2.0);
        app.run(Cmd::Save, &ctx);
        check_modal(&mut app, "Settings saved");
        assert!(!app.settings_dirty());
        assert_eq!(fs::read_to_string(path).unwrap(), " {}");
    }
}
