//! Persistent chunks for wide rows. Only APIs requiring a contiguous &str
//! materialize a full copy. Editing and painting work on the rope directly.
use ropey::Rope;
use std::borrow::Cow;
use std::ops::{Deref, Range};
use std::sync::{Arc, OnceLock};

const CHUNKED: usize = 64 * 1024;

#[derive(Clone, Debug)]
pub enum Row {
    Flat(Arc<str>),
    Wide(Arc<Wide>),
}

#[derive(Debug)]
pub struct Wide {
    rope: Rope,
    flat: OnceLock<String>,
}

impl From<&str> for Row {
    fn from(s: &str) -> Self {
        if s.len() >= CHUNKED {
            Self::chunked(Rope::from_str(s))
        } else {
            Self::Flat(Arc::from(s))
        }
    }
}

impl From<String> for Row {
    fn from(s: String) -> Self {
        Self::from(s.as_str())
    }
}

impl Row {
    pub(super) fn chunked(rope: Rope) -> Self {
        Self::Wide(Arc::new(Wide {
            rope,
            flat: OnceLock::new(),
        }))
    }

    pub fn len(&self) -> usize {
        match self {
            Self::Flat(s) => s.len(),
            Self::Wide(w) => w.rope.len_bytes(),
        }
    }

    pub(super) fn indentation(&self) -> (usize, bool) {
        match self {
            Self::Flat(s) => {
                let rest = s.trim_start_matches(' ');
                (s.len() - rest.len(), rest.starts_with('\t'))
            }
            Self::Wide(w) => {
                let mut chars = w.rope.chars().peekable();
                let mut spaces = 0;
                while chars.next_if_eq(&' ').is_some() {
                    spaces += 1;
                }
                (spaces, chars.next() == Some('\t'))
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn char_count(&self) -> usize {
        match self {
            Self::Flat(s) => s.chars().count(),
            Self::Wide(w) => w.rope.len_chars(),
        }
    }

    pub fn ptr_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Flat(a), Self::Flat(b)) => Arc::ptr_eq(a, b),
            (Self::Wide(a), Self::Wide(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }

    #[cfg(test)]
    pub fn is_chunked_without_copy(&self) -> bool {
        matches!(self, Self::Wide(w) if w.flat.get().is_none())
    }

    pub(super) fn parts(&self, trim: bool) -> impl Iterator<Item = &str> + Clone {
        let (single, chunks) = match self {
            Self::Wide(w) if !trim => (None, Some(w.rope.chunks())),
            _ if trim => (Some(self.trim_end_matches([' ', '\t'])), None),
            _ => (Some(&**self), None),
        };
        single.into_iter().chain(chunks.into_iter().flatten())
    }

    pub fn flat(&self) -> Option<&Arc<str>> {
        match self {
            Self::Flat(s) => Some(s),
            Self::Wide(_) => None,
        }
    }

    // Supply Unicode segmentation with neighbouring chunks only on demand.
    pub(super) fn grapheme(&self, col: usize, forward: bool, snap: bool) -> usize {
        use unicode_segmentation::{GraphemeCursor, GraphemeIncomplete};
        let Self::Wide(w) = self else {
            unreachable!("only chunked rows need a chunk cursor");
        };
        let rope = &w.rope;
        let byte = rope.char_to_byte(col);
        let mut cursor = GraphemeCursor::new(byte, rope.len_bytes(), true);
        let (mut chunk, mut base, _, _) = rope.chunk_at_byte(byte);
        loop {
            let result = if snap {
                cursor
                    .is_boundary(chunk, base)
                    .map(|boundary| boundary.then_some(byte))
            } else if forward {
                cursor.next_boundary(chunk, base)
            } else {
                cursor.prev_boundary(chunk, base)
            };
            match result {
                Ok(Some(offset)) => return rope.byte_to_char(offset),
                Ok(None) if snap => return self.grapheme(col, false, false),
                Ok(None) => return col,
                Err(GraphemeIncomplete::PreContext(end)) => {
                    let (prev, offset, _, _) = rope.chunk_at_byte(end - 1);
                    cursor.provide_context(&prev[..end - offset], offset);
                }
                Err(GraphemeIncomplete::NextChunk) => {
                    (chunk, base, _, _) = rope.chunk_at_byte(base + chunk.len());
                }
                Err(GraphemeIncomplete::PrevChunk) => {
                    (chunk, base, _, _) = rope.chunk_at_byte(base - 1);
                }
                Err(GraphemeIncomplete::InvalidOffset) => unreachable!("cursor outside chunk"),
            }
        }
    }

    pub(super) fn byte_at(&self, col: usize) -> usize {
        match self {
            Self::Flat(s) => super::byte_at_col(s, col),
            Self::Wide(w) => w.rope.char_to_byte(col.min(w.rope.len_chars())),
        }
    }

    pub(super) fn append_to(&self, cols: Range<usize>, dst: &mut String) {
        match self {
            Self::Flat(s) => dst.push_str(&s[self.byte_at(cols.start)..self.byte_at(cols.end)]),
            Self::Wide(w) => {
                let end = cols.end.min(w.rope.len_chars());
                dst.extend(w.rope.slice(cols.start.min(end)..end).chunks());
            }
        }
    }

    pub fn slice(&self, col: usize, count: usize) -> (Range<usize>, Cow<'_, str>) {
        match self {
            Self::Flat(s) => {
                if col == 0 && count >= s.len() {
                    return (0..s.len(), Cow::Borrowed(s));
                }
                let start = super::byte_at_col(s, col);
                let end = start + super::byte_at_col(&s[start..], count);
                (start..end, Cow::Borrowed(&s[start..end]))
            }
            Self::Wide(w) => {
                let start = col.min(w.rope.len_chars());
                let end = start.saturating_add(count).min(w.rope.len_chars());
                let span = w.rope.slice(start..end);
                let byte = w.rope.char_to_byte(start);
                (byte..byte + span.len_bytes(), Cow::from(span))
            }
        }
    }

    // Preserve shared subtrees when a newline splits a wide row or a
    // multi-line deletion joins the surviving ends of two rows.
    pub(super) fn join(
        head: Option<(&Self, usize)>,
        insert: &str,
        tail: Option<(&Self, usize)>,
    ) -> Self {
        if head.is_some_and(|(r, _)| r.flat().is_none())
            || tail.is_some_and(|(r, _)| r.flat().is_none())
        {
            let mut rope = Rope::new();
            if let Some((row, col)) = head {
                rope = row.to_rope();
                rope.split_off(col.min(rope.len_chars()));
            }
            rope.insert(rope.len_chars(), insert);
            if let Some((row, col)) = tail {
                let mut suffix = row.to_rope();
                rope.append(suffix.split_off(col.min(suffix.len_chars())));
            }
            return Self::from_edit(rope);
        }
        let prefix = head.map_or("", |(row, col)| &row[..row.byte_at(col)]);
        let suffix = tail.map_or("", |(row, col)| &row[row.byte_at(col)..]);
        Self::from([prefix, insert, suffix].concat())
    }

    fn to_rope(&self) -> Rope {
        match self {
            Self::Wide(w) => w.rope.clone(),
            Self::Flat(s) => Rope::from_str(s),
        }
    }

    pub(super) fn from_edit(rope: Rope) -> Self {
        if rope.len_bytes() < CHUNKED / 2 {
            Self::from(rope.to_string())
        } else {
            Self::chunked(rope)
        }
    }

    pub(super) fn edit(&self, cols: Range<usize>, insert: &str) -> Option<Self> {
        let Self::Wide(w) = self else { return None };
        let mut rope = w.rope.clone();
        if !cols.is_empty() {
            rope.remove(cols.clone());
        }
        if !insert.is_empty() {
            rope.insert(cols.start, insert);
        }
        Some(Self::from_edit(rope))
    }

    pub(super) fn matches(&self, text: &str) -> bool {
        match self {
            Self::Flat(s) => &**s == text,
            Self::Wide(w) => w.rope == text,
        }
    }
}

impl Deref for Row {
    type Target = str;
    fn deref(&self) -> &str {
        match self {
            Self::Flat(s) => s,
            Self::Wide(w) => w.flat.get_or_init(|| w.rope.to_string()),
        }
    }
}

impl PartialEq for Row {
    fn eq(&self, other: &Self) -> bool {
        self.ptr_eq(other) || **self == **other
    }
}
impl Eq for Row {}

impl std::fmt::Display for Row {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self)
    }
}

impl AsRef<str> for Row {
    fn as_ref(&self) -> &str {
        self
    }
}
