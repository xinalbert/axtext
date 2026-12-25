use crate::theme::Palette;
use crate::ui::console::{OutputLine, OutputStyle};
use egui::{Color32, FontId, TextFormat, text::LayoutJob};
use regex::Regex;
use std::sync::LazyLock;

pub(super) fn append_output(
    job: &mut LayoutJob,
    line: &OutputLine,
    font: &FontId,
    pal: Palette,
    is_plugin: impl Fn(&str) -> bool,
) {
    let text = &line.text;
    match line.style {
        OutputStyle::Text => append(job, text, font, pal.panel_fg),
        OutputStyle::Command { offset } => {
            let (prefix, command) = text.split_at(offset);
            append(job, prefix, font, pal.text_dim);
            append_command(job, command, font, pal, is_plugin);
        }
        OutputStyle::Completions => {
            for (index, command) in text.split("  ").enumerate() {
                if index > 0 {
                    append(job, "  ", font, pal.panel_fg);
                }
                append_command(job, command, font, pal, &is_plugin);
            }
        }
        OutputStyle::Plugin => append_plugin_output(job, text, font, pal),
        OutputStyle::Diagnostic {
            level,
            severity_end,
            location_end,
            target,
        } => {
            let color = crate::view::diagnostic_color(level, &pal);
            append(job, &text[..severity_end], font, color);
            let location = &text[severity_end..location_end];
            if target.is_some() {
                let mut format = TextFormat::simple(font.clone(), pal.support);
                format.underline = egui::Stroke::new(1.0, pal.support);
                job.append(location, 0.0, format);
            } else {
                append(job, location, font, pal.panel_fg);
            }
            append_numbers(job, &text[location_end..], font, pal);
        }
        OutputStyle::Statistics => append_numbers(job, text, font, pal),
    }
}

fn append_plugin_output(job: &mut LayoutJob, text: &str, font: &FontId, pal: Palette) {
    if let Some(details) = text.strip_prefix("Error: ") {
        append(job, "Error: ", font, pal.keyword);
        append_numbers(job, details, font, pal);
    } else if let Some(details) = text.strip_prefix("Warning: ") {
        append(job, "Warning: ", font, pal.number);
        append_numbers(job, details, font, pal);
    } else if let Some(details) = text.strip_prefix("Info: ") {
        append(job, "Info: ", font, pal.support);
        append_numbers(job, details, font, pal);
    } else if text
        .strip_prefix("Line ")
        .and_then(|rest| rest.split_once(": "))
        .is_some_and(|(line, _)| line.parse::<usize>().is_ok())
    {
        append_numbers(job, text, font, pal);
    } else {
        for (index, field) in text.split(" | ").enumerate() {
            if index > 0 {
                append(job, " | ", font, pal.panel_fg);
            }
            let numeric_value = field
                .split_once(": ")
                .or_else(|| field.split_once('：'))
                .map(|(_, value)| value.trim_start())
                .filter(|value| {
                    is_number(value) || value.strip_suffix('%').is_some_and(is_number)
                });
            if let Some(value) = numeric_value {
                append(job, &field[..field.len() - value.len()], font, pal.panel_fg);
                append(job, value, font, pal.number);
            } else if field.contains('\t') {
                for (column, value) in field.split('\t').enumerate() {
                    if column > 0 {
                        append(job, "\t", font, pal.panel_fg);
                    }
                    append(
                        job,
                        value,
                        font,
                        if is_number(value) { pal.number } else { pal.panel_fg },
                    );
                }
            } else {
                append(job, field, font, pal.panel_fg);
            }
        }
    }
}

fn append_numbers(job: &mut LayoutJob, text: &str, font: &FontId, pal: Palette) {
    static NUMBER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\b[0-9]+(?:[.,][0-9]+)*\b").unwrap());
    let mut start = 0;
    for number in NUMBER.find_iter(text) {
        append(job, &text[start..number.start()], font, pal.panel_fg);
        append(job, number.as_str(), font, pal.number);
        start = number.end();
    }
    append(job, &text[start..], font, pal.panel_fg);
}

fn is_number(text: &str) -> bool {
    text.parse::<f64>().is_ok_and(f64::is_finite)
}

fn append(job: &mut LayoutJob, text: &str, font: &FontId, color: Color32) {
    if !text.is_empty() {
        job.append(text, 0.0, TextFormat::simple(font.clone(), color));
    }
}

pub(super) fn command_job(
    text: &str,
    font: &FontId,
    pal: Palette,
    is_plugin: impl Fn(&str) -> bool,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    append_command(&mut job, text, font, pal, is_plugin);
    job
}

pub(super) fn append_command(
    job: &mut LayoutJob,
    text: &str,
    font: &FontId,
    pal: Palette,
    is_plugin: impl Fn(&str) -> bool,
) {
    let mut append = |text, color| append(job, text, font, color);
    let mut rest = text;

    // After help, color the subject with the same rules as an entered command.
    for _ in 0..2 {
        let trimmed = rest.trim_start();
        append(&rest[..rest.len() - trimmed.len()], pal.panel_fg);
        let end = trimmed.find(char::is_whitespace).unwrap_or(trimmed.len());
        let (word, tail) = trimmed.split_at(end);
        rest = tail;

        let command = word.trim_start_matches(|ch: char| {
            ch.is_ascii_digit() || matches!(ch, ':' | ',' | '%' | '$' | '.')
        });
        let prefix = &word[..word.len() - command.len()];
        let mut offset = 0;
        for part in prefix
            .as_bytes()
            .chunk_by(|a, b| a.is_ascii_digit() == b.is_ascii_digit())
        {
            let end = offset + part.len();
            let color = if part[0].is_ascii_digit() {
                pal.number
            } else {
                pal.text_dim
            };
            append(&prefix[offset..end], color);
            offset = end;
        }
        let color = if command.starts_with("plugin.") || is_plugin(command) {
            pal.support
        } else {
            pal.keyword
        };
        if let Some((name @ ("s" | "substitute"), args)) = command.split_once('/') {
            append(name, color);
            append("/", pal.panel_fg);
            append(args, pal.panel_fg);
        } else {
            append(command, color);
        }

        if command == "goto-line" && rest.trim().bytes().all(|byte| byte.is_ascii_digit()) {
            append(rest, pal.number);
            rest = "";
        }
        if command != "help" {
            break;
        }
    }
    for part in rest.split_inclusive(char::is_whitespace) {
        let token = part.trim_end();
        append(token, if is_number(token) { pal.number } else { pal.panel_fg });
        append(&part[token.len()..], pal.panel_fg);
    }
}
