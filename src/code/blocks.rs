//! Lexical code ranges for the outline; independent of TextMate coloring.

use crate::buffer::{Buffer, DocumentVersion, Lines, Pt};
use crate::syntax::{self, Lang, LexState};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc,
};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Function,
    Class,
    Brackets(char),
}

impl Kind {
    pub fn named(self) -> bool {
        matches!(self, Self::Function | Self::Class)
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Function => "fn",
            Self::Class => "C",
            Self::Brackets('{') => "{}",
            Self::Brackets('(') => "()",
            Self::Brackets(_) => "[]",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Block {
    pub start: Pt,
    pub end: Pt,
    pub kind: Kind,
    pub label: String,
    pub parent: Option<usize>,
}

impl Block {
    pub fn contains(&self, point: Pt) -> bool {
        self.start <= point && point <= self.end
    }
}

type Key = (DocumentVersion, Lang, usize, bool);
const EDIT_DELAY: Duration = Duration::from_millis(150);

struct Job {
    cancelled: Arc<AtomicBool>,
    result: mpsc::Receiver<Vec<Block>>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub struct Cache {
    key: Option<Key>,
    ready_at: Option<Instant>,
    job: Option<Job>,
    pub items: Vec<Block>,
    filter: Option<(String, bool, Arc<[usize]>)>,
}

impl Cache {
    pub fn update(&mut self, buffer: &Buffer, version: DocumentVersion, ctx: &egui::Context) {
        let key = (version, buffer.lang, buffer.tab_size, buffer.fast_layout);
        if self.key != Some(key) {
            let edit = self.key.is_some_and(|(old, lang, tab_size, fast_layout)| {
                old.tab == version.tab && old.generation == version.generation
                    && (lang, tab_size, fast_layout) == (buffer.lang, buffer.tab_size, buffer.fast_layout)
            });
            self.job = None;
            self.ready_at = None;
            if !edit {
                self.items.clear();
                self.filter = None;
            }
            self.key = Some(key);
            if buffer.fast_layout
                || matches!(
                    buffer.lang,
                    Lang::Plain | Lang::Markdown | Lang::Html | Lang::Yaml
                )
            {
                return;
            }
            self.ready_at = Some(Instant::now() + if edit { EDIT_DELAY } else { Duration::ZERO });
        }
        if let Some(ready_at) = self.ready_at {
            let delay = ready_at.saturating_duration_since(Instant::now());
            if !delay.is_zero() {
                ctx.request_repaint_after(delay);
                return;
            }
            self.ready_at = None;
            let lines = buffer.lines().clone();
            let lang = buffer.lang;
            let tab_size = buffer.tab_size;
            let cancelled = Arc::new(AtomicBool::new(false));
            let stop = cancelled.clone();
            let (send, result) = mpsc::sync_channel(1);
            let wake = ctx.clone();
            std::thread::spawn(move || {
                let blocks = scan(&lines, lang, tab_size, &stop);
                if !stop.load(Ordering::Relaxed) {
                    let _ = send.send(blocks);
                    wake.request_repaint();
                }
            });
            self.job = Some(Job { cancelled, result });
        }
        if let Some(job) = &self.job {
            match job.result.try_recv() {
                Ok(items) => {
                    self.items = items;
                    self.job = None;
                    self.filter = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.job = None;
                    self.items.clear();
                    self.filter = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
    }

    pub fn running(&self) -> bool {
        self.ready_at.is_some() || self.job.is_some()
    }

    pub fn matching(&mut self, query: &str, brackets: bool) -> Arc<[usize]> {
        if self
            .filter
            .as_ref()
            .is_none_or(|(previous, all, _)| previous != query || *all != brackets)
        {
            self.filter = Some((
                query.to_owned(),
                brackets,
                matching(&self.items, query, brackets).into(),
            ));
        }
        self.filter.as_ref().unwrap().2.clone()
    }
}

pub(super) fn matching(blocks: &[Block], query: &str, brackets: bool) -> Vec<usize> {
    blocks
        .iter()
        .enumerate()
        .filter_map(|(index, block)| {
            if !brackets && !block.kind.named() {
                return None;
            }
            let label = format!("{} {}", block.kind.icon(), block.label).to_lowercase();
            query
                .split_whitespace()
                .all(|word| label.contains(word))
                .then_some(index)
        })
        .collect()
}

struct Open {
    point: Pt,
    bracket: char,
    named: Option<(Pt, Kind, String)>,
}

struct Indented {
    start: Pt,
    indent: usize,
    kind: Kind,
    label: String,
    last: Pt,
}

const MAX_BLOCKS: usize = 20_000;

fn scan(lines: &Lines, lang: Lang, tab_size: usize, stop: &AtomicBool) -> Vec<Block> {
    let mut result = Vec::new();
    let mut state = LexState::default();
    let mut stack: Vec<Open> = Vec::new();
    let mut indented: Vec<Indented> = Vec::new();
    let mut recent: std::collections::VecDeque<(usize, String)> = Default::default();
    for (line, text) in lines.iter().enumerate() {
        if stop.load(Ordering::Relaxed) {
            return Vec::new();
        }
        let continued = !matches!(state, LexState::Code);
        let tokens = syntax::tokenize(text, lang, &mut state);
        let mut token = 0;
        let code: String = text
            .chars()
            .enumerate()
            .map(|(col, ch)| {
                while tokens.get(token).is_some_and(|span| span.end <= col) {
                    token += 1;
                }
                if tokens.get(token).is_some_and(|span| {
                    span.start <= col
                        && matches!(span.scope, syntax::Scope::String | syntax::Scope::Comment)
                }) {
                    ' '
                } else {
                    ch
                }
            })
            .collect();
        if lang == Lang::Python && !continued && !code.trim().is_empty() && stack.is_empty() {
            let indent = crate::buffer::leading_width(text, tab_size);
            while indented.last().is_some_and(|item| item.indent >= indent) {
                let item = indented.pop().unwrap();
                if result.len() < MAX_BLOCKS {
                    result.push(Block {
                        start: item.start,
                        end: item.last,
                        kind: item.kind,
                        label: item.label,
                        parent: None,
                    });
                }
            }
            if let Some(kind) = python_kind(code.trim_start()) {
                let start = Pt::new(line, text.chars().take_while(|c| c.is_whitespace()).count());
                indented.push(Indented {
                    start,
                    indent,
                    kind,
                    label: title(text),
                    last: start,
                });
            }
        }
        if !text.trim().is_empty() {
            for item in &mut indented {
                item.last = Pt::new(line, text.chars().count().saturating_sub(1));
            }
        }
        recent.push_back((line, code.clone()));
        if recent.len() > 12 {
            recent.pop_front();
        }
        for (col, ch) in code.chars().enumerate() {
            if super::closing(ch).is_some() {
                if stack.len() >= 512 {
                    return Vec::new();
                }
                let named = (ch == '{' && lang != Lang::Python)
                    .then(|| declaration(&recent, col, lang))
                    .flatten();
                stack.push(Open {
                    point: Pt::new(line, col),
                    bracket: ch,
                    named,
                });
            } else if matches!(ch, ')' | ']' | '}') {
                if stack
                    .last()
                    .is_some_and(|open| super::closing(open.bracket) == Some(ch))
                {
                    let open = stack.pop().unwrap();
                    push_block(&mut result, open, Pt::new(line, col), lines);
                }
            }
        }
    }
    let end = lines
        .len()
        .checked_sub(1)
        .map(|line| Pt::new(line, lines[line].chars().count()));
    if let Some(end) = end {
        for open in stack {
            push_block(&mut result, open, end, lines);
        }
    }
    for item in indented {
        if result.len() < MAX_BLOCKS {
            result.push(Block {
                start: item.start,
                end: item.last,
                kind: item.kind,
                label: item.label,
                parent: None,
            });
        }
    }
    result.sort_by_key(|item| (item.start, std::cmp::Reverse(item.end)));
    let mut parents: Vec<usize> = Vec::new();
    for index in 0..result.len() {
        while parents
            .last()
            .is_some_and(|parent| !result[*parent].contains(result[index].end))
        {
            parents.pop();
        }
        result[index].parent = parents.last().copied();
        parents.push(index);
    }
    result
}

fn push_block(result: &mut Vec<Block>, open: Open, end: Pt, lines: &Lines) {
    if result.len() >= MAX_BLOCKS {
        return;
    }
    let (start, kind, label) = open.named.unwrap_or_else(|| {
        (
            open.point,
            Kind::Brackets(open.bracket),
            title(&lines[open.point.line]),
        )
    });
    result.push(Block {
        start,
        end,
        kind,
        label,
        parent: None,
    });
}

fn title(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(120)
        .collect()
}

fn python_kind(text: &str) -> Option<Kind> {
    if text.starts_with("def ") || text.starts_with("async def ") {
        Some(Kind::Function)
    } else if text.starts_with("class ") {
        Some(Kind::Class)
    } else {
        None
    }
}

fn declaration(
    recent: &std::collections::VecDeque<(usize, String)>,
    col: usize,
    lang: Lang,
) -> Option<(Pt, Kind, String)> {
    let mut parts = Vec::new();
    for (offset, (line, text)) in recent.iter().rev().enumerate() {
        let part: String = if offset == 0 {
            text.chars().take(col).collect()
        } else {
            text.clone()
        };
        let boundary = part.rfind(['{', '}', ';']);
        let tail = boundary.map_or(part.as_str(), |byte| &part[byte + 1..]);
        if !tail.trim().is_empty() {
            parts.push((*line, tail.to_owned()));
        }
        if boundary.is_some() {
            break;
        }
    }
    parts.reverse();
    let joined = parts
        .iter()
        .map(|(_, part)| part.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let words: Vec<_> = joined
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|s| !s.is_empty())
        .collect();
    let class = words.iter().any(|word| {
        matches!(
            *word,
            "class" | "struct" | "enum" | "trait" | "impl" | "namespace"
        )
    });
    let explicit_fn = words.iter().any(|word| matches!(*word, "fn" | "function"));
    let function = explicit_fn || (lang == Lang::JavaScript && joined.contains("=>")) || {
        let prefix = joined.split('(').next().unwrap_or("");
        let name = prefix
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .filter(|s| !s.is_empty())
            .next_back()
            .unwrap_or("");
        joined.contains(')')
            && !name.is_empty()
            && !matches!(
                name,
                "if" | "for" | "while" | "switch" | "match" | "catch" | "with" | "sizeof"
            )
            && !prefix.contains('=')
    };
    let kind = if class {
        Kind::Class
    } else if function {
        Kind::Function
    } else {
        return None;
    };
    let first = parts.first()?;
    Some((Pt::new(first.0, 0), kind, title(&joined)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs::Settings;

    fn blocks(text: &str, lang: Lang) -> Vec<Block> {
        let buffer = Buffer::from_text(text, &Settings::default());
        scan(buffer.lines(), lang, 4, &AtomicBool::new(false))
    }

    #[test]
    fn nested_rust_blocks_ignore_comments_and_raw_strings_and_keep_unicode_columns() {
        let items = blocks("struct 示例 {\n    value: i32,\n}\nimpl 示例 {\n    pub fn run(\n        &self,\n    ) {\n        let 文 = r#\"{ fake() }\"#;\n        // fn fake() {\n        call(\n            [1, 2],\n        );\n    }\n}", Lang::Rust);
        let named: Vec<_> = items.iter().filter(|item| item.kind.named()).collect();
        assert_eq!(named.len(), 3, "{named:#?}");
        assert_eq!((named[0].start.line, named[0].end.line), (0, 2));
        assert_eq!((named[1].start.line, named[1].end.line), (3, 13));
        assert_eq!((named[2].start.line, named[2].end.line), (4, 12));
        assert!(items.iter().all(|item| !item.label.contains("fake")));
        assert!(items.iter().any(|item| item.kind == Kind::Brackets('(')
            && item.start.line == 9
            && item.end.line == 11));
        let function = items
            .iter()
            .position(|item| item.start.line == 4 && item.kind == Kind::Function)
            .unwrap();
        let class = items[function].parent.unwrap();
        assert_eq!(items[class].kind, Kind::Class);
    }

    #[test]
    fn python_multiline_signatures_and_docstrings_keep_nested_classes_and_functions() {
        let items = blocks("class Worker:\n    \"\"\"class Fake:\n    def nope():\n    \"\"\"\n    async def run(\n        self, x=(1, 2),\n    ):\n        if x:\n            return x\n\ndef next_one():\n    pass", Lang::Python);
        let named: Vec<_> = items.iter().filter(|item| item.kind.named()).collect();
        assert_eq!(named.len(), 3, "{named:#?}");
        assert_eq!((named[0].start.line, named[0].end.line), (0, 8));
        assert_eq!((named[1].start.line, named[1].end.line), (4, 8));
        assert_eq!((named[2].start.line, named[2].end.line), (10, 11));
    }

    #[test]
    fn javascript_methods_arrows_and_c_functions_have_ranges() {
        let js = blocks("export class View {\n  render(value) {\n    if (value) { consume(value); }\n  }\n}\nconst build = (args) => {\n  return args;\n};", Lang::JavaScript);
        let named: Vec<_> = js.iter().filter(|item| item.kind.named()).collect();
        assert_eq!(named.len(), 3, "{named:#?}");
        assert_eq!((named[1].start.line, named[1].end.line), (1, 3));
        let c = blocks("int main(\n  int argc\n)\n{\n  return 0;\n}", Lang::C);
        assert!(c
            .iter()
            .any(|item| item.kind == Kind::Function && item.start.line == 0 && item.end.line == 5));
    }

    #[test]
    fn r_functions_ignore_hash_comments_and_multiline_strings() {
        assert_eq!(Lang::from_path("analysis.R"), Lang::R);
        let items = blocks("fit <- function(\n  input\n) {\n  # fake <- function() {\n  text <- \"a\n  } fake()\n  \"\n  list(input)\n}", Lang::R);
        let named: Vec<_> = items.iter().filter(|item| item.kind.named()).collect();
        assert_eq!(named.len(), 1, "{named:#?}");
        assert_eq!((named[0].start.line, named[0].end.line), (0, 8));
    }

    #[test]
    fn incomplete_blocks_can_be_browsed_and_cancellation_stops_scanning() {
        let items = blocks("fn editing() {\n    call(\n        1,", Lang::Rust);
        assert!(items
            .iter()
            .any(|item| item.kind == Kind::Function && item.end.line == 2));
        let buffer = Buffer::from_text("fn test() {}", &Settings::default());
        assert!(scan(buffer.lines(), Lang::Rust, 4, &AtomicBool::new(true)).is_empty());
    }

    #[test]
    fn edits_keep_previous_outline_until_the_latest_scan_finishes() {
        let ctx = egui::Context::default();
        let mut tab =
            crate::ui::Tab::new(Buffer::from_text("fn original() {}", &Settings::default()));
        tab.buf.lang = Lang::Rust;
        let mut cache = Cache::default();
        let wait = |cache: &mut Cache, tab: &crate::ui::Tab| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
            loop {
                cache.update(&tab.buf, tab.document_version(), &ctx);
                if !cache.running() {
                    break;
                }
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        };
        wait(&mut cache, &tab);
        assert!(cache
            .items
            .iter()
            .any(|item| item.label.contains("original")));
        tab.buf.select_all();
        tab.buf.insert("fn changed() {}", 0.0);
        cache.update(&tab.buf, tab.document_version(), &ctx);
        assert!(cache.running());
        assert!(cache.job.is_none(), "wait for typing to pause before scanning");
        assert!(cache
            .items
            .iter()
            .any(|item| item.label.contains("original")));
        tab.buf.select_all();
        tab.buf.insert("fn latest_changed() {}", 1.0);
        cache.update(&tab.buf, tab.document_version(), &ctx);
        wait(&mut cache, &tab);
        assert!(cache
            .items
            .iter()
            .any(|item| item.label.contains("latest_changed")));
        tab.buf.undo(2.0);
        wait(&mut cache, &tab);
        assert!(cache
            .items
            .iter()
            .any(|item| item.label.contains("original")));
        tab.buf.lang = Lang::Plain;
        wait(&mut cache, &tab);
        assert!(cache.items.is_empty());
    }
}
