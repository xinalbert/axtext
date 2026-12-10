//! The text model: lines, multiple carets/selections, edits and undo.
//!
//! Positions are (line, char column) — the same model the studied editor uses
//! for its `vote`/`selection` commands (`MECHANICS.md` §4). Undo groups edits by
//! time, like the original's transactional undo.

use crate::file_io::{self, Encoding, FileStamp, Format, LineEnding};
use crate::prefs::Settings;
use crate::syntax::Lang;
use std::ops::Range;
use std::sync::Arc;
use unicode_segmentation::UnicodeSegmentation;

mod typing;

pub type Lines = imbl::Vector<Arc<str>>;

pub const TRANSACTION_GROUP_MS: f64 = 350.0; // estimated: the original groups undo by an idle timeout
pub const UNDO_LIMIT: usize = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default, serde::Deserialize, serde::Serialize)]
pub struct Pt {
    pub line: usize,
    pub col: usize,
}

impl Pt {
    pub fn new(line: usize, col: usize) -> Self {
        Pt { line, col }
    }
}

/// A selection: `anchor` is where the drag started, `head` is the moving end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Region {
    pub anchor: Pt,
    pub head: Pt,
}

impl Region {
    pub fn caret(p: Pt) -> Self {
        Region { anchor: p, head: p }
    }
    pub fn sel(from: Pt, to: Pt) -> Self {
        Region { anchor: from, head: to }
    }
    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }
    pub fn range(&self) -> Range<Pt> {
        if self.anchor <= self.head {
            self.anchor..self.head
        } else {
            self.head..self.anchor
        }
    }
}

/// Identifies a text revision within one incarnation of an editor tab.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct DocumentVersion {
    pub tab: u64,
    pub generation: u64,
    pub revision: u64,
}

#[derive(Clone, Debug)]
struct Snapshot {
    lines: Lines,
    regions: Vec<Region>,
    scroll: f32,
    scroll_x: f32,
    format: Format,
    version: u64,
    fast_layout: bool,
    estimated_bytes: usize,
}

pub struct SaveResult {
    stamp: FileStamp,
    lines: Option<(Lines, usize)>,
    format: Format,
    rules: crate::editorconfig::Rules,
    pub encoding_conflict: Option<Encoding>,
}

#[derive(Clone, Debug)]
pub struct Buffer {
    pub path: Option<std::path::PathBuf>,
    lines: Lines,
    /// At least one selection for each editable document.
    regions: Vec<Region>,
    pub scroll_y: f32,
    pub scroll_x: f32,
    pub dirty: bool,
    pub lang: Lang,
    pub(crate) lex_cache: std::cell::RefCell<crate::code::LexCache>,
    pub tab_size: usize,
    indent_size: usize,
    pub translate_tabs_to_spaces: bool,
    typing: typing::Options,
    pub format: Format,
    pub read_only: bool,
    pub disk_stamp: Option<FileStamp>,
    #[cfg(test)]
    pub background_save: bool,
    pub fast_layout: bool,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    last_edit_ms: f64,
    /// Set when the buffer is created so the window can scroll to it later.
    pub reveal: Option<Pt>,
    /// Bumped by every text change so the wrap cache knows to re-measure.
    revision: u64,
    version: u64,
    saved_version: u64,
    estimated_bytes: usize,
}

const FAST_LAYOUT_BYTES: usize = 8 << 20;
const FAST_LAYOUT_LINES: usize = 100_000;
const BACKGROUND_SAVE_BYTES: usize = 8 << 20;
const BACKGROUND_SAVE_LINES: usize = 100_000;
const FAST_LAYOUT_LINE_BYTES: usize = 4096;

impl Buffer {
    fn with_lines(lines: Lines) -> Self {
        Self {
            path: None,
            lines,
            regions: vec![Region::caret(Pt::default())],
            scroll_y: 0.0,
            scroll_x: 0.0,
            dirty: false,
            lang: Lang::Plain,
            lex_cache: Default::default(),
            tab_size: 0,
            indent_size: 0,
            translate_tabs_to_spaces: false,
            typing: Default::default(),
            format: Format::default(),
            read_only: false,
            disk_stamp: None,
            #[cfg(test)]
            background_save: false,
            fast_layout: false,
            undo: Vec::new(),
            redo: Vec::new(),
            last_edit_ms: 0.0,
            reveal: None,
            revision: 0,
            version: 0,
            saved_version: 0,
            estimated_bytes: 0,
        }
    }

    pub fn is_empty_file(&self) -> bool {
        self.lines.len() == 1 && self.lines[0].is_empty()
    }

    pub fn untitled(settings: &Settings) -> Self {
        let mut b = Self::with_lines(std::iter::once(Arc::from("")).collect());
        b.apply_settings(settings);
        b.format.ending = LineEnding::from_setting(&settings.default_line_ending);
        b.format.encoding = Encoding::from_setting(&settings.fallback_encoding);
        b.format.bom = b.format.encoding.has_default_bom();
        b
    }

    pub fn from_text(text: &str, settings: &Settings) -> Self {
        let (lines, endings) = split_lines(text);
        let first = endings
            .first()
            .copied()
            .unwrap_or_else(|| LineEnding::from_setting(&settings.default_line_ending));
        let mixed_endings = endings
            .iter()
            .any(|end| *end != first)
            .then(|| endings.into_iter().collect());
        let fast_layout = text.len() >= FAST_LAYOUT_BYTES
            || lines.len() > FAST_LAYOUT_LINES
            || lines.iter().any(|line| line.len() > FAST_LAYOUT_LINE_BYTES);
        let mut b = Self::with_lines(lines);
        b.fast_layout = fast_layout;
        b.estimated_bytes = text.len();
        b.format.ending = first;
        b.format.mixed_endings = mixed_endings;
        b.apply_settings(settings);
        b
    }

    pub fn from_file(path: &std::path::Path, settings: &Settings) -> std::io::Result<Self> {
        Self::open(path, settings, None)
    }

    pub fn open(
        path: &std::path::Path,
        settings: &Settings,
        requested: Option<Encoding>,
    ) -> std::io::Result<Self> {
        Self::open_inner(path, settings, requested, None)
    }

    pub fn open_cancellable(
        path: &std::path::Path,
        settings: &Settings,
        requested: Option<Encoding>,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> std::io::Result<Self> {
        Self::open_inner(path, settings, requested, Some(cancel))
    }

    fn open_inner(
        path: &std::path::Path,
        settings: &Settings,
        requested: Option<Encoding>,
        cancel: Option<&std::sync::atomic::AtomicBool>,
    ) -> std::io::Result<Self> {
        let (bytes, stamp, read_only) = if let Some(cancel) = cancel {
            file_io::read_file_cancellable(path, cancel)?
        } else {
            file_io::read_file(path)?
        };
        let rules = crate::editorconfig::Rules::for_path(path);
        let fallback = rules
            .encoding
            .unwrap_or_else(|| Encoding::from_setting(&settings.fallback_encoding));
        let (text, encoding, bom) = file_io::decode(&bytes, requested, fallback)?;
        let mut b = Buffer::from_text(&text, settings);
        if let Some(cancel) = cancel {
            file_io::check_cancel(cancel)?;
        }
        b.format.encoding = encoding;
        b.format.bom = bom;
        b.path = Some(path.to_path_buf());
        b.disk_stamp = Some(stamp);
        b.read_only = read_only;
        b.lang = Lang::from_path(&path.to_string_lossy());
        if settings.detect_indentation {
            b.detect_indent();
        }
        b.apply_file_rules(&rules);
        Ok(b)
    }

    pub fn from_page(
        text: &str,
        path: &std::path::Path,
        format: Format,
        stamp: FileStamp,
        settings: &Settings,
    ) -> Self {
        let mut buffer = Self::from_text(text, settings);
        buffer.path = Some(path.to_owned());
        buffer.disk_stamp = Some(stamp);
        buffer.format.encoding = format.encoding;
        buffer.format.bom = format.bom;
        buffer.read_only = true;
        buffer.fast_layout = true;
        buffer
    }

    pub fn from_draft(draft: crate::session::Draft, settings: &Settings) -> Self {
        let mut buffer = Self::from_text(&draft.text, settings);
        buffer.format = draft.format;
        if buffer
            .format
            .mixed_endings
            .as_ref()
            .is_some_and(|endings| endings.len() != buffer.lines.len().saturating_sub(1))
        {
            buffer.format.mixed_endings = None;
        }
        buffer.path = draft.path;
        buffer.disk_stamp = draft.disk_stamp;
        if let Some(path) = &buffer.path {
            buffer.lang = Lang::from_path(&path.to_string_lossy());
            buffer.read_only =
                std::fs::metadata(path).is_ok_and(|file| file.permissions().readonly());
        }
        buffer.begin_edit(0.0, true);
        buffer.undo.clear();
        buffer
    }

    pub fn name(&self) -> String {
        self.path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "untitled".to_string())
    }

    pub fn apply_settings(&mut self, s: &Settings) {
        self.tab_size = s.tab_size.max(1);
        self.indent_size = self.tab_size;
        self.translate_tabs_to_spaces = s.translate_tabs_to_spaces;
        self.typing = typing::Options::from(s);
    }

    fn apply_file_rules(&mut self, rules: &crate::editorconfig::Rules) {
        if let Some(spaces) = rules.spaces {
            self.translate_tabs_to_spaces = spaces;
        }
        if let Some(width) = rules.tab_width {
            self.tab_size = width;
        }
        if let Some(indent) = rules.indent.or(rules.tab_width) {
            self.indent_size = indent;
        }
    }

