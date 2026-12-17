//! Shared document model for Git patches and local text comparisons.

use std::collections::HashMap;
use std::ops::{Deref, Range};

mod compare;
pub(crate) use compare::files;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Context,
    Added,
    Removed,
    Hunk,
    Meta,
}

pub struct Line {
    pub kind: Kind,
    pub old: Option<usize>,
    pub new: Option<usize>,
    text: Range<usize>,
}

pub struct Row {
    pub old: Option<usize>,
    pub new: Option<usize>,
    pub heading: Option<usize>,
}

pub struct Document {
    text: String,
    right_context: HashMap<usize, String>,
    pub lines: Vec<Line>,
    pub rows: Vec<Row>,
    pub added: usize,
    pub removed: usize,
    pub max_columns: usize,
}

impl Deref for Document {
    type Target = str;
    fn deref(&self) -> &str {
        &self.text
    }
}

impl Document {
    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn parse(text: String) -> Self {
        let mut document = Self {
            text,
            right_context: HashMap::new(),
            lines: Vec::new(),
            rows: Vec::new(),
            added: 0,
            removed: 0,
            max_columns: 0,
        };
        let mut offset = 0;
        let (mut old, mut new) = (1, 1);
        let mut in_hunk = false;
        let mut removed = Vec::new();
        let mut added = Vec::new();
        for raw in document.text.split_inclusive('\n') {
            let line = raw.trim_end_matches(['\n', '\r']);
            let kind = if line.starts_with("diff --git ") {
                in_hunk = false;
                Kind::Meta
            } else if line.starts_with("@@ ") {
                let mut parts = line.split_whitespace().skip(1);
                old = hunk_start(parts.next()).unwrap_or(old);
                new = hunk_start(parts.next()).unwrap_or(new);
                in_hunk = true;
                Kind::Hunk
            } else if !in_hunk
                && (line.starts_with("+++ ")
                    || line.starts_with("--- ")
                    || line.starts_with("diff ")
                    || line.starts_with("index "))
            {
                Kind::Meta
            } else if line.starts_with('+') {
                Kind::Added
            } else if line.starts_with('-') {
                Kind::Removed
            } else if in_hunk && line.starts_with(' ') {
                Kind::Context
            } else {
                Kind::Meta
            };
            if !matches!(kind, Kind::Added | Kind::Removed) {
                align(&mut document.rows, &mut removed, &mut added);
            }
            let prefix = usize::from(matches!(kind, Kind::Added | Kind::Removed | Kind::Context));
            let index = document.lines.len();
            let mut item = Line {
                kind,
                old: None,
                new: None,
                text: offset + prefix..offset + line.len(),
            };
            match kind {
                Kind::Context => {
                    item.old = Some(old);
                    item.new = Some(new);
                    old += 1;
                    new += 1;
                    document.rows.push(Row {
                        old: Some(index),
                        new: Some(index),
                        heading: None,
                    });
                }
                Kind::Added => {
                    item.new = Some(new);
                    new += 1;
                    document.added += 1;
                    added.push(index);
                }
                Kind::Removed => {
                    item.old = Some(old);
                    old += 1;
                    document.removed += 1;
                    removed.push(index);
                }
                _ if kind == Kind::Hunk
                    || !(line.starts_with("diff ")
                        || line.starts_with("index ")
                        || line.starts_with("--- ")
                        || line.starts_with("+++ ")) =>
                {
                    document.rows.push(Row {
                        old: None,
                        new: None,
                        heading: Some(index),
                    });
                }
                _ => {}
            }
            document.max_columns = document.max_columns.max(display_columns(line));
            document.lines.push(item);
            offset += raw.len();
        }
        align(&mut document.rows, &mut removed, &mut added);
        document
    }

    pub fn content(&self, line: usize) -> &str {
        &self.text[self.lines[line].text.clone()]
    }

    pub fn side_content(&self, line: usize, right: bool) -> &str {
        if right {
            if let Some(alternate) = self.right_context.get(&line) {
                return alternate;
            }
        }
        self.content(line)
    }
}

fn display_columns(text: &str) -> usize {
    text.chars()
        .map(|ch| {
            if ch == '\t' {
                4
            } else if ch.is_ascii() {
                1
            } else {
                2
            }
        })
        .sum()
}

fn hunk_start(part: Option<&str>) -> Option<usize> {
    part?.get(1..)?.split(',').next()?.parse().ok()
}

fn align(rows: &mut Vec<Row>, removed: &mut Vec<usize>, added: &mut Vec<usize>) {
    for index in 0..removed.len().max(added.len()) {
        rows.push(Row {
            old: removed.get(index).copied(),
            new: added.get(index).copied(),
            heading: None,
        });
    }
    removed.clear();
    added.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aligns_replacements_and_retains_original_hunk_numbers() {
        let doc = Document::parse("diff --git a/测试 b/测试\n--- a/测试\n+++ b/测试\n@@ -20,3 +30,4 @@ fn 中文\n keep\n-old\n+new\n+extra\n tail\n@@ -50 +61 @@\n-a\n+b\n".into());
        assert_eq!((doc.added, doc.removed), (3, 2));
        let replacements: Vec<_> = doc
            .rows
            .iter()
            .filter(|row| row.old.is_some() && row.new.is_some())
            .collect();
        let replacement = replacements[1];
        assert_eq!(doc.content(replacement.old.unwrap()), "old");
        assert_eq!(doc.content(replacement.new.unwrap()), "new");
        assert_eq!(doc.lines[replacement.old.unwrap()].old, Some(21));
        assert_eq!(doc.lines[replacement.new.unwrap()].new, Some(31));
        let last = replacements.last().unwrap();
        assert_eq!(doc.lines[last.old.unwrap()].old, Some(50));
        assert_eq!(doc.lines[last.new.unwrap()].new, Some(61));
        assert!(doc
            .rows
            .iter()
            .any(|row| row.old.is_none() && row.new.is_some()));
    }

    #[test]
    fn empty_unicode_and_header_like_source_lines_keep_their_content() {
        let doc = Document::parse(
            "@@ -1,2 +1,3 @@\n-\n--- source\n+\n+++ 中文\n+🙂\n\\ No newline at end of file\n"
                .into(),
        );
        assert_eq!(doc.content(2), "-- source");
        assert_eq!(doc.content(4), "++ 中文");
        assert_eq!(doc.content(5), "🙂");
        assert_eq!((doc.added, doc.removed), (3, 2));
        let new_file = Document::parse("+++ 新文件\n+first\n+\n+末行\n".into());
        assert_eq!(new_file.lines[3].new, Some(3));
        let binary = Document::parse("Binary files a/file and b/file differ".into());
        assert_eq!(binary.content(0), "Binary files a/file and b/file differ");
        assert_eq!(binary.lines[0].kind, Kind::Meta);
        let rename = Document::parse("diff --git a/old b/old\n--- a/old\n+++ /dev/null\n@@ -1 +0,0 @@\n-old\ndiff --git a/new b/new\n--- /dev/null\n+++ b/new\n@@ -0,0 +1 @@\n+new\n".into());
        assert_eq!((rename.added, rename.removed), (1, 1));
    }
}
