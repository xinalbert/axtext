use super::{
    Console, EDIT_COMMANDS, edit_command, edit_command_name, ex_sort_range, is_ex_line_number,
};
use crate::buffer::LineTool;
use crate::cmd::Cmd;
use crate::i18n::Locale;

impl Console {
    pub(super) fn show_help(&mut self, topic: &str, locale: Locale) {
        if topic.is_empty() {
            self.print(locale.text("console-help"));
            let commands: Vec<_> = [
                "help",
                "clear",
                "stats",
                "goto-line <line>",
                ":<line>",
                ":$",
                ":sort",
                ":%sort",
                ":<first>,<last>sort",
                ":w",
                ":q",
            ]
            .into_iter()
            .chain(EDIT_COMMANDS.iter().map(edit_command_name))
            .chain(self.plugins.keys().map(String::as_str))
            .map(str::to_owned)
            .collect();
            for command in commands {
                self.print(command);
            }
            self.print(locale.text("console-help-hint"));
            return;
        }

        let name = topic
            .strip_prefix(':')
            .unwrap_or(topic)
            .split_whitespace()
            .next()
            .unwrap_or(topic);
        if let Some((description, usage, examples)) = builtin_help(name) {
            self.print(locale.text(description));
            self.print(locale.with("console-help-usage", [("command", usage.into())]));
            for &example in examples {
                self.print(locale.with("console-help-example", [("command", example.into())]));
            }
        } else if let Some(steps) = self.plugins.get(name) {
            let steps = steps
                .iter()
                .map(|cmd| edit_command_name(cmd))
                .collect::<Vec<_>>()
                .join(" → ");
            let command = format!(":{name}");
            self.print(locale.with("console-help-usage", [("command", command.as_str().into())]));
            self.print(locale.with("console-help-example", [("command", command.into())]));
            self.print(locale.text("console-help-plugin"));
            self.print(steps);
        } else {
            self.print(locale.with("console-help-unknown", [("name", name.into())]));
        }
    }
}

type HelpTopic = (&'static str, &'static str, &'static [&'static str]);

fn builtin_help(name: &str) -> Option<HelpTopic> {
    Some(match name {
        "help" => (
            "console-help-about-help",
            ":help [command]",
            &[":help", ":help sort"],
        ),
        "clear" => ("console-help-clear", ":clear", &[":clear"]),
        "stats" => ("console-help-stats", ":stats", &[":stats"]),
        _ if matches!(name, "goto-line" | "<line>") || is_ex_line_number(name) => (
            "console-help-goto",
            ":<line> | :goto-line <line>",
            &[":12", ":goto-line 12"],
        ),
        "$" => ("console-help-last-line", ":$", &[":$"]),
        "w" | "write" => ("console-help-write", ":w | :write", &[":w"]),
        "q" | "quit" => ("console-help-quit", ":q | :quit", &[":q"]),
        "u" => editor_help(&Cmd::Undo),
        _ if name == "<first>,<last>sort" || ex_sort_range(name).is_some() => (
            "console-help-sort",
            ":sort | :%sort | :<first>,<last>sort",
            &[":%sort", ":2,5sort", ":2,$sort"],
        ),
        _ => editor_help(edit_command(name)?),
    })
}

fn editor_help(cmd: &Cmd) -> HelpTopic {
    match cmd {
        Cmd::LineTool(LineTool::Sort) => {
            ("console-help-sort-lines", ":sort-lines", &[":sort-lines"])
        }
        Cmd::LineTool(LineTool::Unique) => (
            "console-help-unique-lines",
            ":unique-lines",
            &[":unique-lines"],
        ),
        Cmd::LineTool(LineTool::RemoveBlank) => (
            "console-help-remove-blank-lines",
            ":remove-blank-lines",
            &[":remove-blank-lines"],
        ),
        Cmd::LineTool(LineTool::Trim) => {
            ("console-help-trim-lines", ":trim-lines", &[":trim-lines"])
        }
        Cmd::SelectAll => ("console-help-select-all", ":select-all", &[":select-all"]),
        Cmd::Undo => ("console-help-undo", ":u | :undo", &[":u"]),
        Cmd::Redo => ("console-help-redo", ":redo", &[":redo"]),
        _ => unreachable!("expected a console editor command"),
    }
}
