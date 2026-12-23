use crate::buffer::{DocumentVersion, Lines, Pt, Region, Row};
use regex::{Regex, RegexBuilder};
use regex_syntax::hir::{Class, Hir, HirKind, Look};
use std::ops::Range;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver},
    Arc,
};

pub(crate) const MATCH_LIMIT: usize = 100_000;
const SEARCH_BLOCK_BYTES: usize = 1 << 20;
const MAX_OVERLAP_LINES: usize = 8;

#[derive(Clone, Copy)]
enum Scope {
    Line,
    Bounded(usize),
    Document,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Query {
    pub text: String,
    pub regex: bool,
    pub case: bool,
    pub word: bool,
}

impl Query {
    pub(crate) fn by_line(&self, regex: &Regex) -> bool {
        matches!(self.scope(regex), Scope::Line)
    }

    fn scope(&self, regex: &Regex) -> Scope {
        if !self.regex {
            return scope_for_newlines(Some(newlines(&self.text)));
        }
        // A row boundary behaves like LF for line anchors and word boundaries.
        let Ok(hir) = regex_syntax::ParserBuilder::new()
            .case_insensitive(!self.case)
            .multi_line(true)
            .build()
            .parse(regex.as_str())
        else {
            return Scope::Document;
        };
        let assertions = hir.properties().look_set();
        if assertions.contains(Look::Start) || assertions.contains(Look::End) {
            return Scope::Document;
        }
        let scope = scope_for_newlines(max_newlines(&hir));
        if matches!(scope, Scope::Bounded(_)) && hir.properties().minimum_len() == Some(0) {
            // Empty matches need the regex iterator's adjacent-match handling.
            return Scope::Document;
        }
        scope
    }

