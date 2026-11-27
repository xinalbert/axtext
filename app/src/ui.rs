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

use crate::buffer::{Buffer, Pt, Region};
use crate::cmd::{Cmd, Intent, Item, Overlay, PanelKind};
use crate::prefs::Settings;
use crate::theme::{self, Palette, Scheme};
use crate::{paint, session, view};
use egui::{Color32, FontData, FontDefinitions, FontId, Id, Modifiers, Pos2, Rect};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

// ---------------------------------------------------------------- screenshot

/// Screenshot mode: after a few painted frames the GL backend is asked for the
/// window's own pixels; they land in `done`, `main` writes the PNG. This is
/// eframe's real read-back path, so the picture proves what was drawn.
pub struct Shot {
    pub path: PathBuf,
    pub frames: usize,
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

// TAB_H and the caret blink period are measured (MECHANICS.md §1, §4). The
// sizes marked "estimated" there are the ones this rebuild picked.
pub const TAB_H: f32 = theme::TAB_BAR_H; // 34, measured
pub const STATUS_H: f32 = 27.0; // estimated
pub const PANEL_H: f32 = 120.0; // estimated
pub const SIDE_W: f32 = 240.0; // estimated
pub const MINIMAP_W: f32 = 90.0; // estimated
pub const OVERLAY_W: f32 = 600.0; // estimated
pub const BLINK_PERIOD: f64 = 1.06; // measured
pub const OVERLAY_ROWS: usize = 12; // estimated
pub const GUTTER_PAD: f32 = 12.0; // estimated
pub const TEXT_PAD: f32 = 6.0; // estimated
pub const PAGE_ROWS: usize = 18; // estimated

pub fn edit_id() -> Id {
    Id::new("axtext_editor")
}
pub fn find_id() -> Id {
    Id::new("find_field")
}
pub fn replace_id() -> Id {
    Id::new("replace_field")
}
pub fn overlay_id() -> Id {
    Id::new("overlay_field")
}
pub fn prompt_id() -> Id {
    Id::new("prompt_field")
}
pub fn console_id() -> Id {
    Id::new("console_field")
}

/// All of our text fields, so focus can be checked in one pass.
fn field_ids() -> [Id; 5] {
    [overlay_id(), prompt_id(), console_id(), find_id(), replace_id()]
}

/// One tab: a text buffer plus the wrap/layout cache that belongs to it.
pub struct Tab {
    pub buf: Buffer,
    pub doc: paint::Doc,
}

/// What the panel's one-line prompt means right now, if any.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Prompt {
    None,
    GotoLine,
    SaveAs,
}

/// One row of the side bar's folder listing.
#[derive(Clone)]
pub struct SideRow {
    pub label: String,
    pub path: Option<PathBuf>,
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
        }
    }
}

pub struct App {
    /// False until the first frame has run (fonts need it).
    started: bool,
    pub settings: Settings,
    pub pal: Palette,
    pub tabs: Vec<Tab>,
    pub cur: usize,
    pub folder: Option<PathBuf>,
    pub recent: Vec<PathBuf>,
    pub side_open: bool,
    pub side_rows: Vec<SideRow>,
    pub side_open_dirs: std::collections::HashSet<PathBuf>,
    pub side_scroll: f32,
    pub panel_open: bool,
    pub panel: PanelKind,
    pub prompt: Prompt,
    pub prompt_text: String,
    pub overlay: Option<Overlay>,
    pub overlay_all: Vec<Item>,
    pub overlay_rows: usize,
    pub overlay_scroll: usize,
    pub find_text: String,
    pub replace_text: String,
    pub find_case: bool,
    pub find_word: bool,
    pub preserve_case: bool,
    pub results: Vec<Region>,
    pub result_index: usize,
    pub console_lines: Vec<String>,
    pub console_text: String,
    pub chord: Option<egui::Key>,
    pub drag_base: Option<Pt>,
    pub dragging: bool,
    pub glyph_w: f32,
    pub row_h: f32,
    pub font_id: FontId,
    pub ui_font: FontId,
    pub ui_font_sm: FontId,
    pub status: String,
    pub status_until: f64,
    pub shot: Option<Arc<Shot>>,
    pub shot_sent: bool,
    pub shot_wait: usize,
    pub frames: usize,
    pub time: f64,
    pub caret_on: bool,
    pub layout_dirty: bool,
    pub reg: Reg,
    pub doc_height: f32,
    pub wrap_width: f32,
    pub last_save: f64,
    pub intents: Vec<Intent>,
    pub cmds: Vec<Cmd>,
    click_time: f64,
    click_count: u8,
    click_line: usize,
    blink_last: usize,
    shot_at: Option<usize>,
    pub edit_focus: bool,
}

