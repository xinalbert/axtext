//! Reloads the user preferences file once per workspace and applies changes to its editors.

use super::{child_viewport, App, Workspace};
use crate::file_io::FileStamp;
use crate::prefs::Settings;
use egui::{Context, ViewportId};
use serde_json::{Map, Value};
use std::time::{Duration, Instant};

const POLL_INTERVAL: Duration = Duration::from_millis(500);

pub(super) struct Reload {
    saved: Settings,
    observed: Option<FileStamp>,
    next_check: Instant,
}

impl Reload {
    pub(super) fn new(root: &App) -> Self {
        Self {
            saved: root.settings.clone(),
            observed: root
                .preferences_path
                .as_deref()
                .and_then(|path| FileStamp::at(path).ok().flatten()),
            next_check: Instant::now(),
        }
    }
}

impl Workspace {
    pub(super) fn refresh_preferences(&mut self, ctx: &Context, now: Instant) {
        let Some(path) = self.root.preferences_path.clone() else {
            return;
        };
        let mut saved = std::mem::take(&mut self.root.preferences_saved);
        for child in &self.children {
            saved |= std::mem::take(&mut child.editor.lock().unwrap().preferences_saved);
        }
        if !saved && now < self.preferences.next_check {
            return;
        }
        self.preferences.next_check = now + POLL_INTERVAL;
        let Ok(observed) = FileStamp::at(&path) else {
            return;
        };
        if !saved && observed == self.preferences.observed {
            return;
        }
        let start = std::env::current_dir().unwrap_or_else(|_| ".".into());
        let loaded = Settings::reload_user_preferences(&start, &path);
        if !FileStamp::at(&path).is_ok_and(|stamp| stamp == observed) {
            return;
        }
        self.preferences.observed = observed;
        let settings = match loaded {
            Ok(settings) => settings,
            Err(error) => {
                eprintln!(
                    "could not reload preferences from {}: {error}",
                    path.display()
                );
                self.with_editor(self.focused, |editor| {
                    editor.set_message("preferences-not-reloaded")
                });
                return;
            }
        };
        let changes = settings.changes_since(&self.preferences.saved);
        self.preferences.saved = settings;
        if changes.contains_key("font_face") {
            crate::ui::fonts::set_primary_font(ctx, &self.preferences.saved.font_face);
        }
        self.root.apply_preference_changes(&changes, ctx);
        self.root
            .refresh_settings_draft(&path, self.preferences.observed.as_ref());
        ctx.request_repaint_of(ViewportId::ROOT);
        for child in &self.children {
            let mut editor = child.editor.lock().unwrap();
            editor.apply_preference_changes(&changes, ctx);
            editor.refresh_settings_draft(&path, self.preferences.observed.as_ref());
            ctx.request_repaint_of(child_viewport(child.id));
        }
    }
}

impl App {
    fn apply_preference_changes(&mut self, changes: &Map<String, Value>, ctx: &Context) {
        if changes.is_empty() {
            return;
        }
        let settings = self.settings.with_changes(changes);
        let indentation_changed = settings.indentation() != self.settings.indentation();
        self.settings = settings;

        let language_changed = changes.contains_key("interface_language");
        if language_changed {
            self.apply_language(self.settings.interface_language);
        }
        if changes.contains_key("theme") || changes.contains_key("ui_colors") {
            self.pal = crate::theme::Palette::configured(&self.settings);
            self.pal.apply(ctx);
        }
        if changes.contains_key("side_bar_visible") {
            self.side_open = self.settings.side_bar_visible;
            if !language_changed {
                self.refresh_side();
            }
        }
        if changes.contains_key("panel_visible") {
            self.refresh_settings_panel_preference();
        }
        if changes.contains_key("key_bindings") || changes.contains_key("external_commands") {
            self.chord = None;
        }
        if changes.contains_key("git_enabled") && !self.settings.git_enabled {
            self.source_control.open = false;
            self.close_git_diff(ctx);
        }
        self.metrics_dirty |= [
            "font_face",
            "font_size",
            "line_spacing",
            "line_padding_top",
            "line_padding_bottom",
        ]
        .iter()
        .any(|key| changes.contains_key(*key));
        for tab in self.tabs.iter_mut().chain(&mut self.closed_tabs) {
            tab.buf
                .refresh_preferences(&self.settings, indentation_changed, tab.page.is_none());
            tab.doc = crate::paint::new_doc();
        }
        self.layout_dirty = true;
    }
}
