//! Builds a plugin registry from the directory and the previous file contents.

use super::{compile, Commands, Plugins, Registry};
use crate::i18n::Locale;
use std::collections::{BTreeMap, VecDeque};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const PLUGIN_LIMIT: u64 = 64 * 1024;

pub(super) struct CachedPlugin {
    source: String,
    commands: Result<Commands, String>,
}

pub(in super::super) struct LoadResult {
    pub plugins: Plugins,
    pub errors: VecDeque<(PathBuf, LoadError)>,
}

pub(in super::super) enum LoadError {
    Localized(&'static str),
    Detail(String),
}

impl LoadError {
    pub fn message(self, locale: Locale) -> String {
        match self {
            Self::Localized(id) => locale.text(id).into_owned(),
            Self::Detail(message) => message,
        }
    }
}

impl From<io::Error> for LoadError {
    fn from(error: io::Error) -> Self {
        Self::Detail(error.to_string())
    }
}

impl Plugins {
    pub(in super::super) fn load_directory(&self, directory: &Path) -> LoadResult {
        let mut errors = VecDeque::new();
        let mut report = |path: &Path, error| {
            if errors.len() == super::super::OUTPUT_LIMIT {
                errors.pop_front();
            }
            errors.push_back((path.to_owned(), error));
        };
        let mut paths = Vec::new();
        match fs::read_dir(directory) {
            Ok(entries) => {
                for entry in entries {
                    match entry {
                        Ok(entry) => {
                            let path = entry.path();
                            if path.extension().is_some_and(|ext| ext == "star") {
                                paths.push(path);
                            }
                        }
                        Err(error) => report(directory, error.into()),
                    }
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => report(directory, error.into()),
        }
        paths.sort();
        let mut files = BTreeMap::new();
        for path in paths {
            match self.load_file(&path) {
                Ok(file) => {
                    if let Err(error) = &file.commands {
                        report(&path, LoadError::Detail(error.clone()));
                    }
                    files.insert(path, file);
                }
                Err(error) => report(&path, error),
            }
        }
        let plugins = if files.len() == self.0.files.len()
            && files.iter().all(|(path, file)| {
                self.0
                    .files
                    .get(path)
                    .is_some_and(|previous| Arc::ptr_eq(previous, file))
            }) {
            self.clone()
        } else if files.is_empty() {
            Plugins::default()
        } else {
            let mut registry = Registry {
                commands: Plugins::default().0.commands.clone(),
                files,
                ..Registry::default()
            };
            for file in registry.files.values() {
                if let Ok(commands) = &file.commands {
                    registry.commands.extend(
                        commands
                            .iter()
                            .map(|(id, command)| (id.clone(), command.clone())),
                    );
                }
            }
            registry.refresh_aliases();
            Plugins(Arc::new(registry))
        };
        LoadResult { plugins, errors }
    }

    fn load_file(&self, path: &Path) -> Result<Arc<CachedPlugin>, LoadError> {
        let id = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .filter(|id| valid_plugin_id(id))
            .ok_or(LoadError::Localized("console-plugin-name"))?;
        if !path.metadata()?.is_file() {
            return Err(LoadError::Localized("console-plugin-file"));
        }
        let mut bytes = Vec::new();
        File::open(path)?
            .take(PLUGIN_LIMIT + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > PLUGIN_LIMIT {
            return Err(LoadError::Localized("console-plugin-size"));
        }
        let source = String::from_utf8(bytes)
            .map_err(|_| LoadError::Localized("console-plugin-encoding"))?;
        if let Some(file) = self.0.files.get(path).filter(|file| file.source == source) {
            return Ok(file.clone());
        }
        let commands =
            compile(id, &path.display().to_string(), &source).map_err(|error| error.to_string());
        Ok(Arc::new(CachedPlugin { source, commands }))
    }
}

fn valid_plugin_id(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 48
        && name.as_bytes()[0].is_ascii_lowercase()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}
