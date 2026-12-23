//! Line addresses and commands in the console's Vim-style syntax.

use super::{App, OUTPUT_LIMIT};
use crate::buffer::{LineRangeEdit, Pt};
use crate::cmd::Cmd;
use crate::search::MATCH_LIMIT;
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LineCommand {
    Sort,
    Print,
    Delete,
    Join,
    Substitute,
}

const COMMANDS: &[(&str, LineCommand)] = &[
    ("sort", LineCommand::Sort),
    ("p", LineCommand::Print),
    ("print", LineCommand::Print),
    ("d", LineCommand::Delete),
    ("delete", LineCommand::Delete),
    ("j", LineCommand::Join),
    ("join", LineCommand::Join),
    ("s", LineCommand::Substitute),
    ("substitute", LineCommand::Substitute),
];

pub(super) fn names() -> impl Iterator<Item = &'static str> {
    COMMANDS.iter().map(|&(name, _)| name)
}

pub(super) fn split_range(input: &str) -> (&str, &str) {
    let end = input
        .find(|ch: char| !(ch.is_ascii_digit() || matches!(ch, '%' | '.' | '$' | ',')))
        .unwrap_or(input.len());
    let (range, rest) = input.split_at(end);
    (range, rest.trim_start())
}

pub(super) fn parse(input: &str) -> Option<(LineCommand, &str, &str)> {
    let (range, rest) = split_range(input);
    let end = rest
        .find(|ch: char| !ch.is_ascii_alphabetic())
        .unwrap_or(rest.len());
    let (name, tail) = rest.split_at(end);
    let command = COMMANDS.iter().find(|(alias, _)| *alias == name)?.1;
    if tail.is_empty()
        || tail.starts_with(char::is_whitespace)
        || (command == LineCommand::Substitute && tail.starts_with('/'))
    {
        Some((command, range, tail.trim_start()))
    } else {
        None
    }
}

fn line_range(
    spec: &str,
    command: LineCommand,
    current: usize,
    last: usize,
) -> Option<Range<usize>> {
    let address = |part: &str| match part {
        "." => Some(current),
        "$" => Some(last),
        number => number.parse().ok().filter(|line| (1..=last).contains(line)),
    };
    let (first, end) = match spec {
        "%" => (1, last),
        "" if command == LineCommand::Sort => (1, last),
        "" if command == LineCommand::Join => (current, (current + 1).min(last)),
        "" => (current, current),
        _ => {
            let (first, end) = spec.split_once(',').unwrap_or((spec, spec));
            (address(first)?, address(end)?)
        }
    };
    (first <= end).then(|| first - 1..end)
}

impl App {
    pub(super) fn submit_line_command(&mut self, input: &str, ctx: &egui::Context) -> bool {
        let Some((command, range, args)) = parse(input) else {
            return false;
        };
        if self.settings_active() || !self.available_command(&Cmd::GotoLine) {
            self.console.print(self.locale.text("console-unavailable"));
            return true;
        }
        let Some(buf) = self.buf() else {
            return true;
        };
        let last = buf.text_line_count().max(1);
        let current = (buf.head().line + 1).min(last);
        let Some(lines) = line_range(range, command, current, last) else {
            self.console
                .print(self.locale.text("console-ex-range-error"));
            return true;
        };
        if command != LineCommand::Substitute && !args.is_empty() {
            self.console.print(self.locale.text("console-no-args"));
            return true;
        }
        if command == LineCommand::Print {
            let mut output: Vec<_> = lines
                .clone()
                .take(OUTPUT_LIMIT - 2)
                .map(|line| {
                    let source = buf.line_text(line);
                    match source.char_indices().nth(1024) {
                        Some((end, _)) => format!("{}…", &source[..end]),
                        None => source.to_owned(),
                    }
                })
                .collect();
            if lines.len() > output.len() {
                output.push(self.locale.text("console-ex-print-limit").into_owned());
            }
            for line in output {
                self.console.print(line);
            }
            return true;
        }
        if command == LineCommand::Substitute {
            self.submit_substitution(lines, args, ctx);
            return true;
        }
        let edit = match command {
            LineCommand::Sort => LineRangeEdit::Sort,
            LineCommand::Delete => LineRangeEdit::Delete,
            LineCommand::Join => LineRangeEdit::Join,
            LineCommand::Print | LineCommand::Substitute => unreachable!(),
        };
        self.run_console_commands(
            &[&Cmd::EditLineRange {
                start: lines.start,
                end: lines.end,
                edit,
            }],
            ctx,
        );
        true
    }

    fn submit_substitution(&mut self, lines: Range<usize>, args: &str, ctx: &egui::Context) {
        if self.tabs[self.cur].is_read_only() {
            self.console
                .print(self.locale.text("status-document-read-only"));
            return;
        }
        let Some((pattern, text, global)) = substitution(args) else {
            self.console
                .print(self.locale.text("console-ex-substitute-usage"));
            return;
        };
        let pattern = match regex::Regex::new(&pattern) {
            Ok(pattern) => pattern,
            Err(error) => {
                self.console.print(self.locale.with(
                    "console-ex-regex-error",
                    [("error", error.to_string().into())],
                ));
                return;
            }
        };
        let Some(buf) = self.buf() else {
            return;
        };
        let mut spans = Vec::new();
        for line in lines {
            let source = buf.line_text(line);
            let mut offset = 0;
            let mut column = 0;
            let limit = if global { usize::MAX } else { 1 };
            for hit in pattern.find_iter(source).take(limit) {
                if hit.as_str() == text {
                    continue;
                }
                if spans.len() == MATCH_LIMIT {
                    self.console
                        .print(self.locale.text("status-replace-narrow"));
                    return;
                }
                column += source[offset..hit.start()].chars().count();
                let start = Pt::new(line, column);
                column += hit.as_str().chars().count();
                spans.push((start, Pt::new(line, column)));
                offset = hit.end();
            }
        }
        self.run_console_commands(&[&Cmd::ReplaceSpans { spans, text }], ctx);
    }
}

fn substitution(args: &str) -> Option<(String, String, bool)> {
    let mut chars = args.strip_prefix('/')?.chars();
    let mut pattern = String::new();
    loop {
        match chars.next()? {
            '/' => break,
            '\\' => {
                let next = chars.next()?;
                if next != '/' {
                    pattern.push('\\');
                }
                pattern.push(next);
            }
            ch => pattern.push(ch),
        }
    }
    if pattern.is_empty() {
        return None;
    }
    let mut text = String::new();
    while let Some(ch) = chars.next() {
        match ch {
            '/' => {
                return match chars.as_str().trim() {
                    "" => Some((pattern, text, false)),
                    "g" => Some((pattern, text, true)),
                    _ => None,
                }
            }
            '\\' => match chars.next()? {
                next @ ('/' | '\\') => text.push(next),
                _ => return None,
            },
            ch => text.push(ch),
        }
    }
    Some((pattern, text, false))
}
