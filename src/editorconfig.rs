use crate::file_io::{Encoding, LineEnding};
use std::path::Path;

#[derive(Default)]
pub struct Rules {
    pub spaces: Option<bool>,
    pub indent: Option<usize>,
    pub tab_width: Option<usize>,
    pub encoding: Option<Encoding>,
    pub ending: Option<LineEnding>,
    pub trim: Option<bool>,
    pub final_newline: Option<bool>,
}

impl Rules {
    pub fn for_path(path: &Path) -> Self {
        let Ok(path) = std::path::absolute(path) else {
            return Self::default();
        };
        let Ok(properties) = editorconfig_core::properties(path) else {
            return Self::default();
        };
        let value = |key| properties.get(key).map(String::as_str);
        let size = |key| {
            value(key)
                .and_then(|v| v.parse::<usize>().ok())
                .filter(|v| (1..=256).contains(v))
        };
        Self {
            spaces: match value("indent_style") {
                Some("space") => Some(true),
                Some("tab") => Some(false),
                _ => None,
            },
            indent: size("indent_size"),
            tab_width: size("tab_width"),
            encoding: match value("charset") {
                Some("utf-8") => Some(Encoding::Utf8),
                Some("utf-8-bom") => Some(Encoding::Utf8Bom),
                Some("utf-16le") => Some(Encoding::Utf16Le),
                Some("utf-16be") => Some(Encoding::Utf16Be),
                Some("latin1") => Some(Encoding::Latin1),
                _ => None,
            },
            ending: match value("end_of_line") {
                Some("lf") => Some(LineEnding::Lf),
                Some("crlf") => Some(LineEnding::CrLf),
                Some("cr") => Some(LineEnding::Cr),
                _ => None,
            },
            trim: value("trim_trailing_whitespace").and_then(|v| v.parse().ok()),
            final_newline: value("insert_final_newline").and_then(|v| v.parse().ok()),
        }
    }
}
