//! Per-window command history, built-in dispatch, and declarative plugin commands.

use super::{App, console_id};
use crate::buffer::{Buffer, LineTool};
use crate::cmd::Cmd;
use std::collections::{BTreeMap, VecDeque};
use std::path::Path;

mod completion;
mod help;
mod plugin;

const HISTORY_LIMIT: usize = 100;
const OUTPUT_LIMIT: usize = 400;
pub(crate) const INPUT_LIMIT: usize = 1024;
const PLUGIN_LIMIT: u64 = 64 * 1024;

const EDIT_COMMANDS: &[Cmd] = &[
    Cmd::LineTool(LineTool::Sort),
    Cmd::LineTool(LineTool::Unique),
    Cmd::LineTool(LineTool::RemoveBlank),
    Cmd::LineTool(LineTool::Trim),
    Cmd::SelectAll,
    Cmd::Undo,
    Cmd::Redo,
];

#[derive(Default)]
pub(crate) struct Console {
    pub open: bool,
    pub input: String,
    pub output: VecDeque<String>,
    pub composing: bool,
    history: VecDeque<String>,
    recalled: Option<usize>,
    draft: String,
    plugins: BTreeMap<String, Vec<&'static Cmd>>,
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

    fn load_plugins(&mut self, directory: &Path, locale: crate::i18n::Locale) {
        self.plugins.clear();
        let entries = match std::fs::read_dir(directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
            Err(error) => {
                self.print(locale.with(
                    "console-plugin-error",
                    [
                        ("file", directory.display().to_string().into()),
                        ("error", error.to_string().into()),
                    ],
                ));
                return;
            }
        };
        let mut paths: Vec<_> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "py"))
            .collect();
        paths.sort();
        for path in paths {
            if let Err(error) = self.load_plugin(&path, locale) {
                self.print(locale.with(
                    "console-plugin-error",
                    [
                        ("file", path.display().to_string().into()),
                        ("error", error.into()),
                    ],
                ));
            }
        }
    }

    fn load_plugin(&mut self, path: &Path, locale: crate::i18n::Locale) -> Result<(), String> {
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
        let commands = plugin::parse(source, locale)?;
        self.plugins.extend(
            commands
                .into_iter()
                .map(|(name, steps)| (format!("plugin.{id}.{name}"), steps)),
        );
        Ok(())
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

fn edit_command(name: &str) -> Option<&'static Cmd> {
    let name = name.strip_prefix("cmd-").unwrap_or(name);
    EDIT_COMMANDS
        .iter()
        .find(|cmd| edit_command_name(cmd) == name)
}

fn is_ex_line_number(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_digit())
}

fn ex_sort_range(name: &str) -> Option<&str> {
    let range = name.strip_suffix("sort")?;
    (range.is_empty()
        || range.starts_with(['%', '$'])
        || range.as_bytes().first().is_some_and(u8::is_ascii_digit))
    .then_some(range)
}

fn ex_address(address: &str, last_line: usize) -> Option<usize> {
    if address == "$" {
        return Some(last_line);
    }
    let line = address.parse::<usize>().ok()?;
    (1..=last_line).contains(&line).then_some(line)
}

impl App {
    pub(crate) fn toggle_console(&mut self, ctx: &egui::Context) {
        self.console.open = !self.console.open;
        self.console.composing = false;
        self.layout_dirty = true;
        if self.console.open {
            if let Some(parent) = self.preferences_path.as_deref().and_then(Path::parent) {
                self.console
                    .load_plugins(&parent.join("plugins"), self.locale);
            }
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
        if ex.is_some() && self.submit_ex(name, args, ctx) {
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
                let commands = edit_command(name)
                    .map(|cmd| vec![cmd])
                    .or_else(|| self.console.plugins.get(name).cloned());
                match commands {
                    Some(commands) if args.is_empty() => self.run_console_commands(&commands, ctx),
                    Some(_) => self.console.print(locale.text("console-no-args")),
                    None => self
                        .console
                        .print(locale.with("console-unknown", [("name", name.into())])),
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
            "u" if args.is_empty() => self.run_console_commands(&[&Cmd::Undo], ctx),
            "u" => self.console.print(locale.text("console-no-args")),
            "$" => self.console_goto_line(args.is_empty().then_some(last_line)),
            _ if is_ex_line_number(name) => {
                let line = if args.is_empty() {
                    ex_address(name, last_line)
                } else {
                    None
                };
                self.console_goto_line(line);
            }
            _ => {
                let Some(range) = ex_sort_range(name) else {
                    return false;
                };
                let bounds = match range {
                    "" | "%" => Some((1, last_line)),
                    _ => {
                        let (first, last) = range.split_once(',').unwrap_or((range, range));
                        ex_address(first, last_line).zip(ex_address(last, last_line))
                    }
                };
                if let Some((first, last)) =
                    bounds.filter(|(first, last)| first <= last && args.is_empty())
                {
                    let cmd = Cmd::SortLineRange {
                        start: first - 1,
                        end: last,
                    };
                    self.run_console_commands(&[&cmd], ctx);
                } else {
                    self.console.print(locale.text("console-ex-sort-usage"));
                }
            }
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

    fn run_console_commands(&mut self, commands: &[&Cmd], ctx: &egui::Context) {
        if !commands.iter().all(|cmd| self.available_command(cmd)) {
            self.console.print(self.locale.text("console-unavailable"));
            return;
        }
        let read_only = self
            .tabs
            .get(self.cur)
            .is_some_and(super::Tab::is_read_only);
        let edits = commands.iter().any(|cmd| cmd.edits_document());
        if read_only && edits {
            self.console
                .print(self.locale.text("status-document-read-only"));
            return;
        }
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
    }
}
