//! Shared storage for parsed rows and persistent chunks for wide rows.
use ropey::Rope;
use std::borrow::Cow;
use std::ops::{Deref, Range};
use std::sync::{Arc, OnceLock, Weak};

const CHUNKED: usize = 64 * 1024;

#[derive(Clone, Debug)]
pub struct Row {
    storage: Arc<Storage>,
    bytes: Range<u32>,
}

#[derive(Debug)]
enum Storage {
    Text(Box<str>),
    Wide(Wide),
}

pub(crate) struct WeakRow {
    storage: Weak<Storage>,
    bytes: Range<u32>,
}

impl WeakRow {
    pub(crate) fn matches(&self, row: &Row) -> bool {
        self.bytes == row.bytes && self.storage.as_ptr() == Arc::as_ptr(&row.storage)
    }
}

#[derive(Debug)]
struct Wide {
    rope: Rope,
    flat: OnceLock<String>,
}

impl From<&str> for Row {
    fn from(text: &str) -> Self {
        if text.len() >= CHUNKED {
            Self::chunked(Rope::from_str(text))
        } else {
            Self::from_contiguous(text.into())
        }
    }
}

impl From<String> for Row {
    fn from(text: String) -> Self {
        if text.len() >= CHUNKED {
            Self::chunked(Rope::from_str(&text))
        } else {
            Self::from_contiguous(text.into_boxed_str())
        }
    }
}

impl Row {
    pub(super) fn from_contiguous(text: Box<str>) -> Self {
        let end = text.len().try_into().expect("bounded contiguous text block");
        Self {
            storage: Arc::new(Storage::Text(text)),
            bytes: 0..end,
        }
    }

    pub(super) fn subrow(&self, bytes: Range<u32>) -> Self {
        debug_assert!(bytes.end <= self.bytes.end && self.bytes.start == 0);
        Self {
            storage: self.storage.clone(),
            bytes,
        }
    }

    pub(super) fn chunked(rope: Rope) -> Self {
        Self {
            storage: Arc::new(Storage::Wide(Wide {
                rope,
                flat: OnceLock::new(),
            })),
            bytes: 0..0,
        }
    }

    pub fn len(&self) -> usize {
        match self.storage.as_ref() {
            Storage::Text(_) => (self.bytes.end - self.bytes.start) as usize,
            Storage::Wide(w) => w.rope.len_bytes(),
        }
    }

