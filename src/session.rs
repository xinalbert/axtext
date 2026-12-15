use crate::buffer::Buffer;
use crate::file_io::{self, FileStamp, Format};
#[cfg(test)]
use crate::prefs::Settings;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::{fs, io};
use std::io::Write;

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

const WORKSPACE_VERSION: u32 = 1;

#[derive(Clone, Default, Deserialize, PartialEq, Serialize)]
pub struct SavedWindow {
    pub id: u64,
    pub position: Option<[f32; 2]>,
    pub size: Option<[f32; 2]>,
    pub maximized: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<PathBuf>,
    pub sidebar: Option<bool>,
    pub sidebar_width: Option<f32>,
    pub active_tab: Option<u64>,
    #[serde(default)]
    pub(crate) split: Option<crate::ui::split::SavedSplit>,
    pub tabs: Vec<SavedTab>,
}

#[derive(Clone, Default, Deserialize, PartialEq, Serialize)]
pub struct SavedTab {
    pub id: u64,
    pub path: Option<PathBuf>,
    pub draft: Option<String>,
    pub selections: Vec<crate::buffer::Region>,
    pub scroll: [f32; 2],
    pub page_offset: Option<u64>,
    #[serde(default)]
    pub encoding: Option<crate::file_io::Encoding>,
}

impl SavedTab {
    pub fn restore_view(&self, buffer: &mut Buffer) {
        if !self.selections.is_empty() {
            buffer.set_regions(self.selections.clone());
        }
        buffer.scroll_x = self.scroll[0].max(0.0);
        buffer.scroll_y = self.scroll[1].max(0.0);
    }
}

#[derive(Clone, Deserialize, PartialEq, Serialize)]
pub struct SavedWorkspace {
    version: u32,
    pub windows: Vec<SavedWindow>,
    pub active_window: Option<u64>,
    pub ignored_drafts: Vec<String>,
}

impl SavedWorkspace {
    pub fn new(
        windows: Vec<SavedWindow>,
        active_window: Option<u64>,
        ignored_drafts: Vec<String>,
    ) -> Self {
        Self {
            version: WORKSPACE_VERSION,
            windows,
            active_window,
            ignored_drafts,
        }
    }

    fn read(path: &Path) -> io::Result<Option<Self>> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        let data = crate::prefs::serde_json_lenient(&text).map_err(io::Error::other)?;
        if let Some(version) = data.get("version") {
            if version.as_u64() != Some(u64::from(WORKSPACE_VERSION)) {
                return Err(io::Error::other("unsupported workspace version"));
            }
            let workspace: Self = serde_json::from_value(data).map_err(io::Error::other)?;
            let mut windows = std::collections::HashSet::new();
            let mut tabs = std::collections::HashSet::new();
            if workspace.windows.iter().any(|window| {
                !windows.insert(window.id) || window.tabs.iter().any(|tab| !tabs.insert(tab.id))
            }) {
                return Err(io::Error::other("duplicate window or tab in workspace"));
            }
            return Ok(Some(workspace));
        }
        #[derive(Deserialize)]
        struct Legacy {
            folders: Vec<PathBuf>,
            files: Vec<PathBuf>,
        }
        let old: Legacy = serde_json::from_value(data).map_err(io::Error::other)?;
        let tabs: Vec<_> = old
            .files
            .into_iter()
            .enumerate()
            .map(|(index, path)| SavedTab {
                id: index as u64,
                path: Some(path),
                ..Default::default()
            })
            .collect();
        let window = SavedWindow {
            active_tab: tabs.first().map(|tab| tab.id),
            folders: old.folders,
            tabs,
            ..Default::default()
        };
        Ok(Some(Self::new(vec![window], Some(0), Vec::new())))
    }
}

// Older sessions recorded relative paths without the original working directory.
fn resolve_legacy_path(path: &mut PathBuf) {
    if path.is_relative() {
        if let Ok(absolute) = std::path::absolute(&*path) {
            *path = absolute;
        }
    }
}

pub struct WorkspaceStore {
    path: PathBuf,
    pub recovery: PathBuf,
    pub read_warning: Option<String>,
    _lock: fs::File,
}

impl Drop for WorkspaceStore {
    fn drop(&mut self) { let _ = self._lock.unlock(); }
}

