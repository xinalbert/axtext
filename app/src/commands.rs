//! The command layer: every `Cmd` from the keymap, the overlay or the panel
//! buttons runs through here, plus the raw editing intents.
//!
//! Names and shortcuts follow the macOS keymap measured in `MECHANICS.md` §3;
//! the behaviour is written from scratch.

use crate::buffer::{Buffer, Pt, Region};
use crate::cmd::{fuzzy_score, Cmd, Intent, Item, Overlay, OverlayMode, PanelKind};
use crate::syntax::Lang;
use crate::ui::{App, Prompt, SideRow, Tab, edit_id, PAGE_ROWS};
use std::path::{Path, PathBuf};

/// The commands the palette offers, in the order they are listed.
fn command_list() -> Vec<Cmd> {
    use Cmd::*;
    vec![
        New,
        Open,
        OpenFolder(String::new()),
        Save,
        SaveAs,
        SaveAll,
        Close,
        CopyPath,
        Undo,
        Redo,
        Cut,
        Copy,
        SelectAll,
        SplitSelectionIntoLines,
        AddNextOccurrence,
        SkipOccurrence,
        ToggleComment,
        DuplicateLine,
        DeleteLine,
        JoinLines,
        SelectLine,
        Indent,
        Outdent,
        SwapLineUp,
        SwapLineDown,
        Uppercase,
        Lowercase,
        DeleteWordBack,
        DeleteToWordEnd,
        AddLineBelow,
        AddLineAbove,
        Find,
        Replace,
        IncrementalFind,
        FindNext,
        FindPrev,
        FindAll,
        ReplaceCurrent,
        ReplaceAll,
        ToggleCaseSensitive,
        ToggleWholeWord,
        TogglePreserveCase,
        NextResult,
        HidePanel,
        GotoOverlay,
        CommandPalette,
        GotoSymbol,
        GotoLine,
        ToggleSideBar,
        TogglePanel,
        ShowConsole,
        NextFile,
        PrevFile,
        MoveFileLeft,
        MoveFileRight,
        FontLarger,
        FontSmaller,
        FontReset,
        ToggleMinimap,
        ToggleWordWrap,
        ToggleCentered,
        ToggleWhitespace,
        ToggleIndentGuides,
        ToggleTheme,
        PageUp,
        PageDown,
        Home,
        End,
        WordLeft,
        WordRight,
        Quit,
    ]
}

/// Line comment for a language (`//` unless the file type says otherwise).
pub fn comment_marker(lang: Lang) -> &'static str {
    match lang {
        Lang::Python | Lang::Shell | Lang::Yaml | Lang::Markdown => "#",
        Lang::Html => "<!--",
        _ => "//",
    }
}

impl App {
    // ------------------------------------------------------------- the intents

    /// Apply caret / scroll / text intents to the current buffer.
    pub fn apply_intents(&mut self, intents: &[Intent]) {
        if intents.is_empty() {
            return;
        }
        let now = self.time * 1000.0;
        let view_h = self.view_h();
        let text_w = self.reg.text.width();
        let Some(t) = self.tabs.get_mut(self.cur) else {
            return;
        };
        let doc_h = t.doc.total_height();
        for it in intents {
            match it {
                Intent::Cmd(c) => self.cmds.push(c.clone()),
                Intent::Insert(s) => t.buf.insert(s, now),
                Intent::Backspace => t.buf.backspace(now),
                Intent::Delete => t.buf.delete_forward(now),
                Intent::Enter => t.buf.insert_newline(now, false),
                Intent::MoveCaret(p, keep) => {
                    let p = t.buf.clamp(*p);
                    if *keep {
                        if let Some(r) = t.buf.regions.last_mut() {
                            r.head = p;
                        }
                        t.buf.normalize();
                    } else {
                        t.buf.set_single_caret(p);
                    }
                    t.buf.reveal = Some(p);
                }
                Intent::SetMark(p) => {
                    let p = t.buf.clamp(*p);
                    if let Some(r) = t.buf.regions.last_mut() {
                        r.anchor = p;
                    }
                }
                Intent::ClearMark => {
                    let h = t.buf.head();
                    t.buf.set_single_caret(h);
                }
                Intent::BeginDrag(p) => {
                    let p = t.buf.clamp(*p);
                    t.buf.set_single_caret(p);
                    if let Some(r) = t.buf.regions.last_mut() {
                        r.anchor = p;
                    }
                }
                Intent::DragTo(p) => {
                    let p = t.buf.clamp(*p);
                    if let Some(r) = t.buf.regions.last_mut() {
                        r.head = p;
                    }
                    t.buf.normalize();
                }
                Intent::Wheel(dy) => {
                    let max = (doc_h - view_h).max(0.0);
                    t.buf.scroll_y = (t.buf.scroll_y - dy).clamp(0.0, max);
                }
                Intent::WheelH(dx) => {
                    let widest = t.doc.widest_col() as f32 * self.glyph_w;
                    let max = (widest - text_w).max(0.0);
                    t.buf.scroll_x = (t.buf.scroll_x - dx).clamp(0.0, max);
                }
                Intent::MinimapClick(frac) => {
                    let max = (doc_h - view_h).max(0.0);
                    t.buf.scroll_y = (frac * doc_h - view_h * 0.5).clamp(0.0, max);
                }
                Intent::Nothing => {}
            }
        }
        self.layout_dirty = true;
    }

