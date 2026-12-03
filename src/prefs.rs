//! Settings for the editor.
//!
//! The keys, defaults and value shapes mirror the settings file of the studied
//! editor (see `MECHANICS.md` for every source), so a settings file written for
//! it loads here unchanged and vice versa.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

fn d_font_face() -> String {
    "Menlo".into()
}
fn d_font_size() -> f32 {
    12.0
}
fn d_tab_size() -> usize {
    4
}
fn d_margin() -> usize {
    4
}
fn d_true() -> bool {
    true
}
fn d_line_spacing() -> f32 {
    1.0
}
fn d_caret_style() -> String {
    "smooth".into()
}
fn d_word_wrap() -> String {
    "auto".into()
}
fn d_utf8() -> String {
    "UTF-8".into()
}
fn d_lf() -> String {
    "LF".into()
}
fn d_dark() -> String {
    "Mariana".into()
}
fn d_light() -> String {
    "Breakers".into()
}
fn d_none() -> String {
    "none".into()
}
fn d_one() -> f32 {
    1.0
}
fn d_delay() -> f32 {
    0.2
}
fn d_auto() -> String {
    "auto".into()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub interface_language: crate::i18n::Language,
    // --- typography (Preferences.sublime-settings) ---
    #[serde(rename = "font_face")]
    pub font_face: String,
    #[serde(rename = "font_size")]
    pub font_size: f32,
    #[serde(rename = "line_spacing")]
    pub line_spacing: f32,
    #[serde(rename = "font_options")]
    pub font_options: Vec<String>,
    #[serde(rename = "draw_whitespace_options")]
    pub draw_whitespace_options: Vec<String>,

    // --- indentation / layout ---
    #[serde(rename = "tab_size")]
    pub tab_size: usize,
    #[serde(rename = "translate_tabs_to_spaces")]
    pub translate_tabs_to_spaces: bool,
    #[serde(rename = "detect_indentation")]
    pub detect_indentation: bool,
    #[serde(rename = "margin")]
    pub margin: usize,
    #[serde(rename = "rulers")]
    pub rulers: Vec<usize>,
    #[serde(rename = "draw_centered")]
    pub draw_centered: bool,
    #[serde(rename = "word_wrap")]
    pub word_wrap: String,
    #[serde(rename = "wrap_width")]
    pub wrap_width: usize,
    #[serde(rename = "word_wrap_at_preceding_space")]
    pub word_wrap_at_preceding_space: bool,
    #[serde(rename = "show_line_numbers")]
    pub show_line_numbers: bool,
    #[serde(rename = "hide_minimap")]
    pub hide_minimap: bool,
    #[serde(rename = "line_padding_top")]
    pub line_padding_top: f32,
    #[serde(rename = "line_padding_bottom")]
    pub line_padding_bottom: f32,

    // --- caret ---
    #[serde(rename = "caret_style")]
    pub caret_style: String,
    #[serde(rename = "caret_extra_width")]
    pub caret_extra_width: f32,
    #[serde(rename = "caret_extra_top")]
    pub caret_extra_top: f32,
    #[serde(rename = "caret_extra_bottom")]
    pub caret_extra_bottom: f32,
    #[serde(rename = "highlight_line")]
    pub highlight_line: bool,

    // --- behaviour ---
    #[serde(rename = "hot_exit")]
    pub hot_exit: bool,
    #[serde(rename = "copy_with_empty_selection")]
    pub copy_with_empty_selection: bool,
    #[serde(rename = "find_selected_text")]
    pub find_selected_text: bool,
    #[serde(rename = "trim_trailing_white_space_on_save")]
    pub trim_trailing_white_space_on_save: bool,
    #[serde(rename = "ensure_newline_at_eof_on_save")]
    pub ensure_newline_at_eof_on_save: bool,
    #[serde(rename = "default_line_ending")]
    pub default_line_ending: String,
    #[serde(rename = "fallback_encoding")]
    pub fallback_encoding: String,
    #[serde(rename = "draw_white_space")]
    pub draw_white_space: String,
    #[serde(rename = "indent_guide_options")]
    pub indent_guide_options: Vec<String>,
    #[serde(rename = "scroll_speed")]
    pub scroll_speed: f32,
    #[serde(rename = "overlay_scroll_bars")]
    pub overlay_scroll_bars: String,
    #[serde(rename = "incremental_find_delay")]
    pub incremental_find_delay: f32,
    #[serde(rename = "gpu_window")]
    pub gpu_window: bool,
    #[serde(rename = "show_tab_close_buttons")]
    pub show_tab_close_buttons: bool,
    #[serde(rename = "tab_overdraw")]
    pub tab_overdraw: bool,

    // --- appearance ---
    #[serde(rename = "theme")]
    pub theme: String,
    #[serde(rename = "color_scheme")]
    pub color_scheme: String,
    #[serde(rename = "color_scheme_dark")]
    pub color_scheme_dark: String,
    #[serde(rename = "color_scheme_light")]
    pub color_scheme_light: String,

    // --- window, not a setting of the original: estimated ---
    #[serde(rename = "window_width")]
    pub window_width: f32,
    #[serde(rename = "window_height")]
    pub window_height: f32,
    #[serde(rename = "side_bar_visible")]
    pub side_bar_visible: bool,
    #[serde(rename = "panel_visible")]
    pub panel_visible: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            interface_language: crate::i18n::Language::System,
            font_face: d_font_face(),
            font_size: d_font_size(),
            line_spacing: d_line_spacing(),
            font_options: vec![],
            draw_whitespace_options: vec!["selection".into()],
            tab_size: d_tab_size(),
            translate_tabs_to_spaces: false,
            detect_indentation: true,
            margin: d_margin(),
            rulers: vec![80],
            draw_centered: false,
            word_wrap: d_word_wrap(),
            wrap_width: 0,
            word_wrap_at_preceding_space: false,
            show_line_numbers: true,
            hide_minimap: false,
            line_padding_top: 0.0,
            line_padding_bottom: 0.0,
            caret_style: d_caret_style(),
            caret_extra_width: 0.0,
            caret_extra_top: 0.0,
            caret_extra_bottom: 0.0,
            highlight_line: true,
            hot_exit: true,
            copy_with_empty_selection: true,
            find_selected_text: true,
            trim_trailing_white_space_on_save: false,
            ensure_newline_at_eof_on_save: false,
            default_line_ending: d_lf(),
            fallback_encoding: d_utf8(),
            draw_white_space: d_none(),
            indent_guide_options: vec!["draw_normal".into()],
            scroll_speed: d_one(),
            overlay_scroll_bars: d_enabled(),
            incremental_find_delay: d_delay(),
            gpu_window: false,
            show_tab_close_buttons: true,
            tab_overdraw: true,
            theme: "Default".into(),
            color_scheme: d_dark(),
            color_scheme_dark: d_dark(),
            color_scheme_light: d_light(),
            window_width: 1100.0,
            window_height: 700.0,
            side_bar_visible: true,
            panel_visible: false,
        }
    }
}

