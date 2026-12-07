//! Validated display preferences, shared by commands and native rendering.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhitespaceMode {
    None,
    #[serde(alias = "tracking")]
    Selection,
    Boundary,
    Trailing,
    All,
}

impl WhitespaceMode {
    pub const ALL: [Self; 5] = [
        Self::None,
        Self::Selection,
        Self::Boundary,
        Self::Trailing,
        Self::All,
    ];
    pub fn message(self) -> &'static str {
        match self {
            Self::None => "whitespace-none",
            Self::Selection => "whitespace-selection",
            Self::Boundary => "whitespace-boundary",
            Self::Trailing => "whitespace-trailing",
            Self::All => "whitespace-all",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineEndingStyle {
    Symbol,
    Name,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlStyle {
    Name,
    Codepoint,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs::{validate_user_preferences, Settings};

    #[test]
    fn mode_aliases_and_independent_overrides_validate_without_losing_defaults() {
        let mut values = serde_json::to_value(Settings::default()).unwrap();
        values["draw_white_space"] = "tracking".into();
        values["show_spaces"] = false.into();
        values["show_line_endings"] = true.into();
        let settings: Settings = serde_json::from_value(values).unwrap();
        assert_eq!(settings.draw_white_space, WhitespaceMode::Selection);
        assert!(!settings.show_spaces && settings.show_tabs && settings.show_line_endings);
        assert!(settings.show_control_characters);
        assert!(validate_user_preferences(
            r#"{"draw_white_space":"trailing","control_character_style":"codepoint"}"#
        )
        .is_ok());
        assert!(validate_user_preferences(r#"{"draw_white_space":"typo"}"#).is_err());
        assert!(validate_user_preferences(r#"{"line_ending_style":"typo"}"#).is_err());
    }
}
