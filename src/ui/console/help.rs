use super::{Console, OutputStyle, edit_command, edit_command_name, edit_commands, ex, is_ex_line_number};
use ex::LineCommand;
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
                "clear-marks",
                "stats",
                "goto-line <line>",
                ":<line>",
                ":$",
                ":.",
                ":sort",
                ":%sort",
                ":<first>,<last>sort",
                ":p",
                ":d",
                ":j",
                ":s",
                ":w",
                ":q",
            ]
            .into_iter()
            .chain(edit_commands().map(edit_command_name))
            .map(str::to_owned)
            .chain(self.plugins.ids().map(|id| {
                let name = self.plugins.command_name(id);
                match self.plugins.arguments(id) {
                    Some(args) => format!("{name} {}", args.usage),
                    None => name.to_owned(),
                }
            }))
            .collect();
            for command in commands {
                self.print_styled(command, OutputStyle::Command { offset: 0 });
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
        let ranged = ex::parse(topic.trim_start_matches(':').trim_start())
            .map(|(command, _, _)| line_help(command));
        if let Some((description, usage, examples)) = ranged.or_else(|| builtin_help(name)) {
            self.print(locale.text(description));
            self.print_help_command(locale, "console-help-usage", usage);
            if ranged.is_some() {
                self.print(locale.text("console-help-ex-range"));
            }
            for &example in examples {
                self.print_help_command(locale, "console-help-example", example);
            }
        } else if let Some(id) = self.plugins.resolve(name) {
            let command = format!(":{}", self.plugins.command_name(id));
            let description = self.plugins.description(id, locale).map(|text| text.into_owned());
            let steps = self.plugins.command(id)
                .and_then(|plugin| plugin.steps.as_ref())
                .filter(|steps| !steps.is_empty())
                .map(|steps| steps.iter().map(|cmd| edit_command_name(cmd)).collect::<Vec<_>>().join(" → "));
            let mut examples = Vec::new();
            let usage = if let Some(args) = self.plugins.arguments(id) {
                if !args.required {
                    examples.push(command.clone());
                }
                examples.extend(args.examples.iter().map(|args| format!("{command} {args}")));
                format!("{command} {}", args.usage)
            } else {
                examples.push(command.clone());
                command
            };
            if let Some(description) = description.filter(|text| !text.is_empty()) {
                self.print(description);
            }
            self.print_help_command(locale, "console-help-usage", &usage);
            for example in examples {
                self.print_help_command(locale, "console-help-example", &example);
            }
            if let Some(steps) = steps {
                self.print(locale.text("console-help-plugin"));
                self.print(steps);
            }
        } else if let Some(message) = self.plugins.ambiguity(name, locale) {
            self.print(message);
        } else {
            self.print(locale.with("console-help-unknown", [("name", name.into())]));
        }
    }

    pub(super) fn print_help_command(
        &mut self,
        locale: Locale,
        message: &'static str,
        command: &str,
    ) {
        let line = locale.with(message, [("command", command.into())]);
        let style = match line.strip_suffix(command) {
            Some(prefix) => OutputStyle::Command { offset: prefix.len() },
            None => OutputStyle::Text,
        };
        self.print_styled(line, style);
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
        "clear-marks" => ("console-help-clear-marks", "clear-marks", &["clear-marks"]),
        "stats" => ("console-help-stats", ":stats", &[":stats"]),
        _ if matches!(name, "goto-line" | "<line>") || is_ex_line_number(name) => (
            "console-help-goto",
            ":<line> | :goto-line <line>",
            &[":12", ":goto-line 12"],
        ),
        "$" => ("console-help-last-line", ":$", &[":$"]),
        "." => ("console-help-current-line", ":.", &[":."]),
        "w" | "write" => ("console-help-write", ":w | :write", &[":w"]),
        "q" | "quit" => ("console-help-quit", ":q | :quit", &[":q"]),
        "u" => editor_help(&Cmd::Undo),
        "<first>,<last>sort" => line_help(LineCommand::Sort),
        _ => editor_help(edit_command(name)?),
    })
}

fn line_help(command: LineCommand) -> HelpTopic {
    match command {
        LineCommand::Sort => (
            "console-help-sort",
            ":[range]sort",
            &[":sort", ":%sort", ":2,5sort", ":2,$sort"],
        ),
        LineCommand::Print => (
            "console-help-print",
            ":[range]p | :[range]print",
            &[":p", ":2,5p", ":.,$print"],
        ),
        LineCommand::Delete => (
            "console-help-delete",
            ":[range]d | :[range]delete",
            &[":d", ":2,5d", ":$delete"],
        ),
        LineCommand::Join => (
            "console-help-join",
            ":[range]j | :[range]join",
            &[":j", ":2,5j", ":.,$join"],
        ),
        LineCommand::Substitute => (
            "console-help-substitute",
            ":[range]s/pattern/text/[g] | :[range]substitute/pattern/text/[g]",
            &[":s/old/new/", ":%s/old/new/g", ":2,5s/^TODO: //"],
        ),
    }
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
        Cmd::DeleteLine => ("cmd-delete-line", ":delete-line", &[":delete-line"]),
        Cmd::JoinLines => ("cmd-join-lines", ":join-lines", &[":join-lines"]),
        Cmd::Uppercase => ("console-help-uppercase", ":uppercase", &[":uppercase"]),
        Cmd::Lowercase => ("console-help-lowercase", ":lowercase", &[":lowercase"]),
        Cmd::RemoveBidiControls => (
            "console-help-remove-bidi-controls",
            ":remove-bidi-controls",
            &[":remove-bidi-controls"],
        ),
        Cmd::Undo => ("console-help-undo", ":u | :undo", &[":u"]),
        Cmd::Redo => ("console-help-redo", ":redo", &[":redo"]),
        _ => unreachable!("expected a console editor command"),
    }
}
