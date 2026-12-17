//! Parses the language-specific snippet templates when settings are loaded.

use crate::{buffer::normalize_newlines, syntax::Lang};
use serde::{de::Error, Deserialize, Deserializer, Serialize, Serializer};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const MAX_PREFIX_CHARS: usize = 64;

pub(crate) fn is_prefix_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

type Languages = BTreeMap<Lang, BTreeMap<String, Template>>;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct Snippets(#[serde(deserialize_with = "read_languages")] Languages);

impl Snippets {
    pub(crate) fn has_language(&self, lang: Lang) -> bool {
        self.0
            .get(&lang)
            .is_some_and(|templates| !templates.is_empty())
    }

    pub(crate) fn get(&self, lang: Lang, prefix: &str) -> Option<&Template> {
        self.0.get(&lang)?.get(prefix)
    }
}

fn read_languages<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Languages, D::Error> {
    let languages = Languages::deserialize(deserializer)?;
    for templates in languages.values() {
        for prefix in templates.keys() {
            if prefix.is_empty()
                || prefix.chars().count() > MAX_PREFIX_CHARS
                || !prefix.chars().all(is_prefix_char)
            {
                return Err(D::Error::custom(format!(
                    "invalid snippet prefix {prefix:?}"
                )));
            }
        }
    }
    Ok(languages)
}

#[derive(Clone, Debug)]
pub(crate) enum Part {
    Text(String),
    Stop { number: u32, text: String },
}

#[derive(Clone, Debug)]
pub(crate) struct Template {
    source: String,
    pub(crate) parts: Vec<Part>,
}

impl Template {
    fn parse(source: String) -> Result<Self, &'static str> {
        let normalized = normalize_newlines(&source);
        let mut chars = normalized.char_indices().peekable();
        let mut parts = Vec::new();
        let mut seen = BTreeSet::new();
        let mut literal = String::new();
        while let Some((_, ch)) = chars.next() {
            if ch == '\\' {
                if let Some((_, escaped)) = chars.next_if(|&(_, ch)| matches!(ch, '$' | '\\')) {
                    literal.push(escaped);
                    continue;
                }
            }
            if ch != '$' {
                literal.push(ch);
                continue;
            }
            let (number, text) = match chars.peek().copied() {
                Some((brace, '{')) => {
                    chars.next();
                    let (end, _) = chars
                        .find(|&(_, ch)| ch == '}')
                        .ok_or("unclosed snippet placeholder")?;
                    let body = &normalized[brace + 1..end];
                    let (number, text) = body.split_once(':').unwrap_or((body, ""));
                    if text.contains("${") {
                        return Err("nested snippet placeholders are unsupported");
                    }
                    (number, text)
                }
                Some((start, ch)) if ch.is_ascii_digit() => {
                    let mut end = start;
                    while let Some((index, _)) = chars.next_if(|&(_, ch)| ch.is_ascii_digit()) {
                        end = index + 1;
                    }
                    (&normalized[start..end], "")
                }
                _ => {
                    literal.push('$');
                    continue;
                }
            };
            if number.is_empty() || !number.bytes().all(|digit| digit.is_ascii_digit()) {
                return Err("expected a numeric snippet placeholder");
            }
            let number = number
                .parse()
                .map_err(|_| "snippet placeholder number is too large")?;
            if !seen.insert(number) {
                return Err("snippet placeholder numbers must be unique");
            }
            if number == 0 && !text.is_empty() {
                return Err("the final snippet placeholder cannot contain text");
            }
            if !literal.is_empty() {
                parts.push(Part::Text(std::mem::take(&mut literal)));
            }
            parts.push(Part::Stop {
                number,
                text: text.into(),
            });
        }
        if !literal.is_empty() {
            parts.push(Part::Text(literal));
        }
        if !seen.contains(&0) {
            parts.push(Part::Stop {
                number: 0,
                text: String::new(),
            });
        }
        Ok(Self { source, parts })
    }
}

impl Serialize for Template {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.source)
    }
}

impl<'de> Deserialize<'de> for Template {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::parse(String::deserialize(deserializer)?).map_err(D::Error::custom)
    }
}
