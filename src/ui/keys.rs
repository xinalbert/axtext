//! Keyboard shortcut dispatch and platform-specific editor bindings.

use super::{
    console_id, console_output_id, find_id, outline_id, overlay_id, project_search, prompt_id,
    replace_id, source_control, App,
};
use crate::cmd::{Cmd, Intent, PanelKind};
use egui::{os::OperatingSystem, Context, Key, Modifiers};

impl App {
    pub(super) fn on_key(&mut self, key: egui::Key, m: &Modifiers, repeat: bool, ctx: &egui::Context) {
        use Cmd::*;
        if key == Key::P && m.command && !m.alt && !m.shift && self.chord.is_none() {
            if !repeat {
                self.intents.push(Intent::Cmd(PluginPalette));
            }
            return;
        }
        let field = self.focused_field(ctx);
        let console_focused = field == Some(console_id()) || field == Some(console_output_id());
        if key == Key::Escape
            && !m.any()
            && self.console.open
            && !self.console.composing
            && (console_focused
                || (field.is_none() && ctx.memory(|memory| {
                    memory.had_focus_last_frame(console_id())
                        || memory.had_focus_last_frame(console_output_id())
                })))
        {
            self.focus_editor(ctx);
            return;
        }
        if console_focused {
            if key == Key::Tab && (!m.any() || m.shift_only()) {
                if field == Some(console_output_id()) && !m.shift {
                    self.focus(ctx, console_id());
                }
                let direction = if m.shift {
                    egui::FocusDirection::Previous
                } else {
                    egui::FocusDirection::None
                };
                ctx.memory_mut(|memory| memory.move_focus(direction));
            }
            return;
        }
        let mac = ctx.os() == egui::os::OperatingSystem::Mac;
        if self.chord.is_none() && self.preedit.is_empty() && self.editor_has_input(ctx) {
            if let Some(cmd) = self.settings.key_bindings.command(key, *m, mac) {
                self.intents.push(Intent::Cmd(cmd.clone()));
                return;
            }
            if !self.settings_active() {
                if let Some(definition) = self.settings.external_commands.for_key(key, *m, mac) {
                    if !repeat && definition.matches_file(self.buf().and_then(|buf| buf.path.as_deref())) {
                        self.intents.push(Intent::Cmd(LaunchExternalCommand(definition.name.clone())));
                    }
                    return;
                }
            }
        }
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

        if field == Some(prompt_id()) {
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

        if self.comparison_active() {
            if key == egui::Key::Escape && !m.any() {
                if self.file_comparison_active() {
                    self.close_file_comparison(ctx);
                } else {
                    self.close_git_diff(ctx);
                }
                return;
            }
            if !m.command { return; }
        }

        if self.table_preview_active() && !self.comparison_active() {
            if key == Key::Escape && !m.any() {
                self.intents.push(Intent::Cmd(ToggleTablePreview));
                return;
            }
            if !m.command || (field.is_some() && matches!(key, Key::A | Key::C | Key::V | Key::X | Key::Z | Key::Y)) {
                return;
            }
        }

        if self.editor_has_input(ctx) && !self.preedit.is_empty() && !m.command && !m.ctrl {
            if key == egui::Key::Escape {
                self.cancel_composition();
                ctx.request_repaint();
            }
            return;
        }

        // egui can clear the editor's widget focus on Escape before dispatch.
        if key == Key::Escape && !m.any() && self.edit_focus && field.is_none()
            && !self.comparison_active() && self.buf().is_some_and(|buf| buf.has_active_snippet())
        {
            self.focus_editor(ctx);
            self.intents.push(Intent::CancelSnippet);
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
                (egui::Key::Enter | egui::Key::R, true, true, false) if replacing => {
                    Some(ReplaceAll)
                }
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
            && field.is_none() && !self.comparison_active()
            && self.buf().is_some_and(|buffer| buffer.regions().len() > 1)
        {
            let head = self.buf().expect("editor document").head();
            self.dragging = false;
            self.column_drag = None;
            self.focus_editor(ctx);
            self.intents.push(Intent::MoveCaret(head, false));
            return;
        }

        if self.settings_form_open() {
            let command = match key {
                Key::Escape if !m.any() && field.is_none() => Some(Close),
                Key::W if m.command && m.shift && !m.alt => Some(CloseWindow),
                _ => Option::None,
            };
            if let Some(command) = command {
                self.intents.push(Intent::Cmd(command));
                return;
            }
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
            (true, false, false, Key::PageUp) => PrevFile,
            (true, false, false, Key::PageDown) => NextFile,
            (true, false, false, Key::Num9) => SelectTab(self.visible_tabs().count().saturating_sub(1)),
            (true, false, false, Key::Num1) => SelectTab(0),
            (true, false, false, Key::Num2) => SelectTab(1),
            (true, false, false, Key::Num3) => SelectTab(2),
            (true, false, false, Key::Num4) => SelectTab(3),
            (true, false, false, Key::Num5) => SelectTab(4),
            (true, false, false, Key::Num6) => SelectTab(5),
            (true, false, false, Key::Num7) => SelectTab(6),
            (true, false, false, Key::Num8) => SelectTab(7),
            (false, false, false, egui::Key::Escape) if self.settings_active()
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
            (true, true, false, egui::Key::D) => SkipOccurrence,
            (true, false, _, egui::Key::Slash) => ToggleComment,
            (true, false, false, egui::Key::G) => FindNext,
            (true, false, true, egui::Key::G) => FindPrev,
            (true, false, false, egui::Key::F) => Find,
            (true, true, false, egui::Key::F) => Replace,
            (true, false, true, egui::Key::F) => FindAll,
            (true, false, false, egui::Key::I) => IncrementalFind,
            (true, false, false, egui::Key::T) => GotoOverlay,
            (true, false, true, egui::Key::P) => CommandPalette,
            (true, false, false, egui::Key::M) => ToggleMinimap,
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
            (true, false, _, Key::Equals | Key::Plus) => FontLarger,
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
            (false, false, false, egui::Key::Tab) => {
                self.intents.push(Intent::InsertTab);
                ctx.request_repaint();
                return;
            }
            (false, false, true, egui::Key::Tab)
                if self.buf().is_some_and(|buf| buf.has_active_snippet()) =>
            {
                self.intents.push(Intent::PreviousSnippetStop);
                return;
            }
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

    fn document_platform_key(
        &mut self,
        key: Key,
        modifiers: &Modifiers,
        ctx: &Context,
    ) -> bool {
        let os = ctx.os();
        let mac = os == OperatingSystem::Mac;
        let shift = modifiers.shift;
        let base = Modifiers {
            shift: false,
            ..*modifiers
        };
        let ctrl = if mac {
            Modifiers::CTRL
        } else {
            Modifiers::CTRL | Modifiers::COMMAND
        };
        let command = Modifiers::MAC_CMD | Modifiers::COMMAND;
        let idle = self.preedit.is_empty();
        use Key::*;

        if mac && base == ctrl && !shift {
            let intent = match key {
                A => Intent::Cmd(Cmd::Home),
                E => Intent::Cmd(Cmd::End),
                H => Intent::Backspace,
                D => Intent::Delete,
                K => Intent::KillToLineEnd,
                Y => Intent::Yank,
                O => Intent::OpenLine,
                T => Intent::Transpose,
                B | F | P | N | L => {
                    if idle {
                        match key {
                            B => self.move_caret_by(0, -1, false),
                            F => self.move_caret_by(0, 1, false),
                            P => self.move_caret_by(-1, 0, false),
                            N => self.move_caret_by(1, 0, false),
                            L => self.scroll_center_caret(),
                            _ => unreachable!(),
                        }
                        ctx.request_repaint();
                    }
                    return true;
                }
                _ => return false,
            };
            if idle {
                self.intents.push(intent);
            }
            return true;
        }

        match (mac, base, shift, key) {
            (true, m, _, ArrowUp | ArrowDown) if m == command => {
                self.select_document_edge(key == ArrowDown, shift);
            }
            (false, m, _, Home | End) if m == ctrl => {
                self.select_document_edge(key == End, shift);
            }
            (true, Modifiers::ALT, _, ArrowUp | ArrowDown) => {
                self.move_paragraph(key == ArrowDown, shift, os);
            }
            (false, m, _, ArrowUp | ArrowDown) if m == ctrl => {
                if idle {
                    self.move_paragraph(key == ArrowDown, shift, os);
                }
            }
            (true, m, false, Backspace) if m == command => {
                if idle {
                    self.intents.push(Intent::DeleteToLineStart);
                }
            }
            (true, Modifiers::NONE, false, Home | End | PageUp | PageDown) => {
                self.scroll_page_or_edge(matches!(key, End | PageDown), matches!(key, Home | End));
            }
            (false, m, false, Insert) if m == ctrl => self.intents.push(Intent::Cmd(Cmd::Copy)),
            (false, Modifiers::NONE, true, Insert) => {
                self.intents.push(Intent::Cmd(Cmd::RequestPaste))
            }
            (false, Modifiers::NONE, true, Delete) => self.intents.push(Intent::Cmd(Cmd::Cut)),
            (false, m, true, V) if m == ctrl => self.intents.push(Intent::Cmd(Cmd::RequestPaste)),
            _ => return false,
        }
        ctx.request_repaint();
        true
    }
}
