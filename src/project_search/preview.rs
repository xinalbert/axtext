use super::{snippet, FileMatches, Hit, Positions, Results, Search, Source, MAX_RESULTS};
use crate::buffer::{normalize_newlines, Region};
use crate::file_io::{self, Encoding, FileStamp, PAGE_BYTES};
use crate::search::Query;
use regex::Regex;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

const MAX_QUERY_CHARS: usize = 4_096;

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Preview {
    pub tab: u64,
    pub path: PathBuf,
    pub stamp: FileStamp,
    pub encoding: Encoding,
}

impl Preview {
    pub(crate) fn supports_search(&self) -> bool {
        matches!(
            self.encoding,
            Encoding::Utf8
                | Encoding::Utf8Bom
                | Encoding::Utf16Le
                | Encoding::Utf16Be
                | Encoding::Windows1252
                | Encoding::Latin1
        )
    }
}

impl Search {
    pub(crate) fn start_preview(
        &mut self,
        preview: Preview,
        text: String,
        case: bool,
        ctx: egui::Context,
    ) {
        if self.running() || !preview.supports_search() || !valid_query(&text) {
            return;
        }
        *self = Self::default();
        let query = Query {
            text,
            case,
            regex: false,
            word: false,
        };
        let regex = match query.compile() {
            Ok(regex) => regex,
            Err(error) => {
                self.error = Some(error.to_string());
                return;
            }
        };
        let lookahead = query.text.chars().count() - 1;
        self.spawn(ctx, move |cancel| {
            scan(&preview, &regex, lookahead, cancel)
                .map(Some)
                .map_err(|error| error.to_string())
        });
    }
}

pub(crate) fn valid_query(text: &str) -> bool {
    !text.is_empty()
        && !text.contains(['\r', '\n'])
        && text.chars().take(MAX_QUERY_CHARS + 1).count() <= MAX_QUERY_CHARS
}

fn read(preview: &Preview, offset: u64, cancel: &AtomicBool) -> io::Result<(String, u64)> {
    let (text, _, stamp, _, len) = file_io::read_page(
        &preview.path,
        offset,
        Some(preview.encoding),
        preview.encoding,
        cancel,
    )?;
    if stamp != preview.stamp {
        return Err(io::Error::other("file changed during search"));
    }
    let text = match normalize_newlines(&text) {
        std::borrow::Cow::Borrowed(_) => text,
        std::borrow::Cow::Owned(normalized) => normalized,
    };
    Ok((text, len))
}

