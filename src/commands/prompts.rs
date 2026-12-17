//! Command palette, quick navigation prompts, and console command lookup.

use crate::cmd::{Cmd, Item, Overlay, OverlayMode};
use crate::grammars::Selection;
use crate::ui::{App, Prompt};
use std::path::{Path, PathBuf};

/// The commands the palette offers, in the order they are listed.
pub(crate) fn command_list() -> Vec<Cmd> {
    use Cmd::*;
    vec![
        New,
        Open,
        CompareFiles,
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
        RemoveBidiControls,
        SelectAll,
        SplitSelectionIntoLines,
        AddNextOccurrence,
        SkipOccurrence,
        ToggleComment,
        DuplicateLine,
        DeleteLine,
        JoinLines,
        LineTool(crate::buffer::LineTool::Sort),
        LineTool(crate::buffer::LineTool::Unique),
        LineTool(crate::buffer::LineTool::RemoveBlank),
        LineTool(crate::buffer::LineTool::Trim),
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
        FindInLargeFile,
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
        GotoLine,
        ToggleSideBar,
        ShowGit,
        TogglePanel,
        ShowConsole,
        RunExternalCommand,
        StopExternalCommand,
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
        ToggleTablePreview,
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
        About,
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

impl App {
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

    pub fn open_overlay(&mut self, mode: OverlayMode, ctx: &egui::Context) {
        let all = match mode {
            OverlayMode::Files => self.file_items(),
            OverlayMode::Commands => self.command_items(ctx.os()),
            OverlayMode::ExternalCommands => {
                let items = self.external_command_items(ctx.os());
                if items.is_empty() {
                    self.set_message("external-no-matches");
                    return;
                }
                items
            }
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

    fn restore_focus_after_overlay(&mut self, ctx: &egui::Context) {
        if self.comparison_active() {
            self.focus_comparison(ctx);
        } else {
            self.focus_editor(ctx);
        }
    }

    pub fn close_overlay(&mut self, ctx: &egui::Context) {
        self.overlay = None;
        self.restore_focus_after_overlay(ctx);
    }

    pub fn overlay_activate(&mut self, selected: Option<usize>, ctx: &egui::Context) {
        let Some(overlay) = self.overlay.take() else {
            return;
        };
        self.restore_focus_after_overlay(ctx);
        let query = overlay.state.query().trim();
        if overlay.mode == OverlayMode::Files {
            if let Some(rest) = query.strip_prefix(':') {
                if let Ok(n) = rest.trim().parse::<usize>() {
                    if n > 0 && !self.comparison_active() {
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
            .filter(|cmd| self.available_command(cmd))
            .filter(|cmd| **cmd != Cmd::StopExternalCommand || self.external_command_running())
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
                    detail: self.settings.key_bindings.hint(c, os).unwrap_or_else(|| key.to_string()),
                    cmd: c.clone(),
                }
            })
            .collect()
    }
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}
