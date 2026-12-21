//! Settings for the editor.
//!
//! The bundled configuration supplies defaults for keys absent from the user file.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

mod defaults;
mod invisibles;
pub(crate) mod key_bindings;
pub(crate) mod external_commands;
pub(crate) mod snippets;
pub(crate) mod form;
pub use invisibles::{ControlStyle, LineEndingStyle, WhitespaceMode};
pub(crate) use invisibles::{
    control_name, is_bidi_control, whitespace_kind, Invisible, InvisibleVisibility, WhitespaceKind,
};

pub(crate) use defaults::localized as localized_defaults;
const PREFERENCES_NAME: &str = "Preferences.json";

static DEFAULTS: LazyLock<Settings> = LazyLock::new(|| {
    let defaults = serde_json_lenient(defaults::SOURCE).expect("parse bundled preferences");
    serde_json::from_value(defaults).expect("decode bundled preferences")
});

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settings {
    pub key_bindings: key_bindings::Bindings,
    pub(crate) external_commands: external_commands::Commands,
    pub(crate) snippets: snippets::Snippets,
    pub interface_language: crate::i18n::Language,
    pub git_enabled: bool,
    pub git_executable: String,
    // --- typography (Preferences.sublime-settings) ---
    #[serde(rename = "font_face")]
    pub font_face: String,
    #[serde(deserialize_with = "finite_float")]
    pub font_size: f32,
    #[serde(deserialize_with = "finite_float")]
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
    pub show_rulers: bool,
    #[serde(deserialize_with = "positive_width")]
    pub ruler_width: f32,
    pub ruler_color: Option<String>,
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
    pub code_outline: bool,
    pub outline_follow_editor: bool,
    pub outline_show_brackets: bool,
    #[serde(deserialize_with = "positive_width")]
    pub outline_width: f32,
    #[serde(deserialize_with = "finite_float")]
    pub line_padding_top: f32,
    #[serde(deserialize_with = "finite_float")]
    pub line_padding_bottom: f32,

    // --- caret ---
    #[serde(rename = "caret_style")]
    pub caret_style: String,
    #[serde(deserialize_with = "finite_float")]
    pub caret_extra_width: f32,
    #[serde(deserialize_with = "finite_float")]
    pub caret_extra_top: f32,
    #[serde(deserialize_with = "finite_float")]
    pub caret_extra_bottom: f32,
    #[serde(rename = "highlight_line")]
    pub highlight_line: bool,
    pub highlight_line_color: Option<String>,

    // --- behaviour ---
    pub auto_close_brackets: bool,
    pub auto_close_quotes: bool,
    pub auto_surround: bool,
    pub auto_delete_pairs: bool,
    pub auto_indent: bool,
    #[serde(default = "default_true")]
    pub remove_bidi_controls_on_paste: bool,
    #[serde(rename = "hot_exit")]
    pub hot_exit: bool,
    pub log_retention_days: std::num::NonZeroU32,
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
    pub background_load_budget_mib: std::num::NonZeroU32,
    #[serde(rename = "draw_white_space")]
    pub draw_white_space: WhitespaceMode,
    pub show_spaces: bool,
    pub show_tabs: bool,
    pub show_unicode_whitespace: bool,
    pub show_line_endings: bool,
    pub line_ending_style: LineEndingStyle,
    pub show_control_characters: bool,
    #[serde(default)]
    pub invisible_character_visibility: InvisibleVisibility,
    pub control_character_style: ControlStyle,
    pub whitespace_color: Option<String>,
    pub trailing_whitespace_color: Option<String>,
    pub control_character_color: Option<String>,
    #[serde(rename = "indent_guide_options")]
    pub indent_guide_options: Vec<String>,
    pub show_indent_guides: Option<bool>,
    #[serde(deserialize_with = "positive_width")]
    pub indent_guide_width: f32,
    pub indent_guide_color: Option<String>,
    #[serde(deserialize_with = "finite_float")]
    pub scroll_speed: f32,
    #[serde(rename = "overlay_scroll_bars")]
    pub overlay_scroll_bars: String,
    #[serde(deserialize_with = "finite_float")]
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
    #[serde(default)]
    pub ui_colors: std::collections::BTreeMap<String, String>,
    #[serde(rename = "color_scheme")]
    pub color_scheme: String,
    #[serde(rename = "color_scheme_dark")]
    pub color_scheme_dark: String,
    #[serde(rename = "color_scheme_light")]
    pub color_scheme_light: String,

    // --- window, not a setting of the original: estimated ---
    #[serde(deserialize_with = "finite_float")]
    pub window_width: f32,
    #[serde(deserialize_with = "finite_float")]
    pub window_height: f32,
    #[serde(rename = "side_bar_visible")]
    pub side_bar_visible: bool,
    #[serde(rename = "panel_visible")]
    pub panel_visible: bool,
}