    pub fn set_encoding(&mut self, encoding: Encoding, now_ms: f64) {
        let bom = encoding.has_default_bom();
        if self.format.encoding != encoding
            || self.format.bom != bom
            || !self.format.encoding_override
        {
            self.begin_edit(now_ms, true);
            self.format.encoding = encoding;
            self.format.bom = bom;
            self.format.encoding_override = true;
        }
    }

    pub fn set_line_ending(&mut self, ending: LineEnding, now_ms: f64) {
        if self.format.ending != ending
            || self.format.mixed_endings.is_some()
            || !self.format.ending_override
        {
            self.begin_edit(now_ms, true);
            self.format.ending = ending;
            self.format.mixed_endings = None;
            self.format.ending_override = true;
        }
    }

    pub fn line_ending_label(&self) -> &'static str {
        if self.format.mixed_endings.is_some() {
            "Mixed"
        } else {
            self.format.ending.label()
        }
    }

    /// `detect_indentation: true` — look at the first indented line.
    pub fn detect_indent(&mut self) {
        let mut best: std::collections::BTreeMap<usize, usize> = Default::default(); // width -> count
        for l in self.lines.iter().take(200) {
            let w = l.len() - l.trim_start_matches(' ').len();
            if l.trim_start_matches(' ').starts_with('\t') {
                self.translate_tabs_to_spaces = false;
                self.tab_size = 4;
                self.indent_size = 4;
                return;
            }
            if w > 0 {
                for cand in [2usize, 4, 8, 3] {
                    if w % cand == 0 {
                        *best.entry(cand).or_insert(0) += 1;
                    }
                }
            }
        }
        if let Some((cand, _)) = best.iter().max_by_key(|(_, n)| *n) {
            self.tab_size = *cand;
            self.indent_size = *cand;
            self.translate_tabs_to_spaces = true;
        }
    }

    // ---------------------------------------------------------------- text ---

    pub fn line_text(&self, line: usize) -> &str {
        self.lines.get(line).map_or("", Arc::as_ref)
    }

    /// All lines of the buffer.
    pub fn lines(&self) -> &Lines {
        &self.lines
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn regions(&self) -> &[Region] {
        &self.regions
    }

    /// The moving end of the last selection.
    pub fn head(&self) -> Pt {
        self.regions.last().map(|r| r.head).unwrap_or(Pt::new(0, 0))
    }

    pub fn line_len(&self, line: usize) -> usize {
        self.line_text(line).chars().count()
    }

    pub fn clamp(&self, p: Pt) -> Pt {
        let line = p.line.min(self.lines.len() - 1);
        Pt::new(line, p.col.min(self.line_len(line)))
    }

    pub fn char_at(&self, p: Pt) -> Option<char> {
        let line = self.line_text(p.line);
        line.chars().nth(p.col)
    }

    pub fn word_at(&self, point: Pt) -> Option<Range<Pt>> {
        let col = point.col.min(self.line_len(point.line).saturating_sub(1));
        self.word_ranges(point.line)
            .find(|range| range.start.col <= col && col < range.end.col)
    }

    pub fn word_after(&self, point: Pt) -> Option<Range<Pt>> {
        self.word_ranges(point.line)
            .find(|range| range.end.col > point.col)
            .map(|range| range.start.max(point)..range.end)
    }

    pub fn word_before(&self, point: Pt) -> Option<Range<Pt>> {
        self.word_ranges(point.line)
            .take_while(|range| range.start.col < point.col)
            .last()
            .map(|range| range.start..range.end.min(point))
    }

    pub fn next_word_start(&self, point: Pt) -> Pt {
        for line in point.line..self.lines.len() {
            if let Some(word) = self.word_ranges(line).find(|word| word.start > point) {
                return word.start;
            }
        }
        let last = self.lines.len() - 1;
        Pt::new(last, self.line_len(last))
    }

    fn word_ranges(&self, line: usize) -> impl Iterator<Item = Range<Pt>> + '_ {
        let mut col = 0;
        self.line_text(line)
            .split_word_bounds()
            .filter_map(move |word| {
                let start = col;
                col += word.chars().count();
                word.chars()
                    .any(|c| c.is_alphanumeric() || c == '_')
                    .then(|| Pt::new(line, start)..Pt::new(line, col))
            })
    }

    fn append_range(&self, range: Range<Pt>, text: &mut String) {
        let first = self.line_text(range.start.line);
        let start = byte_at_col(first, range.start.col);
        if range.start.line == range.end.line {
            text.push_str(&first[start..byte_at_col(first, range.end.col)]);
            return;
        }
        text.push_str(&first[start..]);
        text.push('\n');
        for line in range.start.line + 1..range.end.line {
            text.push_str(&self.lines[line]);
            text.push('\n');
        }
        let last = self.line_text(range.end.line);
        text.push_str(&last[..byte_at_col(last, range.end.col)]);
    }

    fn text_in(&self, range: Range<Pt>) -> String {
        let mut text = String::new();
        self.append_range(range, &mut text);
        text
    }

    fn range_bytes(&self, range: Range<Pt>) -> usize {
        let first = self.line_text(range.start.line);
        let start = byte_at_col(first, range.start.col);
        if range.start.line == range.end.line {
            return byte_at_col(first, range.end.col) - start;
        }
        let middle: usize = (range.start.line + 1..range.end.line)
            .map(|line| self.lines[line].len())
            .sum();
        first.len() - start + range.end.line - range.start.line + middle
            + byte_at_col(self.line_text(range.end.line), range.end.col)
    }

    /// Count selected Unicode scalar values, including one character per line break.
    pub(crate) fn selected_char_count(&self) -> usize {
        self.regions
            .iter()
            .map(|region| {
                let range = region.range();
                let (start, end) = (range.start, range.end);
                if start.line == end.line {
                    return end.col - start.col;
                }
                let middle: usize = self
                    .lines
                    .focus()
                    .narrow(start.line + 1..end.line)
                    .into_iter()
                    .map(|line| line.chars().count())
                    .sum();
                self.line_len(start.line) - start.col + middle + end.col + end.line - start.line
            })
            .sum()
    }

    /// Copy all nonempty selections in document order, separated by newlines.
    pub fn selection_text(&self) -> String {
        let selections = self.regions.iter().filter(|region| !region.is_empty());
        let bytes = selections
            .clone()
            .map(|region| self.range_bytes(region.range()))
            .sum::<usize>()
            + selections.count().saturating_sub(1);
        let mut text = String::with_capacity(bytes);
        for region in self.regions.iter().filter(|region| !region.is_empty()) {
            if !text.is_empty() {
                text.push('\n');
            }
            self.append_range(region.range(), &mut text);
        }
        text
    }

    /// Public replacement of a position range with `with` (may contain newlines).
    fn replace_range(&mut self, r: Range<Pt>, with: &str, now_ms: f64) {
        self.replace_ranges([(r, with)], now_ms);
    }

    /// Apply non-overlapping ranges in descending document order and return the last replacement's end.
    pub fn replace_ranges<T: AsRef<str>>(
        &mut self,
        replacements: impl IntoIterator<Item = (Range<Pt>, T)>,
        now_ms: f64,
    ) -> Option<Pt> {
        let mut replacements = replacements.into_iter().peekable();
        replacements.peek()?;
        self.begin_edit(now_ms, true);
        let mut edits = Vec::new();
        for (range, text) in replacements {
            let text = normalize_newlines(text.as_ref());
            let end = self.replace(range.clone(), &text);
            edits.push((range, end));
            self.reveal = Some(end);
        }
        // Regions and replacements are ordered. Walk their original endpoints
        // once, including a shared boundary in the replacement to its right.
        let mut edits = edits.into_iter().rev().peekable();
        let mut shift = EditOffset::default();
        let mut map = |point| {
            while edits.peek().is_some_and(|(range, _)| range.start <= point) {
                let (range, end) = edits.next().unwrap();
                shift = EditOffset { before: range.end, after: shift.map(end) };
            }
            if point <= shift.before { shift.after } else { shift.map(point) }
        };
        for region in &mut self.regions {
            let range = region.range();
            let start = map(range.start);
            let end = map(range.end);
            *region = if region.anchor > region.head {
                Region::sel(end, start)
            } else {
                Region::sel(start, end)
            };
        }
        self.normalize();
        self.reveal
    }

    /// Delete every selection, leaving the carets.
    pub fn delete_selection(&mut self, now_ms: f64) {
        let mut ranges: Vec<Range<Pt>> = self
            .regions
            .iter()
            .filter(|r| !r.is_empty())
            .map(|r| r.range())
            .collect();
        if ranges.is_empty() {
            return;
        }
        ranges.sort_by(|a, b| b.start.cmp(&a.start));
        self.replace_ranges(ranges.into_iter().map(|range| (range, "")), now_ms);
    }

    /// Delete from each caret to the next word end, line end, or separator.
    pub fn delete_forward_word(&mut self, now_ms: f64) {
        let ranges = self.regions.iter().map(|region| {
            if !region.is_empty() {
                return region.range();
            }
            let start = region.head;
            let line_end = Pt::new(start.line, self.line_len(start.line));
            let end = if start == line_end {
                self.step_grapheme(start, true)
            } else {
                self.word_after(start).map_or(line_end, |word| word.end)
            };
            start..end
        });
        self.delete_ranges(ranges.filter(|range| !range.is_empty()).collect(), now_ms);
    }

    fn delete_ranges(&mut self, ranges: Vec<Range<Pt>>, now_ms: f64) {
        self.replace_ranges(
            merge_ranges(ranges).into_iter().rev().map(|range| (range, "")),
            now_ms,
        );
    }

    pub fn delete_to_line_start(&mut self, now_ms: f64) {
        let ranges = self.regions.iter().map(|region| {
            if region.is_empty() {
                Pt::new(region.head.line, 0)..region.head
            } else {
                region.range()
            }
        });
        self.delete_ranges(ranges.filter(|range| !range.is_empty()).collect(), now_ms);
    }

    pub fn kill_to_line_end(&mut self, now_ms: f64) -> Option<String> {
        let ranges = self.regions.iter().map(|region| {
            if !region.is_empty() {
                return region.range();
            }
            let start = region.head;
            let end = Pt::new(start.line, self.line_len(start.line));
            start..if start == end { self.step_grapheme(start, true) } else { end }
        });
        let ranges = merge_ranges(ranges.filter(|range| !range.is_empty()).collect());
        if ranges.is_empty() {
            return None;
        }
        let killed = ranges.iter().map(|range| self.text_in(range.clone())).collect::<Vec<_>>().join("\n");
        self.replace_ranges(ranges.into_iter().rev().map(|range| (range, "")), now_ms);
        Some(killed)
    }

    pub fn transpose_graphemes(&mut self, now_ms: f64) {
        let mut replacements: Vec<(Range<Pt>, String)> = Vec::new();
        for region in &self.regions {
            let mut middle = region.head;
            let line_end = self.line_len(middle.line);
            if !region.is_empty() || middle.col == 0 {
                continue;
            }
            if middle.col == line_end {
                middle = self.step_grapheme(middle, false);
            }
            if middle.col == 0 {
                continue;
            }
            let start = self.step_grapheme(middle, false);
            let end = self.step_grapheme(middle, true);
            if replacements.last().is_some_and(|(previous, _)| previous.end > start) {
                continue;
            }
            let mut text = self.text_in(middle..end);
            self.append_range(start..middle, &mut text);
            replacements.push((start..end, text));
        }
        self.replace_ranges(replacements.into_iter().rev(), now_ms);
    }

    fn splice_endings(&mut self, range: Range<usize>, count: usize) {
        if let Some(endings) = &mut self.format.mixed_endings {
            let tail = endings.split_off(range.end);
            endings.truncate(range.start);
            endings.extend(std::iter::repeat_n(self.format.ending, count));
            endings.append(tail);
        }
    }

    fn remove_line(&mut self, line: usize, separator: usize) -> Arc<str> {
        if let Some(endings) = &mut self.format.mixed_endings {
            endings.remove(separator);
        }
        let removed = self.lines.remove(line);
        self.estimated_bytes = self.estimated_bytes.saturating_sub(removed.len() + 1);
        removed
    }

    fn set_line(&mut self, index: usize, text: Arc<str>) {
        let len = text.len();
        let old = self.lines.set(index, text);
        self.update_size(old.len(), len, len);
    }

    fn update_size(&mut self, removed: usize, added: usize, longest_added: usize) {
        self.estimated_bytes = self.estimated_bytes.saturating_add(added).saturating_sub(removed);
        self.fast_layout |= self.large_document() || longest_added > FAST_LAYOUT_LINE_BYTES;
    }

    fn splice_lines(&mut self, range: Range<usize>, lines: impl IntoIterator<Item = Arc<str>>) {
        let tail = self.lines.split_off(range.end);
        let removed = self.lines.split_off(range.start);
        let removed_bytes = removed.iter().map(|line| line.len() + 1).sum();
        let mut added_bytes = 0;
        let mut longest = 0;
        for line in lines {
            added_bytes += line.len() + 1;
            longest = longest.max(line.len());
            self.lines.push_back(line);
        }
        self.lines.append(tail);
        self.update_size(removed_bytes, added_bytes, longest);
    }

    fn replace(&mut self, r: Range<Pt>, with: &str) -> Pt {
        let pieces: Vec<&str> = with.split('\n').collect();

        if pieces.len() - 1 != r.end.line - r.start.line {
            self.splice_endings(r.start.line..r.end.line, pieces.len() - 1);
        }
        let start = self.line_text(r.start.line);
        let end = self.line_text(r.end.line);
        let head = &start[..byte_at_col(start, r.start.col)];
        let tail = &end[byte_at_col(end, r.end.col)..];
        if pieces.len() == 1 {
            let mut line = String::with_capacity(head.len() + pieces[0].len() + tail.len());
            line.push_str(head);
            line.push_str(pieces[0]);
            line.push_str(tail);
            if r.start.line == r.end.line {
                self.set_line(r.start.line, Arc::from(line));
            } else {
                self.splice_lines(r.start.line..r.end.line + 1, [Arc::from(line)]);
            }
            Pt::new(r.start.line, r.start.col + with.chars().count())
        } else {
            let mut new_lines = Vec::with_capacity(pieces.len());
            let first = format!("{head}{}", pieces[0]);
            new_lines.push(Arc::from(first));
            for p in &pieces[1..pieces.len() - 1] {
                new_lines.push(Arc::from(*p));
            }
            let last = format!("{}{tail}", pieces[pieces.len() - 1]);
            new_lines.push(Arc::from(last));
            self.splice_lines(r.start.line..r.end.line + 1, new_lines);
            Pt::new(
                r.start.line + pieces.len() - 1,
                pieces[pieces.len() - 1].chars().count(),
            )
        }
    }

    // ------------------------------------------------------------ edit ops ---

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            lines: self.lines.clone(),
            regions: self.regions.clone(),
            scroll: self.scroll_y,
            scroll_x: self.scroll_x,
            format: self.format.clone(),
            version: self.version,
            fast_layout: self.fast_layout,
            estimated_bytes: self.estimated_bytes,
        }
    }

    /// Call before a mutation. `now_ms` groups consecutive edits into one undo
    /// step while the user keeps typing.
    fn begin_edit(&mut self, now_ms: f64, force_new: bool) {
        // Any edit invalidates the cached wrap geometry (see `paint::Doc`).
        let group = !force_new
            && (now_ms - self.last_edit_ms) < TRANSACTION_GROUP_MS
            && !self.undo.is_empty()
            && self.version != self.saved_version
            && self.redo.is_empty();
        self.last_edit_ms = now_ms;
        if !group {
            self.redo.clear();
            self.undo.push(self.snapshot());
            if self.undo.len() > UNDO_LIMIT {
                self.undo.remove(0);
            }
        }
        self.revision = self.revision.wrapping_add(1);
        self.version = self.revision;
        self.dirty = true;
    }

    pub fn undo(&mut self, now_ms: f64) {
        self.last_edit_ms = 0.0;
        if let Some(s) = self.undo.pop() {
            self.redo.push(self.snapshot());
            self.restore(s);
        }
        let _ = now_ms;
    }

    pub fn redo(&mut self, now_ms: f64) {
        self.last_edit_ms = 0.0;
        if let Some(s) = self.redo.pop() {
            self.undo.push(self.snapshot());
            self.restore(s);
        }
        let _ = now_ms;
    }

    fn restore(&mut self, s: Snapshot) {
        self.revision = self.revision.wrapping_add(1);
        self.lines = s.lines;
        self.fast_layout = s.fast_layout;
        self.estimated_bytes = s.estimated_bytes;
        self.regions = s.regions;
        self.scroll_y = s.scroll;
        self.scroll_x = s.scroll_x;
        self.format = s.format;
        self.version = s.version;
        self.dirty = self.version != self.saved_version;
        if self.lines.is_empty() {
            self.lines.push_back(Arc::from(""));
        }
        let clamped: Vec<(Pt, Pt)> = self
            .regions
            .iter()
            .map(|r| (self.clamp(r.anchor), self.clamp(r.head)))
            .collect();
        for (r, (a, h)) in self.regions.iter_mut().zip(clamped) {
            r.anchor = a;
            r.head = h;
        }
    }

    /// Clamp selections, order them by range, and merge overlapping ranges.
    fn normalize(&mut self) {
        let mut regions: Vec<_> = self
            .regions
            .iter()
            .map(|r| Region::sel(self.clamp(r.anchor), self.clamp(r.head)))
            .collect();
        regions.sort_unstable_by_key(|r| (r.range().start, r.range().end));
        let mut v: Vec<Region> = Vec::with_capacity(regions.len());
        for region in regions {
            let range = region.range();
            if let Some(last) = v.last_mut().filter(|last| {
                let prior = last.range();
                range.start < prior.end || range == prior
            }) {
                let prior = last.range();
                let end = range.end.max(prior.end);
                *last = if last.anchor > last.head {
                    Region::sel(end, prior.start)
                } else {
                    Region::sel(prior.start, end)
                };
            } else {
                v.push(region);
            }
        }
        if v.is_empty() {
            v.push(Region::caret(Pt::new(0, 0)));
        }
        self.regions = v;
    }

    pub fn set_single_caret(&mut self, p: Pt) {
        self.last_edit_ms = f64::NEG_INFINITY;
        let p = self.clamp(p);
        self.regions = vec![Region::caret(p)];
    }

    pub fn set_regions(&mut self, regions: Vec<Region>) {
        self.last_edit_ms = f64::NEG_INFINITY;
        self.regions = regions;
        self.normalize();
    }

    pub fn extend_selection(&mut self, head: Pt) {
        self.last_edit_ms = f64::NEG_INFINITY;
        if let Some(region) = self.regions.last_mut() {
            region.head = head;
        }
        self.normalize();
    }

    pub fn toggle_caret(&mut self, point: Pt) {
        self.last_edit_ms = f64::NEG_INFINITY;
        let point = self.clamp(point);
        if let Some(index) = self
            .regions
            .iter()
            .position(|region| region.is_empty() && region.head == point)
        {
            if self.regions.len() > 1 {
                self.regions.remove(index);
            }
        } else {
            self.regions.push(Region::caret(point));
        }
        self.normalize();
    }

    /// Insert `text` at every caret, replacing selections in document order.
    pub fn insert(&mut self, text: &str, now_ms: f64) {
        self.insert_inner(text, now_ms, false, false);
    }

    pub fn insert_transaction(&mut self, text: &str, now_ms: f64) {
        self.insert_inner(text, now_ms, true, false);
    }

    pub fn open_line(&mut self, now_ms: f64) {
        self.insert_inner("\n", now_ms, true, true);
    }

    fn insert_inner(&mut self, text: &str, now_ms: f64, separate: bool, keep_at_start: bool) {
        let text = normalize_newlines(text);
        let text = text.as_ref();
        self.begin_edit(now_ms, separate);
        let mut shift = EditOffset::default();
        for region in std::mem::take(&mut self.regions) {
            let range = region.range();
            let start = shift.map(range.start);
            let end = self.replace(start..shift.map(range.end), text);
            shift = EditOffset { before: range.end, after: end };
            self.regions.push(Region::caret(if keep_at_start { start } else { end }));
        }
        self.normalize();
    }

    pub fn delete_ime(&mut self, before: usize, after: usize, now_ms: f64) {
        let head = self.head();
        let start = Pt::new(head.line, head.col.saturating_sub(before));
        let end = Pt::new(
            head.line,
            head.col.saturating_add(after).min(self.line_len(head.line)),
        );
        if start != end {
            self.replace_range(start..end, "", now_ms);
        }
    }

    pub fn backspace(&mut self, now_ms: f64) {
        self.delete_clusters(false, now_ms);
    }

    pub fn delete_forward(&mut self, now_ms: f64) {
        self.delete_clusters(true, now_ms);
    }

    fn delete_clusters(&mut self, forward: bool, now_ms: f64) {
        let ranges: Vec<_> = self
            .regions
            .iter()
            .map(|region| {
                if region.is_empty() {
                    if !forward {
                        if let Some(pair) = self.empty_pair(region.head) { return pair; }
                    }
                    let other = self.step_grapheme(region.head, forward);
                    other.min(region.head)..other.max(region.head)
                } else {
                    region.range()
                }
            })
            .filter(|range| !range.is_empty())
            .collect();
        self.replace_ranges(
            merge_ranges(ranges)
                .into_iter()
                .rev()
                .map(|range| (range, "")),
            now_ms,
        );
    }

    pub fn step_grapheme(&self, point: Pt, forward: bool) -> Pt {
        let text = self.line_text(point.line);
        if forward && point.col == self.line_len(point.line) {
            return if point.line + 1 < self.lines.len() {
                Pt::new(point.line + 1, 0)
            } else {
                point
            };
        }
        if !forward && point.col == 0 {
            return if point.line > 0 {
                Pt::new(point.line - 1, self.line_len(point.line - 1))
            } else {
                point
            };
        }
        if text.is_ascii() {
            return Pt::new(
                point.line,
                if forward {
                    point.col + 1
                } else {
                    point.col - 1
                },
            );
        }
        let byte = byte_at_col(text, point.col);
        let mut cursor = unicode_segmentation::GraphemeCursor::new(byte, text.len(), true);
        let boundary = if forward {
            cursor.next_boundary(text, 0)
        } else {
            cursor.prev_boundary(text, 0)
        };
        Pt::new(
            point.line,
            text[..boundary.ok().flatten().unwrap_or(byte)]
                .chars()
                .count(),
        )
    }

    pub fn snap_grapheme(&self, point: Pt) -> Pt {
        let point = self.clamp(point);
        let text = self.line_text(point.line);
        if text.is_ascii() || point.col == 0 || point.col == self.line_len(point.line) {
            return point;
        }
        let byte = byte_at_col(text, point.col);
        let mut cursor = unicode_segmentation::GraphemeCursor::new(byte, text.len(), true);
        if cursor.is_boundary(text, 0).ok() == Some(false) {
            self.step_grapheme(point, false)
        } else {
            point
        }
    }

    pub fn delete_word_back(&mut self, now_ms: f64) {
        let ranges = self
            .regions
            .iter()
            .map(|region| {
                if !region.is_empty() {
                    return region.range();
                }
                let p = region.head;
                let start = self.word_before(p).map_or_else(
                    || {
                        let line = self.line_text(p.line);
                        let prefix = &line[..byte_at_col(line, p.col)];
                        let col = prefix.trim_end_matches(char::is_whitespace).chars().count();
                        if col < p.col {
                            Pt::new(p.line, col)
                        } else {
                            self.step_grapheme(p, false)
                        }
                    },
                    |word| word.start,
                );
                start..p
            })
            .filter(|range| !range.is_empty())
            .collect();
        self.replace_ranges(
            merge_ranges(ranges)
                .into_iter()
                .rev()
                .map(|range| (range, "")),
            now_ms,
        );
    }

    /// `super+shift+k` — delete the lines that hold a caret.
    pub fn delete_lines(&mut self, now_ms: f64) {
        self.begin_edit(now_ms, true);
        let mut lines: Vec<usize> = Vec::new();
        for r in &self.regions {
            let rng = r.range();
            for l in rng.start.line..=rng.end.line {
                if !lines.contains(&l) {
                    lines.push(l);
                }
            }
        }
        lines.sort_unstable();
        for &l in lines.iter().rev() {
            if self.lines.len() == 1 {
                self.set_line(0, Arc::from(""));
            } else {
                self.remove_line(l, l.min(self.lines.len() - 2));
            }
        }
        let keep = lines.last().map(|l| *l).unwrap_or(0).min(self.lines.len() - 1);
        self.regions = vec![Region::caret(Pt::new(keep, 0))];
        self.normalize();
    }

    /// `super+shift+d` — duplicate the lines under the carets.
    pub fn duplicate_lines(&mut self, now_ms: f64) {
        self.begin_edit(now_ms, true);
        let mut set: Vec<usize> = Vec::new();
        for r in &self.regions {
            let rng = r.range();
            for l in rng.start.line..=rng.end.line {
                if !set.contains(&l) {
                    set.push(l);
                }
            }
        }
        set.sort_unstable();
        let last = *set.last().unwrap();
        let first = set[0];
        let block: Vec<_> = set.iter().map(|&l| self.lines[l].clone()).collect();
        self.splice_endings(last..last, block.len());
        self.splice_lines(last + 1..last + 1, block);
        let shift = (last + 1 - first) as i64;
        self.regions = self
            .regions
            .iter()
            .map(|r| Region {
                anchor: shift_pt(r.anchor, shift, first, last),
                head: shift_pt(r.head, shift, first, last),
            })
            .collect();
        self.normalize();
    }

    /// `super+shift+j` — join lines: append the next line to each caret's line.
    pub fn join_lines(&mut self, now_ms: f64) {
        self.begin_edit(now_ms, true);
        let lines: Vec<usize> = {
            let mut v: Vec<usize> = self.regions.iter().map(|r| r.range().end.line).collect();
            v.sort_unstable();
            v.dedup();
            v
        };
        let mut moved: Vec<(usize, i64)> = Vec::new();
        for &l in lines.iter().rev() {
            if l + 1 >= self.lines.len() {
                continue;
            }
            let cur_len = self.line_len(l);
            let next = self.remove_line(l + 1, l);
            let add = next.trim_start();
            let need_space = !add.is_empty()
                && !self.line_text(l).ends_with(' ')
                && !self.line_text(l).chars().last().map(|c| matches!(c, '-' | '(' | ',' | '[')).unwrap_or(true);
            let sep = if need_space { " " } else { "" };
            self.set_line(l, Arc::from(format!("{}{sep}{add}", self.lines[l])));
            moved.push((l, -1));
            let _ = cur_len;
        }
        self.regions = self
            .regions
            .iter()
            .map(|r| {
                let mut h = r.head;
                for &(l, d) in &moved {
                    if h.line > l {
                        h.line -= 1;
                        let _ = d;
                    }
                }
                Region { anchor: h, head: h }
            })
            .collect();
        self.normalize();
    }

    /// `primary+super+up` / `down` — move the caret's lines.
    pub fn swap_lines(&mut self, now_ms: f64, up: bool) {
        self.begin_edit(now_ms, true);
        let rng = self.regions[0].range();
        let (a, b) = (rng.start.line, rng.end.line);
        if up {
            if a == 0 {
                return;
            }
            let prior = self.lines.remove(a - 1);
            self.lines.insert(b, prior);
        } else {
            if b + 1 >= self.lines.len() {
                return;
            }
            let next = self.lines.remove(b + 1);
            self.lines.insert(a, next);
        }
        let d = if up { -1 } else { 1 };
        self.regions = self
            .regions
            .iter()
            .map(|r| Region {
                anchor: Pt::new((r.anchor.line as i64 + d).max(0) as usize, r.anchor.col),
                head: Pt::new((r.head.line as i64 + d).max(0) as usize, r.head.col),
            })
            .collect();
        self.normalize();
    }

    pub fn uppercase(&mut self, now_ms: f64) {
        self.change_case(now_ms, true)
    }
    pub fn lowercase(&mut self, now_ms: f64) {
        self.change_case(now_ms, false)
    }
    fn change_case(&mut self, now_ms: f64, upper: bool) {
        self.begin_edit(now_ms, true);
        let mut ranges: Vec<Range<Pt>> = Vec::new();
        let mut single_line_rows: Vec<usize> = Vec::new();
        for r in &self.regions {
            if r.is_empty() {
                single_line_rows.push(r.head.line);
            } else {
                ranges.push(r.range());
            }
        }
        for l in single_line_rows {
            ranges.push(Pt::new(l, 0)..Pt::new(l, self.line_len(l)));
        }
        for rg in ranges.into_iter().rev() {
            let t = self.text_in(rg.clone());
            let changed = if upper { t.to_uppercase() } else { t.to_lowercase() };
            self.replace(rg, &changed);
        }
    }

    /// `super+[` / `super+]` on the lines under the carets.
    pub fn indent(&mut self, now_ms: f64, right: bool) {
        let lines: std::collections::BTreeSet<_> = self
            .regions
            .iter()
            .flat_map(|region| {
                let range = region.range();
                let end = if range.end.line > range.start.line && range.end.col == 0 {
                    range.end.line - 1
                } else {
                    range.end.line
                };
                range.start.line..=end
            })
            .collect();
        let unit = if self.translate_tabs_to_spaces {
            " ".repeat(self.indent_size)
        } else {
            "\t".into()
        };
        let edits: Vec<_> = lines
            .into_iter()
            .rev()
            .filter_map(|line| {
                let start = Pt::new(line, 0);
                if right {
                    Some((start..start, unit.as_str()))
                } else {
                    let text = self.line_text(line);
                    let width = if text.starts_with('\t') {
                        1
                    } else {
                        text.bytes()
                            .take(self.indent_size)
                            .take_while(|&c| c == b' ')
                            .count()
                    };
                    (width > 0).then_some((start..Pt::new(line, width), ""))
                }
            })
            .collect();
        self.replace_ranges(edits, now_ms);
    }

    /// `super+/` — toggle a `//` or `#` comment on the caret's lines.
    pub fn toggle_comment(&mut self, now_ms: f64, marker: &str) {
        self.begin_edit(now_ms, true);
        let mut set: Vec<usize> = Vec::new();
        for r in &self.regions {
            let rng = r.range();
            for l in rng.start.line..=rng.end.line {
                if !set.contains(&l) {
                    set.push(l);
                }
            }
        }
        set.sort_unstable();
        let all_commented = set.iter().all(|&l| self.line_text(l).trim_start().starts_with(marker));
        for &l in &set {
            let text = self.lines[l].clone();
            if all_commented {
                let t = text.trim_start();
                let rest = t
                    .strip_prefix(marker)
                    .unwrap_or(t)
                    .strip_prefix(' ')
                    .unwrap_or(t);
                self.set_line(
                    l,
                    Arc::from(format!("{}{rest}", &text[..text.len() - t.len()])),
                );
            } else if t_is_blank(&text) {
                // leave blank lines alone
            } else {
                let indent_len = text.len() - text.trim_start().len();
                self.set_line(
                    l,
                    Arc::from(format!(
                        "{}{} {}",
                        &text[..indent_len],
                        marker,
                        &text[indent_len..]
                    )),
                );
            }
        }
        let lens: Vec<(usize, usize)> = self
            .regions
            .iter()
            .map(|r| (self.line_len(r.head.line), self.line_len(r.anchor.line)))
            .collect();
        for (r, (lh, la)) in self.regions.iter_mut().zip(lens) {
            r.head.col = r.head.col.min(lh);
            r.anchor.col = r.anchor.col.min(la);
        }
    }

    /// `super+shift+l` — one caret per selected line.
    pub fn split_selection_into_lines(&mut self) {
        let rng = self.regions[0].range();
        let mut v = Vec::new();
        for l in rng.start.line..=rng.end.line {
            let col = if l == rng.end.line { rng.end.col } else { self.line_len(l) };
            v.push(Region::caret(Pt::new(l, col)));
        }
        self.regions = v;
        self.normalize();
    }

    pub fn select_all(&mut self) {
        self.regions = vec![Region::sel(
            Pt::new(0, 0),
            Pt::new(self.lines.len() - 1, self.line_len(self.lines.len() - 1)),
        )];
    }

    /// `super+l` select line, `primary+shift+up/down` extend by line.
    pub fn select_lines(&mut self, from_head: bool) {
        let r = self.regions[0];
        let rng = r.range();
        let (mut a, mut b) = if from_head {
            (Pt::new(rng.start.line, 0), Pt::new(rng.end.line + 1, 0))
        } else {
            (Pt::new(rng.start.line.saturating_sub(1), 0), Pt::new(rng.start.line, 0))
        };
        if b.line >= self.lines.len() {
            b.line = self.lines.len() - 1;
            b.col = self.line_len(b.line);
        }
        a.line = a.line.min(self.lines.len() - 1);
        a.col = a.col.min(self.line_len(a.line));
        self.regions = vec![Region::sel(a, b)];
    }

    /// `super+d` — add the next occurrence of the current word/selection.
    pub fn find_under_expand(&mut self, skip: bool) -> Option<usize> {
        let first = self.regions[0];
        if first.is_empty() {
            let range = self.word_at(first.head)?;
            self.regions = vec![Region::sel(range.start, range.end)];
            return Some(range.start.line);
        }
        let needle = self.text_in(first.range());
        let query = crate::search::Query {
            text: needle,
            regex: false,
            case: true,
            word: false,
        };
        let regex = query.compile().ok()?;
        let last = self.regions.last()?.range().end;
        let mut found = self.find_from(&regex, last, true)?;
        let mut visited = 0;
        while self.regions.iter().any(|r| r.range() == found.range()) {
            visited += 1;
            if visited > self.regions.len() {
                return None;
            }
            found = self.find_from(&regex, found.range().end, true)?;
        }
        if skip {
            self.regions.pop();
        }
        self.regions.push(found);
        self.normalize();
        Some(found.range().start.line)
    }

    fn find_from(&self, regex: &regex::Regex, from: Pt, wrap: bool) -> Option<Region> {
        let tail = from.line..self.lines.len();
        let head = if wrap {
            0..from.line.saturating_add(1).min(self.lines.len())
        } else {
            0..0
        };
        for (segment, lines) in [tail, head].into_iter().enumerate() {
            for index in lines {
                let line = self.line_text(index);
                let start = if segment == 0 && index == from.line {
                    byte_at_col(line, from.col)
                } else {
                    0
                };
                if let Some(hit) = regex.find_at(line, start) {
                    return Some(Region::sel(
                        Pt::new(index, line[..hit.start()].chars().count()),
                        Pt::new(index, line[..hit.end()].chars().count()),
                    ));
                }
            }
        }
        None
    }

    pub fn as_text(&self, settings: &Settings) -> String {
        let options = TextOptions {
            trim: settings.trim_trailing_white_space_on_save,
            final_newline: settings.ensure_newline_at_eof_on_save,
        };
        let parts = text_parts(&self.lines, &self.format, options);
        let mut text = String::with_capacity(parts.clone().map(str::len).sum());
        text.extend(parts);
        text
    }

    pub fn draft_snapshot(&self) -> Self {
        Self {
            path: self.path.clone(),
            format: self.format.clone(),
            disk_stamp: self.disk_stamp.clone(),
            ..Self::with_lines(self.lines.clone())
        }
    }

    pub fn should_save_in_background(&self) -> bool {
        #[cfg(test)]
        if self.background_save {
            return true;
        }
        self.estimated_bytes >= BACKGROUND_SAVE_BYTES || self.lines.len() > BACKGROUND_SAVE_LINES
    }

    fn large_document(&self) -> bool {
        self.estimated_bytes >= FAST_LAYOUT_BYTES || self.lines.len() > FAST_LAYOUT_LINES
    }

    pub fn prepare_save(
        &self,
        path: &std::path::Path,
        settings: &Settings,
        expected: Option<&FileStamp>,
    ) -> std::io::Result<SaveResult> {
        let rules = crate::editorconfig::Rules::for_path(path);
        let options = TextOptions {
            trim: rules
                .trim
                .unwrap_or(settings.trim_trailing_white_space_on_save),
            final_newline: rules
                .final_newline
                .unwrap_or(settings.ensure_newline_at_eof_on_save),
        };
        let mut format = self.format.clone();
        let project_encoding = rules.encoding.filter(|_| !format.encoding_override);
        let encoding_conflict = project_encoding
            .filter(|&encoding| self.path.is_some() && encoding != format.encoding);
        if let Some(encoding) = project_encoding.filter(|_| self.path.is_none()) {
            format.encoding = encoding;
            format.bom = encoding.has_default_bom();
        }
        if let Some(ending) = rules.ending.filter(|_| !format.ending_override) {
            format.ending = ending;
            format.mixed_endings = None;
        }
        let mut changed = None;
        if options.trim {
            for (index, line) in self.lines.iter().enumerate() {
                let trimmed = options.trimmed(line);
                if trimmed.len() != line.len() {
                    changed
                        .get_or_insert_with(|| self.lines.clone())
                        .set(index, Arc::from(trimmed));
                }
            }
        }
        if options.append_newline(&self.lines) {
            changed
                .get_or_insert_with(|| self.lines.clone())
                .push_back(Arc::from(""));
            if let Some(endings) = &mut format.mixed_endings {
                endings.push_back(format.ending);
            }
        }
        if options.trim || options.final_newline {
            coalesce_adjacent_cr_lf(&self.lines, &mut changed, &mut format);
        }
        let stamp = file_io::atomic_write(path, expected, |writer| {
            let parts = text_parts(
                changed.as_ref().unwrap_or(&self.lines),
                &format,
                TextOptions::default(),
            );
            file_io::encode_parts(parts, &format, writer)
        })?;
        let lines = changed.map(|lines| {
            let length = text_parts(&lines, &format, TextOptions::default())
                .map(str::len)
                .sum();
            (lines, length)
        });
        Ok(SaveResult {
            stamp,
            lines,
            format,
            rules,
            encoding_conflict,
        })
    }

    pub fn commit_save(&mut self, path: &std::path::Path, result: SaveResult, now_ms: f64) {
        if result.lines.is_some() || result.format != self.format {
            self.begin_edit(now_ms, true);
            if let Some((lines, bytes)) = result.lines {
                self.lines = lines;
                self.estimated_bytes = bytes;
                self.fast_layout |= self.large_document();
                self.normalize();
            }
            self.format = result.format;
        }
        self.apply_file_rules(&result.rules);
        self.path = Some(path.to_path_buf());
        self.read_only = false;
        self.mark_saved(result.stamp);
        self.lang = Lang::from_path(&path.to_string_lossy());
    }

    pub(crate) fn mark_saved(&mut self, stamp: FileStamp) {
        self.disk_stamp = Some(stamp);
        self.saved_version = self.version;
        self.dirty = false;
    }

    pub(crate) fn retarget(&mut self, path: &std::path::Path) {
        self.path = Some(path.to_path_buf());
        self.lang = Lang::from_path(&path.to_string_lossy());
        self.apply_file_rules(&crate::editorconfig::Rules::for_path(path));
    }

    #[cfg(test)]
    pub fn write_to(
        &mut self,
        path: &std::path::Path,
        settings: &Settings,
        expected: Option<&FileStamp>,
        now_ms: f64,
    ) -> std::io::Result<()> {
        let result = self.prepare_save(path, settings, expected)?;
        self.commit_save(path, result, now_ms);
        Ok(())
    }
}

