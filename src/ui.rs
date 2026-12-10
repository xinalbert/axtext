//! The window: state, input and the eframe callbacks.
//!
//! eframe 0.37 splits an application into `logic` (read input, change state)
//! and `ui` (lay out the panels, paint). The text area paints itself through
//! `paint.rs` so syntax colours, soft-wrapped continuation rows, the gutter and
//! the overview strip share one geometry; the chrome around it — tab bar, side
//! bar, bottom panel, status bar, overlays — follows the sizes measured in
//! `MECHANICS.md`. Commands live in `commands.rs`, drawing in `view.rs`.
//!
//! Keyboard focus follows the studied editor's convention: the text area owns
//! the keyboard, and the overlay / find / prompt fields take it while open.
//! ⌘ — egui's `Modifiers::command` — is the primary modifier, as on macOS.

use crate::buffer::{Buffer, DocumentVersion, Pt, Region};
use crate::cmd::{Cmd, Intent, Overlay, PanelKind};
use crate::file_io::Encoding;
use crate::prefs::Settings;
use crate::theme::{self, Palette, Scheme};
use crate::{paint, session, view};
use egui::{Color32, FontData, FontDefinitions, FontId, Id, Modifiers, Pos2, Rect};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

mod directories;
pub(crate) mod file_actions;
#[cfg(target_os = "macos")]
mod macos_window;
mod files;
mod keys;
pub(crate) mod project_search;
#[cfg(all(test, target_os = "macos"))]
mod memory_tests;
#[cfg(test)]
mod performance_tests;
#[cfg(test)]
mod stability_tests;
mod selection;
#[cfg(test)]
mod invisibles_tests;
mod settings_page;
pub(crate) mod source_control;
pub(crate) mod split;
pub mod workspace;
pub(crate) use files::{file_name, FileDialog};

// ---------------------------------------------------------------- screenshot

/// Screenshot mode: after a few painted frames the GL backend is asked for the
/// window's own pixels; they land in `done`, `main` writes the PNG. This is
/// eframe's real read-back path, so the picture proves what was drawn.
pub struct Shot {
    pub path: PathBuf,
    pub frames: usize,
    pub launched: std::time::Instant,
    pub done: std::sync::Arc<Mutex<Option<std::sync::Arc<egui::ColorImage>>>>,
}

/// Write an RGBA image out as a PNG (the `image` crate, png only).
pub fn write_png(path: &Path, img: &egui::ColorImage) -> Result<(), String> {
    use image::{ImageBuffer, Rgba};
    let (w, h) = (img.width() as u32, img.height() as u32);
    let wide = img.width();
    let buf: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_fn(w, h, |x, y| {
        let [r, g, b, a] = img.pixels[(y as usize) * wide + (x as usize)].to_array();
        Rgba([r, g, b, a])
    });
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
    buf.save(path).map_err(|e| e.to_string())
}

/// How far an image is from one flat colour: how many distinct colours it holds
/// and its widest channel range. This is how a capture is proven not blank.
pub fn image_spread(img: &egui::ColorImage) -> (usize, usize) {
    let mut min = [255u8; 4];
    let mut max = [0u8; 4];
    let mut distinct = std::collections::HashSet::new();
    for c in img.pixels.iter() {
        let a = c.to_array();
        for i in 0..4 {
            min[i] = min[i].min(a[i]);
            max[i] = max[i].max(a[i]);
        }
        if distinct.len() < 8192 {
            distinct.insert(a);
        }
    }
    let range = max
        .iter()
        .zip(min.iter())
        .map(|(hi, lo)| (*hi as usize) - (*lo as usize))
        .max()
        .unwrap_or(0);
    (distinct.len(), range)
}

// ---------------------------------------------------------------- chrome size

pub const STATUS_H: f32 = 27.0; // estimated
pub const PANEL_H: f32 = 120.0; // estimated
pub const MINIMAP_W: f32 = 90.0; // estimated
pub const OVERLAY_W: f32 = 600.0; // estimated
pub const BLINK_PERIOD: f64 = 1.06; // measured
pub const OVERLAY_ROWS: usize = 12; // estimated
pub const GUTTER_PAD: f32 = 12.0; // estimated
pub const TEXT_PAD: f32 = 6.0; // estimated

pub fn edit_id() -> Id {
    Id::unique("axtext_editor")
}
pub fn find_id() -> Id {
    Id::unique("find_field")
}
pub fn replace_id() -> Id {
    Id::unique("replace_field")
}
pub fn palette_id() -> Id {
    Id::unique("axtext.command_palette")
}
pub fn overlay_id() -> Id {
    axeguiponent::CommandPalette::new(palette_id()).input_id()
}
pub fn prompt_id() -> Id {
    Id::unique("prompt_field")
}
pub fn console_id() -> Id {
    Id::unique("console_field")
}

pub(crate) fn outline_id(tab: u64) -> Id {
    Id::unique("axtext.outline.search").with(tab)
}

/// All of our text fields, so focus can be checked in one pass.
fn field_ids() -> [Id; 7] {
    let [query, filter] = project_search::field_ids();
    [overlay_id(), prompt_id(), console_id(), find_id(), replace_id(), query, filter]
}

/// One tab: a text buffer plus the wrap/layout cache that belongs to it.
pub struct Tab {
    pub id: u64,
    pub buf: Buffer,
    pub doc: paint::Doc,
    pub syntax: crate::grammars::Selection,
    pub locked: bool,
    saving: bool,
    pub external_change: bool,
    pub page: Option<crate::loading::Page>,
    pub folds: Vec<std::ops::Range<usize>>,
    pub outline: crate::code::blocks::Cache,
    pub outline_query: String,
    document_generation: u64,
    fold_revision: u64,
    bracket_cache: Option<(u64, crate::syntax::Lang, Pt, Option<[Pt; 2]>)>,
    selection_count: Option<(u64, Vec<Region>, usize)>,
    recovery: Option<Arc<Mutex<Option<session::Recovery>>>>,
    draft_id: Option<String>,
    recovered_revision: Option<u64>,
    recovery_job: Option<std::sync::mpsc::Receiver<(u64, std::io::Result<()>)>>,
    pending_view: Option<session::SavedTab>,
}

static NEXT_TAB_ID: AtomicU64 = AtomicU64::new(0);

impl Tab {
    pub fn new(buf: Buffer) -> Self {
        Self {
            id: NEXT_TAB_ID.fetch_add(1, Ordering::Relaxed),
            buf,
            doc: paint::new_doc(),
            syntax: crate::grammars::Selection::Auto,
            locked: false,
            saving: false,
            external_change: false,
            page: None,
            folds: Vec::new(),
            outline: Default::default(),
            outline_query: String::new(),
            document_generation: 0,
            fold_revision: 0,
            bracket_cache: None,
            selection_count: None,
            recovery: None,
            draft_id: None,
            recovered_revision: None,
            recovery_job: None,
            pending_view: None,
        }
    }

    pub fn is_read_only(&self) -> bool {
        self.locked || self.buf.read_only || self.saving || self.pending_view.is_some()
    }

    pub fn display_name(&self, locale: crate::i18n::Locale) -> String {
        if self.buf.path.is_none() {
            locale.text("untitled").into_owned()
        } else {
            self.buf.name()
        }
    }

    pub fn grammar_scope<'a>(&'a self, catalog: &'a crate::grammars::Catalog) -> Option<&'a str> {
        catalog.scope(&self.syntax, self.buf.path.as_deref(), self.buf.line_text(0))
    }

    pub(crate) fn sync_editing_language(&mut self, catalog: &crate::grammars::Catalog) {
        use crate::{grammars::Selection, syntax::Lang};
        self.buf.lang = match &self.syntax {
            Selection::Plain => Lang::Plain,
            Selection::Grammar(scope) => Lang::from_scope(scope),
            Selection::Auto => self
                .buf
                .path
                .as_deref()
                .map(|path| Lang::from_path(&path.to_string_lossy()))
                .filter(|lang| *lang != Lang::Plain)
                .or_else(|| self.grammar_scope(catalog).map(Lang::from_scope))
                .unwrap_or(self.buf.lang),
        };
    }

    pub fn is_saving(&self) -> bool {
        self.saving
    }

    pub fn document_version(&self) -> DocumentVersion {
        DocumentVersion {
            tab: self.id,
            generation: self.document_generation,
            revision: self.buf.revision(),
        }
    }

    fn replace_buffer(&mut self, buffer: Buffer, page: Option<crate::loading::Page>) {
        self.clear_recovery();
        self.document_generation = self.document_generation.wrapping_add(1);
        self.buf = buffer;
        self.page = page;
        self.doc = paint::new_doc();
        self.folds.clear();
        self.fold_revision = self.buf.revision();
        self.bracket_cache = None;
        self.selection_count = None;
        self.outline = Default::default();
        self.external_change = false;
    }

    pub fn update_folds(&mut self) {
        if self.fold_revision != self.buf.revision() {
            self.folds = self
                .folds
                .iter()
                .filter_map(|range| crate::code::fold_range(&self.buf, range.start - 1))
                .collect();
            self.fold_revision = self.buf.revision();
        }
        self.doc.set_folds(&self.folds);
    }

    pub fn toggle_fold(&mut self, line: usize) {
        self.update_folds();
        if let Some(index) = self.folds.iter().position(|range| range.start == line + 1) {
            self.folds.remove(index);
        } else if let Some(range) = crate::code::fold_range(&self.buf, line) {
            if range.contains(&self.buf.head().line) {
                self.buf
                    .set_single_caret(Pt::new(line, self.buf.line_len(line)));
            }
            self.folds.push(range);
            self.folds.sort_unstable_by_key(|range| range.start);
        }
        self.doc.set_folds(&self.folds);
    }

    pub fn show_line(&mut self, line: usize) {
        self.folds.retain(|range| !range.contains(&line));
        self.doc.set_folds(&self.folds);
    }

    pub fn brackets(&mut self) -> Option<[Pt; 2]> {
        let key = (self.buf.revision(), self.buf.lang, self.buf.head());
        if let Some((revision, lang, caret, pair)) = self.bracket_cache {
            if key == (revision, lang, caret) {
                return pair;
            }
        }
        let pair = crate::code::bracket_pair(&self.buf, key.2);
        self.bracket_cache = Some((key.0, key.1, key.2, pair));
        pair
    }

    pub(crate) fn selected_char_count(&mut self) -> usize {
        let revision = self.buf.revision();
        let regions = self.buf.regions();
        if let Some((cached_revision, cached_regions, count)) = &self.selection_count {
            if *cached_revision == revision && cached_regions == regions {
                return *count;
            }
        }
        let count = self.buf.selected_char_count();
        self.selection_count = (count > 0).then(|| (revision, regions.to_vec(), count));
        count
    }

    fn clear_recovery(&mut self) {
        if let Some(recovery) = self.recovery.take() {
            if let Ok(mut slot) = recovery.lock() {
                if let Some(recovery) = slot.take() {
                    recovery.discard();
                }
            }
        }
        self.recovered_revision = None;
        self.recovery_job = None;
        self.draft_id = None;
    }