impl Default for Settings {
    fn default() -> Self {
        DEFAULTS.clone()
    }
}

impl Settings {
    pub fn load_from_disk(start: &Path) -> (Self, Vec<PathBuf>, PathBuf) {
        let legacy = start.join("data").join(PREFERENCES_NAME);
        let user = crate::session::session_dir().map(|path| path.with_file_name(PREFERENCES_NAME));
        let (settings, loaded) = Self::load_layers(&legacy, user.as_deref());
        (settings, loaded, user.unwrap_or(legacy))
    }

    fn load_layers(legacy: &Path, user: Option<&Path>) -> (Self, Vec<PathBuf>) {
        let (mut values, mut loaded) = inherited_layers(legacy, user);
        if let Some(user) = user {
            load_overrides(user, &mut values, &mut loaded, true);
        }
        let settings =
            serde_json::from_value(Value::Object(values)).expect("decode validated preferences");
        (settings, loaded)
    }

    pub(crate) fn inherited_values(start: &Path, user: &Path) -> Map<String, Value> {
        inherited_layers(&start.join("data").join(PREFERENCES_NAME), Some(user)).0
    }

    pub(crate) fn reload_user_preferences(start: &Path, user: &Path) -> io::Result<Self> {
        let mut values = Self::inherited_values(start, user);
        values.extend(read_overrides(user)?.unwrap_or_default());
        serde_json::from_value(Value::Object(values)).map_err(io::Error::other)
    }

    pub(crate) fn changes_since(&self, previous: &Self) -> Map<String, Value> {
        let previous = setting_values(previous);
        let mut changed = setting_values(self);
        changed.retain(|key, value| previous.get(key) != Some(value));
        changed
    }

    pub(crate) fn with_changes(&self, changes: &Map<String, Value>) -> Self {
        let mut values = setting_values(self);
        values.extend(changes.clone());
        serde_json::from_value(Value::Object(values)).expect("apply validated preference changes")
    }

    pub(crate) fn indentation(&self) -> (usize, bool, bool) {
        (self.tab_size, self.translate_tabs_to_spaces, self.detect_indentation)
    }

    pub fn save_override(&self, path: &Path, key: &str) -> io::Result<()> {
        let value = setting_values(self).remove(key).expect("known setting key");
        let expected = crate::file_io::FileStamp::at(path)?;
        let text = read_override_text(path)?.unwrap_or_else(|| "{\n}\n".to_owned());
        let overrides = parse_overrides(&text)?;
        if overrides.get(key) == Some(&value) {
            return Ok(());
        }
        let text = form::update_source(&text, key, form::Edit::Set(value), &Value::Null)?;
        crate::file_io::create_parent(path)?;
        crate::file_io::atomic_write(path, expected.as_ref(), |writer| {
            writer.write_all(text.as_bytes())
        })?;
        Ok(())
    }

    pub fn wrap_enabled(&self) -> bool {
        !matches!(self.word_wrap.as_str(), "off" | "false")
    }

    pub fn indent_guides_enabled(&self) -> bool {
        self.show_indent_guides.unwrap_or_else(|| {
            self.indent_guide_options
                .iter()
                .any(|value| value != "none")
        })
    }
}

fn inherited_layers(legacy: &Path, user: Option<&Path>) -> (Map<String, Value>, Vec<PathBuf>) {
    let mut values = setting_values(&DEFAULTS);
    let mut loaded = Vec::new();
    if Some(legacy) != user {
        load_overrides(legacy, &mut values, &mut loaded, user.is_none());
    }
    if let Some(user) = user {
        let language = user.with_file_name("InterfaceLanguage.json");
        if let Some(value) = read_legacy_language(&language) {
            values.insert("interface_language".to_owned(), value);
        }
    }
    (values, loaded)
}

