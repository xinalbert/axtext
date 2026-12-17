//! Language modes for code editing and lexical checks for comments and literals.
//! Editor coloring uses the TextMate grammar catalog.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Text,
    Comment,
    String,
    Number,
    Constant,
    Keyword,
    Storage,
    Support,
    Variable,
    Entity,
    Operator,
    Punct,
    Tag,
    Invalid,
    Added,
    Removed,
    Changed,
}

#[derive(Clone, Copy, Debug)]
pub struct Tok {
    pub start: usize,
    pub end: usize,
    pub scope: Scope,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    Plain,
    Rust,
    R,
    Python,
    JavaScript,
    C,
    Json,
    Html,
    Markdown,
    Shell,
    Yaml,
}

impl Default for Lang {
    fn default() -> Self {
        Lang::Plain
    }
}

impl Lang {
    pub(crate) fn from_scope(scope: &str) -> Self {
        let parts: Vec<_> = scope.split('.').collect();
        if parts.contains(&"rust") {
            Self::Rust
        } else if parts.contains(&"python") {
            Self::Python
        } else if parts.iter().any(|part| {
            matches!(
                *part,
                "js" | "jsx" | "ts" | "tsx" | "javascript" | "typescript"
            )
        }) {
            Self::JavaScript
        } else if parts
            .iter()
            .any(|part| matches!(*part, "c" | "cpp" | "objc" | "objcpp"))
        {
            Self::C
        } else if parts.iter().any(|part| matches!(*part, "json" | "jsonc")) {
            Self::Json
        } else if parts
            .iter()
            .any(|part| matches!(*part, "shell" | "shellscript" | "bash"))
        {
            Self::Shell
        } else if parts.contains(&"r") {
            Self::R
        } else if parts.iter().any(|part| matches!(*part, "html" | "xml")) {
            Self::Html
        } else if parts.contains(&"markdown") {
            Self::Markdown
        } else if parts.contains(&"yaml") {
            Self::Yaml
        } else {
            Self::Plain
        }
    }

    pub fn from_path(p: &str) -> Lang {
        let ext = p.rsplit('.').next().unwrap_or("").to_lowercase();
        match ext.as_str() {
            "rs" | "ron" => Lang::Rust,
            "r" | "rprofile" => Lang::R,
            "py" | "pyw" => Lang::Python,
            "js" | "mjs" | "jsx" | "ts" | "tsx" => Lang::JavaScript,
            "c" | "h" | "cpp" | "hpp" | "cc" | "m" | "mm" => Lang::C,
            "json" | "jsonc" | "sublime-settings" | "sublime-keymap" | "sublime-theme"
            | "sublime-color-scheme" => Lang::Json,
            "html" | "htm" | "xml" | "svg" => Lang::Html,
            "md" | "markdown" => Lang::Markdown,
            "sh" | "bash" | "zsh" => Lang::Shell,
            "yaml" | "yml" => Lang::Yaml,
            _ => Lang::Plain,
        }
    }

    fn line_comment(self) -> Option<&'static str> {
        match self {
            Lang::Rust | Lang::JavaScript | Lang::C | Lang::Json => Some("//"),
            Lang::Python | Lang::Yaml | Lang::Shell | Lang::R => Some("#"),
            _ => None,
        }
    }
}

fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_' || c == '$'
}
fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

