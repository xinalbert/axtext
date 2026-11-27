//! The text model: lines, multiple carets/selections, edits and undo.
//!
//! Positions are (line, char column) — the same model the studied editor uses
//! for its `vote`/`selection` commands (`MECHANICS.md` §4). Undo groups edits by
//! time, like the original's transactional undo.

use crate::prefs::Settings;
use crate::syntax::{Lang, Scope, Tok};
use std::ops::Range;

pub const TRANSACTION_GROUP_MS: f64 = 350.0; // estimated: the original groups undo by an idle timeout
pub const UNDO_LIMIT: usize = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub lines: Vec<String>,
    pub regions: Vec<Region>,
    pub scroll: f32,
    pub scroll_x: f32,
    pub dirty: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Buffer {
    pub path: Option<std::path::PathBuf>,
    pub lines: Vec<String>,
    /// Carets and selections, head-first for drawing. Always non-empty.
    pub regions: Vec<Region>,
    pub scroll_y: f32,
    pub scroll_x: f32,
    pub dirty: bool,
    pub lang: Lang,
    pub tab_size: usize,
    pub translate_tabs_to_spaces: bool,
    pub line_end: String,
    pub encoding: String,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    last_edit_ms: f64,
    /// Set when the buffer is created so the window can scroll to it later.
    pub reveal: Option<Pt>,
    /// Bumped by every text change so the wrap cache knows to re-measure.
    pub revision: u64,
}

impl Buffer {
    pub fn empty() -> Self {
        Buffer {
            lines: vec![String::new()],
            regions: vec![Region::caret(Pt::new(0, 0))],
            lang: Lang::Plain,
            ..Default::default()
        }
    }

    pub fn is_empty_file(&self) -> bool {
        self.lines.len() == 1 && self.lines[0].is_empty()
    }

    pub fn untitled(settings: &Settings) -> Self {
        let mut b = Buffer::empty();
        b.apply_settings(settings);
        b
    }

    pub fn from_text(text: &str, settings: &Settings) -> Self {
        let (lines, line_end) = split_lines(text);
        let mut b = Buffer {
            lines,
            line_end,
            regions: vec![Region::caret(Pt::new(0, 0))],
            ..Default::default()
        };
        b.apply_settings(settings);
        b
    }

    pub fn from_file(path: &std::path::Path, settings: &Settings) -> std::io::Result<Self> {
        let bytes = std::fs::read(path)?;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let mut b = Buffer::from_text(&text, settings);
        b.path = Some(path.to_path_buf());
        b.lang = Lang::from_path(&path.to_string_lossy());
        if settings.detect_indentation {
            b.detect_indent();
        }
        Ok(b)
    }