fn finite_float<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<f32, D::Error> {
    let value = f32::deserialize(deserializer)?;
    if value.is_finite() {
        Ok(value)
    } else {
        Err(serde::de::Error::custom("expected a finite number"))
    }
}

fn positive_width<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<f32, D::Error> {
    let width = f32::deserialize(deserializer)?;
    if width.is_finite() && width > 0.0 {
        Ok(width)
    } else {
        Err(serde::de::Error::custom(
            "expected a positive, finite line width",
        ))
    }
}

fn default_true() -> bool {
    true
}

fn setting_values(settings: &Settings) -> Map<String, Value> {
    match serde_json::to_value(settings).expect("encode preferences") {
        Value::Object(values) => values,
        _ => unreachable!("preferences must serialize to an object"),
    }
}

fn read_legacy_language(path: &Path) -> Option<Value> {
    let bytes = std::fs::read(path).ok()?;
    let language: crate::i18n::Language = serde_json::from_slice(&bytes).ok()?;
    serde_json::to_value(language).ok()
}

fn read_overrides(path: &Path) -> io::Result<Option<Map<String, Value>>> {
    read_override_text(path)?
        .as_deref()
        .map(parse_overrides)
        .transpose()
}

fn read_override_text(path: &Path) -> io::Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub(crate) fn parse_overrides(text: &str) -> io::Result<Map<String, Value>> {
    match serde_json_lenient(text.trim_start_matches('\u{feff}')).map_err(io::Error::other)? {
        Value::Object(overrides) => Ok(overrides),
        _ => Err(io::Error::other("expected an object")),
    }
}

pub(crate) fn validate_user_preferences(text: &str) -> io::Result<()> {
    let mut values = setting_values(&DEFAULTS);
    values.extend(parse_overrides(text)?);
    serde_json::from_value::<Settings>(Value::Object(values)).map_err(io::Error::other)?;
    Ok(())
}