fn kw(l: Lang) -> &'static [&'static str] {
    match l {
        Lang::R => &["if", "else", "for", "in", "while", "repeat", "function", "break", "next", "TRUE", "FALSE", "NULL", "NA", "Inf", "NaN"],
        Lang::Rust => &[
            "as", "break", "const", "continue", "dyn", "else", "enum", "extern", "false", "fn",
            "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub",
            "ref", "return", "self", "Self", "static", "struct", "super", "trait", "true",
            "type", "unsafe", "use", "where", "while", "async", "await", "crate",
        ],
        Lang::Python => &[
            "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del",
            "elif", "else", "except", "finally", "for", "from", "global", "if", "import", "in",
            "is", "lambda", "None", "not", "or", "pass", "raise", "return", "True", "False",
            "try", "while", "with", "yield", "self", "cls",
        ],
        Lang::JavaScript => &[
            "async", "await", "break", "case", "catch", "class", "const", "continue", "debugger",
            "default", "delete", "do", "else", "export", "extends", "false", "finally", "for",
            "from", "function", "get", "if", "import", "in", "instanceof", "let", "new", "null",
            "of", "return", "set", "static", "super", "switch", "this", "throw", "true", "try",
            "typeof", "undefined", "var", "void", "while", "with", "yield",
        ],
        Lang::C => &[
            "auto", "break", "case", "char", "const", "continue", "default", "do", "double",
            "else", "enum", "extern", "float", "for", "goto", "if", "inline", "int", "long",
            "register", "return", "short", "signed", "sizeof", "static", "struct", "switch",
            "typedef", "union", "unsigned", "void", "volatile", "while", "NULL", "bool", "new",
            "delete", "class", "public", "private", "protected", "template", "namespace", "using",
        ],
        Lang::Json => &["true", "false", "null"],
        Lang::Html => &[
            "if", "else", "for", "foreach", "while", "end", "true", "false", "null", "return",
            "function", "var", "let", "const",
        ],
        Lang::Markdown => &[],
        Lang::Shell => &[
            "if", "then", "else", "elif", "fi", "for", "while", "until", "do", "done", "case",
            "esac", "function", "return", "local", "export", "in", "echo", "cd", "set", "source",
        ],
        Lang::Yaml => &[
            "true", "false", "null", "yes", "no", "on", "off",
        ],
        Lang::Plain => &[],
    }
}

fn types(l: Lang) -> &'static [&'static str] {
    match l {
        Lang::Rust => &[
            "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "usize", "isize", "f32", "f64",
            "bool", "char", "str", "String", "Vec", "Option", "Some", "None", "Result", "Ok",
            "Err", "Box", "Arc", "Rc", "HashMap",
        ],
        Lang::Python => &[
            "int", "float", "str", "bytes", "list", "dict", "tuple", "set", "bool", "object",
            "print", "len", "range", "enumerate", "zip", "map", "filter", "isinstance",
            "super", "type", "open", "abs", "min", "max", "sum", "sorted",
        ],
        Lang::JavaScript => &[
            "Array", "Object", "String", "Number", "Boolean", "Math", "JSON", "Map", "Set",
            "Promise", "console", "document", "window", "Date", "RegExp", "Symbol",
        ],
        Lang::C => &[
            "int", "char", "float", "double", "void", "size_t", "FILE", "printf", "malloc",
            "free", "std",
        ],
        Lang::Shell => &["sudo", "grep", "awk", "sed", "cat", "ls", "rm", "cp", "mv", "mkdir"],
        _ => &[],
    }
}

/// Tokenise one logical line (no `\n` inside).
#[derive(Clone, Debug, Default)]
pub enum LexState {
    #[default]
    Code,
    Block {
        closing: &'static str,
        depth: usize,
    },
    Quoted {
        closing: String,
        escape: bool,
        multiline: bool,
    },
    HereDoc {
        delimiter: String,
        strip_tabs: bool,
    },
}

pub fn advance_state(line: &str, lang: Lang, state: &mut LexState) {
    if matches!(state, LexState::Code) && !line.contains(['"', '\'', '`'])
        && !line.contains("/*") && !line.contains("<!--") && !line.contains("<<")
    {
        return;
    }
    let _ = tokenize(line, lang, state);
}