    /// Scroll so the caret is inside the viewport.
    pub fn scroll_to_caret(&mut self) {
        let view_h = self.view_h();
        let text_w = self.reg.text.width();
        let glyph_w = self.glyph_w;
        let Some(t) = self.tabs.get_mut(self.cur) else {
            return;
        };
        let head = t.buf.head();
        let row_h = t.doc.row_height();
        let y = t.doc.y_of(head.line);
        let max = (t.doc.total_height() - view_h).max(0.0);
        if y < t.buf.scroll_y + row_h * 0.5 {
            t.buf.scroll_y = (y - row_h).max(0.0);
        } else if y + row_h > t.buf.scroll_y + view_h - row_h * 0.5 {
            t.buf.scroll_y = (y + row_h - view_h).min(max);
        }
        let x = head.col as f32 * glyph_w;
        if x < t.buf.scroll_x {
            t.buf.scroll_x = x.max(0.0);
        } else if x > t.buf.scroll_x + text_w - glyph_w * 2.0 {
            t.buf.scroll_x = (x - text_w + glyph_w * 2.0).max(0.0);
        }
    }

    fn page(&mut self, dir: i32, select: bool) {
        let rows = PAGE_ROWS.max(1) as i32;
        if select {
            self.move_caret_by(dir * rows, 0, true);
        } else {
            let h = self.view_h();
            {
                let Some(t) = self.tabs.get_mut(self.cur) else {
                    return;
                };
                let max = (t.doc.total_height() - h).max(0.0);
                t.buf.scroll_y = (t.buf.scroll_y - dir as f32 * h).clamp(0.0, max);
            }
            self.move_caret_by(dir * rows, 0, false);
        }
    }

    // ---------------------------------------------------------------- run one

