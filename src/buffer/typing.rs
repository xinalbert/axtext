//! Language-aware typing helpers built on Buffer edit transactions.

use super::*;
use crate::code::{self, CursorContext};

#[derive(Clone, Debug)]
pub(super) struct Options {
    brackets: bool,
    quotes: bool,
    surround: bool,
    delete_pairs: bool,
    indent: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self::from(&Settings::default())
    }
}

impl From<&Settings> for Options {
    fn from(settings: &Settings) -> Self {
        Self {
            brackets: settings.auto_close_brackets,
            quotes: settings.auto_close_quotes,
            surround: settings.auto_surround,
            delete_pairs: settings.auto_delete_pairs,
            indent: settings.auto_indent,
        }
    }
}

enum Landing {
    End,
    Inside,
    Surround(bool),
    Skip,
}
struct Edit {
    range: Range<Pt>,
    value: Option<String>,
    landing: Landing,
}

impl Buffer {
    pub fn type_text(&mut self, text: &str, now_ms: f64) {
        let mut chars = text.chars();
        let Some(ch) = chars.next() else { return };
        if chars.next().is_some() || self.lang == Lang::Plain || self.fast_layout {
            self.insert(text, now_ms);
            return;
        }
        let close = code::closing(ch).or_else(|| self.quote(ch).then_some(ch));
        if close.is_none() && !matches!(ch, ')' | ']' | '}' | '\'' | '"' | '`') {
            self.insert(text, now_ms);
            return;
        }
        let mut edits = Vec::with_capacity(self.regions.len());
        let shared_lines: std::collections::BTreeSet<_> = self
            .regions
            .windows(2)
            .filter(|pair| pair[0].range().end.line == pair[1].range().start.line)
            .map(|pair| pair[1].range().start.line)
            .collect();
        for region in &self.regions {
            let range = region.range();
            let point = range.start;
            let next = self.char_at(point);
            let quote = matches!(ch, '\'' | '"' | '`');
            let context = code::cursor_context(self, point);
            let escaped = self.escaped(point);
            let enabled = if quote {
                self.typing.quotes && self.quote(ch)
            } else {
                self.typing.brackets
            };
            let surrounding = !range.is_empty()
                && self.typing.surround
                && close.is_some()
                && context == CursorContext::Code
                && !escaped;
            let skip = range.is_empty()
                && next == Some(ch)
                && enabled
                && !escaped
                && if quote {
                    code::closing_quote(self, point, ch)
                } else {
                    matches!(ch, ')' | ']' | '}')
                        && context == CursorContext::Code
                        && code::bracket_pair(self, point).is_some()
                };
            if skip {
                edits.push(Edit {
                    range,
                    value: None,
                    landing: Landing::Skip,
                });
            } else if surrounding {
                edits.push(Edit {
                    value: Some(format!(
                        "{ch}{}{close}",
                        self.text_in(range.clone()),
                        close = close.unwrap()
                    )),
                    range,
                    landing: Landing::Surround(region.anchor > region.head),
                });
            } else if range.is_empty()
                && self.typing.quotes
                && self.lang == Lang::Python
                && matches!(ch, '\'' | '"')
                && self.python_triple(point, ch)
            {
                edits.push(Edit {
                    range,
                    value: Some(std::iter::repeat_n(ch, 4).collect()),
                    landing: Landing::Inside,
                });
            } else if let Some(close) = close.filter(|_| {
                enabled
                    && range.is_empty()
                    && context == CursorContext::Code
                    && !escaped
                    && next.is_none_or(|next| next.is_whitespace() || ")]},:;".contains(next))
                    && (!quote || self.quote_boundary(point, ch))
            }) {
                edits.push(Edit {
                    range,
                    value: Some(format!(
                        "{ch}{close}{}",
                        self.raw_string_suffix(point, ch).unwrap_or_default()
                    )),
                    landing: Landing::Inside,
                });
            } else {
                let indent = (self.typing.indent
                    && !quote
                    && range.is_empty()
                    && !shared_lines.contains(&point.line))
                .then(|| self.closing_indent(point, ch))
                .flatten();
                if let Some(indent) = indent {
                    edits.push(Edit {
                        range: Pt::new(point.line, 0)..point,
                        value: Some(format!("{indent}{ch}")),
                        landing: Landing::End,
                    });
                } else {
                    edits.push(Edit {
                        range,
                        value: Some(text.to_owned()),
                        landing: Landing::End,
                    });
                }
            }
        }
        let structural = edits.iter().any(|edit| {
            !matches!(edit.landing, Landing::End)
                || edit
                    .value
                    .as_ref()
                    .is_some_and(|value| value.chars().count() != 1)
        });
        let changes = edits.iter().any(|edit| edit.value.is_some());
        if changes {
            self.begin_edit(now_ms, structural);
        }
        let mut shift = EditOffset::default();
        self.regions.clear();
        for edit in edits {
            let start = shift.map(edit.range.start);
            let mut end = Pt::new(start.line, start.col + 1);
            if let Some(value) = edit.value {
                end = self.replace(start..shift.map(edit.range.end), &value);
                shift = EditOffset {
                    before: edit.range.end,
                    after: end,
                };
            }
            let inner_start = Pt::new(start.line, start.col + 1);
            let region = match edit.landing {
                Landing::Inside | Landing::Skip => Region::caret(inner_start),
                Landing::Surround(reverse) => {
                    let inner_end = Pt::new(end.line, end.col - 1);
                    if reverse {
                        Region::sel(inner_end, inner_start)
                    } else {
                        Region::sel(inner_start, inner_end)
                    }
                }
                Landing::End => Region::caret(end),
            };
            self.regions.push(region);
        }
        self.normalize();
        if changes && structural {
            self.last_edit_ms = f64::NEG_INFINITY;
        }
    }

