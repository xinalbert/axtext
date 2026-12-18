//! Only typed events may enter a support report. The output panel can contain user text.
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

pub const REPOSITORY: &str = "https://github.com/xinalbert/axtext";
pub const ISSUE: &str = "https://github.com/xinalbert/axtext/issues/new";
static LOG: OnceLock<PathBuf> = OnceLock::new();
const LIMIT: u64 = 64 * 1024;

#[derive(Debug, Serialize, Deserialize)]
pub enum Event {
    Start,
    Exit,
    Panic,
    WindowError,
    WorkspaceUnavailable,
    WorkspaceWriteError,
    RecoveryReadError,
    DraftWriteError,
    FileOpenError,
    FileOperationError,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    unix_seconds: u64,
    event: Event,
}

pub fn initialize(days: std::num::NonZeroU32) {
    let Some(path) = crate::session::session_dir() else {
        return;
    };
    let path = path.with_file_name("logs").join("axtext.log");
    let cutoff = now().saturating_sub(u64::from(days.get()) * 86_400);
    for file in [&path, &path.with_extension("previous.log")] {
        if let Err(error) = prune(file, cutoff) {
            eprintln!("could not prune diagnostic log: {error}");
        }
    }
    let _ = LOG.set(path);
    record(Event::Start);
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        record(Event::Panic);
        previous(info);
    }));
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn prune(path: &Path, cutoff: u64) -> io::Result<()> {
    let Some(stamp) = crate::file_io::FileStamp::at(path)? else {
        return Ok(());
    };
    if !fs::symlink_metadata(path)?.is_file() {
        return Ok(());
    }
    let mut data = Vec::new();
    File::open(path)?.take(LIMIT + 257).read_to_end(&mut data)?;
    if data.len() as u64 > LIMIT + 256 {
        return Err(io::Error::other("unexpected diagnostic log size"));
    }
    // Keep unrecognized lines intact, including events from newer versions.
    let mut kept = Vec::new();
    for line in data.split_inclusive(|byte| *byte == b'\n') {
        if !serde_json::from_slice::<Entry>(line).is_ok_and(|e| e.unix_seconds < cutoff) {
            kept.extend_from_slice(line);
        }
    }
    if kept.len() != data.len() {
        crate::file_io::atomic_write(path, Some(&stamp), |file| file.write_all(&kept))?;
    }
    Ok(())
}

pub fn directory() -> io::Result<&'static Path> {
    let dir = LOG
        .get()
        .and_then(|path| path.parent())
        .ok_or_else(|| io::Error::other("log directory unavailable"))?;
    fs::create_dir_all(dir)?;
    Ok(dir)
}

pub fn record(event: Event) {
    if let Some(path) = LOG.get() {
        let _ = append(path, event);
    }
}

fn append(path: &Path, event: Event) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    if fs::metadata(path).is_ok_and(|meta| meta.len() >= LIMIT) {
        fs::rename(path, path.with_extension("previous.log"))?;
    }
    let unix_seconds = now();
    let mut line = serde_json::to_vec(&Entry {
        unix_seconds,
        event,
    })?;
    line.push(b'\n');
    File::options()
        .create(true)
        .append(true)
        .open(path)?
        .write_all(&line)
}

pub fn summary() -> String {
    format!(
        "axtext {} | {} | {} | {}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
    )
}

pub fn report() -> io::Result<String> {
    recent(&directory()?.join("axtext.log"))
}

fn recent(path: &Path) -> io::Result<String> {
    let mut data = String::new();
    File::open(path)?
        .take(LIMIT + 256)
        .read_to_string(&mut data)?;
    let entries: Vec<_> = data
        .lines()
        .rev()
        .filter_map(|line| serde_json::from_str::<Entry>(line).ok())
        .take(12)
        .collect();
    if entries.is_empty() {
        return Err(io::Error::other("no diagnostic events"));
    }
    let mut report = summary();
    for entry in entries.iter().rev() {
        report.push_str(&format!("\n{} {:?}", entry.unix_seconds, entry.event));
    }
    Ok(report)
}

pub fn issue_with_log(report: &str) -> String {
    let body = format!("\n\n```text\n{report}\n```\n");
    format!(
        "{ISSUE}?body={}",
        utf8_percent_encode(&body, NON_ALPHANUMERIC)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retention_preserves_boundary_and_newer_events() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["axtext.log", "axtext.previous.log"] {
            let path = dir.path().join(name);
            prune(&path, 100).unwrap();
            assert!(!path.exists());
            let mut file = File::create(&path).unwrap();
            for seconds in [101, 99, 100] {
                writeln!(file, r#"{{"unix_seconds":{seconds},"event":"Start"}}"#).unwrap();
            }
            drop(file);
            prune(&path, 100).unwrap();
            let report = recent(&path).unwrap();
            assert!(report.ends_with("\n101 Start\n100 Start"));
            prune(&path, 102).unwrap();
            assert!(fs::read(path).unwrap().is_empty());
        }
    }

    #[test]
    fn rotation_keeps_one_previous_file_and_starts_a_fresh_report() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("axtext.log");
        for _ in 0..2 {
            File::create(&path).unwrap().set_len(LIMIT).unwrap();
            append(&path, Event::Start).unwrap();
            assert_eq!(fs::metadata(path.with_extension("previous.log")).unwrap().len(), LIMIT);
            assert_eq!(recent(&path).unwrap().lines().count(), 2);
        }
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn report_only_includes_recent_typed_events_and_round_trips_in_issue() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("axtext.log");
        append(&path, Event::Start).unwrap();
        for _ in 0..12 {
            append(&path, Event::FileOpenError).unwrap();
        }
        writeln!(
            File::options().append(true).open(&path).unwrap(),
            "private document path"
        )
        .unwrap();
        let text = recent(&path).unwrap();
        assert_eq!(text.matches("FileOpenError").count(), 12);
        assert!(!text.contains("Start") && !text.contains("private"));
        let url = issue_with_log(&text);
        let encoded = url.strip_prefix(&format!("{ISSUE}?body=")).unwrap();
        assert!(percent_encoding::percent_decode_str(encoded)
            .decode_utf8()
            .unwrap()
            .contains(&text));
    }
}
