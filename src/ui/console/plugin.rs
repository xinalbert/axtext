use super::edit_command;
use crate::cmd::Cmd;
use crate::i18n::Locale;
use std::collections::{BTreeMap, btree_map::Entry};

pub(super) fn parse(
    source: &str,
    locale: Locale,
) -> Result<BTreeMap<&str, Vec<&'static Cmd>>, String> {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let mut functions = BTreeMap::new();
    let mut current = None;
    for (index, raw) in source.lines().enumerate() {
        let line = index + 1;
        let statement = raw.split_once('#').map_or(raw, |(code, _)| code).trim_end();
        if statement.is_empty() {
            continue;
        }
        if let Some(name) = statement
            .strip_prefix("def ")
            .and_then(|header| header.strip_suffix("():"))
            .filter(|name| valid_function_name(name))
        {
            match functions.entry(name) {
                Entry::Vacant(entry) => entry.insert((line, Vec::new())),
                Entry::Occupied(_) => {
                    let message = locale.with("console-plugin-duplicate", [("name", name.into())]);
                    return Err(at_line(locale, line, &message));
                }
            };
            current = Some(name);
            continue;
        }
        let (Some(id), Some((_, steps))) = (
            step_id(statement),
            current.and_then(|name| functions.get_mut(name)),
        ) else {
            return Err(at_line(locale, line, &locale.text("console-plugin-syntax")));
        };
        let cmd = edit_command(id)
            .filter(|cmd| matches!(cmd, Cmd::LineTool(_) | Cmd::SelectAll))
            .ok_or_else(|| {
                let message = locale.with("console-plugin-step", [("name", id.into())]);
                at_line(locale, line, &message)
            })?;
        steps.push(cmd);
    }

    functions
        .into_iter()
        .map(|(name, (line, steps))| {
            if steps.is_empty() {
                let message = locale.with("console-plugin-empty", [("name", name.into())]);
                return Err(at_line(locale, line, &message));
            }
            Ok((name, steps))
        })
        .collect()
}

fn valid_function_name(name: &str) -> bool {
    let identifier_start = |byte: u8| byte.is_ascii_alphabetic() || byte == b'_';
    let mut bytes = name.bytes();
    name.len() <= 48
        && bytes.next().is_some_and(identifier_start)
        && bytes.all(|byte| identifier_start(byte) || byte.is_ascii_digit())
}

fn step_id(statement: &str) -> Option<&str> {
    let body = statement
        .strip_prefix("    ")
        .or_else(|| statement.strip_prefix('\t'))?;
    let argument = body.strip_prefix("run(")?.strip_suffix(')')?.trim();
    let quote = argument.chars().next()?;
    if matches!(quote, '\'' | '"') {
        return argument.strip_prefix(quote)?.strip_suffix(quote);
    }
    None
}

fn at_line(locale: Locale, line: usize, message: &str) -> String {
    locale
        .with(
            "console-plugin-line-error",
            [("line", line.into()), ("error", message.into())],
        )
        .into_owned()
}
