//! Owns the shared draft, the form and JSON views, and settings file actions.

mod shortcuts;

use super::split::{Direction, Split};
use super::{App, Tab};
use crate::buffer::Buffer;
use crate::cmd::{Cmd, PanelKind};
use crate::file_io::{self, Encoding, FileStamp};
use crate::i18n::Locale;
use crate::prefs::{self, form, Settings};
use crate::syntax::Lang;
use egui::{Context, Id, RichText, Ui};
use serde_json::{Map, Value};
use std::io;
use std::path::{Path, PathBuf};

const DEFAULT_NAME: &str = "Preferences.default.jsonc";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Close {
    Page,
    AllTabs,
    Window,
    Quit,
}

enum Pending {
    Close(Close),
    SaveError(String),
}

#[derive(Clone, Copy)]
enum Action {
    About,
    Back,
    ToggleView,
    Save,
    Discard,
    Cancel,
    SaveAndClose,
    AcknowledgeSave,
}

pub(super) struct SettingsPage {
    pub tabs: [u64; 2],
    pub previous_tab: Option<u64>,
    split: Split,
    previous_panel: Option<(bool, PanelKind)>,
    feedback: Option<String>,
    pending: Option<Pending>,
    show_minimap: bool,
    json: bool,
    form: crate::view::settings::State,
    capture: Option<shortcuts::Capture>,
    inherited: Map<String, Value>,
}