    pub fn run(&mut self, cmd: Cmd, ctx: &egui::Context) {
        use Cmd::*;
        let now = self.time * 1000.0;
        match cmd {
            New => {
                self.tabs.push(Tab {
                    buf: Buffer::untitled(&self.settings),
                    doc: crate::paint::new_doc(),
                });
                self.cur = self.tabs.len() - 1;
                self.after_edit(ctx);
                self.set_status("new file");
            }
            Open => self.open_overlay(OverlayMode::Files, ctx),
            OpenFolder(name) => {
                if name.is_empty() {
                    self.set_status("open a folder by typing its path in the goto list");
                } else {
                    let p = PathBuf::from(&name);
                    if p.is_dir() {
                        self.folder = Some(p);
                        self.side_open = true;
                        self.settings.side_bar_visible = true;
                        self.refresh_side();
                        self.set_status("folder shown in the side bar");
                    } else {
                        self.set_status("that folder does not exist");
                    }
                }
            }
            OpenPath(name) => self.open_path(Path::new(&name), ctx),
            Save => self.save_current(ctx),
            SaveAs => self.open_prompt(Prompt::SaveAs, ctx),
            SaveAll => {
                let n = self.tabs.len();
                let mut ok = 0usize;
                for i in 0..n {
                    let keep = self.cur;
                    self.cur = i;
                    if self.write_current() {
                        ok += 1;
                    }
                    self.cur = keep;
                }
                self.set_status(&format!("saved {ok} of {n} files"));
            }
            Close => self.close_tab(ctx),
            Undo => {
                if let Some(t) = self.tabs.get_mut(self.cur) {
                    t.buf.undo(now);
                }
                self.after_edit(ctx);
            }
            Redo => {
                if let Some(t) = self.tabs.get_mut(self.cur) {
                    t.buf.redo(now);
                }
                self.after_edit(ctx);
            }
            Cut => {
                self.copy_selection(ctx);
                if let Some(t) = self.tabs.get_mut(self.cur) {
                    t.buf.delete_selection(now);
                }
                self.after_edit(ctx);
            }
            Copy => self.copy_selection(ctx),
            Paste(text) => {
                if let Some(t) = self.tabs.get_mut(self.cur) {
                    t.buf.insert(&text, now);
                }
                self.after_edit(ctx);
            }
            SelectAll => {
                if let Some(t) = self.tabs.get_mut(self.cur) {
                    t.buf.select_all();
                }
            }
            SplitSelectionIntoLines => {
                let Some(t) = self.tabs.get_mut(self.cur) else {
                    return;
                };
                if t.buf.regions.iter().all(|r| r.is_empty()) {
                    t.buf.select_all();
                }
                t.buf.split_selection_into_lines();
            }
            AddNextOccurrence => {
                let Some(t) = self.tabs.get_mut(self.cur) else {
                    return;
                };
                if t.buf.find_under_expand(false).is_none() {
                    self.set_status("no more occurrences");
                }
            }
            SkipOccurrence => {
                let Some(t) = self.tabs.get_mut(self.cur) else {
                    return;
                };
                if t.buf.find_under_expand(true).is_none() {
                    self.set_status("nothing to skip");
                }
            }
            ToggleComment => {
                let marker = comment_marker(self.buf().map(|b| b.lang).unwrap_or(Lang::Plain));
                if let Some(t) = self.tabs.get_mut(self.cur) {
                    t.buf.toggle_comment(now, marker);
                }
                self.after_edit(ctx);
            }
            DuplicateLine => {
                if let Some(t) = self.tabs.get_mut(self.cur) {
                    t.buf.duplicate_lines(now);
                }
                self.after_edit(ctx);
            }
            DeleteLine => {
                if let Some(t) = self.tabs.get_mut(self.cur) {
                    t.buf.delete_lines(now);
                }
                self.after_edit(ctx);
            }
            JoinLines => {
                if let Some(t) = self.tabs.get_mut(self.cur) {
                    t.buf.join_lines(now);
                }
                self.after_edit(ctx);
            }
            SelectLine => {
                if let Some(t) = self.tabs.get_mut(self.cur) {
                    t.buf.select_lines(true);
                }
            }
            Indent => {
                if let Some(t) = self.tabs.get_mut(self.cur) {
                    t.buf.indent(now, true);
                }
                self.after_edit(ctx);
            }
            Outdent => {
                if let Some(t) = self.tabs.get_mut(self.cur) {
                    t.buf.indent(now, false);
                }
                self.after_edit(ctx);
            }
            SwapLineUp => {
                if let Some(t) = self.tabs.get_mut(self.cur) {
                    t.buf.swap_lines(now, true);
                }
                self.after_edit(ctx);
            }
            SwapLineDown => {
                if let Some(t) = self.tabs.get_mut(self.cur) {
                    t.buf.swap_lines(now, false);
                }
                self.after_edit(ctx);
            }
            Uppercase => {
                if let Some(t) = self.tabs.get_mut(self.cur) {
                    t.buf.uppercase(now);
                }
                self.after_edit(ctx);
            }
            Lowercase => {
                if let Some(t) = self.tabs.get_mut(self.cur) {
                    t.buf.lowercase(now);
                }
                self.after_edit(ctx);
            }
            DeleteWordBack => {
                if let Some(t) = self.tabs.get_mut(self.cur) {
                    t.buf.delete_word_back(now);
                }
                self.after_edit(ctx);
            }
            DeleteToWordEnd => {
                if let Some(t) = self.tabs.get_mut(self.cur) {
                    t.buf.delete_forward_word(now);
                }
                self.after_edit(ctx);
            }
            AddLineBelow => self.add_line(false, ctx),
            AddLineAbove => self.add_line(true, ctx),
            Find => self.open_find(false, ctx),
            Replace => self.open_find(true, ctx),
            IncrementalFind => self.open_find(false, ctx),
            FindNext => self.find_step(true, ctx),
            FindPrev => self.find_step(false, ctx),
            FindAll => {
                let n = self.results.len();
                if n == 0 {
                    self.run_find();
                }
                let m = self.results.len();
                if m > 0 {
                    if let Some(t) = self.tabs.get_mut(self.cur) {
                        t.buf.regions = self.results.clone();
                        t.buf.normalize();
                    }
                    self.set_status(&format!("selected {m} occurrences"));
                } else {
                    self.set_status("no matches to select");
                }
                let _ = n;
            }
            ReplaceCurrent => self.replace_current(false, ctx),
            ReplaceAll => self.replace_current(true, ctx),
            ToggleCaseSensitive => {
                self.find_case = !self.find_case;
                self.run_find();
                self.set_status(if self.find_case {
                    "match case on"
                } else {
                    "match case off"
                });
            }
            ToggleWholeWord => {
                self.find_word = !self.find_word;
                self.run_find();
                self.set_status(if self.find_word {
                    "whole word on"
                } else {
                    "whole word off"
                });
            }
            TogglePreserveCase => {
                self.preserve_case = !self.preserve_case;
                self.set_status(if self.preserve_case {
                    "preserve case on"
                } else {
                    "preserve case off"
                });
            }
            NextResult => self.step_result(1, ctx),
            HidePanel => {
                if self.overlay.is_some() {
                    self.close_overlay(ctx);
                } else if self.prompt != Prompt::None {
                    self.prompt = Prompt::None;
                    self.prompt_text.clear();
                    self.focus_editor(ctx);
                } else if self.panel_open {
                    self.panel_open = false;
                    self.settings.panel_visible = false;
                    self.focus_editor(ctx);
                }
            }
            GotoOverlay => self.open_overlay(OverlayMode::Files, ctx),
            CommandPalette => self.open_overlay(OverlayMode::Commands, ctx),
            GotoSymbol => self.open_overlay(OverlayMode::Symbols, ctx),
            GotoLine => self.open_prompt(Prompt::GotoLine, ctx),
            GotoLineNum(line) => self.goto_line(line),
            ToggleSideBar => {
                self.side_open = !self.side_open;
                self.settings.side_bar_visible = self.side_open;
                self.refresh_side();
            }
            TogglePanel => {
                self.panel_open = !self.panel_open;
                self.settings.panel_visible = self.panel_open;
                if self.panel_open {
                    self.focus(ctx, crate::ui::find_id());
                } else {
                    self.focus_editor(ctx);
                }
            }
            ShowConsole => {
                self.panel_open = true;
                self.panel = PanelKind::Console;
                self.settings.panel_visible = true;
                self.log_line(&format!(
                    "view: {} lines, {}",
                    self.buf().map(|b| b.lines().len()).unwrap_or(0),
                    self.buf().map(|b| b.name()).unwrap_or_default()
                ));
                self.focus(ctx, crate::ui::console_id());
            }
            NextFile => {
                if self.tabs.len() > 1 {
                    self.cur = (self.cur + 1) % self.tabs.len();
                    self.after_edit(ctx);
                }
            }
            PrevFile => {
                if self.tabs.len() > 1 {
                    self.cur = (self.cur + self.tabs.len() - 1) % self.tabs.len();
                    self.after_edit(ctx);
                }
            }
            MoveFileLeft => self.move_tab(-1),
            MoveFileRight => self.move_tab(1),
            FontLarger => self.zoom_font(1.0, ctx),
            FontSmaller => self.zoom_font(-1.0, ctx),
            FontReset => {
                self.settings.font_size = 12.0;
                self.zoom_font(0.0, ctx);
            }
            ToggleMinimap => {
                self.settings.hide_minimap = !self.settings.hide_minimap;
                self.layout_dirty = true;
                self.set_status(if self.settings.hide_minimap {
                    "overview hidden"
                } else {
                    "overview shown"
                });
            }
            ToggleWordWrap => {
                self.settings.word_wrap = if self.settings.wrap_enabled() {
                    "off".to_string()
                } else {
                    "auto".to_string()
                };
                self.layout_dirty = true;
                for t in &mut self.tabs {
                    t.doc = crate::paint::new_doc();
                }
                self.set_status(if self.settings.wrap_enabled() {
                    "word wrap on"
                } else {
                    "word wrap off"
                });
            }
            ToggleCentered => {
                self.settings.draw_centered = !self.settings.draw_centered;
                self.layout_dirty = true;
            }
            ToggleWhitespace => {
                self.settings.draw_white_space = if self.settings.draw_white_space == "none" {
                    "selection".to_string()
                } else {
                    "none".to_string()
                };
            }
            ToggleIndentGuides => {
                self.settings.indent_guide_options =
                    if self.settings.indent_guide_options.is_empty() {
                        vec!["boundary".to_string()]
                    } else {
                        Vec::new()
                    };
            }
            ToggleTheme => {
                self.pal = self.pal.other();
                self.settings.theme = match self.pal.appearance {
                    crate::theme::Scheme::Dark => "dark".to_string(),
                    crate::theme::Scheme::Light => "light".to_string(),
                };
                self.pal.apply(ctx);
                for t in &mut self.tabs {
                    t.doc = crate::paint::new_doc();
                }
                self.layout_dirty = true;
                self.set_status(&format!("{} theme", self.settings.theme));
            }
            SetSyntax(lang) => {
                if let Some(t) = self.tabs.get_mut(self.cur) {
                    t.buf.lang = lang;
                }
                for t in &mut self.tabs {
                    t.doc = crate::paint::new_doc();
                }
                self.layout_dirty = true;
                self.set_status(&format!("syntax: {}", lang.name()));
            }
            CopyPath => {
                if let Some(b) = self.buf() {
                    let p = b
                        .path
                        .as_ref()
                        .map(|x| x.display().to_string())
                        .unwrap_or_else(|| b.name());
                    ctx.copy_text(p);
                    self.set_status("copied the file path");
                }
            }
            PageUp => self.page(1, false),
            PageDown => self.page(-1, false),
            PageUpSelect => self.page(1, true),
            PageDownSelect => self.page(-1, true),
            Home => self.caret_edge(false, false),
            End => self.caret_edge(true, false),
            HomeSelect => self.caret_edge(false, true),
            EndSelect => self.caret_edge(true, true),
            WordLeft => self.caret_word(-1, false),
            WordRight => self.caret_word(1, false),
            WordLeftSelect => self.caret_word(-1, true),
            WordRightSelect => self.caret_word(1, true),
            SelectToStart => self.select_document_edge(false),
            SelectToEnd => self.select_document_edge(true),
            Quit => {
                self.save_state();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            None => {}
        }
        ctx.request_repaint();
    }

    /// After any change that moves carets or text: re-layout, keep the caret
    /// in view and mark the tab dirty.
    fn after_edit(&mut self, ctx: &egui::Context) {
        self.layout_dirty = true;
        self.scroll_to_caret();
        ctx.request_repaint();
    }

    fn add_line(&mut self, above: bool, ctx: &egui::Context) {
        let now = self.time * 1000.0;
        if let Some(t) = self.tabs.get_mut(self.cur) {
            t.buf.insert_newline(now, above);
        }
        self.after_edit(ctx);
    }

    fn move_tab(&mut self, dir: i32) {
        let n = self.tabs.len();
        if n < 2 {
            return;
        }
        let from = self.cur;
        let to = if dir < 0 {
            from.saturating_sub(1)
        } else {
            (from + 1).min(n - 1)
        };
        if to != from {
            self.tabs.swap(from, to);
            self.cur = to;
            self.layout_dirty = true;
        }
    }

    fn zoom_font(&mut self, delta: f32, ctx: &egui::Context) {
        self.settings.font_size = (self.settings.font_size + delta).clamp(6.0, 64.0);
        for t in &mut self.tabs {
            t.doc = crate::paint::new_doc();
        }
        self.measure(ctx);
        self.set_status(&format!("font {}", self.settings.font_size));
    }

    fn goto_line(&mut self, line: usize) {
        let Some(t) = self.tabs.get_mut(self.cur) else {
            return;
        };
        let last = t.buf.lines().len().saturating_sub(1);
        let line = line.min(last);
        let y = t.doc.y_of(line);
        t.buf.set_single_caret(Pt::new(line, 0));
        t.buf.scroll_y = (y - 300.0).max(0.0);
        self.layout_dirty = true;
    }

    // ------------------------------------------------------------- files/tabs

    fn open_path(&mut self, path: &Path, ctx: &egui::Context) {
        if path.is_dir() {
            self.folder = Some(path.to_path_buf());
            self.side_open = true;
            self.settings.side_bar_visible = true;
            self.refresh_side();
            self.set_status("folder shown in the side bar");
            return;
        }
        // Reuse a tab that already shows this file.
        if let Some(i) = self
            .tabs
            .iter()
            .position(|t| t.buf.path.as_deref() == Some(path))
        {
            self.cur = i;
            self.after_edit(ctx);
            self.set_status(&format!("switched to {}", t_name(path)));
            return;
        }
        match Buffer::from_file(path, &self.settings) {
            Ok(buf) => {
                self.remember(path);
                let reveal = buf.reveal;
                self.tabs.push(Tab {
                    buf,
                    doc: crate::paint::new_doc(),
                });
                self.cur = self.tabs.len() - 1;
                if let Some(p) = reveal {
                    self.goto_line(p.line);
                }
                self.after_edit(ctx);
                self.set_status(&format!("opened {}", t_name(path)));
            }
            Err(e) => {
                self.log_line(&format!("could not open {}: {e}", path.display()));
                self.panel_open = true;
                self.panel = PanelKind::Console;
                self.set_status("could not open that file — see the panel");
            }
        }
    }

    fn copy_selection(&mut self, ctx: &egui::Context) {
        let Some(b) = self.buf() else {
            return;
        };
        let regs: Vec<Region> = b.regions.clone();
        if regs.iter().all(|r| r.is_empty()) {
            if self.settings.copy_with_empty_selection {
                let head = b.head();
                let text = b.line_text(head.line).to_string();
                ctx.copy_text(text);
                self.set_status("copied the line");
            }
            return;
        }
        let text = b.selection_text();
        ctx.copy_text(text);
        self.set_status("copied");
    }

    fn caret_edge(&mut self, to_end: bool, extend: bool) {
        let Some(t) = self.tabs.get_mut(self.cur) else {
            return;
        };
        let regs: Vec<Region> = t.buf.regions.clone();
        let mut out = Vec::with_capacity(regs.len());
        for r in regs {
            let line = r.head.line;
            let col = if to_end { t.buf.line_len(line) } else { 0 };
            let p = t.buf.clamp(Pt::new(line, col));
            out.push(if extend {
                Region::sel(r.anchor, p)
            } else {
                Region::caret(p)
            });
        }
        t.buf.regions = out;
        t.buf.normalize();
        self.layout_dirty = true;
        self.scroll_to_caret();
    }

    fn caret_word(&mut self, dir: i32, extend: bool) {
        let Some(t) = self.tabs.get_mut(self.cur) else {
            return;
        };
        let regs: Vec<Region> = t.buf.regions.clone();
        let mut out = Vec::with_capacity(regs.len());
        for r in regs {
            let from = if !extend && !r.is_empty() {
                let rg = r.range();
                if dir < 0 {
                    rg.start
                } else {
                    rg.end
                }
            } else {
                r.head
            };
            let word = if dir < 0 {
                t.buf.word_before(from)
            } else {
                t.buf.word_after(from)
            };
            let p = match word {
                Some(w) => {
                    if dir < 0 {
                        w.start
                    } else {
                        w.end
                    }
                }
                None => from,
            };
            let p = t.buf.clamp(p);
            out.push(if extend {
                Region::sel(r.anchor, p)
            } else {
                Region::caret(p)
            });
        }
        t.buf.regions = out;
        t.buf.normalize();
        self.layout_dirty = true;
        self.scroll_to_caret();
    }

    fn select_document_edge(&mut self, to_end: bool) {
        let Some(t) = self.tabs.get_mut(self.cur) else {
            return;
        };
        let anchor = t.buf.head();
        let last = t.buf.lines().len().saturating_sub(1);
        let end = Pt::new(last, t.buf.line_len(last));
        let target = if to_end { end } else { Pt::new(0, 0) };
        t.buf.regions = vec![Region::sel(anchor, target)];
        t.buf.normalize();
        self.scroll_to_caret();
    }

    fn close_tab(&mut self, ctx: &egui::Context) {
        if self.tabs.is_empty() {
            return;
        }
        self.tabs.remove(self.cur);
        if self.tabs.is_empty() {
            self.tabs.push(Tab {
                buf: Buffer::untitled(&self.settings),
                doc: crate::paint::new_doc(),
            });
        }
        self.cur = self.cur.min(self.tabs.len() - 1);
        self.after_edit(ctx);
        self.focus_editor(ctx);
    }

    fn remember(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_path_buf());
        if self.recent.len() > 80 {
            self.recent.truncate(80);
        }
        self.refresh_side();
    }

