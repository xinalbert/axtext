//! The command layer: every `Cmd` from the keymap, the overlay or the panel
//! buttons runs through here, plus the raw editing intents.
//!
//! Names and shortcuts follow the macOS keymap measured in `MECHANICS.md` §3;
//! the behaviour is written from scratch.

use crate::buffer::{Buffer, Pt, Region};
use crate::cmd::{Cmd, Intent, Item, Overlay, OverlayMode, PanelKind};
use crate::grammars::Selection;
use crate::search::Navigation;
use crate::syntax::Lang;
use crate::ui::{file_name, App, Prompt, SideRow, Tab, PAGE_ROWS};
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
        MoveToNewWindow,
        CloseWindow,
        SplitRight,
        SplitDown,
        FocusOtherPane,
        CloseSplit,
        FontLarger,
        FontSmaller,
        FontReset,
        ToggleMinimap,
        ToggleRulers,
        ToggleWordWrap,
        ToggleCentered,
        ToggleWhitespace,
        ToggleIndentGuides,
        ToggleFold,
        ToggleTheme,
        SelectSyntax,
        SelectLanguage,
        OpenSettings,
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
                self.status = self.locale.text("status-document-read-only").into_owned();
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
                        t.buf.extend_selection(p);
                    } else {
                        t.buf.set_single_caret(p);
                    }
                    t.buf.reveal = Some(p);
                }
                Intent::BeginDrag(p) => t.buf.set_single_caret(*p),
                Intent::AddCaret(p) => t.buf.toggle_caret(*p),
                Intent::RectSelect(anchor, head) => t.buf.rectangular_select(*anchor, *head),
                Intent::DragTo(p) => t.buf.extend_selection(*p),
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
        if !text_w.is_finite() || text_w <= 0.0 {
            return;
        }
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
        if self.run_settings_command(&cmd, ctx) {
            return;
        }
        let preference = match &cmd {
            FontLarger | FontSmaller | FontReset => Some("font_size"),
            ToggleMinimap => Some("hide_minimap"),
            ToggleRulers => Some("show_rulers"),
            ToggleWordWrap => Some("word_wrap"),
            ToggleCentered => Some("draw_centered"),
            ToggleWhitespace => Some("draw_white_space"),
            ToggleIndentGuides => Some("show_indent_guides"),
            ToggleTheme => Some("theme"),
            ToggleSideBar => Some("side_bar_visible"),
            TogglePanel => Some("panel_visible"),
            SetLanguage(_) => Some("interface_language"),
            _ => None,
        };
        let now = self.time * 1000.0;
        if self.is_saving() && matches!(cmd, Save | SaveAs | SaveAll) {
            self.set_message("status-other-save");
            return;
        }
        if cmd.edits_document() && self.tabs.get(self.cur).is_some_and(Tab::is_read_only) {
            self.set_message("status-document-read-only");
            return;
        }
        match cmd {
            OpenSettings => self.open_settings(ctx),
            New => {
                self.tabs.push(Tab::new(Buffer::untitled(&self.settings)));
                self.cur = self.tabs.len() - 1;
                self.after_edit(ctx);
                self.set_message("status-new");
            }
            Open => {
                let mut dialog = rfd::FileDialog::new().set_title(self.locale.text("cmd-open"));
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
                    if let Some(path) = rfd::FileDialog::new().set_title(self.locale.text("cmd-open-folder")).pick_folder() {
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
                        self.set_message("status-show-folder");
                    } else {
                        self.set_message("status-missing-folder");
                    }
                }
            }
            OpenPath(name) => self.open_path(Path::new(&name), ctx),
            Save => self.save_current(ctx),
            SaveAs => self.save_current_as(ctx),
            SaveAll => self.save_all(ctx),
            FileFormat => self.set_file_format_open(true),
            Reload => self.request_reload(Option::None, ctx),
            CancelOpen => self.cancel_loads(),
            PreviousPage => self.change_page(false, ctx),
            NextPage => self.change_page(true, ctx),
            ToggleReadOnly => {
                let tab = &mut self.tabs[self.cur];
                tab.locked = !tab.locked;
                let locked = tab.is_read_only();
                self.set_message(if locked {
                    "status-document-read-only"
                } else {
                    "status-edit-enabled"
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
                if t.buf.regions().iter().all(|r| r.is_empty()) {
                    t.buf.select_all();
                }
                t.buf.split_selection_into_lines();
            }
            AddNextOccurrence => {
                let Some(t) = self.tabs.get_mut(self.cur) else {
                    return;
                };
                if t.buf.find_under_expand(false).is_none() {
                    self.set_message("status-no-more");
                }
            }
            SkipOccurrence => {
                let Some(t) = self.tabs.get_mut(self.cur) else {
                    return;
                };
                if t.buf.find_under_expand(true).is_none() {
                    self.set_message("status-nothing-skip");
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
                        self.set_message("status-select-narrow");
                    } else if !results.items.is_empty() {
                        let count = results.items.len();
                        let tab = &mut self.tabs[self.cur];
                        tab.buf
                            .set_regions(results.items.iter().map(|hit| hit.region).collect());
                        self.search.index = Option::None;
                        self.focus_editor(ctx);
                        self.set_status(&self.locale.with("status-selected", [("count", count.into())]));
                    }
                }
            }
            ReplaceCurrent => self.replace_current(false, ctx),
            ReplaceAll => self.replace_current(true, ctx),
            ToggleCaseSensitive => {
                self.find_case = !self.find_case;
                self.preview_find(ctx);
                self.set_message(if self.find_case {
                    "status-case-on"
                } else {
                    "status-case-off"
                });
            }
            ToggleWholeWord => {
                self.find_word = !self.find_word;
                self.preview_find(ctx);
                self.set_message(if self.find_word {
                    "status-word-on"
                } else {
                    "status-word-off"
                });
            }
            ToggleRegex => {
                self.find_regex = !self.find_regex;
                self.preview_find(ctx);
            }
            TogglePreserveCase => {
                self.preserve_case = !self.preserve_case;
                self.set_message(if self.preserve_case {
                    "status-preserve-on"
                } else {
                    "status-preserve-off"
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
                let tab = &self.tabs[self.cur];
                self.log_line(&self.locale.with("console-view", [
                    ("count", tab.buf.lines().len().into()),
                    ("name", tab.display_name(self.locale).into()),
                ]));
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
            MoveToNewWindow => {
                self.move_to_new_window(self.tabs[self.cur].id, ctx);
            }
            CloseWindow => self.request_close_window(ctx),
            SplitRight => self.split_editor(crate::ui::split::Direction::Right, ctx),
            SplitDown => self.split_editor(crate::ui::split::Direction::Down, ctx),
            FocusOtherPane => {
                if let Some(split) = &self.split {
                    self.activate_split_pane(1 - split.active, ctx);
                }
            }
            CloseSplit => self.split = None,
            MoveFileRight => self.move_tab(1),
            FontLarger => self.zoom_font(1.0, ctx),
            FontSmaller => self.zoom_font(-1.0, ctx),
            FontReset => {
                self.settings.font_size = crate::prefs::Settings::default().font_size;
                self.zoom_font(0.0, ctx);
            }
            ToggleMinimap => {
                self.settings.hide_minimap = !self.settings.hide_minimap;
                self.layout_dirty = true;
                self.set_message(if self.settings.hide_minimap {
                    "status-minimap-hidden"
                } else {
                    "status-minimap-shown"
                });
            }
            ToggleRulers => self.settings.show_rulers = !self.settings.show_rulers,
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
                self.set_message(if self.settings.wrap_enabled() {
                    "status-wrap-on"
                } else {
                    "status-wrap-off"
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
                self.settings.show_indent_guides = Some(!self.settings.indent_guides_enabled());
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
                self.set_message(match self.pal.appearance {
                    crate::theme::Scheme::Light => "status-light-theme",
                    crate::theme::Scheme::Dark => "status-dark-theme",
                });
            }
            SelectSyntax => self.open_overlay(OverlayMode::Syntax, ctx),
            SelectLanguage => self.open_overlay(OverlayMode::Language, ctx),
            SetLanguage(language) => self.apply_language(language),
            SetSyntax(selection) => {
                let tab = &mut self.tabs[self.cur];
                tab.syntax = selection;
                let name = tab.grammar_scope(&self.grammars).map_or_else(
                    || self.locale.text("syntax-plain"),
                    |scope| std::borrow::Cow::Borrowed(self.grammars.name(Some(scope))),
                );
                self.set_status(&self.locale.with("status-syntax", [("name", name.as_ref().into())]));
            }
            CopyPath => {
                if let Some(b) = self.buf() {
                    let p = b
                        .path
                        .as_ref()
                        .map(|x| x.display().to_string())
                        .unwrap_or_else(|| b.name());
                    ctx.copy_text(p);
                    self.set_message("status-copied-path");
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
            Quit => self.request_quit(ctx),
        }
        if let (Some(key), Some(path)) = (preference, &self.preferences_path) {
            if let Err(error) = self.settings.save_override(path, key) {
                eprintln!("could not save {} to {}: {error}", key, path.display());
                self.set_message("preferences-not-saved");
            }
        }
        self.sync_split();
        ctx.request_repaint();
    }

    /// After any change that moves carets or text: re-layout, keep the caret
    /// in view and mark the tab dirty.
    pub(crate) fn after_edit(&mut self, ctx: &egui::Context) {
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
        self.set_status(&self.locale.with("status-font", [("size", self.settings.font_size.into())]));
    }

    pub(crate) fn goto_line(&mut self, line: usize) {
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

    fn copy_selection(&mut self, ctx: &egui::Context) {
        let Some(b) = self.buf() else {
            return;
        };
        if b.regions().iter().all(|r| r.is_empty()) {
            if self.settings.copy_with_empty_selection {
                let head = b.head();
                let text = b.line_text(head.line).to_string();
                ctx.copy_text(text);
                self.set_message("status-copied-line");
            }
            return;
        }
        let text = b.selection_text();
        ctx.copy_text(text);
        self.set_message("status-copied");
    }

    fn caret_edge(&mut self, to_end: bool, extend: bool) {
        let Some(t) = self.tabs.get_mut(self.cur) else {
            return;
        };
        let mut out = Vec::with_capacity(t.buf.regions().len());
        for r in t.buf.regions() {
            let line = r.head.line;
            let col = if to_end { t.buf.line_len(line) } else { 0 };
            let p = t.buf.clamp(Pt::new(line, col));
            out.push(if extend {
                Region::sel(r.anchor, p)
            } else {
                Region::caret(p)
            });
        }
        t.buf.set_regions(out);
        self.layout_dirty = true;
        self.scroll_to_caret();
    }

    fn caret_word(&mut self, dir: i32, extend: bool) {
        let Some(t) = self.tabs.get_mut(self.cur) else {
            return;
        };
        let mut out = Vec::with_capacity(t.buf.regions().len());
        for r in t.buf.regions() {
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
        t.buf.set_regions(out);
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
        t.buf.set_regions(vec![if extend {
            Region::sel(anchor, target)
        } else {
            Region::caret(target)
        }]);
        self.scroll_to_caret();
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
        let found = command_list().into_iter().find(|cmd| {
            let (id, _) = cmd.describe();
            [self.locale, crate::i18n::Locale::English].into_iter().any(|locale| {
                let label = locale.text(id);
                label.eq_ignore_ascii_case(want)
                    || format!("{label}  ·  {}", locale.text(cmd.group())).eq_ignore_ascii_case(want)
            })
        });
        match found {
            Some(cmd) => self.run(cmd, ctx),
            None => self.log_line(&self.locale.with("console-unknown", [("input", want.into())])),
        }
    }

    fn open_find(&mut self, replace: bool, ctx: &egui::Context) {
        if self.settings.find_selected_text && !self.find_regex && self.focused_field(ctx).is_none()
        {
            if let Some(buffer) = self.buf().filter(|buffer| buffer.regions().len() == 1) {
                let range = buffer.regions()[0].range();
                if range.start.line == range.end.line
                    && (1..120).contains(&(range.end.col - range.start.col))
                {
                    self.find_text = buffer.selection_text();
                }
            }
        }
        self.panel_open = true;
        self.settings.panel_visible = true;
        self.panel = if replace {
            PanelKind::Replace
        } else {
            PanelKind::Find
        };
        let id = crate::ui::find_id();
        self.focus(ctx, id);
        let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(self.find_text.chars().count()),
            )));
        state.store(ctx, id);
        self.preview_find(ctx);
    }

    pub fn run_find(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get(self.cur) else {
            return;
        };
        let key = crate::search::Key {
            document: tab.document_version(),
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

    pub fn preview_find(&mut self, ctx: &egui::Context) {
        let point = self.tabs[self.cur]
            .buf
            .regions()
            .last()
            .unwrap()
            .range()
            .start;
        self.run_find(ctx);
        if self.panel_open && matches!(self.panel, PanelKind::Find | PanelKind::Replace) {
            self.search.request_navigation(Navigation::AtOrAfter(point));
            self.apply_find_navigation(ctx);
        }
    }

    pub fn apply_find_navigation(&mut self, ctx: &egui::Context) {
        let tab = &mut self.tabs[self.cur];
        if !self.search.is_for_document(tab.document_version()) {
            return;
        }
        if let Some((index, region)) = self.search.take_navigation() {
            tab.buf.set_regions(vec![region]);
            self.search.index = Some(index);
            self.scroll_to_caret();
            ctx.request_repaint();
        }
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
        if self
            .search
            .matches
            .as_ref()
            .is_some_and(|matches| matches.items.is_empty())
        {
            self.set_message("find-none");
            return;
        }
        let regions = self.tabs[self.cur].buf.regions();
        let region = regions.last().unwrap();
        let range = region.range();
        let current_zero_width = region.is_empty() && self.search.current_index(regions).is_some();
        let direction = if !forward {
            Navigation::Before(range.start)
        } else if current_zero_width {
            Navigation::After(range.end)
        } else {
            Navigation::AtOrAfter(range.end)
        };
        self.search.request_navigation(direction);
        self.apply_find_navigation(ctx);
    }

    fn replace_current(&mut self, all: bool, ctx: &egui::Context) {
        self.run_find(ctx);
        let Some(results) = &self.search.matches else {
            return;
        };
        if results.items.is_empty() {
            self.set_message("find-none");
            return;
        }
        if all && results.limited {
            self.set_message("status-replace-narrow");
            return;
        }
        let tab = &mut self.tabs[self.cur];
        let hits = if all {
            &results.items[..]
        } else {
            let region = tab.buf.regions().last().unwrap();
            let index = results
                .index_of(region.range())
                .or_else(|| results.navigate(Navigation::AtOrAfter(region.head)))
                .unwrap();
            &results.items[index..=index]
        };
        let count = hits.len();
        let zero_width = hits[0].region.is_empty();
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
        let end = tab
            .buf
            .replace_ranges(replacements, self.time * 1000.0)
            .unwrap();
        if !all {
            tab.buf.set_single_caret(end);
        }
        self.set_status(&self.locale.with("status-replaced", [("count", count.into())]));
        self.after_edit(ctx);
        self.run_find(ctx);
        if !all {
            self.search.request_navigation(if zero_width {
                Navigation::After(end)
            } else {
                Navigation::AtOrAfter(end)
            });
            self.apply_find_navigation(ctx);
        }
    }

    // --------------------------------------------------------------- overlay

    pub fn open_overlay(&mut self, mode: OverlayMode, ctx: &egui::Context) {
        let all = match mode {
            OverlayMode::Files => self.file_items(),
            OverlayMode::Commands => self.command_items(),
            OverlayMode::Symbols => self.symbol_items(),
            OverlayMode::Syntax => {
                let mut choices: Vec<_> = self
                    .grammars
                    .choices()
                    .map(|(scope, name)| Item {
                        label: name.to_owned(),
                        detail: scope.to_owned(),
                        cmd: Cmd::SetSyntax(Selection::Grammar(scope.to_owned())),
                    })
                    .collect();
                choices.sort_by(|left, right| left.label.cmp(&right.label));
                let automatic = Item {
                    label: self.locale.text("syntax-automatic").into_owned(),
                    detail: String::new(),
                    cmd: Cmd::SetSyntax(Selection::Auto),
                };
                let plain = Item {
                    label: self.locale.text("syntax-plain").into_owned(),
                    detail: String::new(),
                    cmd: Cmd::SetSyntax(Selection::Plain),
                };
                [automatic, plain].into_iter().chain(choices).collect()
            }
            OverlayMode::Language => crate::i18n::Language::CHOICES
                .into_iter()
                .map(|language| Item {
                    label: self.locale.text(language.label()).into_owned(),
                    detail: if self.settings.interface_language == language {
                        self.locale.text("language-current").into_owned()
                    } else {
                        String::new()
                    },
                    cmd: Cmd::SetLanguage(language),
                })
                .collect(),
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
                let (id, key) = c.describe();
                let label = self.locale.text(id);
                let group = self.locale.text(c.group());
                Item {
                    label: if group.is_empty() {
                        label.into_owned()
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
                    detail: self.locale.with("item-line", [("line", (i + 1).into())]).into_owned(),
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
                detail: self.locale.with("item-recent", [("path", abs.as_str().into())]).into_owned(),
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
                label: self.locale.text("open-files").into_owned(),
                path: None,
                depth: 0,
                dir: false,
                open: false,
            });
            rows.extend(opened.into_iter().map(|path| SideRow {
                label: file_name(path),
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

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}
