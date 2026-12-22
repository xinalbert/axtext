use super::{Console, EDIT_COMMANDS, INPUT_LIMIT, edit_command_name};
use crate::i18n::Locale;

const COMMANDS: &[&str] = &["help", "clear", "stats", "goto-line"];
const EX_COMMANDS: &[&str] = &["$", "sort", "%sort", "u", "w", "write", "q", "quit"];

impl Console {
    /// Completes the command or help topic and reports whether the input changed.
    pub(crate) fn complete(&mut self, locale: Locale) -> bool {
        let input = self.input.trim_start();
        let command = input.strip_prefix(':').map_or(input, str::trim_start);
        let (topic, help, has_colon) = match command.split_once(char::is_whitespace) {
            None => (command, false, input.starts_with(':')),
            Some(("help", topic)) => {
                let topic = topic.trim_start();
                match topic.strip_prefix(':') {
                    Some(topic) => (topic.trim_start(), true, true),
                    None => (topic, true, false),
                }
            }
            Some(_) => return false,
        };
        let mut candidates: Vec<_> = COMMANDS
            .iter()
            .copied()
            .chain(EDIT_COMMANDS.iter().map(edit_command_name))
            .chain(self.plugins.keys().map(String::as_str))
            .map(|name| (name, false))
            .chain(EX_COMMANDS.iter().map(|&name| (name, !help && !has_colon)))
            .filter(|(name, _)| name.starts_with(topic))
            .collect();
        candidates.sort_unstable();

        if let [(name, add_colon)] = candidates.as_slice() {
            let start = self.input.len() - topic.len();
            let colon = if *add_colon { ":" } else { "" };
            let space = if !help && matches!(*name, "help" | "goto-line") {
                " "
            } else {
                ""
            };
            let completed = format!("{}{colon}{name}{space}", &self.input[..start]);
            if completed != self.input && completed.chars().count() <= INPUT_LIMIT {
                self.input = completed;
                self.recalled = None;
                self.draft.clear();
                return true;
            }
        }

        if candidates.is_empty() {
            self.print(locale.text("console-completion-empty"));
        } else {
            let names = candidates
                .into_iter()
                .map(|(name, add_colon)| {
                    if add_colon || has_colon {
                        format!(":{name}")
                    } else {
                        name.to_owned()
                    }
                })
                .collect::<Vec<_>>()
                .join("  ");
            self.print(locale.text("console-completion-matches"));
            self.print(names);
        }
        false
    }
}