    pub fn compile(&self) -> Result<Regex, regex::Error> {
        let mut pattern = if self.regex {
            self.text.clone()
        } else {
            regex::escape(&self.text)
        };
        if self.word {
            pattern = format!(r"\b(?:{pattern})\b");
        }
        RegexBuilder::new(&pattern)
            .case_insensitive(!self.case)
            .multi_line(true)
            .build()
    }
}

fn newlines(text: &str) -> usize {
    text.matches('\n').count()
}

fn scope_for_newlines(count: Option<usize>) -> Scope {
    match count {
        Some(0) => Scope::Line,
        Some(count @ 1..=MAX_OVERLAP_LINES) => Scope::Bounded(count),
        _ => Scope::Document,
    }
}

fn max_newlines(hir: &Hir) -> Option<usize> {
    match hir.kind() {
        HirKind::Literal(text) => Some(text.0.iter().filter(|&&byte| byte == b'\n').count()),
        HirKind::Class(Class::Unicode(class)) => Some(usize::from(
            class
                .ranges()
                .iter()
                .any(|range| (range.start()..=range.end()).contains(&'\n')),
        )),
        HirKind::Class(Class::Bytes(class)) => Some(usize::from(
            class
                .ranges()
                .iter()
                .any(|range| (range.start()..=range.end()).contains(&b'\n')),
        )),
        HirKind::Repetition(repetition) => match max_newlines(&repetition.sub)? {
            0 => Some(0),
            count => count.checked_mul(repetition.max? as usize),
        },
        HirKind::Alternation(branches) => branches
            .iter()
            .try_fold(0, |max, branch| Some(max.max(max_newlines(branch)?))),
        kind => kind
            .subs()
            .iter()
            .try_fold(0usize, |sum, part| sum.checked_add(max_newlines(part)?)),
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Key {
    pub document: DocumentVersion,
    pub query: Query,
    pub selection: Option<Range<Pt>>,
}

pub struct Match {
    pub region: Region,
    bytes: Range<usize>,
}

pub struct Matches {
    pub items: Vec<Match>,
    pub limited: bool,
    by_line: bool,
    is_regex: bool,
    regex: Regex,
    selected_lines: Option<(Pt, Lines)>,
}

#[derive(Clone, Copy)]
pub enum Navigation {
    AtOrAfter(Pt),
    After(Pt),
    Before(Pt),
}

impl Matches {
    pub fn index_of(&self, range: Range<Pt>) -> Option<usize> {
        let index = self
            .items
            .partition_point(|hit| hit.region.range().start < range.start);
        self.items
            .get(index)
            .filter(|hit| hit.region.range() == range)
            .map(|_| index)
    }

    pub fn navigate(&self, direction: Navigation) -> Option<usize> {
        let len = self.items.len();
        if len == 0 {
            return None;
        }
        let index = match direction {
            Navigation::AtOrAfter(point) => self
                .items
                .partition_point(|hit| hit.region.range().start < point),
            Navigation::After(point) => self
                .items
                .partition_point(|hit| hit.region.range().start <= point),
            Navigation::Before(point) => {
                let before = self.items.partition_point(|hit| {
                    let range = hit.region.range();
                    range.end <= point && range.start < point
                });
                before + len - 1
            }
        };
        Some(index % len)
    }

    pub fn replacements<'a>(
        &'a self,
        hits: &'a [Match],
        lines: &'a Lines,
        pattern: &'a str,
        preserve_case: bool,
    ) -> impl Iterator<Item = (Range<Pt>, String)> + 'a {
        let (first_row, lines) = self
            .selected_lines
            .as_ref()
            .map_or((0, lines), |(start, lines)| (start.line, lines));
        let needs_source = if self.is_regex {
            pattern.contains('$')
        } else {
            preserve_case
        };
        let document = (needs_source && !self.by_line)
            .then(|| document_text(lines, &AtomicBool::new(false)).unwrap());
        let (mut cached_line, mut scratch) = (None, String::new());
        hits.iter().rev().map(move |hit| {
            let range = hit.region.range();
            if !needs_source {
                return (range, pattern.to_owned());
            }
            let source = if let Some(text) = &document {
                text
            } else {
                let line = &lines[range.start.line - first_row];
                if line.is_chunked() {
                    if cached_line != Some(range.start.line) {
                        scratch.clear();
                        scratch.reserve(line.len());
                        scratch.extend(line.parts(false));
                        cached_line = Some(range.start.line);
                    }
                    scratch.as_str()
                } else {
                    line
                }
            };
            let replacement = if self.is_regex {
                let mut output = String::new();
                if let Some(captures) = self.regex.captures_at(source, hit.bytes.start) {
                    captures.expand(pattern, &mut output);
                }
                output
            } else {
                match_case(&source[hit.bytes.clone()], pattern)
            };
            (range, replacement)
        })
    }
}

fn match_case(source: &str, replacement: &str) -> String {
    let mut letters = source
        .chars()
        .filter(|c| c.is_uppercase() || c.is_lowercase());
    let Some(first) = letters.next() else {
        return replacement.to_owned();
    };
    let (all_upper, all_lower) = letters.fold((true, true), |(upper, lower), c| {
        (upper && c.is_uppercase(), lower && c.is_lowercase())
    });
    if first.is_uppercase() && all_upper {
        replacement.to_uppercase()
    } else if first.is_lowercase() && all_lower {
        replacement.to_lowercase()
    } else if first.is_uppercase() && all_lower {
        let mut chars = replacement.chars();
        chars
            .next()
            .into_iter()
            .flat_map(char::to_uppercase)
            .chain(chars.flat_map(char::to_lowercase))
            .collect()
    } else {
        replacement.to_owned()
    }
}

/// Report the byte range and document position from one logical line.
pub(crate) fn line_matches<'a>(
    regex: &'a Regex,
    line: &'a str,
    row: usize,
) -> impl Iterator<Item = (Range<usize>, Region)> + 'a {
    let (mut previous, mut column) = (0, 0);
    regex.find_iter(line).map(move |hit| {
        column += line[previous..hit.start()].chars().count();
        let start = Pt::new(row, column);
        column += line[hit.range()].chars().count();
        previous = hit.end();
        (hit.range(), Region::sel(start, Pt::new(row, column)))
    })
}

struct TextPositions<'a> {
    text: &'a str,
    previous: usize,
    point: Pt,
}

impl<'a> TextPositions<'a> {
    fn new(text: &'a str, start: usize, row: usize) -> Self {
        Self {
            text,
            previous: start,
            point: Pt::new(row, 0),
        }
    }