    fn write_current(&mut self) -> bool {
        let Some(path) = self.buf().and_then(|b| b.path.clone()) else {
            return false;
        };
        let Some(t) = self.tabs.get_mut(self.cur) else {
            return false;
        };
        match t.buf.write_to(&path, &self.settings) {
            Ok(()) => {
                self.remember(&path);
                true
            }
            Err(e) => {
                self.log_line(&format!("save failed: {e}"));
                self.panel_open = true;
                self.panel = PanelKind::Console;
                self.set_status("save failed — see the panel");
                false
            }
        }
    }

    fn save_current(&mut self, ctx: &egui::Context) {
        let unnamed = self.buf().map(|b| b.path.is_none()).unwrap_or(true);
        if unnamed {
            self.open_prompt(Prompt::SaveAs, ctx);
            return;
        }
        if self.write_current() {
            self.set_status("saved");
        }
    }

    // ----------------------------------------------------------------- panel

    fn open_prompt(&mut self, which: Prompt, ctx: &egui::Context) {
        self.prompt = which;
        self.panel_open = true;
        self.settings.panel_visible = true;
        self.prompt_text.clear();
        self.focus(ctx, crate::ui::prompt_id());
    }

    pub fn prompt_submit(&mut self, ctx: &egui::Context) {
        let text = self.prompt_text.trim().to_string();
        match self.prompt {
            Prompt::GotoLine => {
                self.prompt = Prompt::None;
                self.prompt_text.clear();
                if let Ok(n) = text.parse::<usize>() {
                    if n > 0 {
                        self.goto_line(n - 1);
                    }
                }
                self.focus_editor(ctx);
            }
            Prompt::SaveAs => {
                self.prompt = Prompt::None;
                self.prompt_text.clear();
                if !text.is_empty() {
                    let path = if text.starts_with('~') {
                        home_dir()
                            .map(|h| h.join(text.trim_start_matches("~/")))
                            .unwrap_or_else(|| PathBuf::from(&text))
                    } else if Path::new(&text).is_absolute() {
                        PathBuf::from(&text)
                    } else {
                        std::env::current_dir()
                            .unwrap_or_default()
                            .join(text.trim_start_matches("./"))
                    };
                    if let Some(t) = self.tabs.get_mut(self.cur) {
                        t.buf.path = Some(path.clone());
                        t.buf.lang = Lang::from_path(&path.to_string_lossy());
                    }
                    if self.write_current() {
                        self.set_status(&format!("saved {}", path.display()));
                    }
                }
                self.focus_editor(ctx);
            }
            Prompt::None => {}
        }
    }