pub fn tokenize(line: &str, lang: Lang, state: &mut LexState) -> Vec<Tok> {
    let b: Vec<char> = line.chars().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    let push = |out: &mut Vec<Tok>, start: usize, end: usize, scope: Scope| {
        if end > start {
            out.push(Tok { start, end, scope });
        }
    };

    if lang == Lang::Markdown {
        return tokenize_md(&b);
    }
    if lang == Lang::Yaml {
        return tokenize_yaml(&b);
    }

    if let LexState::HereDoc {
        delimiter,
        strip_tabs,
    } = state
    {
        let line = if *strip_tabs {
            line.trim_start_matches('\t')
        } else {
            line
        };
        if line == delimiter {
            *state = LexState::Code;
        }
        push(&mut out, 0, b.len(), Scope::String);
        return out;
    }
    let lc = lang.line_comment().unwrap_or("");
    while i < b.len() {
        let start = i;
        if let LexState::Block { closing, depth } = state {
            i = scan_block(&b, i, closing, depth, lang == Lang::Rust);
            if *depth == 0 {
                *state = LexState::Code;
            }
            push(&mut out, start, i, Scope::Comment);
            continue;
        }
        if let LexState::Quoted {
            closing,
            escape,
            multiline,
        } = state
        {
            let (end, closed) = scan_quote(&b, i, closing, *escape);
            if closed || !*multiline {
                *state = LexState::Code;
            }
            i = end;
            push(&mut out, start, i, Scope::String);
            continue;
        }
        let c = b[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if !lc.is_empty() && line_at(&b, i, lc) {
            push(&mut out, i, b.len(), Scope::Comment);
            break;
        }
        let block = if lang == Lang::Html && line_at(&b, i, "<!--") {
            Some(("-->", 4))
        } else if matches!(lang, Lang::Rust | Lang::C | Lang::JavaScript) && line_at(&b, i, "/*") {
            Some(("*/", 2))
        } else {
            None
        };
        if let Some((closing, width)) = block {
            let mut depth = 1;
            i = scan_block(&b, i + width, closing, &mut depth, lang == Lang::Rust);
            if depth > 0 {
                *state = LexState::Block { closing, depth };
            }
            push(&mut out, start, i, Scope::Comment);
            continue;
        }
        if lang == Lang::Shell && line_at(&b, i, "<<") && !line_at(&b, i, "<<<") {
            let strip_tabs = b.get(i + 2) == Some(&'-');
            let tail: String = b[i + 2 + usize::from(strip_tabs)..].iter().collect();
            if let Some(word) = tail.split_whitespace().next() {
                let delimiter = word.trim_matches(['\'', '"', '\\']);
                if !delimiter.is_empty()
                    && delimiter.chars().all(|c| c.is_alphanumeric() || c == '_')
                {
                    *state = LexState::HereDoc {
                        delimiter: delimiter.into(),
                        strip_tabs,
                    };
                    let end = i + 2 + usize::from(strip_tabs) + tail.len()
                        - tail.trim_start().len()
                        + word.chars().count();
                    push(&mut out, start, end.min(b.len()), Scope::String);
                    break;
                }
            }
        }
        if lang == Lang::Rust && c == 'r' {
            let mut quote = i + 1;
            while b.get(quote) == Some(&'#') {
                quote += 1;
            }
            if b.get(quote) == Some(&'"') {
                let closing = format!("\"{}", "#".repeat(quote - i - 1));
                let (end, closed) = scan_quote(&b, quote + 1, &closing, false);
                if !closed {
                    *state = LexState::Quoted {
                        closing,
                        escape: false,
                        multiline: true,
                    };
                }
                i = end;
                push(&mut out, start, i, Scope::String);
                continue;
            }
        }
        if matches!(c, '"' | '\'' | '`') {
            let triple = lang == Lang::Python && b.get(i + 1..i + 3) == Some(&[c, c]);
            let width = if triple { 3 } else { 1 };
            let closing: String = std::iter::repeat_n(c, width).collect();
            let escape = lang != Lang::Shell || c != '\'';
            let multiline = triple
                || lang == Lang::Shell
                || lang == Lang::R
                || (lang == Lang::Rust && c == '"')
                || (lang == Lang::JavaScript && c == '`');
            let (end, closed) = scan_quote(&b, i + width, &closing, escape);
            if lang == Lang::Rust && c == '\'' && (!closed || end > i + 8) {
                i += 1;
                push(&mut out, start, i, Scope::Punct);
                continue;
            }
            if !closed && multiline {
                *state = LexState::Quoted {
                    closing,
                    escape,
                    multiline,
                };
            }
            i = end;
            push(&mut out, start, i, Scope::String);
            continue;
        }
        // numbers
        if c.is_ascii_digit()
            || (c == '.' && i + 1 < b.len() && b[i + 1].is_ascii_digit())
        {
            let s = i;
            while i < b.len()
                && (b[i].is_alphanumeric() || b[i] == '.' || b[i] == '_')
            {
                i += 1;
            }
            push(&mut out, s, i, Scope::Number);
            continue;
        }
        // html tag
        if lang == Lang::Html && c == '<' {
            let s = i;
            let j = i + 1;
            if j < b.len() && (b[j].is_alphabetic() || b[j] == '/' || b[j] == '!') {
                let mut k = j;
                while k < b.len() && b[k] != '>' {
                    k += 1;
                }
                push(&mut out, s, (k + 1).min(b.len()), Scope::Tag);
                i = k + 1;
                continue;
            }
        }
        // decorator / attribute
        if (lang == Lang::Python || lang == Lang::Rust || lang == Lang::JavaScript)
            && (c == '@' || (lang == Lang::Rust && c == '#'))
        {
            let s = i;
            i += 1;
            while i < b.len() && is_ident(b[i]) {
                i += 1;
            }
            push(&mut out, s, i, Scope::Entity);
            continue;
        }
        // identifier
        if is_ident_start(c) {
            let s = i;
            i += 1;
            while i < b.len() && is_ident(b[i]) {
                i += 1;
            }
            let word: String = b[s..i].iter().collect();
            let lower = word.to_lowercase();
            let scope = if kw(lang).contains(&word.as_str()) || kw(lang).contains(&lower.as_str())
            {
                Scope::Keyword
            } else if types(lang).contains(&word.as_str()) {
                Scope::Support
            } else if word.chars().next().map(char::is_uppercase).unwrap_or(false) {
                Scope::Entity
            } else if i < b.len() && b[i] == '(' {
                Scope::Entity
            } else if lang == Lang::Json {
                Scope::Variable
            } else {
                Scope::Text
            };
            push(&mut out, s, i, scope);
            continue;
        }
        // punctuation / operators
        let s = i;
        i += 1;
        push(&mut out, s, i, Scope::Punct);
    }
    out
}

fn scan_block(
    chars: &[char],
    mut offset: usize,
    closing: &str,
    depth: &mut usize,
    nested: bool,
) -> usize {
    while offset < chars.len() && *depth > 0 {
        if line_at(chars, offset, closing) {
            *depth -= 1;
            offset += closing.len();
        } else if nested && line_at(chars, offset, "/*") {
            *depth += 1;
            offset += 2;
        } else {
            offset += 1;
        }
    }
    offset
}

fn scan_quote(chars: &[char], mut offset: usize, closing: &str, escape: bool) -> (usize, bool) {
    while offset < chars.len() {
        if escape && chars[offset] == '\\' {
            offset += 2;
        } else if line_at(chars, offset, closing) {
            return (offset + closing.chars().count(), true);
        } else {
            offset += 1;
        }
    }
    (chars.len(), false)
}

pub fn protected(tokens: &[Tok], column: usize) -> bool {
    let first = tokens.partition_point(|token| token.end <= column);
    tokens.get(first).is_some_and(|token| {
        token.start <= column && matches!(token.scope, Scope::String | Scope::Comment)
    })
}

fn tokenize_md(b: &[char]) -> Vec<Tok> {
    let mut out = Vec::new();
    let s: String = b.iter().collect();
    let t = s.trim_start();
    let indent = s.len() - t.len();
    if t.starts_with('#') {
        out.push(Tok { start: 0, end: b.len(), scope: Scope::Keyword });
        return out;
    }
    if t.starts_with("```") {
        out.push(Tok { start: indent, end: b.len(), scope: Scope::Comment });
        return out;
    }
    let mut i = 0;
    while i < b.len() {
        if (b[i] == '*' || b[i] == '_' || b[i] == '`') && i + 1 < b.len() && b[i + 1] == b[i] {
            let q = b[i];
            let s = i;
            i += 2;
            while i + 1 < b.len() && !(b[i] == q && b[i + 1] == q) {
                i += 1;
            }
            i = (i + 2).min(b.len());
            out.push(Tok { start: s, end: i, scope: if q == '`' { Scope::String } else { Scope::Entity } });
            continue;
        }
        if b[i] == '*' || b[i] == '_' || b[i] == '`' {
            let q = b[i];
            let s = i;
            i += 1;
            while i < b.len() && b[i] != q {
                i += 1;
            }
            i = (i + 1).min(b.len());
            out.push(Tok { start: s, end: i, scope: if q == '`' { Scope::String } else { Scope::Entity } });
            continue;
        }
        if b[i].is_ascii_digit() || (b[i] == '-' && i + 1 < b.len() && b[i + 1] == ' ') {
            let s = if b[i] == '-' { i } else { i };
            if b[i] == '-' { i += 1; }
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == '.') {
                i += 1;
            }
            if i < b.len() && b[i] == '.' {
                i += 1;
            }
            out.push(Tok { start: s, end: i, scope: Scope::Number });
            continue;
        }
        if b[i] == '[' {
            let s = i;
            while i < b.len() && b[i] != ']' {
                i += 1;
            }
            i = (i + 1).min(b.len());
            if i < b.len() && b[i] == '(' {
                while i < b.len() && b[i] != ')' {
                    i += 1;
                }
                i = (i + 1).min(b.len());
            }
            out.push(Tok { start: s, end: i, scope: Scope::Variable });
            continue;
        }
        i += 1;
    }
    out
}

