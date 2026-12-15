//! Validated display preferences, shared by commands and native rendering.

use crate::file_io::LineEnding;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Invisible {
    Character(char),
    Ending(LineEnding),
}

impl Invisible {
    pub(crate) fn key(self) -> String {
        match self {
            Self::Character(ch) => format!("U+{:04X}", ch as u32),
            Self::Ending(ending) => ending.label().to_owned(),
        }
    }

    pub(crate) fn whitespace() -> impl Iterator<Item = Self> {
        [' ', '\t', '\u{a0}', '\u{1680}']
            .into_iter()
            .chain('\u{2000}'..='\u{200a}')
            .chain(['\u{202f}', '\u{205f}', '\u{3000}'])
            .map(Self::Character)
    }

    pub(crate) fn controls() -> impl Iterator<Item = Self> {
        ('\0'..='\u{9f}')
            .filter(|&ch| control_name(ch).is_some())
            .chain(['\u{ad}', '\u{61c}', '\u{200b}', '\u{200e}', '\u{200f}'])
            .chain('\u{2028}'..='\u{202e}')
            .chain(['\u{2060}'])
            .chain('\u{2066}'..='\u{2069}')
            .chain(['\u{feff}'])
            .map(Self::Character)
    }

    pub(crate) fn endings() -> [Self; 3] {
        LineEnding::ALL.map(Self::Ending)
    }
}

/// Per-character visibility. Missing entries follow the display mode.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(try_from = "BTreeMap<String, bool>", into = "BTreeMap<String, bool>")]
pub struct InvisibleVisibility(Arc<BTreeMap<Invisible, bool>>);

impl InvisibleVisibility {
    pub(crate) fn get(&self, item: Invisible) -> Option<bool> {
        self.0.get(&item).copied()
    }

    pub(crate) fn shows_whitespace(&self) -> bool {
        self.0.iter().any(|(item, &show)| {
            show && matches!(item, Invisible::Character(ch) if whitespace_kind(*ch).is_some())
        })
    }
}

impl TryFrom<BTreeMap<String, bool>> for InvisibleVisibility {
    type Error = String;

    fn try_from(values: BTreeMap<String, bool>) -> Result<Self, Self::Error> {
        let mut overrides = BTreeMap::new();
        for (key, show) in values {
            let ending = LineEnding::ALL
                .into_iter()
                .find(|ending| ending.label() == key);
            let character = key
                .strip_prefix("U+")
                .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                .and_then(char::from_u32)
                .filter(|&ch| whitespace_kind(ch).is_some() || control_name(ch).is_some());
            let item = ending
                .map(Invisible::Ending)
                .or_else(|| character.map(Invisible::Character));
            let Some(item) = item.filter(|item| item.key() == key) else {
                return Err(format!("unknown invisible character {key:?}"));
            };
            overrides.insert(item, show);
        }
        Ok(Self(Arc::new(overrides)))
    }
}

impl From<InvisibleVisibility> for BTreeMap<String, bool> {
    fn from(visibility: InvisibleVisibility) -> Self {
        visibility
            .0
            .iter()
            .map(|(item, &show)| (item.key(), show))
            .collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WhitespaceKind {
    Space,
    Tab,
    Unicode,
}

pub(crate) fn whitespace_kind(ch: char) -> Option<WhitespaceKind> {
    match ch {
        ' ' => Some(WhitespaceKind::Space),
        '\t' => Some(WhitespaceKind::Tab),
        '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}' => {
            Some(WhitespaceKind::Unicode)
        }
        _ => None,
    }
}

pub(crate) fn control_name(ch: char) -> Option<&'static str> {
    // Joiners, variation selectors and combining marks keep their shaping.
    Some(match ch {
        '\0' => "NUL",
        '\u{1}' => "SOH",
        '\u{2}' => "STX",
        '\u{3}' => "ETX",
        '\u{4}' => "EOT",
        '\u{5}' => "ENQ",
        '\u{6}' => "ACK",
        '\u{7}' => "BEL",
        '\u{8}' => "BS",
        '\u{b}' => "VT",
        '\u{c}' => "FF",
        '\u{e}' => "SO",
        '\u{f}' => "SI",
        '\u{10}' => "DLE",
        '\u{11}' => "DC1",
        '\u{12}' => "DC2",
        '\u{13}' => "DC3",
        '\u{14}' => "DC4",
        '\u{15}' => "NAK",
        '\u{16}' => "SYN",
        '\u{17}' => "ETB",
        '\u{18}' => "CAN",
        '\u{19}' => "EM",
        '\u{1a}' => "SUB",
        '\u{1b}' => "ESC",
        '\u{1c}' => "FS",
        '\u{1d}' => "GS",
        '\u{1e}' => "RS",
        '\u{1f}' => "US",
        '\u{7f}' => "DEL",
        '\u{85}' => "NEL",
        '\u{ad}' => "SHY",
        '\u{61c}' => "ALM",
        '\u{200b}' => "ZWSP",
        '\u{200e}' => "LRM",
        '\u{200f}' => "RLM",
        '\u{2028}' => "LS",
        '\u{2029}' => "PS",
        '\u{202a}' => "LRE",
        '\u{202b}' => "RLE",
        '\u{202c}' => "PDF",
        '\u{202d}' => "LRO",
        '\u{202e}' => "RLO",
        '\u{2060}' => "WJ",
        '\u{2066}' => "LRI",
        '\u{2067}' => "RLI",
        '\u{2068}' => "FSI",
        '\u{2069}' => "PDI",
        '\u{feff}' => "BOM",
        '\u{80}'..='\u{9f}' => "",
        _ => return None,
    })
}

pub(crate) fn is_bidi_control(ch: char) -> bool {
    matches!(
        ch,
        '\u{061c}'
            | '\u{200e}'
            | '\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2066}'..='\u{2069}'
    )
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
        assert!(validate_user_preferences(
            r#"{"invisible_character_visibility":{"U+0020":true,"CRLF":true,"U+FEFF":false}}"#
        )
        .is_ok());
        assert!(
            validate_user_preferences(r#"{"invisible_character_visibility":{"U+200D":true}}"#)
                .is_err()
        );
    }
}
