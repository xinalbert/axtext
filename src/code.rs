use crate::buffer::{Buffer, Pt};
use crate::syntax::{self, Lang, LexState, Scope};
use std::ops::Range;

pub(crate) mod blocks;
pub(crate) mod folds;

pub fn closing(open: char) -> Option<char> {
    match open {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        _ => None,
    }
}

pub fn bracket_pair(buffer: &Buffer, caret: Pt) -> Option<[Pt; 2]> {
    if buffer.fast_layout || buffer.lang == Lang::Plain {
        return None;
    }
    let is_bracket = |p| buffer.char_at(p).is_some_and(|c| "()[]{}".contains(c));
    let prior = Pt::new(caret.line, caret.col.saturating_sub(1));
    let target = if is_bracket(caret) {
        caret
    } else if caret.col > 0 && is_bracket(prior) {
        prior
    } else {
        return None;
    };
    let forward = closing(buffer.char_at(target)?).is_some();
    let mut expected = Vec::new();
    let mut block = target.line / LEX_BLOCK;
    loop {
        let start = block * LEX_BLOCK;
        let first = if forward {
            start.max(target.line)
        } else {
            start
        };
        let last = (start + LEX_BLOCK).min(buffer.lines().len());
        let last = if forward {
            last
        } else {
            last.min(target.line + 1)
        };
        let mut state = state_at(buffer, first);
        let mut brackets = Vec::new();
        for line in first..last {
            let text = buffer.line_text(line);
            let tokens = syntax::tokenize(text, buffer.lang, &mut state);
            for (col, ch) in text.chars().enumerate() {
                let point = Pt::new(line, col);
                if !"()[]{}".contains(ch)
                    || (forward && point < target)
                    || (!forward && point > target)
                {
                    continue;
                }
                if !syntax::protected(&tokens, col) {
                    brackets.push((point, ch));
                } else if point == target {
                    return None;
                }
            }
        }
        if !forward {
            brackets.reverse();
        }
        for (point, ch) in brackets {
            let mate = if forward {
                closing(ch)
            } else {
                match ch {
                    ')' => Some('('),
                    ']' => Some('['),
                    '}' => Some('{'),
                    _ => None,
                }
            };
            if let Some(mate) = mate {
                expected.push(mate);
            } else if expected.pop() != Some(ch) {
                return None;
            } else if expected.is_empty() {
                return Some(if forward {
                    [target, point]
                } else {
                    [point, target]
                });
            }
        }
        if forward {
            if last == buffer.lines().len() {
                break;
            }
            block += 1;
        } else if let Some(previous) = block.checked_sub(1) {
            block = previous;
        } else {
            break;
        }
    }
    None
}

fn can_fold(buffer: &Buffer, line: usize) -> bool {
    if buffer.fast_layout || buffer.lang == Lang::Plain {
        return false;
    }
    let text = buffer.line_text(line).trim_end();
    match buffer.lang {
        Lang::Python => {
            text.ends_with(':')
                || text
                    .split('#')
                    .next()
                    .is_some_and(|s| s.trim_end().ends_with(':'))
        }
        Lang::Shell => shell_end(text).is_some() || text.contains('{'),
        _ => text.contains('{'),
    }
}

pub fn fold_range(buffer: &Buffer, line: usize) -> Option<Range<usize>> {
    if !can_fold(buffer, line) {
        return None;
    }
    let mut state = state_at(buffer, line);
    let header = buffer.line_text(line);
    let tokens = syntax::tokenize(header, buffer.lang, &mut state);
    if buffer.lang == Lang::Python {
        let end = tokens
            .iter()
            .take_while(|token| token.scope != Scope::Comment)
            .last()?
            .end;
        if end == 0
            || buffer.char_at(Pt::new(line, end - 1)) != Some(':')
            || syntax::protected(&tokens, end - 1)
        {
            return None;
        }
        let indent = crate::buffer::leading_width(header, buffer.tab_size);
        let mut last_body = line;
        for index in line + 1..buffer.lines().len() {
            let text = buffer.line_text(index);
            if text.trim().is_empty() {
                continue;
            }
            let continued_literal = !matches!(state, LexState::Code);
            syntax::advance_state(text, buffer.lang, &mut state);
            if !continued_literal
                && !text.trim_start().starts_with('#')
                && crate::buffer::leading_width(text, buffer.tab_size) <= indent
            {
                break;
            }
            last_body = index;
        }
        return (last_body > line).then_some(line + 1..last_body + 1);
    }
    if buffer.lang == Lang::Shell {
        if let Some(end) = shell_end(&shell_code(header, &tokens)) {
            let mut nesting = vec![end];
            for index in line + 1..buffer.lines().len() {
                let text = buffer.line_text(index);
                let tokens = syntax::tokenize(text, Lang::Shell, &mut state);
                let code = shell_code(text, &tokens);
                if nesting
                    .last()
                    .is_some_and(|end| code.split_whitespace().next() == Some(end))
                {
                    nesting.pop();
                    if nesting.is_empty() {
                        return Some(line + 1..index + 1);
                    }
                } else if let Some(end) = shell_end(&code) {
                    nesting.push(end);
                }
            }
        }
    }
    for (col, ch) in header.chars().enumerate() {
        if ch == '{' && !syntax::protected(&tokens, col) {
            if let Some([_, end]) = bracket_pair(buffer, Pt::new(line, col)) {
                if end.line > line {
                    return Some(line + 1..end.line + 1);
                }
            }
        }
    }
    None
}

