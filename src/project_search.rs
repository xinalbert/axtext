//! Read-only background search over folder roots and paged files.

mod preview;
pub(crate) use preview::{valid_query as valid_preview_query, Preview};

use crate::buffer::{DocumentVersion, Lines, Pt, Region};
use crate::file_io::{self, Encoding, FileStamp};
use crate::search::{document_text, line_matches, Query};
use globset::{GlobBuilder, GlobMatcher};
use ignore::WalkBuilder;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, TryRecvError},
    Arc,
};

const MAX_FILE_BYTES: u64 = 32 << 20;
const MAX_RESULTS: usize = 2_000;

pub(crate) type OpenFiles = Vec<(PathBuf, DocumentVersion, Lines)>;

#[derive(Clone)]
pub(crate) enum Source {
    Open(DocumentVersion),
    Preview(Preview),
    Disk {
        stamp: FileStamp,
        encoding: Encoding,
    },
}

pub(crate) struct Hit {
    pub region: Region,
    pub snippet: String,
    pub page_offset: Option<u64>,
}

pub(crate) struct FileMatches {
    pub path: PathBuf,
    pub label: PathBuf,
    pub source: Source,
    pub hits: Vec<Hit>,
}

#[derive(Default)]
pub(crate) struct Results {
    pub files: Vec<FileMatches>,
    pub count: usize,
    pub skipped: usize,
    pub limited: bool,
}

struct Worker {
    cancel: Arc<AtomicBool>,
    result: Receiver<Result<Option<Results>, String>>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub(crate) struct Search {
    pub results: Option<Results>,
    pub error: Option<String>,
    pub cancelled: bool,
    worker: Option<Worker>,
}

impl Search {
    pub fn running(&self) -> bool {
        self.worker.is_some()
    }

    pub fn start(
        &mut self,
        roots: Vec<PathBuf>,
        open: OpenFiles,
        query: Query,
        filter: &str,
        fallback: Encoding,
        ctx: egui::Context,
    ) {
        if self.running() || roots.is_empty() || query.text.is_empty() {
            return;
        }
        *self = Self::default();
        let regex = match query.compile() {
            Ok(regex) => regex,
            Err(error) => {
                self.error = Some(error.to_string());
                return;
            }
        };
        let filter = filter.trim();
        let filter = if filter.is_empty() {
            None
        } else {
            match GlobBuilder::new(filter).literal_separator(true).build() {
                Ok(glob) => Some((glob.compile_matcher(), !filter.contains('/'))),
                Err(error) => {
                    self.error = Some(error.to_string());
                    return;
                }
            }
        };
        self.spawn(ctx, move |cancel| {
            Ok(scan(
                &roots,
                open,
                (&regex, query.by_line(&regex)),
                filter.as_ref(),
                fallback,
                cancel,
            ))
        });
    }

    fn spawn(
        &mut self,
        ctx: egui::Context,
        scan: impl FnOnce(&AtomicBool) -> Result<Option<Results>, String> + Send + 'static,
    ) {
        let (send, result) = mpsc::sync_channel(1);
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        std::thread::spawn(move || {
            let _ = send.send(scan(&stop));
            ctx.request_repaint();
        });
        self.worker = Some(Worker { cancel, result });
    }

    pub fn cancel(&mut self) {
        if let Some(worker) = &self.worker {
            worker.cancel.store(true, Ordering::Relaxed);
            self.cancelled = true;
        }
    }

