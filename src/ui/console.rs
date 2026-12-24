//! Per-window command history, built-in dispatch, and plugin commands.

use super::{App, console_id};
use crate::buffer::{Buffer, LineTool};
use crate::cmd::Cmd;
use crate::i18n::Locale;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};

mod completion;
mod ex;
mod help;
mod plugin;

const HISTORY_LIMIT: usize = 100;
const OUTPUT_LIMIT: usize = 400;
pub(crate) const INPUT_LIMIT: usize = 1024;
const PLUGIN_LIMIT: u64 = 64 * 1024;

const COMMANDS: &[&str] = &["help", "clear", "stats", "goto-line"];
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

#[derive(Default)]
pub(crate) struct Console {
    pub open: bool,
    pub focus_on_show: bool,
    pub input: String,
    pub output: VecDeque<String>,
    pub composing: bool,
    history: VecDeque<String>,
    recalled: Option<usize>,
    draft: String,
    pub(crate) plugins: plugin::Plugins,
}

impl Console {
    fn print(&mut self, line: impl Into<String>) {
        if self.output.len() == OUTPUT_LIMIT {
            self.output.pop_front();
        }
        self.output.push_back(line.into());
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
        self.console.print(format!("> :{label}"));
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
        let selection_only = command.steps.as_ref().is_some_and(|steps| {
            steps.iter().all(|cmd| !cmd.edits_document())
        });
        let (result, output) = match command.run(&tab.buf, tab.is_read_only(), self.locale, now, args) {
            Ok((draft, output)) => {
                let selection_changed = tab.buf.regions() != draft.regions();
                let changed = tab.buf.commit_plugin_draft(draft, now);
                if changed || selection_changed || output.is_empty() {
                    self.after_edit(ctx);
                }
                let status = if changed || selection_only || !output.is_empty() {
                    "console-done"
                } else {
                    "console-no-change"
                };
                (status, output)
            }
            Err(error) => {
                self.console.print(self.locale.with(
                    "console-plugin-run-error",
                    [("name", self.console.plugins.command_name(id).into()), ("error", error.to_string().into())],
                ));
                self.set_message("console-plugin-failed");
                return;
            }
        };
        if output.is_empty() {
            self.console.print(self.locale.text(result));
        } else {
            if !self.console.open {
                self.toggle_console(ctx);
            }
            for line in output {
                self.console.print(line);
            }
            ctx.request_repaint();
        }
        self.set_message(result);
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
        self.console.print(format!("> {command}"));
        let locale = self.locale;
        let (name, args) = input.split_once(char::is_whitespace).unwrap_or((input, ""));
        let args = args.trim();
        if ex.is_some() && (self.submit_line_command(input, ctx) || self.submit_ex(name, args, ctx)) {
            ctx.request_repaint();
            return;
        }
        match name {
            "help" => self.console.show_help(args, locale),
            "stats" if args.is_empty() => {
                if let Some(buf) = self.buf() {
                    let lines = buf.text_line_count();
                    let chars: usize = (0..lines).map(|line| buf.line_len(line)).sum();
                    self.console.print(locale.with(
                        "console-stats",
                        [
                            ("lines", lines.into()),
                            ("chars", chars.into()),
                            ("selected", buf.selected_char_count().into()),
                        ],
                    ));
                }
            }
            "clear" | "stats" => self.console.print(locale.text("console-no-args")),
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
