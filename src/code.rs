use crate::buffer::{Buffer, Pt};
use crate::syntax::{self, Lang, LexState, Scope};
use std::ops::Range;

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
    let mut state = LexState::default();
    let mut stack = Vec::new();
    for (line, text) in buffer.lines().iter().enumerate() {
        let tokens = syntax::tokenize(text, buffer.lang, &mut state);
        for (col, ch) in text.chars().enumerate() {
            if !"()[]{}".contains(ch) || syntax::protected(&tokens, col) {
                continue;
            }
            let point = Pt::new(line, col);
            if let Some(closer) = closing(ch) {
                stack.push((point, closer));
            } else if stack.last().is_some_and(|&(_, closer)| closer == ch) {
                if let Some((open, _)) = stack.pop() {
                    if point == target || open == target {
                        return Some([open, point]);
                    }
                }
            } else {
                stack.clear();
            }
        }
        if line >= target.line && stack.iter().all(|&(open, _)| open != target) {
            break;
        }
    }
    None
}

pub fn can_fold(buffer: &Buffer, line: usize) -> bool {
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

pub fn in_code(buffer: &Buffer, point: Pt) -> bool {
    if buffer.fast_layout || buffer.lang == Lang::Plain {
        return false;
    }
    let mut state = state_at(buffer, point.line);
    let tokens = syntax::tokenize(buffer.line_text(point.line), buffer.lang, &mut state);
    !syntax::protected(&tokens, point.col)
        && !(point.col == buffer.line_len(point.line)
            && (!matches!(state, LexState::Code)
                || tokens
                    .last()
                    .is_some_and(|token| token.scope == Scope::Comment && token.end == point.col)))
}

fn state_at(buffer: &Buffer, line: usize) -> LexState {
    let mut state = LexState::default();
    for text in buffer.lines().iter().take(line) {
        syntax::advance_state(text, buffer.lang, &mut state);
    }
    state
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs::Settings;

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