    pub fn poll(&mut self) {
        let Some(worker) = &self.worker else { return };
        match worker.result.try_recv() {
            Ok(results) => {
                if !self.cancelled {
                    match results {
                        Ok(results) => self.results = results,
                        Err(error) => self.error = Some(error),
                    }
                }
            }
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => self.error = Some("search worker stopped".into()),
        }
        self.worker = None;
    }
}

fn scan(
    roots: &[PathBuf],
    open: OpenFiles,
    (regex, by_line): (&regex::Regex, bool),
    filter: Option<&(GlobMatcher, bool)>,
    fallback: Encoding,
    cancel: &AtomicBool,
) -> Option<Results> {
    let mut open: HashMap<_, _> = open
        .into_iter()
        .map(|(path, version, lines)| (path.canonicalize().unwrap_or(path), (version, lines)))
        .collect();
    let mut seen = HashSet::new();
    let mut results = Results::default();
    for requested_root in roots {
        let root = requested_root
            .canonicalize()
            .unwrap_or_else(|_| requested_root.clone());
        'entries: for entry in WalkBuilder::new(&root).require_git(false).build() {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let Ok(entry) = entry else {
                results.skipped += 1;
                continue;
            };
            if !entry.file_type().is_some_and(|kind| kind.is_file()) {
                continue;
            }
            let path = entry.into_path();
            let relative = path.strip_prefix(&root).unwrap_or(&path);
            if let Some((glob, basename)) = filter {
                let target = if *basename {
                    relative.file_name().map(Path::new).unwrap_or(relative)
                } else {
                    relative
                };
                if !glob.is_match(target) {
                    continue;
                }
            }
            if !seen.insert(path.clone()) {
                continue;
            }

            let (region_source, hits) = if let Some((version, lines)) = open.remove(&path) {
                let mut bytes = 0;
                for (index, line) in lines.iter().enumerate() {
                    if cancel.load(Ordering::Relaxed) {
                        return None;
                    }
                    bytes += line.len() + usize::from(index != 0);
                    if bytes as u64 > MAX_FILE_BYTES {
                        results.skipped += 1;
                        continue 'entries;
                    }
                }
                let hits = if by_line {
                    let rows = lines.iter().map(|row| row.slice(0, usize::MAX).1);
                    collect_line_hits(rows, regex, &mut results, cancel)?
                } else {
                    let text = document_text(&lines, cancel)?;
                    collect_hits(&text, regex, &mut results, cancel)?
                };
                (Source::Open(version), hits)
            } else {
                let Ok((bytes, stamp, _)) = file_io::read_file_up_to(&path, cancel, MAX_FILE_BYTES)
                else {
                    results.skipped += 1;
                    continue;
                };
                let encoding = crate::editorconfig::Rules::for_path(&path)
                    .encoding
                    .unwrap_or(fallback);
                let Ok((text, encoding, _)) = file_io::decode(&bytes, None, encoding) else {
                    results.skipped += 1;
                    continue;
                };
                if text.contains('\0') {
                    results.skipped += 1;
                    continue;
                }
                let hits = if by_line {
                    let lines = crate::buffer::line_parts(&text).map(|(line, _)| line);
                    collect_line_hits(lines, regex, &mut results, cancel)?
                } else {
                    let text = crate::buffer::normalize_newlines(&text);
                    collect_hits(&text, regex, &mut results, cancel)?
                };
                (Source::Disk { stamp, encoding }, hits)
            };
            if !hits.is_empty() {
                let label = if roots.len() == 1 {
                    relative.to_owned()
                } else {
                    requested_root
                        .file_name()
                        .map(Path::new)
                        .unwrap_or(requested_root)
                        .join(relative)
                };
                results.files.push(FileMatches {
                    path,
                    label,
                    source: region_source,
                    hits,
                });
            }
            if results.limited {
                break;
            }
        }
        if results.limited {
            break;
        }
    }
    results
        .files
        .sort_by(|a, b| a.label.cmp(&b.label).then_with(|| a.path.cmp(&b.path)));
    (!cancel.load(Ordering::Relaxed)).then_some(results)
}

fn collect_line_hits(
    lines: impl IntoIterator<Item = impl AsRef<str>>,
    regex: &regex::Regex,
    results: &mut Results,
    cancel: &AtomicBool,
) -> Option<Vec<Hit>> {
    let mut hits = Vec::new();
    'lines: for (row, line) in lines.into_iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let line = line.as_ref();
        for (bytes, region) in line_matches(regex, line, row) {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            if results.count == MAX_RESULTS {
                results.limited = true;
                break 'lines;
            }
            hits.push(Hit {
                region,
                snippet: snippet(line, bytes.start),
                page_offset: None,
            });
            results.count += 1;
        }
    }
    Some(hits)
}

fn snippet(line: &str, start: usize) -> String {
    let preview_start = line[..start]
        .char_indices()
        .rev()
        .nth(60)
        .map_or(0, |(offset, _)| offset);
    let mut preview = line[preview_start..].chars().take_while(|&ch| ch != '\n');
    let mut snippet = String::new();
    if preview_start > 0 {
        snippet.push('…');
    }
    snippet.extend(preview.by_ref().take(160));
    if preview.next().is_some() {
        snippet.push('…');
    }
    snippet
}