    fn quote(&self, ch: char) -> bool {
        if self.lang == Lang::Markdown {
            return ch == '`';
        }
        match ch {
            '"' => true,
            '\'' => self.lang != Lang::Json,
            '`' => matches!(
                self.lang,
                Lang::JavaScript | Lang::Markdown | Lang::Shell | Lang::R
            ),
            _ => false,
        }
    }

    fn escaped(&self, point: Pt) -> bool {
        self.line_text(point.line)
            .chars()
            .take(point.col)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .take_while(|ch| *ch == '\\')
            .count()
            % 2
            == 1
    }

    fn quote_boundary(&self, point: Pt, quote: char) -> bool {
        let prefix: String = self.line_text(point.line).chars().take(point.col).collect();
        if self.raw_string_suffix(point, quote).is_some() {
            return true;
        }
        if self.lang == Lang::Rust && quote == '\'' {
            let prefix = prefix.trim_end().trim_end_matches('b').trim_end();
            let last = prefix.chars().last();
            let generic = prefix
                .rfind('<')
                .is_some_and(|open| prefix.rfind('>').is_none_or(|close| open > close));
            return !generic && matches!(last, Some('=' | '(' | '[' | ',' | '>'));
        }
        if self.lang == Lang::Rust && quote == '"' && prefix.ends_with('b') {
            return prefix[..prefix.len() - 1]
                .chars()
                .last()
                .is_none_or(|ch| !ch.is_alphanumeric() && ch != '_');
        }
        if prefix
            .chars()
            .last()
            .is_none_or(|ch| !ch.is_alphanumeric() && ch != '_')
        {
            return true;
        }
        self.lang == Lang::Python
            && prefix
                .rsplit(|ch: char| !ch.is_alphanumeric() && ch != '_')
                .next()
                .is_some_and(|word| {
                    matches!(
                        word.to_ascii_lowercase().as_str(),
                        "r" | "u" | "b" | "f" | "fr" | "rf" | "br" | "rb"
                    )
                })
    }

    fn raw_string_suffix(&self, point: Pt, quote: char) -> Option<String> {
        if self.lang != Lang::Rust || quote != '"' {
            return None;
        }
        let prefix: String = self.line_text(point.line).chars().take(point.col).collect();
        let start = prefix
            .rfind(|ch: char| !ch.is_alphanumeric() && ch != '_' && ch != '#')
            .map_or(0, |offset| offset + 1);
        let word = &prefix[start..];
        let hashes = word.strip_prefix("br").or_else(|| word.strip_prefix('r'))?;
        hashes
            .chars()
            .all(|ch| ch == '#')
            .then(|| hashes.to_owned())
    }