fn shell_code(text: &str, tokens: &[syntax::Tok]) -> String {
    text.chars()
        .enumerate()
        .map(|(col, ch)| {
            if syntax::protected(tokens, col) {
                ' '
            } else {
                ch
            }
        })
        .collect::<String>()
        .trim()
        .trim_end_matches(';')
        .to_owned()
}

fn shell_end(text: &str) -> Option<&'static str> {
    let first = text.split_whitespace().next()?;
    match first {
        "if" => Some("fi"),
        "for" | "while" | "until" | "select" => Some("done"),
        "case" => Some("esac"),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CursorContext {
    Code,
    Comment,
    String,
}

/// Classify the insertion point using a sentinel, rather than the next token.
/// This distinguishes `|"text"` from `"text|"` and keeps end-of-line comments.
pub(crate) fn cursor_context(buffer: &Buffer, point: Pt) -> CursorContext {
    let line = buffer.line_text(point.line);
    let mut full_state = state_at(buffer, point.line);
    let tokens = syntax::tokenize(line, buffer.lang, &mut full_state);
    if buffer.lang == Lang::Html
        && tokens.iter().any(|token| {
            token.scope == Scope::Tag && token.start <= point.col && point.col <= token.end
        })
    {
        if let Some(context) = html_quote(line, point.col) {
            return if context.is_some() {
                CursorContext::String
            } else {
                CursorContext::Code
            };
        }
    }
    if tokens.iter().any(|token| {
        token.scope == Scope::String && token.start < point.col && point.col < token.end
    }) {
        return CursorContext::String;
    }
    let mut prefix: String = line.chars().take(point.col).collect();
    prefix.push(' ');
    let mut state = state_at(buffer, point.line);
    let tokens = syntax::tokenize(&prefix, buffer.lang, &mut state);
    match tokens
        .iter()
        .find(|token| token.start <= point.col && point.col < token.end)
        .map(|token| token.scope)
    {
        Some(Scope::Comment) => CursorContext::Comment,
        Some(Scope::String) => CursorContext::String,
        _ => CursorContext::Code,
    }
}

pub(crate) fn line_tokens(buffer: &Buffer, line: usize) -> Vec<syntax::Tok> {
    let mut state = state_at(buffer, line);
    syntax::tokenize(buffer.line_text(line), buffer.lang, &mut state)
}

pub(crate) fn closing_quote(buffer: &Buffer, point: Pt, quote: char) -> bool {
    if buffer.lang == Lang::Html
        && line_tokens(buffer, point.line).iter().any(|token| {
            token.scope == Scope::Tag && token.start <= point.col && point.col < token.end
        })
    {
        if let Some(Some(active)) = html_quote(buffer.line_text(point.line), point.col) {
            return active == quote;
        }
    }
    let mut state = state_at(buffer, point.line);
    let initial = state.clone();
    let chars: Vec<_> = buffer.line_text(point.line).chars().collect();
    let tokens = syntax::tokenize(buffer.line_text(point.line), buffer.lang, &mut state);
    let Some(token) = tokens.iter().find(|token| {
        token.scope == Scope::String && token.start <= point.col && point.col < token.end
    }) else {
        return false;
    };
    let continued = token.start == 0 && matches!(initial, LexState::Quoted { .. });
    let delimiter = if token.start == 0 {
        if let LexState::Quoted { closing, .. } = initial {
            Some(closing)
        } else {
            None
        }
    } else {
        None
    };
    let delimiter = delimiter.or_else(|| {
        let start = token.start;
        let ch = *chars.get(start)?;
        if matches!(ch, '\'' | '"' | '`') {
            let triple =
                buffer.lang == Lang::Python && chars.get(start..start + 3) == Some(&[ch, ch, ch]);
            Some(std::iter::repeat_n(ch, if triple { 3 } else { 1 }).collect())
        } else if buffer.lang == Lang::Rust && ch == 'r' {
            let hashes = chars[start + 1..]
                .iter()
                .take_while(|ch| **ch == '#')
                .count();
            (chars.get(start + hashes + 1) == Some(&'"'))
                .then(|| format!("\"{}", "#".repeat(hashes)))
        } else {
            None
        }
    });
    let Some(delimiter) = delimiter else {
        return false;
    };
    let closing: Vec<_> = delimiter.chars().collect();
    let start = token.end.saturating_sub(closing.len());
    point.col >= start
        && (token.start < start || continued)
        && chars.get(point.col) == Some(&quote)
        && chars.get(start..token.end) == Some(closing.as_slice())
}

/// The HTML lexer colors whole tags; identify attribute quotes within that tag.
fn html_quote(line: &str, col: usize) -> Option<Option<char>> {
    let mut tag = false;
    let mut quote = None;
    for ch in line.chars().take(col) {
        if let Some(active) = quote {
            if ch == active {
                quote = None;
            }
        } else if tag && matches!(ch, '\'' | '"') {
            quote = Some(ch);
        } else if ch == '<' {
            tag = true;
        } else if ch == '>' {
            tag = false;
        }
    }
    tag.then_some(quote)
}

const LEX_BLOCK: usize = 128;

/// Lexical state at the start of each completed block. Persistent vector leaves
/// let unrelated edits reuse the common prefix, including after undo and redo.
#[derive(Clone, Default, Debug)]
pub(crate) struct LexCache {
    lines: crate::buffer::Lines,
    lang: Lang,
    ends: Vec<LexState>,
}

fn state_at(buffer: &Buffer, line: usize) -> LexState {
    let mut cache = buffer.lex_cache.borrow_mut();
    if cache.lang != buffer.lang {
        cache.ends.clear();
        cache.lang = buffer.lang;
    }
    if !cache.lines.ptr_eq(buffer.lines()) {
        let prefix = cache
            .lines
            .leaves()
            .zip(buffer.lines().leaves())
            .take_while(|(old, new)| std::ptr::eq(*old, *new))
            .map(|(leaf, _)| leaf.len())
            .sum::<usize>();
        cache.ends.truncate(prefix / LEX_BLOCK);
        cache.lines = buffer.lines().clone();
    }
    let blocks = (line / LEX_BLOCK).min(cache.ends.len());
    let mut state = blocks
        .checked_sub(1)
        .map_or_else(LexState::default, |i| cache.ends[i].clone());
    for index in blocks * LEX_BLOCK..line {
        syntax::advance_state(buffer.line_text(index), buffer.lang, &mut state);
        if (index + 1) % LEX_BLOCK == 0 {
            cache.ends.push(state.clone());
        }
    }
    state
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs::Settings;

    #[test]
    fn bracket_cache_tracks_preceding_edits_undo_and_language() {
        let mut b = Buffer::from_text(
            &format!("{}(\n[ ]\n)", "let x = 1;\n".repeat(260)),
            &Settings::default(),
        );
        b.lang = Lang::Rust;
        let open = Pt::new(260, 0);
        let close = Pt::new(262, 0);
        for point in [open, close] {
            assert_eq!(bracket_pair(&b, point), Some([open, close]));
        }
        b.insert("/*", 1.0);
        assert_eq!(bracket_pair(&b, close), None);
        b.lang = Lang::Python;
        assert_eq!(bracket_pair(&b, close), Some([open, close]));
        b.lang = Lang::Rust;
        b.undo(2.0);
        assert_eq!(bracket_pair(&b, close), Some([open, close]));
        b.set_single_caret(Pt::new(261, 1));
        b.insert("}", 3.0);
        assert_eq!(bracket_pair(&b, open), None);
        assert_eq!(bracket_pair(&b, close), None);
    }

    #[test]
    fn rust_pairs_and_folds_ignore_multiline_literals_and_comments() {
        let input = "fn main() {\n    /* opening {\n        nested /* x */ }\n    */\n    let x = r#\"\n        }\n    \"#;\n}\n";
        let mut buffer = Buffer::from_text(input, &Settings::default());
        buffer.lang = Lang::Rust;
        assert_eq!(
            bracket_pair(&buffer, Pt::new(0, 10)),
            Some([Pt::new(0, 10), Pt::new(7, 0)])
        );
        assert_eq!(fold_range(&buffer, 0), Some(1..8));
        assert_eq!(bracket_pair(&buffer, Pt::new(5, 8)), None);
    }

    #[test]
    fn python_and_shell_folding_respect_lexical_context() {
        let mut buffer = Buffer::from_text(
            "def calc():\n    x = '''\nif not_code:\n    '''\n    return x\nnext()\n",
            &Settings::default(),
        );
        buffer.lang = Lang::Python;
        assert_eq!(fold_range(&buffer, 2), None);
        assert_eq!(fold_range(&buffer, 0), Some(1..5));
        let mut buffer = Buffer::from_text("if test -n \"$a\"; then\n    cat <<'END'\nfi\nEND\n    if true; then\n      true\n    fi\nfi\n", &Settings::default());
        buffer.lang = Lang::Shell;
        assert_eq!(fold_range(&buffer, 0), Some(1..8));
    }
}