    fn checkpoint(&mut self, directory: &Path) -> std::io::Result<bool> {
        if !self.buf.dirty {
            self.clear_recovery();
            return Ok(true);
        }
        if let Some(job) = &self.recovery_job {
            match job.try_recv() {
                Ok((revision, result)) => {
                    self.recovery_job = None;
                    result?;
                    self.recovered_revision = Some(revision);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return Ok(false),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.recovery_job = None;
                    return Err(std::io::Error::other("draft worker stopped"));
                }
            }
        }
        if self.recovered_revision != Some(self.buf.revision()) {
            let slot = match &self.recovery {
                Some(slot) => Arc::clone(slot),
                None => {
                    let recovery = session::Recovery::new(directory)?;
                    self.draft_id = Some(recovery.id());
                    let cell = Arc::new(Mutex::new(Some(recovery)));
                    self.recovery = Some(Arc::clone(&cell));
                    cell
                }
            };
            if self.buf.fast_layout {
                let snapshot = self.buf.draft_snapshot();
                let revision = self.buf.revision();
                let tab_id = self.id;
                let (send, receive) = std::sync::mpsc::sync_channel(1);
                self.recovery_job = Some(receive);
                std::thread::spawn(move || {
                    let result = slot
                        .lock()
                        .map_err(|_| std::io::Error::other("recovery lock poisoned"))
                        .and_then(|slot| {
                            if let Some(recovery) = &*slot {
                                recovery.write(Some(tab_id), &snapshot)
                            } else {
                                Ok(())
                            }
                        });
                    let _ = send.send((revision, result));
                });
            } else if let Ok(slot) = slot.lock() {
                if let Some(recovery) = &*slot {
                    recovery.write(Some(self.id), &self.buf)?;
                }
                self.recovered_revision = Some(self.buf.revision());
            }
        }
        Ok(self.recovered_revision == Some(self.buf.revision()))
    }
}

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
    pub console_lines: Vec<String>,
    pub console_text: String,
    pub chord: Option<egui::Key>,
    pub drag_base: Option<Pt>,
    pub dragging: bool,
    column_drag: Option<selection::ColumnDrag>,
    drag_press: Pos2,
    pub glyph_w: f32,
    pub row_h: f32,
    pub font_id: FontId,
    pub ui_font: FontId,
    pub status: String,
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
    blink_last: usize,
    shot_at: Option<usize>,
    pub edit_focus: bool,
    /// Text the OS input method is still composing (underlined at the caret).
    pub preedit: String,
    ime_tab: Option<u64>,
    interrupt_ime: bool,
    composition_cancelled: bool,
    pub accessibility: crate::accessibility::DocumentText,
    #[cfg(target_os = "macos")]
    native_menu: bool,
    #[cfg(target_os = "macos")]
    native_commands: Vec<Cmd>,
    #[cfg(target_os = "macos")]
    native_field_focused: bool,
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
        let pal = Palette::new(scheme_for(&settings));
        let (mut tabs, startup_restore) = files::startup_tabs(&settings, files);
        if tabs.is_empty() {
            tabs.push(Tab::new(Buffer::from_text(SAMPLE, &settings)));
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
            sidebar_stamps: Vec::new(),
            panel_open,
            panel: PanelKind::Find,
            prompt: Prompt::None,
            prompt_text: String::new(),
            files: files::Files::default(),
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
            console_lines: Vec::new(),
            console_text: String::new(),
            chord: None,
            drag_base: None,
            dragging: false,
            column_drag: None,
            drag_press: Pos2::ZERO,
            glyph_w: 7.2,
            row_h: 18.0,
            font_id,
            ui_font: FontId::new(theme::UI_FONT, egui::FontFamily::Proportional),
            status: String::new(),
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
            blink_last: 0,
            shot_at: None,
            edit_focus: true,
            preedit: String::new(),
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
        install_fonts(&cc.egui_ctx);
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
        self.locale = language.resolve();
        self.status.clear();
        self.status_until = 0.0;
        self.refresh_side();
    }

    pub fn log_line(&mut self, text: &str) {
        self.console_lines.push(text.to_string());
        if self.console_lines.len() > 400 {
            self.console_lines.remove(0);
        }
    }

    pub fn focus(&mut self, ctx: &egui::Context, id: Id) {
        self.file_actions.selected = None;
        self.cancel_composition();
        if id == edit_id() {
            self.edit_focus = true;
            // The text area is a plain focusable region, not a widget: drop the
            // fields first, then ask for it by id.
            ctx.memory_mut(|m| {
                for f in field_ids() {
                    m.surrender_focus(f);
                }
                m.request_focus(edit_id());
            });
        } else {
            self.edit_focus = false;
            ctx.memory_mut(|m| m.request_focus(id));
        }
        ctx.request_repaint();
    }

    pub fn focus_editor(&mut self, ctx: &egui::Context) {
        self.source_control.diff_active = false;
        self.focus(ctx, edit_id());
    }

    /// Which of our text fields owns the keyboard right now (`None` = the text
    /// area, which is not an egui widget).
    pub fn focused_field(&self, ctx: &egui::Context) -> Option<Id> {
        let focused = ctx.memory(|memory| memory.focused());
        if self.settings_form_open() {
            return focused.filter(|id| *id != edit_id());
        }
        if focused.is_some_and(|id| field_ids().contains(&id) || source_control::field_ids().contains(&id)
            || self.tabs.iter().any(|tab| outline_id(tab.id) == id)) {
            return focused;
        }
        // The palette already owns input while egui is sizing its new area.
        (self.overlay.is_some() && !self.edit_focus).then(overlay_id)
    }

    fn editor_has_input(&self, ctx: &egui::Context) -> bool {
        !self.settings_form_open()
            && !self.tabs.is_empty()
            && !self.source_control.diff_active
            && self.focused_field(ctx).is_none()
            && ctx.memory(|memory| match memory.focused() {
                Some(id) => id == edit_id(),
                None => !self.started && self.edit_focus,
            })
    }

    fn cancel_composition(&mut self) {
        if self.ime_tab.is_some() {
            self.interrupt_ime = true;
            self.composition_cancelled = true;
        }
        self.preedit.clear();
    }

    fn accessible_action(&mut self, request: egui::accesskit::ActionRequest, ctx: &egui::Context) {
        use egui::accesskit::{Action, ActionData};
        if self.source_control.diff_active || self.tabs.is_empty() || request.target_node != edit_id().accesskit_id() {
            return;
        }
        match (request.action, request.data) {
            (Action::Focus, _) => self.focus_editor(ctx),
            (Action::SetTextSelection, Some(ActionData::SetTextSelection(selection))) => {
                let tab = &mut self.tabs[self.cur];
                if let Some(region) = self.accessibility.selection(tab, &selection) {
                    tab.buf.set_regions(vec![region]);
                    self.focus_editor(ctx);
                    self.scroll_to_caret();
                }
            }
            (Action::ReplaceSelectedText, Some(ActionData::Value(value)))
                if self.editor_has_input(ctx) && self.accessibility.is_current(&self.tabs[self.cur]) =>
            {
                self.run(Cmd::Paste(value.into()), ctx);
            }
            (action @ (Action::ScrollUp | Action::ScrollDown), data) => {
                use egui::accesskit::ScrollUnit;
                let step = match data {
                    Some(ActionData::ScrollUnit(ScrollUnit::Item)) => self.row_h,
                    _ => self.view_h(),
                };
                let wheel = if action == Action::ScrollUp { step } else { -step };
                self.apply_intents(&[Intent::Wheel(wheel)]);
                ctx.request_repaint();
            }
            _ => {}
        }
    }

    pub fn caret_color(&self) -> Color32 {
        if self.caret_on {
            self.pal.caret
        } else {
            self.pal.caret.linear_multiply(0.35)
        }
    }

    // ------------------------------------------------------------------ input

    /// Apply each raw event before routing the next one, since commands can
    /// change the focused field, active document, or modal state.
    fn process_input(&mut self, ctx: &egui::Context) {
        self.intents.clear();
        self.find_actions.clear();
        let (events, time) = ctx.input(|i| (i.raw.events.clone(), i.time));
        self.time = time;
        if self.shot.is_some()
            || self.settings_prompt_open()
            || self.file_modal_visible()
            || egui::Popup::is_any_open(ctx)
        {
            self.dragging = false;
            return;
        }
        if self.settings_form_open() {
            for event in events {
                let egui::Event::Key { key, modifiers, pressed: true, repeat: false, .. } = event else {
                    continue;
                };
                let command = match key {
                    egui::Key::S if modifiers.command => Cmd::Save,
                    egui::Key::W if modifiers.command && modifiers.shift => Cmd::CloseWindow,
                    egui::Key::W if modifiers.command => Cmd::Close,
                    egui::Key::Q if modifiers.command => Cmd::Quit,
                    egui::Key::Escape if !modifiers.any() && self.focused_field(ctx).is_none() => Cmd::Close,
                    _ => continue,
                };
                self.run(command, ctx);
                break;
            }
            return;
        }

        // The caret fades over about a second, then returns (caret_style "smooth").
        let phase = (time % BLINK_PERIOD) / BLINK_PERIOD;
        let on = phase < 0.62;
        if on != self.caret_on && self.frames.saturating_sub(self.blink_last) > 2 {
            self.caret_on = on;
            self.blink_last = self.frames;
            ctx.request_repaint();
        }

        for ev in events {
            if self.settings_prompt_open() || self.file_modal_visible() || self.exit_approved {
                break;
            }
            let tab_before_event = self.tabs.get(self.cur).map(|tab| tab.id);
            if self.source_control.diff_active && matches!(ev,
                egui::Event::PointerButton { .. } | egui::Event::PointerMoved(_)
                    | egui::Event::MouseWheel { .. } | egui::Event::AccessKitActionRequest(_)
            ) {
                continue;
            }
            match ev {
                egui::Event::Key {
                    key,
                    physical_key: _,
                    pressed: true,
                    modifiers,
                    repeat,
                } => {
                    if !repeat || self.focused_field(ctx).is_none() {
                        self.on_key(key, &modifiers, ctx);
                    }
                }
                egui::Event::Text(t) => {
                    if self.editor_has_input(ctx) && self.preedit.is_empty() {
                        let text: String = t
                            .chars()
                            .filter(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
                            .collect();
                        if !text.is_empty() {
                            self.intents.push(Intent::Insert(text));
                        }
                    }
                }
                egui::Event::Ime(ime) => {
                    // The text area is not an egui `TextEdit`, so egui's own
                    // IME handling never runs. Take the input method's events
                    // ourselves: `Preedit` is the composition in progress,
                    // `Commit` is the finished text (one undo group).
                    if self.editor_has_input(ctx) && !self.tabs[self.cur].is_read_only() {
                        let tab = self.tabs[self.cur].id;
                        match ime {
                            egui::ImeEvent::Preedit { text, .. } => {
                                if !text.is_empty() {
                                    self.ime_tab = Some(tab);
                                    self.interrupt_ime = false;
                                    self.composition_cancelled = false;
                                }
                                self.preedit = text;
                                ctx.request_repaint();
                            }
                            egui::ImeEvent::Commit(text) => {
                                let owner = self.ime_tab.take();
                                if !text.is_empty()
                                    && !self.composition_cancelled
                                    && owner.is_none_or(|owner| owner == tab)
                                {
                                    self.intents.push(Intent::CommitIme(text));
                                }
                                self.interrupt_ime = false;
                                self.composition_cancelled = false;
                                self.preedit.clear();
                                ctx.request_repaint();
                            }
                            egui::ImeEvent::DeleteSurrounding {
                                before_chars,
                                after_chars,
                            } => {
                                if self.composition_cancelled || self.ime_tab.is_some_and(|owner| owner != tab) {
                                    continue;
                                }
                                self.intents.push(Intent::DeleteIme {
                                    before: before_chars,
                                    after: after_chars,
                                });
                                self.preedit.clear();
                            }
                            _ => {}
                        }
                    }
                }
                egui::Event::AccessKitActionRequest(request) => self.accessible_action(request, ctx),
                egui::Event::Copy if self.editor_has_input(ctx) => {
                    self.intents.push(Intent::Cmd(Cmd::Copy))
                }
                egui::Event::Cut if self.editor_has_input(ctx) => {
                    self.intents.push(Intent::Cmd(Cmd::Cut))
                }
                egui::Event::Paste(t) => {
                    if self.editor_has_input(ctx) {
                        self.intents.push(Intent::Cmd(Cmd::Paste(t)));
                    }
                }
                egui::Event::PointerButton {
                    pos,
                    pressed,
                    button,
                    modifiers,
                } => {
                    if pressed {
                        self.activate_pane_at(pos, ctx);
                    }
                    self.on_pointer_button(pos, pressed, button, time, modifiers, ctx);
                }
                egui::Event::PointerMoved(pos) => self.update_drag(pos, ctx),
                egui::Event::MouseWheel { unit, delta, .. } => {
                    if self.overlay.is_none()
                        && ctx.input(|input| input.pointer.hover_pos())
                            .is_some_and(|pos| self.scroll_inactive_pane(pos, delta, unit))
                    {
                        ctx.request_repaint();
                        continue;
                    }
                    let over_document = ctx.input(|input| {
                        input.pointer.hover_pos().is_some_and(|pos| {
                            (self.reg.text.contains(pos) || self.reg.minimap.contains(pos))
                                && (self.overlay.is_none() || !self.reg.palette.contains(pos))
                        })
                    });
                    if !over_document || self.reg.text.height() < 1.0 {
                        continue;
                    }
                    let scale = match unit {
                        egui::MouseWheelUnit::Point => egui::Vec2::splat(1.0),
                        egui::MouseWheelUnit::Line => {
                            egui::vec2(self.glyph_w * 3.0, self.row_h * 3.0)
                        }
                        egui::MouseWheelUnit::Page => self.reg.text.size(),
                    };
                    let speed = if self.settings.scroll_speed > 0.0 {
                        self.settings.scroll_speed
                    } else {
                        1.0
                    };
                    self.intents.push(Intent::Wheel(delta.y * scale.y * speed));
                    if !self.settings.wrap_enabled()
                        || self.buf().is_some_and(|buffer| buffer.fast_layout)
                    {
                        self.intents.push(Intent::WheelH(delta.x * scale.x * speed));
                    }
                }
                egui::Event::WindowFocused(false) => {
                    self.cancel_composition();
                    self.dragging = false;
                }
                _ => {}
            }
            let mut actions = std::mem::take(&mut self.intents);
            for action in actions.drain(..) {
                if let Intent::Cmd(cmd) = action {
                    self.run(cmd, ctx);
                } else {
                    self.apply_intents(std::slice::from_ref(&action));
                }
            }
            self.intents = actions;
            if self.tabs.get(self.cur).map(|tab| tab.id) != tab_before_event {
                self.cancel_composition();
                self.sync_split();
            }
        }
        self.scroll_column_drag(ctx);
        if self.panel_open && matches!(self.panel, PanelKind::Find | PanelKind::Replace) {
            self.run_find(ctx);
        }
        self.search.poll();
        self.apply_find_navigation(ctx);
    }

    pub(crate) fn apply_find_actions(&mut self, ctx: &egui::Context) {
        for command in std::mem::take(&mut self.find_actions) {
            self.run(command, ctx);
        }
    }

    /// A pixel position inside the text area as a buffer position.
    pub fn pt_at(&self, pos: Pos2) -> Option<Pt> {
        let t = self.tabs.get(self.cur)?;
        let b = &t.buf;
        let y = pos.y - self.reg.text.min.y + b.scroll_y;
        let line = t.doc.line_at_y(y);
        let g = t.doc.galley(line)?;
        let column = t.doc.column_offset(line);
        let scroll_x = if self.settings.wrap_enabled() && !b.fast_layout {
            0.0
        } else {
            b.scroll_x
        };
        let dx = pos.x - self.reg.text.min.x + scroll_x - column as f32 * self.glyph_w;
        let dy = (y - t.doc.y_of(line)).max(0.0);
        let gutter = crate::view::gutter_width(self.glyph_w, b.lines().len());
        let mut point = paint::pt_in_line(g, dx - gutter - TEXT_PAD, dy, line);
        point.col = t.doc.buffer_column(line, point.col);
        Some(b.snap_grapheme(point))
    }

    fn on_key(&mut self, key: egui::Key, m: &Modifiers, ctx: &egui::Context) {
        use Cmd::*;
        let field = self.focused_field(ctx);
        let mac = ctx.os() == egui::os::OperatingSystem::Mac;
        if key == egui::Key::F && m.command && m.alt && m.shift {
            self.intents.push(Intent::Cmd(FindInFiles));
            return;
        }
        if self.project_search.open && self.side_open && !self.edit_focus
            && key == egui::Key::Escape && !m.any() && self.overlay.is_none()
            && (field.is_none() || field.is_some_and(|id| project_search::field_ids().contains(&id)))
        {
            self.close_project_search(ctx);
            return;
        }
        if field.is_some_and(|id| project_search::field_ids().contains(&id))
            && !(m.command && matches!(key, egui::Key::N | egui::Key::O | egui::Key::S
                | egui::Key::W | egui::Key::P | egui::Key::Comma | egui::Key::F))
        {
            return;
        }
        if key == egui::Key::G && m.ctrl && m.shift && !m.alt && !m.mac_cmd {
            self.intents.push(Intent::Cmd(ShowGit));
            return;
        }
        if key == egui::Key::Tab && m.ctrl && !m.alt {
            self.intents
                .push(Intent::Cmd(if m.shift { PrevFile } else { NextFile }));
            return;
        }
        if key == egui::Key::Tab && (!m.any() || m.shift_only()) {
            if self.editor_has_input(ctx) {
                // Cancel focus traversal on the first pass, before the focus filter is active.
                ctx.memory_mut(|memory| memory.move_focus(egui::FocusDirection::None));
            } else if self.panel_open && matches!(self.panel, PanelKind::Replace) {
                let (from, to) = if m.shift {
                    (replace_id(), find_id())
                } else {
                    (find_id(), replace_id())
                };
                if field == Some(from) {
                    ctx.memory_mut(|memory| memory.move_focus(egui::FocusDirection::None));
                    self.focus(ctx, to);
                    return;
                }
            }
        }

        // The focused palette consumes its own navigation and submit keys.
        if self.overlay.is_some() && field == Some(overlay_id()) {
            return;
        }

        if matches!(field, Some(id) if id == prompt_id() || id == console_id()) {
            return;
        }
        if field.is_some_and(|id| source_control::field_ids().contains(&id)) {
            if key == egui::Key::Escape { self.focus_editor(ctx); }
            return;
        }
        if field.is_some_and(|id| self.tabs.iter().any(|tab| outline_id(tab.id) == id)) {
            if key == egui::Key::Escape {
                self.focus_editor(ctx);
                return;
            }
            if !m.command || !matches!(key, egui::Key::N | egui::Key::O | egui::Key::W | egui::Key::P | egui::Key::Comma) {
                return;
            }
        }

        if self.source_control.diff_active {
            if key == egui::Key::Escape && !m.any() {
                self.close_git_diff(ctx);
                return;
            }
            if !m.command { return; }
        }

        if self.editor_has_input(ctx) && !self.preedit.is_empty() && !m.command && !m.ctrl {
            if key == egui::Key::Escape {
                self.cancel_composition();
                ctx.request_repaint();
            }
            return;
        }

        // egui can clear widget focus on Escape before this handler runs.
        if key == egui::Key::Escape
            && !m.any()
            && self.panel_open
            && matches!(self.panel, PanelKind::Find | PanelKind::Replace)
        {
            self.intents.push(Intent::Cmd(HidePanel));
            return;
        }

        // Apply search actions after the fields have consumed text from this frame.
        if self.panel_open && (field == Some(find_id()) || field == Some(replace_id())) {
            let replacing = matches!(self.panel, PanelKind::Replace);
            let action = match (key, m.command, m.alt, m.shift) {
                (egui::Key::F, true, false, false) => Some(Find),
                (egui::Key::F, true, true, false) => Some(Replace),
                (egui::Key::H, _, false, false) if !mac && m.ctrl => Some(Replace),
                (egui::Key::Enter, false, false, false) if field == Some(replace_id()) => {
                    Some(ReplaceCurrent)
                }
                (egui::Key::Enter | egui::Key::F3, false, false, false)
                | (egui::Key::G, true, false, false) => Some(FindNext),
                (egui::Key::Enter | egui::Key::F3, false, false, true)
                | (egui::Key::G, true, false, true) => Some(FindPrev),
                (egui::Key::E | egui::Key::F, true, false, true)
                | (egui::Key::E, true, false, false) => Some(FindAll),
                (egui::Key::Enter, true, true, false) if replacing => Some(ReplaceAll),
                (egui::Key::Enter, true, false, true) if replacing => Some(ReplaceCurrent),
                _ => Option::None,
            };
            match action {
                Some(command @ (Find | Replace)) => self.intents.push(Intent::Cmd(command)),
                Some(command) => self.find_actions.push(command),
                Option::None => {}
            }
            return;
        }

        // egui drops its focused widget before delivering Escape.
        if key == egui::Key::Escape && !m.any() && self.edit_focus
            && field.is_none() && !self.source_control.diff_active
            && self.buf().is_some_and(|buffer| buffer.regions().len() > 1)
        {
            let head = self.buf().expect("editor document").head();
            self.dragging = false;
            self.column_drag = None;
            self.focus_editor(ctx);
            self.intents.push(Intent::MoveCaret(head, false));
            return;
        }

        if !self.editor_has_input(ctx) && !(m.command || m.ctrl || m.mac_cmd) {
            return;
        }

        let platform_command = if mac {
            match (m.ctrl, m.mac_cmd, m.alt, m.shift, key) {
                (true, false, false, false, egui::Key::G) => Some(GotoLine),
                (false, true, false, false, egui::Key::ArrowLeft) => Some(Home),
                (false, true, false, false, egui::Key::ArrowRight) => Some(End),
                (false, true, false, true, egui::Key::ArrowLeft) => Some(HomeSelect),
                (false, true, false, true, egui::Key::ArrowRight) => Some(EndSelect),
                (true, true, false, false, egui::Key::ArrowUp) => Some(SwapLineUp),
                (true, true, false, false, egui::Key::ArrowDown) => Some(SwapLineDown),
                _ => Option::None,
            }
        } else {
            match (m.ctrl, m.alt, m.shift, key) {
                (true, false, false, egui::Key::Y) => Some(Redo),
                (true, false, false, egui::Key::H) => Some(Replace),
                (true, false, false, egui::Key::G) => Some(GotoLine),
                (false, false, false, egui::Key::Home) => Some(Home),
                (false, false, false, egui::Key::End) => Some(End),
                (false, false, true, egui::Key::Home) => Some(HomeSelect),
                (false, false, true, egui::Key::End) => Some(EndSelect),
                (false, false, false, egui::Key::F3) => Some(FindNext),
                (false, false, true, egui::Key::F3) => Some(FindPrev),
                _ => Option::None,
            }
        };
        if let Some(cmd) = platform_command {
            self.intents.push(Intent::Cmd(cmd));
            return;
        }

        if self.editor_has_input(ctx) && self.document_platform_key(key, m, ctx) {
            return;
        }

        // 4. The text area. First a ⌘K chord, which takes a second key.
        if let Some(base) = self.chord.take() {
            let cmd = match (base, key) {
                (egui::Key::K, egui::Key::B) => Some(ToggleSideBar),
                (egui::Key::K, egui::Key::P) => Some(CommandPalette),
                (egui::Key::K, egui::Key::D) => Some(DuplicateLine),
                (egui::Key::K, egui::Key::U) => Some(DeleteLine),
                (egui::Key::K, egui::Key::L) => Some(DeleteToWordEnd),
                (egui::Key::K, egui::Key::M) => Some(ToggleMinimap),
                (egui::Key::K, egui::Key::T) => Some(SetSyntax(crate::grammars::Selection::Plain)),
                (egui::Key::K, egui::Key::O) => Some(OpenFolder(None)),
                _ => Option::None,
            };
            match cmd {
                Some(c) => self.intents.push(Intent::Cmd(c)),
                Option::None => self.set_message("status-unbound-chord"),
            }
            ctx.request_repaint();
            return;
        }
        if m.command && !m.shift && !m.alt && key == egui::Key::K {
            self.chord = Some(egui::Key::K);
            ctx.request_repaint();
            return;
        }

        // Plain arrows step the caret one column or one row.
        if !m.command && !m.alt {
            let step = match (key, m.shift) {
                (egui::Key::ArrowLeft, false) => Some((0, -1, false)),
                (egui::Key::ArrowLeft, true) => Some((0, -1, true)),
                (egui::Key::ArrowRight, false) => Some((0, 1, false)),
                (egui::Key::ArrowRight, true) => Some((0, 1, true)),
                (egui::Key::ArrowUp, false) => Some((-1, 0, false)),
                (egui::Key::ArrowUp, true) => Some((-1, 0, true)),
                (egui::Key::ArrowDown, false) => Some((1, 0, false)),
                (egui::Key::ArrowDown, true) => Some((1, 0, true)),
                _ => Option::None,
            };
            if let Some((dline, dcol, extend)) = step {
                if !m.any() {
                    // The focus filter takes effect after the editor has held focus
                    // for a full pass. Cancel pending egui navigation on the first press too.
                    ctx.memory_mut(|memory| memory.move_focus(egui::FocusDirection::None));
                }
                self.move_caret_by(dline, dcol, extend);
                ctx.request_repaint();
                return;
            }
        }

        // The macOS keymap measured in MECHANICS.md §3.
        let cmd = match (m.command, m.alt, m.shift, key) {
            (false, false, false, egui::Key::Escape) if self.settings_open()
                && !self.panel_open && self.focused_field(ctx).is_none() => Close,
            (true, false, false, egui::Key::Comma) => OpenSettings,
            (true, false, _, egui::Key::N) => New,
            (true, false, _, egui::Key::O) => Open,
            (true, false, false, egui::Key::S) => Save,
            (true, false, true, egui::Key::S) => SaveAs,
            (true, true, false, egui::Key::S) => SaveAll,
            (true, true, _, egui::Key::W) => CloseAll,
            (true, false, _, egui::Key::W) => Close,
            (true, false, false, egui::Key::Z) => Undo,
            (true, false, true, egui::Key::Z) => Redo,
            (true, false, _, egui::Key::X) => Cut,
            (true, false, _, egui::Key::C) => Copy,
            (true, false, _, egui::Key::V) => RequestPaste,
            (true, false, _, egui::Key::A) => SelectAll,
            (true, false, true, egui::Key::L) => SplitSelectionIntoLines,
            (true, false, false, egui::Key::L) => SelectLine,
            (true, false, false, egui::Key::D) => AddNextOccurrence,
            (true, true, false, egui::Key::D) => SkipOccurrence,
            (true, false, _, egui::Key::Slash) => ToggleComment,
            (true, false, true, egui::Key::D) => DuplicateLine,
            (true, false, true, egui::Key::K) => DeleteLine,
            (true, false, true, egui::Key::J) => JoinLines,
            (true, false, false, egui::Key::G) => FindNext,
            (true, false, true, egui::Key::G) => FindPrev,
            (true, false, false, egui::Key::F) => Find,
            (true, true, false, egui::Key::F) => Replace,
            (true, false, true, egui::Key::F) => FindAll,
            (true, false, false, egui::Key::I) => IncrementalFind,
            (true, false, false, egui::Key::P) | (true, false, false, egui::Key::T) => GotoOverlay,
            (true, false, true, egui::Key::P) => CommandPalette,
            (true, false, false, egui::Key::R) => GotoSymbol,
            (true, false, false, egui::Key::M) => ToggleMinimap,
            (true, false, true, egui::Key::U) => Uppercase,
            (true, true, false, egui::Key::U) => Lowercase,
            (true, false, false, egui::Key::Enter) => AddLineBelow,
            (true, false, true, egui::Key::Enter) => AddLineAbove,
            (true, false, false, egui::Key::Home) => Home,
            (true, false, false, egui::Key::End) => End,
            (true, false, true, egui::Key::Home) => HomeSelect,
            (true, false, true, egui::Key::End) => EndSelect,
            (true, false, false, egui::Key::ArrowLeft) => WordLeft,
            (true, false, false, egui::Key::ArrowRight) => WordRight,
            (true, false, true, egui::Key::ArrowLeft) => WordLeftSelect,
            (true, false, true, egui::Key::ArrowRight) => WordRightSelect,
            (true, true, false, egui::Key::ArrowUp) => PrevFile,
            (true, true, false, egui::Key::ArrowDown) => NextFile,
            (true, false, false, egui::Key::Backspace) => DeleteWordBack,
            (true, false, false, egui::Key::Delete) => DeleteToWordEnd,
            (true, true, false, egui::Key::R) => ReplaceAll,
            (true, true, false, egui::Key::Enter) => ReplaceCurrent,
            (true, false, _, egui::Key::Q) => Quit,
            (true, false, _, egui::Key::Equals) => FontLarger,
            (true, true, false, egui::Key::Equals) => FontLarger,
            (true, false, _, egui::Key::Minus) => FontSmaller,
            (true, false, _, egui::Key::Num0) => FontReset,
            (true, false, false, egui::Key::OpenBracket) => Outdent,
            (true, false, true, egui::Key::OpenBracket) => Outdent,
            (true, false, false, egui::Key::CloseBracket) => Indent,
            (true, false, true, egui::Key::CloseBracket) => Indent,
            (false, true, true, egui::Key::ArrowUp) if !mac => SwapLineUp,
            (false, true, true, egui::Key::ArrowDown) if !mac => SwapLineDown,
            (false, true, false, egui::Key::ArrowLeft) => WordLeft,
            (false, true, false, egui::Key::ArrowRight) => WordRight,
            (false, true, true, egui::Key::ArrowLeft) => WordLeftSelect,
            (false, true, true, egui::Key::ArrowRight) => WordRightSelect,
            (false, true, false, egui::Key::Backspace) => DeleteWordBack,
            (false, true, false, egui::Key::Delete) => DeleteToWordEnd,
            (false, true, false, egui::Key::G) => GotoLine,
            (false, true, false, egui::Key::Backtick) => ShowConsole,
            (false, false, false, egui::Key::Backtick) => ShowConsole,
            (false, false, true, egui::Key::PageUp) => PageUpSelect,
            (false, false, true, egui::Key::PageDown) => PageDownSelect,
            (false, false, false, egui::Key::PageUp) => PageUp,
            (false, false, false, egui::Key::PageDown) => PageDown,
            (false, false, false, egui::Key::F4) => NextResult,
            (false, false, false, egui::Key::F5) => ToggleWholeWord,
            (false, false, false, egui::Key::Escape) => HidePanel,
            (false, false, false, egui::Key::Backspace) => {
                self.intents.push(Intent::Backspace);
                ctx.request_repaint();
                return;
            }
            (false, false, false, egui::Key::Delete) => {
                self.intents.push(Intent::Delete);
                ctx.request_repaint();
                return;
            }
            (false, false, false, egui::Key::Enter) => {
                self.intents.push(Intent::Enter);
                ctx.request_repaint();
                return;
            }
            (false, false, false, egui::Key::Tab) => Indent,
            (false, false, true, egui::Key::Tab) => Outdent,
            _ => {
                if field.is_some() {
                    self.focus_editor(ctx);
                }
                return;
            }
        };
        self.intents.push(Intent::Cmd(cmd));
    }

    /// Move every caret by rows / columns (⇧ extends the selection).
    pub fn move_caret_by(&mut self, dline: i32, dcol: i32, extend: bool) {
        let Some(t) = self.tabs.get_mut(self.cur) else {
            return;
        };
        let mut out = Vec::with_capacity(t.buf.regions().len());
        for r in t.buf.regions() {
            let mut p = if !extend && !r.is_empty() {
                let rg = r.range();
                if dcol < 0 {
                    rg.start
                } else {
                    rg.end
                }
            } else {
                r.head
            };
            if dcol != 0 && (extend || r.is_empty()) {
                p = t.buf.step_grapheme(p, dcol > 0);
            }
            if dline != 0 {
                let want = r.head.col;
                let last = t.buf.lines().len().saturating_sub(1);
                let line = if t.doc.line_count() == t.buf.lines().len() {
                    t.doc.next_visible(p.line, dline)
                } else {
                    p.line.saturating_add_signed(dline as isize).min(last)
                };
                p = Pt::new(line, want.min(t.buf.line_len(line)));
            }
            let p = t.buf.snap_grapheme(p);
            out.push(if extend {
                Region::sel(r.anchor, p)
            } else {
                Region::caret(p)
            });
        }
        t.buf.set_regions(out);
        let head = t.buf.head();
        t.buf.reveal = Some(head);
        self.layout_dirty = true;
        self.scroll_to_caret();
    }

    // ----------------------------------------------------------------- frame

    fn maybe_screenshot(&mut self, ctx: &egui::Context) {
        let Some(shot) = self.shot.clone() else {
            return;
        };
        if !self.shot_sent && self.frames >= shot.frames && !self.is_loading() {
            self.shot_sent = true;
            self.shot_at = Some(self.frames);
            let done = shot.done.clone();
            let c = ctx.clone();
            ctx.request_screenshot(move |img| {
                if let Ok(mut g) = done.lock() {
                    *g = Some(img);
                }
                c.request_repaint();
            });
            ctx.request_repaint();
            return;
        }
        let have = shot
            .done
            .lock()
            .ok()
            .map(|g| g.is_some())
            .unwrap_or(false);
        if have {
            self.approve_exit(ctx);
        } else if self.shot_at.map(|f| self.frames > f + 40).unwrap_or(false) {
            // The callback never fired (no windowing, for instance): give up.
            eprintln!("screenshot: the window never returned a frame");
            self.approve_exit(ctx);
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
        self.source_control.poll();
        if self.settings.git_enabled {
            let mut directories = self.folders.clone();
            if let Some(directory) = &self.source_control.directory {
                if !directories.contains(directory) { directories.push(directory.clone()); }
            }
            if directories.is_empty() {
                if let Some(parent) = self.buf().and_then(|buffer| buffer.path.as_deref()).and_then(Path::parent) {
                    directories.push(parent.to_owned());
                }
            }
            self.source_control.observe(&directories, &self.settings.git_executable, ctx);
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
        }
        // A slow tick keeps the caret blinking and status messages alive.
        ctx.request_repaint_after(std::time::Duration::from_millis(120));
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
    fn menu_commands_active(&self) -> bool {
        self.shot.is_none() && !self.exit_approved && !self.suspended
            && !self.file_modal_visible() && !self.settings_prompt_open()
    }
}

// ------------------------------------------------------------- free helpers

fn scheme_for(settings: &Settings) -> Scheme {
    match settings.theme.as_str() {
        "light" | "Light" => Scheme::Light,
        _ => Scheme::Dark,
    }
}

/// Prefer a system monospace face over egui's built-in one (Menlo on macOS,
/// which is what the studied editor's own defaults name). No font file is
/// shipped with this program; the system one is loaded at run time.
fn install_fonts(ctx: &egui::Context) {
    let mut defs = FontDefinitions::default();
    let files = system_font_files();
    let mut paths: Vec<PathBuf> = Vec::new();
    if let Ok(f) = std::env::var("AXTEXT_FONT") {
        paths.push(PathBuf::from(f));
    }
    for pattern in ["menlo", "consola", "dejavusansmono", "mono", "courier"] {
        paths.extend(files.iter().filter(|(name, _)| name.contains(pattern)).map(|(_, path)| path.clone()));
    }
    for path in paths {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        if bytes.len() < 1024 {
            continue;
        }
        let name = "axtext-mono".to_string();
        defs.font_data
            .insert(name.clone(), Arc::new(FontData::from_owned(bytes)));
        defs.families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .insert(0, name);
        eprintln!("font: monospace from {}", path.display());
        break;
    }
    ctx.set_fonts(defs);
}

fn system_font_files() -> Vec<(String, PathBuf)> {
    let roots = if cfg!(target_os = "macos") {
        vec![PathBuf::from("/System/Library/Fonts"), PathBuf::from("/Library/Fonts")]
    } else if cfg!(target_os = "windows") {
        std::env::var_os("WINDIR").into_iter().map(|root| PathBuf::from(root).join("Fonts")).collect()
    } else {
        vec![PathBuf::from("/usr/share/fonts"), PathBuf::from("/usr/local/share/fonts")]
    };
    let mut result = Vec::new();
    let mut directories: Vec<_> = roots.into_iter().map(|path| (path, 0)).collect();
    while let Some((directory, depth)) = directories.pop() {
        let Ok(entries) = std::fs::read_dir(directory) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if depth < 5 && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                directories.push((path, depth + 1));
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if [".ttf", ".otf", ".ttc"].iter().any(|ext| name.ends_with(ext)) {
                result.push((name, path));
            }
        }
    }
    result.sort_by(|(first, first_path), (second, second_path)| {
        let styled = |name: &str| ["bold", "italic", "oblique", "light", "black"]
            .iter().any(|style| name.contains(style));
        (styled(first), first, first_path).cmp(&(styled(second), second, second_path))
    });
    result
}

/// What a fresh window shows. Written for this program; it exercises the
/// highlighter, the wrap cache, the gutter and the minimap at once.
pub const SAMPLE: &str = r#"// axtext — a small editor, painted by hand
// 中文：用输入法打字可以显示汉字
//
// Every colour, size and shortcut in this build is listed in MECHANICS.md.

use std::sync::Arc;

// 中文与 Japanese 仮名: 这些字形需要系统里的中日韩字体。
// Typing with an input method lands here, one undo group per word.
pub struct Doc {
    pub rows: Vec<Row>,
    pub widest: usize,
}

impl Doc {
    /// One wrapped visual row per line of text.
    pub fn row_height(&self) -> f32 {
        self.rows.first().map(|r| r.h).unwrap_or(18.0)
    }
}

fn main() {
    let doc = Doc { rows: vec![], widest: 0 };
    println!("rows: {} height: {}", doc.rows.len(), doc.row_height());
    // ⌘P goto anything · ⌘⇧P command palette · ⌘D add next occurrence
}
"#;

#[cfg(test)]
mod component_tests {
    use super::*;
    use egui::{Context, Event, Key, PointerButton, RawInput};

    fn frame(app: &mut App, ctx: &Context, events: Vec<Event>) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 700.0))),
            events,
            ..Default::default()
        };
        ctx.run_ui(input, |ui| {
            app.process_input(ctx);
            view::paint(app, ui);
        })
        .drop_without_applying_deltas();
    }

    fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    fn tap_tab(modifiers: Modifiers) -> Vec<Event> {
        [true, false]
            .into_iter()
            .map(|pressed| Event::Key {
                key: Key::Tab,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            })
            .collect()
    }

    #[test]
    fn arrows_keep_editor_focus_and_move_or_extend_the_caret() {
        let ctx = Context::default();
        let settings = Settings { git_enabled: false, ..Settings::default() };
        let mut app = App::new(settings, &[], None, None);
        app.tabs[0].replace_buffer(Buffer::from_text("abcd\n汉字xy\nwxyz", &app.settings), None);
        app.pal.apply(&ctx);
        frame(&mut app, &ctx, vec![]);
        app.focus_editor(&ctx);
        for (arrow, expected) in [
            (Key::ArrowRight, Pt::new(0, 1)),
            (Key::ArrowDown, Pt::new(1, 1)),
            (Key::ArrowLeft, Pt::new(1, 0)),
            (Key::ArrowUp, Pt::new(0, 0)),
        ] {
            frame(&mut app, &ctx, vec![key(arrow, Modifiers::NONE)]);
            assert_eq!(app.buf().unwrap().head(), expected);
            assert_eq!(ctx.memory(|memory| memory.focused()), Some(edit_id()), "{arrow:?}");
        }
        frame(&mut app, &ctx, vec![key(Key::ArrowRight, Modifiers::SHIFT)]);
        assert_eq!(app.buf().unwrap().selection_text(), "a");

        app.run(Cmd::Find, &ctx);
        frame(&mut app, &ctx, vec![Event::Text("xyz".into())]);
        let document = app.buf().unwrap().head();
        frame(&mut app, &ctx, vec![key(Key::ArrowLeft, Modifiers::NONE), Event::Text("!".into())]);
        assert_eq!(app.find_text, "xy!z");
        assert_eq!(app.buf().unwrap().head(), document);
        assert_eq!(app.focused_field(&ctx), Some(find_id()));
    }

    #[test]
    fn tab_indents_without_moving_focus_out_of_the_editor() {
        let ctx = Context::default();
        let settings = Settings {
            git_enabled: false,
            tab_size: 4,
            translate_tabs_to_spaces: true,
            ..Settings::default()
        };
        let mut app = App::new(settings, &[], None, None);
        app.tabs[0].replace_buffer(Buffer::from_text("text", &app.settings), None);
        app.run(Cmd::Replace, &ctx);
        frame(&mut app, &ctx, vec![]);
        assert_eq!(app.focused_field(&ctx), Some(find_id()));

        app.focus_editor(&ctx);
        for (modifiers, expected) in [
            (Modifiers::NONE, "    text"),
            (Modifiers::NONE, "        text"),
            (Modifiers::SHIFT, "    text"),
            (Modifiers::SHIFT, "text"),
        ] {
            frame(&mut app, &ctx, tap_tab(modifiers));
            assert_eq!(app.buf().unwrap().line_text(0), expected);
            assert!(app.editor_has_input(&ctx));
        }
        frame(&mut app, &ctx, vec![Event::Text("!".into())]);
        assert_eq!(app.buf().unwrap().line_text(0), "!text");
        assert!(app.find_text.is_empty() && app.replace_text.is_empty());
    }

    #[test]
    fn macos_control_keys_edit_the_focused_document() {
        let ctx = Context::default();
        ctx.set_os(egui::os::OperatingSystem::Mac);
        let settings = Settings { git_enabled: false, ..Settings::default() };
        let mut app = App::new(settings, &[], None, None);
        let document = "first\n  e\u{301}xy";
        app.tabs[0].replace_buffer(Buffer::from_text(document, &app.settings), None);
        app.tabs[0].buf.set_single_caret(Pt::new(1, 2));
        frame(&mut app, &ctx, vec![]);
        app.focus_editor(&ctx);

        for (letter, expected) in [
            (Key::E, Pt::new(1, 6)),
            (Key::B, Pt::new(1, 5)),
            (Key::F, Pt::new(1, 6)),
            (Key::A, Pt::new(1, 0)),
            (Key::P, Pt::new(0, 0)),
            (Key::N, Pt::new(1, 0)),
            (Key::F, Pt::new(1, 1)),
            (Key::F, Pt::new(1, 2)),
            (Key::F, Pt::new(1, 4)),
        ] {
            frame(&mut app, &ctx, vec![key(letter, Modifiers::CTRL)]);
            assert_eq!(app.buf().unwrap().head(), expected, "{letter:?}");
            assert!(app.editor_has_input(&ctx), "{letter:?}");
        }

        frame(&mut app, &ctx, vec![
            Event::Ime(egui::ImeEvent::Preedit { text: "han".into(), active_range_chars: None }),
            key(Key::A, Modifiers::CTRL),
            key(Key::H, Modifiers::CTRL),
        ]);
        assert_eq!(app.preedit, "han");
        assert_eq!(app.buf().unwrap().head(), Pt::new(1, 4));
        assert_eq!(app.buf().unwrap().line_text(1), "  e\u{301}xy");
        app.cancel_composition();

        frame(&mut app, &ctx, vec![key(Key::H, Modifiers::CTRL)]);
        assert_eq!(app.buf().unwrap().line_text(1), "  xy");
        frame(&mut app, &ctx, vec![key(Key::D, Modifiers::CTRL)]);
        assert_eq!(app.buf().unwrap().line_text(1), "  y");

        let command = Modifiers::MAC_CMD | Modifiers::COMMAND;
        frame(&mut app, &ctx, vec![key(Key::A, command)]);
        assert_eq!(app.buf().unwrap().selection_text(), "first\n  y");

        app.run(Cmd::Find, &ctx);
        frame(&mut app, &ctx, vec![Event::Text("query".into())]);
        let regions = app.buf().unwrap().regions().to_vec();
        frame(&mut app, &ctx, vec![key(Key::A, Modifiers::CTRL), Event::Text("!".into())]);
        assert!(app.find_text.contains('!'));
        assert_eq!(app.buf().unwrap().regions(), regions);
        assert_eq!(app.focused_field(&ctx), Some(find_id()));
    }

    #[test]
    fn macos_line_editing_keys_use_the_buffer_and_undo_history() {
        let ctx = Context::default();
        ctx.set_os(egui::os::OperatingSystem::Mac);
        let mut app = App::new(Settings::default(), &[], None, None);
        app.tabs[0].replace_buffer(Buffer::from_text("e\u{301}🙂tail\nnext", &app.settings), None);
        app.tabs[0].buf.set_single_caret(Pt::new(0, 2));
        frame(&mut app, &ctx, vec![]);
        app.focus_editor(&ctx);

        frame(&mut app, &ctx, vec![key(Key::T, Modifiers::CTRL)]);
        assert_eq!(app.buf().unwrap().line_text(0), "🙂e\u{301}tail");
        assert_eq!(app.buf().unwrap().head(), Pt::new(0, 3));
        frame(&mut app, &ctx, vec![key(Key::K, Modifiers::CTRL)]);
        assert_eq!(app.buf().unwrap().line_text(0), "🙂e\u{301}");
        frame(&mut app, &ctx, vec![key(Key::Y, Modifiers::CTRL)]);
        assert_eq!(app.buf().unwrap().line_text(0), "🙂e\u{301}tail");

        app.tabs[0].buf.set_single_caret(Pt::new(0, 3));
        frame(&mut app, &ctx, vec![key(Key::O, Modifiers::CTRL)]);
        assert_eq!(app.buf().unwrap().head(), Pt::new(0, 3));
        assert_eq!(app.buf().unwrap().line_text(1), "tail");
        let command = Modifiers::MAC_CMD | Modifiers::COMMAND;
        frame(&mut app, &ctx, vec![key(Key::Backspace, command)]);
        assert_eq!(app.buf().unwrap().line_text(0), "");
        frame(&mut app, &ctx, vec![key(Key::Z, command)]);
        assert_eq!(app.buf().unwrap().line_text(0), "🙂e\u{301}");
        frame(&mut app, &ctx, vec![key(Key::Z, command)]);
        assert_eq!(app.buf().unwrap().line_text(0), "🙂e\u{301}tail");

        app.tabs[0].locked = true;
        frame(&mut app, &ctx, vec![key(Key::K, Modifiers::CTRL)]);
        assert_eq!(app.buf().unwrap().line_text(0), "🙂e\u{301}tail");
    }

    #[test]
    fn desktop_paragraph_navigation_and_selection_use_the_platform_keymap() {
        use egui::os::OperatingSystem::{Mac, Nix, Windows};
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        for (os, modifiers, down, up, word_end) in [
            (Mac, Modifiers::ALT, Pt::new(1, 10), Pt::new(1, 0), None),
            (Windows, ctrl, Pt::new(2, 0), Pt::new(1, 0), Some(Pt::new(1, 6))),
            (Nix, ctrl, Pt::new(1, 10), Pt::new(0, 0), Some(Pt::new(1, 5))),
        ] {
            let ctx = Context::default();
            ctx.set_os(os);
            let mut app = App::new(Settings::default(), &[], None, None);
            let original = "first\nalpha beta\nthird";
            app.tabs[0].replace_buffer(Buffer::from_text(original, &app.settings), None);
            let start = Pt::new(1, 2);
            app.tabs[0].buf.set_single_caret(start);
            frame(&mut app, &ctx, vec![]);
            app.focus_editor(&ctx);
            let select = modifiers | Modifiers::SHIFT;
            frame(&mut app, &ctx, vec![key(Key::ArrowDown, select)]);
            assert_eq!(app.buf().unwrap().regions(), &[Region::sel(start, down)], "{os:?}");
            app.tabs[0].buf.set_single_caret(start);
            frame(&mut app, &ctx, vec![key(Key::ArrowUp, modifiers)]);
            assert_eq!(app.buf().unwrap().head(), up, "{os:?}");
            assert_eq!(app.buf().unwrap().line_text(1), "alpha beta");
            if let Some(point) = word_end {
                app.tabs[0].buf.set_single_caret(start);
                frame(&mut app, &ctx, vec![key(Key::ArrowRight, ctrl)]);
                assert_eq!(app.buf().unwrap().head(), point, "{os:?}");
                frame(&mut app, &ctx, vec![key(Key::ArrowDown, Modifiers::ALT | Modifiers::SHIFT)]);
                assert_eq!(app.buf().unwrap().line_text(2), "alpha beta", "{os:?}");
            }
        }
    }

    #[test]
    fn platform_page_keys_follow_the_viewport_and_use_the_expected_direction() {
        use egui::os::OperatingSystem::{Mac, Nix, Windows};
        for os in [Mac, Nix, Windows] {
            let ctx = Context::default();
            ctx.set_os(os);
            let mut app = App::new(Settings::default(), &[], None, None);
            let text = "test\n".repeat(200);
            app.tabs[0].replace_buffer(Buffer::from_text(&text, &app.settings), None);
            let start = Pt::new(70, 2);
            app.tabs[0].buf.set_single_caret(start);
            frame(&mut app, &ctx, vec![]);
            app.focus_editor(&ctx);
            app.scroll_to_caret();
            let scroll = app.buf().unwrap().scroll_y;
            frame(&mut app, &ctx, vec![key(Key::PageDown, Modifiers::NONE)]);
            assert!(app.buf().unwrap().scroll_y > scroll, "{os:?}");
            if os == Mac {
                assert_eq!(app.buf().unwrap().head(), start);
                frame(&mut app, &ctx, vec![key(Key::Home, Modifiers::NONE)]);
                assert_eq!(app.buf().unwrap().scroll_y, 0.0);
                assert_eq!(app.buf().unwrap().head(), start);
            } else {
                assert!(app.buf().unwrap().head().line > start.line);
                let anchor = app.buf().unwrap().head();
                frame(&mut app, &ctx, vec![key(Key::PageUp, Modifiers::SHIFT)]);
                let region = app.buf().unwrap().regions()[0];
                assert_eq!(region.anchor, anchor);
                assert!(region.head.line < anchor.line, "{os:?}");
            }
        }
    }

    #[test]
    fn project_search_shortcut_inputs_and_navigation_use_the_current_document_version() {
        let ctx = Context::default();
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("open.rs");
        std::fs::write(&path, "on disk").unwrap();
        let settings = Settings { git_enabled: false, ..Settings::default() };
        let mut app = App::new(settings, &[path], Some(temp.path().to_owned()), None);
        app.tabs[0].buf.insert("中文 target\n", 1.0);
        let modifiers = Modifiers { command: true, alt: true, shift: true, ..Modifiers::NONE };
        frame(&mut app, &ctx, vec![key(Key::F, modifiers)]);
        assert!(app.project_search.open);
        frame(&mut app, &ctx, vec![Event::Text("target".into())]);
        assert_eq!(app.project_search.query, "target");
        frame(&mut app, &ctx, vec![key(Key::Enter, Modifiers::NONE)]);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while app.project_search.search.running() && std::time::Instant::now() < deadline {
            app.project_search.search.poll();
            std::thread::yield_now();
        }
        assert_eq!(app.project_search.search.results.as_ref().unwrap().count, 1);
        app.open_project_hit(0, 0, &ctx);
        assert_eq!(app.buf().unwrap().selection_text(), "target");
        app.tabs[0].buf.insert("new text", 2.0);
        app.open_project_hit(0, 0, &ctx);
        assert_eq!(app.status, app.locale.text("project-search-stale"));
        assert!(app.buf().unwrap().selection_text().is_empty());
    }

    #[test]
    fn project_search_opens_a_background_loaded_file_at_the_match() {
        use std::io::Write;
        let ctx = Context::default();
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("large.txt");
        let mut file = std::fs::File::create(&path).unwrap();
        file.write_all(b"first\r\nfind this\r\n").unwrap();
        file.write_all(&vec![b'a'; crate::loading::BACKGROUND_OPEN_BYTES as usize])
            .unwrap();
        drop(file);
        let settings = Settings { git_enabled: false, ..Settings::default() };
        let mut app = App::new(settings, &[], Some(temp.path().to_owned()), None);
        app.project_search.query = "find this".into();
        app.search_project(&ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while app.project_search.search.running() && std::time::Instant::now() < deadline {
            app.project_search.search.poll();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(app.project_search.search.results.as_ref().unwrap().count, 1);
        app.open_project_hit(0, 0, &ctx);
        assert!(app.is_loading());
        while app.is_loading() && std::time::Instant::now() < deadline {
            app.finish_loads(&ctx);
            app.finish_project_jump(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let buffer = app.buf().unwrap();
        assert_eq!(buffer.head(), Pt::new(1, 9));
        assert_eq!(buffer.selection_text(), "find this");
    }

    #[test]
    fn typed_completion_follows_language_selection_and_keeps_paste_and_ime_literal() {
        let ctx = Context::default();
        let settings = Settings {
            translate_tabs_to_spaces: true,
            git_enabled: false,
            ..Settings::default()
        };
        let mut app = App::new(settings, &[], None, None);
        app.tabs[0] = Tab::new(Buffer::untitled(&app.settings));
        app.pal.apply(&ctx);
        frame(&mut app, &ctx, vec![]);
        app.focus_editor(&ctx);
        app.run(
            Cmd::SetSyntax(crate::grammars::Selection::Grammar("source.rust".into())),
            &ctx,
        );
        frame(
            &mut app,
            &ctx,
            vec![
                Event::Text("{".into()),
                key(Key::Enter, Modifiers::NONE),
                Event::Text("value".into()),
            ],
        );
        assert_eq!(app.buf().unwrap().as_text(&app.settings), "{\n    value\n}");
        frame(&mut app, &ctx, vec![key(Key::Z, Modifiers::COMMAND)]);
        assert_eq!(app.buf().unwrap().as_text(&app.settings), "{\n    \n}");
        frame(&mut app, &ctx, vec![key(Key::Z, Modifiers::COMMAND)]);
        assert_eq!(app.buf().unwrap().as_text(&app.settings), "{}");
        frame(&mut app, &ctx, vec![key(Key::Backspace, Modifiers::NONE)]);
        assert!(app.buf().unwrap().is_empty_file());
        frame(
            &mut app,
            &ctx,
            vec![
                Event::Paste("(".into()),
                Event::Ime(egui::ImeEvent::Commit("[".into())),
            ],
        );
        assert_eq!(app.buf().unwrap().as_text(&app.settings), "([");
        app.run(Cmd::SetSyntax(crate::grammars::Selection::Plain), &ctx);
        frame(&mut app, &ctx, vec![Event::Text("{".into())]);
        assert_eq!(app.buf().unwrap().as_text(&app.settings), "([{");
        assert_eq!(app.buf().unwrap().lang, crate::syntax::Lang::Plain);
        app.run(
            Cmd::SetSyntax(crate::grammars::Selection::Grammar("source.python".into())),
            &ctx,
        );
        frame(&mut app, &ctx, vec![Event::Text("'".into())]);
        assert_eq!(app.buf().unwrap().as_text(&app.settings), "([{'\'");
        app.run(Cmd::Find, &ctx);
        frame(&mut app, &ctx, vec![Event::Text("[".into())]);
        assert_eq!(app.find_text, "[");
        assert_eq!(app.buf().unwrap().as_text(&app.settings), "([{'\'");
    }

    #[test]
    fn outline_search_owns_text_and_navigation_unfolds_the_correct_split_document() {
        let ctx = Context::default();
        let settings = Settings {
            side_bar_visible: false,
            ..Settings::default()
        };
        let mut app = App::new(settings, &[], None, None);
        let source = "impl Sample {\n    fn alpha() {\n        call();\n    }\n    fn beta(value: i32) {\n        consume(value);\n    }\n}";
        app.tabs[0] = Tab::new(Buffer::from_text(source, &app.settings));
        app.tabs[0].buf.lang = crate::syntax::Lang::Rust;
        let id = app.tabs[0].id;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            frame(&mut app, &ctx, vec![]);
            if !app.tabs[0].outline.running() && !app.tabs[0].outline.items.is_empty() {
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        ctx.memory_mut(|memory| memory.request_focus(outline_id(id)));
        frame(&mut app, &ctx, vec![Event::Text("beta".into())]);
        assert_eq!(app.tabs[0].outline_query, "beta");
        assert_eq!(app.tabs[0].buf.as_text(&app.settings), source);
        assert_eq!(app.tabs[0].outline.matching("beta", false).len(), 1);
        frame(&mut app, &ctx, vec![key(Key::Z, Modifiers::COMMAND)]);
        assert_eq!(app.tabs[0].buf.as_text(&app.settings), source);
        app.tabs[0].outline_query.clear();
        app.focus_editor(&ctx);
        app.run(Cmd::FoldAt(0), &ctx);
        assert!(!app.tabs[0].folds.is_empty());
        app.run(Cmd::New, &ctx);
        app.tabs[1].buf.insert("other document", 0.0);
        app.cur = 0;
        app.run(Cmd::SplitRight, &ctx);
        assert_eq!(app.cur, 1);
        frame(&mut app, &ctx, vec![]);
        frame(&mut app, &ctx, vec![]);
        let entry = Id::unique("axtext.outline.entry").with((id, 4usize, 0usize));
        let pos = ctx
            .read_response(entry)
            .expect("beta outline entry")
            .interact_rect
            .center();
        for pressed in [true, false] {
            frame(
                &mut app,
                &ctx,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        pressed,
                        button: PointerButton::Primary,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        assert_eq!(app.cur, 0);
        assert_eq!(app.buf().unwrap().head().line, 4);
        assert!(app.tabs[0].folds.is_empty());
        assert_eq!(app.tabs[1].buf.line_text(0), "other document");
    }

    #[test]
    fn outline_follows_distant_code_and_can_disable_following_through_settings() {
        let ctx = Context::default();
        let settings = Settings {
            side_bar_visible: false,
            ..Settings::default()
        };
        assert!(settings.code_outline && settings.outline_follow_editor && !settings.hide_minimap);
        let source = (0..80)
            .map(|i| format!("fn task_{i}() {{\n    run();\n}}\n\n"))
            .collect::<String>();
        let mut app = App::new(settings, &[], None, None);
        app.tabs[0] = Tab::new(Buffer::from_text(&source, &app.settings));
        app.tabs[0].buf.lang = crate::syntax::Lang::Rust;
        let id = app.tabs[0].id;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            frame(&mut app, &ctx, vec![]);
            if !app.tabs[0].outline.running() && !app.tabs[0].outline.items.is_empty() {
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let settle = |app: &mut App| {
            for _ in 0..5 {
                frame(app, &ctx, vec![]);
            }
        };
        let distant = Id::unique("axtext.outline.entry").with((id, 300usize, 0usize));
        app.goto_line(300);
        app.after_edit(&ctx);
        settle(&mut app);
        let response = ctx
            .read_response(distant)
            .expect("follow must render an offscreen outline row");
        assert!(response.interact_rect.is_positive());
        assert!(
            response.rect.top() >= app.reg.text.top()
                && response.rect.bottom() <= app.reg.text.bottom(),
            "outline row must be fully visible: {:?}, editor {:?}",
            response.rect,
            app.reg.text
        );
        assert!(app
            .reg
            .text
            .contains(view::caret_rect(&app).unwrap().center()));
        app.goto_line(0);
        app.after_edit(&ctx);
        settle(&mut app);
        app.tabs[0].outline_query = "task_75".into();
        settle(&mut app);
        let pos = ctx.read_response(distant).unwrap().interact_rect.center();
        for pressed in [true, false] {
            frame(
                &mut app,
                &ctx,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        pressed,
                        button: PointerButton::Primary,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        settle(&mut app);
        assert_eq!(app.buf().unwrap().head().line, 300);
        assert!(app
            .reg
            .text
            .contains(view::caret_rect(&app).unwrap().center()));
        app.tabs[0].outline_query.clear();
        app.goto_line(0);
        app.after_edit(&ctx);
        settle(&mut app);
        app.run(Cmd::ToggleOutlineFollow, &ctx);
        app.goto_line(300);
        app.after_edit(&ctx);
        settle(&mut app);
        assert!(ctx
            .read_response(distant)
            .is_none_or(|response| !response.interact_rect.is_positive()));
        app.run(Cmd::ToggleOutlineFollow, &ctx);
        settle(&mut app);
        assert!(ctx
            .read_response(distant)
            .is_some_and(|response| response.interact_rect.is_positive()));
        let preferences = tempfile::tempdir().unwrap();
        let path = preferences.path().join("Preferences.json");
        app.preferences_path = Some(path.clone());
        app.run(Cmd::ToggleOutlineBrackets, &ctx);
        app.run(Cmd::ToggleOutlineFollow, &ctx);
        let stored: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(stored["outline_show_brackets"], true);
        assert_eq!(stored["outline_follow_editor"], false);
        app.run(Cmd::ToggleCodeOutline, &ctx);
        settle(&mut app);
        assert!(app.reg.minimap.is_positive());
    }

    #[test]
    fn closing_the_last_file_leaves_an_empty_window_that_can_create_open_and_configure() {
        let ctx = Context::default();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("sample.txt");
        let preferences = directory.path().join("Preferences.json");
        std::fs::write(&path, "from disk").unwrap();
        std::fs::write(&preferences, "{}").unwrap();
        let mut app = App::new(Settings::default(), &[], None, None);
        app.preferences_path = Some(preferences);
        frame(&mut app, &ctx, vec![]);
        frame(
            &mut app,
            &ctx,
            vec![
                key(Key::W, Modifiers::COMMAND),
                Event::Text("ignored".into()),
                Event::Ime(egui::ImeEvent::Commit("忽略".into())),
                key(Key::ArrowDown, Modifiers::NONE),
            ],
        );
        assert!(app.tabs.is_empty());
        assert_eq!(app.cur, 0);
        assert!(app.split.is_none());
        assert!(!app.reg.text.is_positive());
        assert!(view::caret_rect(&app).is_none());
        assert!(!app.editor_has_input(&ctx));
        for (_, commands) in crate::menu::GROUPS {
            for cmd in commands.iter().filter(|cmd| cmd.requires_document()) {
                app.run(cmd.clone(), &ctx);
            }
        }
        ctx.run_ui(RawInput::default(), |ui| {
            app.tick(&ctx);
            app.draw(ui);
        })
        .drop_without_applying_deltas();
        assert!(app.tabs.is_empty());
        assert!(app.file_dialog().is_none());

        app.run(Cmd::OpenSettings, &ctx);
        assert!(app.settings_open());
        assert_eq!(app.tabs.len(), 2);
        app.run(Cmd::Close, &ctx);
        assert!(!app.settings_open());
        assert!(app.tabs.is_empty());
        frame(
            &mut app,
            &ctx,
            vec![
                key(Key::N, Modifiers::COMMAND),
                Event::Text("new text".into()),
            ],
        );
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.buf().unwrap().line_text(0), "new text");
        app.run(Cmd::Close, &ctx);
        app.finish_close(true, &ctx);
        assert!(app.tabs.is_empty());
        app.open_path(&path, &ctx);
        frame(&mut app, &ctx, vec![Event::Text("edited ".into())]);
        assert_eq!(app.buf().unwrap().line_text(0), "edited from disk");
    }

    #[test]
    fn close_all_preserves_unsaved_files_on_cancel_and_save_failure() {
        let ctx = Context::default();
        let directory = tempfile::tempdir().unwrap();
        let mut app = App::new(Settings::default(), &[], None, None);
        app.run(Cmd::New, &ctx);
        let first = app.tabs[app.cur].id;
        app.tabs[app.cur].buf.insert("first unsaved", 0.0);
        app.run(Cmd::New, &ctx);
        let second = app.tabs[app.cur].id;
        app.tabs[app.cur].buf.insert("second unsaved", 0.0);
        app.run(Cmd::SplitRight, &ctx);
        app.run(Cmd::CloseAll, &ctx);
        assert_eq!(app.tabs.len(), 2);
        assert!(matches!(app.file_dialog(), Some(FileDialog::Close(tab)) if tab.id == first));
        app.cancel_close();
        assert!(app.file_dialog().is_none());
        assert!(app.tabs.iter().all(|tab| tab.buf.dirty));
        app.run(Cmd::CloseAll, &ctx);
        app.finish_close(false, &ctx);
        app.finish_save_dialog(None, &ctx);
        assert!(app.file_dialog().is_none());
        assert_eq!(app.tabs.len(), 2);

        app.run(Cmd::CloseAll, &ctx);
        app.finish_close(false, &ctx);
        app.finish_save_dialog(Some(directory.path().join("missing/file.txt")), &ctx);
        assert!(matches!(app.file_dialog(), Some(FileDialog::Close(tab)) if tab.id == first));
        assert_eq!(app.tabs[0].buf.line_text(0), "first unsaved");
        app.finish_close(false, &ctx);
        let saved = directory.path().join("saved.txt");
        app.finish_save_dialog(Some(saved.clone()), &ctx);
        assert_eq!(std::fs::read_to_string(saved).unwrap(), "first unsaved");
        assert_eq!(app.tabs.len(), 1);
        assert!(matches!(app.file_dialog(), Some(FileDialog::Close(tab)) if tab.id == second));
        app.finish_close(true, &ctx);
        frame(&mut app, &ctx, vec![]);
        assert!(app.tabs.is_empty());
        assert!(app.split.is_none());
        assert!(app.file_dialog().is_none());
    }

    #[test]
    fn close_all_cancels_background_opens_without_recreating_tabs() {
        let ctx = Context::default();
        let directory = tempfile::tempdir().unwrap();
        let paths: Vec<_> = (0..3)
            .map(|index| {
                let path = directory.path().join(format!("{index}.txt"));
                std::fs::write(&path, "background document").unwrap();
                path
            })
            .collect();
        let mut app = App::new(Settings::default(), &[], None, None);
        app.run(Cmd::CloseAll, &ctx);
        app.open_paths(paths, &ctx);
        assert!(app.is_loading());
        assert_eq!(app.tabs.len(), 3);
        frame(
            &mut app,
            &ctx,
            vec![key(
                Key::W,
                Modifiers {
                    alt: true,
                    ..Modifiers::COMMAND
                },
            )],
        );
        app.finish_loads(&ctx);
        assert!(!app.is_loading());
        assert!(app.tabs.is_empty());
        frame(&mut app, &ctx, vec![]);
        assert!(app.tabs.is_empty());
    }

    #[test]
    fn close_all_waits_for_background_save_before_removing_the_last_tab() {
        let ctx = Context::default();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("saved.txt");
        std::fs::write(&path, "original").unwrap();
        let mut app = App::new(Settings::default(), &[path.clone()], None, None);
        app.tabs[0].buf.background_save = true;
        app.tabs[0].buf.insert("edited ", 0.0);
        let id = app.tabs[0].id;
        app.run(Cmd::CloseAll, &ctx);
        app.finish_close(false, &ctx);
        assert!(app.is_saving());
        assert_eq!(app.tabs[0].id, id);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while app.is_saving() {
            assert!(std::time::Instant::now() < deadline);
            app.finish_save(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(app.tabs.is_empty());
        assert_eq!(std::fs::read_to_string(path).unwrap(), "edited original");
        frame(&mut app, &ctx, vec![]);
    }

    #[test]
    fn sidebar_resizes_above_the_full_width_status_bar() {
        let ctx = Context::default();
        let settings = Settings {
            side_bar_visible: true,
            ..Settings::default()
        };
        let mut app = App::new(settings, &[], None, None);
        let directory = tempfile::tempdir().unwrap();
        let preferences = directory.path().join("Preferences.json");
        app.preferences_path = Some(preferences.clone());
        app.side_rows.push(SideRow {
            label: "long-file-name-".repeat(32),
            path: PathBuf::from("long-file-name"),
            root: 0,
            depth: 1,
            dir: false,
            open: false,
        });
        app.folders.push(PathBuf::from("."));
        frame(&mut app, &ctx, vec![]);
        let status = app.reg.status;
        assert_eq!(status.x_range(), egui::Rangef::new(0.0, 1000.0));
        assert_eq!(status.bottom(), 700.0);
        assert_eq!(app.reg.side.bottom(), status.top());
        assert_eq!(app.reg.side.width(), theme::SIDEBAR_DEFAULT_WIDTH);
        assert_eq!(app.reg.side.left(), theme::ACTIVITY_BAR_WIDTH);

        let grip = Pos2::new(app.reg.side.right() + 1.0, app.reg.side.center().y);
        let target = Pos2::new(app.reg.side.left() + 360.0, grip.y);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        let caret = app.tabs[app.cur].buf.head();
        frame(
            &mut app,
            &ctx,
            vec![Event::PointerMoved(grip), button(grip, true)],
        );
        frame(&mut app, &ctx, vec![Event::PointerMoved(target)]);
        assert!((app.reg.side.width() - 360.0).abs() <= 1.0);
        assert_eq!(app.reg.text.left(), app.reg.side.right());
        assert_eq!(app.tabs[app.cur].buf.head(), caret);
        frame(&mut app, &ctx, vec![button(target, false)]);
        let resized_width = app.reg.side.width();

        for visible in [false, true] {
            let toggle = ctx
                .read_response(Id::unique("axtext.status.sidebar"))
                .unwrap()
                .rect;
            assert!(status.contains_rect(toggle));
            assert!(toggle.right() < theme::ACTIVITY_BAR_WIDTH);
            let pos = toggle.center();
            frame(
                &mut app,
                &ctx,
                vec![Event::PointerMoved(pos), button(pos, true)],
            );
            frame(&mut app, &ctx, vec![button(pos, false)]);
            assert_eq!(app.side_open, visible);
            assert_eq!(app.reg.status, status);
            assert_eq!(app.tabs[app.cur].buf.head(), caret);
            let stored: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&preferences).unwrap()).unwrap();
            assert_eq!(stored["side_bar_visible"], visible);
        }
        assert_eq!(app.reg.side.width(), resized_width);
        app.run(Cmd::CloseAll, &ctx);
        frame(&mut app, &ctx, vec![]);
        assert!(app.tabs.is_empty());
        let pos = ctx
            .read_response(Id::unique("axtext.status.sidebar"))
            .unwrap()
            .rect
            .center();
        frame(
            &mut app,
            &ctx,
            vec![Event::PointerMoved(pos), button(pos, true)],
        );
        frame(&mut app, &ctx, vec![button(pos, false)]);
        assert!(!app.side_open);
        assert_eq!(app.reg.status, status);
    }

    #[test]
    fn sidebar_expands_children_in_place_and_opens_files() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let folder = root.join("src");
        let nested = folder.join("lib");
        let document = nested.join("text.rs");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(&document, "sample").unwrap();
        std::fs::write(root.join("README.md"), "readme").unwrap();
        let ctx = Context::default();
        let mut app = App::new(Settings::default(), &[], Some(root.to_path_buf()), None);

        app.side_click(1, &ctx);
        app.side_click(2, &ctx);
        let rows: Vec<_> = app
            .side_rows
            .iter()
            .map(|row| (row.label.as_str(), row.depth))
            .collect();
        assert_eq!(&rows[1..], [("src", 1), ("lib", 2), ("text.rs", 3), ("README.md", 1)]);

        app.side_click(3, &ctx);
        assert_eq!(app.buf().unwrap().path.as_deref(), Some(document.as_path()));
        assert_eq!(app.side_rows.len(), 5);
        assert_eq!(app.side_rows[3].path, document);

        app.side_click(1, &ctx);
        assert_eq!(app.side_rows.len(), 3);
        assert_eq!(app.side_rows[2].label, "README.md");
        assert_eq!(app.buf().unwrap().path.as_deref(), Some(document.as_path()));
    }

    #[test]
    fn split_panes_route_input_to_the_selected_file_in_both_directions() {
        let directory = tempfile::tempdir().unwrap();
        let left = directory.path().join("first.txt");
        let right = directory.path().join("second.txt");
        std::fs::write(&left, "first").unwrap();
        std::fs::write(&right, "second").unwrap();
        let ctx = Context::default();
        let mut app = App::new(Settings::default(), &[left, right], None, None);
        stability_tests::wait_for_files(&mut app, &ctx);
        app.run(Cmd::SplitRight, &ctx);
        frame(&mut app, &ctx, vec![]);
        let split = app.split.as_ref().unwrap();
        assert!(split.panes[0].bounds.right() < split.panes[1].bounds.left());
        assert!(split.panes.iter().all(|pane| pane.text.top() == pane.bounds.top()));
        assert_eq!(split.active, 1);
        frame(&mut app, &ctx, vec![Event::Text("R ".into())]);
        assert_eq!(app.tabs[1].buf.line_text(0), "R second");
        assert_eq!(app.tabs[0].buf.line_text(0), "first");

        app.run(Cmd::SplitDown, &ctx);
        frame(&mut app, &ctx, vec![]);
        let split = app.split.as_ref().unwrap();
        assert!(split.panes[0].bounds.bottom() < split.panes[1].bounds.top());
        assert!(split.panes.iter().all(|pane| pane.text.top() == pane.bounds.top()));
        let pos = split.panes[0].bounds.left_top() + egui::vec2(30.0, 10.0);
        frame(&mut app, &ctx, vec![
            Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE },
            Event::Text("L ".into()),
        ]);
        assert_eq!(app.tabs[0].buf.line_text(0), "L first");
        assert_eq!(app.tabs[1].buf.line_text(0), "R second");
        app.run(Cmd::CloseSplit, &ctx);
        assert!(app.split.is_none());
        assert_eq!(app.tabs.len(), 2);
    }

    #[test]
    fn ruler_toggle_persists_only_visibility() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("Preferences.json");
        let mut app = App::new(Settings::default(), &[], None, None);
        app.preferences_path = Some(path.clone());
        let ctx = Context::default();

        app.run(Cmd::ToggleRulers, &ctx);
        assert!(!app.settings.show_rulers);
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(saved, serde_json::json!({ "show_rulers": false }));
    }

    #[test]
    fn file_grammar_colors_the_editor_and_can_be_turned_off_per_tab() {
        let ctx = Context::default();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("sample.R");
        std::fs::write(&path, "# 中文\n\"open\n42\"").unwrap();
        let mut app = App::new(Settings::default(), &[path], None, None);
        app.grammars = Arc::new(crate::grammars::Catalog::load([
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("grammars"),
        ]));

        frame(&mut app, &ctx, vec![]);
        let tab = &app.tabs[0];
        assert_eq!(tab.grammar_scope(&app.grammars), Some("source.r"));
        let job = &tab.doc.galley(0).unwrap().job;
        assert_eq!(job.text, "# 中文");
        assert!(job.sections.iter().any(|section| section.format.color == app.pal.comment));
        let continued = &tab.doc.galley(2).unwrap().job;
        assert_eq!(continued.sections[0].format.color, app.pal.string);

        app.tabs[0].buf.set_single_caret(Pt::new(1, 0));
        app.tabs[0].buf.delete_forward(1.0);
        frame(&mut app, &ctx, vec![]);
        let edited = &app.tabs[0].doc.galley(2).unwrap().job;
        assert_eq!(edited.sections[0].format.color, app.pal.number);
        let revision = app.tabs[0].buf.revision();

        app.run(Cmd::SelectSyntax, &ctx);
        // Automatic and Plain Text are offered even when no grammars match the filename.
        app.overlay_activate(Some(1), &ctx);
        frame(&mut app, &ctx, vec![]);
        let job = &app.tabs[0].doc.galley(0).unwrap().job;
        assert!(job.sections.iter().all(|section| section.format.color == app.pal.foreground));
        assert_eq!(app.tabs[0].buf.revision(), revision);
    }

    #[test]
    fn changing_interface_language_refreshes_commands_without_editing_the_document() {
        use crate::i18n::{Language, Locale};

        let ctx = Context::default();
        let mut app = App::new(Settings::default(), &[], None, None);
        app.apply_language(Language::English);
        app.run(Cmd::SelectLanguage, &ctx);
        let choices = &app.overlay.as_ref().unwrap().candidates;
        assert_eq!(choices.get(0).unwrap().label, "Follow System");
        assert_eq!(choices.get(2).unwrap().cmd, Cmd::SetLanguage(Language::SimplifiedChinese));
        app.close_overlay(&ctx);
        let text = app.buf().unwrap().lines().clone();

        app.apply_language(Language::SimplifiedChinese);
        assert_eq!(app.locale, Locale::SimplifiedChinese);
        assert!(app.command_items(ctx.os()).iter().any(|item| item.label == "新建文件  ·  文件"));
        assert_eq!(app.buf().unwrap().lines(), &text);
        assert_eq!(app.locale.with("find-current", [("index", 1.into()), ("total", 2.into())]),
            "第 1 项，共 2 项");
    }

    #[test]
    fn command_palette_executes_once_and_returns_editing_focus() {
        let ctx = Context::default();
        let settings = Settings {
            interface_language: crate::i18n::Language::English,
            ..Settings::default()
        };
        let mut app = App::new(settings, &[], None, None);
        frame(&mut app, &ctx, vec![]);
        app.run(Cmd::SelectAll, &ctx);
        let original_text = app.buf().unwrap().lines().clone();
        frame(
            &mut app,
            &ctx,
            vec![key(Key::P, Modifiers::SHIFT | Modifiers::COMMAND)],
        );
        assert!(app.overlay.is_some());
        frame(&mut app, &ctx, vec![Event::Cut]);
        assert_eq!(app.buf().unwrap().lines(), &original_text);
        frame(
            &mut app,
            &ctx,
            vec![
                Event::Text("New File".to_owned()),
                key(Key::Enter, Modifiers::NONE),
            ],
        );
        assert!(app.overlay.is_none());
        assert_eq!(app.tabs.len(), 2);
        assert!(app.edit_focus);
        frame(
            &mut app,
            &ctx,
            vec![Event::Text("typed in editor".to_owned())],
        );
        assert_eq!(app.buf().unwrap().line_text(0), "typed in editor");
    }

    #[test]
    fn closing_an_inactive_tab_keeps_the_active_buffer() {
        let ctx = Context::default();
        let mut app = App::new(Settings::default(), &[], None, None);
        app.run(Cmd::New, &ctx);
        let inactive_id = app.tabs[0].id;
        let active_id = app.tabs[1].id;
        frame(&mut app, &ctx, vec![]);
        let pos = ctx
            .read_response(
                Id::unique("axtext.tabs")
                    .with(("tab", inactive_id))
                    .with("close"),
            )
            .expect("inactive tab close control")
            .rect
            .center();
        for pressed in [true, false] {
            frame(
                &mut app,
                &ctx,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tabs[app.cur].id, active_id);
    }

    #[test]
    fn dirty_close_waits_for_a_successful_save_or_discard() {
        let ctx = Context::default();
        let paths = tempfile::tempdir().unwrap();
        let mut app = App::new(Settings::default(), &[], None, None);
        app.run(Cmd::New, &ctx);
        let tab = app.tabs[app.cur].id;
        app.tabs[app.cur].buf.insert("unsaved", 0.0);
        app.run(Cmd::Close, &ctx);
        assert!(matches!(app.file_dialog(), Some(FileDialog::Close(target)) if target.id == tab));
        frame(&mut app, &ctx, vec![]);
        frame(&mut app, &ctx, vec![key(Key::Escape, Modifiers::NONE)]);
        assert!(app.file_dialog().is_none());
        assert!(app.buf().unwrap().dirty);
        app.run(Cmd::Close, &ctx);
        app.finish_close(false, &ctx);
        app.finish_save_dialog(Some(paths.path().join("missing/file.txt")), &ctx);
        assert!(matches!(app.file_dialog(), Some(FileDialog::Close(_))));
        assert!(app.buf().unwrap().path.is_none());
        assert_eq!(app.buf().unwrap().line_text(0), "unsaved");

        app.finish_close(false, &ctx);
        let saved = paths.path().join("saved.txt");
        app.finish_save_dialog(Some(saved.clone()), &ctx);
        assert!(app.file_dialog().is_none());
        assert!(app.tabs.iter().all(|item| item.id != tab));
        assert_eq!(std::fs::read_to_string(saved).unwrap(), "unsaved");

        app.run(Cmd::New, &ctx);
        app.tabs[app.cur].buf.insert("discard", 0.0);
        app.run(Cmd::Close, &ctx);
        app.finish_close(true, &ctx);
        assert_eq!(app.tabs.len(), 1);
    }

    #[test]
    fn external_content_requires_confirmation_before_overwrite() {
        let ctx = Context::default();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("sample.txt");
        std::fs::write(&path, "original").unwrap();
        let mut app = App::new(Settings::default(), &[path.clone()], None, None);
        app.tabs[0].buf.insert("edit ", 10.0);
        std::fs::write(&path, "externally modified").unwrap();
        app.check_current_file(&ctx);
        assert!(app.tabs[0].external_change);
        app.run(Cmd::Save, &ctx);
        assert!(matches!(
            app.file_dialog(),
            Some(FileDialog::Conflict { .. })
        ));
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "externally modified"
        );
        std::fs::write(&path, "a second external version").unwrap();
        app.confirm_write(&ctx);
        assert!(app.buf().unwrap().dirty);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "a second external version"
        );
        app.run(Cmd::Save, &ctx);
        app.confirm_write(&ctx);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "edit original");
    }

    #[test]
    fn search_validates_the_document_and_groups_replacements() {
        let ctx = Context::default();
        let settings = Settings::default();
        let mut app = App::new(settings.clone(), &[], None, None);
        app.tabs[0].replace_buffer(Buffer::from_text("head\none one one", &settings), None);
        app.tabs[0].buf.set_single_caret(Pt::new(1, 4));
        app.find_text = "one".into();
        app.replace_text = "two".into();
        app.run(Cmd::FindPrev, &ctx);
        assert_eq!(app.buf().unwrap().regions()[0].range().start, Pt::new(1, 0));
        assert_eq!(app.search.matches.as_ref().unwrap().items.len(), 3);
        app.run(Cmd::ReplaceAll, &ctx);
        assert_eq!(app.buf().unwrap().line_text(1), "two two two");
        app.run(Cmd::Undo, &ctx);
        assert_eq!(app.buf().unwrap().line_text(1), "one one one");

        app.run_find(&ctx);
        app.run(Cmd::New, &ctx);
        app.tabs[app.cur].buf.insert("unchanged", 0.0);
        app.run(Cmd::ReplaceCurrent, &ctx);
        assert_eq!(app.buf().unwrap().line_text(0), "unchanged");
    }

    #[test]
    fn platform_shortcuts_and_ime_commit_use_the_editor() {
        let ctx = Context::default();
        ctx.set_os(egui::os::OperatingSystem::Windows);
        let mut app = App::new(Settings::default(), &[], None, None);
        app.run(Cmd::New, &ctx);
        frame(&mut app, &ctx, vec![Event::Text("first\nlast".to_owned())]);
        frame(
            &mut app,
            &ctx,
            vec![key(Key::Home, Modifiers::CTRL | Modifiers::COMMAND)],
        );
        assert_eq!(app.buf().unwrap().head(), Pt::default());
        frame(
            &mut app,
            &ctx,
            vec![Event::Ime(egui::ImeEvent::Preedit {
                text: "han".to_owned(),
                active_range_chars: None,
            })],
        );
        assert_eq!(app.preedit, "han");
        frame(
            &mut app,
            &ctx,
            vec![Event::Ime(egui::ImeEvent::Commit("汉字".to_owned()))],
        );
        assert_eq!(app.buf().unwrap().line_text(0), "汉字first");
        assert!(app.preedit.is_empty());
        app.run(Cmd::Undo, &ctx);
        assert_eq!(app.buf().unwrap().line_text(0), "first");
    }

    #[test]
    fn macos_direct_ime_commits_reach_the_focused_text_target() {
        let ctx = Context::default();
        ctx.set_os(egui::os::OperatingSystem::Mac);
        let mut app = App::new(Settings::default(), &[], None, None);
        app.run(Cmd::New, &ctx);
        let direct_commit = |text: &str| {
            vec![
                Event::Ime(egui::ImeEvent::Preedit {
                    text: text.into(),
                    active_range_chars: Some(0..0),
                }),
                Event::Ime(egui::ImeEvent::Preedit {
                    text: String::new(),
                    active_range_chars: None,
                }),
                Event::Ime(egui::ImeEvent::Commit(text.into())),
            ]
        };

        frame(&mut app, &ctx, vec![Event::Text("prefix".into())]);
        for punctuation in ["，", "。"] {
            frame(&mut app, &ctx, direct_commit(punctuation));
        }
        assert_eq!(app.buf().unwrap().line_text(0), "prefix，。");
        app.run(Cmd::Undo, &ctx);
        assert_eq!(app.buf().unwrap().line_text(0), "prefix，");
        app.run(Cmd::Redo, &ctx);
        assert_eq!(app.buf().unwrap().line_text(0), "prefix，。");

        app.run(Cmd::Find, &ctx);
        frame(&mut app, &ctx, vec![]);
        for punctuation in ["，", "。"] {
            frame(&mut app, &ctx, direct_commit(punctuation));
        }
        assert_eq!(app.find_text, "，。");
        assert_eq!(app.buf().unwrap().line_text(0), "prefix，。");
    }

    #[test]
    fn composition_does_not_follow_the_user_to_another_tab() {
        let ctx = Context::default();
        let mut app = App::new(Settings::default(), &[], None, None);
        app.run(Cmd::New, &ctx);
        let preedit = |text: &str| Event::Ime(egui::ImeEvent::Preedit {
            text: text.to_owned(), active_range_chars: None,
        });
        frame(&mut app, &ctx, vec![preedit("han")]);
        frame(&mut app, &ctx, vec![
            key(Key::Tab, Modifiers::CTRL),
            Event::Ime(egui::ImeEvent::Commit("汉".to_owned())),
        ]);
        assert!(app.preedit.is_empty());
        assert!(!app.tabs[0].buf.dirty);
        assert!(!app.tabs[1].buf.dirty);
        app.run(Cmd::NextFile, &ctx);
        frame(&mut app, &ctx, vec![preedit("zi"), preedit(""),
            Event::Ime(egui::ImeEvent::Commit("字".to_owned()))]);
        assert_eq!(app.buf().unwrap().line_text(0), "字");
        app.run(Cmd::Undo, &ctx);
        assert!(app.buf().unwrap().is_empty_file());
    }

    #[test]
    fn accessible_document_exposes_graphemes_and_accepts_current_selection() {
        use egui::accesskit::{Action, ActionData, ActionRequest, Role, TextPosition, TextSelection, TreeId};
        let settings = Settings::default();
        let mut app = App::new(settings.clone(), &[], None, None);
        app.tabs[0].replace_buffer(Buffer::from_text("a\t汉e\u{301}\n👩‍🔬", &settings), None);
        let ctx = Context::default();
        ctx.enable_accesskit();
        app.focus_editor(&ctx);
        let mut output = ctx.run_ui(RawInput::default(), |ui| view::paint(&mut app, ui));
        let tree = output.platform_output.accesskit_update.take().unwrap();
        output.drop_without_applying_deltas();
        let editor_id = edit_id().accesskit_id();
        let editor = tree.nodes.iter().find(|(id, _)| *id == editor_id).unwrap();
        assert_eq!(editor.1.role(), Role::MultilineTextInput);
        let first = tree.nodes.iter().find(|(_, node)| node.value() == Some("a\t汉e\u{301}\n")).unwrap();
        let second = tree.nodes.iter().find(|(_, node)| node.value() == Some("👩‍🔬")).unwrap();
        assert_eq!(first.1.character_lengths(), [1, 1, 3, 3, 1]);
        assert_eq!(second.1.character_lengths(), [11]);
        let descendants = |node: &egui::accesskit::Node| {
            let mut visited = Vec::new();
            let mut pending = node.children().to_vec();
            while let Some(id) = pending.pop() {
                visited.push(id);
                if let Some((_, child)) = tree.nodes.iter().find(|(candidate, _)| *candidate == id) {
                    pending.extend_from_slice(child.children());
                }
            }
            visited
        };
        let descendants = descendants(&editor.1);
        assert!(descendants.contains(&first.0));
        assert!(descendants.contains(&second.0));

        let select = Event::AccessKitActionRequest(ActionRequest {
            action: Action::SetTextSelection,
            target_node: editor_id,
            target_tree: TreeId::ROOT,
            data: Some(ActionData::SetTextSelection(TextSelection {
                anchor: TextPosition { node: first.0, character_index: 2 },
                focus: TextPosition { node: second.0, character_index: 1 },
            })),
        });
        frame(&mut app, &ctx, vec![select.clone()]);
        assert_eq!(app.buf().unwrap().selection_text(), "汉e\u{301}\n👩‍🔬");
        app.run(Cmd::New, &ctx);
        frame(&mut app, &ctx, vec![select]);
        assert_eq!(app.buf().unwrap().regions(), [Region::caret(Pt::default())]);
    }

    #[test]
    fn stationary_controls_keep_plain_input_out_of_the_document() {
        let ctx = Context::default();
        let mut app = App::new(Settings::default(), &[], None, None);
        app.started = true;
        app.run(Cmd::New, &ctx);
        let control = Id::unique("test.accessible_control");
        ctx.memory_mut(|memory| memory.request_focus(control));
        let input = RawInput {
            events: vec![Event::Text("misrouted".to_owned()), key(Key::Tab, Modifiers::NONE)],
            ..Default::default()
        };
        ctx.run_ui(input, |ui| {
            ui.interact(ui.max_rect(), control, egui::Sense::focusable_noninteractive());
            app.process_input(&ctx);
        }).drop_without_applying_deltas();
        assert!(app.buf().unwrap().is_empty_file());
        assert!(!app.buf().unwrap().dirty);
    }

    #[test]
    fn text_before_new_tab_in_the_same_frame_stays_in_the_old_tab() {
        let ctx = Context::default();
        let mut app = App::new(Settings::default(), &[], None, None);
        app.run(Cmd::New, &ctx);
        let index = app.cur;
        frame(
            &mut app,
            &ctx,
            vec![
                Event::Text("original tab".to_owned()),
                key(Key::N, Modifiers::COMMAND),
            ],
        );
        assert_eq!(app.tabs[index].buf.line_text(0), "original tab");
        assert!(app.buf().unwrap().is_empty_file());
    }

    #[test]
    fn find_field_receives_text_and_save_as_does_not_open_an_inline_prompt() {
        let ctx = Context::default();
        let settings = Settings::default();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("save.txt");
        let mut app = App::new(settings.clone(), &[], None, None);
        app.tabs[0].replace_buffer(Buffer::from_text("one\nneedle\n", &settings), None);
        frame(&mut app, &ctx, vec![key(Key::F, Modifiers::COMMAND)]);
        frame(&mut app, &ctx, vec![Event::Text("needle".to_owned())]);
        assert_eq!(app.find_text, "needle");
        assert_eq!(app.search.matches.as_ref().unwrap().items.len(), 1);
        assert_eq!(app.buf().unwrap().line_text(0), "one");
        app.run(Cmd::HidePanel, &ctx);
        assert!(app.search.matches.is_none() && app.search.key.is_none());
        app.run(Cmd::SaveAs, &ctx);
        assert!(app.prompt == Prompt::None);
        assert!(app.file_modal_visible());
        assert!(!app.panel_open);
        app.finish_save_dialog(Some(path.clone()), &ctx);
        assert_eq!(std::fs::read_to_string(path).unwrap(), "one\nneedle\n");
    }

    #[test]
    fn find_enter_keeps_focus_and_escape_returns_to_the_document() {
        let ctx = Context::default();
        let settings = Settings::default();
        let mut app = App::new(settings.clone(), &[], None, None);
        app.started = true;
        app.tabs[0].replace_buffer(Buffer::from_text("one\nneedle\nneedle", &settings), None);
        app.focus_editor(&ctx);
        frame(&mut app, &ctx, vec![key(Key::F, Modifiers::COMMAND)]);
        frame(&mut app, &ctx, vec![Event::Text("needle".to_owned())]);

        assert_eq!(app.buf().unwrap().regions()[0].range().start.line, 1);
        assert_eq!(app.search.index, Some(0));
        for line in [2, 1, 2] {
            frame(
                &mut app,
                &ctx,
                vec![
                    key(Key::Enter, Modifiers::NONE),
                    Event::Key {
                        key: Key::Enter,
                        physical_key: None,
                        pressed: false,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
            assert_eq!(app.buf().unwrap().regions()[0].range().start.line, line);
            assert_eq!(app.focused_field(&ctx), Some(find_id()));
        }

        frame(
            &mut app,
            &ctx,
            vec![
                key(Key::Escape, Modifiers::NONE),
                Event::Text("edited".to_owned()),
            ],
        );
        assert!(!app.panel_open);
        assert_eq!(app.buf().unwrap().line_text(2), "edited");
    }

    #[test]
    fn reopening_find_selects_the_query_and_can_seed_from_document_selection() {
        let ctx = Context::default();
        let settings = Settings::default();
        let mut app = App::new(settings.clone(), &[], None, None);
        app.tabs[0].replace_buffer(Buffer::from_text("apple pear pear", &settings), None);
        app.find_text = "apple".to_owned();
        app.tabs[0]
            .buf
            .set_regions(vec![Region::sel(Pt::new(0, 6), Pt::new(0, 10))]);
        app.focus_editor(&ctx);
        frame(&mut app, &ctx, vec![key(Key::F, Modifiers::COMMAND)]);
        assert_eq!(app.find_text, "pear");
        frame(&mut app, &ctx, vec![Event::Text("apple".to_owned())]);
        assert_eq!(app.find_text, "apple");
        assert_eq!(app.buf().unwrap().selection_text(), "apple");
    }

    #[test]
    fn replace_enter_uses_the_new_field_text_and_advances_to_the_next_match() {
        let ctx = Context::default();
        let settings = Settings::default();
        let mut app = App::new(settings.clone(), &[], None, None);
        app.tabs[0].replace_buffer(Buffer::from_text("one one one", &settings), None);
        app.find_text = "one".to_owned();
        app.run(Cmd::Replace, &ctx);
        frame(&mut app, &ctx, vec![]);
        frame(&mut app, &ctx, tap_tab(Modifiers::NONE));
        assert_eq!(app.focused_field(&ctx), Some(replace_id()));
        frame(
            &mut app,
            &ctx,
            vec![
                Event::Text("one!".to_owned()),
                key(Key::Enter, Modifiers::NONE),
            ],
        );
        assert_eq!(app.buf().unwrap().line_text(0), "one! one one");
        assert_eq!(app.buf().unwrap().regions()[0].range().start, Pt::new(0, 5));
        assert_eq!(app.focused_field(&ctx), Some(replace_id()));
        frame(&mut app, &ctx, tap_tab(Modifiers::SHIFT));
        assert_eq!(app.focused_field(&ctx), Some(find_id()));
        app.run(Cmd::Undo, &ctx);
        assert_eq!(app.buf().unwrap().line_text(0), "one one one");
    }

    #[test]
    fn a_search_hit_inside_a_fold_reveals_its_document_line() {
        let ctx = Context::default();
        let settings = Settings::default();
        let mut app = App::new(settings.clone(), &[], None, None);
        let buffer = Buffer::from_text("fn main() {\n    marker();\n}\nnext();\n", &settings);
        app.tabs[0].replace_buffer(buffer, None);
        app.tabs[0].buf.lang = crate::syntax::Lang::Rust;
        app.run(Cmd::FoldAt(0), &ctx);
        frame(&mut app, &ctx, vec![]);
        assert_eq!(app.tabs[0].folds, [1..3]);
        assert_eq!(app.tabs[0].doc.next_visible(0, 1), 3);
        app.find_text = "marker".to_owned();
        app.run(Cmd::FindNext, &ctx);
        assert_eq!(app.buf().unwrap().head().line, 1);
        assert!(app.tabs[0].folds.is_empty());
    }

    #[test]
    fn reload_rejects_previous_accesskit_selection() {
        use egui::accesskit::{
            Action, ActionData, ActionRequest, TextPosition, TextSelection, TreeId,
        };
        let ctx = Context::default();
        ctx.enable_accesskit();
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("document.txt");
        std::fs::write(&path, "old text").unwrap();
        let mut app = App::new(Settings::default(), std::slice::from_ref(&path), None, None);
        app.focus_editor(&ctx);
        let mut output = ctx.run_ui(RawInput::default(), |ui| view::paint(&mut app, ui));
        let tree = output.platform_output.accesskit_update.take().unwrap();
        output.drop_without_applying_deltas();
        let old_node = tree
            .nodes
            .iter()
            .find(|(_, node)| node.value() == Some("old text"))
            .unwrap()
            .0;

        let original_version = app.tabs[0].document_version();
        std::fs::write(&path, "new text").unwrap();
        app.run(Cmd::Reload, &ctx);
        assert_ne!(app.tabs[0].document_version(), original_version);
        assert_eq!(app.buf().unwrap().line_text(0), "new text");
        frame(&mut app, &ctx, vec![]);
        let select = Event::AccessKitActionRequest(ActionRequest {
            action: Action::SetTextSelection,
            target_node: edit_id().accesskit_id(),
            target_tree: TreeId::ROOT,
            data: Some(ActionData::SetTextSelection(TextSelection {
                anchor: TextPosition {
                    node: old_node,
                    character_index: 0,
                },
                focus: TextPosition {
                    node: old_node,
                    character_index: 3,
                },
            })),
        });
        frame(&mut app, &ctx, vec![select]);
        assert_eq!(app.buf().unwrap().selection_text(), "");
    }

    #[test]
    fn background_save_commits_the_tab_that_started_it() {
        let ctx = Context::default();
        let settings = Settings::default();
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("first.txt");
        std::fs::write(&path, "first").unwrap();
        let mut app = App::new(settings, &[path.clone()], None, None);
        app.tabs[0].buf.background_save = true;
        app.tabs[0].buf.insert("new ", 0.0);
        app.run(Cmd::Save, &ctx);
        assert!(app.tabs[0].saving && app.tabs[0].buf.dirty);
        app.run(Cmd::New, &ctx);
        app.tabs[app.cur].buf.insert("second", 0.0);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while app.is_saving() && std::time::Instant::now() < deadline {
            app.finish_save(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(!app.is_saving());
        assert!(!app.tabs[0].buf.dirty);
        assert_eq!(app.buf().unwrap().line_text(0), "second");
        assert_eq!(std::fs::read_to_string(path).unwrap(), "new first");
    }
}
