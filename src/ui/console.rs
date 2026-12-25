//! Per-window command history, built-in dispatch, and plugin commands.

use super::{App, console_id};
use crate::buffer::{Buffer, LineTool, Pt};
use crate::cmd::{Cmd, Item};
use crate::i18n::Locale;
use std::{collections::VecDeque, ops::Range};
use std::path::{Path, PathBuf};

mod completion;
mod ex;
mod help;
mod plugin;

const HISTORY_LIMIT: usize = 100;
const OUTPUT_LIMIT: usize = 400;
pub(crate) const INPUT_LIMIT: usize = 1024;
const PLUGIN_LIMIT: u64 = 64 * 1024;

const COMMANDS: &[&str] = &["help", "clear", "clear-marks", "stats", "goto-line"];
const EX_COMMANDS: &[&str] = &["$", ".", "%sort", "u", "w", "write", "q", "quit"];

const PLUGIN_COMMANDS: &[Cmd] = &[
    Cmd::LineTool(LineTool::Sort),
    Cmd::LineTool(LineTool::Unique),
    Cmd::LineTool(LineTool::RemoveBlank),
    Cmd::LineTool(LineTool::Trim),
    Cmd::DeleteLine,
    Cmd::JoinLines,
    Cmd::SelectAll,
    Cmd::Uppercase,
    Cmd::Lowercase,
    Cmd::RemoveBidiControls,
];
const HISTORY_COMMANDS: &[Cmd] = &[Cmd::Undo, Cmd::Redo];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OutputStyle {
    Text,
    Command { offset: usize },
    Completions,
    Plugin,
    Diagnostic {
        level: DiagnosticLevel,
        severity_end: usize,
        location_end: usize,
        target: Option<DiagnosticTarget>,
    },
    Statistics,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum DiagnosticLevel {
    Info,
    Warning,
    Error,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct DiagnosticMark {
    pub level: DiagnosticLevel,
    pub range: Range<Pt>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DiagnosticTarget {
    version: crate::buffer::DocumentVersion,
    point: crate::buffer::Pt,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OutputLine {
    pub text: String,
    pub style: OutputStyle,
}

#[derive(Default)]
pub(crate) struct Console {
    pub open: bool,
    pub focus_on_show: bool,
    pub input: String,
    pub output: VecDeque<OutputLine>,
    pub composing: bool,
    history: VecDeque<String>,
    recalled: Option<usize>,
    draft: String,
    pub(crate) plugins: plugin::Plugins,
}

impl Console {
    pub(super) fn print(&mut self, line: impl Into<String>) {
        self.print_styled(line, OutputStyle::Text);
    }

    fn print_styled(&mut self, line: impl Into<String>, style: OutputStyle) {
        if self.output.len() == OUTPUT_LIMIT {
            self.output.pop_front();
        }
        self.output.push_back(OutputLine {
            text: line.into(),
            style,
        });
    }

    fn print_diagnostic(
        &mut self,
        locale: Locale,
        level: DiagnosticLevel,
        message: &str,
        location: Option<(u64, crate::buffer::Pt)>,
        draft_revision: u64,
        version: crate::buffer::DocumentVersion,
    ) {
        let label = locale.text(match level {
            DiagnosticLevel::Error => "console-diagnostic-error",
            DiagnosticLevel::Warning => "console-diagnostic-warning",
            DiagnosticLevel::Info => "console-diagnostic-info",
        });
        let mut text = label.into_owned();
        text.push_str(": ");
        let severity_end = text.len();
        let target = location.and_then(|(revision, point)| {
            let line = (point.line + 1).into();
            let position = if point.col == 0 {
                locale.with("console-diagnostic-line", [("line", line)])
            } else {
                locale.with(
                    "console-diagnostic-column",
                    [("line", line), ("column", (point.col + 1).into())],
                )
            };
            text.push_str(&position);
            text.push_str(": ");
            (revision == draft_revision).then_some(DiagnosticTarget { version, point })
        });
        let location_end = text.len();
        text.push_str(message);
        self.print_styled(
            text,
            OutputStyle::Diagnostic {
                level,
                severity_end,
                location_end,
                target,
            },
        );
    }

    fn echo(&mut self, command: &str) {
        self.print_styled(format!("> {command}"), OutputStyle::Command { offset: 2 });
    }

    #[cfg(test)]
    pub(super) fn output_text(&self) -> impl DoubleEndedIterator<Item = &str> {
        self.output.iter().map(|line| line.text.as_str())
    }

    fn submit(&mut self) -> String {
        let command = std::mem::take(&mut self.input).trim().to_owned();
        self.recalled = None;
        self.draft.clear();
        if !command.is_empty() && self.history.back() != Some(&command) {
            if self.history.len() == HISTORY_LIMIT {
                self.history.pop_front();
            }
            self.history.push_back(command.clone());
        }
        command
    }

    pub fn recall(&mut self, previous: bool) {
        if self.history.is_empty() {
            return;
        }
        if previous {
            let index = match self.recalled {
                Some(index) => index.saturating_sub(1),
                None => {
                    self.draft = std::mem::take(&mut self.input);
                    self.history.len() - 1
                }
            };
            self.recalled = Some(index);
            self.input.clone_from(&self.history[index]);
        } else if let Some(index) = self.recalled {
            self.recalled = (index + 1 < self.history.len()).then_some(index + 1);
            self.input = self.recalled.map_or_else(
                || std::mem::take(&mut self.draft),
                |next| self.history[next].clone(),
            );
        }
    }

    fn load_plugins(&mut self, directory: &Path, locale: Locale) -> bool {
        self.plugins = plugin::Plugins::default();
        let entries = match std::fs::read_dir(directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return true,
            Err(error) => {
                self.print_plugin_error(directory, locale, error.to_string());
                return false;
            }
        };
        let mut success = true;
        let mut paths = Vec::new();
        for entry in entries {
            match entry {
                Ok(entry) => paths.push(entry.path()),
                Err(error) => {
                    success = false;
                    self.print_plugin_error(directory, locale, error.to_string());
                }
            }
        }
        paths.retain(|path| path.extension().is_some_and(|ext| ext == "star"));
        paths.sort();
        for path in paths {
            if let Err(error) = self.load_plugin(&path, locale) {
                success = false;
                self.print_plugin_error(&path, locale, error);
            }
        }
        self.plugins.refresh_aliases();
        success
    }

    fn print_plugin_error(&mut self, path: &Path, locale: Locale, error: String) {
        self.print(locale.with(
            "console-plugin-error",
            [
                ("file", path.display().to_string().into()),
                ("error", error.into()),
            ],
        ));
    }

    fn load_plugin(&mut self, path: &Path, locale: Locale) -> Result<(), String> {
        use std::io::Read;

        let id = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .filter(|id| valid_plugin_id(id))
            .ok_or_else(|| locale.text("console-plugin-name").into_owned())?;
        if !path
            .metadata()
            .map_err(|error| error.to_string())?
            .is_file()
        {
            return Err(locale.text("console-plugin-file").into_owned());
        }
        let file = std::fs::File::open(path).map_err(|error| error.to_string())?;
        let mut bytes = Vec::new();
        file.take(PLUGIN_LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| error.to_string())?;
        if bytes.len() as u64 > PLUGIN_LIMIT {
            return Err(locale.text("console-plugin-size").into_owned());
        }
        let source = std::str::from_utf8(&bytes)
            .map_err(|_| locale.text("console-plugin-encoding").into_owned())?;
        self.plugins
            .load(id, &path.display().to_string(), source)
            .map_err(|error| error.to_string())
    }
}

fn valid_plugin_id(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 48
        && name.as_bytes()[0].is_ascii_lowercase()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

fn edit_command_name(cmd: &Cmd) -> &str {
    let id = cmd.describe().0;
    id.strip_prefix("cmd-").unwrap_or(id)
}

fn find_editor_command(
    name: &str,
    mut commands: impl Iterator<Item = &'static Cmd>,
) -> Option<&'static Cmd> {
    let name = name.strip_prefix("cmd-").unwrap_or(name);
    commands.find(|cmd| edit_command_name(cmd) == name)
}

fn edit_commands() -> impl Iterator<Item = &'static Cmd> {
    PLUGIN_COMMANDS.iter().chain(HISTORY_COMMANDS)
}

fn edit_command(name: &str) -> Option<&'static Cmd> {
    find_editor_command(name, edit_commands())
}

fn is_ex_line_number(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_digit())
}

fn ex_address(address: &str, last_line: usize) -> Option<usize> {
    if address == "$" {
        return Some(last_line);
    }
    let line = address.parse::<usize>().ok()?;
    (1..=last_line).contains(&line).then_some(line)
}

impl App {
    fn plugins_directory(&self) -> Option<PathBuf> {
        self.preferences_path
            .as_deref()
            .and_then(Path::parent)
            .map(|parent| parent.join("plugins"))
    }

    pub(super) fn refresh_plugins(&mut self) -> bool {
        self.plugins_directory()
            .is_none_or(|directory| self.console.load_plugins(&directory, self.locale))
    }

    pub(crate) fn reload_plugins(&mut self) {
        let status = if self.refresh_plugins() {
            "plugins-reloaded"
        } else {
            "plugins-reload-errors"
        };
        self.set_message(status);
    }

    pub(crate) fn open_plugins_folder(&mut self) {
        let Some(directory) = self.plugins_directory() else {
            self.set_message("console-unavailable");
            return;
        };
        if let Err(error) = std::fs::create_dir_all(&directory)
            .and_then(|()| super::file_actions::launch_external(&directory, false))
        {
            self.set_status(&self.locale.with(
                "plugins-open-error",
                [("error", error.to_string().into())],
            ));
        }
    }

    pub(crate) fn available_plugin(&self, name: &str) -> bool {
        self.console.plugins.command(name).is_some_and(|command| {
            self.plugin_blocker(command).is_none()
        })
    }

    pub(crate) fn plugin_items(&self) -> Vec<Item> {
        let plugins = &self.console.plugins;
        plugins
            .ids()
            .filter(|id| self.available_plugin(id))
            .map(|id| {
                let name = plugins.command_name(id);
                let title = plugins.title(id, self.locale);
                let description = plugins
                    .description(id, self.locale)
                    .unwrap_or_else(|| self.locale.text("plugins-no-description"));
                Item {
                    label: name.to_owned(),
                    title: (name != title).then(|| title.into_owned()),
                    detail: description.split_whitespace().collect::<Vec<_>>().join(" "),
                    cmd: Cmd::RunPlugin(id.to_owned()),
                }
            })
            .collect()
    }

    pub(crate) fn run_plugin(&mut self, name: &str, ctx: &egui::Context) {
        let label = self.console.plugins.command_name(name).to_owned();
        if self.console.plugins.arguments(name).is_some_and(|args| args.required) {
            if !self.console.open {
                self.toggle_console(ctx);
            } else {
                self.focus(ctx, console_id());
            }
            self.console.input = format!("{label} ");
            self.console.recalled = None;
            self.console.draft.clear();
            egui::text_edit::TextEditState::default().store(ctx, console_id());
            self.console.show_help(&label, self.locale);
            ctx.request_repaint();
            return;
        }
        self.console.echo(&format!(":{label}"));
        self.execute_plugin(name, "", ctx);
    }

    fn plugin_blocker(&self, command: &plugin::Command) -> Option<&'static str> {
        if self.settings_active() || !self.available_command(&Cmd::SelectAll) || self.buf().is_none() {
            return Some("console-unavailable");
        }
        self.console_commands_blocker(command.steps.as_deref().unwrap_or_default())
    }

    fn execute_plugin(&mut self, id: &str, args: &str, ctx: &egui::Context) {
        let Some(command) = self.console.plugins.command(id) else {
            return;
        };
        if let Some(blocker) = self.plugin_blocker(command) {
            self.console.print(self.locale.text(blocker));
            self.set_message(blocker);
            return;
        }
        let Some(tab) = self.tabs.get_mut(self.cur) else {
            return;
        };
        tab.sync_editing_language(&self.grammars);
        let now = self.time * 1000.0;
        let selection_only = command
            .steps
            .as_ref()
            .is_some_and(|steps| steps.iter().all(|cmd| !cmd.edits_document()));
        let syntax = tab.grammar_scope(&self.grammars);
        let (result, output, draft_revision, version, has_new_marks) =
            match command.run(&tab.buf, tab.is_read_only(), self.locale, syntax, now, args) {
                Ok(draft) => {
                    let draft_revision = draft.buffer.revision();
                    let selection_changed = tab.buf.regions() != draft.buffer.regions();
                    let changed = tab.buf.commit_plugin_draft(draft.buffer, now);
                    let version = tab.document_version();
                    let marks_updated =
                        draft.highlights.is_some() || draft.diagnostic_marks.is_some();
                    let has_new_marks = draft
                        .highlights
                        .as_ref()
                        .is_some_and(|ranges| !ranges.is_empty())
                        || draft
                            .diagnostic_marks
                            .as_ref()
                            .is_some_and(|marks| !marks.is_empty());
                    if let Some(ranges) = draft.highlights {
                        tab.set_plugin_highlights(ranges);
                    }
                    if let Some(marks) = draft.diagnostic_marks {
                        tab.set_diagnostic_marks(marks);
                    }
                    if marks_updated {
                        ctx.request_repaint();
                    }
                    if changed || selection_changed || (draft.output.is_empty() && !marks_updated) {
                        self.after_edit(ctx);
                    }
                    let status =
                        if changed || selection_only || marks_updated || !draft.output.is_empty() {
                            "console-done"
                        } else {
                            "console-no-change"
                        };
                    (status, draft.output, draft_revision, version, has_new_marks)
                }
                Err(error) => {
                    self.console.print(self.locale.with(
                        "console-plugin-run-error",
                        [
                            ("name", self.console.plugins.command_name(id).into()),
                            ("error", error.to_string().into()),
                        ],
                    ));
                    self.set_message("console-plugin-failed");
                    return;
                }
            };
        if (has_new_marks || !output.is_empty()) && !self.console.open {
            self.toggle_console(ctx);
        }
        if output.is_empty() {
            self.console.print(self.locale.text(result));
        } else {
            for line in output {
                match line {
                    plugin::PluginOutput::Text(text) => {
                        self.console.print_styled(text, OutputStyle::Plugin)
                    }
                    plugin::PluginOutput::Diagnostic {
                        level,
                        message,
                        location,
                    } => {
                        self.console.print_diagnostic(
                            self.locale,
                            level,
                            &message,
                            location,
                            draft_revision,
                            version,
                        );
                    }
                }
            }
            ctx.request_repaint();
        }
        if has_new_marks {
            self.console
                .print_help_command(self.locale, "console-marks-hint", "clear-marks");
        }
        self.set_message(result);
    }

    pub(crate) fn show_console_diagnostic(
        &mut self,
        target: DiagnosticTarget,
        ctx: &egui::Context,
    ) {
        let current = self
            .tabs
            .iter()
            .any(|tab| tab.document_version() == target.version);
        if !current {
            self.set_message("console-diagnostic-stale");
            return;
        }
        self.select_tab(target.version.tab, ctx);
        self.goto_point(target.point);
        ctx.request_repaint();
    }

    pub(crate) fn toggle_console(&mut self, ctx: &egui::Context) {
        self.console.open = !self.console.open;
        self.console.focus_on_show = self.console.open;
        self.console.composing = false;
        self.layout_dirty = true;
        if self.console.open {
            self.refresh_plugins();
            self.focus(ctx, console_id());
        } else {
            self.focus_editor(ctx);
        }
    }

    pub(crate) fn submit_console(&mut self, ctx: &egui::Context) {
        let command = self.console.submit();
        if command.is_empty() {
            return;
        }
        let ex = command.strip_prefix(':').map(str::trim_start);
        let input = ex.unwrap_or(&command);
        if input == "clear" {
            self.console.output.clear();
            return;
        }
        self.console.echo(&command);
        let locale = self.locale;
        let (name, args) = input.split_once(char::is_whitespace).unwrap_or((input, ""));
        let args = args.trim();
        if ex.is_some() && (self.submit_line_command(input, ctx) || self.submit_ex(name, args, ctx)) {
            ctx.request_repaint();
            return;
        }
        match name {
            "help" => self.console.show_help(args, locale),
            "clear-marks" if args.is_empty() => {
                if let Some(tab) = self.tabs.get_mut(self.cur) {
                    tab.clear_plugin_marks();
                    self.console.print(locale.text("console-marks-cleared"));
                } else {
                    self.console.print(locale.text("console-unavailable"));
                }
            }
            "stats" if args.is_empty() => {
                if let Some(buf) = self.buf() {
                    let lines = buf.text_line_count();
                    let chars: usize = (0..lines).map(|line| buf.line_len(line)).sum();
                    self.console.print_styled(
                        locale.with(
                            "console-stats",
                            [
                                ("lines", lines.into()),
                                ("chars", chars.into()),
                                ("selected", buf.selected_char_count().into()),
                            ],
                        ),
                        OutputStyle::Statistics,
                    );
                }
            }
            "clear" | "clear-marks" | "stats" => self.console.print(locale.text("console-no-args")),
            "goto-line" => self.console_goto_line(args.parse().ok()),
            _ => {
                if let Some(cmd) = edit_command(name) {
                    if args.is_empty() {
                        self.run_console_commands(&[cmd], ctx);
                    } else {
                        self.console.print(locale.text("console-no-args"));
                    }
                } else if let Some(id) = self.console.plugins.resolve(name).map(str::to_owned) {
                    match self.console.plugins.arguments(&id) {
                        Some(arguments) if args.is_empty() && arguments.required => {
                            self.console.show_help(name, locale);
                        }
                        None if !args.is_empty() => self.console.print(locale.text("console-no-args")),
                        _ => self.execute_plugin(&id, args, ctx),
                    }
                } else {
                    let message = self.console.plugins.ambiguity(name, locale).unwrap_or_else(|| {
                        locale.with("console-unknown", [("name", name.into())]).into_owned()
                    });
                    self.console.print(message);
                }
            }
        }
        ctx.request_repaint();
    }

    fn submit_ex(&mut self, name: &str, args: &str, ctx: &egui::Context) -> bool {
        let last_line = self.buf().map_or(1, |buf| buf.text_line_count().max(1));
        let locale = self.locale;
        match name {
            "w" | "write" | "q" | "quit" => {
                let cmd = if matches!(name, "w" | "write") {
                    Cmd::Save
                } else {
                    Cmd::Close
                };
                if !args.is_empty() {
                    self.console.print(locale.text("console-no-args"));
                } else if self.available_command(&cmd) {
                    self.run(cmd, ctx);
                } else {
                    self.console.print(locale.text("console-unavailable"));
                }
            }
            "u" if args.is_empty() => {
                self.run_console_commands(&[&Cmd::Undo], ctx);
            }
            "u" => self.console.print(locale.text("console-no-args")),
            "$" => self.console_goto_line(args.is_empty().then_some(last_line)),
            "." => {
                let line = self.buf().map_or(1, |buf| (buf.head().line + 1).min(last_line));
                self.console_goto_line(args.is_empty().then_some(line));
            }
            _ if is_ex_line_number(name) => {
                let line = if args.is_empty() {
                    ex_address(name, last_line)
                } else {
                    None
                };
                self.console_goto_line(line);
            }
            _ => return false,
        }
        true
    }

    fn console_goto_line(&mut self, line: Option<usize>) {
        if !self.available_command(&Cmd::GotoLine) {
            self.console.print(self.locale.text("console-unavailable"));
            return;
        }
        if let Some(line) =
            line.filter(|&line| line > 0 && self.buf().is_some_and(|buf| line <= buf.lines().len()))
        {
            self.goto_line(line - 1);
            self.console
                .print(self.locale.with("console-line", [("line", line.into())]));
        } else {
            self.console.print(self.locale.text("console-goto-usage"));
        }
    }

    fn console_commands_blocker(&self, commands: &[&Cmd]) -> Option<&'static str> {
        if !commands.iter().all(|cmd| self.available_command(cmd)) {
            return Some("console-unavailable");
        }
        let read_only = self
            .tabs
            .get(self.cur)
            .is_some_and(super::Tab::is_read_only);
        (read_only && commands.iter().any(|cmd| cmd.edits_document()))
            .then_some("status-document-read-only")
    }

    fn run_console_commands(&mut self, commands: &[&Cmd], ctx: &egui::Context) -> &'static str {
        if let Some(blocker) = self.console_commands_blocker(commands) {
            self.console.print(self.locale.text(blocker));
            return blocker;
        }
        let edits = commands.iter().any(|cmd| cmd.edits_document());
        let revision = self.buf().map(Buffer::revision);
        for &cmd in commands {
            self.run(cmd.clone(), ctx);
        }
        let result = if edits && revision == self.buf().map(Buffer::revision) {
            "console-no-change"
        } else {
            "console-done"
        };
        self.console.print(self.locale.text(result));
        result
    }
}