fn collect_hits(
    text: &str,
    regex: &regex::Regex,
    results: &mut Results,
    cancel: &AtomicBool,
) -> Option<Vec<Hit>> {
    let mut hits = Vec::new();
    let mut positions = Positions::default();
    for found in regex.find_iter(text) {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        if results.count == MAX_RESULTS {
            results.limited = true;
            break;
        }
        let (start, line_start) = positions.advance(text, found.start());
        let snippet = snippet(&text[line_start..], found.start() - line_start);
        hits.push(Hit {
            region: Region::sel(start, positions.advance(text, found.end()).0),
            snippet,
            page_offset: None,
        });
        results.count += 1;
    }
    Some(hits)
}

#[derive(Default)]
struct Positions {
    cursor: usize,
    line_start: usize,
    point: Pt,
}

impl Positions {
    fn advance(&mut self, text: &str, byte: usize) -> (Pt, usize) {
        for (offset, _) in text[self.cursor..byte].match_indices('\n') {
            self.line_start = self.cursor + offset + 1;
            self.point.line += 1;
        }
        if self.line_start > self.cursor {
            self.point.col = text[self.line_start..byte].chars().count();
        } else {
            self.point.col += text[self.cursor..byte].chars().count();
        }
        self.cursor = byte;
        (self.point, self.line_start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_search_combines_roots_and_open_text_with_ignore_and_path_filters() {
        use std::fs;
        let temp = tempfile::tempdir().unwrap();
        let first = temp.path().join("first");
        let second = temp.path().join("second");
        let nested = first.join("nested");
        fs::create_dir_all(&nested).unwrap();
        fs::create_dir(&second).unwrap();
        fs::write(first.join(".gitignore"), "ignored.rs\n").unwrap();
        fs::write(first.join("ignored.rs"), "target").unwrap();
        fs::write(first.join("excluded.txt"), "target").unwrap();
        fs::write(first.join("binary.rs"), b"target\0").unwrap();
        let dirty = nested.join("open.rs");
        fs::write(&dirty, "on disk").unwrap();
        fs::write(second.join("disk.rs"), "first\r\n中文 target\rthird").unwrap();
        let roots = vec![first, nested, second];
        let version = DocumentVersion {
            tab: 1,
            generation: 2,
            revision: 3,
        };
        let lines = [crate::buffer::Row::from("unsaved target")].into_iter().collect();
        let open = vec![(dirty, version, lines)];
        let regex = Query {
            text: "target".into(),
            regex: false,
            case: false,
            word: false,
        }
        .compile()
        .unwrap();
        let glob = GlobBuilder::new("*.rs")
            .literal_separator(true)
            .build()
            .unwrap();
        let results = scan(
            &roots,
            open,
            (&regex, true),
            Some(&(glob.compile_matcher(), true)),
            Encoding::Utf8,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(results.count, 2);
        assert_eq!(results.skipped, 1);
        let [open, disk] = &results.files[..] else {
            panic!("expected two files")
        };
        assert!(matches!(open.source, Source::Open(found) if found == version));
        assert_eq!(open.hits[0].snippet, "unsaved target");
        assert!(matches!(
            disk.source,
            Source::Disk {
                encoding: Encoding::Utf8,
                ..
            }
        ));
        assert_eq!(disk.hits[0].region.range(), Pt::new(1, 3)..Pt::new(1, 9));
    }

    #[test]
    fn project_search_cancellation_and_match_boundaries() {
        let regex = regex::Regex::new("target\n").unwrap();
        let cancel = AtomicBool::new(false);
        let mut results = Results::default();
        let text = "中文 target\n".repeat(MAX_RESULTS + 1);
        let hits = collect_hits(&text, &regex, &mut results, &cancel).unwrap();
        assert_eq!(hits.len(), MAX_RESULTS);
        assert!(results.limited);
        assert_eq!(hits[1].region.range(), Pt::new(1, 3)..Pt::new(2, 0));
        cancel.store(true, Ordering::Relaxed);
        assert!(collect_hits(&text, &regex, &mut Results::default(), &cancel).is_none());
    }
}
