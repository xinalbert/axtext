use super::Document;
use crate::file_io::{check_cancel, decode, read_file_up_to, Encoding, FileStamp};
use similar::{capture_diff_slices_deadline, group_diff_ops, Algorithm, ChangeTag};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

const MAX_BYTES: u64 = 4 * 1024 * 1024;
const MAX_LINES: usize = 100_000;

pub(crate) fn files(
    paths: &[PathBuf; 2],
    ignore_whitespace: bool,
    fallback: Encoding,
    cancel: &AtomicBool,
) -> io::Result<Document> {
    let read = |path: &Path| -> io::Result<_> {
        let (bytes, stamp, _) = read_file_up_to(path, cancel, MAX_BYTES)?;
        let fallback = crate::editorconfig::Rules::for_path(path)
            .encoding
            .unwrap_or(fallback);
        let (text, _, _) = decode(&bytes, None, fallback)?;
        if text.contains('\0') {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "expected a text file",
            ));
        }
        Ok((crate::buffer::normalize_newlines(&text).into_owned(), stamp))
    };
    let read_named = |path: &Path| {
        read(path)
            .map_err(|error| io::Error::new(error.kind(), format!("{}: {error}", path.display())))
    };
    let (left, left_stamp) = read_named(&paths[0])?;
    let (right, right_stamp) = read_named(&paths[1])?;
    let document = compare(&left, &right, ignore_whitespace, cancel)?;
    for (path, stamp) in paths.iter().zip([left_stamp, right_stamp]) {
        check_cancel(cancel)?;
        if FileStamp::at(path)?.as_ref() != Some(&stamp) {
            return Err(io::Error::other(format!(
                "{}: file changed during comparison",
                path.display()
            )));
        }
    }
    Ok(document)
}

fn compare(
    left: &str,
    right: &str,
    ignore_whitespace: bool,
    cancel: &AtomicBool,
) -> io::Result<Document> {
    let [old, new] = [left, right].map(|text| {
        text.split_inclusive('\n')
            .take(MAX_LINES + 1)
            .collect::<Vec<_>>()
    });
    if old.len() > MAX_LINES || new.len() > MAX_LINES {
        return Err(io::Error::other(
            "file exceeds the 100,000 line comparison limit",
        ));
    }
    let normalize = |lines: &[&str]| -> Vec<String> {
        lines
            .iter()
            .map(|line| {
                line.chars()
                    .filter(|&ch| ch == '\n' || !ch.is_whitespace())
                    .collect()
            })
            .collect()
    };
    check_cancel(cancel)?;
    let deadline = Instant::now() + Duration::from_secs(2);
    let ops = if ignore_whitespace {
        capture_diff_slices_deadline(
            Algorithm::Myers,
            &normalize(&old),
            &normalize(&new),
            Some(deadline),
        )
    } else {
        capture_diff_slices_deadline(Algorithm::Myers, &old, &new, Some(deadline))
    };
    if Instant::now() >= deadline {
        return Err(io::Error::other("comparison timed out"));
    }
    let mut patch = String::new();
    let mut line_index = 0;
    let mut right_context = HashMap::new();
    for hunk in group_diff_ops(ops, 3) {
        check_cancel(cancel)?;
        let first = hunk.first().unwrap();
        let last = hunk.last().unwrap();
        let old_range = first.old_range().start..last.old_range().end;
        let new_range = first.new_range().start..last.new_range().end;
        writeln!(
            patch,
            "@@ -{},{} +{},{} @@",
            old_range.start + usize::from(!old_range.is_empty()),
            old_range.len(),
            new_range.start + usize::from(!new_range.is_empty()),
            new_range.len()
        )
        .unwrap();
        line_index += 1;
        for op in hunk {
            for change in op.iter_changes(&old, &new) {
                let prefix = match change.tag() {
                    ChangeTag::Equal => {
                        let actual = new[change.new_index().unwrap()];
                        if actual != change.value() {
                            right_context
                                .insert(line_index, actual.trim_end_matches('\n').to_owned());
                        }
                        ' '
                    }
                    ChangeTag::Delete => '-',
                    ChangeTag::Insert => '+',
                };
                let line = change.value();
                patch.push(prefix);
                patch.push_str(line);
                line_index += 1;
                if !line.ends_with('\n') {
                    patch.push_str("\n\\ No newline at end of file\n");
                    line_index += 1;
                }
            }
        }
    }
    let mut document = Document::parse(patch);
    if let Some(columns) = right_context
        .values()
        .map(|line| super::display_columns(line))
        .max()
    {
        document.max_columns = document.max_columns.max(columns);
    }
    document.right_context = right_context;
    Ok(document)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::Kind;

    #[test]
    fn ignoring_whitespace_keeps_each_sides_context_and_scroll_width() {
        let left = "a b\nleft\n";
        let right = format!("a{}b\nright\n", "\t".repeat(100));
        let cancel = AtomicBool::new(false);
        let exact = compare(left, &right, false, &cancel).unwrap();
        assert_eq!((exact.added, exact.removed), (2, 2));

        let ignored = compare(left, &right, true, &cancel).unwrap();
        assert_eq!((ignored.added, ignored.removed), (1, 1));
        let row = &ignored.rows[1];
        assert_eq!(ignored.side_content(row.old.unwrap(), false), "a b");
        assert_eq!(
            ignored.side_content(row.new.unwrap(), true),
            right.lines().next().unwrap()
        );
        assert_eq!(ignored.max_columns, 402);
    }

    #[test]
    fn disk_comparison_decodes_text_and_preserves_missing_final_newlines() {
        let dir = tempfile::tempdir().unwrap();
        let paths = [dir.path().join("left"), dir.path().join("right")];
        let utf16: Vec<_> = [0xff, 0xfe]
            .into_iter()
            .chain("同じ\r\nlast\r\n".encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        std::fs::write(&paths[0], utf16).unwrap();
        std::fs::write(&paths[1], "同じ\nlast\n").unwrap();
        let cancel = AtomicBool::new(false);
        let identical = files(&paths, false, Encoding::Utf8, &cancel).unwrap();
        assert!(identical.lines.is_empty());

        std::fs::write(&paths[1], "同じ\nlast \t").unwrap();
        let changed = files(&paths, true, Encoding::Utf8, &cancel).unwrap();
        assert_eq!((changed.added, changed.removed), (1, 1));
        assert_eq!(changed.lines[1].kind, Kind::Context);
        assert!(changed.as_str().contains("\\ No newline at end of file"));
    }
}