fn d_enabled() -> String {
    "enabled".into()
}

impl Settings {
    /// Where settings live: `<cwd>/data/` next to the app, then the usual user
    /// config directory, so an existing settings file is picked up.
    pub fn load_from_disk(start: &std::path::Path) -> (Settings, Vec<PathBuf>) {
        let mut loaded = vec![];
        let mut s = Settings::default();
        for p in Self::candidate_paths(start) {
            if let Ok(text) = std::fs::read_to_string(&p) {
                match serde_json_lenient(&text) {
                    Ok(v) => {
                        if let Ok(ok) = serde_json::from_value::<Settings>(v) {
                            s = ok;
                            loaded.push(p);
                        }
                    }
                    Err(e) => eprintln!("ignoring {}: {e}", p.display()),
                }
            }
        }
        if let Some(language) = language_path().and_then(|path| read_language(&path)) {
            s.interface_language = language;
        }
        (s, loaded)
    }

    pub fn candidate_paths(start: &std::path::Path) -> Vec<PathBuf> {
        let mut v = vec![start.join("data").join("Preferences.json")];
        if let Some(path) = crate::session::session_dir() {
            v.push(path.with_file_name("Preferences.json"));
        }
        v
    }

    pub fn save_to_disk(&self, start: &std::path::Path) -> Option<PathBuf> {
        let p = start.join("data").join("Preferences.json");
        crate::file_io::create_parent(&p).ok()?;
        let expected = crate::file_io::FileStamp::at(&p).ok()?;
        crate::file_io::atomic_write(&p, expected.as_ref(), |writer| {
            serde_json::to_writer_pretty(writer, self).map_err(std::io::Error::other)
        })
        .ok()?;
        Some(p)
    }