    pub fn console_submit(&mut self, ctx: &egui::Context) {
        let line = self.console_text.trim().to_string();
        self.console_text.clear();
        if line.is_empty() {
            return;
        }
        self.log_line(&format!("> {line}"));
        if let Some(rest) = line.strip_prefix(':') {
            if let Ok(n) = rest.trim().parse::<usize>() {
                if n > 0 {
                    self.goto_line(n - 1);
                }
                return;
            }
        }
        let want = line.trim_start_matches('>');
        let found = self
            .command_items()
            .into_iter()
            .find(|i| i.label.eq_ignore_ascii_case(want));
        match found {
            Some(i) => {
                let cmd = i.cmd.clone();
                self.run(cmd, ctx);
            }
            None => self.log_line(&format!("unknown command: {want}")),
        }
    }

    fn open_find(&mut self, replace: bool, ctx: &egui::Context) {
        self.panel_open = true;
        self.settings.panel_visible = true;
        self.panel = if replace {
            PanelKind::Replace
        } else {
            PanelKind::Find
        };
        if self.find_text.is_empty() && self.settings.find_selected_text {
            if let Some(b) = self.buf() {
                let sel = b.selection_text();
                if !sel.is_empty() && !sel.contains('\n') && sel.chars().count() < 120 {
                    self.find_text = sel;
                }
            }
        }
        self.run_find();
        self.focus(ctx, crate::ui::find_id());
    }

