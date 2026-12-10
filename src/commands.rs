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
use crate::ui::{App, Prompt, Tab};
use std::path::{Path, PathBuf};

/// The commands the palette offers, in the order they are listed.
fn command_list() -> Vec<Cmd> {
    use Cmd::*;
    vec![
        New,
        Open,
        OpenFolder(None),
        Save,
        SaveAs,
        SaveAll,
        FileFormat,
        Reload,
        CancelOpen,
        ToggleReadOnly,
        Close,
        CloseAll,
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
        FindInFiles,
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
        ShowGit,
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
        ToggleCodeOutline,
        ToggleOutlineFollow,
        ToggleOutlineBrackets,
        ToggleRulers,
        ToggleWordWrap,
        ToggleCentered,
        ToggleWhitespace,
        SelectWhitespace,
        ToggleLineEndings,
        ToggleControlCharacters,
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
        Lang::Python | Lang::Shell | Lang::Yaml | Lang::Markdown | Lang::R => "#",
        Lang::Html => "<!--",
        _ => "//",
    }
}

// All desktop editor windows run on the same UI thread.
thread_local! {
    static KILLED_TEXT: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

fn caret_y(tab: &Tab, point: Pt, row_h: f32) -> f32 {
    tab.doc.y_of(point.line)
        + tab.doc.galley(point.line).map_or(0.0, |galley| {
            crate::paint::caret_rect(galley, tab.doc.galley_column(point.line, point.col), row_h)
                .top()
                .max(0.0)
        })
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
        t.sync_editing_language(&self.grammars);
        let doc_h = t.doc.total_height();
        let read_only = t.is_read_only();
        let mut follow_edit = false;
        for it in intents {
            let edits_document = matches!(
                it,
                Intent::Insert(_)
                    | Intent::CommitIme(_)
                    | Intent::DeleteIme { .. }
                    | Intent::Backspace
                    | Intent::Delete
                    | Intent::DeleteToLineStart
                    | Intent::KillToLineEnd
                    | Intent::Yank
                    | Intent::OpenLine
                    | Intent::Transpose
                    | Intent::Enter
            );
            if read_only && edits_document {
                self.status = self.locale.text("status-document-read-only").into_owned();
                self.status_until = self.time + 3.0;
                continue;
            }
            follow_edit |= edits_document;
            match it {
                Intent::Cmd(_) => unreachable!("command routed through process_input"),
                Intent::Insert(s) => t.buf.type_text(s, now),
                Intent::CommitIme(s) => t.buf.insert_transaction(s, now),
                Intent::DeleteIme { before, after } => t.buf.delete_ime(*before, *after, now),
                Intent::Backspace => t.buf.backspace(now),
                Intent::Delete => t.buf.delete_forward(now),
                Intent::DeleteToLineStart => t.buf.delete_to_line_start(now),
                Intent::KillToLineEnd => {
                    if let Some(text) = t.buf.kill_to_line_end(now) {
                        KILLED_TEXT.set(text);
                    }
                }
                Intent::Yank => KILLED_TEXT.with_borrow(|text| {
                    if !text.is_empty() {
                        t.buf.insert_transaction(text, now);
                    }
                }),
                Intent::OpenLine => t.buf.open_line(now),
                Intent::Transpose => t.buf.transpose_graphemes(now),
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
                Intent::SelectRegions(regions) => t.buf.set_regions(regions.clone()),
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
        let y = caret_y(t, head, row_h);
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

    fn page(&mut self, forward: bool, extend: bool) {
        let page = self.view_h();
        let row_h = self.row_h.max(1.0);
        let dir = if forward { 1.0 } else { -1.0 };
        let Some(t) = self.tabs.get_mut(self.cur) else {
            return;
        };
        let last_line = t.buf.lines().len() - 1;
        let max = (t.doc.total_height() - page).max(0.0);
        t.buf.scroll_y = (t.buf.scroll_y + dir * page).clamp(0.0, max);
        let regions = t.buf.regions().iter().map(|region| {
            let head = region.head;
            let point = if t.doc.line_count() == t.buf.lines().len() {
                let y = caret_y(t, head, row_h) + dir * page;
                let line = t.doc.line_at_y(y);
                let col = if line == head.line && t.doc.rows_of(line) > 1 {
                    t.doc.galley(line).map_or(head.col, |galley| {
                        let x = crate::paint::caret_rect(galley, t.doc.galley_column(line, head.col), row_h).left();
                        let display_col = crate::paint::column_at(galley, x, y - t.doc.y_of(line) + row_h * 0.5);
                        t.doc.buffer_column(line, display_col)
                    })
                } else {
                    head.col
                };
                Pt::new(line, col)
            } else {
                let rows = (page / row_h).max(1.0) as isize;
                let step = if forward { rows } else { -rows };
                Pt::new(head.line.saturating_add_signed(step).min(last_line), head.col)
            };
            let point = t.buf.snap_grapheme(point);
            if extend {
                Region::sel(region.anchor, point)
            } else {
                Region::caret(point)
            }
        }).collect();
        t.buf.set_regions(regions);
        self.layout_dirty = true;
        self.scroll_to_caret();
    }

    pub(crate) fn scroll_page_or_edge(&mut self, forward: bool, edge: bool) {
        let page = self.view_h();
        let Some(t) = self.tabs.get_mut(self.cur) else {
            return;
        };
        let max = (t.doc.total_height() - page).max(0.0);
        t.buf.scroll_y = match (forward, edge) {
            (true, true) => max,
            (false, true) => 0.0,
            (true, false) => (t.buf.scroll_y + page).min(max),
            (false, false) => (t.buf.scroll_y - page).max(0.0),
        };
    }

    pub(crate) fn scroll_center_caret(&mut self) {
        let page = self.view_h();
        let row_h = self.row_h.max(1.0);
        let Some(t) = self.tabs.get_mut(self.cur) else {
            return;
        };
        let head = t.buf.head();
        t.show_line(head.line);
        let y = caret_y(t, head, row_h);
        let max = (t.doc.total_height() - page).max(0.0);
        t.buf.scroll_y = (y + (row_h - page) * 0.5).clamp(0.0, max);
    }

    // ---------------------------------------------------------------- run one

    pub fn run(&mut self, cmd: Cmd, ctx: &egui::Context) {
        if let Some(tab) = self.tabs.get_mut(self.cur) { tab.sync_editing_language(&self.grammars); }
        if matches!(cmd, Cmd::CloseAll) {
            self.source_control.diff_open = false;
            self.source_control.diff_active = false;
        }
        if self.source_control.diff_active {
            if matches!(cmd, Cmd::Close) {
                self.close_git_diff(ctx);
                return;
            }
            if matches!(cmd, Cmd::New | Cmd::OpenSettings | Cmd::NextFile | Cmd::PrevFile | Cmd::CloseAll) {
                self.source_control.diff_active = false;
            } else if cmd.requires_document() {
                return;
            }
        }
        use Cmd::*;
        if self.run_settings_command(&cmd, ctx) {
            return;
        }
        if cmd.requires_document() && self.tabs.is_empty() {
            return;
        }
        let preference = match &cmd {
            FontLarger | FontSmaller | FontReset => Some("font_size"),
            ToggleMinimap => Some("hide_minimap"),
            ToggleCodeOutline => Some("code_outline"),
            ToggleOutlineFollow => Some("outline_follow_editor"),
            ToggleOutlineBrackets => Some("outline_show_brackets"),
            ToggleRulers => Some("show_rulers"),
            ToggleWordWrap => Some("word_wrap"),
            ToggleCentered => Some("draw_centered"),
            ToggleWhitespace | SetWhitespace(_) => Some("draw_white_space"),
            ToggleLineEndings => Some("show_line_endings"),
            ToggleControlCharacters => Some("show_control_characters"),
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
            FileAction(action) => self.run_file_action(action, ctx),
            OpenSettings => self.open_settings(ctx),
            New => {
                self.tabs.push(Tab::new(Buffer::untitled(&self.settings)));
                self.cur = self.tabs.len() - 1;
                self.after_edit(ctx);
                self.focus_editor(ctx);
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
                if let Some(paths) = dialog.pick_files() {
                    self.open_paths(paths, ctx);
                }
            }
            OpenFolder(folder) => {
                let folder = folder.or_else(|| {
                    let mut dialog = rfd::FileDialog::new().set_title(self.locale.text("cmd-open-folder"));
                    if let Some(folder) = self.folders.last() {
                        dialog = dialog.set_directory(folder);
                    }
                    dialog.pick_folder()
                });
                if let Some(path) = folder {
                    if path.is_dir() {
                        self.open_path(&path, ctx);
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
            CloseAll => self.close_all_tabs(ctx),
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
            FindInFiles => self.open_project_search(ctx),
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
                    self.search.clear();
                    self.settings.panel_visible = false;
                    self.focus_editor(ctx);
                }
            }
            GotoOverlay => self.open_overlay(OverlayMode::Files, ctx),
            CommandPalette => self.open_overlay(OverlayMode::Commands, ctx),
            GotoSymbol => self.open_overlay(OverlayMode::Symbols, ctx),
            GotoLine => self.open_prompt(Prompt::GotoLine, ctx),
            GotoLineNum(line) => self.goto_line(line),
            ShowGit => {
                if self.settings.git_enabled { self.show_source_control(ctx); }
            }
            ToggleSideBar => {
                self.side_open = !self.side_open;
                self.settings.side_bar_visible = self.side_open;
                self.refresh_side();
            }
            TogglePanel => {
                if self.tabs.is_empty() {
                    self.panel = PanelKind::Console;
                }
                self.panel_open = !self.panel_open;
                self.settings.panel_visible = self.panel_open;
                if self.panel_open {
                    let field = if matches!(self.panel, PanelKind::Console) {
                        crate::ui::console_id()
                    } else {
                        crate::ui::find_id()
                    };
                    self.focus(ctx, field);
                } else {
                    self.search.clear();
                    self.focus_editor(ctx);
                }
            }
            ShowConsole => {
                self.search.clear();
                self.panel_open = true;
                self.panel = PanelKind::Console;
                self.settings.panel_visible = true;
                if let Some(tab) = self.tabs.get(self.cur) {
                    self.log_line(&self.locale.with("console-view", [
                        ("count", tab.buf.lines().len().into()),
                        ("name", tab.display_name(self.locale).into()),
                    ]));
                }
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
            ToggleCodeOutline => {
                self.settings.code_outline = !self.settings.code_outline;
                self.layout_dirty = true;
            }
            ToggleOutlineFollow => self.settings.outline_follow_editor = !self.settings.outline_follow_editor,
            ToggleOutlineBrackets => self.settings.outline_show_brackets = !self.settings.outline_show_brackets,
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
                self.settings.draw_white_space = if self.settings.draw_white_space == crate::prefs::WhitespaceMode::None {
                    crate::prefs::WhitespaceMode::All
                } else { crate::prefs::WhitespaceMode::None };
            }
            SelectWhitespace => self.open_overlay(OverlayMode::Whitespace, ctx),
            SetWhitespace(mode) => self.settings.draw_white_space = mode,
            ToggleLineEndings => self.settings.show_line_endings = !self.settings.show_line_endings,
            ToggleControlCharacters => self.settings.show_control_characters = !self.settings.show_control_characters,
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
                if matches!(tab.syntax, crate::grammars::Selection::Auto) { tab.buf.lang = Lang::Plain; }
                tab.sync_editing_language(&self.grammars);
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
            PageUp => self.page(false, false),
            PageDown => self.page(true, false),
            PageUpSelect => self.page(false, true),
            PageDownSelect => self.page(true, true),
            Home => self.caret_edge(false, false),
            End => self.caret_edge(true, false),
            HomeSelect => self.caret_edge(false, true),
            EndSelect => self.caret_edge(true, true),
            WordLeft => self.caret_word(false, false, ctx.os()),
            WordRight => self.caret_word(true, false, ctx.os()),
            WordLeftSelect => self.caret_word(false, true, ctx.os()),
            WordRightSelect => self.caret_word(true, true, ctx.os()),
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
            self.reorder_tab(self.tabs[from].id, to);
        }
    }

    pub(crate) fn reorder_tab(&mut self, id: u64, target: usize) {
        let Some(from) = self.tabs.iter().position(|tab| tab.id == id) else {
            return;
        };
        let target = target.min(self.tabs.len() - 1);
        if from != target {
            let tab = self.tabs.remove(from);
            self.tabs.insert(target, tab);
        }
        self.cur = target;
        self.sync_split();
        self.layout_dirty = true;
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

    fn caret_word(&mut self, forward: bool, extend: bool, os: egui::os::OperatingSystem) {
        let Some(t) = self.tabs.get_mut(self.cur) else {
            return;
        };
        let mut out = Vec::with_capacity(t.buf.regions().len());
        for r in t.buf.regions() {
            let from = if !extend && !r.is_empty() {
                let rg = r.range();
                if forward {
                    rg.end
                } else {
                    rg.start
                }
            } else {
                r.head
            };
            let p = if !forward {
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
            } else if os == egui::os::OperatingSystem::Windows {
                t.buf.next_word_start(from)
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
        let anchor = t.buf.regions().last().map_or_else(|| t.buf.head(), |region| region.anchor);
        let last = t.buf.lines().len().saturating_sub(1);
        let end = Pt::new(last, t.buf.line_len(last));
        let target = if to_end { end } else { Pt::new(0, 0) };
        t.buf.set_regions(vec![if extend {
            Region::sel(anchor, target)
        } else {
            Region::caret(target)
        }]);
        self.layout_dirty = true;
        self.scroll_to_caret();
    }

    pub(crate) fn move_paragraph(&mut self, forward: bool, extend: bool, os: egui::os::OperatingSystem) {
        use egui::os::OperatingSystem::{Mac, Nix};
        let Some(t) = self.tabs.get_mut(self.cur) else {
            return;
        };
        let last = t.buf.lines().len() - 1;
        let regions = t.buf.regions().iter().map(|region| {
            let head = region.head;
            let end = t.buf.line_len(head.line);
            let line = match (os, forward) {
                (Mac | Nix, true) if head.col < end => head.line,
                (Mac, false) if head.col > 0 => head.line,
                (Nix, false) => head.line.saturating_sub(1),
                (_, true) => (head.line + 1).min(last),
                (_, false) if head.col > 0 => head.line,
                (_, false) => head.line.saturating_sub(1),
            };
            let col = if forward && (matches!(os, Mac | Nix) || line == head.line) {
                t.buf.line_len(line)
            } else {
                0
            };
            let target = Pt::new(line, col);
            if extend { Region::sel(region.anchor, target) } else { Region::caret(target) }
        }).collect();
        t.buf.set_regions(regions);
        self.layout_dirty = true;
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
            Prompt::OpenEncoded(_) => {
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

    pub fn preview_find(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get(self.cur) else { return };
        let point = tab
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
        let Some(tab) = self.tabs.get_mut(self.cur) else { return };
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
        let preserve_case = self.preserve_case && !self.find_case;
        let source = preserve_case.then(|| tab.buf.lines().clone());
        let replacements = hits.iter().rev().map(|hit| {
            (
                hit.region.range(),
                results.replacement(
                    hit,
                    &self.replace_text,
                    self.find_regex,
                    preserve_case,
                    source
                        .as_ref()
                        .map_or("", |lines| &lines[hit.region.range().start.line]),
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
            OverlayMode::Commands => self.command_items(ctx.os()),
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
            OverlayMode::Whitespace => crate::prefs::WhitespaceMode::ALL.into_iter().map(|mode| Item {
                label: self.locale.text(mode.message()).into_owned(),
                detail: if self.settings.draw_white_space == mode { self.locale.text("language-current").into_owned() } else { String::new() },
                cmd: Cmd::SetWhitespace(mode),
            }).collect(),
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

    pub fn command_items(&self, os: egui::os::OperatingSystem) -> Vec<Item> {
        command_list()
            .iter()
            .filter(|cmd| !cmd.requires_document() || !self.tabs.is_empty())
            .map(|c| {
                let (id, key) = c.describe();
                let key = match (os, c) {
                    (egui::os::OperatingSystem::Mac, Cmd::DeleteWordBack) => "⌥⌫",
                    (egui::os::OperatingSystem::Mac, Cmd::DeleteToWordEnd) => "⌥⌦",
                    (egui::os::OperatingSystem::Mac, _) => key,
                    (_, Cmd::SwapLineUp) => "Alt+Shift+↑",
                    (_, Cmd::SwapLineDown) => "Alt+Shift+↓",
                    (_, Cmd::WordLeft) => "Ctrl+←",
                    (_, Cmd::WordRight) => "Ctrl+→",
                    (_, Cmd::WordLeftSelect) => "Ctrl+Shift+←",
                    (_, Cmd::WordRightSelect) => "Ctrl+Shift+→",
                    (_, Cmd::DeleteWordBack) => "Ctrl+Backspace",
                    (_, Cmd::DeleteToWordEnd) => "Ctrl+Delete",
                    _ => key,
                };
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
        for (i, line) in b.lines().iter().enumerate() {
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
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}