    fn advance(&mut self, byte: usize) -> Pt {
        let span = &self.text[self.previous..byte];
        if let Some((earlier, tail)) = span.rsplit_once('\n') {
            self.point.line += 1 + newlines(earlier);
            self.point.col = tail.chars().count();
        } else {
            self.point.col += span.chars().count();
        }
        self.previous = byte;
        self.point
    }
}

fn row_runs(lines: &Lines) -> impl Iterator<Item = (usize, &Row, &Row)> {
    let mut rows = lines.iter().enumerate().peekable();
    std::iter::from_fn(move || {
        let (index, first) = rows.next()?;
        let mut last = first;
        while rows.peek().is_some_and(|(_, next)| last.followed_by(next)) {
            last = rows.next().unwrap().1;
        }
        Some((index, first, last))
    })
}

fn append_run(text: &mut String, first: &Row, last: &Row, cancel: &AtomicBool) -> bool {
    if std::ptr::eq(first, last) {
        for part in first.parts(false) {
            if cancel.load(Ordering::Relaxed) {
                return false;
            }
            text.push_str(part);
        }
    } else {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        text.push_str(first.text_through(last));
    }
    true
}

fn scan_rows(
    lines: &Lines,
    regex: &Regex,
    cancel: &AtomicBool,
    mut record: impl FnMut(Range<usize>, Region) -> bool,
) {
    let mut scratch = String::new();
    let mut last_miss: Option<&Row> = None;
    for (row, first, last) in row_runs(lines) {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        if std::ptr::eq(first, last) {
            if last_miss.is_some_and(|miss| first.ptr_eq(miss)) {
                continue;
            }
            let mut hits = line_matches(regex, first.contiguous(&mut scratch), row).peekable();
            if hits.peek().is_none() {
                last_miss = Some(first);
            }
            for (bytes, region) in hits {
                if !record(bytes, region) {
                    return;
                }
            }
            continue;
        }
        let text = first.text_through(last);
        // Pre-filter entire runs. On matching runs, short haystacks keep the
        // regex engine's per-match work low even when every row has a hit.
        if regex.is_match(text) {
            for (index, line) in text.split('\n').enumerate() {
                for (bytes, region) in line_matches(regex, line, row + index) {
                    if !record(bytes, region) {
                        return;
                    }
                }
            }
        }
    }
}

fn scan_overlapping_blocks(
    lines: &Lines,
    regex: &Regex,
    overlap: usize,
    cancel: &AtomicBool,
    mut record: impl FnMut(Range<usize>, Region) -> bool,
) {
    let mut runs = row_runs(lines).peekable();
    let mut text = String::new();
    let (mut next_byte, mut previous_end) = (0usize, 0usize);
    while let Some(&(first_row, _, _)) = runs.peek() {
        text.clear();
        // Preserve left context for line anchors and word boundaries.
        if first_row != 0 {
            text.push('\n');
        }
        let start = text.len();
        let base = next_byte - start;
        while let Some((_, first, last)) = runs.next() {
            if !append_run(&mut text, first, last, cancel) {
                return;
            }
            if runs.peek().is_none() {
                break;
            }
            text.push('\n');
            if text.len() >= SEARCH_BLOCK_BYTES {
                break;
            }
        }
        let owned_end = text.len();
        next_byte = base + owned_end;
        // Starts belong to the owned rows. Extra rows let their matches finish.
        if let Some(&(next_row, _, _)) = runs.peek() {
            let end = lines.len().min(next_row + overlap);
            for index in next_row..end {
                if index != next_row {
                    text.push('\n');
                }
                let row = &lines[index];
                if !append_run(&mut text, row, row, cancel) {
                    return;
                }
            }
        }

        let mut positions = TextPositions::new(&text, start, first_row);
        let mut offset = start.max(previous_end.saturating_sub(base));
        while offset < owned_end {
            let Some(hit) = regex.find_at(&text, offset) else {
                break;
            };
            if hit.start() >= owned_end {
                break;
            }
            offset = hit.end();
            previous_end = base + offset;
            let region = Region::sel(positions.advance(hit.start()), positions.advance(hit.end()));
            if !record(base + hit.start()..previous_end, region) {
                return;
            }
        }
    }
}

