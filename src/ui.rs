//! Per-window editor state and eframe callbacks.
//!
//! eframe 0.37 splits an application into `logic` (read input, change state)
//! and `ui` (lay out the panels, paint). The text area paints itself through
//! `paint.rs` so syntax colours, soft-wrapped continuation rows, the gutter and
//! the overview strip share one geometry; the chrome around it — tab bar, side
//! bar, bottom panel, status bar, overlays — follows the sizes measured in
//! `MECHANICS.md`. Window input and keyboard shortcuts live in `ui/input.rs`
//! and `ui/keys.rs`, with command dispatch in `commands.rs`.

use crate::buffer::{Buffer, Pt};
use crate::cmd::{Cmd, Intent, Overlay, PanelKind};
use crate::file_io::Encoding;
use crate::prefs::Settings;
use crate::theme::{self, Palette};
use crate::{paint, view};
use egui::{FontId, Pos2, Rect};
use std::path::PathBuf;
use std::sync::Arc;

#[cfg(test)]
mod component_tests;
pub(crate) mod console;
mod directories;
mod external_commands;
pub(crate) mod file_actions;
mod files;
mod fonts;
mod input;
#[cfg(test)]
mod invisibles_tests;
mod keys;
#[cfg(target_os = "macos")]
mod macos_window;
#[cfg(all(test, target_os = "macos"))]
mod memory_tests;
#[cfg(test)]
mod performance_tests;
pub(crate) mod project_search;
mod screenshot;
mod selection;
mod settings_page;
pub(crate) mod source_control;
pub(crate) mod split;
#[cfg(test)]
mod stability_tests;
mod tab;
pub(crate) mod table_preview;
pub mod workspace;

pub(crate) use files::{file_name, FileDialog};
pub(crate) use directories::FileScan;
pub(crate) use files::comparison::TAB_ID as FILE_COMPARISON_TAB;
use fonts::install_fonts;
pub(crate) use input::{console_id, console_output_id, outline_id};
pub use input::{edit_id, find_id, overlay_id, palette_id, prompt_id, replace_id};
pub use screenshot::{image_spread, write_png, Shot};
pub use tab::Tab;

// ---------------------------------------------------------------- chrome size

pub const STATUS_H: f32 = 27.0; // estimated
pub const PANEL_H: f32 = 120.0; // estimated
pub const MINIMAP_W: f32 = 90.0; // estimated
pub const OVERLAY_W: f32 = 600.0; // estimated
pub const BLINK_PERIOD: f64 = 1.06; // measured
pub const OVERLAY_ROWS: usize = 12; // estimated
pub const GUTTER_PAD: f32 = 12.0; // estimated
pub const TEXT_PAD: f32 = 6.0; // estimated

/// What the panel's one-line prompt means right now, if any.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Prompt {
    None,
    GotoLine,
    OpenEncoded(Encoding),
}

/// One row of the side bar's folder listing.
#[derive(Clone)]
pub struct SideRow {
    pub label: String,
    pub path: PathBuf,
    pub root: usize,
    pub depth: usize,
    pub dir: bool,
    pub open: bool,
}

/// Where the interactive regions of the window ended up this frame. The text
/// area, the minimap and the caret all draw into `text` / `minimap`.
#[derive(Clone, Copy)]
pub struct Reg {
    pub text: Rect,
    pub minimap: Rect,
    pub console: Rect,
    pub tabs: Rect,
    pub side: Rect,
    pub panel: Rect,
    pub status: Rect,
    pub palette: Rect,
}

impl Default for Reg {
    fn default() -> Self {
        Self {
            text: Rect::NOTHING,
            minimap: Rect::NOTHING,
            console: Rect::NOTHING,
            tabs: Rect::NOTHING,
            side: Rect::NOTHING,
            panel: Rect::NOTHING,
            status: Rect::NOTHING,
            palette: Rect::NOTHING,
        }
    }
}

