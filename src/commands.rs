//! The command layer: every `Cmd` from the keymap, the overlay or the panel
//! buttons runs through here, plus the raw editing intents.
//!
//! Names and shortcuts follow the macOS keymap measured in `MECHANICS.md` §3;
//! the behaviour is written from scratch.

mod find;
mod navigation;
pub(crate) mod prompts;

use crate::buffer::{Buffer, Region};
use crate::cmd::{Cmd, Intent, OverlayMode, PanelKind};
use crate::prefs::is_bidi_control;
use crate::syntax::Lang;
use crate::ui::{App, Prompt, Tab};
use std::path::Path;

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

impl App {
    // ------------------------------------------------------------- the intents

    /// Apply caret / scroll / text intents to the current buffer.
    pub fn apply_intents(&mut self, intents: &[Intent]) {
        if intents.is_empty() || self.table_preview_active() {
            return;
        }
        let now = self.time * 1000.0;
        let view_h = self.view_h();
        let text_w = self.reg.text.width();
        let settings_tab = self.settings_active();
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
                    | Intent::InsertTab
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
                Intent::InsertTab => {
                    if !t.buf.jump_snippet(false)
                        && (settings_tab || !t.buf.expand_snippet(&self.settings.snippets, now))
                    {
                        t.buf.insert_tab(now);
                    }
                }
                Intent::PreviousSnippetStop => {
                    follow_edit |= t.buf.jump_snippet(true);
                }
                Intent::CancelSnippet => t.buf.cancel_snippet(),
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

    pub(crate) fn available_command(&self, cmd: &Cmd) -> bool {
        if let Cmd::RunPlugin(name) = cmd {
            return self.available_plugin(name);
        }
        if matches!(cmd, Cmd::ToggleConsole) && self.settings_active() {
            return false;
        }
        if !self.table_preview_allows_command(cmd) {
            return false;
        }
        let has_document = !self.tabs.is_empty();
        if self.comparison_active() {
            cmd.available_in_comparison(has_document)
        } else {
            has_document || !cmd.requires_document()
        }
    }

    pub fn run(&mut self, cmd: Cmd, ctx: &egui::Context) {
        if matches!(cmd, Cmd::SelectTab(index) if index >= self.visible_tabs().count()) {
            return;
        }
        if !self.available_command(&cmd) {
            return;
        }
        if self.comparison_active() {
            if matches!(cmd, Cmd::Close) {
                if self.file_comparison_active() {
                    self.close_file_comparison(ctx);
                } else {
                    self.close_git_diff(ctx);
                }
                return;
            }
            if matches!(cmd, Cmd::New | Cmd::OpenSettings | Cmd::NextFile | Cmd::PrevFile | Cmd::SelectTab(_)) {
                self.source_control.diff_active = false;
                self.blur_file_comparison();
            }
        }
        if let Some(tab) = self.tabs.get_mut(self.cur) { tab.sync_editing_language(&self.grammars); }
        use Cmd::*;
        if self.run_settings_command(&cmd, ctx) {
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
            CompareFiles => self.pick_comparison_files(ctx),
            ToggleTablePreview => self.toggle_table_preview(ctx),
            OpenSettings => self.open_settings(ctx),
            About => self.open_about(ctx),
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
                let Some(tab) = self.tabs.get_mut(self.cur) else {
                    return;
                };
                if tab.buf.regions().iter().all(Region::is_empty) {
                    if !self.settings.copy_with_empty_selection {
                        return;
                    }
                    let Some(text) = tab.buf.cut_lines(now) else {
                        return;
                    };
                    ctx.copy_text(text);
                    self.set_message("status-cut-lines");
                } else {
                    ctx.copy_text(tab.buf.selection_text());
                    tab.buf.delete_selection(now);
                    self.set_message("status-cut");
                }
                self.after_edit(ctx);
            }
            Copy => self.copy_selection(ctx),
            RequestPaste => ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste),
            RemoveBidiControls => {
                let removed = self
                    .tabs
                    .get_mut(self.cur)
                    .map_or(0, |tab| tab.buf.remove_bidi_controls(now));
                if removed > 0 {
                    self.set_status(
                        &self
                            .locale
                            .with("status-bidi-controls-removed", [("count", removed.into())]),
                    );
                    self.after_edit(ctx);
                } else {
                    self.set_message("status-no-bidi-controls");
                }
            }
            Paste(text) => {
                let text = if self.settings.remove_bidi_controls_on_paste {
                    text.chars().filter(|ch| !is_bidi_control(*ch)).collect()
                } else {
                    text
                };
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
            LineTool(tool) => {
                if let Some(t) = self.tabs.get_mut(self.cur) {
                    t.buf.apply_line_tool(tool, now);
                }
                self.after_edit(ctx);
            }
            EditLineRange { start, end, edit } => {
                if let Some(t) = self.tabs.get_mut(self.cur) {
                    t.buf.edit_line_range(edit, start..end, now);
                }
                self.after_edit(ctx);
            }
            ReplaceSpans { spans, text } => {
                if let Some(t) = self.tabs.get_mut(self.cur) {
                    t.buf.replace_ranges(
                        spans
                            .into_iter()
                            .rev()
                            .map(|(start, end)| (start..end, text.as_str())),
                        now,
                    );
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
            FindInLargeFile => self.open_preview_search(ctx),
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
            PluginPalette => self.open_overlay(OverlayMode::Plugins, ctx),
            RunExternalCommand => self.open_overlay(OverlayMode::ExternalCommands, ctx),
            LaunchExternalCommand(name) => self.launch_external_command(&name, ctx),
            StopExternalCommand => self.stop_external_command(),
            GotoLine => self.open_prompt(Prompt::GotoLine, ctx),
            ShowGit => {
                if self.settings.git_enabled { self.show_source_control(ctx); }
            }
            ToggleSideBar => {
                self.side_open = !self.side_open;
                self.settings.side_bar_visible = self.side_open;
                self.refresh_side();
            }
            TogglePanel => {
                if !self.panel_open && self.tabs.is_empty() {
                    if self.output_lines.is_empty() {
                        return;
                    }
                    self.panel = PanelKind::Output;
                }
                self.panel_open = !self.panel_open;
                self.settings.panel_visible = self.panel_open;
                if !self.panel_open {
                    self.search.clear();
                    self.focus_editor(ctx);
                } else if matches!(self.panel, PanelKind::Find | PanelKind::Replace) {
                    self.focus(ctx, crate::ui::find_id());
                }
            }
            ShowOutput => self.show_output(),
            ToggleConsole => self.toggle_console(ctx),
            RunPlugin(name) => self.run_plugin(&name, ctx),
            ReloadPlugins => self.refresh_plugins(ctx, true),
            OpenPluginsFolder => self.open_plugins_folder(),
            NextFile | PrevFile | SelectTab(_) => {
                let tabs: Vec<_> = self.visible_tabs().map(|(_, tab)| tab.id).collect();
                let count = tabs.len();
                let current = tabs.iter().position(|id| Some(*id) == self.active_tab_id()).unwrap_or(0);
                let index = match cmd {
                    SelectTab(index) => index,
                    PrevFile => (current + count - 1) % count,
                    _ => (current + 1) % count,
                };
                self.select_tab(tabs[index], ctx);
            }
            MoveFileLeft => self.move_tab(-1),
            MoveToNewWindow => {
                self.move_to_new_window(self.active_tab_id().unwrap(), ctx);
            }
            CloseWindow => self.request_close_window(ctx),
            SplitRight => self.split_editor(crate::ui::split::Direction::Right, ctx),
            SplitDown => self.split_editor(crate::ui::split::Direction::Down, ctx),
            FocusOtherPane => {
                if let Some(split) = self.visible_split() {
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
                self.pal = crate::theme::Palette::configured(&self.settings);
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
                tab.buf.cancel_snippet();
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
            } else {
                self.preferences_did_save(ctx);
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

    fn zoom_font(&mut self, delta: f32, ctx: &egui::Context) {
        self.settings.font_size = (self.settings.font_size + delta).clamp(6.0, 64.0);
        for t in &mut self.tabs {
            t.doc = crate::paint::new_doc();
        }
        self.measure(ctx);
        self.set_status(&self.locale.with("status-font", [("size", self.settings.font_size.into())]));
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


}