    fn python_triple(&self, point: Pt, ch: char) -> bool {
        let prefix: Vec<_> = self.line_text(point.line).chars().take(point.col).collect();
        prefix.len() >= 2
            && prefix[prefix.len() - 2..] == [ch, ch]
            && prefix.get(prefix.len().wrapping_sub(3)) != Some(&ch)
            && code::cursor_context(self, point) == CursorContext::Code
            && self
                .char_at(point)
                .is_none_or(|next| next.is_whitespace() || ")]},:;".contains(next))
    }

    pub(super) fn empty_pair(&self, point: Pt) -> Option<Range<Pt>> {
        if !self.typing.delete_pairs
            || self.fast_layout
            || self.lang == Lang::Plain
            || point.col == 0
        {
            return None;
        }
        if self.lang == Lang::Python && point.col >= 3 {
            let start = Pt::new(point.line, point.col - 3);
            let chars: Vec<_> = self
                .line_text(point.line)
                .chars()
                .skip(start.col)
                .take(6)
                .collect();
            if chars.len() == 6
                && matches!(chars[0], '\'' | '"')
                && chars.iter().all(|ch| *ch == chars[0])
                && code::cursor_context(self, start) == CursorContext::Code
                && !self.escaped(start)
            {
                return Some(start..Pt::new(point.line, point.col + 3));
            }
        }
        let open = Pt::new(point.line, point.col - 1);
        let ch = self.char_at(open)?;
        let close = code::closing(ch).or_else(|| self.quote(ch).then_some(ch))?;
        let raw_suffix = self.raw_string_suffix(open, ch);
        let raw = raw_suffix.clone().unwrap_or_default();
        let raw_end = Pt::new(point.line, point.col + 1 + raw.chars().count());
        (self.char_at(point) == Some(close)
            && self
                .line_text(point.line)
                .chars()
                .skip(point.col + 1)
                .take(raw.chars().count())
                .eq(raw.chars())
            && !self.escaped(open)
            && (code::cursor_context(self, open) == CursorContext::Code
                || (raw_suffix.is_some()
                    && code::cursor_context(
                        self,
                        Pt::new(open.line, open.col.saturating_sub(raw.chars().count() + 1)),
                    ) == CursorContext::Code)))
            .then(|| open..raw_end)
    }

    fn closing_indent(&self, point: Pt, ch: char) -> Option<String> {
        let opening = match ch {
            ')' => '(',
            ']' => '[',
            '}' => '{',
            _ => return None,
        };
        let line = self.line_text(point.line);
        if !line
            .chars()
            .take(point.col)
            .all(|ch| ch == ' ' || ch == '\t')
            || code::cursor_context(self, point) != CursorContext::Code
        {
            return None;
        }
        let mut expected = vec![opening];
        for row in (point.line.saturating_sub(512)..=point.line).rev() {
            let tokens = code::line_tokens(self, row);
            let chars: Vec<_> = self.line_text(row).chars().enumerate().collect();
            for (col, ch) in chars.into_iter().rev() {
                if (row == point.line && col >= point.col) || crate::syntax::protected(&tokens, col)
                {
                    continue;
                }
                match ch {
                    ')' => expected.push('('),
                    ']' => expected.push('['),
                    '}' => expected.push('{'),
                    '(' | '[' | '{' => {
                        if expected.pop() != Some(ch) {
                            return None;
                        }
                        if expected.is_empty() {
                            return Some(leading(self.line_text(row)).to_owned());
                        }
                    }
                    _ => {}
                }
            }
        }
        None
    }