pub struct App {
    pub locale: crate::i18n::Locale,
    pub grammars: Arc<crate::grammars::Catalog>,
    /// False until the first frame has run (fonts need it).
    started: bool,
    pub settings: Settings,
    pub(crate) preferences_path: Option<PathBuf>,
    preferences_saved: bool,
    settings_page: Option<settings_page::SettingsPage>,
    pub(crate) split: Option<split::Split>,
    pub pal: Palette,
    pub tabs: Vec<Tab>,
    /// Active tab index; zero when the window has no documents.
    pub cur: usize,
    pub folders: Vec<PathBuf>,
    pub recent: Vec<PathBuf>,
    pub side_open: bool,
    pub side_width: f32,
    pub side_rows: Vec<SideRow>,
    pub(crate) file_actions: file_actions::State,
    pub(crate) source_control: source_control::State,
    pub(crate) file_comparison: Option<files::comparison::Comparison>,
    sidebar_stamps: Vec<(PathBuf, Option<std::time::SystemTime>)>,
    pub side_open_dirs: std::collections::HashMap<PathBuf, std::collections::HashSet<PathBuf>>,
    pub panel_open: bool,
    pub panel: PanelKind,
    pub prompt: Prompt,
    pub prompt_text: String,
    files: files::Files,
    pub exit_approved: bool,
    close_on_frame: Option<usize>,
    startup_restore: std::collections::VecDeque<u64>,
    window_request: Option<workspace::WindowRequest>,
    close_decision: Option<workspace::CloseDecision>,
    closed_tabs: Vec<Tab>,
    workspace_managed: bool,
    suspended: bool,
    geometry: workspace::Geometry,
    pub overlay: Option<Overlay>,
    pub find_text: String,
    pub replace_text: String,
    pub find_case: bool,
    pub find_word: bool,
    pub find_regex: bool,
    pub preserve_case: bool,
    pub search: crate::search::Search,
    pub(crate) project_search: project_search::Panel,
    find_actions: Vec<Cmd>,
    pub output_lines: Vec<String>,
    pub(crate) console: console::Console,
    external_command: Option<external_commands::Job>,
    pub chord: Option<egui::Key>,
    pub drag_base: Option<Pt>,
    pub dragging: bool,
    column_drag: Option<selection::ColumnDrag>,
    drag_press: Pos2,
    pub glyph_w: f32,
    pub row_h: f32,
    metrics_dirty: bool,
    pub font_id: FontId,
    pub ui_font: FontId,
    pub status: String,
    pub(crate) about: Option<view::about::State>,
    pub status_until: f64,
    pub shot: Option<Arc<Shot>>,
    pub shot_sent: bool,
    pub frames: usize,
    pub time: f64,
    pub caret_on: bool,
    pub layout_dirty: bool,
    pub reg: Reg,
    pub doc_height: f32,
    pub wrap_width: f32,
    pub intents: Vec<Intent>,
    click_time: f64,
    click_count: u8,
    click_line: usize,
    shot_at: Option<usize>,
    pub edit_focus: bool,
    /// Text the OS input method is still composing (underlined at the caret).
    pub preedit: String,
    pub(crate) preedit_cursor: Option<usize>,
    ime_tab: Option<u64>,
    interrupt_ime: bool,
    composition_cancelled: bool,
    pub accessibility: crate::accessibility::DocumentText,
    #[cfg(target_os = "macos")]
    native_menu: bool,
    #[cfg(target_os = "macos")]
    native_commands: Vec<Cmd>,
    #[cfg(target_os = "macos")]
    pub(crate) native_field_focused: bool,
    #[cfg(target_os = "macos")]
    pub traffic_lights_width: f32,
}