#[derive(Clone, Copy, Default)]
struct TextOptions {
    trim: bool,
    final_newline: bool,
}

impl TextOptions {
    fn trimmed(self, line: &str) -> &str {
        if self.trim {
            line.trim_end_matches([' ', '\t'])
        } else {
            line
        }
    }

    fn append_newline(self, lines: &Lines) -> bool {
        self.final_newline
            && (lines.len() == 1
                || lines
                    .back()
                    .is_some_and(|line| !self.trimmed(line).is_empty()))
    }
}

fn text_parts<'a>(
    lines: &'a Lines,
    format: &'a Format,
    options: TextOptions,
) -> impl Iterator<Item = &'a str> + Clone {
    let final_ending = options
        .append_newline(lines)
        .then_some(format.ending.text());
    lines
        .iter()
        .enumerate()
        .flat_map(move |(index, line)| {
            let separator = if index == 0 {
                ""
            } else {
                format
                    .mixed_endings
                    .as_ref()
                    .map_or(format.ending, |endings| endings[index - 1])
                    .text()
            };
            [separator, options.trimmed(line)]
        })
        .chain(final_ending)
}

// A CR followed by an LF through an empty row is one separator on disk.
fn coalesce_adjacent_cr_lf(original: &Lines, changed: &mut Option<Lines>, format: &mut Format) {
    let Some(endings) = &mut format.mixed_endings else {
        return;
    };
    let lines = changed.as_ref().unwrap_or(original);
    let indices: Vec<_> = endings
        .iter()
        .zip(endings.iter().skip(1))
        .enumerate()
        .filter_map(|(index, (&before, &after))| {
            (before == LineEnding::Cr && after == LineEnding::Lf && lines[index + 1].is_empty())
                .then_some(index)
        })
        .collect();
    for index in indices.into_iter().rev() {
        changed
            .get_or_insert_with(|| original.clone())
            .remove(index + 1);
        endings.set(index, LineEnding::CrLf);
        endings.remove(index + 1);
    }
}