fn matches(
    lines: &Lines,
    query: &Query,
    cancel: &AtomicBool,
) -> Result<Option<Matches>, regex::Error> {
    let regex = query.compile()?;
    let scope = query.scope(&regex);
    let mut items = Vec::new();
    let mut limited = false;
    let mut record = |bytes, region| {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        if items.len() == MATCH_LIMIT {
            limited = true;
            return false;
        }
        items.push(Match { region, bytes });
        true
    };
    match scope {
        Scope::Line => scan_rows(lines, &regex, cancel, record),
        Scope::Bounded(overlap) => scan_overlapping_blocks(lines, &regex, overlap, cancel, record),
        Scope::Document => {
            let Some(text) = document_text(lines, cancel) else {
                return Ok(None);
            };
            let mut rows = lines.iter();
            let mut line_end = rows.next().map_or(0, crate::buffer::Row::len);
            let (mut previous, mut point) = (0, Pt::default());
            let mut position = |byte: usize| {
                while byte > line_end {
                    previous = line_end + 1;
                    point = Pt::new(point.line + 1, 0);
                    line_end = previous + rows.next().unwrap().len();
                }
                point.col += text[previous..byte].chars().count();
                previous = byte;
                point
            };
            for hit in regex.find_iter(&text) {
                let region = Region::sel(position(hit.start()), position(hit.end()));
                if !record(hit.range(), region) {
                    break;
                }
            }
        }
    }
    if cancel.load(Ordering::Relaxed) {
        return Ok(None);
    }
    Ok(Some(Matches {
        items,
        limited,
        by_line: matches!(scope, Scope::Line),
        is_regex: query.regex,
        regex,
        selected_lines: None,
    }))
}

pub(crate) fn document_text(lines: &Lines, cancel: &AtomicBool) -> Option<String> {
    let mut bytes = lines.len().saturating_sub(1);
    for row in lines {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        bytes += row.len();
    }
    let mut text = String::with_capacity(bytes);
    for (index, first, last) in row_runs(lines) {
        if index != 0 {
            text.push('\n');
        }
        if !append_run(&mut text, first, last, cancel) {
            return None;
        }
    }
    Some(text)
}

type Outcome = Result<Option<Matches>, regex::Error>;

struct Worker {
    stop: Arc<AtomicBool>,
    result: Receiver<Outcome>,
}

struct Request {
    lines: crate::buffer::Lines,
    query: Query,
    selection_start: Option<Pt>,
    ctx: egui::Context,
}

fn search_snapshot(lines: Lines, query: &Query, start: Option<Pt>, cancel: &AtomicBool) -> Outcome {
    let mut result = matches(&lines, query, cancel)?;
    if let (Some(start), Some(result)) = (start, &mut result) {
        let shift = |point: Pt| {
            let col = if point.line == 0 {
                start.col + point.col
            } else {
                point.col
            };
            Pt::new(start.line + point.line, col)
        };
        for hit in &mut result.items {
            hit.region = Region::sel(shift(hit.region.anchor), shift(hit.region.head));
        }
        result.selected_lines = Some((start, lines));
    }
    Ok(result)
}

#[derive(Default)]
pub struct Search {
    pub key: Option<Key>,
    pub matches: Option<Matches>,
    pub error: Option<String>,
    pub index: Option<usize>,
    pub cancelled: bool,
    pub(crate) selection: Option<(DocumentVersion, Range<Pt>)>,
    pub(crate) in_selection: bool,
    navigation: Option<Navigation>,
    worker: Option<Worker>,
    pending: Option<Request>,
}

impl Search {
    pub fn current_index(&self, regions: &[Region]) -> Option<usize> {
        let [region] = regions else { return None };
        let matches = self.matches.as_ref()?;
        let range = region.range();
        self.index
            .filter(|&index| matches.items[index].region.range() == range)
            .or_else(|| {
                if region.is_empty() {
                    None
                } else {
                    matches.index_of(range)
                }
            })
    }

    pub fn is_for_document(&self, document: DocumentVersion) -> bool {
        self.key
            .as_ref()
            .is_some_and(|key| key.document == document)
    }