fn tokenize_yaml(b: &[char]) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == '#' {
            out.push(Tok { start: i, end: b.len(), scope: Scope::Comment });
            break;
        }
        if c == '-' && (i == 0 || b[i - 1] == ' ') && i + 1 < b.len() && b[i + 1] == ' ' {
            out.push(Tok { start: i, end: i + 1, scope: Scope::Keyword });
            i += 2;
            continue;
        }
        if c == '"' || c == '\'' {
            let s = i;
            let q = c;
            i += 1;
            while i < b.len() && b[i] != q {
                i += 1;
            }
            i = (i + 1).min(b.len());
            out.push(Tok { start: s, end: i, scope: Scope::String });
            continue;
        }
        if is_ident_start(c) {
            let s = i;
            i += 1;
            while i < b.len() && (is_ident(b[i]) || b[i] == '-' || b[i] == '.') {
                i += 1;
            }
            let word: String = b[s..i].iter().collect();
            let is_key = i < b.len() && (b[i] == ':' || (b[i] == ' ' && i + 1 < b.len() && b[i + 1] == ':'));
            let scope = if is_key {
                Scope::Variable
            } else if kw(Lang::Yaml).contains(&word.as_str()) {
                Scope::Constant
            } else if word.chars().next().map(char::is_uppercase).unwrap_or(false) {
                Scope::Entity
            } else {
                Scope::Text
            };
            out.push(Tok { start: s, end: i, scope });
            continue;
        }
        if c.is_ascii_digit() || (c == '.' && i + 1 < b.len() && b[i + 1].is_ascii_digit()) {
            let s = i;
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == '.' || b[i] == '_') {
                i += 1;
            }
            out.push(Tok { start: s, end: i, scope: Scope::Number });
            continue;
        }
        i += 1;
    }
    out
}

fn line_at(b: &[char], i: usize, s: &str) -> bool {
    let mut j = 0;
    for c in s.chars() {
        if i + j >= b.len() || b[i + j] != c {
            return false;
        }
        j += 1;
    }
    true
}