impl App {
    pub(crate) fn open_settings(&mut self, ctx: &Context) {
        if self.is_saving() || self.file_modal_visible() || self.settings_prompt_open() {
            return;
        }
        if let Some(index) = self.user_settings_index() {
            self.select_tab(self.tabs[index].id, ctx);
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
        let mut defaults = Tab::new(defaults_buffer(self.locale, &self.settings));
        defaults.locked = true;
        let ids = [defaults.id, user.id];
        self.settings_page = Some(SettingsPage {
            tabs: ids,
            previous_tab: self.tabs.get(self.cur).map(|tab| tab.id),
            split: Split::new(Direction::Right, ids, 1),
            previous_panel: None,
            feedback: None,
            pending: None,
            show_minimap: !self.settings.hide_minimap,
            json: false,
            form: Default::default(),
            capture: None,
            inherited,
        });
        self.overlay = None;
        self.tabs.extend([defaults, user]);
        self.select_tab(ids[1], ctx);
    }

    fn leave_settings(&mut self, ctx: &Context) {
        let Some(index) = self.user_settings_index() else { return };
        let id = self.tabs[index].id;
        self.take_settings(id, ctx);
    }

    pub(super) fn take_settings(&mut self, id: u64, ctx: &Context) -> Option<(SettingsPage, [Tab; 2])> {
        if self.settings_tab_ids().map(|ids| ids[1]) != Some(id) {
            return None;
        }
        let page = self.settings_page.take()?;
        let current = self.tabs[self.cur].id;
        let [defaults, user] = page.tabs.map(|id| {
            let index = self.tabs.iter().position(|tab| tab.id == id).unwrap();
            self.tabs.remove(index)
        });
        self.cur = self.tabs.iter().position(|tab| tab.id == current)
            .or_else(|| self.tabs.iter().position(|tab| Some(tab.id) == page.previous_tab))
            .unwrap_or(0);
        if let Some((open, panel)) = page.previous_panel.clone() {
            self.panel_open = open;
            self.panel = panel;
            self.search.clear();
        }
        self.sync_split();
        self.cancel_composition();
        self.dragging = false;
        self.layout_dirty = true;
        if !self.comparison_active() {
            self.focus_editor(ctx);
        }
        Some((page, [defaults, user]))
    }

    pub(super) fn receive_settings(&mut self, mut page: SettingsPage, tabs: [Tab; 2]) {
        page.previous_tab = None;
        page.previous_panel = None;
        page.split.panes = Default::default();
        self.cur = if page.json { page.split.active } else { 1 };
        self.tabs = Vec::from(tabs);
        self.settings_page = Some(page);
        self.sync_split();
    }

    pub(crate) fn settings_active(&self) -> bool {
        !self.comparison_active()
            && self.tabs.get(self.cur).is_some_and(|tab| self.is_settings_tab(tab.id))
    }

    pub(super) fn settings_pane_tab(&self) -> Option<usize> {
        self.settings_page.as_ref().filter(|page| page.json).map(|page| page.split.active)
    }

    pub(crate) fn settings_form_open(&self) -> bool {
        self.settings_active() && self.settings_page.as_ref().is_some_and(|page| !page.json)
    }

    pub(super) fn sync_settings_panel(&mut self) {
        let active = self.settings_active();
        let Some(page) = &mut self.settings_page else { return };
        let switching = active != page.previous_panel.is_some();
        if active && page.previous_panel.is_none() {
            page.previous_panel = Some((self.panel_open, self.panel.clone()));
            self.panel_open = false;
            self.search.clear();
        } else if !active {
            page.capture = None;
            if let Some((open, panel)) = page.previous_panel.take() {
                self.panel_open = open;
                self.panel = panel;
                self.search.clear();
            }
            if let Some(tab) = self.tabs.get(self.cur).filter(|tab| !page.tabs.contains(&tab.id)) {
                page.previous_tab = Some(tab.id);
            }
        }
        if switching {
            self.apply_pane_geometry(Default::default());
        }
    }

    pub(crate) fn visible_split(&self) -> Option<&Split> {
        if self.settings_active() {
            self.settings_page.as_ref().filter(|page| page.json).map(|page| &page.split)
        } else {
            self.split.as_ref()
        }
    }

    pub(crate) fn visible_split_mut(&mut self) -> Option<&mut Split> {
        if self.settings_active() {
            self.settings_page.as_mut().filter(|page| page.json).map(|page| &mut page.split)
        } else {
            self.split.as_mut()
        }
    }

    pub(crate) fn draw_settings_form(&mut self, ui: &mut Ui) {
        let Some(index) = self.user_settings_index() else { return };
        let page = self.settings_page.as_mut().expect("settings page");
        let tab = &mut self.tabs[index];
        let Some((key, action)) = page.form.show(
            ui, self.locale, self.pal, &tab.buf, &page.inherited, !tab.is_read_only(),
        ) else { return };
        let edit = match action {
            crate::view::settings::Action::Record(target) => {
                page.capture = Some(shortcuts::Capture::new(target));
                self.chord = None;
                ui.ctx().memory_mut(|memory| {
                    if let Some(id) = memory.focused() {
                        memory.surrender_focus(id);
                    }
                });
                ui.ctx().request_repaint();
                return;
            }
            crate::view::settings::Action::Edit(edit) => edit,
        };
        if let Some(inherited) = page.inherited.get(key) {
            page.feedback = form::update(&mut tab.buf, key, edit, inherited, self.time * 1000.0)
                .err().map(|error| error_message(self.locale, error));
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

    pub(super) fn prepare_settings_close(&mut self, close: Close, ctx: &Context) -> bool {
        if self.settings_dirty() {
            let page = self.settings_page.as_mut().expect("settings page");
            page.capture = None;
            if !matches!(page.pending, Some(Pending::Close(Close::Quit))) {
                page.pending = Some(Pending::Close(close));
            }
            return false;
        }
        self.leave_settings(ctx);
        true
    }

    pub(crate) fn close_settings_tab(&mut self, ctx: &Context) {
        self.settings_action(Action::Back, ctx);
    }

    pub(crate) fn run_settings_command(&mut self, cmd: &Cmd, ctx: &Context) -> bool {
        if self.settings_prompt_open() {
            return !matches!(cmd, Cmd::Quit | Cmd::CloseWindow);
        }
        if !self.settings_active() {
            return false;
        }
        match cmd {
            Cmd::Save => self.settings_action(Action::Save, ctx),
            Cmd::Close => self.close_settings_tab(ctx),
            _ if cmd.available_in_settings_form() => return false,
            _ if !self.settings_form_open() && cmd.available_in_settings() => return false,
            _ => {}
        }
        true
    }

    pub(crate) fn settings_tab_ids(&self) -> Option<[u64; 2]> {
        self.settings_page.as_ref().map(|page| page.tabs)
    }

    pub(crate) fn is_settings_tab(&self, id: u64) -> bool {
        self.settings_tab_ids().is_some_and(|ids| ids.contains(&id))
    }

    pub(crate) fn tab_label(&self, tab: &Tab) -> String {
        if self.is_settings_tab(tab.id) {
            self.locale.text("settings-form").into_owned()
        } else {
            tab.display_name(self.locale)
        }
    }

    pub(crate) fn show_minimap(&self) -> bool {
        if self.settings_active() {
            return self.settings_page.as_ref().unwrap().show_minimap;
        }
        !self.settings.hide_minimap
    }

    pub(super) fn save_settings(&mut self, ctx: &Context) -> bool {
        let Some(index) = self.user_settings_index() else { return true };
        let error = self.write_preferences(index, ctx).err().map(|error| error_message(self.locale, error));
        let page = self.settings_page.as_mut().unwrap();
        page.feedback = None;
        page.pending = error.map(Pending::SaveError);
        ctx.request_repaint();
        page.pending.is_none()
    }

    fn write_preferences(&mut self, index: usize, ctx: &Context) -> io::Result<()> {
        save(&mut self.tabs[index])?;
        self.preferences_did_save(ctx);
        Ok(())
    }

    pub(super) fn refresh_settings_draft(&mut self, path: &Path, stamp: Option<&FileStamp>) {
        let Some(index) = self.user_settings_index() else { return };
        let tab = &mut self.tabs[index];
        if tab.buf.path.as_deref() != Some(path) || tab.buf.disk_stamp.as_ref() == stamp {
            return;
        }
        if tab.buf.dirty {
            tab.external_change = true;
            return;
        }
        if let Ok(mut buffer) = open_preferences(path.to_owned(), &self.settings) {
            if buffer.disk_stamp.as_ref() == stamp {
                buffer.set_regions(tab.buf.regions().to_vec());
                buffer.scroll_x = tab.buf.scroll_x;
                buffer.scroll_y = tab.buf.scroll_y;
                tab.replace_buffer(buffer, None);
                self.settings_page.as_mut().unwrap().form.invalidate_draft();
                self.layout_dirty = true;
            }
        }
    }

    pub(super) fn refresh_settings_defaults(&mut self) {
        let Some([defaults, _]) = self.settings_tab_ids() else {
            return;
        };
        let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == defaults) else {
            return;
        };
        let mut buffer = defaults_buffer(self.locale, &self.settings);
        buffer.set_regions(tab.buf.regions().to_vec());
        buffer.scroll_x = tab.buf.scroll_x;
        buffer.scroll_y = tab.buf.scroll_y;
        tab.replace_buffer(buffer, None);
        self.layout_dirty = true;
    }

    pub(super) fn refresh_settings_panel_preference(&mut self) {
        let visible = self.settings.panel_visible;
        if let Some((open, _)) = self.settings_page.as_mut().and_then(|page| page.previous_panel.as_mut()) {
            *open = visible;
        } else {
            self.panel_open = visible;
            if !visible {
                self.search.clear();
            }
        }
    }

    pub(crate) fn draw_settings_toolbar(&mut self, ui: &mut Ui) {
        let editable = self.user_settings_index()
            .is_some_and(|index| !self.tabs[index].is_read_only());
        let Some(page) = &mut self.settings_page else { return };
        let locale = self.locale;
        let view = if page.json { "settings-view-form" } else { "settings-view-json" };
        let [save, toggle_view, about] =
            ["cmd-save", view, "native-about"].map(|key| locale.text(key));
        let button = |label| {
            egui::Button::new(label)
                .wrap_mode(egui::TextWrapMode::Extend)
                .corner_radius(6.0)
        };
        let window_bottom = ui.clip_rect().bottom();
        let frame = egui::Frame::new()
            .fill(self.pal.side_bar_bg)
            .inner_margin(egui::Margin::symmetric(10, 7));
        let panel = egui::Panel::top("axtext.settings.actions").frame(frame).show(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);
            ui.spacing_mut().button_padding = egui::vec2(10.0, 6.0);
            ui.spacing_mut().interact_size.y = 30.0;
            let mut action = None;
            ui.horizontal_wrapped(|ui| {
                if !page.json {
                    let mut measure = ui.new_child(
                        egui::UiBuilder::new()
                            .id_salt("settings-action-width")
                            .layout(egui::Layout::left_to_right(egui::Align::Min))
                            .sizing_pass()
                            .invisible(),
                    );
                    for label in [&save, &toggle_view, &about] {
                        measure.add(button(label.as_ref()));
                    }
                    let width = ui.available_width();
                    let actions_width = measure.min_size().x;
                    let search_width = width - actions_width - ui.spacing().item_spacing.x;
                    let wrap_actions = search_width < 180.0;
                    let search_width = if wrap_actions { width } else { search_width };
                    page.form.search(ui, locale, self.pal, search_width);
                    if wrap_actions {
                        ui.end_row();
                        ui.add_space((width - actions_width).max(0.0));
                    }
                }
                if ui.add(button(about.as_ref()).frame_when_inactive(false)).clicked() {
                    action = Some(Action::About);
                }
                if ui.add(button(toggle_view.as_ref()).frame_when_inactive(false)).clicked() {
                    action = Some(Action::ToggleView);
                }
                if page.json {
                    ui.checkbox(&mut page.show_minimap, locale.text("settings-minimap"));
                }
                if crate::view::dialog::primary(ui, self.pal, save.as_ref(), editable) {
                    action = Some(Action::Save);
                }
            });
            if let Some(message) = &page.feedback {
                ui.label(RichText::new(message).color(self.pal.invalid));
            }
            let clip_bottom = ui.clip_rect().bottom();
            if clip_bottom < window_bottom && ui.min_rect().bottom() > clip_bottom {
                ui.ctx().request_discard("Settings toolbar grew beyond the previous panel height");
            }
            action
        });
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
        if let Pending::SaveError(message) = pending {
            let modal = crate::view::dialog::show(
                ctx, pal, Id::unique("axtext.settings.save_result"), locale.text("settings-save-failed"),
                |ui| {
                    ui.label(RichText::new(message).color(pal.invalid));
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
        let modal = crate::view::dialog::show(
            ctx,
            pal,
            Id::unique("axtext.settings.confirm"),
            locale.text("settings-save-changes"),
            |ui| {
                if let Some(message) = &page.feedback {
                    ui.label(RichText::new(message).color(pal.invalid));
                }
                crate::view::dialog::actions(ui, |ui| {
                    if crate::view::dialog::primary(ui, pal, locale.text("cmd-save"), true) {
                        return Some(Action::SaveAndClose);
                    }
                    if ui.button(locale.text("discard")).clicked() {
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
        let result: io::Result<()> = match action {
            Action::About => return self.run(Cmd::About, ctx),
            Action::Back => {
                self.prepare_settings_close(Close::Page, ctx);
                Ok(())
            }
            Action::ToggleView => {
                let page = self.settings_page.as_mut().expect("settings page");
                page.capture = None;
                page.json = !page.json;
                let pane = if page.json { page.split.active } else { 1 };
                self.cur = self.tabs.iter().position(|tab| tab.id == page.tabs[pane]).unwrap();
                self.apply_pane_geometry(Default::default());
                self.focus_editor(ctx);
                Ok(())
            }
            Action::Save => {
                self.save_settings(ctx);
                Ok(())
            }
            Action::SaveAndClose => self.write_preferences(index, ctx).map(|()| {
                self.complete_settings_close(ctx);
            }),
            Action::Discard => {
                self.complete_settings_close(ctx);
                Ok(())
            }
            Action::Cancel => {
                let page = self.settings_page.as_mut().expect("settings page");
                if matches!(page.pending.take(), Some(Pending::Close(Close::Quit))) {
                    self.window_request = Some(super::workspace::WindowRequest::CancelQuit);
                    ctx.request_repaint_of(egui::ViewportId::ROOT);
                }
                self.focus_editor(ctx);
                Ok(())
            }
            Action::AcknowledgeSave => {
                self.settings_page.as_mut().expect("settings page").pending = None;
                self.focus_editor(ctx);
                Ok(())
            }
        };
        if let (Some(page), Err(error)) = (&mut self.settings_page, result) {
            page.feedback = Some(error_message(locale, error));
        }
        ctx.request_repaint();
    }

    fn complete_settings_close(&mut self, ctx: &Context) {
        let pending = self
            .settings_page
            .as_mut()
            .and_then(|page| page.pending.take());
        self.leave_settings(ctx);
        match pending {
            Some(Pending::Close(Close::Window)) => self.request_close_window(ctx),
            Some(Pending::Close(Close::AllTabs)) => self.close_all_tabs(ctx),
            _ => {}
        }
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }

}

fn defaults_buffer(locale: Locale, settings: &Settings) -> Buffer {
    named_buffer(
        &prefs::localized_defaults(locale),
        PathBuf::from(DEFAULT_NAME),
        settings,
    )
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Pt;
    use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect};
    use std::fs;

    #[test]
    fn settings_search_fills_the_toolbar_and_wraps_actions_in_narrow_windows() {
        let dir = tempfile::tempdir().unwrap();
        for locale in [Locale::English, Locale::SimplifiedChinese] {
            let ctx = Context::default();
            let mut app = App::new(Settings::default(), &[], None, None);
            app.locale = locale;
            app.preferences_path = Some(dir.path().join("Preferences.json"));
            app.run(Cmd::OpenSettings, &ctx);

            for (width, wrapped) in [(1000.0, false), (320.0, true), (1000.0, false)] {
                let output = ctx.run_ui(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 700.0))),
                        ..Default::default()
                    },
                    |ui| app.draw_settings_toolbar(ui),
                );
                let control_rect = |key| {
                    let label = locale.text(key);
                    let pos = output
                        .shapes
                        .iter()
                        .find_map(|shape| match &shape.shape {
                            egui::Shape::Text(text) if text.galley.text() == label => {
                                Some(text.visual_bounding_rect().center())
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("missing {label} at {width} points ({locale:?})"));
                    output
                        .shapes
                        .iter()
                        .filter_map(|shape| match &shape.shape {
                            egui::Shape::Rect(rect) if rect.rect.contains(pos) => Some(rect.rect),
                            _ => None,
                        })
                        .min_by(|a, b| a.area().total_cmp(&b.area()))
                        .unwrap()
                };
                let search = control_rect("settings-search");
                let save = control_rect("cmd-save");
                let about = control_rect("native-about");
                if wrapped {
                    assert!(search.bottom() < about.top(), "{locale:?}");
                    assert!(search.right() >= width - 12.0, "{locale:?}");
                } else {
                    assert!(search.right() < about.left(), "{locale:?}");
                    assert!((search.center().y - save.center().y).abs() < 2.0, "{locale:?}");
                }
                assert!((width - 12.0..=width).contains(&save.right()), "{locale:?}");
                output.drop_without_applying_deltas();
            }
        }
    }

    #[test]
    fn form_search_and_switch_edit_the_same_draft_as_json() {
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
        output.drop_without_applying_deltas();
        app.apply_language(crate::i18n::Language::SimplifiedChinese);
        let output = pass(&mut app, vec![]);
        assert!(find(&output, "行号").is_some());
        assert!(find(&output, "Line numbers").is_none());
        let switch = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Circle(thumb) if thumb.radius == 6.0 => Some(thumb.center),
            _ => None,
        }).expect("line numbers switch");
        output.drop_without_applying_deltas();
        click(&mut app, switch);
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
    fn settings_shortcut_records_without_text_focus() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Preferences.json");
        let ctx = Context::default();
        let mut app = App::new(Settings::default(), &[], None, None);
        app.locale = Locale::English;
        app.preferences_path = Some(path.clone());
        app.run(Cmd::OpenSettings, &ctx);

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
        let click_label = |app: &mut App, label: &str| {
            let output = pass(app, vec![]);
            let position = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == label => {
                    Some(text.visual_bounding_rect().center())
                }
                _ => None,
            }).unwrap_or_else(|| panic!("missing settings control {label}"));
            output.drop_without_applying_deltas();
            for pressed in [true, false] {
                pass(app, vec![
                    Event::PointerMoved(position),
                    Event::PointerButton {
                        pos: position, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
                    },
                ]).drop_without_applying_deltas();
            }
        };
        click_label(&mut app, "Shortcuts");
        click_label(&mut app, "Change shortcut");
        assert!(app.settings_form_open());
        assert!(app.shortcut_capture_open());
        assert!(ctx.memory(|memory| memory.focused().is_none()));

        let key = |key| Event::Key {
            key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE,
        };
        pass(&mut app, vec![key(egui::Key::F7)]).drop_without_applying_deltas();
        assert!(app.shortcut_capture_open());
        assert!(!app.settings_dirty());
        pass(&mut app, vec![key(egui::Key::F8)]).drop_without_applying_deltas();
        assert!(!app.shortcut_capture_open());
        assert!(app.settings_dirty());
        assert!(app.intents.is_empty());

        app.settings_action(Action::ToggleView, &ctx);
        let index = app.user_settings_index().unwrap();
        let draft = crate::prefs::parse_overrides(&form::source(&app.tabs[index].buf)).unwrap();
        assert_eq!(draft["key_bindings"], serde_json::json!({"F8": "cmd-select-line"}));
        app.run(Cmd::Save, &ctx);
        let saved = crate::prefs::parse_overrides(&fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(saved, draft);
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
    fn settings_json_focuses_panes_and_minimap_preview_leaves_preferences_intact() {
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
        app.run(Cmd::FocusOtherPane, &ctx);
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
        let pos = minimap;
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

        assert_eq!(app.tabs[app.cur].id, defaults);
        assert!(app
            .visible_split()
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
        app.settings_action(Action::ToggleView, &ctx);
        let settings = app.visible_split().unwrap();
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
        assert!(app.settings_page.is_none());
        let restored = app.split.as_ref().unwrap();
        assert_eq!(restored.direction, Direction::Down);
        assert_eq!(restored.tabs, original);
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            r#" {"show_rulers": true}"#
        );
    }

    #[test]
    fn switching_language_refreshes_default_comments_and_keeps_the_user_draft() {
        use crate::i18n::Language;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Preferences.json");
        let original = "{\n  // My ruler preference\n  \"show_rulers\": true\n}\n";
        fs::write(&path, original).unwrap();
        let ctx = Context::default();
        let settings = Settings {
            interface_language: Language::English,
            ..Settings::default()
        };
        let mut app = App::new(settings, &[], None, None);
        app.preferences_path = Some(path.clone());
        app.run(Cmd::OpenSettings, &ctx);
        app.settings_action(Action::ToggleView, &ctx);
        let ids = app.settings_tab_ids().unwrap();
        let index = app.user_settings_index().unwrap();
        app.tabs[index].buf.insert(" ", 0.0);
        let draft = form::source(&app.tabs[index].buf);
        assert!(app.settings_dirty());
        let default_text = |app: &App| {
            let tab = app.tabs.iter().find(|tab| tab.id == ids[0]).unwrap();
            assert!(tab.is_read_only());
            form::source(&tab.buf)
        };
        assert!(default_text(&app).contains("Add only the keys you want to change"));
        app.apply_language(Language::SimplifiedChinese);
        assert_eq!(app.settings_tab_ids(), Some(ids));
        assert!(default_text(&app).contains("仅将要修改的键加入"));
        assert!(app.settings_dirty());
        assert_eq!(form::source(&app.tabs[index].buf), draft);
        assert_eq!(fs::read_to_string(path).unwrap(), original);
    }

    #[test]
    fn preferences_save_validates_drafts_and_preserves_external_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Preferences.json");
        fs::write(&path, "{}").unwrap();
        let mut tab = Tab::new(open_preferences(path.clone(), &Settings::default()).unwrap());
        tab.buf.insert("invalid", 0.0);
        assert!(save(&mut tab).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{}");
        tab.buf.undo(1.0);
        let text = "{\n  // Keep the ruler comment\n  \"show_rulers\": false,\n}\n";
        tab.buf.replace_ranges([(Pt::default()..Pt::new(0, 2), text)], 2.0);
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
        let [_, user] = app.settings_tab_ids().unwrap();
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
        close_tab(&mut app, user);
        assert!(matches!(app.settings_page.as_ref().unwrap().pending, Some(Pending::Close(Close::Page))));
        app.settings_action(Action::Discard, &ctx);
        assert!(app.settings_page.is_none());
        assert_eq!(app.tabs[app.cur].id, original_tab);
        assert_eq!(fs::read_to_string(path).unwrap(), "{}");
    }

    #[test]
    fn settings_shares_the_tab_bar_and_keeps_the_draft_when_switching() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Preferences.json");
        fs::write(&path, "{}").unwrap();
        let ctx = Context::default();
        let mut app = App::new(Settings::default(), &[], None, None);
        app.preferences_path = Some(path.clone());
        app.run(Cmd::SplitDown, &ctx);
        let [first, second] = app.split.as_ref().unwrap().tabs;
        app.run(Cmd::OpenSettings, &ctx);
        let [defaults, settings] = app.settings_tab_ids().unwrap();
        let frame = |app: &mut App, events| {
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
        let tab_rect = |id| {
            ctx.read_response(Id::unique("axtext.tabs").with(("tab", id)))
                .map(|response| response.interact_rect)
        };

        frame(&mut app, vec![]);
        assert!(tab_rect(first).unwrap().right() <= tab_rect(second).unwrap().left());
        assert!(tab_rect(second).unwrap().right() <= tab_rect(settings).unwrap().left());
        assert!(tab_rect(defaults).is_none());

        app.tabs[app.cur].buf.insert(" ", 0.0);
        let pos = tab_rect(first).unwrap().center();
        for pressed in [true, false] {
            frame(&mut app, vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
                },
            ]);
        }
        assert_eq!(app.active_tab_id(), Some(first));
        assert_eq!(app.visible_split().unwrap().tabs, [first, second]);
        assert!(app.settings_dirty());

        app.run(Cmd::OpenSettings, &ctx);
        assert_eq!(app.active_tab_id(), Some(settings));
        assert_eq!(app.visible_tabs().count(), 3);
        frame(&mut app, vec![Event::Key {
            key: egui::Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers { ctrl: true, ..Modifiers::NONE },
        }]);
        assert_eq!(app.active_tab_id(), Some(first));

        app.run(Cmd::OpenSettings, &ctx);
        app.run(Cmd::New, &ctx);
        let new = app.active_tab_id().unwrap();
        assert_ne!(new, settings);
        assert!(!app.settings_prompt_open());
        app.run(Cmd::PrevFile, &ctx);
        assert_eq!(app.active_tab_id(), Some(settings));
        app.run(Cmd::MoveFileLeft, &ctx);
        assert_eq!(
            app.visible_tabs().map(|(_, tab)| tab.id).collect::<Vec<_>>(),
            [first, settings, second, new]
        );

        app.run(Cmd::SelectTab(0), &ctx);
        let index = app.user_settings_index().unwrap();
        app.close_tab(index, &ctx);
        assert!(app.settings_prompt_open());
        assert_eq!(app.active_tab_id(), Some(first));
        app.settings_action(Action::Discard, &ctx);
        assert_eq!(app.active_tab_id(), Some(first));
        assert_eq!(app.visible_split().unwrap().direction, Direction::Down);
        assert_eq!(fs::read_to_string(path).unwrap(), "{}");
    }

    #[test]
    fn settings_save_only_reports_errors_in_a_modal() {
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
            assert!(app.settings_active());
        };

        check_modal(&mut app, "Could not save settings");
        assert!(app.settings_dirty());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{}");
        app.tabs[index].buf.undo(1.0);
        app.tabs[index].buf.insert(" ", 2.0);
        app.run(Cmd::Save, &ctx);
        assert!(!app.settings_prompt_open());
        assert!(!app.settings_dirty());
        assert_eq!(fs::read_to_string(path).unwrap(), " {}");
    }
}
