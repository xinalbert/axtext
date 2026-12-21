//! Rules for the settings form and lossless edits of its shared JSONC draft.

use crate::buffer::{Buffer, Pt};
use crate::file_io::Encoding;
use crate::i18n::Language;
use jsonc_parser::cst::{CstInputValue, CstLeafNode, CstNode, CstRootNode};
use serde::Deserialize;
use serde_json::Value;
use std::io;
use std::sync::LazyLock;

#[derive(Deserialize)]
pub(crate) struct Group {
    pub(crate) title: String,
    pub(crate) settings: Vec<Rule>,
}

#[derive(Deserialize)]
pub(crate) struct Rule {
    pub(crate) key: String,
    pub(crate) title: String,
    pub(crate) description: Option<String>,
    #[serde(default, rename = "enum")]
    pub(crate) choices: Vec<Choice>,
}

#[derive(Deserialize)]
pub(crate) struct Choice {
    pub(crate) value: Value,
    pub(crate) label: Option<String>,
}

pub(crate) static GROUPS: LazyLock<Vec<Group>> = LazyLock::new(|| {
    let mut groups: Vec<Group> =
        serde_json::from_str(include_str!("../../data/Preferences.ui.json"))
            .expect("read bundled settings UI rules");
    for rule in groups.iter_mut().flat_map(|group| &mut group.settings) {
        match rule.key.as_str() {
            "interface_language" => {
                rule.choices = Language::CHOICES
                    .iter()
                    .map(|language| Choice {
                        value: Value::from(language.tag()),
                        label: Some(language.label().to_owned()),
                    })
                    .collect();
            }
            "fallback_encoding" => {
                rule.choices = Encoding::ALL
                    .into_iter()
                    .map(|encoding| Choice {
                        value: Value::from(encoding.label()),
                        label: None,
                    })
                    .collect();
            }
            _ => {}
        }
    }
    groups
});

pub(crate) enum Edit {
    Set(Value),
    Reset,
    SetItem(usize, Value),
    RemoveItem(usize),
    Append(Value),
    Shortcut {
        remove: Option<String>,
        bind: Option<(String, String)>,
    },
}

pub(crate) fn source(buffer: &Buffer) -> String {
    buffer
        .lines()
        .iter()
        .map(AsRef::as_ref)
        .collect::<Vec<_>>()
        .join("\n")
}

fn cst_value(value: Value) -> CstInputValue {
    match value {
        Value::Null => CstInputValue::Null,
        Value::Bool(value) => value.into(),
        Value::Number(value) => CstInputValue::Number(value.to_string()),
        Value::String(value) => value.into(),
        Value::Array(items) => CstInputValue::Array(items.into_iter().map(cst_value).collect()),
        Value::Object(properties) => CstInputValue::Object(
            properties
                .into_iter()
                .map(|(key, value)| (key, cst_value(value)))
                .collect(),
        ),
    }
}