    /// Rebuild the match list for the current search text.
    pub fn run_find(&mut self) {
        let n = match self.buf() {
            Some(b) if !self.find_text.is_empty() => {
                self.results = b.find_all(&self.find_text, self.find_case, self.find_word);
                self.results.len()
            }
            _ => {
                self.results.clear();
                0
            }
        };
        self.result_index = 0;
        if n > 0 {
            self.set_status(&format!("{n} match{}", if n == 1 { "" } else { "es" }));
        } else if !self.find_text.is_empty() {
            self.set_status("no matches");
        }
    }

    fn find_step(&mut self, forward: bool, ctx: &egui::Context) {
        if self.find_text.is_empty() {
            self.open_find(false, ctx);
            return;
        }
        let found = {
            let Some(b) = self.buf() else {
                return;
            };
            let head = b.head();
            b.find_from(
                &self.find_text,
                head,
                true,
                self.find_case,
                self.find_word,
            )
        };
        match found {
            Some(r) => {
                let rg = r.range();
                if let Some(t) = self.tabs.get_mut(self.cur) {
                    t.buf.regions = vec![Region::sel(rg.start, rg.end)];
                    t.buf.normalize();
                }
                self.result_index = self
                    .results
                    .iter()
                    .position(|x| x.range() == rg)
                    .unwrap_or(0);
                self.scroll_to_caret();
                ctx.request_repaint();
            }
            None => self.set_status("no more matches"),
        }
    }

    fn step_result(&mut self, dir: i32, ctx: &egui::Context) {
        if self.results.is_empty() {
            self.run_find();
        }
        let n = self.results.len();
        if n == 0 {
            self.set_status("no results — type something to find first");
            return;
        }
        let cur = self.result_index.min(n - 1);
        let next = if dir < 0 {
            (cur + n - 1) % n
        } else {
            (cur + 1) % n
        };
        self.result_index = next;
        let r = self.results[next].clone();
        if let Some(t) = self.tabs.get_mut(self.cur) {
            t.buf.regions = vec![r];
            t.buf.normalize();
        }
        self.scroll_to_caret();
        self.set_status(&format!("result {} of {n}", next + 1));
        let _ = ctx;
    }