impl App {
    pub fn new(
        settings: Settings,
        files: &[PathBuf],
        folder: Option<PathBuf>,
        shot: Option<Arc<Shot>>,
    ) -> Self {
        let pal = Palette::new(scheme_for(&settings));
        let mut tabs: Vec<Tab> = Vec::new();
        for f in files {
            if f.is_dir() {
                continue;
            }
            match Buffer::from_file(f, &settings) {
                Ok(buf) => tabs.push(Tab {
                    buf,
                    doc: paint::new_doc(),
                }),
                Err(e) => eprintln!("could not open {}: {e}", f.display()),
            }
        }
        if tabs.is_empty() {
            tabs.push(Tab {
                buf: Buffer::from_text(SAMPLE, &settings),
                doc: paint::new_doc(),
            });
        }
        let recent: Vec<PathBuf> = tabs.iter().filter_map(|t| t.buf.path.clone()).collect();
        let side_open = folder.is_some() || settings.side_bar_visible;
        let side_open_dirs: std::collections::HashSet<PathBuf> =
            folder.iter().cloned().collect();
        let panel_open = settings.panel_visible;
        let font_id = FontId::new(settings.font_size, egui::FontFamily::Monospace);
        let mut app = App {
            settings,
            pal,
            tabs,
            cur: 0,
            folder,
            recent,
            side_open,
            side_open_dirs,
            side_rows: Vec::new(),
            side_scroll: 0.0,
            panel_open,
            panel: PanelKind::Find,
            prompt: Prompt::None,
            prompt_text: String::new(),
            overlay: None,
            overlay_all: Vec::new(),
            overlay_rows: OVERLAY_ROWS,
            overlay_scroll: 0,
            find_text: String::new(),
            replace_text: String::new(),
            find_case: false,
            find_word: false,
            preserve_case: true,
            results: Vec::new(),
            result_index: 0,
            console_lines: vec![
                "axtext — ⌘⇧P lists every command this build implements".to_string(),
                "⌘P goes to a file, ⌘R to a symbol, ⌃G to a line, ⌃` to here".to_string(),
            ],
            console_text: String::new(),
            chord: None,
            drag_base: None,
            dragging: false,
            glyph_w: 7.2,
            row_h: 18.0,
            font_id,
            ui_font: FontId::new(theme::UI_FONT, egui::FontFamily::Proportional),
            ui_font_sm: FontId::new(theme::UI_FONT_SM, egui::FontFamily::Proportional),
            status: String::new(),
            status_until: 0.0,
            shot,
            shot_sent: false,
            shot_wait: 0,
            frames: 0,
            time: 0.0,
            caret_on: true,
            layout_dirty: true,
            reg: Reg::default(),
            doc_height: 0.0,
            wrap_width: 0.0,
            last_save: 0.0,
            intents: Vec::new(),
            cmds: Vec::new(),
            click_time: 0.0,
            click_count: 0,
            click_line: 0,
            blink_last: 0,
            shot_at: None,
            edit_focus: true,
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
        self.started = false;
        self
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn save(&mut self, _storage: &mut dyn eframe::Storage) {
        self.save_state();
    }

    pub fn on_exit(&mut self) {
        self.save_state();
    }

    pub fn save_state(&mut self) {
        if let Some(path) = session::session_dir() {
            let folders: Vec<PathBuf> = self.folder.clone().into_iter().collect();
            let files: Vec<PathBuf> =
                self.tabs.iter().filter_map(|t| t.buf.path.clone()).collect();
            session::save_session(&path, &folders, &files, &self.settings);
        }
        if let Ok(dir) = std::env::current_dir() {
            self.settings.save_to_disk(&dir);
        }
        self.last_save = self.time;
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

    pub fn log_line(&mut self, text: &str) {
        self.console_lines.push(text.to_string());
        if self.console_lines.len() > 400 {
            self.console_lines.remove(0);
        }
    }

    pub fn focus(&mut self, ctx: &egui::Context, id: Id) {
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
        self.focus(ctx, edit_id());
    }

    /// Which of our text fields owns the keyboard right now (`None` = the text
    /// area, which is not an egui widget).
    pub fn focused_field(&self, ctx: &egui::Context) -> Option<Id> {
        ctx.memory(|m| {
            let f = m.focused();
            for id in [overlay_id(), prompt_id(), console_id(), find_id(), replace_id()] {
                if f == Some(id) {
                    return Some(id);
                }
            }
            None
        })
    }

    pub fn caret_color(&self) -> Color32 {
        if self.caret_on {
            self.pal.caret
        } else {
            self.pal.caret.linear_multiply(0.35)
        }
    }

    // ------------------------------------------------------------------ input

    /// Turn everything egui reported since the last frame into commands.
    pub fn collect(&mut self, ctx: &egui::Context) {
        self.intents.clear();
        self.cmds.clear();
        let (events, time) = ctx.input(|i| (i.raw.events.clone(), i.time));
        self.time = time;

        // The caret fades over about a second, then returns (caret_style "smooth").
        let phase = (time % BLINK_PERIOD) / BLINK_PERIOD;
        let on = phase < 0.62;
        if on != self.caret_on && self.frames.saturating_sub(self.blink_last) > 2 {
            self.caret_on = on;
            self.blink_last = self.frames;
            ctx.request_repaint();
        }

        for ev in events {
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
                    if self.focused_field(ctx).is_none() {
                        for ch in t.chars() {
                            if ch == '\t' {
                                self.cmds.push(Cmd::Indent);
                            } else if ch == '\n' || ch == '\r' {
                                self.cmds.push(Cmd::AddLineBelow);
                            } else if !ch.is_control() {
                                self.intents.push(Intent::Insert(ch.to_string()));
                            }
                        }
                    }
                }
                egui::Event::Copy => self.cmds.push(Cmd::Copy),
                egui::Event::Cut => self.cmds.push(Cmd::Cut),
                egui::Event::Paste(t) => {
                    if self.focused_field(ctx).is_none() {
                        self.cmds.push(Cmd::Paste(t));
                    }
                }
                egui::Event::PointerButton {
                    pos,
                    pressed,
                    button,
                    ..
                } => self.on_pointer_button(pos, pressed, button, time),
                egui::Event::PointerMoved(pos) => {
                    if self.dragging && self.reg.text.contains(pos) {
                        if let Some(p) = self.pt_at(pos) {
                            self.intents.push(Intent::DragTo(p));
                        }
                    }
                }
                egui::Event::MouseWheel { unit, delta, .. } => {
                    if self.reg.text.height() < 1.0 {
                        continue;
                    }
                    let scale = match unit {
                        egui::MouseWheelUnit::Point => 1.0,
                        egui::MouseWheelUnit::Line => 3.0,
                        egui::MouseWheelUnit::Page => PAGE_ROWS as f32,
                    };
                    let speed = if self.settings.scroll_speed > 0.0 {
                        self.settings.scroll_speed
                    } else {
                        1.0
                    };
                    self.intents
                        .push(Intent::Wheel(delta.y * scale * self.row_h * speed));
                    self.intents
                        .push(Intent::WheelH(delta.x * scale * self.glyph_w * 3.0));
                }
                _ => {}
            }
        }
    }

    /// Clicks and drags inside the text area. A second click selects the word,
    /// a third the whole line — the same escalation the original uses.
    fn on_pointer_button(
        &mut self,
        pos: Pos2,
        pressed: bool,
        button: egui::PointerButton,
        time: f64,
    ) {
        if self.reg.minimap.contains(pos) {
            if pressed {
                let frac = (pos.y - self.reg.minimap.min.y) / self.reg.minimap.height().max(1.0);
                self.intents.push(Intent::MinimapClick(frac));
            }
            return;
        }
        if button != egui::PointerButton::Primary || !self.reg.text.contains(pos) {
            return;
        }
        if !pressed {
            if self.dragging {
                self.dragging = false;
                if let Some(p) = self.pt_at(pos) {
                    self.intents.push(Intent::DragTo(p));
                }
            }
            return;
        }
        let Some(p) = self.pt_at(pos) else {
            return;
        };
        self.dragging = true;
        self.drag_base = Some(p);
        self.intents.push(Intent::BeginDrag(p));
        let again = (time - self.click_time) < theme::CLICK_SPACING as f64 / 20.0 * 0.45
            && p.line == self.click_line;
        self.click_count = if again { self.click_count % 3 + 1 } else { 1 };
        self.click_time = time;
        self.click_line = p.line;
        match self.click_count {
            2 => {
                if let Some(w) = self.buf().and_then(|b| b.word_at(p)) {
                    self.drag_base = Some(w.start);
                    self.intents.push(Intent::MoveCaret(w.end, true));
                }
            }
            3 => {
                let start = Pt::new(p.line, 0);
                let stop = self
                    .buf()
                    .map(|b| Pt::new(p.line, b.line_len(p.line)))
                    .unwrap_or(start);
                self.drag_base = Some(start);
                self.intents.push(Intent::MoveCaret(stop, true));
            }
            _ => {}
        }
        self.edit_focus = true;
    }

    /// A pixel position inside the text area as a buffer position.
    pub fn pt_at(&self, pos: Pos2) -> Option<Pt> {
        let t = self.tabs.get(self.cur)?;
        let b = &t.buf;
        let y = pos.y - self.reg.text.min.y + b.scroll_y;
        let line = t.doc.line_at_y(y);
        let g = t.doc.galley(line)?;
        let dx = pos.x - self.reg.text.min.x + b.scroll_x;
        let dy = (y - t.doc.y_of(line)).max(0.0);
        Some(paint::pt_in_line(g, dx, dy, line))
    }

    fn on_key(&mut self, key: egui::Key, m: &Modifiers, ctx: &egui::Context) {
        use Cmd::*;
        let field = self.focused_field(ctx);

        // 1. The goto / command overlay: arrows, Enter, Escape.
        if self.overlay.is_some() && field == Some(overlay_id()) {
            match key {
                egui::Key::ArrowDown => self.overlay_move(1),
                egui::Key::ArrowUp => self.overlay_move(-1),
                egui::Key::Enter => self.overlay_activate(ctx),
                egui::Key::Escape => self.close_overlay(ctx),
                egui::Key::Tab if m.shift => self.overlay_move(-1),
                egui::Key::Tab => self.overlay_move(1),
                egui::Key::PageDown => self.overlay_move(self.overlay_rows as i32),
                egui::Key::PageUp => self.overlay_move(-(self.overlay_rows as i32)),
                _ => {}
            }
            ctx.request_repaint();
            return;
        }

        // 2. A one-line prompt in the panel (go to line, save as, console).
        if field == Some(prompt_id()) {
            match key {
                egui::Key::Enter => self.prompt_submit(ctx),
                egui::Key::Escape => self.cmds.push(HidePanel),
                _ => {}
            }
            return;
        }
        if field == Some(console_id()) {
            match key {
                egui::Key::Enter => self.console_submit(ctx),
                egui::Key::Escape => self.cmds.push(HidePanel),
                _ => {}
            }
            return;
        }

        // 3. The find / replace fields. Enter finds forward, ⇧Enter back.
        if self.panel_open && (field == Some(find_id()) || field == Some(replace_id())) {
            match (m.command, m.shift, m.alt, key) {
                (false, false, _, egui::Key::Enter) => self.cmds.push(FindNext),
                (false, true, _, egui::Key::Enter) => self.cmds.push(FindPrev),
                (false, false, _, egui::Key::Escape) => self.cmds.push(HidePanel),
                (true, false, _, egui::Key::G) => self.cmds.push(FindNext),
                (true, true, _, egui::Key::G) => self.cmds.push(FindPrev),
                (true, false, _, egui::Key::E) => self.cmds.push(FindAll),
                (true, false, true, egui::Key::Enter) => self.cmds.push(ReplaceAll),
                (true, true, false, egui::Key::Enter) => self.cmds.push(ReplaceCurrent),
                _ => {}
            }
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
                (egui::Key::K, egui::Key::T) => Some(SetSyntax(crate::syntax::Lang::Plain)),
                (egui::Key::K, egui::Key::O) => Some(OpenFolder(String::new())),
                _ => Option::None,
            };
            match cmd {
                Some(c) => self.cmds.push(c),
                Option::None => self.set_status("that ⌘K chord is not bound in this build"),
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
                self.move_caret_by(dline, dcol, extend);
                ctx.request_repaint();
                return;
            }
        }

        // The macOS keymap measured in MECHANICS.md §3.
        let cmd = match (m.command, m.alt, m.shift, key) {
            (true, false, _, egui::Key::N) => New,
            (true, false, _, egui::Key::O) => Open,
            (true, false, false, egui::Key::S) => Save,
            (true, false, true, egui::Key::S) => SaveAs,
            (true, true, false, egui::Key::S) => SaveAll,
            (true, false, _, egui::Key::W) => Close,
            (true, false, false, egui::Key::Z) => Undo,
            (true, false, true, egui::Key::Z) => Redo,
            (true, false, _, egui::Key::X) => Cut,
            (true, false, _, egui::Key::C) => Copy,
            (true, false, _, egui::Key::V) => {
                // The clipboard belongs to the windowing layer: ask for it, and
                // the text arrives as Event::Paste on a later frame.
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
                ctx.request_repaint();
                return;
            }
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
            (true, true, true, egui::Key::F) => {
                self.set_status("find in files is not rebuilt in this version");
                return;
            }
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
            (true, false, false, egui::Key::ArrowUp) => SwapLineUp,
            (true, false, false, egui::Key::ArrowDown) => SwapLineDown,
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
            (false, true, true, egui::Key::ArrowUp) => SwapLineUp,
            (false, true, true, egui::Key::ArrowDown) => SwapLineDown,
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
        self.cmds.push(cmd);
    }

    /// Move every caret by rows / columns (⇧ extends the selection).
    pub fn move_caret_by(&mut self, dline: i32, dcol: i32, extend: bool) {
        let Some(t) = self.tabs.get_mut(self.cur) else {
            return;
        };
        let regs: Vec<Region> = t.buf.regions.clone();
        let mut out = Vec::with_capacity(regs.len());
        for r in regs {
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
            if dcol != 0 {
                let col = p.col.saturating_add_signed(dcol as isize);
                p = Pt::new(p.line, col.min(t.buf.line_len(p.line)));
            }
            if dline != 0 {
                let want = r.head.col;
                let last = t.buf.lines().len().saturating_sub(1);
                let line = (p.line as i64 + dline as i64).clamp(0, last as i64) as usize;
                p = Pt::new(line, want.min(t.buf.line_len(line)));
            }
            let p = t.buf.clamp(p);
            out.push(if extend {
                Region::sel(r.anchor, p)
            } else {
                Region::caret(p)
            });
        }
        t.buf.regions = out;
        t.buf.normalize();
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
        if !self.shot_sent && self.frames >= shot.frames {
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
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if self.shot_at.map(|f| self.frames > f + 40).unwrap_or(false) {
            // The callback never fired (no windowing, for instance): give up.
            eprintln!("screenshot: the window never returned a frame");
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl eframe::App for App {
    /// Before the frame: read input, run commands.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // (One-time font measuring happens in `ui`, which only runs inside a
        // real pass — egui may call `logic` before any pass exists, when the
        // font atlas isn't built yet.)
        self.collect(ctx);
        let cmds = std::mem::take(&mut self.cmds);
        for cmd in cmds {
            self.run(cmd, ctx);
        }
        let intents = std::mem::take(&mut self.intents);
        self.apply_intents(&intents);
        self.frames += 1;
        self.maybe_screenshot(ctx);
        if self.time - self.last_save > 30.0 {
            self.save_state();
        }
    }

    /// During the frame: lay out the panels and paint.
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx();
        if !self.started {
            // We are inside a real pass: only now do fonts exist, so only now
            // can we measure glyph widths and hand focus to the text area.
            self.started = true;
            self.measure(ctx);
            self.focus(ctx, edit_id());
        }
        // A slow tick keeps the caret blinking and status messages alive.
        ctx.request_repaint_after(std::time::Duration::from_millis(120));
        view::paint(self, ui);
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
    let mut paths: Vec<PathBuf> = Vec::new();
    if let Ok(f) = std::env::var("AXTEXT_FONT") {
        paths.push(PathBuf::from(f));
    }
    for dir in [
        "/System/Library/Fonts",
        "/System/Library/Fonts/Supplemental",
        "/Library/Fonts",
    ] {
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let p = e.path();
                let n = p
                    .file_name()
                    .map(|s| s.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                if (n.contains("menlo") || n.contains("mono") || n.contains("courier"))
                    && (n.ends_with(".ttf") || n.ends_with(".otf") || n.ends_with(".ttc"))
                {
                    paths.push(p);
                }
            }
        }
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

/// What a fresh window shows. Written for this program; it exercises the
/// highlighter, the wrap cache, the gutter and the minimap at once.
pub const SAMPLE: &str = r#"// axtext — a small editor, painted by hand
//
// Every colour, size and shortcut in this build is listed in MECHANICS.md.

use std::sync::Arc;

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
