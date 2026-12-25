use super::{COMMANDS, Console, EX_COMMANDS, INPUT_LIMIT, OutputStyle, edit_command_name, edit_commands, ex};
use crate::i18n::Locale;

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
            Some((name, arguments)) if arguments.trim().is_empty() => {
                if self.plugins.resolve(name).and_then(|id| self.plugins.arguments(id)).is_some() {
                    let name = name.to_owned();
                    self.show_help(&name, locale);
                }
                return false;
            }
            Some(_) => return false,
        };
        let (range, name_prefix) = ex::split_range(topic);
        let add_ex_colon = !help && !has_colon;
        let mut candidates: Vec<_> = if !range.is_empty() && (has_colon || help) {
            ex::names()
                .filter(|name| name.starts_with(name_prefix))
                .map(|name| (format!("{range}{name}"), false))
                .collect()
        } else {
            COMMANDS
                .iter()
                .copied()
                .chain(edit_commands().map(edit_command_name))
                .map(|name| (name, false))
                .chain(
                    EX_COMMANDS.iter().copied().chain(ex::names()).map(|name| (name, add_ex_colon)),
                )
                .filter(|(name, _)| name.starts_with(topic))
                .chain(self.plugins.names_matching(topic).map(|name| (name, false)))
                .map(|(name, colon)| (name.to_owned(), colon))
                .collect()
        };
        candidates.sort_unstable();

        if let [(name, add_colon)] = candidates.as_slice() {
            let start = self.input.len() - topic.len();
            let colon = if *add_colon { ":" } else { "" };
            let accepts_arguments = matches!(name.as_str(), "help" | "goto-line")
                || self.plugins.resolve(name).and_then(|id| self.plugins.arguments(id)).is_some();
            let space = if !help && accepts_arguments {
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
                        name
                    }
                })
                .collect::<Vec<_>>()
                .join("  ");
            self.print(locale.text("console-completion-matches"));
            self.print_styled(names, OutputStyle::Completions);
        }
        false
    }
}