pub(crate) fn update(
    buffer: &mut Buffer,
    key: &str,
    edit: Edit,
    inherited: &Value,
    time: f64,
) -> io::Result<()> {
    let before = source(buffer);
    let after = update_source(&before, key, edit, inherited)?;
    super::validate_user_preferences(&after)?;
    if after == before {
        return Ok(());
    }

    // Keep the change inside the existing editor buffer and its undo history.
    // A local replacement also keeps mixed line endings outside the edited span.
    let prefix: usize = before
        .chars()
        .zip(after.chars())
        .take_while(|(a, b)| a == b)
        .map(|(ch, _)| ch.len_utf8())
        .sum();
    let suffix: usize = before[prefix..]
        .chars()
        .rev()
        .zip(after[prefix..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(ch, _)| ch.len_utf8())
        .sum();
    let point = |byte| {
        let text: &str = &before[..byte];
        let (line, tail) = text.as_bytes().iter().fold((0, 0), |(line, tail), byte| {
            if *byte == b'\n' {
                (line + 1, 0)
            } else {
                (line, tail + 1)
            }
        });
        Pt::new(line, text[text.len() - tail..].chars().count())
    };
    let range = point(prefix)..point(before.len() - suffix);
    buffer.replace_ranges([(range, &after[prefix..after.len() - suffix])], time);
    Ok(())
}

pub(super) fn update_source(
    before: &str,
    key: &str,
    edit: Edit,
    inherited: &Value,
) -> io::Result<String> {
    let (bom, before) = before
        .strip_prefix('\u{feff}')
        .map_or(("", before), |text| ("\u{feff}", text));
    let root = CstRootNode::parse(before, &Default::default()).map_err(io::Error::other)?;
    let object = root
        .object_value()
        .ok_or_else(|| io::Error::other("expected an object"))?;
    let matching: Vec<_> = object
        .properties()
        .into_iter()
        .filter(|property| property.decoded_name().as_deref() == Some(key))
        .collect();
    let property = matching.last();
    match edit {
        Edit::Reset => matching
            .into_iter()
            .rev()
            .for_each(|property| property.remove()),
        Edit::Set(value) => {
            if let Some(property) = property {
                property.set_value(cst_value(value));
            } else {
                object.append(key, cst_value(value));
            }
        }
        Edit::Shortcut { remove, bind } => {
            let shortcuts = match property {
                Some(property) => property.object_value(),
                None => object.append(key, cst_value(inherited.clone())).object_value(),
            }
            .ok_or_else(|| io::Error::other("expected a shortcut object"))?;
            if let Some(remove) = remove {
                for property in shortcuts.properties().into_iter().rev() {
                    if property.decoded_name().as_deref() == Some(&remove) {
                        property.remove();
                    }
                }
            }
            if let Some((key, command)) = bind {
                shortcuts.append(&key, command.into());
            }
        }
        edit => {
            let array = match property {
                Some(property) => property.array_value(),
                None => object
                    .append(key, cst_value(inherited.clone()))
                    .array_value(),
            }
            .ok_or_else(|| io::Error::other("expected an array"))?;
            match edit {
                Edit::Append(value) => {
                    array.append(cst_value(value));
                }
                Edit::SetItem(index, value) => {
                    let item = array
                        .elements()
                        .into_iter()
                        .nth(index)
                        .ok_or_else(|| io::Error::other("missing array item"))?;
                    match item {
                        CstNode::Leaf(CstLeafNode::NumberLit(node)) => {
                            node.replace_with(cst_value(value));
                        }
                        CstNode::Leaf(CstLeafNode::StringLit(node)) => {
                            node.replace_with(cst_value(value));
                        }
                        _ => return Err(io::Error::other("edit this array item in JSON")),
                    }
                }
                Edit::RemoveItem(index) => {
                    array
                        .elements()
                        .into_iter()
                        .nth(index)
                        .ok_or_else(|| io::Error::other("missing array item"))?
                        .remove();
                }
                _ => unreachable!("array edit"),
            }
        }
    }
    Ok(format!("{bom}{root}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs::{parse_overrides, Settings};
    use serde_json::json;

    #[test]
    fn rules_use_unique_known_keys_and_valid_choices() {
        let mut keys = std::collections::HashSet::new();
        let defaults = super::super::setting_values(&Settings::default());
        for rule in GROUPS.iter().flat_map(|group| &group.settings) {
            assert!(keys.insert(&rule.key), "duplicate setting {}", rule.key);
            let default = defaults
                .get(&rule.key)
                .unwrap_or_else(|| panic!("unknown setting {}", rule.key));
            if !rule.choices.is_empty() {
                assert!(
                    rule.choices.iter().any(|choice| &choice.value == default),
                    "missing default for {}",
                    rule.key
                );
            }
            if rule.key == "fallback_encoding" {
                let choices = Encoding::ALL.map(|encoding| json!(encoding.label()));
                assert!(rule.choices.iter().map(|choice| &choice.value).eq(&choices));
            }
            if rule.key == "interface_language" {
                assert_eq!(rule.choices.len(), Language::CHOICES.len());
                for (choice, language) in rule.choices.iter().zip(Language::CHOICES) {
                    assert_eq!(choice.value, json!(language));
                    assert_eq!(choice.label.as_deref(), Some(language.label()));
                }
            }
            for choice in &rule.choices {
                let user = json!({ &rule.key: choice.value });
                super::super::validate_user_preferences(&user.to_string()).unwrap();
            }
        }
    }

    #[test]
    fn form_edits_preserve_jsonc_and_can_be_undone() {
        let original = r##"{
  // 中文：行号
  "show_line_numbers": true, // keep this comment
  "rulers": [80, /* column note */ 100,],
  "future_key": {"text": "https://example.test"}, // keep the unknown key
}"##;
        let mut buffer = Buffer::from_text(original, &Settings::default());
        update(
            &mut buffer,
            "show_line_numbers",
            Edit::Set(json!(false)),
            &json!(true),
            0.0,
        )
        .unwrap();
        assert_eq!(source(&buffer), original.replace(": true", ": false"));
        update(
            &mut buffer,
            "rulers",
            Edit::SetItem(1, json!(120)),
            &json!([80]),
            1.0,
        )
        .unwrap();
        assert!(source(&buffer).contains("[80, /* column note */ 120,]"));
        buffer.undo(2.0);
        assert!(source(&buffer).contains("[80, /* column note */ 100,]"));
        update(
            &mut buffer,
            "show_line_numbers",
            Edit::Reset,
            &json!(true),
            3.0,
        )
        .unwrap();
        let values = parse_overrides(&source(&buffer)).unwrap();
        assert!(!values.contains_key("show_line_numbers"));
        assert_eq!(values["future_key"]["text"], json!("https://example.test"));
        update(&mut buffer, "tab_size", Edit::Set(json!(8)), &json!(4), 4.0).unwrap();
        assert_eq!(
            parse_overrides(&source(&buffer)).unwrap()["tab_size"],
            json!(8)
        );
    }

    #[test]
    fn invalid_update_leaves_the_draft_unchanged() {
        let original = r#"{"ruler_width": 2}"#;
        let mut buffer = Buffer::from_text(original, &Settings::default());
        assert!(update(
            &mut buffer,
            "ruler_width",
            Edit::Set(json!(0)),
            &json!(1),
            0.0
        )
        .is_err());
        assert_eq!(source(&buffer), original);
        assert!(!buffer.dirty);
    }
}