impl App {
    pub fn new(
        settings: Settings,
        files: &[PathBuf],
        folder: Option<PathBuf>,
        shot: Option<Arc<Shot>>,
    ) -> Self {
        let pal = Palette::configured(&settings);
        let mut file_operations = files::Files::default();
        let (mut tabs, startup_restore) = files::startup_tabs(&settings, files, &mut file_operations);
        if tabs.is_empty() {
            let buffer = if shot.is_some() {
                Buffer::from_text(screenshot::SAMPLE, &settings)
            } else {
                Buffer::untitled(&settings)
            };
            tabs.push(Tab::new(buffer));
        }
        let recent: Vec<PathBuf> = tabs.iter().filter_map(|t| t.buf.path.clone()).collect();
        let side_open = folder.is_some() || settings.side_bar_visible;
        let folders: Vec<_> = folder.into_iter().filter_map(|path| std::path::absolute(path).ok()).collect();
        let side_open_dirs = folders.iter().map(|path| {
            (path.clone(), [path.clone()].into())
        }).collect();
        let panel_open = settings.panel_visible;
        let font_id = FontId::new(settings.font_size, egui::FontFamily::Monospace);
        let locale = settings.interface_language.resolve();
        let mut app = App {
            locale,
            grammars: Arc::default(),
            settings,
            preferences_path: None,
            preferences_saved: false,
            settings_page: None,
            split: None,
            pal,
            tabs,
            cur: 0,
            folders,
            recent,
            side_open,
            side_width: theme::SIDEBAR_DEFAULT_WIDTH,
            side_open_dirs,
            side_rows: Vec::new(),
            file_actions: file_actions::State::default(),
            source_control: source_control::State::default(),
            file_comparison: None,
            sidebar_stamps: Vec::new(),
            panel_open,
            panel: PanelKind::Find,
            prompt: Prompt::None,
            prompt_text: String::new(),
            files: file_operations,
            exit_approved: false,
            close_on_frame: None,
            startup_restore,
            window_request: None,
            close_decision: None,
            closed_tabs: Vec::new(),
            workspace_managed: false,
            suspended: false,
            geometry: Default::default(),
            overlay: None,
            find_text: String::new(),
            replace_text: String::new(),
            find_case: false,
            find_word: false,
            find_regex: false,
            preserve_case: false,
            search: crate::search::Search::default(),
            project_search: project_search::Panel::default(),
            find_actions: Vec::new(),
            output_lines: Vec::new(),
            console: console::Console::default(),
            external_command: None,
            chord: None,
            drag_base: None,
            dragging: false,
            column_drag: None,
            drag_press: Pos2::ZERO,
            glyph_w: 7.2,
            row_h: 18.0,
            font_id,
            metrics_dirty: false,
            ui_font: FontId::new(theme::UI_FONT, egui::FontFamily::Proportional),
            status: String::new(),
            about: None,
            status_until: 0.0,
            shot,
            shot_sent: false,
            frames: 0,
            time: 0.0,
            caret_on: true,
            layout_dirty: true,
            reg: Reg::default(),
            doc_height: 0.0,
            wrap_width: 0.0,
            intents: Vec::new(),
            click_time: 0.0,
            click_count: 0,
            click_line: 0,
            shot_at: None,
            edit_focus: true,
            preedit: String::new(),
            preedit_cursor: None,
            ime_tab: None,
            interrupt_ime: false,
            composition_cancelled: false,
            accessibility: Default::default(),
            #[cfg(target_os = "macos")]
            native_menu: false,
            #[cfg(target_os = "macos")]
            native_commands: Vec::new(),
            #[cfg(target_os = "macos")]
            native_field_focused: false,
            #[cfg(target_os = "macos")]
            traffic_lights_width: 0.0,
            started: false,
        };
        app.refresh_side();
        app
    }