    fn replace_current(&mut self, all: bool, ctx: &egui::Context) {
        if self.results.is_empty() {
            self.run_find();
        }
        let reps = self.results.clone();
        let idx = self.result_index.min(reps.len().saturating_sub(1));
        let with = self.replace_text.clone();
        let needle = self.find_text.clone();
        let now = self.time * 1000.0;
        let Some(t) = self.tabs.get_mut(self.cur) else {
            return;
        };
        let mut did = 0usize;
        if all {
            let mut sorted: Vec<Region> = reps;
            sorted.sort_by(|a, b| b.range().start.cmp(&a.range().start));
            for r in sorted {
                t.buf.replace_range(r.range(), &with, now);
                did += 1;
            }
        } else if let Some(r) = reps.get(idx) {
            t.buf.replace_range(r.range(), &with, now);
            did = 1;
        }
        if did > 0 {
            self.log_line(&format!(
                "replaced {did} occurrence(s) of {needle:?} with {with:?}"
            ));
            self.layout_dirty = true;
            self.run_find();
            self.find_step(true, ctx);
        } else {
            self.set_status("nothing to replace");
        }
    }

    // --------------------------------------------------------------- overlay

    pub fn open_overlay(&mut self, mode: OverlayMode, ctx: &egui::Context) {
        let all = match mode {
            OverlayMode::Files | OverlayMode::Projects => self.file_items(),
            OverlayMode::Commands => self.command_items(),
            OverlayMode::Symbols => self.symbol_items(),
        };
        self.overlay_all = all.clone();
        let mut ov = Overlay::new(mode);
        ov.items = all;
        self.overlay = Some(ov);
        self.focus(ctx, crate::ui::overlay_id());
    }

    pub fn close_overlay(&mut self, ctx: &egui::Context) {
        self.overlay = None;
        self.overlay_all.clear();
        self.focus_editor(ctx);
    }

    pub fn overlay_move(&mut self, dir: i32) {
        let n = self.overlay.as_ref().map(|o| o.items.len()).unwrap_or(0);
        if n == 0 {
            return;
        }
        let cur = self.overlay.as_ref().map(|o| o.selected).unwrap_or(0);
        let next = if dir < 0 {
            (cur + n - 1) % n
        } else {
            (cur + 1) % n
        };
        if let Some(o) = self.overlay.as_mut() {
            o.selected = next;
        }
    }

