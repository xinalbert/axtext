use crate::buffer::LineTool;
use crate::cmd::Cmd;
use egui::{os::OperatingSystem, Key, Modifiers};
use serde::{ser::SerializeMap, Deserialize, Deserializer, Serialize, Serializer};
use std::collections::{BTreeMap, HashSet};
use std::sync::LazyLock;

pub(crate) static COMMANDS: LazyLock<Vec<Cmd>> =
    LazyLock::new(crate::commands::prompts::command_list);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Shortcut {
    key: Key,
    primary: bool,
    shift: bool,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum CaptureError {
    Unsupported,
    Reserved,
}

impl Shortcut {
    const fn new(key: Key, primary: bool, shift: bool) -> Self {
        Self {
            key,
            primary,
            shift,
        }
    }

    fn from_event(key: Key, modifiers: Modifiers, mac: bool) -> Option<Self> {
        if modifiers.alt || (mac && modifiers.ctrl) {
            return None;
        }
        let primary = if mac {
            modifiers.mac_cmd
        } else {
            modifiers.ctrl
        };
        Some(Self::new(key, primary, modifiers.shift))
    }

    pub(crate) fn capture(
        key: Key,
        modifiers: Modifiers,
        os: OperatingSystem,
    ) -> Result<Self, CaptureError> {
        let shortcut = Self::from_event(key, modifiers, os == OperatingSystem::Mac)
            .ok_or(CaptureError::Unsupported)?;
        shortcut.validate()?;
        Ok(shortcut)
    }

    fn validate(self) -> Result<(), CaptureError> {
        let key = self.key;
        let letter_or_digit =
            (Key::A..=Key::Z).contains(&key) || (Key::Num0..=Key::Num9).contains(&key);
        if !((Key::F1..=Key::F12).contains(&key) || self.primary && letter_or_digit) {
            return Err(CaptureError::Unsupported);
        }
        if (self.primary && reserved_primary(key, self.shift))
            || (!self.primary
                && ((!self.shift && matches!(key, Key::F4 | Key::F5)) || matches!(key, Key::F3)))
        {
            return Err(CaptureError::Reserved);
        }
        Ok(())
    }

    pub(super) fn parse(text: &str) -> Result<Self, CaptureError> {
        let mut parts = text.split('+').peekable();
        let primary = parts.next_if_eq(&"Primary").is_some();
        let shift = parts.next_if_eq(&"Shift").is_some();
        let key = parts
            .next()
            .and_then(Key::from_name)
            .ok_or(CaptureError::Unsupported)?;
        if parts.next().is_some() {
            return Err(CaptureError::Unsupported);
        }
        let shortcut = Self::new(key, primary, shift);
        shortcut.validate()?;
        Ok(shortcut)
    }

    fn label(self, primary: &str) -> String {
        format!(
            "{}{}{}",
            if self.primary { primary } else { "" },
            if self.shift { "Shift+" } else { "" },
            self.key.name(),
        )
    }

    pub(crate) fn config_key(self) -> String {
        self.label("Primary+")
    }

    pub(crate) fn display(self, os: OperatingSystem) -> String {
        self.label(if os == OperatingSystem::Mac {
            "Cmd+"
        } else {
            "Ctrl+"
        })
    }
}

// These shortcuts belong to the document keymap and can be reassigned in Settings.
const DEFAULTS: &[(Shortcut, Cmd)] = &[
    (Shortcut::new(Key::L, true, false), Cmd::SelectLine),
    (
        Shortcut::new(Key::L, true, true),
        Cmd::SplitSelectionIntoLines,
    ),
    (Shortcut::new(Key::D, true, false), Cmd::AddNextOccurrence),
    (Shortcut::new(Key::D, true, true), Cmd::DuplicateLine),
    (Shortcut::new(Key::K, true, true), Cmd::DeleteLine),
    (Shortcut::new(Key::J, true, true), Cmd::JoinLines),
    (Shortcut::new(Key::U, true, true), Cmd::Uppercase),
    (
        Shortcut::new(Key::B, true, true),
        Cmd::LineTool(LineTool::Sort),
    ),
    (
        Shortcut::new(Key::F7, false, false),
        Cmd::LineTool(LineTool::Trim),
    ),
];

#[derive(Clone, Debug, Default)]
pub(crate) struct Bindings {
    overrides: BTreeMap<String, (Shortcut, Cmd)>,
}

impl Bindings {
    pub(crate) fn entries(&self) -> impl Iterator<Item = (Shortcut, &Cmd, Option<&str>)> {
        self.overrides
            .iter()
            .map(|(key, (shortcut, cmd))| (*shortcut, cmd, Some(key.as_str())))
            .chain(DEFAULTS.iter().filter_map(|(shortcut, cmd)| {
                self.overrides
                    .values()
                    .all(|(key, action)| key != shortcut && action != cmd)
                    .then_some((*shortcut, cmd, None))
            }))
    }

    pub(crate) fn command_at(&self, shortcut: Shortcut) -> Option<&Cmd> {
        self.entries()
            .find_map(|(key, cmd, _)| (key == shortcut).then_some(cmd))
    }

    pub(crate) fn command(&self, key: Key, modifiers: Modifiers, mac: bool) -> Option<&Cmd> {
        self.command_at(Shortcut::from_event(key, modifiers, mac)?)
    }

    pub(crate) fn hint(&self, cmd: &Cmd, os: OperatingSystem) -> Option<String> {
        let (shortcut, _, _) = self.entries().find(|(_, action, _)| *action == cmd)?;
        Some(shortcut.display(os))
    }

    pub(crate) fn has_default(cmd: &Cmd) -> bool {
        DEFAULTS.iter().any(|(_, action)| action == cmd)
    }
}

impl Serialize for Bindings {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut config = serializer.serialize_map(Some(self.overrides.len()))?;
        for (key, (_, cmd)) in &self.overrides {
            config.serialize_entry(key, cmd.describe().0)?;
        }
        config.end()
    }
}