    /// Runs once the graphics context exists. Font measuring has to wait for
    /// the first frame: egui cannot lay text out before a pass has run.
    pub fn start(mut self, cc: &eframe::CreationContext<'_>) -> Self {
        // The editor owns the font shortcuts, including Command/Ctrl + 0.
        cc.egui_ctx.options_mut(|options| options.zoom_with_keyboard = false);
        install_fonts(&cc.egui_ctx, &self.settings.font_face);
        self.pal.apply(&cc.egui_ctx);
        #[cfg(target_os = "macos")]
        {
            use raw_window_handle::HasWindowHandle as _;

            if let Err(error) = macos_window::configure(cc) {
                eprintln!("could not configure tab dragging: {error}");
            }
            self.traffic_lights_width = cc
                .window_handle()
                .ok()
                .and_then(|handle| {
                    eframe::WindowChromeMetrics::from_window_handle(&handle.as_raw())
                })
                .map_or(72.0, |metrics| metrics.traffic_lights_size.x);
        }
        self.started = false;
        self
    }

    pub fn uses_in_window_menu(&self) -> bool {
        #[cfg(target_os = "macos")]
        return !self.native_menu;

        #[cfg(not(target_os = "macos"))]
        true
    }

    pub fn measure(&mut self, ctx: &egui::Context) {
        self.metrics_dirty = false;
        self.font_id = FontId::new(self.settings.font_size, egui::FontFamily::Monospace);
        self.glyph_w = paint::glyph_width(ctx, &self.font_id);
        let extra = self.settings.line_spacing.max(0.0)
            + self.settings.line_padding_top.max(0.0)
            + self.settings.line_padding_bottom.max(0.0);
        let h = paint::text_row_height(ctx, &self.font_id) + extra;
        self.row_h = if h > 1.0 { h } else { self.settings.font_size * 1.4 };
        self.layout_dirty = true;
        // Honest report: does the monospace family actually cover Han glyphs?
        let ok = ctx.fonts_mut(|f| f.has_glyph(&self.font_id, '中'));
        eprintln!("ime: cjk glyphs {}", if ok { "covered" } else { "MISSING" });
    }

    // ------------------------------------------------------------- accessors

    pub fn buf(&self) -> Option<&Buffer> {
        self.tabs.get(self.cur).map(|t| &t.buf)
    }

    pub fn view_h(&self) -> f32 {
        if self.reg.text.height() < 1.0 {
            self.row_h * 30.0
        } else {
            self.reg.text.height()
        }
    }

    pub fn set_status(&mut self, text: &str) {
        self.status = text.to_string();
        self.status_until = self.time + 5.0;
    }

    pub fn set_message(&mut self, id: &'static str) {
        self.set_status(&self.locale.text(id));
    }

    pub(crate) fn move_to_new_window(&mut self, id: u64, ctx: &egui::Context) {
        self.window_request = Some(workspace::WindowRequest::Move(id));
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }

    pub fn apply_language(&mut self, language: crate::i18n::Language) {
        self.settings.interface_language = language;
        let previous = self.locale;
        self.locale = language.resolve();
        if self.locale != previous {
            self.refresh_settings_defaults();
        }
        self.status.clear();
        self.status_until = 0.0;
        self.refresh_side();
    }

    pub(crate) fn preferences_did_save(&mut self, ctx: &egui::Context) {
        self.preferences_saved = true;
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }

    pub(crate) fn open_about(&mut self, ctx: &egui::Context) {
        if self.file_modal_visible() || self.settings_prompt_open() {
            return;
        }
        self.cancel_composition();
        ctx.memory_mut(|memory| {
            if let Some(id) = memory.focused() {
                memory.surrender_focus(id);
            }
        });
        self.about = Some(Default::default());
    }

    pub fn log_line(&mut self, text: &str) {
        self.output_lines.push(text.to_string());
        if self.output_lines.len() > 400 {
            self.output_lines.remove(0);
        }
    }

    pub fn approve_exit(&mut self, ctx: &egui::Context) {
        if !self.exit_approved {
            self.exit_approved = true;
            self.close_on_frame = Some(self.frames + 2);
            self.preedit.clear();
            ctx.request_repaint();
        }
    }
}

