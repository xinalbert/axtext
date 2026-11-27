use crate::buffer::Buffer;
use crate::prefs::Settings;
use crate::theme::Palette;
use std::path::{Path, PathBuf};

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
    let base = std::env::var_os("HOME").map(PathBuf::from)?;
    Some(base.join(".config/axtext/session.json"))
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
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string_pretty(&s) {
        let _ = std::fs::write(path, text);
    }
}

pub fn load_session(path: &Path) -> Option<SavedSession> {
    let text = std::fs::read_to_string(path).ok()?;
    crate::prefs::serde_json_lenient(&text)
        .ok()
        .and_then(|v| serde_json::from_value::<SavedSession>(v).ok())
}