fn scan(
    preview: &Preview,
    regex: &Regex,
    lookahead: usize,
    cancel: &AtomicBool,
) -> io::Result<Results> {
    let mut results = Results::default();
    let mut hits = Vec::new();
    let (mut page, len) = read(preview, 0, cancel)?;
    let mut skip_prefix = 0;
    for offset in (0..len).step_by(PAGE_BYTES as usize) {
        file_io::check_cancel(cancel)?;
        let next = if offset + PAGE_BYTES < len {
            read(preview, offset + PAGE_BYTES, cancel)?.0
        } else {
            String::new()
        };
        let end = page.len();
        // Search each starting position once. Look into the next page for
        // matches that start here and finish beyond the visible page.
        let prefix_end = next
            .char_indices()
            .nth(lookahead)
            .map_or(next.len(), |(i, _)| i);
        page.push_str(&next[..prefix_end]);
        let mut positions = Positions::default();
        let mut next_skip = 0;
        for found in regex.find_iter(&page[skip_prefix..]) {
            file_io::check_cancel(cancel)?;
            let start = skip_prefix + found.start();
            if start >= end {
                break;
            }
            if hits.len() == MAX_RESULTS {
                results.limited = true;
                break;
            }
            let full_end = skip_prefix + found.end();
            let (anchor, line_start) = positions.advance(&page, start);
            let (head, _) = positions.advance(&page, full_end.min(end));
            hits.push(Hit {
                region: Region::sel(anchor, head),
                snippet: snippet(&page[line_start..], start - line_start),
                page_offset: Some(offset),
            });
            next_skip = full_end.saturating_sub(end);
        }
        if results.limited {
            break;
        }
        page = next;
        skip_prefix = next_skip;
    }
    file_io::check_cancel(cancel)?;
    if FileStamp::at(&preview.path)?.as_ref() != Some(&preview.stamp) {
        return Err(io::Error::other("file changed during search"));
    }
    if !hits.is_empty() {
        results.count = hits.len();
        results.files.push(FileMatches {
            path: preview.path.clone(),
            label: preview
                .path
                .file_name()
                .map_or_else(|| preview.path.clone(), PathBuf::from),
            source: Source::Preview(preview.clone()),
            hits,
        });
    }
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Pt;
    use std::io::Write;
    use std::sync::atomic::Ordering;

    #[test]
    fn finds_boundary_matches_and_uses_page_local_unicode_positions() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(&vec![b'x'; PAGE_BYTES as usize - 2])
            .unwrap();
        file.write_all("甲乙\r\n找甲乙".as_bytes()).unwrap();
        file.flush().unwrap();
        let preview = Preview {
            tab: 1,
            path: file.path().to_owned(),
            stamp: FileStamp::at(file.path()).unwrap().unwrap(),
            encoding: Encoding::Utf8,
        };
        let cancel = AtomicBool::new(false);
        let regex = Regex::new("甲乙").unwrap();
        let results = scan(&preview, &regex, 1, &cancel).unwrap();
        let hits = &results.files[0].hits;
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].page_offset, Some(0));
        assert_eq!(
            hits[0].region.range(),
            Pt::new(0, PAGE_BYTES as usize - 2)..Pt::new(0, PAGE_BYTES as usize - 1)
        );
        assert_eq!(hits[1].page_offset, Some(PAGE_BYTES));
        assert_eq!(hits[1].region.range(), Pt::new(1, 1)..Pt::new(1, 3));
        cancel.store(true, Ordering::Relaxed);
        assert_eq!(
            scan(&preview, &regex, 1, &cancel).err().unwrap().kind(),
            io::ErrorKind::Interrupted
        );
        cancel.store(false, Ordering::Relaxed);
        file.write_all(b"more").unwrap();
        assert!(scan(&preview, &regex, 1, &cancel).is_err());
    }

    #[test]
    fn matches_across_utf16_surrogate_and_crlf_boundaries() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(&[0xff, 0xfe]).unwrap();
        file.write_all(&[b'x', 0].repeat(PAGE_BYTES as usize / 2 - 2))
            .unwrap();
        let text: Vec<_> = "🦀匹配\r\n下页🦀匹配"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        file.write_all(&text).unwrap();
        file.flush().unwrap();
        let preview = Preview {
            tab: 1,
            path: file.path().to_owned(),
            stamp: FileStamp::at(file.path()).unwrap().unwrap(),
            encoding: Encoding::Utf16Le,
        };
        let results = scan(
            &preview,
            &Regex::new("🦀匹配").unwrap(),
            2,
            &AtomicBool::new(false),
        )
        .unwrap();
        let hits = &results.files[0].hits;
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].page_offset, Some(0));
        assert_eq!(
            hits[0].region.range(),
            Pt::new(0, PAGE_BYTES as usize / 2 - 2)..Pt::new(0, PAGE_BYTES as usize / 2 - 1)
        );
        assert_eq!(hits[1].page_offset, Some(PAGE_BYTES));
        assert_eq!(hits[1].region.range(), Pt::new(1, 2)..Pt::new(1, 5));
    }

    #[test]
    fn suppresses_overlapping_matches_across_pages() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(&vec![b'x'; PAGE_BYTES as usize - 1])
            .unwrap();
        file.write_all(b"aaaa").unwrap();
        file.flush().unwrap();
        let preview = Preview {
            tab: 1,
            path: file.path().to_owned(),
            stamp: FileStamp::at(file.path()).unwrap().unwrap(),
            encoding: Encoding::Utf8,
        };
        let results = scan(
            &preview,
            &Regex::new("aa").unwrap(),
            1,
            &AtomicBool::new(false),
        )
        .unwrap();
        let hits = &results.files[0].hits;
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[1].region.range(), Pt::new(0, 1)..Pt::new(0, 3));
    }
}