impl App {
    fn tick(&mut self, ctx: &egui::Context) {
        self.poll_plugin_reload(ctx);
        self.source_control.poll();
        if self.settings.git_enabled {
            self.observe_source_control(ctx);
        }
        if std::mem::take(&mut self.file_actions.restore_focus) {
            self.focus_editor(ctx);
        }
        if !self.suspended {
            self.process_input(ctx);
        }
        #[cfg(target_os = "macos")]
        for command in std::mem::take(&mut self.native_commands) {
            if self.menu_commands_active() {
                self.run(command, ctx);
            }
        }
        if let Some(close_on) = self.close_on_frame {
            if self.frames >= close_on {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                if ctx.input(|input| input.viewport().close_requested()) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                }
                ctx.request_repaint();
            }
            self.frames += 1;
            return;
        }
        self.start_restored_loads(ctx);
        self.finish_loads(ctx);
        self.project_search.search.poll();
        self.finish_project_jump(ctx);
        self.finish_save(ctx);
        self.poll_file_comparison();
        self.poll_table_previews(ctx);
        self.poll_external_command(ctx);
        self.poll_plugin(ctx);
        self.poll_file_scan();
        if self.shot.is_none() {
            if ctx.input(|i| i.viewport().close_requested()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.request_close_window(ctx);
            } else {
                self.open_dropped_files(ctx);
            }
        }
        self.frames += 1;
        self.maybe_screenshot(ctx);
        if self.shot.is_none() {
            self.poll_disk_changes(ctx);
        }
    }

    fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if !self.started {
            // We are inside a real pass: only now do fonts exist, so only now
            // can we measure glyph widths and hand focus to the text area.
            self.started = true;
            self.measure(&ctx);
            self.focus(&ctx, edit_id());
        } else if self.metrics_dirty {
            self.measure(&ctx);
        }
        // Background windows still poll disk changes and expire status messages.
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
        if self.suspended {
            ui.disable();
        }
        view::paint(self, ui);
        self.poll_native_save_dialog(&ctx);
        #[cfg(target_os = "macos")]
        {
            if self.traffic_lights_width > 0.0 {
                macos_window::layout_titlebars(
                    egui::Rangef::new(self.reg.tabs.top(), self.reg.tabs.bottom()) * ctx.zoom_factor(),
                );
            }
            self.native_field_focused = self.focused_field(&ctx).is_some();
        }
        if let Some(shot) = &self.shot {
            if self.frames == 1 {
                eprintln!(
                    "first UI frame: {:.3} s",
                    shot.launched.elapsed().as_secs_f64()
                );
            }
        }

        // Claim the input method for this pass: an integration only lets the
        // OS compose text for whatever set `output.ime`, and our text area
        // paints itself instead of using egui's `TextEdit`. Without this
        // claim ⌘-space Pinyin never reaches us: macOS keeps the letters in
        // its own buffer and we only ever see the raw keystrokes.
        if self.shot.is_none()
            && !self.exit_approved
            && !self.suspended
            && self.editor_has_input(&ctx)
            && !self.file_modal_visible()
            && !self.settings_prompt_open()
            && !self.tabs[self.cur].is_read_only()
        {
            if let Some(caret) = view::caret_rect(self) {
                let area = self.reg.text;
                ctx.output_mut(|o| {
                    o.ime = Some(egui::output::IMEOutput {
                        purpose: egui::IMEPurpose::Normal,
                        rect: area,
                        cursor_rect: caret,
                        should_interrupt_composition: std::mem::take(&mut self.interrupt_ime),
                    })
                });
            }
        }
    }
}

#[cfg(target_os = "macos")]
impl App {
    pub(crate) fn menu_commands_active(&self) -> bool {
        self.shot.is_none() && !self.exit_approved && !self.suspended
            && !self.file_modal_visible() && !self.settings_prompt_open() && !self.shortcut_capture_open()
    }
}
