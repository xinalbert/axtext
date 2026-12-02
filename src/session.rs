use crate::buffer::Buffer;
use crate::file_io::{self, FileStamp, Format};
use crate::prefs::Settings;
use crate::theme::Palette;
use std::path::{Path, PathBuf};
use std::{fs, io};

#[derive(Clone)]
pub struct Session {
    pub tabs: Vec<Buffer>,
    pub current: usize,
    pub settings: Settings,
    pub palette: Palette,
    pub folder: Option<PathBuf>,
}

impl Session {
    pub fn new(settings: Settings, tabs: Vec<Buffer>, folder: Option<PathBuf>) -> Self {
        let palette = Palette::new(crate::theme::Scheme::Dark);
        Session {
            tabs,
            current: 0,
            settings,
            palette,
            folder,
        }
    }

    pub fn tab(&self) -> Option<&Buffer> {
        self.tabs.get(self.current)
    }

    pub fn tab_mut(&mut self) -> Option<&mut Buffer> {
        self.tabs.get_mut(self.current)
    }
}

/// The session file, written to the user's own data directory (never into the
/// program folder). Best-effort: a session that can't be read is ignored.
pub fn session_dir() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
    }?;
    Some(base.join("axtext/session.json"))
}

#[derive(serde::Serialize, serde::Deserialize, Default)]
pub struct SavedSession {
    pub folders: Vec<PathBuf>,
    pub files: Vec<PathBuf>,
    pub settings: Option<Settings>,
}

pub fn save_session(path: &Path, folders: &[PathBuf], files: &[PathBuf], settings: &Settings) {
    let s = SavedSession {
        folders: folders.to_vec(),
        files: files.to_vec(),
        settings: Some(settings.clone()),
    };
    let result = file_io::create_parent(path).and_then(|()| {
        let expected = FileStamp::at(path)?;
        file_io::atomic_write(path, expected.as_ref(), |writer| {
            serde_json::to_writer_pretty(writer, &s).map_err(io::Error::other)
        })?;
        Ok(())
    });
    if let Err(error) = result {
        eprintln!("could not save session: {error}");
    }
}

pub fn load_session(path: &Path) -> Option<SavedSession> {
    let text = std::fs::read_to_string(path).ok()?;
    crate::prefs::serde_json_lenient(&text)
        .ok()
        .and_then(|v| serde_json::from_value::<SavedSession>(v).ok())
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Draft {
    pub path: Option<PathBuf>,
    pub text: String,
    pub format: Format,
    pub disk_stamp: Option<FileStamp>,
}

/// The lock stays open while this instance owns the draft.
pub struct Recovery {
    path: PathBuf,
    _lock: fs::File,
}

impl Recovery {
    pub fn new(directory: &Path) -> io::Result<Self> {
        fs::create_dir_all(directory)?;
        let handle = tempfile::Builder::new()
            .prefix("draft-")
            .suffix(".lock")
            .tempfile_in(directory)?;
        let (lock, lock_path) = handle.keep()?;
        lock.lock()?;
        Ok(Self {
            path: lock_path.with_extension("json"),
            _lock: lock,
        })
    }

    pub fn write(&self, buffer: &Buffer) -> io::Result<()> {
        let draft = Draft {
            path: buffer.path.clone(),
            text: buffer.as_text(&Settings::default()),
            format: buffer.format.clone(),
            disk_stamp: buffer.disk_stamp.clone(),
        };
        let expected = FileStamp::at(&self.path)?;
        file_io::atomic_write(&self.path, expected.as_ref(), |writer| {
            serde_json::to_writer(writer, &draft).map_err(io::Error::other)
        })?;
        Ok(())
    }

    pub fn discard(self) {
        // If removing the draft fails, keep the lock file so it can still be recovered.
        if fs::remove_file(&self.path).is_ok() || !self.path.exists() {
            let lock_path = self.path.with_extension("lock");
            drop(self._lock);
            let _ = fs::remove_file(lock_path);
        }
    }
}

pub fn recover(directory: &Path) -> Vec<(Recovery, Draft)> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut drafts = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let Ok(lock) = fs::File::options()
            .read(true)
            .write(true)
            .open(path.with_extension("lock"))
        else {
            continue;
        };
        if lock.try_lock().is_err() {
            continue;
        }
        let Ok(file) = fs::File::open(&path) else {
            continue;
        };
        if let Ok(draft) = serde_json::from_reader(io::BufReader::new(file)) {
            drafts.push((Recovery { path, _lock: lock }, draft));
        }
    }
    drafts
}

pub fn recovery_dir() -> Option<PathBuf> {
    session_dir()?
        .parent()
        .map(|parent| parent.join("recovery"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crashed_draft_recovers_text_without_touching_the_original() {
        let directory = tempfile::tempdir().unwrap();
        let original = directory.path().join("original.txt");
        fs::write(&original, "disk\r\n").unwrap();
        let settings = Settings::default();
        let mut buffer = Buffer::from_file(&original, &settings).unwrap();
        buffer.insert("unsaved ", 1.0);
        let recovery = Recovery::new(directory.path()).unwrap();
        recovery.write(&buffer).unwrap();
        assert!(recover(directory.path()).is_empty());
        drop(recovery);
        let (recovery, draft) = recover(directory.path()).pop().unwrap();
        let buffer = Buffer::from_draft(draft, &settings);
        assert!(buffer.dirty);
        assert_eq!(buffer.as_text(&settings), "unsaved disk\r\n");
        assert_eq!(fs::read_to_string(&original).unwrap(), "disk\r\n");
        recovery.discard();
        assert!(recover(directory.path()).is_empty());
    }

    #[test]
    fn checkpoint_survives_process_exit_without_destructors() {
        const DRAFT_DIRECTORY: &str = "AXTEXT_TEST_DRAFT_DIRECTORY";
        if let Some(directory) = std::env::var_os(DRAFT_DIRECTORY) {
            let mut buffer = Buffer::untitled(&Settings::default());
            buffer.insert("unnamed draft 中文", 1.0);
            let recovery = Recovery::new(Path::new(&directory)).unwrap();
            recovery.write(&buffer).unwrap();
            std::process::exit(0);
        }
        let directory = tempfile::tempdir().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "session::tests::checkpoint_survives_process_exit_without_destructors",
            ])
            .env(DRAFT_DIRECTORY, directory.path())
            .output()
            .unwrap();
        assert!(
            status.status.success(),
            "{}",
            String::from_utf8_lossy(&status.stderr)
        );
        let (handle, draft) = recover(directory.path()).pop().unwrap();
        assert!(draft.path.is_none());
        assert_eq!(draft.text, "unnamed draft 中文");
        handle.discard();
    }
}
