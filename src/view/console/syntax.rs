use crate::theme::Palette;
use egui::{FontId, TextFormat, text::LayoutJob};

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
    let mut append = |text: &str, color| {
        if !text.is_empty() {
            job.append(text, 0.0, TextFormat::simple(font.clone(), color));
        }
    };
    let mut rest = text;
    if let Some(command) = rest.strip_prefix("> ") {
        append("> ", pal.text_dim);
        rest = command;
    }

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
    append(rest, pal.panel_fg);
}