    pub fn start(&mut self, key: Key, buffer: &crate::buffer::Buffer, ctx: &egui::Context) {
        self.cancel();
        self.cancelled = false;
        self.key = Some(key.clone());
        self.matches = None;
        self.index = None;
        self.error = None;
        if key.query.text.is_empty() || key.selection.as_ref().is_some_and(Range::is_empty) {
            return;
        }
        let lines = key.selection.clone().map_or_else(
            || buffer.lines().clone(),
            |range| buffer.lines_in(range),
        );
        let selection_start = key.selection.map(|range| range.start);
        if lines.len() < 4096 && lines.iter().all(|line| line.len() < 1024) {
            self.store(search_snapshot(
                lines,
                &key.query,
                selection_start,
                &AtomicBool::new(false),
            ));
            return;
        }
        self.pending = Some(Request {
            lines,
            query: key.query,
            selection_start,
            ctx: ctx.clone(),
        });
        self.start_pending();
    }

    fn start_pending(&mut self) {
        if self.worker.is_some() {
            return;
        }
        let Some(request) = self.pending.take() else {
            return;
        };
        let stop = Arc::new(AtomicBool::new(false));
        let token = Arc::clone(&stop);
        let (send, result) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let result = search_snapshot(request.lines, &request.query, request.selection_start, &token);
            let _ = send.send(result);
            request.ctx.request_repaint();
        });
        self.worker = Some(Worker { stop, result });
    }

    pub fn cancel(&mut self) {
        self.cancelled = self.is_running();
        self.navigation = None;
        self.pending = None;
        if let Some(worker) = &self.worker {
            worker.stop.store(true, Ordering::Relaxed);
        }
    }

    pub fn clear(&mut self) {
        self.clear_results();
        self.selection = None;
        self.in_selection = false;
    }

    pub(crate) fn clear_results(&mut self) {
        self.cancel();
        self.key = None;
        self.matches = None;
        self.index = None;
        self.error = None;
    }

    pub fn request_navigation(&mut self, direction: Navigation) {
        self.navigation = Some(direction);
    }

    pub fn take_navigation(&mut self) -> Option<(usize, Region)> {
        if self.is_running() {
            return None;
        }
        let direction = self.navigation.take()?;
        let matches = self.matches.as_ref()?;
        let index = matches.navigate(direction)?;
        Some((index, matches.items[index].region))
    }

    pub fn is_running(&self) -> bool {
        self.pending.is_some()
            || self
                .worker
                .as_ref()
                .is_some_and(|worker| !worker.stop.load(Ordering::Relaxed))
    }

    pub fn poll(&mut self) {
        let Some(worker) = &self.worker else { return };
        let result = worker.result.try_recv();
        if matches!(result, Err(mpsc::TryRecvError::Empty)) {
            return;
        }
        if !worker.stop.load(Ordering::Relaxed) {
            match result {
                Ok(result) => self.store(result),
                Err(_) => self.error = Some("Search worker stopped".to_owned()),
            }
        }
        self.worker = None;
        self.start_pending();
    }

    fn store(&mut self, result: Result<Option<Matches>, regex::Error>) {
        match result {
            Ok(results) => self.matches = results,
            Err(error) => self.error = Some(error.to_string()),
        }
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows<'a>(lines: impl IntoIterator<Item = &'a str>) -> Lines {
        lines.into_iter().map(crate::buffer::Row::from).collect()
    }

    #[test]
    fn clear_discards_a_worker_result_already_in_transit() {
        let query = Query { text: "x".into(), regex: false, case: true, word: false };
        let stop = Arc::new(AtomicBool::new(false));
        let (sender, result) = mpsc::sync_channel(1);
        let mut search = Search::default();
        search.worker = Some(Worker { stop: stop.clone(), result });
        sender.send(matches(&rows(["x"]), &query, &stop)).unwrap();
        search.clear();
        search.poll();
        assert!(search.worker.is_none());
        assert!(search.matches.is_none() && search.key.is_none());
    }

    #[test]
    fn small_selection_in_a_wide_row_keeps_capture_offsets_without_flattening() {
        let prefix = "前".repeat(30_000);
        let settings = crate::prefs::Settings::default();
        let buffer = crate::buffer::Buffer::from_text(&format!("{prefix}键=42尾"), &settings);
        let start = Pt::new(0, 30_000);
        let range = start..Pt::new(0, 30_004);
        let query = Query {
            text: "^键=(\\d+)$".into(),
            regex: true,
            case: true,
            word: false,
        };
        let mut search = Search::default();
        search.start(
            Key {
                document: DocumentVersion { tab: 1, generation: 1, revision: 0 },
                query,
                selection: Some(range.clone()),
            },
            &buffer,
            &egui::Context::default(),
        );
        assert!(!search.is_running());
        let result = search.matches.as_ref().unwrap();
        assert_eq!(result.items.len(), 1);
        assert_eq!(
            result.replacements(&result.items, buffer.lines(), "$1", false).next(),
            Some((range, "42".into())),
        );
        assert!(buffer.lines()[0].is_chunked_without_copy());
    }

    #[test]
    fn regex_captures_and_zero_width_matches_map_to_document_positions() {
        let query = Query {
            text: "^(?P<key>\\p{L}+):\\n(\\w+)$".into(),
            regex: true,
            case: true,
            word: false,
        };
        let source = rows(["键:", "value", "键:", "other"]);
        let results = matches(&source, &query, &AtomicBool::new(false)).unwrap().unwrap();
        assert_eq!(results.items.len(), 2);
        let first = &results.items[0];
        assert_eq!(first.region.range(), Pt::new(0, 0)..Pt::new(1, 5));
        assert_eq!(
            results.replacements(&results.items[..1], &source, "$key=$2", false).next().unwrap().1,
            "键=value"
        );

        let query = Query {
            text: "$".into(),
            ..query
        };
        let results = matches(&rows(["e\u{301}", "👩‍🔬"]), &query, &AtomicBool::new(false))
            .unwrap()
            .unwrap();
        assert_eq!(
            results
                .items
                .iter()
                .map(|hit| hit.region.head)
                .collect::<Vec<_>>(),
            [Pt::new(0, 2), Pt::new(1, 3)]
        );
    }

    #[test]
    fn invalid_regex_reports_an_error_and_cancelled_search_has_no_results() {
        let query = Query {
            text: "[".into(),
            regex: true,
            case: true,
            word: false,
        };
        assert!(matches(&rows(["line"]), &query, &AtomicBool::new(false)).is_err());
        let query = Query {
            text: "line".into(),
            ..query
        };
        assert!(matches(&rows(["line"]), &query, &AtomicBool::new(true))
            .unwrap()
            .is_none());
    }

    #[test]
    fn literal_search_includes_all_lines_and_counts_eof_once() {
        let token = AtomicBool::new(false);
        let query = Query {
            text: "x".into(),
            regex: false,
            case: true,
            word: false,
        };
        let count = |lines| matches(&rows(lines), &query, &token).unwrap().unwrap().items.len();
        assert_eq!(count(["x ax bx cx", "x"]), 5);
        assert_eq!(count(["first", "x"]), 1);
    }

    #[test]
    fn literal_match_preserves_case_without_a_document_copy() {
        let query = Query {
            text: "target".into(),
            regex: false,
            case: false,
            word: true,
        };
        let source = rows(["中文 TARGET targeted"]);
        let results = matches(&source, &query, &AtomicBool::new(false))
            .unwrap()
            .unwrap();
        assert!(results.by_line);
        assert_eq!(results.items.len(), 1);
        assert_eq!(
            results.items[0].region.range(),
            Pt::new(0, 3)..Pt::new(0, 9)
        );
        assert_eq!(
            results.replacements(&results.items, &source, "result", true).next().unwrap().1,
            "RESULT"
        );
    }

    #[test]
    fn regex_row_search_agrees_with_document_search_at_boundaries() {
        let text = "é foo\n\n中文\nFoo\nfoo!\n";
        let source = rows(text.split('\n'));
        let point = |byte| Pt::new(
            text[..byte].bytes().filter(|&b| b == b'\n').count(),
            text[..byte].rsplit('\n').next().unwrap().chars().count(),
        );
        for (pattern, by_line) in [
            (r"^$|(?P<word>\bfoo\b)$", true),
            (r"[\p{L}\t]+|$", true),
            (r"(?Rm)^|$", true),
            (r"\B|\b{start-half}", true),
            (r"\Aé|\z", false),
            (r"(?-m:^foo$)", false),
            (r"(?s:foo.*中文)", false),
            (r"\s+|中文", false),
            (r"\x0A|foo", false),
        ] {
            let query = Query { text: pattern.into(), regex: true, case: false, word: false };
            let results = matches(&source, &query, &AtomicBool::new(false)).unwrap().unwrap();
            assert_eq!(results.by_line, by_line, "{pattern}");
            let regex = query.compile().unwrap();
            let mut expected = regex.captures_iter(text).map(|captures| {
                let hit = captures.get(0).unwrap();
                let mut replacement = String::new();
                captures.expand("<$0|$word|$$>", &mut replacement);
                (point(hit.start())..point(hit.end()), replacement)
            }).collect::<Vec<_>>();
            expected.reverse();
            let actual: Vec<_> = results
                .replacements(&results.items, &source, "<$0|$word|$$>", false)
                .collect();
            assert_eq!(actual, expected, "{pattern}");
        }
    }

    #[test]
    fn searching_wide_rows_leaves_their_contiguous_cache_empty() {
        let wide = "界".repeat(30_000) + "标记";
        let source = rows([&wide, "锚点"]);
        for pattern in [r"标记$", r"标记\n锚点"] {
            let query = Query { text: pattern.into(), regex: true, case: true, word: false };
            let results = matches(&source, &query, &AtomicBool::new(false)).unwrap().unwrap();
            assert_eq!(results.items.len(), 1);
            assert_eq!(results.items[0].region.range().start, Pt::new(0, 30_000));
            assert!(results.replacements(&results.items, &source, "$0", false)
                .next().unwrap().1.starts_with("标记"));
            assert!(source[0].is_chunked_without_copy());
        }
    }

    #[test]
    fn packed_row_matches_keep_row_relative_bytes_for_capture_replacement() {
        let padding = "α".repeat(70);
        let text = format!("{padding} first\r\n{padding} second\r\n{padding} third");
        let buffer = crate::buffer::Buffer::from_text(&text, &crate::prefs::Settings::default());
        let lines = buffer.lines();
        assert!(lines[0].followed_by(&lines[1]));
        let query = Query {
            text: "(first|second|third)$".into(),
            regex: true,
            case: true,
            word: false,
        };
        let results = matches(lines, &query, &AtomicBool::new(false))
            .unwrap()
            .unwrap();
        let replacements = results
            .replacements(&results.items, lines, "<$1>", false)
            .collect::<Vec<_>>();
        assert_eq!(
            replacements,
            [
                (Pt::new(2, 71)..Pt::new(2, 76), "<third>".into()),
                (Pt::new(1, 71)..Pt::new(1, 77), "<second>".into()),
                (Pt::new(0, 71)..Pt::new(0, 76), "<first>".into()),
            ]
        );
    }

    #[test]
    fn bounded_search_preserves_greediness_and_offsets_across_blocks() {
        let padding = "a".repeat(1023) + "\n";
        let edge = "b".repeat(1021) + "α\n";
        let text = padding.repeat(SEARCH_BLOCK_BYTES / 1024 - 1) + &edge + "α\nα\nα\n";
        let buffer = crate::buffer::Buffer::from_text(&text, &crate::prefs::Settings::default());
        let lines = buffer.lines();
        for pattern in [r"α\nα", r"α(?:\nα){1,2}", r"^α\nα$", r"α\n^$"] {
            let query = Query {
                text: pattern.into(),
                regex: true,
                case: true,
                word: false,
            };
            let regex = query.compile().unwrap();
            assert!(matches!(query.scope(&regex), Scope::Bounded(_)));
            let results = matches(lines, &query, &AtomicBool::new(false))
                .unwrap()
                .unwrap();
            let actual: Vec<_> = results.items.iter().map(|hit| hit.bytes.clone()).collect();
            let expected: Vec<_> = regex.find_iter(&text).map(|hit| hit.range()).collect();
            assert_eq!(actual, expected, "{pattern}");
            let replacements = results
                .replacements(&results.items, lines, "<$0>", false)
                .map(|(_, value)| value)
                .collect::<Vec<_>>();
            let expected = expected
                .into_iter()
                .rev()
                .map(|range| format!("<{}>", &text[range]))
                .collect::<Vec<_>>();
            assert_eq!(replacements, expected, "{pattern}");
        }
    }
}