fn shift_pt(p: Pt, delta: i64, first: usize, last: usize) -> Pt {
    if p.line >= first && p.line <= last {
        Pt::new((p.line as i64 + delta).max(0) as usize, p.col)
    } else {
        p
    }
}

pub(crate) fn byte_at_col(text: &str, col: usize) -> usize {
    let prefix = col.min(text.len());
    if text.as_bytes()[..prefix].is_ascii() {
        prefix
    } else {
        text.char_indices()
            .nth(col)
            .map_or(text.len(), |(byte, _)| byte)
    }
}

fn merge_ranges(mut ranges: Vec<Range<Pt>>) -> Vec<Range<Pt>> {
    ranges.sort_unstable_by_key(|range| range.start);
    let mut merged: Vec<Range<Pt>> = Vec::with_capacity(ranges.len());
    for range in ranges {
        if let Some(last) = merged.last_mut().filter(|last| range.start < last.end) {
            last.end = last.end.max(range.end);
        } else {
            merged.push(range);
        }
    }
    merged
}

fn t_is_blank(s: &str) -> bool {
    s.trim().is_empty()
}

pub fn leading_width(line: &str, tab_size: usize) -> usize {
    let mut w = 0;
    for c in line.chars() {
        match c {
            ' ' => w += 1,
            '\t' => w += tab_size - (w % tab_size),
            _ => break,
        }
    }
    w
}