    pub fn wrap_enabled(&self) -> bool {
        match self.word_wrap.as_str() {
            "off" | "false" => false,
            _ => true,
        }
    }
}

fn language_path() -> Option<std::path::PathBuf> {
    Some(crate::session::session_dir()?.with_file_name("InterfaceLanguage.json"))
}

fn read_language(path: &std::path::Path) -> Option<crate::i18n::Language> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

pub fn save_language(language: crate::i18n::Language) -> std::io::Result<()> {
    let path = language_path().ok_or_else(|| std::io::Error::other("config directory unavailable"))?;
    write_language(&path, language)
}

fn write_language(path: &std::path::Path, language: crate::i18n::Language) -> std::io::Result<()> {
    crate::file_io::create_parent(path)?;
    let expected = crate::file_io::FileStamp::at(path)?;
    crate::file_io::atomic_write(path, expected.as_ref(), |writer| {
        serde_json::to_writer(writer, &language).map_err(std::io::Error::other)
    })?;
    Ok(())
}

#[cfg(test)]
mod language_tests {
    use super::*;
    use crate::i18n::Language;

    #[test]
    fn manual_language_and_follow_system_round_trip() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("axtext/InterfaceLanguage.json");
        for language in [Language::SimplifiedChinese, Language::English, Language::System] {
            write_language(&path, language).unwrap();
            assert_eq!(read_language(&path), Some(language));
        }
    }
}

/// The original's settings files are JSON with `//` comments and trailing
/// commas, so strip both before parsing.
pub fn serde_json_lenient(text: &str) -> Result<serde_json::Value, String> {
    let mut out = String::with_capacity(text.len());
    let mut in_string = false;
    let mut prev_backslash = false;
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        if in_string {
            out.push(c);
            if c == '"' && !prev_backslash {
                in_string = false;
            }
            prev_backslash = c == '\\' && !prev_backslash;
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                prev_backslash = false;
                out.push(c);
            }
            '/' => {
                if it.peek() == Some(&'/') {
                    for c in it.by_ref() {
                        if c == '\n' {
                            out.push(c);
                            break;
                        }
                    }
                } else if it.peek() == Some(&'*') {
                    it.next();
                    while let Some(c) = it.next() {
                        if c == '*' && it.peek() == Some(&'/') {
                            it.next();
                            break;
                        }
                    }
                } else {
                    out.push(c);
                }
            }
            _ => out.push(c),
        }
    }
    // drop trailing commas
    let cleaned = strip_trailing_commas(&out);
    serde_json::from_str(&cleaned).map_err(|e| e.to_string())
}

fn strip_trailing_commas(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let b: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < b.len() {
        if b[i] == ',' {
            let mut j = i + 1;
            while j < b.len() && b[j].is_whitespace() {
                j += 1;
            }
            if j < b.len() && (b[j] == '}' || b[j] == ']') {
                i += 1;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    out
}
