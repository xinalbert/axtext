//! The text model: lines, multiple carets/selections, edits and undo.
//!
//! Positions are (line, char column) — the same model the studied editor uses
//! for its `vote`/`selection` commands (`MECHANICS.md` §4). Undo groups edits by
//! time, like the original's transactional undo.

use crate::file_io::{Encoding, FileStamp, Format, LineEnding};
use crate::prefs::{is_bidi_control, Settings};
use crate::syntax::Lang;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

mod line_anchors;
pub(crate) use line_anchors::Anchors;
mod text_tools;
pub(crate) use text_tools::{LineRangeEdit, LineTool};
mod persistence;
mod row;
mod snippets;
pub use row::Row;
pub(crate) use row::WeakRow;
#[cfg(test)]
mod tests;
mod typing;

pub use persistence::SaveResult;

pub type Lines = imbl::Vector<Row>;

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
    line_anchors: Vec<line_anchors::Anchor>,
    regions: Vec<Region>,
    scroll: f32,
    scroll_x: f32,
    format: Format,
    version: u64,
    fast_layout: bool,
    estimated_bytes: usize,
}

#[derive(Clone, Debug)]
pub struct Buffer {
    pub path: Option<std::path::PathBuf>,
    lines: Lines,
    pub(crate) line_anchors: line_anchors::Anchors,
    /// At least one selection for each editable document.
    regions: Vec<Region>,
    selection_revision: u64,
    snippet: Option<snippets::Session>,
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
const FAST_LAYOUT_LINE_BYTES: usize = 4096;

impl Buffer {
    fn with_lines(lines: Lines) -> Self {
        Self {
            path: None,
            lines,
            line_anchors: Default::default(),
            regions: vec![Region::caret(Pt::default())],
            selection_revision: 0,
            snippet: None,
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
        let mut b = Self::with_lines(std::iter::once(Row::from("")).collect());
        b.apply_settings(settings);
        b.format.ending = LineEnding::from_setting(&settings.default_line_ending);
        b.format.encoding = Encoding::from_setting(&settings.fallback_encoding);
        b.format.bom = b.format.encoding.has_default_bom();
        b
    }

    pub fn from_text(text: &str, settings: &Settings) -> Self {
        let mut rows = ParsedRows::default();
        rows.push_block(text, true);
        Self::from_rows(rows, text.len(), settings)
    }

    fn from_rows(rows: ParsedRows, bytes: usize, settings: &Settings) -> Self {
        let ParsedRows { lines, endings, .. } = rows;
        let first = endings
            .first()
            .copied()
            .unwrap_or_else(|| LineEnding::from_setting(&settings.default_line_ending));
        let mixed_endings = endings
            .iter()
            .any(|end| *end != first)
            .then(|| endings.into_iter().collect());
        let fast_layout = bytes >= FAST_LAYOUT_BYTES
            || lines.len() > FAST_LAYOUT_LINES
            || lines.iter().any(|line| line.len() > FAST_LAYOUT_LINE_BYTES);
        let mut b = Self::with_lines(lines);
        b.fast_layout = fast_layout;
        b.estimated_bytes = bytes;
        b.format.ending = first;
        b.format.mixed_endings = mixed_endings;
        b.apply_settings(settings);
        b
    }

    pub fn apply_settings(&mut self, s: &Settings) {
        self.tab_size = s.tab_size.max(1);
        self.indent_size = self.tab_size;
        self.translate_tabs_to_spaces = s.translate_tabs_to_spaces;
        self.typing = typing::Options::from(s);
    }

    /// `detect_indentation: true` — look at the first indented line.
    pub fn detect_indent(&mut self) {
        let mut best: std::collections::BTreeMap<usize, usize> = Default::default(); // width -> count
        for l in self.lines.iter().take(200) {
            let (w, tab) = l.indentation();
            if tab {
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
        self.lines.get(line).map_or("", |row| &**row)
    }

    /// All lines of the buffer.
    pub fn lines(&self) -> &Lines {
        &self.lines
    }

    /// Share the text for structural analysis without copying editing history.
    pub(crate) fn folding_snapshot(&self) -> Self {
        let mut snapshot = Self::with_lines(self.lines.clone());
        snapshot.lang = self.lang;
        snapshot.tab_size = self.tab_size;
        snapshot.fast_layout = self.fast_layout;
        snapshot
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn regions(&self) -> &[Region] {
        &self.regions
    }

    pub(crate) fn selection_revision(&self) -> u64 {
        self.selection_revision
    }

    pub(crate) fn regions_in_lines(&self, first: usize, last: usize) -> &[Region] {
        let start = self.regions.partition_point(|region| region.range().end.line < first);
        let tail = &self.regions[start..];
        let end = tail.partition_point(|region| region.range().start.line <= last);
        &tail[..end]
    }

    /// The moving end of the last selection.
    pub fn head(&self) -> Pt {
        self.regions.last().map(|r| r.head).unwrap_or(Pt::new(0, 0))
    }

    pub fn line_len(&self, line: usize) -> usize {
        self.lines.get(line).map_or(0, Row::char_count)
    }

    // The grammar registry probes at most the first 1024 bytes.
    pub fn first_line_probe(&self) -> std::borrow::Cow<'_, str> {
        self.lines[0].slice(0, 1024).1
    }

    pub fn clamp(&self, p: Pt) -> Pt {
        let line = p.line.min(self.lines.len() - 1);
        Pt::new(line, p.col.min(self.line_len(line)))
    }

    pub fn char_at(&self, p: Pt) -> Option<char> {
        self.lines.get(p.line)?.slice(p.col, 1).1.chars().next()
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
        for line in range.start.line..=range.end.line {
            if line != range.start.line {
                text.push('\n');
            }
            let start = if line == range.start.line { range.start.col } else { 0 };
            let end = if line == range.end.line { range.end.col } else { usize::MAX };
            self.lines[line].append_to(start..end, text);
        }
    }

    pub(crate) fn text_in(&self, range: Range<Pt>) -> String {
        let mut text = String::new();
        self.append_range(range, &mut text);
        text
    }

    pub(crate) fn lines_in(&self, range: Range<Pt>) -> Lines {
        let mut lines = self.lines.clone().slice(range.start.line..=range.end.line);
        if lines.len() == 1 {
            lines[0] = lines[0].excerpt(range.start.col..range.end.col);
        } else {
            let last = lines.len() - 1;
            lines[last] = lines[last].excerpt(0..range.end.col);
            if range.start.col > 0 {
                lines[0] = lines[0].excerpt(range.start.col..usize::MAX);
            }
        }
        lines
    }

    fn range_bytes(&self, range: Range<Pt>) -> usize {
        let first = &self.lines[range.start.line];
        let start = first.byte_at(range.start.col);
        if range.start.line == range.end.line {
            return first.byte_at(range.end.col) - start;
        }
        let middle: usize = (range.start.line + 1..range.end.line)
            .map(|line| self.lines[line].len())
            .sum();
        first.len() - start + range.end.line - range.start.line + middle
            + self.lines[range.end.line].byte_at(range.end.col)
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
        self.replace_ranges_tracking(replacements, now_ms, None)
    }

    pub(crate) fn replace_ranges_tracking<T: AsRef<str>>(
        &mut self,
        replacements: impl IntoIterator<Item = (Range<Pt>, T)>,
        now_ms: f64,
        mut tracked: Option<&mut Pt>,
    ) -> Option<Pt> {
        let mut replacements = replacements.into_iter().peekable();
        replacements.peek()?;
        self.begin_edit(now_ms, true);
        let mut edits = Vec::new();
        for (range, text) in replacements {
            let text = normalize_newlines(text.as_ref());
            let end = self.replace(range.clone(), &text);
            if let Some(point) = tracked.as_deref_mut() {
                *point = move_after_replace(*point, &range, end);
            }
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

    pub(crate) fn cut_lines(&mut self, now_ms: f64) -> Option<String> {
        if self.lines.len() == 1 && self.lines[0].is_empty() {
            return None;
        }
        let mut lines: Vec<_> = self.regions.iter().map(|region| region.head.line).collect();
        lines.dedup();
        let mut text = String::new();
        for &line in &lines {
            text.extend(self.lines[line].parts(false));
            text.push('\n');
        }
        self.remove_lines(&lines, now_ms);
        let last = self.lines.len() - 1;
        self.set_regions(
            lines.into_iter().enumerate().map(|(removed, line)| {
                Region::caret(Pt::new((line - removed).min(last), 0))
            }).collect(),
        );
        Some(text)
    }

    /// Remove bidi formatting controls from the selections, or the whole buffer when none are selected.
    pub fn remove_bidi_controls(&mut self, now_ms: f64) -> usize {
        let selections = merge_ranges(
            self.regions
                .iter()
                .filter(|region| !region.is_empty())
                .map(Region::range)
                .collect(),
        );
        let whole_buffer = selections.is_empty();
        let mut selection_index = 0;
        let mut removals = Vec::new();
        let mut removed_count = 0;

        for line in 0..self.lines.len() {
            let mut run_start = None;
            let mut column = 0;
            for ch in self.line_text(line).chars() {
                let start = Pt::new(line, column);
                let end = Pt::new(line, column + 1);
                while selections
                    .get(selection_index)
                    .is_some_and(|range| range.end <= start)
                {
                    selection_index += 1;
                }
                let selected = whole_buffer
                    || selections
                        .get(selection_index)
                        .is_some_and(|range| range.start <= start && end <= range.end);

                if selected && is_bidi_control(ch) {
                    run_start.get_or_insert(start);
                    removed_count += 1;
                } else if let Some(start) = run_start.take() {
                    removals.push(start..Pt::new(line, column));
                }
                column += 1;
            }
            if let Some(start) = run_start {
                removals.push(start..Pt::new(line, column));
            }
        }

        if removed_count > 0 {
            self.replace_ranges(removals.into_iter().rev().map(|range| (range, "")), now_ms);
        }
        removed_count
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

    fn remove_line(&mut self, line: usize, separator: usize) -> Row {
        if let Some(endings) = &mut self.format.mixed_endings {
            endings.remove(separator);
        }
        self.line_anchors.splice(line..line + 1, 0);
        let removed = self.lines.remove(line);
        self.estimated_bytes = self.estimated_bytes.saturating_sub(removed.len() + 1);
        removed
    }

    fn set_line(&mut self, index: usize, text: Row) {
        let len = text.len();
        let old = self.lines.set(index, text);
        self.update_size(old.len(), len, len);
    }

    fn large_document(&self) -> bool {
        self.estimated_bytes >= FAST_LAYOUT_BYTES || self.lines.len() > FAST_LAYOUT_LINES
    }

    fn update_size(&mut self, removed: usize, added: usize, longest_added: usize) {
        self.estimated_bytes = self.estimated_bytes.saturating_add(added).saturating_sub(removed);
        self.fast_layout |= self.large_document() || longest_added > FAST_LAYOUT_LINE_BYTES;
    }

    fn splice_lines(&mut self, range: Range<usize>, lines: impl IntoIterator<Item = Row>) {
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
        let end = self.replace_text(r.clone(), with);
        if let Some(session) = &mut self.snippet {
            if !session.track(&r, end, self.revision) {
                self.snippet = None;
            }
        }
        end
    }

    fn replace_text(&mut self, r: Range<Pt>, with: &str) -> Pt {
        let pieces: Vec<&str> = with.split('\n').collect();
        self.line_anchors.replace(&r, pieces.len() - 1);

        if pieces.len() - 1 != r.end.line - r.start.line {
            self.splice_endings(r.start.line..r.end.line, pieces.len() - 1);
        }
        if pieces.len() == 1 && r.start.line == r.end.line {
            if let Some(row) = self.lines[r.start.line].edit(r.start.col..r.end.col, with) {
                self.set_line(r.start.line, row);
                return Pt::new(r.start.line, r.start.col + with.chars().count());
            }
        }
        let head = Some((&self.lines[r.start.line], r.start.col));
        let tail = Some((&self.lines[r.end.line], r.end.col));
        if pieces.len() == 1 {
            let inserted = with.chars().count();
            let line = Row::join(head, with, tail);
            if r.start.line == r.end.line {
                self.set_line(r.start.line, line);
            } else {
                self.splice_lines(r.start.line..r.end.line + 1, [line]);
            }
            Pt::new(r.start.line, r.start.col + inserted)
        } else {
            let mut new_lines = Vec::with_capacity(pieces.len());
            new_lines.push(Row::join(head, pieces[0], None));
            for p in &pieces[1..pieces.len() - 1] {
                new_lines.push(Row::from(*p));
            }
            new_lines.push(Row::join(None, pieces[pieces.len() - 1], tail));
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
            line_anchors: self.line_anchors.snapshot(),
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
        if !self.has_active_snippet() {
            self.snippet = None;
        }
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
        self.snippet = None;
        self.revision = self.revision.wrapping_add(1);
        self.line_anchors.restore(&s.line_anchors, &self.lines, &s.lines);
        self.lines = s.lines;
        self.fast_layout = s.fast_layout;
        self.estimated_bytes = s.estimated_bytes;
        self.regions = s.regions;
        self.selection_revision = self.selection_revision.wrapping_add(1);
        self.scroll_y = s.scroll;
        self.scroll_x = s.scroll_x;
        self.format = s.format;
        self.version = s.version;
        self.dirty = self.version != self.saved_version;
        if self.lines.is_empty() {
            self.lines.push_back(Row::from(""));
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
        self.selection_revision = self.selection_revision.wrapping_add(1);
        self.check_snippet_selection();
    }

    pub fn set_single_caret(&mut self, p: Pt) {
        self.last_edit_ms = f64::NEG_INFINITY;
        let p = self.clamp(p);
        self.regions = vec![Region::caret(p)];
        self.selection_revision = self.selection_revision.wrapping_add(1);
        self.check_snippet_selection();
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
                        let head = region.head;
                        if head.col > 0 && self.in_space_indent(head) {
                            let previous_stop = (head.col - 1) / self.indent_size * self.indent_size;
                            return Pt::new(head.line, previous_stop)..head;
                        }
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
        if self.lines[point.line].len() == self.line_len(point.line) {
            return Pt::new(
                point.line,
                if forward {
                    point.col + 1
                } else {
                    point.col - 1
                },
            );
        }
        if self.lines[point.line].is_chunked() {
            let col = self.lines[point.line].grapheme(point.col, forward, false);
            return Pt::new(point.line, col);
        }
        let text = self.line_text(point.line);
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
        let len = self.line_len(point.line);
        if point.col == 0 || point.col == len || len == self.lines[point.line].len() {
            return point;
        }
        if self.lines[point.line].is_chunked() {
            let col = self.lines[point.line].grapheme(point.col, false, true);
            return Pt::new(point.line, col);
        }
        let text = self.line_text(point.line);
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
        let lines: std::collections::BTreeSet<_> = self.regions.iter().flat_map(|region| {
            let range = region.range();
            range.start.line..=range.end.line
        }).collect();
        let lines: Vec<_> = lines.into_iter().collect();
        self.remove_lines(&lines, now_ms);
        let keep = lines.last().copied().unwrap_or(0).min(self.lines.len() - 1);
        self.regions = vec![Region::caret(Pt::new(keep, 0))];
        self.normalize();
    }

    fn remove_lines(&mut self, lines: &[usize], now_ms: f64) {
        self.begin_edit(now_ms, true);
        for &l in lines.iter().rev() {
            if self.lines.len() == 1 {
                self.set_line(0, Row::from(""));
            } else {
                self.remove_line(l, l.min(self.lines.len() - 2));
            }
        }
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
        self.line_anchors.splice(last + 1..last + 1, block.len());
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
            self.set_line(l, Row::from(format!("{}{sep}{add}", self.lines[l])));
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
            self.line_anchors.move_line(a - 1, b);
        } else {
            if b + 1 >= self.lines.len() {
                return;
            }
            let next = self.lines.remove(b + 1);
            self.lines.insert(a, next);
            self.line_anchors.move_line(b + 1, a);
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
        let unit = self.indent_unit();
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

    fn in_space_indent(&self, point: Pt) -> bool {
        self.translate_tabs_to_spaces
            && self.lines[point.line].has_space_prefix(point.col)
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
                    Row::from(format!("{}{rest}", &text[..text.len() - t.len()])),
                );
            } else if t_is_blank(&text) {
                // leave blank lines alone
            } else {
                let indent_len = text.len() - text.trim_start().len();
                self.set_line(
                    l,
                    Row::from(format!(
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
        let range = self.document_range();
        self.regions = vec![Region::sel(range.start, range.end)];
        self.selection_revision = self.selection_revision.wrapping_add(1);
    }

    pub(crate) fn document_range(&self) -> Range<Pt> {
        let last = self.lines.len() - 1;
        Pt::default()..Pt::new(last, self.line_len(last))
    }

    pub(crate) fn plugin_draft(&self) -> Self {
        let mut draft = Self::with_lines(self.lines.clone());
        draft.path = self.path.clone();
        draft.line_anchors = self.line_anchors.clone();
        draft.regions.clone_from(&self.regions);
        draft.snippet.clone_from(&self.snippet);
        draft.lang = self.lang;
        draft.tab_size = self.tab_size;
        draft.indent_size = self.indent_size;
        draft.translate_tabs_to_spaces = self.translate_tabs_to_spaces;
        draft.typing.clone_from(&self.typing);
        draft.format.clone_from(&self.format);
        draft.fast_layout = self.fast_layout;
        draft.revision = self.revision;
        draft.estimated_bytes = self.estimated_bytes;
        draft
    }

    pub(crate) fn clear_plugin_history(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    pub(crate) fn plugin_text_bytes(&self) -> usize {
        self.estimated_bytes
    }

    pub(crate) fn plugin_text(&self) -> String {
        self.text_in(self.document_range())
    }

    pub(crate) fn commit_plugin_draft(&mut self, draft: Self, changed: bool, now_ms: f64) {
        if !changed {
            if self.regions != draft.regions {
                self.set_regions(draft.regions);
            }
            return;
        }
        self.begin_edit(now_ms, true);
        self.lines = draft.lines;
        self.line_anchors = draft.line_anchors;
        self.regions = draft.regions;
        self.selection_revision = self.selection_revision.wrapping_add(1);
        self.snippet = draft.snippet;
        self.format = draft.format;
        self.fast_layout = draft.fast_layout;
        self.estimated_bytes = draft.estimated_bytes;
        self.reveal = draft.reveal;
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
        self.selection_revision = self.selection_revision.wrapping_add(1);
    }

    /// `super+d` — add the next occurrence of the current word/selection.
    pub fn find_under_expand(&mut self, skip: bool) -> Option<usize> {
        let first = self.regions[0];
        if first.is_empty() {
            let range = self.word_at(first.head)?;
            self.regions = vec![Region::sel(range.start, range.end)];
            self.selection_revision = self.selection_revision.wrapping_add(1);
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

#[derive(Default)]
struct ParsedRows {
    partial: Option<ropey::RopeBuilder>,
    lines: Lines,
    endings: Vec<LineEnding>,
    shared: std::collections::HashMap<Box<str>, Row>,
    block: String,
    pending: Vec<PendingRow>,
}

enum PendingRow {
    Ready(Row),
    Packed(Range<u32>),
}

impl ParsedRows {
    const BLOCK_BYTES: usize = 64 * 1024;
    const BLOCK_ROWS: usize = 4096;

    // A row spanning blocks is built directly in persistent chunks.
    fn push_block(&mut self, text: &str, last: bool) {
        for (line, ending) in line_parts(text) {
            if let Some(ending) = ending {
                self.endings.push(ending);
            } else if !last {
                if !line.is_empty() {
                    self.partial.get_or_insert_with(ropey::RopeBuilder::new).append(line);
                }
                break;
            }
            if let Some(mut builder) = self.partial.take() {
                builder.append(line);
                self.push_row(PendingRow::Ready(Row::from_edit(builder.finish())));
            } else {
                self.push_line(line);
            }
        }
        if last {
            self.flush();
        }
    }

    fn push_line(&mut self, line: &str) {
        if line.len() <= 64 {
            if let Some(shared) = self.shared.get(line) {
                self.push_row(PendingRow::Ready(shared.clone()));
                return;
            }
            if self.shared.len() < 512 || line.is_empty() {
                let shared = Row::from(line);
                self.shared.insert(line.into(), shared.clone());
                self.push_row(PendingRow::Ready(shared));
                return;
            }
        }

        // Keep sharing runs of identical rows, including across block boundaries.
        let previous = match self.pending.last() {
            Some(PendingRow::Packed(range))
                if &self.block[range.start as usize..range.end as usize] == line =>
            {
                Some(PendingRow::Packed(range.clone()))
            }
            Some(PendingRow::Ready(row)) if row.matches(line) => {
                Some(PendingRow::Ready(row.clone()))
            }
            None => self
                .lines
                .back()
                .filter(|row| row.matches(line))
                .cloned()
                .map(PendingRow::Ready),
            _ => None,
        };
        if let Some(row) = previous {
            self.push_row(row);
            return;
        }
        if line.len() >= Self::BLOCK_BYTES {
            self.push_row(PendingRow::Ready(Row::from(line)));
            return;
        }
        if self.block.len() + line.len() + 1 > Self::BLOCK_BYTES {
            self.flush();
        }
        let start = self.block.len() as u32;
        self.block.push_str(line);
        let end = self.block.len() as u32;
        self.block.push('\n');
        self.push_row(PendingRow::Packed(start..end));
    }

    fn push_row(&mut self, row: PendingRow) {
        match row {
            PendingRow::Ready(row) if self.pending.is_empty() => self.lines.push_back(row),
            _ => self.pending.push(row),
        }
        if self.pending.len() == Self::BLOCK_ROWS {
            self.flush();
        }
    }

    fn flush(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        let block = Row::from_contiguous(std::mem::take(&mut self.block).into_boxed_str());
        self.lines.extend(self.pending.drain(..).map(|row| match row {
            PendingRow::Ready(row) => row,
            PendingRow::Packed(range) => block.subrow(range),
        }));
    }
}