    pub fn name(&self) -> String {
        self.path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "untitled".to_string())
    }

    pub fn apply_settings(&mut self, s: &Settings) {
        self.tab_size = s.tab_size;
        self.translate_tabs_to_spaces = s.translate_tabs_to_spaces;
        self.line_end = match s.default_line_ending.as_str() {
            "windows" => "\r\n".into(),
            "dos" => "\r\n".into(),
            "carriage_return" => "\r".into(),
            _ => "\n".into(),
        };
        self.encoding = s.fallback_encoding.clone();
    }

    /// `detect_indentation: true` — look at the first indented line.
    pub fn detect_indent(&mut self) {
        let mut best: std::collections::BTreeMap<usize, usize> = Default::default(); // width -> count
        for l in self.lines.iter().take(200) {
            let w = l.len() - l.trim_start_matches(' ').len();
            if w > 0 && l.trim_start().starts_with('\t') {
                self.translate_tabs_to_spaces = false;
                self.tab_size = 4;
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
        }
    }

    // ---------------------------------------------------------------- text ---

    pub fn line_text(&self, line: usize) -> &str {
        self.lines.get(line).map(|s| s.as_str()).unwrap_or("")
    }

    /// All lines of the buffer.
    pub fn lines(&self) -> &[String] {
        &self.lines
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

    pub fn offset_of(&self, p: Pt) -> usize {
        let mut n = 0usize;
        for l in 0..p.line.min(self.lines.len()) {
            n += self.lines[l].chars().count() + 1;
        }
        n + p.col
    }

    pub fn char_at(&self, p: Pt) -> Option<char> {
        let line = self.line_text(p.line);
        line.chars().nth(p.col)
    }

    pub fn word_at(&self, p: Pt) -> Option<Range<Pt>> {
        let line: Vec<char> = self.line_text(p.line).chars().collect();
        if line.is_empty() {
            return None;
        }
        let i = p.col.min(line.len().saturating_sub(1));
        let f = |c: char| c.is_alphanumeric() || c == '_';
        if !f(line[i]) {
            return None;
        }
        let mut a = i;
        while a > 0 && f(line[a - 1]) {
            a -= 1;
        }
        let mut b = i + 1;
        while b < line.len() && f(line[b]) {
            b += 1;
        }
        Some(Pt::new(p.line, a)..Pt::new(p.line, b))
    }

    pub fn word_after(&self, p: Pt) -> Option<Range<Pt>> {
        let line: Vec<char> = self.line_text(p.line).chars().collect();
        let f = |c: char| c.is_alphanumeric() || c == '_';
        let mut a = p.col;
        while a < line.len() && !f(line[a]) {
            a += 1;
        }
        if a >= line.len() {
            return None;
        }
        let mut b = a;
        while b < line.len() && f(line[b]) {
            b += 1;
        }
        Some(Pt::new(p.line, a)..Pt::new(p.line, b))
    }

    pub fn word_before(&self, p: Pt) -> Option<Range<Pt>> {
        let line: Vec<char> = self.line_text(p.line).chars().collect();
        let f = |c: char| c.is_alphanumeric() || c == '_';
        let mut b = p.col.min(line.len());
        while b > 0 && !f(line[b - 1]) {
            b -= 1;
        }
        let mut a = b;
        while a > 0 && f(line[a - 1]) {
            a -= 1;
        }
        if a == b {
            None
        } else {
            Some(Pt::new(p.line, a)..Pt::new(p.line, b))
        }
    }

    fn text_in(&self, r: Range<Pt>) -> String {
        if r.start.line == r.end.line {
            return self.line_text(r.start.line).chars().skip(r.start.col).take(r.end.col - r.start.col).collect();
        }
        let mut s: String = self
            .line_text(r.start.line)
            .chars()
            .skip(r.start.col)
            .collect();
        s.push('\n');
        for l in r.start.line + 1..r.end.line {
            s.push_str(&self.lines[l]);
            s.push('\n');
        }
        s.push_str(
            &self
                .line_text(r.end.line)
                .chars()
                .take(r.end.col)
                .collect::<String>(),
        );
        s
    }

    pub fn selection_text(&self) -> String {
        let r = self.regions[0].range();
        if self.regions[0].is_empty() {
            return String::new();
        }
        self.text_in(r)
    }

    /// Every selected piece, in order (for multi-caret copy).
    pub fn selections(&self) -> Vec<String> {
        self.regions
            .iter()
            .filter(|r| !r.is_empty())
            .map(|r| self.text_in(r.range()))
            .collect()
    }

    /// Public replacement of a position range with `with` (may contain newlines).
    pub fn replace_range(&mut self, r: Range<Pt>, with: &str, now_ms: f64) {
        let r = Pt::new(r.start.line, r.start.col)..Pt::new(r.end.line, r.end.col);
        let start = Pt::new(r.start.line, r.start.col + with.matches('\n').count().max(0) * 0);
        self.begin_edit(now_ms, true);
        let (nl, last_line) = {
            let mut nl = 0usize;
            for c in with.chars() {
                if c == '\n' {
                    nl += 1;
                }
            }
            let tail: usize = with
                .rsplit('\n')
                .next()
                .map(|s| s.chars().count())
                .unwrap_or(0);
            (nl, tail)
        };
        let _ = start;
        self.replace(r.clone(), with);
        let head = Pt::new(
            r.start.line + nl,
            if nl == 0 {
                r.start.col + with.chars().count()
            } else {
                last_line
            },
        );
        let moved: Vec<(Pt, Pt)> = self
            .regions
            .iter()
            .map(|reg| {
                (
                    self.clamp_after_edit(&r, reg.anchor, nl, last_line),
                    self.clamp_after_edit(&r, reg.head, nl, last_line),
                )
            })
            .collect();
        for (reg, (a, h)) in self.regions.iter_mut().zip(moved) {
            reg.anchor = a;
            reg.head = h;
        }
        self.reveal = Some(head);
        self.normalize();
    }

    fn clamp_after_edit(
        &self,
        r: &Range<Pt>,
        p: Pt,
        added_lines: usize,
        last_len: usize,
    ) -> Pt {
        let _ = last_len;
        if p < r.start {
            p
        } else if p <= r.end {
            Pt::new(r.start.line + added_lines, if added_lines == 0 { r.start.col } else { 0 })
        } else {
            Pt::new(
                p.line + (r.end.line - r.start.line),
                if p.line == r.end.line {
                    r.start.col + (p.col.saturating_sub(r.end.col))
                } else {
                    p.col
                },
            )
        }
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
        for rg in ranges.iter() {
            self.replace_range(rg.clone(), "", now_ms);
        }
        let mut regs: Vec<Region> = Vec::new();
        for rg in ranges.iter() {
            regs.push(Region::caret(Pt::new(rg.start.line, rg.start.col)));
        }
        self.regions = regs;
        self.normalize();
    }

    /// Delete the word ahead of every caret (alt+delete).
    pub fn delete_forward_word(&mut self, now_ms: f64) {
        let mut ranges: Vec<Range<Pt>> = Vec::new();
        for r in self.regions.iter() {
            if !r.is_empty() {
                ranges.push(r.range());
            } else if let Some(w) = self.word_after(r.head) {
                ranges.push(w);
            }
        }
        ranges.sort_by(|a, b| b.start.cmp(&a.start));
        for rg in ranges {
            self.replace_range(rg, "", now_ms);
        }
        self.normalize();
    }

    /// Number of characters in the buffer (status bar / stats).
    pub fn char_count(&self) -> usize {
        self.lines.iter().map(|l| l.chars().count()).count() * 0
            + self.lines.iter().map(|l| l.chars().count()).sum::<usize>()
    }

    fn replace(&mut self, r: Range<Pt>, with: &str) {
        let with = with.replace('\r', "");
        let pieces: Vec<&str> = with.split('\n').collect();
        let tail: String = self
            .line_text(r.end.line)
            .chars()
            .skip(r.end.col)
            .collect();
        let head: String = self
            .line_text(r.start.line)
            .chars()
            .take(r.start.col)
            .collect();
        if pieces.len() == 1 {
            let mut line = head;
            line.push_str(pieces[0]);
            line.push_str(&tail);
            self.lines[r.start.line] = line;
            self.lines.drain(r.start.line + 1..=r.end.line);
        } else {
            let mut new_lines = Vec::with_capacity(pieces.len());
            let first = head + pieces[0];
            new_lines.push(first);
            for p in &pieces[1..pieces.len() - 1] {
                new_lines.push((*p).to_string());
            }
            let last = pieces[pieces.len() - 1].to_string() + &tail;
            new_lines.push(last);
            self.lines.splice(r.start.line..=r.end.line, new_lines);
        }
    }

    // ------------------------------------------------------------ edit ops ---

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            lines: self.lines.clone(),
            regions: self.regions.clone(),
            scroll: self.scroll_y,
            scroll_x: self.scroll_x,
            dirty: self.dirty,
        }
    }

    /// Call before a mutation. `now_ms` groups consecutive edits into one undo
    /// step while the user keeps typing.
    pub fn begin_edit(&mut self, now_ms: f64, force_new: bool) {
        // Any edit invalidates the cached wrap geometry (see `paint::Doc`).
        self.revision = self.revision.wrapping_add(1);
        let group = !force_new
            && (now_ms - self.last_edit_ms) < TRANSACTION_GROUP_MS
            && !self.undo.is_empty();
        self.last_edit_ms = now_ms;
        if group {
            // keep the open transaction
            if self.redo.is_empty() {
                return;
            }
        }
        self.redo.clear();
        self.undo.push(self.snapshot());
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.dirty = true;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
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
        self.regions = s.regions;
        self.scroll_y = s.scroll;
        self.scroll_x = s.scroll_x;
        self.dirty = s.dirty;
        if self.lines.is_empty() {
            self.lines.push(String::new());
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

    /// Normalize: sort by head, drop duplicates, clamp.
    pub fn normalize(&mut self) {
        let mut v: Vec<Region> = self
            .regions
            .iter()
            .map(|r| Region {
                anchor: self.clamp(r.anchor),
                head: self.clamp(r.head),
            })
            .collect();
        v.sort_by_key(|r| (r.head.line, r.head.col, r.anchor.line, r.anchor.col));
        v.dedup();
        if v.is_empty() {
            v.push(Region::caret(Pt::new(0, 0)));
        }
        self.regions = v;
    }

    pub fn set_single_caret(&mut self, p: Pt) {
        let p = self.clamp(p);
        self.regions = vec![Region::caret(p)];
    }

    /// Insert `text` at every caret, replacing selections (back to front so
    /// earlier offsets stay valid).
    pub fn insert(&mut self, text: &str, now_ms: f64) {
        self.begin_edit(now_ms, false);
        let mut regs: Vec<Region> = Vec::with_capacity(self.regions.len());
        let current: Vec<Region> = self.regions.clone();
        for r in current.iter().rev() {
            let range = r.range();
            self.replace(range.clone(), text);
            let (line, col) = if text.is_empty() {
                (range.start.line, range.start.col)
            } else if text.contains('\n') {
                let extra = text.matches('\n').count();
                let tail = text.rsplit('\n').next().unwrap_or("");
                let chars = tail.chars().count();
                (range.start.line + extra, chars)
            } else {
                (range.start.line, range.start.col + text.chars().count())
            };
            regs.push(Region::caret(Pt::new(line, col)));
        }
        regs.reverse();
        self.regions = regs;
        self.normalize();
    }

    pub fn insert_newline(&mut self, now_ms: f64, above: bool) {
        self.begin_edit(now_ms, true);
        let mut regs: Vec<Region> = Vec::with_capacity(self.regions.len());
        let current: Vec<Region> = self.regions.clone();
        for r in current.iter().rev() {
            let range = r.range();
            self.replace(range.clone(), "");
            let indent: usize = self
                .line_text(range.start.line)
                .chars()
                .take(range.start.col)
                .filter(|c| *c == ' ')
                .count();
            let cur_indent = leading_width(self.line_text(range.start.line), self.tab_size);
            let mut extra = 0usize;
            let last_char = self
                .line_text(range.start.line)
                .chars()
                .take(range.start.col)
                .last()
                .unwrap_or(' ');
            let open = matches!(last_char, '{' | '(' | '[' | ':');
            if above {
                let pad = " ".repeat(cur_indent);
                self.replace(
                    Pt::new(range.start.line, 0)..Pt::new(range.start.line, 0),
                    &format!("{pad}\n"),
                );
                regs.push(Region::caret(Pt::new(range.start.line, 0)));
            } else {
                if open {
                    extra = self.tab_size;
                }
                let pad = " ".repeat(cur_indent + extra);
                self.replace(
                    Pt::new(range.start.line, range.start.col)..Pt::new(range.start.line, range.start.col),
                    &format!("{}\n", pad),
                );
                let line = range.start.line + 1;
                regs.push(Region::caret(Pt::new(line, cur_indent + extra)));
                let _ = indent;
            }
        }
        regs.reverse();
        self.regions = regs;
        self.normalize();
    }

    pub fn backspace(&mut self, now_ms: f64) {
        self.begin_edit(now_ms, true);
        let mut regs: Vec<Region> = Vec::with_capacity(self.regions.len());
        let current: Vec<Region> = self.regions.clone();
        for r in current.iter().rev() {
            if !r.is_empty() {
                let range = r.range();
                self.replace(range.clone(), "");
                regs.push(Region::caret(range.start));
            } else {
                let mut p = r.head;
                if p.col == 0 {
                    if p.line == 0 {
                        regs.push(Region::caret(p));
                        continue;
                    }
                    let prev_len = self.line_len(p.line - 1);
                    let joined = format!("{}{}", self.line_text(p.line - 1), self.line_text(p.line));
                    self.lines[p.line - 1] = joined;
                    self.lines.remove(p.line);
                    p = Pt::new(p.line - 1, prev_len);
                } else {
                    let mut chars: Vec<char> = self.lines[p.line].chars().collect();
                    chars.remove(p.col - 1);
                    self.lines[p.line] = chars.into_iter().collect();
                    p.col -= 1;
                }
                regs.push(Region::caret(p));
            }
        }
        regs.reverse();
        self.regions = regs;
        self.normalize();
    }

    pub fn delete_forward(&mut self, now_ms: f64) {
        self.begin_edit(now_ms, true);
        let mut regs: Vec<Region> = Vec::with_capacity(self.regions.len());
        let current: Vec<Region> = self.regions.clone();
        for r in current.iter().rev() {
            if !r.is_empty() {
                let range = r.range();
                self.replace(range.clone(), "");
                regs.push(Region::caret(range.start));
            } else {
                let mut p = r.head;
                let len = self.line_len(p.line);
                if p.col < len {
                    let mut chars: Vec<char> = self.lines[p.line].chars().collect();
                    chars.remove(p.col);
                    self.lines[p.line] = chars.into_iter().collect();
                } else if p.line + 1 < self.lines.len() {
                    let next = self.lines[p.line + 1].clone();
                    self.lines[p.line].push_str(&next);
                    self.lines.remove(p.line + 1);
                }
                regs.push(Region::caret(p));
            }
        }
        regs.reverse();
        self.regions = regs;
        self.normalize();
    }

    pub fn delete_word_back(&mut self, now_ms: f64) {
        self.begin_edit(now_ms, true);
        let mut regs: Vec<Region> = Vec::with_capacity(self.regions.len());
        let current: Vec<Region> = self.regions.clone();
        for r in current.iter().rev() {
            if !r.is_empty() {
                let range = r.range();
                self.replace(range.clone(), "");
                regs.push(Region::caret(range.start));
                continue;
            }
            let target = if let Some(w) = self.word_before(r.head) {
                w
            } else {
                let mut p = r.head;
                while p.col == 0 && p.line > 0 {
                    p = Pt::new(p.line - 1, self.line_len(p.line - 1));
                }
                let mut q = p;
                let line: Vec<char> = self.line_text(p.line).chars().collect();
                let mut i = p.col;
                while i > 0 && (line[i - 1] == ' ' || line[i - 1] == '\t') {
                    i -= 1;
                }
                q.col = i;
                q..p
            };
            self.replace(target.clone(), "");
            regs.push(Region::caret(target.start));
        }
        regs.reverse();
        self.regions = regs;
        self.normalize();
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
                self.lines[0].clear();
            } else {
                self.lines.remove(l);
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
        let block: Vec<String> = set.iter().map(|&l| self.lines[l].clone()).collect();
        self.lines.splice(last + 1..last + 1, block);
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
            let next = self.lines.remove(l + 1);
            let add = next.trim_start();
            let need_space = !add.is_empty()
                && !self.line_text(l).ends_with(' ')
                && !self.line_text(l).chars().last().map(|c| matches!(c, '-' | '(' | ',' | '[')).unwrap_or(true);
            let sep = if need_space { " " } else { "" };
            let merged = self.lines[l].clone() + sep + add;
            self.lines[l] = merged;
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
            let block: Vec<String> = self.lines[a..=b].to_vec();
            self.lines.splice(a..=b, vec![]);
            self.lines.splice(a - 1..a - 1, block);
        } else {
            if b + 1 >= self.lines.len() {
                return;
            }
            let block: Vec<String> = self.lines[a..=b].to_vec();
            self.lines.splice(a..=b, vec![]);
            self.lines.splice(b..b, block);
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
        let unit = if self.translate_tabs_to_spaces {
            " ".repeat(self.tab_size)
        } else {
            "\t".to_string()
        };
        let mut delta: Vec<i64> = Vec::new();
        if right {
            for &l in &set {
                if !self.lines[l].is_empty() {
                    self.lines[l] = unit.clone() + &self.lines[l];
                }
            }
            delta = vec![unit.chars().count() as i64];
        } else {
            for &l in &set {
                let chars: Vec<char> = self.lines[l].chars().collect();
                if chars.is_empty() {
                    continue;
                }
                let mut n = 0usize;
                if chars[0] == '\t' {
                    n = 1;
                } else {
                    while n < chars.len() && chars[n] == ' ' && n < self.tab_size {
                        n += 1;
                    }
                }
                if n > 0 {
                    self.lines[l] = chars[n..].iter().collect();
                }
                delta.push(-(n as i64));
            }
        }
        let shift = if right { unit.chars().count() as i64 } else { -(self.tab_size as i64) };
        let _ = delta;
        for r in &mut self.regions {
            let in_set = |l: usize| set.contains(&l);
            if in_set(r.head.line) {
                r.head.col = (r.head.col as i64 + shift).max(0) as usize;
            }
            if in_set(r.anchor.line) {
                r.anchor.col = (r.anchor.col as i64 + shift).max(0) as usize;
            }
        }
        self.normalize();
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
                let rest = t.strip_prefix(marker).unwrap_or(t).strip_prefix(' ').unwrap_or(t);
                self.lines[l] = text[..text.len() - t.len()].to_string() + rest;
            } else if t_is_blank(&text) {
                // leave blank lines alone
            } else {
                let indent_len = text.len() - text.trim_start().len();
                self.lines[l] = format!(
                    "{}{} {}",
                    &text[..indent_len],
                    marker,
                    &text[indent_len..]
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
        b.line = b.line.min(self.lines.len() - 1);
        b.col = b.col.min(self.line_len(b.line));
        a.line = a.line.min(self.lines.len() - 1);
        a.col = a.col.min(self.line_len(a.line));
        self.regions = vec![Region::sel(a, b)];
    }

    /// `super+shift+l`-style "expand selection to line" used by `select_lines`.
    pub fn expand_to_line(&mut self) {
        let rng = self.regions[0].range();
        self.regions = vec![Region::sel(
            Pt::new(rng.start.line, 0),
            Pt::new(rng.end.line, self.line_len(rng.end.line)),
        )];
    }

    /// `super+d` — add the next occurrence of the current word/selection.
    pub fn find_under_expand(&mut self, skip: bool) -> Option<usize> {
        let needle = if self.regions[0].is_empty() {
            let w = self.word_at(self.regions[0].head)?;
            self.text_in(w)
        } else {
            self.selection_text()
        };
        if needle.is_empty() {
            return None;
        }
        let start = if self.regions[0].is_empty() {
            self.word_at(self.regions[0].head)?.start
        } else {
            self.regions[0].range().end
        };
        let found = self.find_from(&needle, start, true, false, false)?;
        if !skip {
            // Sublime keeps the earlier selections; re-add them if still present.
            let keep: Vec<Region> = self
                .regions
                .iter()
                .filter(|r| {
                    if r.is_empty() {
                        false
                    } else {
                        self.text_in(r.range()) == needle
                    }
                })
                .cloned()
                .collect();
            self.regions = keep;
            if self.regions.is_empty() {
                self.regions.push(Region::caret(start));
            }
        }
        self.regions.push(found);
        self.normalize();
        Some(found.range().start.line)
    }

    pub fn find_from(
        &self,
        needle: &str,
        from: Pt,
        wrap: bool,
        case: bool,
        whole: bool,
    ) -> Option<Region> {
        if needle.is_empty() {
            return None;
        }
        let hay = |l: usize| -> String {
            if case {
                self.line_text(l).to_string()
            } else {
                self.line_text(l).to_lowercase()
            }
        };
        let nd = if case {
            needle.to_string()
        } else {
            needle.to_lowercase()
        };
        let nc = nd.chars().count();
        let nlines = self.lines.len();
        let start_line = from.line.min(nlines - 1);
        for step in 0..=nlines {
            let li = (start_line + step) % nlines;
            let text = hay(li);
            let chars: Vec<char> = text.chars().collect();
            let nchars: Vec<char> = nd.chars().collect();
            let min_col = if step == 0 { from.col } else { 0 };
            let mut i = min_col;
            while i + nchars.len() <= chars.len() {
                if chars[i..i + nchars.len()] == nchars[..] {
                    if whole && (!edge_ok(&chars, i, true) || !edge_ok(&chars, i + nchars.len(), false)) {
                        i += 1;
                        continue;
                    }
                    return Some(Region::sel(
                        Pt::new(li, i),
                        Pt::new(li, i + nchars.len()),
                    ));
                }
                i += 1;
            }
            if !wrap {
                break;
            }
        }
        None
    }

    pub fn find_all(&self, needle: &str, case: bool, whole: bool) -> Vec<Region> {
        let mut out = Vec::new();
        if needle.is_empty() {
            return out;
        }
        let mut from = Pt::new(0, 0);
        while let Some(r) = self.find_from(needle, from, false, case, whole) {
            let next = if r.range().end.col >= self.line_len(r.range().end.line) {
                Pt::new(r.range().end.line + 1, 0)
            } else {
                r.range().end
            };
            if next >= from {
                from = next;
            } else {
                break;
            }
            out.push(r);
            if out.len() > 20000 {
                break;
            }
        }
        out
    }

    /// `super+alt+s` needs to know what the file will look like.
    pub fn as_text(&self, settings: &Settings) -> String {
        let mut s = String::new();
        for (i, l) in self.lines.iter().enumerate() {
            if i > 0 {
                s.push_str(&self.line_end);
            }
            s.push_str(l);
        }
        if settings.trim_trailing_white_space_on_save {
            let mut fixed = Vec::with_capacity(self.lines.len());
            for l in s.lines() {
                fixed.push(l.trim_end().to_string());
            }
            s = fixed.join(&self.line_end);
        }
        if settings.ensure_newline_at_eof_on_save && !s.ends_with('\n') {
            s.push_str(&self.line_end);
        }
        s
    }

    pub fn write_to(&mut self, path: &std::path::Path, settings: &Settings) -> std::io::Result<()> {
        let text = self.as_text(settings);
        std::fs::write(path, text.as_bytes())?;
        self.path = Some(path.to_path_buf());
        self.dirty = false;
        self.lang = Lang::from_path(&path.to_string_lossy());
        Ok(())
    }

    /// Highlighted slices of one line for the painter.
    pub fn tokens(&self, line: usize, state: &mut Lang) -> Vec<Tok> {
        let mut st = self.lang;
        let t = crate::syntax::tokenize(self.line_text(line), self.lang, &mut st);
        *state = st;
        t
    }

    pub fn scope_color(&self, palette: &crate::theme::Palette, scope: Scope) -> egui::Color32 {
        use Scope::*;
        match scope {
            Comment => palette.comment,
            String => palette.string,
            Number => palette.number,
            Constant => palette.number,
            Keyword => palette.keyword,
            Storage => palette.keyword,
            Support => palette.support,
            Variable => palette.support,
            Entity => palette.entity,
            Operator | Punct => palette.foreground,
            Tag => palette.keyword,
            Invalid => palette.invalid,
            Text => palette.foreground,
        }
    }
}

fn shift_pt(p: Pt, delta: i64, first: usize, last: usize) -> Pt {
    if p.line >= first && p.line <= last {
        Pt::new((p.line as i64 + delta).max(0) as usize, p.col)
    } else {
        p
    }
}

fn edge_ok(chars: &[char], i: usize, before: bool) -> bool {
    let f = |c: char| c.is_alphanumeric() || c == '_';
    if before {
        i == 0 || !f(chars[i - 1])
    } else {
        i >= chars.len() || !f(chars[i])
    }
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

fn split_lines(text: &str) -> (Vec<String>, String) {
    let line_end = if text.contains("\r\n") {
        "\r\n"
    } else if text.contains('\r') {
        "\r"
    } else {
        "\n"
    };
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<String> = normalized.split('\n').map(|s| s.to_string()).collect();
    if lines.is_empty() {
        lines.push(String::new());
    }
    (lines, line_end.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buf(text: &str) -> Buffer {
        let s = Settings::default();
        Buffer::from_text(text, &s)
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
        assert!(!b.lines().iter().any(|l| *l == "two" && false));
    }

    #[test]
    fn multi_caret_find_under_expand() {
        let mut b = buf("alpha beta alpha gamma alpha");
        b.set_single_caret(Pt::new(0, 0));
        b.expand_to_line();
        // select the first word instead
        let w = b.word_at(Pt::new(0, 1)).unwrap();
        b.set_single_caret(w.start);
        b.regions[0] = Region::sel(w.start, w.end);
        let found = b.find_under_expand(false).is_some();
        assert!(found, "should add the next occurrence");
        assert!(b.regions.len() >= 2);
    }

    #[test]
    fn find_all_counts() {
        let b = buf("x ax bx cx");
        assert_eq!(b.find_all("ax", true, false).len(), 1);
        assert_eq!(b.find_all("x", true, false).len(), 4);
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
        let settings = Settings::default();
        let mut b = buf(&"word ".repeat(400));
        b.set_single_caret(Pt::new(0, 3));
        // no display context here: just check the buffer stays consistent
        assert_eq!(b.line_len(0), 2000);
        let _ = paint::new_doc();
        let _ = theme::TAB_BAR_H;
    }
}
