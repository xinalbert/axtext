use crate::buffer::{DocumentVersion, Pt, Region};
use regex::{Regex, RegexBuilder};
use std::ops::Range;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver},
    Arc,
};

const MATCH_LIMIT: usize = 100_000;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Query {
    pub text: String,
    pub regex: bool,
    pub case: bool,
    pub word: bool,
}

impl Query {
    pub(crate) fn by_line(&self) -> bool {
        !self.regex && !self.text.is_empty() && !self.text.contains('\n')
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Key {
    pub document: DocumentVersion,
    pub query: Query,
}

pub struct Match {
    pub region: Region,
    bytes: Range<usize>,
}

pub struct Matches {
    pub items: Vec<Match>,
    pub limited: bool,
    text: Option<String>,
    regex: Regex,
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

    pub fn replacement(
        &self,
        hit: &Match,
        pattern: &str,
        regex: bool,
        preserve_case: bool,
        source_line: &str,
    ) -> String {
        if regex {
            let mut output = String::new();
            if let Some(captures) = self
                .text
                .as_ref()
                .and_then(|text| self.regex.captures_at(text, hit.bytes.start))
            {
                captures.expand(pattern, &mut output);
            }
            output
        } else if preserve_case {
            let text = self.text.as_deref().unwrap_or(source_line);
            match_case(&text[hit.bytes.clone()], pattern)
        } else {
            pattern.to_owned()
        }
    }
}

fn match_case(source: &str, replacement: &str) -> String {
    let mut letters = source
        .chars()
        .filter(|c| c.is_uppercase() || c.is_lowercase());
    let Some(first) = letters.next() else {
        return replacement.to_owned();
    };
    let tail: Vec<_> = letters.collect();
    if first.is_uppercase() && tail.iter().all(|c| c.is_uppercase()) {
        replacement.to_uppercase()
    } else if first.is_lowercase() && tail.iter().all(|c| c.is_lowercase()) {
        replacement.to_lowercase()
    } else if first.is_uppercase() && tail.iter().all(|c| c.is_lowercase()) {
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

fn matches<I>(lines: I, query: &Query, cancel: &AtomicBool) -> Result<Option<Matches>, regex::Error>
where
    I: IntoIterator,
    I::Item: AsRef<str>,
    I::IntoIter: Clone,
{
    let regex = query.compile()?;
    let lines = lines.into_iter();
    if query.by_line() {
        let mut items = Vec::new();
        let mut limited = false;
        'lines: for (row, line) in lines.enumerate() {
            if cancel.load(Ordering::Relaxed) {
                return Ok(None);
            }
            for (bytes, region) in line_matches(&regex, line.as_ref(), row) {
                if cancel.load(Ordering::Relaxed) {
                    return Ok(None);
                }
                if items.len() == MATCH_LIMIT {
                    limited = true;
                    break 'lines;
                }
                items.push(Match { region, bytes });
            }
        }
        return Ok(Some(Matches {
            items,
            limited,
            text: None,
            regex,
        }));
    }
    let mut bytes = 0usize;
    for line in lines.clone() {
        if cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
        bytes += line.as_ref().len() + 1;
    }
    let mut text = String::with_capacity(bytes.saturating_sub(1));
    let mut starts = Vec::with_capacity(lines.size_hint().0);
    for line in lines {
        if cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
        if !starts.is_empty() {
            text.push('\n');
        }
        starts.push(text.len());
        text.push_str(line.as_ref());
    }
    let mut items = Vec::new();
    let mut previous = (0, Pt::default());
    let mut position = |byte: usize| {
        let line = starts
            .partition_point(|start| *start <= byte)
            .saturating_sub(1);
        let col = if line == previous.1.line {
            previous.1.col + text[previous.0..byte].chars().count()
        } else {
            text[starts[line]..byte].chars().count()
        };
        let point = Pt::new(line, col);
        previous = (byte, point);
        point
    };
    let mut limited = false;
    for hit in regex.find_iter(&text) {
        if cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
        if items.len() == MATCH_LIMIT {
            limited = true;
            break;
        }
        let region = Region::sel(position(hit.start()), position(hit.end()));
        items.push(Match {
            region,
            bytes: hit.range(),
        });
    }
    let text = (!items.is_empty()).then_some(text);
    Ok(Some(Matches {
        items,
        limited,
        text,
        regex,
    }))
}

type Outcome = Result<Option<Matches>, regex::Error>;

struct Worker {
    stop: Arc<AtomicBool>,
    result: Receiver<Outcome>,
}

struct Request {
    lines: crate::buffer::Lines,
    query: Query,
    ctx: egui::Context,
}

#[derive(Default)]
pub struct Search {
    pub key: Option<Key>,
    pub matches: Option<Matches>,
    pub error: Option<String>,
    pub index: Option<usize>,
    pub cancelled: bool,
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
        if key.query.text.is_empty() {
            return;
        }
        if buffer.lines().len() < 4096 && buffer.lines().iter().all(|line| line.len() < 1024) {
            self.store(matches(
                buffer.lines().iter(),
                &key.query,
                &AtomicBool::new(false),
            ));
            return;
        }
        self.pending = Some(Request {
            lines: buffer.lines().clone(),
            query: key.query,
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
            let result = matches(request.lines.iter(), &request.query, &token);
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

    #[test]
    fn a_zero_match_search_releases_its_text() {
        let query = Query { text: "absent".into(), regex: false, case: true, word: false };
        let results = matches(["first line", "second line"], &query, &AtomicBool::new(false))
            .unwrap().unwrap();
        assert!(results.items.is_empty());
        assert!(results.text.is_none());
    }

    #[test]
    fn clear_discards_a_worker_result_already_in_transit() {
        let query = Query { text: "x".into(), regex: false, case: true, word: false };
        let stop = Arc::new(AtomicBool::new(false));
        let (sender, result) = mpsc::sync_channel(1);
        let mut search = Search::default();
        search.worker = Some(Worker { stop: stop.clone(), result });
        sender.send(matches(["x"], &query, &stop)).unwrap();
        search.clear();
        search.poll();
        assert!(search.worker.is_none());
        assert!(search.matches.is_none() && search.key.is_none());
    }

    #[test]
    fn regex_captures_and_zero_width_matches_map_to_document_positions() {
        let query = Query {
            text: "^(?P<key>\\p{L}+):\\n(\\w+)$".into(),
            regex: true,
            case: true,
            word: false,
        };
        let results = matches(
            ["键:", "value", "键:", "other"],
            &query,
            &AtomicBool::new(false),
        )
        .unwrap()
        .unwrap();
        assert_eq!(results.items.len(), 2);
        let first = &results.items[0];
        assert_eq!(first.region.range(), Pt::new(0, 0)..Pt::new(1, 5));
        assert_eq!(
            results.replacement(first, "$key=$2", true, false, ""),
            "键=value"
        );

        let query = Query {
            text: "$".into(),
            ..query
        };
        let results = matches(["e\u{301}", "👩‍🔬"], &query, &AtomicBool::new(false))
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
        assert!(matches(["line"], &query, &AtomicBool::new(false)).is_err());
        let query = Query {
            text: "line".into(),
            ..query
        };
        assert!(matches(["line"], &query, &AtomicBool::new(true))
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
        let count = |lines| matches(lines, &query, &token).unwrap().unwrap().items.len();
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
        let source = "中文 TARGET targeted";
        let results = matches([source], &query, &AtomicBool::new(false))
            .unwrap()
            .unwrap();
        assert!(results.text.is_none());
        assert_eq!(results.items.len(), 1);
        assert_eq!(
            results.items[0].region.range(),
            Pt::new(0, 3)..Pt::new(0, 9)
        );
        assert_eq!(
            results.replacement(&results.items[0], "result", false, true, source),
            "RESULT"
        );
    }
}