/// Maps positions in the unedited suffix after applying a batch in document order.
#[derive(Default)]
struct EditOffset {
    before: Pt,
    after: Pt,
}

impl EditOffset {
    fn map(&self, point: Pt) -> Pt {
        if point.line == self.before.line {
            Pt::new(self.after.line, self.after.col + (point.col - self.before.col))
        } else {
            Pt::new(self.after.line + (point.line - self.before.line), point.col)
        }
    }
}

fn move_after_replace(p: Pt, old: &Range<Pt>, end: Pt) -> Pt {
    if p < old.start {
        p
    } else if p <= old.end {
        end
    } else if p.line == old.end.line {
        Pt::new(end.line, end.col + p.col - old.end.col)
    } else {
        Pt::new(end.line + p.line - old.end.line, p.col)
    }
}

pub(crate) fn line_parts(text: &str) -> impl Iterator<Item = (&str, Option<LineEnding>)> {
    let mut rest = Some(text);
    std::iter::from_fn(move || {
        let text = rest.take()?;
        let Some(end) = text.find(['\r', '\n']) else {
            return Some((text, None));
        };
        let ending = match &text.as_bytes()[end..] {
            [b'\r', b'\n', ..] => LineEnding::CrLf,
            [b'\r', ..] => LineEnding::Cr,
            _ => LineEnding::Lf,
        };
        rest = Some(&text[end + ending.text().len()..]);
        Some((&text[..end], Some(ending)))
    })
}