    pub fn insert_newline(&mut self, now_ms: f64, above: bool) {
        self.begin_edit(now_ms, true);
        let mut regions: Vec<Region> = Vec::with_capacity(self.regions.len());
        for region in self.regions.clone().into_iter().rev() {
            let range = region.range();
            let point = range.start;
            let row = &self.lines[point.line];
            let prefix = if self.fast_layout {
                ""
            } else {
                &row[..row.byte_at(point.col)]
            };
            let indentation = if self.typing.indent {
                let limit = if above { usize::MAX } else { point.col };
                row.parts(false)
                    .flat_map(str::chars)
                    .take(limit)
                    .take_while(|ch| matches!(ch, ' ' | '\t'))
                    .collect::<String>()
            } else {
                String::new()
            };
            let tokens = if self.typing.indent && !self.fast_layout && self.lang != Lang::Plain {
                code::line_tokens(self, point.line)
            } else {
                Vec::new()
            };
            let code_prefix: String = prefix
                .chars()
                .enumerate()
                .map(|(col, ch)| {
                    if crate::syntax::protected(&tokens, col) {
                        ' '
                    } else {
                        ch
                    }
                })
                .collect();
            let smart = self.typing.indent
                && !above
                && !self.fast_layout
                && self.lang != Lang::Plain
                && code::cursor_context(self, point) != CursorContext::String;
            let ends = code_prefix.trim_end();
            let add = smart
                && (ends.ends_with(['(', '[', '{'])
                    || match self.lang {
                        Lang::Python | Lang::Yaml => ends.ends_with(':'),
                        Lang::Shell => {
                            matches!(ends.split_whitespace().last(), Some("then" | "do"))
                        }
                        _ => false,
                    });
            let unit = if add {
                self.indent_unit()
            } else {
                String::new()
            };
            let suffix = if smart && range.is_empty() {
                &row[row.byte_at(range.end.col)..]
            } else {
                ""
            };
            let close = ends.chars().last().and_then(code::closing);
            let expand = smart
                && code::cursor_context(self, point) == CursorContext::Code
                && range.is_empty()
                && close.is_some()
                && suffix
                    .trim_start_matches([' ', '\t'])
                    .starts_with(close.unwrap());
            let (range, text, target) = if above {
                let start = Pt::new(point.line, 0);
                (
                    start..start,
                    format!("{indentation}\n"),
                    Some(Pt::new(point.line, indentation.chars().count())),
                )
            } else if expand {
                let spaces = suffix
                    .chars()
                    .take_while(|ch| matches!(ch, ' ' | '\t'))
                    .count();
                (
                    point..Pt::new(point.line, point.col + spaces),
                    format!("\n{indentation}{unit}\n{indentation}"),
                    Some(Pt::new(
                        point.line + 1,
                        indentation.chars().count() + unit.chars().count(),
                    )),
                )
            } else {
                (range, format!("\n{indentation}{unit}"), None)
            };
            let end = self.replace(range.clone(), &text);
            for updated in &mut regions {
                updated.head = move_after_replace(updated.head, &range, end);
                updated.anchor = updated.head;
            }
            regions.push(Region::caret(target.unwrap_or(end)));
        }
        self.regions = regions;
        self.normalize();
        self.last_edit_ms = f64::NEG_INFINITY;
    }

    pub fn insert_tab(&mut self, now_ms: f64) {
        let indent_lines = self.regions.iter().any(|region| {
            region.anchor.line != region.head.line
                || (self.lang != Lang::Plain && !region.is_empty())
        });
        if indent_lines {
            self.indent(now_ms, true);
            return;
        }
        let unit = self.indent_unit();
        let edits = self
            .regions
            .iter()
            .rev()
            .map(|region| {
                let range = region.range();
                let text = if self.in_space_indent(range.start) {
                    &unit[..self.indent_size - range.start.col % self.indent_size]
                } else {
                    &unit
                };
                (range, text)
            })
            .collect::<Vec<_>>();
        self.replace_ranges(edits, now_ms);
    }

    pub(super) fn indent_unit(&self) -> String {
        if self.translate_tabs_to_spaces {
            " ".repeat(self.indent_size)
        } else {
            "\t".into()
        }
    }
}