impl WorkspaceStore {
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub fn open(path: PathBuf) -> io::Result<(Self, Option<SavedWorkspace>)> {
        file_io::create_parent(&path)?;
        let lock = fs::File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path.with_extension("lock"))?;
        lock.try_lock().map_err(io::Error::other)?;
        let mut read_warning = None;
        let mut saved = match SavedWorkspace::read(&path) {
            Ok(saved) => saved,
            Err(error) => {
                // Keep ownership of the lock so independent drafts can still be opened.
                read_warning = Some(error.to_string());
                None
            }
        };
        if let Some(workspace) = &mut saved {
            for window in &mut workspace.windows {
                for folder in window.folders.iter_mut().chain(&mut window.folder) {
                    resolve_legacy_path(folder);
                }
                for path in window.tabs.iter_mut().filter_map(|tab| tab.path.as_mut()) {
                    resolve_legacy_path(path);
                }
            }
        }
        let recovery = path.with_file_name("recovery");
        Ok((
            Self {
                path,
                recovery,
                read_warning,
                _lock: lock,
            },
            saved,
        ))
    }

    pub fn save(&mut self, workspace: &SavedWorkspace) -> io::Result<()> {
        let expected = FileStamp::at(&self.path)?;
        if self.read_warning.is_some() && expected.is_some() {
            let mut backup = tempfile::Builder::new()
                .prefix("session-backup-")
                .suffix(".json")
                .tempfile_in(self.path.parent().unwrap())?;
            io::copy(&mut fs::File::open(&self.path)?, &mut backup)?;
            backup.as_file().sync_all()?;
            backup.keep()?;
            self.read_warning = None;
        }
        file_io::atomic_write(&self.path, expected.as_ref(), |writer| {
            let mut output = io::BufWriter::new(writer);
            serde_json::to_writer_pretty(&mut output, workspace).map_err(io::Error::other)?;
            output.flush()
        })?;
        Ok(())
    }
}

#[derive(Deserialize, Serialize)]
pub struct Draft<T = String> {
    #[serde(default)]
    pub tab: Option<u64>,
    pub path: Option<PathBuf>,
    pub text: T,
    pub format: Format,
    pub disk_stamp: Option<FileStamp>,
}

/// The lock stays open while this instance owns the draft.
pub struct Recovery {
    path: PathBuf,
    _lock: fs::File,
}

impl Drop for Recovery {
    fn drop(&mut self) {
        // A concurrently spawned process can temporarily inherit the open file
        // before exec closes it. Release the lock explicitly when its owner ends.
        let _ = self._lock.unlock();
    }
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

    pub fn id(&self) -> String {
        self.path
            .file_stem()
            .expect("draft file stem")
            .to_string_lossy()
            .into_owned()
    }

    pub fn write(&self, tab: Option<u64>, buffer: &Buffer) -> io::Result<()> {
        let draft = Draft {
            tab,
            path: buffer.path.as_deref().map(std::path::absolute).transpose()?,
            text: buffer.draft_text(),
            format: buffer.format.clone(),
            disk_stamp: buffer.disk_stamp.clone(),
        };
        let expected = FileStamp::at(&self.path)?;
        file_io::atomic_write(&self.path, expected.as_ref(), |writer| {
            let mut output = io::BufWriter::new(writer);
            serde_json::to_writer(&mut output, &draft).map_err(io::Error::other)?;
            output.flush()
        })?;
        Ok(())
    }

    pub fn discard(self) {
        if fs::remove_file(&self.path).is_ok() || !self.path.exists() {
            let lock_path = self.path.with_extension("lock");
            let _ = self._lock.unlock();
            let _ = fs::remove_file(lock_path);
        }
    }
}

#[cfg(test)]
pub fn recover(directory: &Path) -> Vec<(Recovery, Draft)> {
    let mut drafts = Vec::new();
    scan_drafts(directory, |handle, draft| drafts.push((handle, draft))).unwrap();
    drafts
}