impl<'de> Deserialize<'de> for Bindings {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error as _;
        let config = BTreeMap::<String, String>::deserialize(deserializer)?;
        if config.is_empty() {
            return Ok(Self::default());
        }
        let mut overrides = BTreeMap::new();
        let mut seen = HashSet::new();
        for (text, id) in config {
            let shortcut = Shortcut::parse(&text).map_err(|error| match error {
                CaptureError::Unsupported => {
                    D::Error::custom(format!("invalid editor shortcut {text}"))
                }
                CaptureError::Reserved => D::Error::custom(format!("reserved shortcut {text}")),
            })?;
            if !seen.insert(shortcut) {
                return Err(D::Error::custom(format!(
                    "duplicate editor shortcut {text}"
                )));
            }
            let cmd = COMMANDS
                .iter()
                .find(|cmd| cmd.describe().0 == id)
                .cloned()
                .ok_or_else(|| D::Error::custom(format!("unknown command {id}")))?;
            overrides.insert(text, (shortcut, cmd));
        }
        Ok(Self { overrides })
    }
}

fn reserved_primary(key: Key, shift: bool) -> bool {
    match key {
        Key::A
        | Key::C
        | Key::F
        | Key::G
        | Key::N
        | Key::O
        | Key::P
        | Key::Q
        | Key::S
        | Key::V
        | Key::W
        | Key::X
        | Key::Z
        | Key::Num0 => true,
        Key::H | Key::I | Key::K | Key::M | Key::T | Key::Y => !shift,
        Key::Num1
        | Key::Num2
        | Key::Num3
        | Key::Num4
        | Key::Num5
        | Key::Num6
        | Key::Num7
        | Key::Num8
        | Key::Num9 => !shift,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preference_bindings_match_each_platform_and_reject_reserved_keys() {
        let bindings: Bindings =
            serde_json::from_str(r#"{"Primary+Shift+B":"cmd-sort-lines","F7":"cmd-trim-lines"}"#)
                .unwrap();
        let mac = Modifiers::MAC_CMD | Modifiers::COMMAND | Modifiers::SHIFT;
        let other = Modifiers::CTRL | Modifiers::COMMAND | Modifiers::SHIFT;
        let sort = Cmd::LineTool(LineTool::Sort);
        assert_eq!(bindings.command(Key::B, mac, true), Some(&sort));
        assert_eq!(bindings.command(Key::B, other, false), Some(&sort));
        assert_eq!(bindings.command(Key::B, other, true), None);
        assert_eq!(
            bindings.hint(&sort, OperatingSystem::Mac).as_deref(),
            Some("Cmd+Shift+B")
        );
        assert!(crate::prefs::validate_user_preferences(
            r#"{"key_bindings":{"Primary+S":"cmd-sort-lines"}}"#
        )
        .is_err());
        assert!(crate::prefs::validate_user_preferences(
            r#"{"key_bindings":{"Primary+B":"missing-command"}}"#
        )
        .is_err());
        assert!(crate::prefs::validate_user_preferences(
            r#"{"key_bindings":{"B":"cmd-sort-lines"}}"#
        )
        .is_err());
    }

    #[test]
    fn editor_shortcuts_preserve_existing_axtext_commands() {
        for shortcut in [
            Shortcut::new(Key::P, true, false),
            Shortcut::new(Key::P, true, true),
            Shortcut::new(Key::G, true, true),
            Shortcut::new(Key::Y, true, false),
            Shortcut::new(Key::Num0, true, true),
            Shortcut::new(Key::Num3, true, false),
            Shortcut::new(Key::H, true, false),
            Shortcut::new(Key::K, true, false),
            Shortcut::new(Key::T, true, false),
            Shortcut::new(Key::F4, false, false),
            Shortcut::new(Key::F5, false, false),
            Shortcut::new(Key::F3, false, false),
            Shortcut::new(Key::F3, false, true),
        ] {
            assert!(matches!(shortcut.validate(), Err(CaptureError::Reserved)));
        }

        for shortcut in [
            Shortcut::new(Key::B, true, true),
            Shortcut::new(Key::K, true, true),
            Shortcut::new(Key::H, true, true),
            Shortcut::new(Key::I, true, true),
            Shortcut::new(Key::Num3, true, true),
            Shortcut::new(Key::F4, false, true),
            Shortcut::new(Key::T, true, true),
            Shortcut::new(Key::F7, false, false),
        ] {
            assert!(shortcut.validate().is_ok());
        }
    }

    #[test]
    fn overrides_replace_defaults_by_key_and_command() {
        let bindings: Bindings =
            serde_json::from_str(r#"{"F8":"cmd-sort-lines","F7":"cmd-unique-lines"}"#).unwrap();
        let mac = OperatingSystem::Mac;
        assert_eq!(
            bindings
                .hint(&Cmd::LineTool(LineTool::Sort), mac)
                .as_deref(),
            Some("F8")
        );
        assert_eq!(bindings.hint(&Cmd::LineTool(LineTool::Trim), mac), None);
        assert_eq!(
            bindings.hint(&Cmd::DuplicateLine, mac).as_deref(),
            Some("Cmd+Shift+D")
        );
    }
}