    /// Re-score the overlay list against what has been typed.
    pub fn overlay_filter(&mut self) {
        let q: String = self
            .overlay
            .as_ref()
            .map(|o| o.query.clone())
            .unwrap_or_default();
        let all = self.overlay_all.clone();
        let items: Vec<Item> = if q.trim().is_empty() {
            all
        } else {
            let mut scored: Vec<Item> = Vec::new();
            for it in all {
                let label = fuzzy_score(&q, &it.label).map(|s| s + 40);
                let detail = fuzzy_score(&q, &it.detail);
                let best = match (label, detail) {
                    (Some(a), Some(b)) => Some(a.max(b / 2)),
                    (Some(a), None) => Some(a),
                    (None, Some(b)) => Some(b / 2),
                    (None, None) => None,
                };
                if let Some(s) = best {
                    scored.push(Item {
                        score: s,
                        label: it.label,
                        detail: it.detail,
                        cmd: it.cmd,
                    });
                }
            }
            scored.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.label.cmp(&b.label)));
            scored.truncate(400);
            scored
        };
        if let Some(o) = self.overlay.as_mut() {
            o.items = items;
            o.selected = 0;
        }
    }

    pub fn overlay_activate(&mut self, ctx: &egui::Context) {
        let mode = self.overlay.as_ref().map(|o| o.mode);
        let query = self
            .overlay
            .as_ref()
            .map(|o| o.query.trim().to_string())
            .unwrap_or_default();
        if mode == Some(OverlayMode::Files) {
            if let Some(rest) = query.strip_prefix(':') {
                if let Ok(n) = rest.trim().parse::<usize>() {
                    self.close_overlay(ctx);
                    if n > 0 {
                        self.goto_line(n - 1);
                    }
                    return;
                }
            }
            // A plain path that exists opens directly.
            let p = PathBuf::from(&query);
            if query.contains('/') && (p.is_file() || p.is_dir()) {
                self.close_overlay(ctx);
                self.open_path(&p, ctx);
                return;
            }
        }
        let picked = self
            .overlay
            .as_ref()
            .and_then(|o| o.items.get(o.selected).cloned());
        self.close_overlay(ctx);
        if let Some(item) = picked {
            let cmd = item.cmd.clone();
            self.run(cmd, ctx);
        }
    }

    pub fn command_items(&self) -> Vec<Item> {
        command_list()
            .iter()
            .map(|c| {
                let (label, key) = c.describe();
                let group = c.group();
                Item {
                    label: if group.is_empty() {
                        label.to_string()
                    } else {
                        format!("{label}  ·  {group}")
                    },
                    detail: key.to_string(),
                    score: 0,
                    cmd: c.clone(),
                }
            })
            .collect()
    }

    pub fn symbol_items(&self) -> Vec<Item> {
        let Some(b) = self.buf() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut state = b.lang;
        for (i, line) in b.lines().iter().enumerate() {
            let _ = crate::syntax::tokenize(line, b.lang, &mut state);
            let t = line.trim_end();
            if t.is_empty() || t.chars().count() > 120 {
                continue;
            }
            let w = t.trim_start();
            let named = match b.lang {
                Lang::Rust | Lang::C => {
                    w.starts_with("fn ")
                        || w.starts_with("pub fn ")
                        || w.starts_with("unsafe fn ")
                        || w.starts_with("struct ")
                        || w.starts_with("enum ")
                        || w.starts_with("trait ")
                        || w.starts_with("impl ")
                        || w.starts_with("type ")
                        || w.starts_with("const ")
                        || w.starts_with("mod ")
                }
                Lang::Python => w.starts_with("def ") || w.starts_with("class ") || w.starts_with("async def "),
                Lang::JavaScript => {
                    w.starts_with("function ")
                        || w.starts_with("class ")
                        || w.starts_with("const ")
                        || w.starts_with("export ")
                        || w.contains("=> {")
                }
                Lang::Markdown => w.starts_with('#'),
                Lang::Html => w.starts_with("<h") || w.starts_with("<section") || w.starts_with("<body"),
                _ => w.starts_with('#'),
            };
            if named {
                out.push(Item {
                    label: t.to_string(),
                    detail: format!("line {}", i + 1),
                    score: 0,
                    cmd: Cmd::GotoLineNum(i),
                });
            }
        }
        out
    }

    pub fn file_items(&self) -> Vec<Item> {
        let mut out: Vec<Item> = Vec::new();
        if let Some(folder) = self.folder.clone() {
            let mut stack: Vec<(PathBuf, usize)> = vec![(folder.clone(), 0)];
            let mut seen = 0usize;
            while let Some((dir, depth)) = stack.pop() {
                if seen > 3000 {
                    break;
                }
                let Ok(rd) = std::fs::read_dir(&dir) else {
                    continue;
                };
                let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
                entries.sort();
                for p in entries {
                    seen += 1;
                    let name = p
                        .file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default();
                    if name.starts_with('.') || name == "node_modules" || name == "target" {
                        continue;
                    }
                    let rel = p
                        .strip_prefix(&folder)
                        .unwrap_or(&p)
                        .to_string_lossy()
                        .replace(std::path::MAIN_SEPARATOR, "/");
                    if p.is_dir() {
                        out.push(Item {
                            label: format!("{name}/"),
                            detail: rel.clone(),
                            score: -2,
                            cmd: Cmd::OpenFolder(rel.clone()),
                        });
                        if depth < 2 {
                            stack.push((p.clone(), depth + 1));
                        }
                    } else {
                        out.push(Item {
                            label: name,
                            detail: rel,
                            score: 0,
                            cmd: Cmd::OpenPath(p.to_string_lossy().to_string()),
                        });
                    }
                }
            }
        }
        for p in self.recent.clone().iter().rev() {
            let name = p
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| p.display().to_string());
            let abs = p.to_string_lossy().to_string();
            out.retain(|i| i.cmd != Cmd::OpenPath(abs.clone()));
            out.push(Item {
                label: name,
                detail: format!("recent {abs}"),
                score: 1,
                cmd: Cmd::OpenPath(abs),
            });
        }
        out
    }

    // ------------------------------------------------------------- side bar

    /// Rebuild the flat side-bar listing: folders (expandable) then open files.
    pub fn refresh_side(&mut self) {
        let open: Vec<bool> = self
            .side_rows
            .iter()
            .filter(|r| r.dir && r.path.is_some())
            .map(|r| r.open)
            .collect();
        let mut rows: Vec<SideRow> = Vec::new();
        if let Some(folder) = self.folder.clone() {
            let name = folder
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| folder.display().to_string());
            rows.push(SideRow {
                label: name.to_uppercase(),
                path: None,
                depth: 0,
                dir: false,
                open: false,
            });
            let mut stack: Vec<(PathBuf, usize)> = vec![(folder, 0)];
            let mut seen = 0usize;
            while let Some((dir, depth)) = stack.pop() {
                if seen > 1200 {
                    break;
                }
                let Ok(rd) = std::fs::read_dir(&dir) else {
                    continue;
                };
                let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
                entries.sort();
                let mut dirs: Vec<PathBuf> = Vec::new();
                let mut files: Vec<PathBuf> = Vec::new();
                for p in entries {
                    let n = p
                        .file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default();
                    if n.starts_with('.') {
                        continue;
                    }
                    if p.is_dir() {
                        dirs.push(p);
                    } else {
                        files.push(p);
                    }
                }
                for p in dirs {
                    seen += 1;
                    let n = p
                        .file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default();
                    let is_open = open
                        .get(rows.len() % open.len().max(1))
                        .copied()
                        .unwrap_or(depth == 0);
                    rows.push(SideRow {
                        label: n,
                        path: Some(p.clone()),
                        depth: depth + 1,
                        dir: true,
                        open: is_open,
                    });
                    if is_open && depth < 3 {
                        stack.push((p, depth + 1));
                    }
                }
                for p in files {
                    seen += 1;
                    let n = p
                        .file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default();
                    rows.push(SideRow {
                        label: n,
                        path: Some(p),
                        depth: depth + 1,
                        dir: false,
                        open: false,
                    });
                }
                if rows.len() > 900 {
                    break;
                }
            }
        }
        self.side_rows = rows;
        self.layout_dirty = true;
    }

    /// Toggle a folder row, or open a file row.
    pub fn side_click(&mut self, index: usize, ctx: &egui::Context) {
        let Some(row) = self.side_rows.get(index).cloned() else {
            return;
        };
        let Some(path) = row.path.clone() else {
            return;
        };
        if row.dir {
            if self.side_open_dirs.contains(&path) {
                self.side_open_dirs.remove(&path);
            } else {
                self.side_open_dirs.insert(path.clone());
            }
            self.refresh_side();
            let _ = ctx;
            return;
        }
        self.open_path(&path, ctx);
    }
}

fn t_name(path: &Path) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string())
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}