    pub(super) fn indentation(&self) -> (usize, bool) {
        match self.storage.as_ref() {
            Storage::Wide(w) => {
                let mut chars = w.rope.chars().peekable();
                let mut spaces = 0;
                while chars.next_if_eq(&' ').is_some() {
                    spaces += 1;
                }
                (spaces, chars.next() == Some('\t'))
            }
            _ => {
                let rest = self.trim_start_matches(' ');
                (self.len() - rest.len(), rest.starts_with('\t'))
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub(super) fn has_space_prefix(&self, mut count: usize) -> bool {
        for part in self.parts(false) {
            let prefix = count.min(part.len());
            if part.as_bytes()[..prefix].iter().any(|&byte| byte != b' ') {
                return false;
            }
            count -= prefix;
            if count == 0 {
                return true;
            }
        }
        count == 0
    }

    pub fn char_count(&self) -> usize {
        match self.storage.as_ref() {
            Storage::Wide(w) => w.rope.len_chars(),
            _ => self.chars().count(),
        }
    }

    pub fn ptr_eq(&self, other: &Self) -> bool {
        self.bytes == other.bytes && Arc::ptr_eq(&self.storage, &other.storage)
    }

    #[cfg(test)]
    pub(super) fn shares_storage(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.storage, &other.storage)
    }

    #[cfg(test)]
    pub fn is_chunked_without_copy(&self) -> bool {
        matches!(&*self.storage, Storage::Wide(w) if w.flat.get().is_none())
    }

    pub(crate) fn parts(&self, trim: bool) -> impl Iterator<Item = &str> + Clone {
        let (single, chunks) = match self.storage.as_ref() {
            Storage::Wide(w) if !trim => (None, Some(w.rope.chunks())),
            _ if trim => (Some(self.trim_end_matches([' ', '\t'])), None),
            _ => (Some(&**self), None),
        };
        single.into_iter().chain(chunks.into_iter().flatten())
    }

    pub(crate) fn downgrade(&self) -> Option<WeakRow> {
        (!self.is_chunked()).then(|| WeakRow {
            storage: Arc::downgrade(&self.storage),
            bytes: self.bytes.clone(),
        })
    }

    pub(crate) fn is_chunked(&self) -> bool {
        matches!(&*self.storage, Storage::Wide(_))
    }

    pub(crate) fn contiguous<'a>(&'a self, scratch: &'a mut String) -> &'a str {
        match self.storage.as_ref() {
            Storage::Wide(w) => {
                if let Some(text) = w.flat.get() {
                    return text;
                }
                scratch.clear();
                scratch.reserve(w.rope.len_bytes());
                scratch.extend(w.rope.chunks());
                scratch
            }
            _ => self,
        }
    }

    pub(crate) fn followed_by(&self, next: &Self) -> bool {
        next.bytes.start == self.bytes.end + 1 && Arc::ptr_eq(&self.storage, &next.storage)
    }

    pub(crate) fn text_through(&self, last: &Self) -> &str {
        debug_assert!(Arc::ptr_eq(&self.storage, &last.storage));
        let Storage::Text(text) = self.storage.as_ref() else {
            unreachable!("only packed rows can form a contiguous run");
        };
        &text[self.bytes.start as usize..last.bytes.end as usize]
    }

    // Supply Unicode segmentation with neighbouring chunks only on demand.
    pub(super) fn grapheme(&self, col: usize, forward: bool, snap: bool) -> usize {
        use unicode_segmentation::{GraphemeCursor, GraphemeIncomplete};
        let Storage::Wide(w) = self.storage.as_ref() else {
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
        match self.storage.as_ref() {
            Storage::Wide(w) => w.rope.char_to_byte(col.min(w.rope.len_chars())),
            _ => super::byte_at_col(self, col),
        }
    }

    pub(super) fn excerpt(&self, cols: Range<usize>) -> Self {
        match self.storage.as_ref() {
            Storage::Text(_) => {
                let start = self.bytes.start + self.byte_at(cols.start) as u32;
                let end = self.bytes.start + self.byte_at(cols.end) as u32;
                Self {
                    storage: self.storage.clone(),
                    bytes: start..end,
                }
            }
            Storage::Wide(w) => {
                let mut rope = w.rope.clone();
                rope.split_off(cols.end.min(rope.len_chars()));
                Self::from_edit(rope.split_off(cols.start))
            }
        }
    }

    pub(super) fn append_to(&self, cols: Range<usize>, dst: &mut String) {
        match self.storage.as_ref() {
            Storage::Wide(w) => {
                let end = cols.end.min(w.rope.len_chars());
                dst.extend(w.rope.slice(cols.start.min(end)..end).chunks());
            }
            _ => dst.push_str(&self[self.byte_at(cols.start)..self.byte_at(cols.end)]),
        }
    }

    pub fn slice(&self, col: usize, count: usize) -> (Range<usize>, Cow<'_, str>) {
        match self.storage.as_ref() {
            Storage::Wide(w) => {
                let start = col.min(w.rope.len_chars());
                let end = start.saturating_add(count).min(w.rope.len_chars());
                let span = w.rope.slice(start..end);
                let byte = w.rope.char_to_byte(start);
                (byte..byte + span.len_bytes(), Cow::from(span))
            }
            _ => {
                let text: &str = self;
                if col == 0 && count >= text.len() {
                    return (0..text.len(), Cow::Borrowed(text));
                }
                let start = super::byte_at_col(text, col);
                let end = start + super::byte_at_col(&text[start..], count);
                (start..end, Cow::Borrowed(&text[start..end]))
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
        if head.is_some_and(|(r, _)| r.is_chunked())
            || tail.is_some_and(|(r, _)| r.is_chunked())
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
        match self.storage.as_ref() {
            Storage::Wide(w) => w.rope.clone(),
            _ => Rope::from_str(self),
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
        let Storage::Wide(w) = self.storage.as_ref() else { return None };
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
        match self.storage.as_ref() {
            Storage::Wide(w) => w.rope == text,
            _ => &**self == text,
        }
    }
}

impl Deref for Row {
    type Target = str;
    fn deref(&self) -> &str {
        match self.storage.as_ref() {
            Storage::Text(text) => &text[self.bytes.start as usize..self.bytes.end as usize],
            Storage::Wide(w) => w.flat.get_or_init(|| w.rope.to_string()),
        }
    }
}

impl PartialEq for Row {
    fn eq(&self, other: &Self) -> bool {
        self.ptr_eq(other)
            || match (self.storage.as_ref(), other.storage.as_ref()) {
                (Storage::Wide(a), Storage::Wide(b)) => a.rope == b.rope,
                (Storage::Wide(wide), _) => wide.rope == &**other,
                (_, Storage::Wide(wide)) => wide.rope == &**self,
                _ => **self == **other,
            }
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
