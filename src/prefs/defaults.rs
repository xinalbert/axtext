//! Localizes comments in the bundled defaults without changing their JSON values.

use crate::i18n::Locale;
use jsonc_parser::{tokens::Token, Scanner, ScannerOptions};

pub(super) const SOURCE: &str = include_str!("../../data/Preferences.default.jsonc");
const COMMENT_ID_PREFIX: &str = " @fluent ";

pub(crate) fn localized(locale: Locale) -> String {
    let mut text = String::with_capacity(SOURCE.len());
    let mut scanner = Scanner::new(SOURCE, &ScannerOptions::default());
    let mut copied = 0;
    while let Some(token) = scanner.scan().expect("scan bundled preferences") {
        let Token::CommentLine(comment) = token else {
            continue;
        };
        let Some(message_id) = comment.strip_prefix(COMMENT_ID_PREFIX) else {
            continue;
        };
        text.push_str(&SOURCE[copied..scanner.token_start()]);
        text.push_str("// ");
        let message = locale.text(message_id.trim_end());
        for (index, line) in message.lines().enumerate() {
            if index > 0 {
                text.push(' ');
            }
            text.push_str(line);
        }
        copied = scanner.token_end();
    }
    text.push_str(&SOURCE[copied..]);
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs::parse_overrides;

    #[test]
    fn localized_comments_preserve_all_default_values_and_lines() {
        let values = parse_overrides(SOURCE).unwrap();
        for locale in [Locale::English, Locale::SimplifiedChinese] {
            let rendered = localized(locale);
            assert_eq!(parse_overrides(&rendered).unwrap(), values);
            assert_eq!(SOURCE.lines().count(), rendered.lines().count());
            assert!(!rendered.contains("// @fluent "));
            assert!(!rendered.contains("// settings-defaults-"));
            assert!(rendered.contains(r#"{"F8":"cmd-sort-lines"}"#));
        }
        assert!(localized(Locale::English)
            .lines()
            .any(|line| line.trim_start() == "// Column rulers"));
        assert!(localized(Locale::SimplifiedChinese).contains("仅将要修改的键加入"));
    }
}