fn leading(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buffer(text: &str, lang: Lang) -> Buffer {
        let settings = Settings {
            translate_tabs_to_spaces: true,
            ..Settings::default()
        };
        let mut buffer = Buffer::from_text(text, &settings);
        buffer.lang = lang;
        buffer
    }

    fn text(buffer: &Buffer) -> String {
        buffer.as_text(&Settings::default())
    }

    #[test]
    fn completion_respects_lexical_context_quotes_and_existing_text() {
        for lang in [
            Lang::Rust,
            Lang::Python,
            Lang::JavaScript,
            Lang::R,
            Lang::C,
            Lang::Json,
            Lang::Shell,
            Lang::Yaml,
        ] {
            for (open, close) in [('(', ')'), ('[', ']'), ('{', '}')] {
                let mut b = buffer("", lang);
                b.type_text(&open.to_string(), 0.0);
                assert_eq!(text(&b), format!("{open}{close}"));
                let revision = b.revision();
                b.type_text(&close.to_string(), 1.0);
                assert_eq!(text(&b), format!("{open}{close}"));
                assert_eq!(b.head(), Pt::new(0, 2));
                assert_eq!(b.revision(), revision);
            }
        }
        for (source, lang, point, typed, expected) in [
            ("// comment", Lang::Rust, Pt::new(0, 10), "{", "// comment{"),
            (
                "/* comment\ninside",
                Lang::C,
                Pt::new(1, 6),
                "(",
                "/* comment\ninside(",
            ),
            (
                "\"inside\"",
                Lang::Python,
                Pt::new(0, 4),
                "[",
                "\"ins[ide\"",
            ),
            (
                "# comment )",
                Lang::Python,
                Pt::new(0, 10),
                ")",
                "# comment ))",
            ),
            ("value", Lang::Python, Pt::new(0, 0), "(", "(value"),
            (")", Lang::Rust, Pt::new(0, 0), ")", "))"),
            ("don", Lang::Markdown, Pt::new(0, 3), "'", "don'"),
            ("&", Lang::Rust, Pt::new(0, 1), "'", "&'"),
            ("'a'", Lang::Rust, Pt::new(0, 2), "'", "'a'"),
            ("let c = ", Lang::Rust, Pt::new(0, 8), "'", "let c = ''"),
            ("let c = b", Lang::Rust, Pt::new(0, 9), "'", "let c = b''"),
            ("Foo<'a, ", Lang::Rust, Pt::new(0, 8), "'", "Foo<'a, '"),
            ("\"it's\"", Lang::Python, Pt::new(0, 3), "'", "\"it''s\""),
            ("", Lang::Json, Pt::new(0, 0), "'", "'"),
            ("f", Lang::Python, Pt::new(0, 1), "\"", "f\"\""),
            ("", Lang::JavaScript, Pt::new(0, 0), "`", "``"),
            ("", Lang::R, Pt::new(0, 0), "`", "``"),
            ("- item", Lang::Markdown, Pt::new(0, 6), "[", "- item[]"),
            ("'x'", Lang::Rust, Pt::new(0, 1), "(", "'(x'"),
            ("r##", Lang::Rust, Pt::new(0, 3), "\"", "r##\"\"##"),
            (
                "<div title=",
                Lang::Html,
                Pt::new(0, 11),
                "\"",
                "<div title=\"\"",
            ),
            (
                "<div title=\"ab\">",
                Lang::Html,
                Pt::new(0, 13),
                "(",
                "<div title=\"a(b\">",
            ),
            (
                "<!-- comment",
                Lang::Html,
                Pt::new(0, 12),
                "(",
                "<!-- comment(",
            ),
            ("\\", Lang::Python, Pt::new(0, 1), "\"", "\\\""),
            (
                "\"a\\\"\"",
                Lang::Python,
                Pt::new(0, 3),
                "\"",
                "\"a\\\"\"\"",
            ),
        ] {
            let mut b = buffer(source, lang);
            b.set_single_caret(point);
            b.type_text(typed, 0.0);
            assert_eq!(text(&b), expected, "{lang:?} {source:?}");
        }
        let mut b = buffer("\"abc\"", Lang::Python);
        b.set_single_caret(Pt::new(0, 0));
        b.type_text("\"", 0.0);
        assert_eq!(text(&b), "\"\"abc\""); // Never skip an opening quote.
    }

    #[test]
    fn surround_keeps_unicode_multiline_and_reverse_selections_in_one_transaction() {
        let mut b = buffer("中文\n🙂test", Lang::Python);
        let original = Region::sel(Pt::new(1, 5), Pt::new(0, 0));
        b.set_regions(vec![original]);
        b.type_text("(", 0.0);
        assert_eq!(text(&b), "(中文\n🙂test)");
        assert_eq!(b.regions(), &[Region::sel(Pt::new(1, 5), Pt::new(0, 1))]);
        b.undo(1.0);
        assert_eq!(text(&b), "中文\n🙂test");
        assert_eq!(b.regions(), &[original]);
        b.redo(2.0);
        assert_eq!(text(&b), "(中文\n🙂test)");
        let mut b = buffer("abc def", Lang::Rust);
        b.set_regions(vec![
            Region::sel(Pt::new(0, 0), Pt::new(0, 3)),
            Region::sel(Pt::new(0, 7), Pt::new(0, 4)),
        ]);
        b.type_text("[", 0.0);
        assert_eq!(text(&b), "[abc] [def]");
        assert_eq!(
            b.regions(),
            &[
                Region::sel(Pt::new(0, 1), Pt::new(0, 4)),
                Region::sel(Pt::new(0, 10), Pt::new(0, 7))
            ]
        );
        b.undo(1.0);
        assert_eq!(text(&b), "abc def");
    }

    #[test]
    fn empty_pairs_delete_together_but_comments_strings_and_forward_delete_do_not() {
        for (source, lang) in [
            ("()", Lang::Rust),
            ("[]", Lang::Python),
            ("{}", Lang::Json),
            ("\"\"", Lang::Rust),
            ("''", Lang::Python),
            ("``", Lang::JavaScript),
        ] {
            let mut b = buffer(source, lang);
            b.set_single_caret(Pt::new(0, 1));
            b.backspace(0.0);
            assert_eq!(text(&b), "");
            b.undo(1.0);
            assert_eq!(text(&b), source);
            assert_eq!(b.head(), Pt::new(0, 1));
        }
        for (source, point, expected) in [
            ("// ()", Pt::new(0, 4), "// )"),
            ("\"()\"", Pt::new(0, 2), "\")\""),
        ] {
            let mut b = buffer(source, Lang::Rust);
            b.set_single_caret(point);
            b.backspace(0.0);
            assert_eq!(text(&b), expected);
        }
        let mut b = buffer("() ()", Lang::Rust);
        b.set_regions(vec![
            Region::caret(Pt::new(0, 1)),
            Region::caret(Pt::new(0, 4)),
        ]);
        b.backspace(0.0);
        assert_eq!(text(&b), " ");
        assert_eq!(
            b.regions(),
            &[Region::caret(Pt::new(0, 0)), Region::caret(Pt::new(0, 1))]
        );
        let mut b = buffer("()", Lang::Rust);
        b.set_single_caret(Pt::new(0, 1));
        b.delete_forward(0.0);
        assert_eq!(text(&b), "(");
    }

    #[test]
    fn newline_expands_empty_pairs_and_preserves_multicaret_positions_and_endings() {
        let mut b = buffer("  fn main() {  }", Lang::Rust);
        b.set_single_caret(Pt::new(0, 13));
        b.insert_newline(0.0, false);
        assert_eq!(text(&b), "  fn main() {\n      \n  }");
        assert_eq!(b.head(), Pt::new(1, 6));
        b.undo(1.0);
        assert_eq!(text(&b), "  fn main() {  }");
        b.redo(2.0);
        assert_eq!(b.head(), Pt::new(1, 6));
        let mut b = buffer("a\r\n{}\nlast", Lang::Rust);
        b.set_single_caret(Pt::new(1, 1));
        b.insert_newline(0.0, false);
        assert_eq!(text(&b), "a\r\n{\r\n    \r\n}\nlast");
        b.undo(1.0);
        assert_eq!(text(&b), "a\r\n{}\nlast");
        let mut b = buffer("{} []", Lang::Python);
        b.set_regions(vec![
            Region::caret(Pt::new(0, 1)),
            Region::caret(Pt::new(0, 4)),
        ]);
        b.insert_newline(0.0, false);
        assert_eq!(text(&b), "{\n    \n} [\n    \n]");
        assert_eq!(
            b.regions(),
            &[Region::caret(Pt::new(1, 4)), Region::caret(Pt::new(3, 4))]
        );
    }

    #[test]
    fn block_indent_uses_code_before_comments_and_closing_braces_align_to_openers() {
        for (source, lang, indentation) in [
            ("  if ready: # explanation", Lang::Python, "      "),
            ("  settings:", Lang::Yaml, "      "),
            ("if ready; then # explanation", Lang::Shell, "    "),
            ("  // {", Lang::Rust, "  "),
            ("  value = \"{\"", Lang::Python, "  "),
            ("  # :", Lang::Python, "  "),
        ] {
            let mut b = buffer(source, lang);
            b.set_single_caret(Pt::new(0, source.chars().count()));
            b.insert_newline(0.0, false);
            assert_eq!(b.line_text(1), indentation, "{source}");
        }
        let mut b = buffer("  if ready {\n      ", Lang::Rust);
        b.set_single_caret(Pt::new(1, 6));
        b.type_text("}", 0.0);
        assert_eq!(text(&b), "  if ready {\n  }");
        b.undo(1.0);
        assert_eq!(text(&b), "  if ready {\n      ");
        let mut b = buffer("\t{}", Lang::Rust);
        b.translate_tabs_to_spaces = false;
        b.set_single_caret(Pt::new(0, 2));
        b.insert_newline(0.0, false);
        assert_eq!(text(&b), "\t{\n\t\t\n\t}");
    }

    #[test]
    fn python_triple_quotes_and_settings_keep_literal_input_available() {
        let mut b = buffer("", Lang::Python);
        for index in 0..3 {
            b.type_text("\"", index as f64);
        }
        assert_eq!(text(&b), "\"\"\"\"\"\"");
        assert_eq!(b.head(), Pt::new(0, 3));
        b.backspace(3.0);
        assert!(b.is_empty_file());
        b.undo(4.0);
        assert_eq!(b.head(), Pt::new(0, 3));
        b.type_text("content", 4.0);
        for index in 0..3 {
            b.type_text("\"", 5.0 + index as f64);
        }
        assert_eq!(text(&b), "\"\"\"content\"\"\"");
        let mut b = buffer("", Lang::Rust);
        let settings = Settings {
            auto_close_brackets: false,
            auto_close_quotes: false,
            auto_surround: false,
            auto_delete_pairs: false,
            auto_indent: false,
            ..Settings::default()
        };
        b.apply_settings(&settings);
        b.type_text("(", 0.0);
        assert_eq!(text(&b), "(");
        b.set_regions(vec![Region::sel(Pt::new(0, 0), Pt::new(0, 1))]);
        b.type_text("\"", 1.0);
        assert_eq!(text(&b), "\"");
        let mut b = buffer("    ()", Lang::Rust);
        b.apply_settings(&settings);
        b.set_single_caret(Pt::new(0, 5));
        b.backspace(2.0);
        assert_eq!(text(&b), "    )");
        b.insert_newline(3.0, false);
        assert_eq!(text(&b), "    \n)");
        let mut raw = buffer("r##", Lang::Rust);
        raw.set_single_caret(Pt::new(0, 3));
        raw.type_text("\"", 0.0);
        assert_eq!(text(&raw), "r##\"\"##");
        raw.backspace(1.0);
        assert_eq!(text(&raw), "r##");
        raw.undo(2.0);
        assert_eq!(text(&raw), "r##\"\"##");
        let mut independent = buffer("word", Lang::Python);
        independent.typing.brackets = false;
        independent.set_regions(vec![Region::sel(Pt::new(0, 0), Pt::new(0, 4))]);
        independent.type_text("[", 0.0);
        assert_eq!(text(&independent), "[word]");
        independent.undo(1.0);
        independent.typing.surround = false;
        independent.type_text("[", 2.0);
        assert_eq!(text(&independent), "[");
        for lang in [Lang::Plain, Lang::Python] {
            let mut b = buffer("", lang);
            if lang != Lang::Plain {
                b.fast_layout = true;
            }
            b.type_text("{", 0.0);
            assert_eq!(text(&b), "{");
        }
    }
}