fn load_overrides(
    path: &Path,
    values: &mut Map<String, Value>,
    loaded: &mut Vec<PathBuf>,
    allow_external_commands: bool,
) {
    let overrides = match read_overrides(path) {
        Ok(Some(overrides)) => overrides,
        Ok(None) => return,
        Err(error) => {
            eprintln!("ignoring {}: {error}", path.display());
            return;
        }
    };
    for (key, value) in overrides {
        if key == "external_commands" && !allow_external_commands {
            continue;
        }
        let Some(previous) = values.get_mut(&key) else {
            continue;
        };
        let previous = std::mem::replace(previous, value);
        if let Err(error) = serde_json::from_value::<Settings>(Value::Object(values.clone())) {
            eprintln!("ignoring {} in {}: {error}", key, path.display());
            values.insert(key, previous);
        }
    }
    loaded.push(path.to_path_buf());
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
    let mut chars = s.chars();
    let mut in_string = false;
    let mut escaped = false;
    while let Some(c) = chars.next() {
        if in_string {
            if c == '"' && !escaped {
                in_string = false;
            }
            escaped = c == '\\' && !escaped;
        } else if c == '"' {
            in_string = true;
        } else if c == ',' && chars.as_str().trim_start().starts_with(['}', ']']) {
            continue;
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Language;
    use std::fs;

    #[test]
    fn external_commands_load_from_user_preferences() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("legacy.json");
        let user = dir.path().join(PREFERENCES_NAME);
        let config = r#"{"external_commands":[{"name":"Example","command":"python3","shortcut":"Ctrl+B","args":["${file}"]}]}"#;
        fs::write(&legacy, config).unwrap();
        assert!(Settings::load_layers(&legacy, Some(&user)).0.external_commands.get("Example").is_none());
        fs::write(&user, config).unwrap();
        assert!(Settings::load_layers(&legacy, Some(&user)).0.external_commands.get("Example").is_some());
        for invalid in [
            config.replace("Ctrl+B", "Primary+S"),
            config.replace("${file}", "${unknown}"),
            config.replace("python3", "./python3"),
        ] {
            assert!(validate_user_preferences(&invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn user_keys_override_legacy_and_bundled_defaults_individually() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("legacy.json");
        let user = dir.path().join(PREFERENCES_NAME);
        let (defaults, sources) = Settings::load_layers(&legacy, Some(&user));
        assert!(sources.is_empty());
        assert!(defaults.show_rulers);
        assert_eq!(defaults.rulers, vec![80]);
        assert_eq!(defaults.ruler_width, 1.0);
        assert!(defaults.indent_guides_enabled());

        fs::write(
            &legacy,
            r#"{"font_size": 15, "hot_exit": false, "indent_guide_options": []}"#,
        )
        .unwrap();
        fs::write(dir.path().join("InterfaceLanguage.json"), r#""zh-CN""#).unwrap();
        fs::write(
            &user,
            r#"{
          // A malformed width does not hide the rest of the user settings.
          "font_size": 18,
          "show_rulers": false,
          "ruler_width": 0.0,
          "interface_language": "en-US",
        }"#,
        )
        .unwrap();
        let (settings, sources) = Settings::load_layers(&legacy, Some(&user));
        assert_eq!(sources, vec![legacy.clone(), user.clone()]);
        assert_eq!(settings.interface_language, Language::English);
        assert_eq!(settings.font_size, 18.0);
        assert!(!settings.hot_exit);
        assert!(!settings.show_rulers);
        assert_eq!(settings.rulers, vec![80]);
        assert_eq!(settings.ruler_width, 1.0);
        assert!(!settings.indent_guides_enabled());
        fs::remove_file(&user).unwrap();
        assert_eq!(
            Settings::load_layers(&legacy, Some(&user))
                .0
                .interface_language,
            Language::SimplifiedChinese
        );
    }

    #[test]
    fn typing_options_inherit_defaults_and_load_independent_user_overrides() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(PREFERENCES_NAME);
        let legacy = dir.path().join("legacy.json");
        let defaults = Settings::load_layers(&legacy, Some(&path)).0;
        assert!(
            defaults.auto_close_brackets
                && defaults.auto_close_quotes
                && defaults.auto_surround
                && defaults.auto_delete_pairs
                && defaults.auto_indent
        );
        fs::write(
            &path,
            r#"{"auto_close_quotes": false, "auto_indent": false}"#,
        )
        .unwrap();
        let loaded = Settings::load_layers(&legacy, Some(&path)).0;
        assert!(loaded.auto_close_brackets && loaded.auto_surround && loaded.auto_delete_pairs);
        assert!(!loaded.auto_close_quotes && !loaded.auto_indent);
        validate_user_preferences(r#"{"auto_close_brackets": false}"#).unwrap();
        assert!(validate_user_preferences(r#"{"auto_delete_pairs": "yes"}"#).is_err());
    }

    #[test]
    fn saving_one_override_preserves_other_keys_and_rejects_malformed_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(PREFERENCES_NAME);
        let original = concat!(
            "\u{feff}{\r\n  // Keep this comment\r\n",
            "  \"ruler_color\": \"#80aaff\",\r\n",
            "  \"interface_language\": \"system\",\r\n",
            "  \"unknown\": \",}\",\r\n}\r\n",
        );
        fs::write(&path, original).unwrap();
        for language in [
            Language::SimplifiedChinese,
            Language::English,
            Language::System,
        ] {
            let settings = Settings {
                interface_language: language,
                ..Settings::default()
            };
            settings.save_override(&path, "interface_language").unwrap();
            let (loaded, _) = Settings::load_layers(&dir.path().join("legacy.json"), Some(&path));
            assert_eq!(loaded.interface_language, language);
            assert_eq!(loaded.ruler_color.as_deref(), Some("#80aaff"));
            assert_eq!(
                fs::read_to_string(&path).unwrap(),
                original.replace("system", language.tag())
            );
        }
        let overrides = read_overrides(&path).unwrap().unwrap();
        assert_eq!(overrides.len(), 3);
        assert_eq!(overrides["unknown"], ",}");
        let malformed = "{ broken";
        fs::write(&path, malformed).unwrap();
        assert!(Settings::default()
            .save_override(&path, "show_rulers")
            .is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), malformed);
    }
}
