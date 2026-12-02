//! The command layer: every `Cmd` from the keymap, the overlay or the panel
//! buttons runs through here, plus the raw editing intents.
//!
//! Names and shortcuts follow the macOS keymap measured in `MECHANICS.md` §3;
//! the behaviour is written from scratch.

use crate::buffer::{Buffer, Pt, Region};
use crate::cmd::{Cmd, Intent, Item, Overlay, OverlayMode, PanelKind};
use crate::file_io::{Encoding, FileStamp, LineEnding};
use crate::syntax::Lang;
use crate::ui::{App, CloseRequest, Prompt, SaveConflict, Saving, SideRow, Tab, PAGE_ROWS};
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
        FileFormat,
        Reload,
        CancelOpen,
        ToggleReadOnly,
        Close,
        CopyPath,
        Undo,
        Redo,
        Cut,
        Copy,
        RequestPaste,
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
        ToggleRegex,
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
        ToggleFold,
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
        let read_only = t.is_read_only();
        let mut follow_edit = false;
        for it in intents {
            if read_only
                && matches!(
                    it,
                    Intent::Insert(_)
                        | Intent::CommitIme(_)
                        | Intent::DeleteIme { .. }
                        | Intent::Backspace
                        | Intent::Delete
                        | Intent::Enter
                )
            {
                self.status = "Document is read-only".to_owned();
                self.status_until = self.time + 3.0;
                continue;
            }
            follow_edit |= matches!(
                it,
                Intent::Insert(_)
                    | Intent::CommitIme(_)
                    | Intent::DeleteIme { .. }
                    | Intent::Backspace
                    | Intent::Delete
                    | Intent::Enter
            );
            match it {
                Intent::Cmd(_) => unreachable!("command routed through process_input"),
                Intent::Insert(s) => t.buf.type_text(s, now),
                Intent::CommitIme(s) => t.buf.insert_transaction(s, now),
                Intent::DeleteIme { before, after } => t.buf.delete_ime(*before, *after, now),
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
                Intent::AddCaret(p) => {
                    if let Some(index) = t
                        .buf
                        .regions
                        .iter()
                        .position(|r| r.is_empty() && r.head == *p)
                    {
                        if t.buf.regions.len() > 1 {
                            t.buf.regions.remove(index);
                        }
                    } else {
                        t.buf.regions.push(Region::caret(*p));
                    }
                    t.buf.normalize();
                }
                Intent::RectSelect(anchor, head) => t.buf.rectangular_select(*anchor, *head),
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
        if follow_edit {
            self.scroll_to_caret();
        }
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
        t.show_line(head.line);
        let row_h = self.row_h.max(1.0);
        let y = t.doc.y_of(head.line)
            + t.doc.galley(head.line).map_or(0.0, |galley| {
                crate::paint::caret_rect(galley, t.doc.galley_column(head.line, head.col), row_h)
                    .top()
                    .max(0.0)
            });
        let max = (t.doc.total_height().max(y + row_h) - view_h).max(0.0);
        if y < t.buf.scroll_y + row_h * 0.5 {
            t.buf.scroll_y = (y - row_h).max(0.0);
        } else if y + row_h > t.buf.scroll_y + view_h - row_h * 0.5 {
            t.buf.scroll_y = (y + row_h - view_h).min(max);
        }
        let x = t
            .doc
            .galley(head.line)
            .filter(|_| {
                (t.doc.visible_columns(head.line).start..=t.doc.visible_columns(head.line).end)
                    .contains(&head.col)
            })
            .map_or(head.col as f32 * glyph_w, |galley| {
                t.doc.column_offset(head.line) as f32 * glyph_w
                    + crate::paint::caret_rect(
                        galley,
                        t.doc.galley_column(head.line, head.col),
                        row_h,
                    )
                    .left()
            });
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
        if self.saving.is_some() && matches!(cmd, Save | SaveAs | SaveAll) {
            self.set_status("Another document is being saved.");
            return;
        }
        if cmd.edits_document() && self.tabs.get(self.cur).is_some_and(Tab::is_read_only) {
            self.set_status("Document is read-only");
            return;
        }
        match cmd {
            New => {
                self.tabs.push(Tab::new(Buffer::untitled(&self.settings)));
                self.cur = self.tabs.len() - 1;
                self.after_edit(ctx);
                self.set_status("new file");
            }
            Open => {
                let mut dialog = rfd::FileDialog::new();
                if let Some(parent) = self
                    .buf()
                    .and_then(|buffer| buffer.path.as_deref())
                    .and_then(Path::parent)
                {
                    dialog = dialog.set_directory(parent);
                }
                if let Some(path) = dialog.pick_file() {
                    self.open_path(&path, ctx);
                }
            }
            OpenFolder(name) => {
                if name.is_empty() {
                    if let Some(path) = rfd::FileDialog::new().pick_folder() {
                        self.open_path(&path, ctx);
                    }
                } else {
                    let p = self
                        .folder
                        .as_ref()
                        .map_or_else(|| PathBuf::from(&name), |root| root.join(&name));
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
            SaveAs => self.open_prompt(Prompt::SaveAs(self.tabs[self.cur].id), ctx),
            SaveAll => {
                let mut pending: Vec<_> = self.tabs.iter().filter(|t| t.buf.dirty).collect();
                pending.sort_by_key(|tab| tab.buf.path.is_none());
                self.save_queue = pending.into_iter().map(|tab| tab.id).collect();
                self.continue_save_all(ctx);
            }
            FileFormat => self.format_dialog = true,
            Reload => self.request_reload(Option::None, ctx),
            CancelOpen => {
                self.loads.clear();
                self.set_status("Open cancelled");
            }
            PreviousPage => self.change_page(false, ctx),
            NextPage => self.change_page(true, ctx),
            ToggleReadOnly => {
                let tab = &mut self.tabs[self.cur];
                tab.locked = !tab.locked;
                let locked = tab.is_read_only();
                self.set_status(if locked {
                    "Document is read-only"
                } else {
                    "Editing enabled"
                });
            }
            Close => self.close_tab(self.cur, ctx),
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
            RequestPaste => ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste),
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
                self.run_find(ctx);
                if let Some(results) = &self.search.matches {
                    if results.limited {
                        self.set_status("Narrow the search before selecting all matches");
                    } else if !results.items.is_empty() {
                        let tab = &mut self.tabs[self.cur];
                        tab.buf.regions = results.items.iter().map(|hit| hit.region).collect();
                        tab.buf.normalize();
                        self.set_status(&format!("Selected {} occurrences", results.items.len()));
                    }
                }
            }
            ReplaceCurrent => self.replace_current(false, ctx),
            ReplaceAll => self.replace_current(true, ctx),
            ToggleCaseSensitive => {
                self.find_case = !self.find_case;
                self.run_find(ctx);
                self.set_status(if self.find_case {
                    "match case on"
                } else {
                    "match case off"
                });
            }
            ToggleWholeWord => {
                self.find_word = !self.find_word;
                self.run_find(ctx);
                self.set_status(if self.find_word {
                    "whole word on"
                } else {
                    "whole word off"
                });
            }
            ToggleRegex => {
                self.find_regex = !self.find_regex;
                self.run_find(ctx);
            }
            TogglePreserveCase => {
                self.preserve_case = !self.preserve_case;
                self.set_status(if self.preserve_case {
                    "preserve case on"
                } else {
                    "preserve case off"
                });
            }
            NextResult => self.find_step(true, ctx),
            HidePanel => {
                if self.overlay.is_some() {
                    self.close_overlay(ctx);
                } else if self.prompt != Prompt::None {
                    self.cancel_file_prompt(ctx);
                } else if self.panel_open {
                    self.panel_open = false;
                    self.cancel_search();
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
            ToggleFold => {
                let line = self.tabs[self.cur].buf.head().line;
                self.tabs[self.cur].toggle_fold(line);
            }
            FoldAt(line) => self.tabs[self.cur].toggle_fold(line),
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
            SelectToStart => self.select_document_edge(false, true),
            SelectToEnd => self.select_document_edge(true, true),
            Quit => self.request_quit(ctx),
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
        t.show_line(line);
        let y = t.doc.y_of(line);
        t.buf.set_single_caret(Pt::new(line, 0));
        t.buf.scroll_y = (y - 300.0).max(0.0);
        self.layout_dirty = true;
    }

    // ------------------------------------------------------------- files/tabs

    fn open_path(&mut self, path: &Path, ctx: &egui::Context) {
        self.open_path_encoded(path, None, ctx);
    }

    fn open_path_encoded(&mut self, path: &Path, encoding: Option<Encoding>, ctx: &egui::Context) {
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
            if encoding.is_some() {
                self.request_reload(encoding, ctx);
            }
            self.after_edit(ctx);
            self.set_status(&format!("switched to {}", t_name(path)));
            return;
        }
        if std::fs::metadata(path)
            .is_ok_and(|metadata| metadata.len() >= crate::loading::BACKGROUND_BYTES)
        {
            self.start_load(path.to_owned(), encoding, None, None, ctx);
            return;
        }
        match Buffer::open(path, &self.settings, encoding) {
            Ok(buf) => {
                self.remember(path);
                let reveal = buf.reveal;
                self.tabs.push(Tab::new(buf));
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
                self.set_status(&e.to_string());
            }
        }
    }

    pub fn start_load(
        &mut self,
        path: PathBuf,
        encoding: Option<Encoding>,
        offset: Option<u64>,
        replace: Option<(u64, u64)>,
        ctx: &egui::Context,
    ) {
        self.loads
            .retain(|load| load.path != path || load.replace != replace);
        let expected_page = if offset.is_some() && offset != Some(0) {
            replace
                .and_then(|(id, _)| self.tabs.iter().find(|tab| tab.id == id))
                .and_then(|tab| tab.buf.disk_stamp.clone())
        } else {
            None
        };
        self.loads.push(crate::loading::Load::start(
            path,
            self.settings.clone(),
            encoding,
            offset,
            replace,
            expected_page,
            self.tabs[self.cur].id,
            ctx,
        ));
        ctx.request_repaint();
    }

    pub fn finish_loads(&mut self, ctx: &egui::Context) {
        let mut index = 0;
        while index < self.loads.len() {
            let Some(result) = self.loads[index].poll() else {
                index += 1;
                continue;
            };
            let load = self.loads.remove(index);
            match result {
                Ok(loaded) => {
                    if load
                        .expected_page
                        .as_ref()
                        .is_some_and(|stamp| loaded.buffer.disk_stamp.as_ref() != Some(stamp))
                    {
                        self.set_status(
                            "The preview source has changed. Reload before changing pages.",
                        );
                        continue;
                    }
                    if let Some((id, revision)) = load.replace {
                        let Some(tab) = self
                            .tabs
                            .iter_mut()
                            .find(|t| t.id == id && t.buf.revision == revision)
                        else {
                            self.set_status("Reload skipped because the document changed");
                            continue;
                        };
                        tab.clear_recovery();
                        tab.buf = loaded.buffer;
                        tab.page = loaded.page;
                        tab.doc = crate::paint::new_doc();
                        tab.folds.clear();
                        tab.external_change = false;
                        self.search.key = None;
                    } else if !self
                        .tabs
                        .iter()
                        .any(|tab| tab.buf.path.as_ref() == Some(&load.path))
                    {
                        let mut tab = Tab::new(loaded.buffer);
                        tab.page = loaded.page;
                        if self.tabs.len() == 1
                            && !self.tabs[0].buf.dirty
                            && self.tabs[0].buf.path.is_none()
                            && self.tabs[0].buf.is_empty_file()
                        {
                            self.tabs[0] = tab;
                        } else {
                            self.tabs.push(tab);
                            if self.tabs[self.cur].id == load.activate_from {
                                self.cur = self.tabs.len() - 1;
                            }
                        }
                        self.remember(&load.path);
                    }
                    self.set_status(&format!("Opened {}", t_name(&load.path)));
                    self.after_edit(ctx);
                }
                Err(error) => {
                    self.report_file_error(&format!(
                        "Could not open {}: {error}",
                        t_name(&load.path)
                    ));
                }
            }
        }
    }

    fn change_page(&mut self, forward: bool, ctx: &egui::Context) {
        let tab = &self.tabs[self.cur];
        let (Some(page), Some(path)) = (tab.page, tab.buf.path.clone()) else {
            return;
        };
        let offset = if forward {
            page.offset + crate::file_io::PAGE_BYTES
        } else {
            page.offset.saturating_sub(crate::file_io::PAGE_BYTES)
        };
        if offset != page.offset && offset < page.len {
            self.start_load(
                path,
                Some(tab.buf.format.encoding),
                Some(offset),
                Some((tab.id, tab.buf.revision)),
                ctx,
            );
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
            let p = if dir < 0 {
                t.buf
                    .word_before(from)
                    .map(|word| word.start)
                    .unwrap_or_else(|| {
                        if from.col == 0 && from.line > 0 {
                            Pt::new(from.line - 1, t.buf.line_len(from.line - 1))
                        } else {
                            Pt::new(from.line, 0)
                        }
                    })
            } else {
                let line_end = t.buf.line_len(from.line);
                t.buf
                    .word_after(from)
                    .map(|word| word.end)
                    .unwrap_or_else(|| {
                        if from.col == line_end && from.line + 1 < t.buf.lines().len() {
                            Pt::new(from.line + 1, 0)
                        } else {
                            Pt::new(from.line, line_end)
                        }
                    })
            };
            let p = t.buf.snap_grapheme(p);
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

    pub fn select_document_edge(&mut self, to_end: bool, extend: bool) {
        let Some(t) = self.tabs.get_mut(self.cur) else {
            return;
        };
        let anchor = t.buf.head();
        let last = t.buf.lines().len().saturating_sub(1);
        let end = Pt::new(last, t.buf.line_len(last));
        let target = if to_end { end } else { Pt::new(0, 0) };
        t.buf.regions = vec![if extend {
            Region::sel(anchor, target)
        } else {
            Region::caret(target)
        }];
        t.buf.normalize();
        self.scroll_to_caret();
    }

    pub(crate) fn close_tab(&mut self, index: usize, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get(index) else {
            return;
        };
        if tab.saving {
            self.set_status("Wait for the document to finish saving.");
            return;
        }
        if tab.buf.dirty {
            self.close_request = Some(CloseRequest {
                tabs: vec![tab.id],
                discarded: Vec::new(),
                quit: false,
            });
            ctx.request_repaint();
        } else {
            self.remove_tab(index, ctx);
        }
    }

    fn remove_tab(&mut self, index: usize, ctx: &egui::Context) {
        self.tabs[index].clear_recovery();
        self.tabs.remove(index);
        if self.tabs.is_empty() {
            self.tabs.push(Tab::new(Buffer::untitled(&self.settings)));
        }
        if index < self.cur {
            self.cur -= 1;
        }
        self.cur = self.cur.min(self.tabs.len() - 1);
        self.refresh_side();
        self.after_edit(ctx);
        self.focus_editor(ctx);
    }

    pub fn request_quit(&mut self, ctx: &egui::Context) {
        if self.saving.is_some() {
            self.queued_quit = true;
            self.set_status("Finishing the save before closing.");
            return;
        }
        if self.close_request.is_some() || self.save_conflict.is_some() || self.exit_approved {
            return;
        }
        let tabs = self
            .tabs
            .iter()
            .filter(|t| t.buf.dirty)
            .map(|t| t.id)
            .collect();
        self.close_request = Some(CloseRequest {
            tabs,
            discarded: Vec::new(),
            quit: true,
        });
        self.advance_close(ctx);
    }

    pub fn finish_close(&mut self, discard: bool, ctx: &egui::Context) {
        let Some(request) = &mut self.close_request else {
            return;
        };
        let Some(id) = request.tabs.first().copied() else {
            return;
        };
        if self.tabs.iter().any(|tab| tab.id == id && tab.saving) {
            return;
        }
        if discard {
            request.discarded.push(id);
            self.advance_close(ctx);
        } else if self.save_tab(id, ctx) {
            self.finish_saved_close(id, ctx);
        }
    }

    fn advance_close(&mut self, ctx: &egui::Context) {
        let Some(mut request) = self.close_request.take() else {
            return;
        };
        request.tabs.retain(|id| {
            self.tabs
                .iter()
                .any(|t| t.id == *id && t.buf.dirty && !request.discarded.contains(id))
        });
        if !request.tabs.is_empty() {
            self.close_request = Some(request);
        } else if request.quit {
            self.save_state();
            for tab in &mut self.tabs {
                if request.discarded.contains(&tab.id) {
                    tab.clear_recovery();
                }
            }
            self.approve_exit(ctx);
        } else if let Some(index) = self
            .tabs
            .iter()
            .position(|t| request.discarded.contains(&t.id))
        {
            self.remove_tab(index, ctx);
        }
        ctx.request_repaint();
    }

    fn remember(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_path_buf());
        if self.recent.len() > 80 {
            self.recent.truncate(80);
        }
        self.refresh_side();
    }

    fn save_current(&mut self, ctx: &egui::Context) {
        self.save_tab(self.tabs[self.cur].id, ctx);
    }

    fn save_tab(&mut self, id: u64, ctx: &egui::Context) -> bool {
        let Some(tab) = self.tabs.iter().find(|t| t.id == id) else {
            return false;
        };
        if let Some(path) = tab.buf.path.clone() {
            self.request_write(id, path, ctx)
        } else {
            self.open_prompt(Prompt::SaveAs(id), ctx);
            false
        }
    }

    fn continue_save_all(&mut self, ctx: &egui::Context) {
        while let Some(id) = self.save_queue.pop_front() {
            if !self.save_tab(id, ctx) {
                if self.saving.is_none()
                    && self.save_conflict.is_none()
                    && self.prompt == Prompt::None
                {
                    self.save_queue.clear();
                }
                break;
            }
        }
    }

    fn request_write(&mut self, id: u64, path: PathBuf, ctx: &egui::Context) -> bool {
        let Some(tab) = self.tabs.iter().find(|t| t.id == id) else {
            return false;
        };
        if self.saving.is_some() {
            return self.report_file_error("Another document is being saved.");
        }
        if tab.page.is_some() {
            return self.report_file_error(
                "The paged preview is read-only. Copy a selection to a new document.",
            );
        }
        let observed = match FileStamp::at(&path) {
            Ok(observed) => observed,
            Err(error) => return self.report_file_error(&error.to_string()),
        };
        let canonical = observed
            .is_some()
            .then(|| std::fs::canonicalize(&path).ok())
            .flatten();
        let aliases_target = |candidate: &Tab| {
            candidate.buf.path.as_ref().is_some_and(|open| {
                open == &path
                    || canonical.as_ref().is_some_and(|canonical| {
                        std::fs::canonicalize(open).is_ok_and(|open| &open == canonical)
                    })
                    || candidate
                        .buf
                        .disk_stamp
                        .as_ref()
                        .zip(observed.as_ref())
                        .is_some_and(|(open, observed)| open.same_identity(observed))
            })
        };
        let same_file = aliases_target(tab);
        if same_file && tab.is_read_only() {
            return self.report_file_error("Document is read-only. Use Save As to write a copy.");
        }
        let expected = if same_file {
            tab.buf.disk_stamp.as_ref()
        } else {
            None
        };
        if self
            .tabs
            .iter()
            .any(|other| other.id != id && aliases_target(other))
        {
            return self.report_file_error("This file is already open in another tab.");
        }
        if observed.as_ref() != expected {
            self.save_conflict = Some(SaveConflict {
                tab: id,
                path,
                observed,
                same_file,
            });
            return false;
        }
        self.write_tab(id, &path, observed.as_ref(), ctx)
    }

    pub fn confirm_write(&mut self, ctx: &egui::Context) {
        let Some(conflict) = self.save_conflict.take() else {
            return;
        };
        if self.write_tab(
            conflict.tab,
            &conflict.path,
            conflict.observed.as_ref(),
            ctx,
        ) {
            self.finish_saved_close(conflict.tab, ctx);
            self.continue_save_all(ctx);
        } else if self.saving.is_none() {
            self.save_queue.clear();
        }
    }

    pub fn conflict_save_as(&mut self, ctx: &egui::Context) {
        if let Some(conflict) = self.save_conflict.take() {
            self.open_prompt(Prompt::SaveAs(conflict.tab), ctx);
        }
    }

    fn finish_saved_close(&mut self, id: u64, ctx: &egui::Context) {
        if !self
            .close_request
            .as_ref()
            .is_some_and(|r| r.tabs.first() == Some(&id))
        {
            return;
        }
        if self.close_request.as_ref().is_some_and(|r| !r.quit) {
            self.close_request = None;
            if let Some(index) = self.tabs.iter().position(|t| t.id == id) {
                self.remove_tab(index, ctx);
            }
        } else {
            self.advance_close(ctx);
        }
    }

    fn write_tab(
        &mut self,
        id: u64,
        path: &Path,
        expected: Option<&FileStamp>,
        ctx: &egui::Context,
    ) -> bool {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return false;
        };
        if tab.buf.should_save_in_background() {
            let snapshot = tab.buf.draft_snapshot();
            let settings = self.settings.clone();
            let expected = expected.cloned();
            let destination = path.to_owned();
            let (send, result) = std::sync::mpsc::sync_channel(1);
            let wake = ctx.clone();
            tab.saving = true;
            self.loads
                .retain(|load| !load.replace.is_some_and(|(tab, _)| tab == id));
            std::thread::spawn(move || {
                let _ =
                    send.send(snapshot.prepare_save(&destination, &settings, expected.as_ref()));
                wake.request_repaint();
            });
            self.saving = Some(Saving {
                tab: id,
                path: path.to_owned(),
                result,
            });
            self.set_status("Saving…");
            return false;
        }
        match tab
            .buf
            .write_to(path, &self.settings, expected, self.time * 1000.0)
        {
            Ok(()) => {
                tab.clear_recovery();
                tab.external_change = false;
                self.remember(path);
                self.set_status(&format!("Saved {}", t_name(path)));
                true
            }
            Err(error) => self.report_file_error(&format!("Save failed: {error}")),
        }
    }

    pub fn finish_save(&mut self, ctx: &egui::Context) {
        let Some(saving) = &self.saving else { return };
        let result = match saving.result.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                Err(std::io::Error::other("save worker stopped"))
            }
        };
        let Some(saving) = self.saving.take() else {
            return;
        };
        let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == saving.tab) else {
            return;
        };
        tab.saving = false;
        match result {
            Ok(result) => {
                tab.buf
                    .commit_save(&saving.path, result, self.time * 1000.0);
                tab.clear_recovery();
                tab.external_change = false;
                self.remember(&saving.path);
                self.set_status(&format!("Saved {}", t_name(&saving.path)));
                self.finish_saved_close(saving.tab, ctx);
                self.continue_save_all(ctx);
            }
            Err(error) => {
                self.report_file_error(&format!("Save failed: {error}"));
                self.save_queue.clear();
            }
        }
        if std::mem::take(&mut self.queued_quit) {
            self.request_quit(ctx);
        }
    }

    pub fn cancel_file_prompt(&mut self, ctx: &egui::Context) {
        if matches!(self.prompt, Prompt::SaveAs(_)) {
            self.save_queue.clear();
        }
        self.prompt = Prompt::None;
        self.prompt_text.clear();
        self.focus_editor(ctx);
    }

    fn report_file_error(&mut self, text: &str) -> bool {
        self.log_line(text);
        self.set_status(text);
        false
    }

    pub fn request_reload(&mut self, encoding: Option<Encoding>, ctx: &egui::Context) {
        let tab = &self.tabs[self.cur];
        if tab.saving {
            self.set_status("Wait for the document to finish saving.");
        } else if tab.buf.path.is_none() {
            self.set_status("Save this document before reloading it.");
        } else if tab.buf.dirty {
            self.reload_request = Some((tab.id, encoding));
        } else {
            self.reload_tab(tab.id, encoding, ctx);
        }
    }

    pub fn reload_tab(&mut self, id: u64, encoding: Option<Encoding>, ctx: &egui::Context) {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return;
        };
        let Some(path) = tab.buf.path.clone() else {
            return;
        };
        let encoding = encoding.or(Some(tab.buf.format.encoding));
        if tab.page.is_some()
            || std::fs::metadata(&path).is_ok_and(|m| m.len() >= crate::loading::BACKGROUND_BYTES)
        {
            let offset = tab.page.map(|_| 0);
            let revision = tab.buf.revision;
            self.start_load(path, encoding, offset, Some((id, revision)), ctx);
            return;
        }
        match Buffer::open(&path, &self.settings, encoding) {
            Ok(mut buffer) => {
                buffer.set_single_caret(tab.buf.head());
                tab.clear_recovery();
                tab.buf = buffer;
                tab.doc = crate::paint::new_doc();
                tab.folds.clear();
                tab.external_change = false;
                self.search.key = None;
                self.set_status(&format!("Reloaded {}", t_name(&path)));
                self.after_edit(ctx);
            }
            Err(error) => {
                self.report_file_error(&format!("Reload failed: {error}"));
            }
        }
    }

    pub fn check_current_file(&mut self, ctx: &egui::Context) {
        let tab = &mut self.tabs[self.cur];
        let Some(path) = tab.buf.path.as_deref() else {
            return;
        };
        let Ok(observed) = FileStamp::at(path) else {
            return;
        };
        if let Ok(metadata) = std::fs::metadata(path) {
            tab.buf.read_only = tab.page.is_some() || metadata.permissions().readonly();
        }
        let changed = observed != tab.buf.disk_stamp;
        if changed && !tab.external_change {
            tab.external_change = true;
            self.set_status("File changed on disk. Reload or use Save As to keep your edits.");
            ctx.request_repaint();
        } else if !changed {
            tab.external_change = false;
        }
    }

    pub fn file_modal_visible(&self) -> bool {
        self.format_dialog
            || self.save_conflict.is_some()
            || self.reload_request.is_some()
            || (self.close_request.is_some() && !matches!(self.prompt, Prompt::SaveAs(_)))
    }

    pub fn convert_encoding(&mut self, encoding: Encoding) {
        let tab = &mut self.tabs[self.cur];
        if !tab.is_read_only() {
            tab.buf.set_encoding(encoding, self.time * 1000.0);
        }
    }

    pub fn convert_line_ending(&mut self, ending: LineEnding) {
        let tab = &mut self.tabs[self.cur];
        if !tab.is_read_only() {
            tab.buf.set_line_ending(ending, self.time * 1000.0);
        }
    }

    // ----------------------------------------------------------------- panel

    pub fn open_prompt(&mut self, which: Prompt, ctx: &egui::Context) {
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
            Prompt::SaveAs(_) | Prompt::OpenEncoded(_) => {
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
                    self.submit_file_path(path, ctx);
                }
            }
            Prompt::None => {}
        }
    }

    pub fn submit_file_path(&mut self, path: PathBuf, ctx: &egui::Context) {
        let prompt = std::mem::replace(&mut self.prompt, Prompt::None);
        self.prompt_text.clear();
        match prompt {
            Prompt::SaveAs(id) => {
                if self.request_write(id, path, ctx) {
                    self.finish_saved_close(id, ctx);
                    self.continue_save_all(ctx);
                } else if self.saving.is_none() && self.save_conflict.is_none() {
                    self.save_queue.clear();
                }
            }
            Prompt::OpenEncoded(encoding) => self.open_path_encoded(&path, Some(encoding), ctx),
            _ => {}
        }
        self.focus_editor(ctx);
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
        self.run_find(ctx);
        self.focus(ctx, crate::ui::find_id());
    }

    pub fn run_find(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get(self.cur) else {
            return;
        };
        let key = crate::search::Key {
            tab: tab.id,
            revision: tab.buf.revision,
            query: crate::search::Query {
                text: self.find_text.clone(),
                regex: self.find_regex,
                case: self.find_case,
                word: self.find_word,
            },
        };
        if self.search.key.as_ref() != Some(&key) {
            self.search.start(key, &tab.buf, ctx);
        }
    }

    pub fn cancel_search(&mut self) {
        self.search.cancel();
        self.search.key = None;
    }

    fn find_step(&mut self, forward: bool, ctx: &egui::Context) {
        if self.find_text.is_empty() {
            self.open_find(false, ctx);
            return;
        }
        self.run_find(ctx);
        if self.search.cancelled {
            self.search.key = None;
            self.run_find(ctx);
        }
        let Some(results) = &self.search.matches else {
            return;
        };
        if results.items.is_empty() {
            self.set_status("No matches");
            return;
        }
        let tab = &mut self.tabs[self.cur];
        let region = tab
            .buf
            .regions
            .last()
            .copied()
            .unwrap_or_else(|| Region::caret(Pt::default()));
        let len = results.items.len();
        let here = self
            .search
            .index
            .filter(|&i| results.items[i].region.range() == region.range())
            .or_else(|| {
                (!region.is_empty())
                    .then(|| {
                        let position = results
                            .items
                            .partition_point(|hit| hit.region.range().start < region.range().start);
                        results
                            .items
                            .get(position)
                            .filter(|hit| hit.region.range() == region.range())
                            .map(|_| position)
                    })
                    .flatten()
            });
        let index = if let Some(here) = here {
            if forward {
                (here + 1) % len
            } else {
                (here + len - 1) % len
            }
        } else if forward {
            results
                .items
                .partition_point(|hit| hit.region.range().start < region.head)
                % len
        } else {
            let before = results
                .items
                .partition_point(|hit| hit.region.range().end <= region.head);
            (before + len - 1) % len
        };
        tab.buf.regions = vec![results.items[index].region];
        self.search.index = Some(index);
        self.scroll_to_caret();
        ctx.request_repaint();
    }

    fn replace_current(&mut self, all: bool, ctx: &egui::Context) {
        self.run_find(ctx);
        let Some(results) = &self.search.matches else {
            return;
        };
        if results.items.is_empty() {
            self.set_status("No matches");
            return;
        }
        if all && results.limited {
            self.set_status("Narrow the search before replacing all matches");
            return;
        }
        let tab = &mut self.tabs[self.cur];
        let head = tab.buf.head();
        let index = self
            .search
            .index
            .filter(|&i| {
                tab.buf
                    .regions
                    .last()
                    .is_some_and(|r| r.range() == results.items[i].region.range())
            })
            .unwrap_or_else(|| {
                results
                    .items
                    .partition_point(|hit| hit.region.range().end <= head)
                    % results.items.len()
            });
        let hits = if all {
            &results.items[..]
        } else {
            &results.items[index..=index]
        };
        let count = hits.len();
        let replacements = hits.iter().rev().map(|hit| {
            (
                hit.region.range(),
                results.replacement(
                    hit,
                    &self.replace_text,
                    self.find_regex,
                    self.preserve_case && !self.find_case,
                ),
            )
        });
        tab.buf.replace_ranges(replacements, self.time * 1000.0);
        self.set_status(&format!("Replaced {count} occurrence(s)"));
        self.after_edit(ctx);
        self.run_find(ctx);
    }

    // --------------------------------------------------------------- overlay

    pub fn open_overlay(&mut self, mode: OverlayMode, ctx: &egui::Context) {
        let all = match mode {
            OverlayMode::Files | OverlayMode::Projects => self.file_items(),
            OverlayMode::Commands => self.command_items(),
            OverlayMode::Symbols => self.symbol_items(),
        };
        let mut overlay = Overlay::new(mode, all);
        overlay.state.request_focus();
        self.overlay = Some(overlay);
        self.focus(ctx, crate::ui::overlay_id());
    }

    pub fn close_overlay(&mut self, ctx: &egui::Context) {
        self.overlay = None;
        self.focus_editor(ctx);
    }

    pub fn overlay_activate(&mut self, selected: Option<usize>, ctx: &egui::Context) {
        let Some(overlay) = self.overlay.take() else {
            return;
        };
        self.focus_editor(ctx);
        let query = overlay.state.query().trim();
        if overlay.mode == OverlayMode::Files {
            if let Some(rest) = query.strip_prefix(':') {
                if let Ok(n) = rest.trim().parse::<usize>() {
                    if n > 0 {
                        self.goto_line(n - 1);
                    }
                    return;
                }
            }
            // A plain path that exists opens directly.
            let p = PathBuf::from(query);
            if query.contains('/') && (p.is_file() || p.is_dir()) {
                self.open_path(&p, ctx);
                return;
            }
        }
        if let Some(item) = selected.and_then(|id| overlay.candidates.get(id)) {
            self.run(item.cmd.clone(), ctx);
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
        let mut state = crate::syntax::LexState::default();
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
                            cmd: Cmd::OpenFolder(rel.clone()),
                        });
                        if depth < 2 {
                            stack.push((p.clone(), depth + 1));
                        }
                    } else {
                        out.push(Item {
                            label: name,
                            detail: rel,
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
                cmd: Cmd::OpenPath(abs),
            });
        }
        out
    }

    // ------------------------------------------------------------- side bar

    /// Rebuild the flat side-bar listing: folders (expandable) then open files.
    pub fn refresh_side(&mut self) {
        let mut rows: Vec<SideRow> = Vec::new();
        let opened: Vec<_> = self
            .tabs
            .iter()
            .filter_map(|tab| tab.buf.path.as_ref())
            .collect();
        if !opened.is_empty() {
            rows.push(SideRow {
                label: "OPEN FILES".to_owned(),
                path: None,
                depth: 0,
                dir: false,
                open: false,
            });
            rows.extend(opened.into_iter().map(|path| SideRow {
                label: t_name(path),
                path: Some(path.clone()),
                depth: 1,
                dir: false,
                open: false,
            }));
        }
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
                    let is_open = self.side_open_dirs.contains(&p);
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