pub fn scan_drafts(directory: &Path, mut visit: impl FnMut(Recovery, Draft)) -> io::Result<()> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let mut failure = None;
    for result in entries {
        let entry = match result {
            Ok(entry) => entry,
            Err(error) => { failure = Some(error); continue; }
        };
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let lock = match fs::File::options()
            .read(true)
            .write(true)
            .open(path.with_extension("lock"))
        {
            Ok(lock) => lock,
            Err(error) => { failure = Some(error); continue; }
        };
        match lock.try_lock() {
            Ok(()) => {}
            Err(fs::TryLockError::WouldBlock) => continue,
            Err(fs::TryLockError::Error(error)) => { failure = Some(error); continue; }
        }
        match fs::File::open(&path).and_then(|file| {
            serde_json::from_reader::<_, Draft>(io::BufReader::new(file)).map_err(io::Error::other)
        }) {
            Ok(mut draft) => {
                if let Some(path) = &mut draft.path {
                    resolve_legacy_path(path);
                }
                visit(Recovery { path, _lock: lock }, draft);
            }
            Err(error) => failure = Some(error),
        }
    }
    failure.map_or(Ok(()), Err)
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
    fn recovery_keeps_the_existing_mixed_endings_json_format() {
        let directory = tempfile::tempdir().unwrap();
        let settings = Settings::default();
        let mut buffer = Buffer::from_text("first\r\nsecond\nthird\r", &settings);
        buffer.insert("x", 0.0);
        let recovery = Recovery::new(directory.path()).unwrap();
        recovery.write(Some(7), &buffer).unwrap();
        let value: serde_json::Value = serde_json::from_slice(&fs::read(&recovery.path).unwrap()).unwrap();
        assert_eq!(value["format"]["mixed_endings"], serde_json::json!(["CrLf", "Lf", "Cr"]));
        let draft: Draft = serde_json::from_value(value).unwrap();
        let restored = Buffer::from_draft(draft, &settings);
        assert_eq!(restored.as_text(&settings), buffer.as_text(&settings));
    }

    #[test]
    fn a_crashed_draft_recovers_text_without_touching_the_original() {
        let directory = tempfile::tempdir().unwrap();
        let original = directory.path().join("original.txt");
        fs::write(&original, "disk\r\n").unwrap();
        let settings = Settings::default();
        let mut buffer = Buffer::from_file(&original, &settings).unwrap();
        buffer.insert("unsaved ", 1.0);
        let recovery = Recovery::new(directory.path()).unwrap();
        recovery.write(None, &buffer).unwrap();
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
    fn ending_draft_ownership_unlocks_even_if_a_child_inherited_the_file() {
        let directory = tempfile::tempdir().unwrap();
        let recovery = Recovery::new(directory.path()).unwrap();
        let buffer = Buffer::from_text("draft", &Settings::default());
        recovery.write(None, &buffer).unwrap();
        let inherited = recovery._lock.try_clone().unwrap();
        drop(recovery);
        let recovered = recover(directory.path());
        assert_eq!(recovered.len(), 1);
        assert_eq!(recovered[0].1.text, "draft");
        drop(inherited);
    }

    #[test]
    fn ending_workspace_ownership_releases_inherited_lock_handles() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("session.json");
        let (store, _) = WorkspaceStore::open(path.clone()).unwrap();
        let inherited = store._lock.try_clone().unwrap();
        drop(store);
        let (_reopened, _) = WorkspaceStore::open(path).unwrap();
        drop(inherited);
    }

    #[test]
    fn killing_a_process_mid_write_preserves_the_previous_checkpoint() {
        use std::time::{Duration, Instant};
        const DIRECTORY: &str = "AXTEXT_TEST_INTERRUPTED_DRAFT";
        if let Some(path) = std::env::var_os(DIRECTORY) {
            let path = Path::new(&path);
            let handle = Recovery::new(path).unwrap();
            handle.write(None, &Buffer::from_text("last complete", &Settings::default())).unwrap();
            let expected = FileStamp::at(&handle.path).unwrap();
            file_io::atomic_write(&handle.path, expected.as_ref(), |file| {
                file.write_all(b"{\"text\":\"partial")?;
                file.sync_all()?;
                fs::write(path.join("writing"), b"")?;
                std::thread::sleep(Duration::from_secs(15));
                Err(io::Error::other("child was not stopped"))
            }).unwrap();
            return;
        }
        let directory = tempfile::tempdir().unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "session::tests::killing_a_process_mid_write_preserves_the_previous_checkpoint"])
            .env(DIRECTORY, directory.path())
            .stdout(std::process::Stdio::null())
            .spawn().unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let marker = directory.path().join("writing");
        while !marker.exists() && Instant::now() < deadline && child.try_wait().unwrap().is_none() {
            std::thread::sleep(Duration::from_millis(5));
        }
        child.kill().unwrap();
        assert!(!child.wait().unwrap().success());
        assert!(marker.exists());
        let recovered = recover(directory.path());
        assert_eq!(recovered.len(), 1);
        assert_eq!(recovered[0].1.text, "last complete");
    }

    #[test]
    fn checkpoint_survives_process_exit_without_destructors() {
        const DRAFT_DIRECTORY: &str = "AXTEXT_TEST_DRAFT_DIRECTORY";
        if let Some(directory) = std::env::var_os(DRAFT_DIRECTORY) {
            let mut buffer = Buffer::untitled(&Settings::default());
            buffer.insert("unnamed draft 中文", 1.0);
            let recovery = Recovery::new(Path::new(&directory)).unwrap();
            recovery.write(None, &buffer).unwrap();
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