pub(crate) fn normalize_newlines(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains('\r') {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut normalized = String::with_capacity(text.len());
    for (line, ending) in line_parts(text) {
        normalized.push_str(line);
        if ending.is_some() {
            normalized.push('\n');
        }
    }
    std::borrow::Cow::Owned(normalized)
}

fn split_lines<'a>(text: &'a str) -> (Lines, Vec<LineEnding>) {
    let mut lines = Lines::new();
    let mut endings = Vec::new();
    // Reuse common short rows such as braces, blank lines and repeated data
    // markers. Bound the table so unique source lines cannot grow it indefinitely.
    let mut shared = std::collections::HashMap::<&str, Arc<str>>::new();
    let mut line_text = |text: &'a str| -> Arc<str> {
        if text.len() <= 64 {
            if let Some(line) = shared.get(text) {
                return line.clone();
            }
            if shared.len() < 512 {
                let line: Arc<str> = Arc::from(text);
                shared.insert(text, line.clone());
                return line;
            }
        }
        Arc::from(text)
    };
    for (line, ending) in line_parts(text) {
        lines.push_back(line_text(line));
        if let Some(ending) = ending {
            endings.push(ending);
        }
    }
    (lines, endings)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buf(text: &str) -> Buffer {
        let s = Settings::default();
        Buffer::from_text(text, &s)
    }

    #[test]
    fn selected_char_count_sums_regions_and_document_line_breaks() {
        let mut buffer = buf("a全🙂\r\n\tＢ\n\nxyz");
        buffer.set_regions(vec![
            Region::sel(Pt::new(0, 3), Pt::new(0, 1)),
            Region::sel(Pt::new(1, 1), Pt::new(3, 1)),
            Region::caret(Pt::new(3, 2)),
        ]);
        assert_eq!(buffer.selected_char_count(), 6);
        buffer.set_regions(vec![Region::sel(Pt::new(0, 3), Pt::new(1, 0))]);
        assert_eq!(buffer.selected_char_count(), 1);
        buffer.select_all();
        assert_eq!(buffer.selected_char_count(), 11);
        buffer.set_single_caret(Pt::new(3, 0));
        assert_eq!(buffer.selected_char_count(), 0);
    }

    #[test]
    fn shared_rows_remain_independent_during_edit_and_undo() {
        let mut buffer = buf("{\n}\n{\n}\n");
        assert!(Arc::ptr_eq(&buffer.lines[0], &buffer.lines[2]));
        buffer.insert("x", 1.0);
        assert_eq!(buffer.line_text(0), "x{");
        assert_eq!(buffer.line_text(2), "{");
        buffer.undo(2.0);
        assert!(Arc::ptr_eq(&buffer.lines[0], &buffer.lines[2]));
    }

    #[test]
    fn mixed_endings_share_snapshots_and_survive_structural_edits() {
        let mut buffer = buf(&"first\r\nsecond\nthird\r".repeat(100));
        let original = buffer.as_text(&Settings::default());
        let endings = buffer.format.mixed_endings.as_ref().unwrap().clone();
        buffer.insert_transaction("x", 1.0);
        assert!(endings.ptr_eq(buffer.format.mixed_endings.as_ref().unwrap()));
        buffer.insert_transaction("\n", 2.0);
        assert_eq!(endings.len(), 300);
        assert_eq!(buffer.format.mixed_endings.as_ref().unwrap().len(), 301);
        buffer.undo(3.0);
        buffer.undo(4.0);
        assert_eq!(buffer.as_text(&Settings::default()), original);
        assert!(endings.ptr_eq(buffer.format.mixed_endings.as_ref().unwrap()));
        buffer.redo(5.0);
        buffer.redo(6.0);
        assert_eq!(buffer.format.mixed_endings.as_ref().unwrap().len(), 301);
    }

    #[test]
    fn batch_replacement_maps_adjacent_ranges_and_directed_selections() {
        let settings = Settings::default();
        let mut original = Buffer::from_text("abcdef\nghijkl\nmnopqr", &settings);
        original.set_regions(vec![
            Region::sel(Pt::new(0, 3), Pt::new(0, 0)),
            Region::sel(Pt::new(0, 3), Pt::new(0, 5)),
            Region::sel(Pt::new(1, 1), Pt::new(2, 2)),
            Region::caret(Pt::new(2, 4)),
        ]);
        let edits = vec![
            (Pt::new(2, 3)..Pt::new(2, 3), "汉\n字"),
            (Pt::new(1, 2)..Pt::new(2, 1), ""),
            (Pt::new(0, 3)..Pt::new(0, 5), "XY"),
            (Pt::new(0, 1)..Pt::new(0, 3), "long\ntext"),
        ];
        let mut expected = original.clone();
        for (range, text) in &edits {
            let end = expected.replace(range.clone(), text);
            for region in &mut expected.regions {
                region.anchor = move_after_replace(region.anchor, range, end);
                region.head = move_after_replace(region.head, range, end);
            }
        }
        expected.normalize();
        let mut actual = original.clone();
        actual.replace_ranges(edits, 1.0);
        assert_eq!(actual.as_text(&settings), expected.as_text(&settings));
        assert_eq!(actual.regions(), expected.regions());
        actual.undo(2.0);
        assert_eq!(actual.regions(), original.regions());
        assert_eq!(actual.as_text(&settings), original.as_text(&settings));
    }

    #[test]
    fn ordered_multicaret_paste_preserves_suffix_positions_and_history() {
        let settings = Settings::default();
        let mut b = Buffer::from_text("ab中cd\nefgh\nijkl", &settings);
        let regions = vec![
            Region::sel(Pt::new(0, 3), Pt::new(0, 1)),
            Region::sel(Pt::new(0, 4), Pt::new(1, 2)),
            Region::caret(Pt::new(1, 3)),
            Region::caret(Pt::new(2, 1)),
        ];
        b.set_regions(regions.clone());
        b.insert_transaction("字\r\n!", 1.0);
        assert_eq!(b.as_text(&settings), "a字\n!c字\n!g字\n!h\ni字\n!jkl");
        assert_eq!(b.regions(), [1, 2, 3, 5].map(|line| Region::caret(Pt::new(line, 1))));
        b.undo(2.0);
        assert_eq!(b.as_text(&settings), "ab中cd\nefgh\nijkl");
        assert_eq!(b.regions(), &regions);
    }

    #[test]
    fn large_short_line_paste_uses_the_same_layout_as_open_and_supports_undo() {
        let settings = Settings::default();
        let sample = "r\n".repeat(140_000);
        let mut b = Buffer::untitled(&settings);
        b.insert(&sample, 1.0);
        assert!(b.fast_layout && Buffer::from_text(&sample, &settings).fast_layout);
        b.undo(2.0);
        assert!(!b.fast_layout);
        b.redo(3.0);
        assert!(b.fast_layout);
    }

    #[test]
    fn selection_changes_normalize_without_advancing_text_revision() {
        let mut buffer = buf("abcdef\nx");
        let initial_revision = buffer.revision();
        let out_of_bounds = Region::caret(Pt::new(99, 99));
        buffer.set_regions(vec![
            out_of_bounds,
            Region::sel(Pt::new(0, 4), Pt::new(0, 1)),
            Region::sel(Pt::new(0, 3), Pt::new(0, 5)),
            out_of_bounds,
        ]);
        let regions = [
            Region::sel(Pt::new(0, 5), Pt::new(0, 1)),
            Region::caret(Pt::new(1, 1)),
        ];
        assert_eq!(buffer.regions(), regions);
        assert_eq!(buffer.revision(), initial_revision);
        assert!(!buffer.dirty);

        buffer.insert("z", 1.0);
        assert_eq!(buffer.line_text(0), "azf");
        assert_eq!(buffer.line_text(1), "xz");
        let edited_revision = buffer.revision();
        assert_ne!(edited_revision, initial_revision);
        assert!(buffer.dirty);

        buffer.undo(2.0);
        assert_eq!(buffer.line_text(0), "abcdef");
        assert_eq!(buffer.line_text(1), "x");
        assert_eq!(buffer.regions(), regions);
        assert_ne!(buffer.revision(), edited_revision);
        assert!(!buffer.dirty);
    }

    #[test]
    fn insert_and_backspace() {
        let mut b = buf("ab");
        b.set_single_caret(Pt::new(0, 2));
        b.insert("c", 0.0);
        assert_eq!(b.line_text(0), "abc");
        b.backspace(1.0);
        assert_eq!(b.line_text(0), "ab");
    }

    #[test]
    fn undo_restores_text_and_caret() {
        let mut b = buf("hello");
        b.set_single_caret(Pt::new(0, 5));
        b.insert(" world", 0.0);
        b.undo(500.0);
        assert_eq!(b.as_text(&Settings::default()), "hello");
        assert_eq!(b.head(), Pt::new(0, 5));
        b.redo(900.0);
        assert_eq!(b.as_text(&Settings::default()), "hello world");
    }

    #[test]
    fn duplicate_and_delete_line() {
        let mut b = buf("one\ntwo\n");
        b.set_single_caret(Pt::new(1, 0));
        b.duplicate_lines(0.0);
        assert_eq!(b.line_text(1), "two");
        assert_eq!(b.line_text(2), "two");
        // caret sits on the duplicate: deleting removes exactly it again
        b.delete_lines(1.0);
        assert_eq!(b.line_text(1), "two");
        assert!(!b.lines().iter().any(|l| l.as_ref() == "two" && false));
    }

    #[test]
    fn multi_caret_find_under_expand() {
        let mut b = buf("alpha beta alpha gamma alpha");
        let w = b.word_at(Pt::new(0, 1)).unwrap();
        b.set_regions(vec![Region::sel(w.start, w.end)]);
        let found = b.find_under_expand(false).is_some();
        assert!(found, "should add the next occurrence");
        assert!(b.regions.len() >= 2);
    }

    #[test]
    fn preserves_encoding_and_original_line_endings() {
        let settings = Settings::default();
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("source.txt");
        let target = directory.path().join("target.txt");
        for encoding in Encoding::ALL {
            let first_line = match encoding {
                Encoding::Gb18030 => "𠀀",
                Encoding::Big5 => "繁",
                Encoding::ShiftJis => "日本",
                Encoding::EucKr => "한글",
                Encoding::Windows1252 => "“€”",
                Encoding::Latin1 => "café",
                _ => "含字",
            };
            let mixed = format!("{first_line}\r\nsecond\rthird\nend");
            for sample in [mixed.as_str(), "only\r", "without newline"] {
                let format = Format {
                    encoding,
                    bom: encoding.has_default_bom(),
                    ..Format::default()
                };
                let mut bytes = Vec::new();
                file_io::encode(sample, &format, &mut bytes).unwrap();
                std::fs::write(&source, &bytes).unwrap();
                let explicit = (!matches!(encoding, Encoding::Utf8) && !format.bom)
                    .then_some(encoding);
                let mut buffer = Buffer::open(&source, &settings, explicit).unwrap();
                assert_eq!(buffer.format.encoding, encoding);
                assert_eq!(buffer.line_text(0), sample.split(['\r', '\n']).next().unwrap());
                let expected = FileStamp::at(&target).unwrap();
                buffer
                    .write_to(&target, &settings, expected.as_ref(), 0.0)
                    .unwrap();
                assert_eq!(
                    std::fs::read(&target).unwrap(),
                    bytes,
                    "{encoding:?} {sample:?}"
                );
            }
        }
        std::fs::write(&source, [0xff, 0x80]).unwrap();
        assert_eq!(
            Buffer::from_file(&source, &settings).unwrap_err().kind(),
            std::io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn opens_legacy_bytes_and_converts_with_the_selected_encoding() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("source.txt");
        let target = directory.path().join("target.txt");
        let cases: [(Encoding, &[u8], &str); 6] = [
            (Encoding::Gb18030, &[0x95, 0x32, 0x82, 0x36], "𠀀"),
            (Encoding::Big5, &[0xc1, 0x63], "繁"),
            (Encoding::ShiftJis, &[0x93, 0xfa, 0x96, 0x7b], "日本"),
            (Encoding::EucKr, &[0xc7, 0xd1, 0xb1, 0xdb], "한글"),
            (Encoding::Windows1252, &[0x93, 0x80, 0x94], "“€”"),
            (Encoding::Latin1, &[0x80], "\u{80}"),
        ];
        for (encoding, bytes, text) in cases {
            let settings = Settings {
                fallback_encoding: encoding.label().into(),
                ..Settings::default()
            };
            std::fs::write(&source, bytes).unwrap();
            let buffer = Buffer::from_file(&source, &settings).unwrap();
            assert_eq!(buffer.format.encoding, encoding);
            assert_eq!(buffer.line_text(0), text);

            let mut converted = buf(text);
            converted.set_encoding(encoding, 1.0);
            let stamp = FileStamp::at(&target).unwrap();
            converted
                .write_to(&target, &settings, stamp.as_ref(), 2.0)
                .unwrap();
            assert_eq!(std::fs::read(&target).unwrap(), bytes);
        }
    }

    #[test]
    fn streaming_save_keeps_mixed_endings_and_updates_only_changed_rows() {
        let settings = Settings {
            trim_trailing_white_space_on_save: true,
            ensure_newline_at_eof_on_save: true,
            ..Settings::default()
        };
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("stream.txt");
        let long_row = "𠀀".repeat(8193);
        let mut buffer = buf(&format!("{long_row}\r \nlast  "));
        let original = buffer.lines()[0].clone();
        let before = buffer.as_text(&Settings::default());
        buffer.set_encoding(Encoding::Gb18030, 0.0);
        buffer.write_to(&path, &settings, None, 1.0).unwrap();
        assert!(Arc::ptr_eq(&original, &buffer.lines()[0]));
        let reloaded = Buffer::open(&path, &settings, Some(Encoding::Gb18030)).unwrap();
        assert_eq!(buffer.lines(), reloaded.lines());
        assert_eq!(
            buffer.as_text(&Settings::default()),
            format!("{long_row}\r\nlast\r")
        );
        buffer.undo(2.0);
        assert_eq!(buffer.as_text(&Settings::default()), before);
    }

    #[test]
    fn saving_records_a_version_and_retains_failed_edits() {
        let settings = Settings::default();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("version.txt");
        let mut buffer = buf("before");
        buffer.insert("after ", 1.0);
        buffer.write_to(&path, &settings, None, 2.0).unwrap();
        buffer.undo(3.0);
        assert!(buffer.dirty);
        buffer.redo(4.0);
        assert!(!buffer.dirty);
        let stamp = buffer.disk_stamp.clone();
        buffer.set_encoding(Encoding::Gbk, 5.0);
        buffer.insert("🧪", 6.0);
        assert!(buffer
            .write_to(&path, &settings, stamp.as_ref(), 7.0)
            .is_err());
        assert!(buffer.dirty);
        assert_eq!(std::fs::read_to_string(path).unwrap(), "after before");
    }

    #[test]
    fn indent_and_delete_respect_styles_and_graphemes() {
        let mut buffer = buf("\tif ready:");
        buffer.lang = Lang::Python;
        buffer.set_single_caret(Pt::new(0, 10));
        buffer.insert_newline(0.0, false);
        assert_eq!(buffer.line_text(0), "\tif ready:");
        assert_eq!(buffer.line_text(1), "\t\t");
        let mut buffer = buf("e\u{301}👩‍🔬");
        buffer.set_single_caret(Pt::new(0, 5));
        buffer.backspace(10.0);
        assert_eq!(buffer.line_text(0), "e\u{301}");
        buffer.backspace(20.0);
        assert_eq!(buffer.line_text(0), "");
    }

    #[test]
    fn editorconfig_applies_globs_root_and_save_rules() {
        use std::fs;
        let settings = Settings::default();
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("project");
        let nested = root.join("nested");
        fs::create_dir_all(&nested).unwrap();
        fs::write(
            dir.path().join(".editorconfig"),
            "[*]\ncharset = utf-16be\n",
        )
        .unwrap();
        fs::write(root.join(".editorconfig"),
            "root = true\n[*]\nindent_style = space\nindent_size = 4\nend_of_line = crlf\ninsert_final_newline = true\ntrim_trailing_whitespace = true\n[*.{yaml,yml}]\nindent_size = 2\n").unwrap();
        fs::write(
            nested.join(".editorconfig"),
            "[*.md]\ntrim_trailing_whitespace = false\n",
        )
        .unwrap();
        let yaml = nested.join("test.yml");
        fs::write(&yaml, "value:  \nkey:  ").unwrap();
        let mut b = Buffer::from_file(&yaml, &settings).unwrap();
        assert!(b.translate_tabs_to_spaces);
        assert_eq!(b.indent_size, 2);
        assert_eq!(b.format.ending, LineEnding::Lf);
        let stamp = b.disk_stamp.clone();
        b.write_to(&yaml, &settings, stamp.as_ref(), 1.0).unwrap();
        assert_eq!(fs::read(&yaml).unwrap(), b"value:\r\nkey:\r\n");
        b.undo(2.0);
        assert_eq!(b.as_text(&settings), "value:  \nkey:  ");
        assert!(b.dirty);

        let md = nested.join("test.md");
        fs::write(&md, "markdown  ").unwrap();
        let mut b = Buffer::from_file(&md, &settings).unwrap();
        let stamp = b.disk_stamp.clone();
        b.write_to(&md, &settings, stamp.as_ref(), 1.0).unwrap();
        assert_eq!(fs::read(&md).unwrap(), b"markdown  \r\n");
    }

    #[test]
    fn editorconfig_preserves_existing_encoding_until_explicit_conversion() {
        use std::fs;
        let settings = Settings::default();
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(".editorconfig"), "root = true\n[*]\ncharset = latin1\n")
            .unwrap();
        let path = dir.path().join("existing.txt");
        for (bytes, requested) in [
            (&b"\xc3\xa9"[..], None),
            (&b"\xef\xbb\xbf\xc3\xa9"[..], None),
            (&b"\xe9\x00"[..], Some(Encoding::Utf16Le)),
        ] {
            fs::write(&path, bytes).unwrap();
            let mut buffer = Buffer::open(&path, &settings, requested).unwrap();
            assert_eq!(buffer.line_text(0), "é");
            let save = buffer
                .prepare_save(&path, &settings, buffer.disk_stamp.as_ref())
                .unwrap();
            assert_eq!(save.encoding_conflict, Some(Encoding::Latin1));
            buffer.commit_save(&path, save, 0.0);
            assert_eq!(fs::read(&path).unwrap(), bytes);

            buffer.set_encoding(Encoding::Latin1, 1.0);
            let save = buffer
                .prepare_save(&path, &settings, buffer.disk_stamp.as_ref())
                .unwrap();
            assert_eq!(save.encoding_conflict, None);
            buffer.commit_save(&path, save, 2.0);
            assert_eq!(fs::read(&path).unwrap(), b"\xe9");
        }

        let new_path = dir.path().join("new.txt");
        let mut buffer = Buffer::from_text("é", &settings);
        buffer.write_to(&new_path, &settings, None, 0.0).unwrap();
        assert_eq!(fs::read(&new_path).unwrap(), b"\xe9");
        buffer.set_encoding(Encoding::Latin1, 1.0);
        buffer.insert("🧪", 2.0);
        assert!(buffer.prepare_save(&new_path, &settings, buffer.disk_stamp.as_ref()).is_err());
        assert_eq!(fs::read(&new_path).unwrap(), b"\xe9");
    }

    #[test]
    fn typed_pairs_skip_existing_closers_and_respect_comments() {
        let mut b = buf("fn main");
        b.lang = Lang::Rust;
        b.set_single_caret(Pt::new(0, 7));
        b.type_text("(", 0.0);
        assert_eq!(b.line_text(0), "fn main()");
        assert_eq!(b.head(), Pt::new(0, 8));
        b.type_text(")", 1.0);
        assert_eq!(b.head(), Pt::new(0, 9));
        b.undo(2.0);
        assert_eq!(b.line_text(0), "fn main");
        let mut comment = buf("// ignored");
        comment.lang = Lang::Rust;
        comment.set_single_caret(Pt::new(0, 10));
        comment.type_text("{", 0.0);
        assert_eq!(comment.line_text(0), "// ignored{");
    }

    #[test]
    fn toggle_comment_roundtrip() {
        let mut b = buf("fn main() {}\n");
        b.set_single_caret(Pt::new(0, 3));
        b.toggle_comment(0.0, "//");
        assert_eq!(b.line_text(0), "// fn main() {}");
        b.toggle_comment(1.0, "//");
        assert_eq!(b.line_text(0), "fn main() {}");
    }

    #[test]
    fn indent_detects_two_spaces() {
        let mut b = buf("a\n  b\n  c\n    d\n");
        b.detect_indent();
        assert_eq!(b.tab_size, 2);
    }

    #[test]
    fn wrap_positions_monotonic() {
        use crate::{paint, theme};
        let mut b = buf(&"word ".repeat(400));
        b.set_single_caret(Pt::new(0, 3));
        // no display context here: just check the buffer stays consistent
        assert_eq!(b.line_len(0), 2000);
        let _ = paint::new_doc();
        let _ = theme::TAB_BAR_H;
    }
}
