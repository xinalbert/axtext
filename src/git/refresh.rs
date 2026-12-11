//! Native filesystem invalidation and targeted Git status updates.

use super::*;
use notify::{Event, EventKind, RecursiveMode, Watcher};
use std::collections::BTreeSet;
use std::sync::Mutex;

#[derive(Clone, Default, Debug)]
pub struct Invalidation {
    pub paths: BTreeSet<PathBuf>,
    pub status: bool,
    pub refs: bool,
    pub config: bool,
    pub repository: bool,
}

impl Invalidation {
    pub fn all() -> Self {
        Self {
            status: true,
            refs: true,
            config: true,
            ..Self::default()
        }
    }
    pub fn is_empty(&self) -> bool {
        self.paths.is_empty() && !self.status && !self.refs && !self.config && !self.repository
    }
    pub fn touches(&self, change: &Change) -> bool {
        self.status
            || self.refs
            || self.repository
            || self.paths.iter().any(|path| {
                change.path.starts_with(path)
                    || change
                        .original
                        .as_ref()
                        .is_some_and(|old| old.starts_with(path))
            })
    }
    pub fn merge(&mut self, other: Self) {
        self.status |= other.status;
        self.refs |= other.refs;
        self.config |= other.config;
        self.repository |= other.repository;
        self.paths.extend(other.paths);
        if self.paths.len() > 256 || self.status {
            self.paths.clear();
            self.status = true;
        }
    }
}

pub struct Watch {
    _watcher: notify::RecommendedWatcher,
    pending: Arc<Mutex<Invalidation>>,
}

impl Watch {
    pub fn new(git: &Git, root: &Path, wake: impl Fn() + Send + 'static) -> Result<Self, String> {
        let mut metadata = Vec::new();
        for flag in ["--git-dir", "--git-common-dir"] {
            let bytes = git.run(root, &strings(&["rev-parse", flag]), None)?;
            let bytes = bytes.strip_suffix(b"\n").unwrap_or(&bytes);
            #[cfg(windows)]
            let bytes = bytes.strip_suffix(b"\r").unwrap_or(bytes);
            let path = path_from_bytes(bytes)?;
            let path = if path.is_absolute() {
                path
            } else {
                root.join(path)
            };
            let path = path.canonicalize().map_err(|e| e.to_string())?;
            if !metadata.contains(&path) {
                metadata.push(path);
            }
        }
        let pending = Arc::new(Mutex::new(Invalidation::all()));
        let events = pending.clone();
        let directory = root.to_owned();
        let git_dirs = metadata.clone();
        let mut watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
            let mut next = Invalidation::default();
            match event {
                Ok(event) => classify(&directory, &git_dirs, &event, &mut next),
                Err(_) => next = Invalidation::all(),
            }
            if !next.is_empty() {
                events.lock().unwrap_or_else(|e| e.into_inner()).merge(next);
                wake();
            }
        })
        .map_err(|e| e.to_string())?;
        watcher
            .watch(root, RecursiveMode::Recursive)
            .map_err(|e| e.to_string())?;
        for path in metadata.iter().filter(|path| !path.starts_with(root)) {
            watcher
                .watch(path, RecursiveMode::Recursive)
                .map_err(|e| e.to_string())?;
        }
        Ok(Self {
            _watcher: watcher,
            pending,
        })
    }

    pub fn take(&self) -> Invalidation {
        std::mem::take(&mut *self.pending.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

fn classify(root: &Path, metadata: &[PathBuf], event: &Event, next: &mut Invalidation) {
    if matches!(event.kind, EventKind::Access(_)) {
        return;
    }
    if event.need_rescan() || event.paths.is_empty() {
        *next = Invalidation::all();
        return;
    }
    for path in &event.paths {
        if path == &root.join(".git") {
            next.repository = true;
            continue;
        }
        if let Some(relative) = metadata.iter().find_map(|git| path.strip_prefix(git).ok()) {
            let name = relative
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            if name.ends_with(".lock") {
                continue;
            }
            if name.starts_with("sharedindex.") {
                next.status = true;
                continue;
            }
            let first = relative.components().next().map(|c| c.as_os_str());
            match first.and_then(|name| name.to_str()) {
                Some("index" | "sharedindex") => next.status = true,
                Some("HEAD" | "refs" | "packed-refs") => {
                    next.refs = true;
                    next.status = true;
                }
                Some("config" | "config.worktree") => {
                    next.config = true;
                    next.status = true;
                }
                Some("info") => next.status = true,
                None => *next = Invalidation::all(),
                _ => {}
            }
        } else if let Ok(relative) = path.strip_prefix(root) {
            if relative.file_name().is_some_and(|name| name == ".git") {
                next.repository = true;
                continue;
            }
            // Native backends may report a directory instead of individual children.
            if relative.as_os_str().is_empty()
                || path.is_dir()
                || matches!(
                    relative.file_name().and_then(|name| name.to_str()),
                    Some(".gitignore" | ".gitattributes" | ".gitmodules")
                )
            {
                next.status = true;
            } else {
                next.paths.insert(relative.to_owned());
            }
        }
    }
    if next.paths.len() > 256 || next.status {
        next.paths.clear();
        next.status = true;
    }
}

impl Git {
    /// Update status without reloading branch/history/config when those are unchanged.
    pub fn refresh(
        &self,
        previous: &Snapshot,
        invalidation: &Invalidation,
    ) -> Result<Snapshot, String> {
        if invalidation.repository || invalidation.refs || invalidation.config {
            return self.inspect(&previous.root);
        }
        let root = &previous.root;
        let mut snapshot = previous.clone();
        if invalidation.status || !invalidation.paths.is_empty() {
            let mut args = strings(&["status", "--porcelain=v1", "-z", "--untracked-files=all"]);
            let mut paths = invalidation.paths.clone();
            // Keep both sides of an already detected rename in the same refresh.
            for change in &previous.changes {
                if invalidation.touches(change) {
                    if let Some(old) = &change.original {
                        paths.insert(old.clone());
                    }
                    paths.insert(change.path.clone());
                }
            }
            if !invalidation.status {
                args.push("--".into());
                for path in &paths {
                    validate_path(path)?;
                    args.push(path.as_os_str().to_owned());
                }
            }
            let changes = parse_status(&self.run(root, &args, None)?)?;
            if invalidation.status {
                snapshot.changes = changes;
            } else {
                snapshot.changes.retain(|change| {
                    !paths.iter().any(|path| {
                        change.path.starts_with(path)
                            || change
                                .original
                                .as_ref()
                                .is_some_and(|old| old.starts_with(path))
                    })
                });
                snapshot.changes.extend(changes);
                snapshot.changes.sort_by(|a, b| a.path.cmp(&b.path));
                snapshot.changes.dedup_by(|a, b| a.path == b.path);
            }
            let tree = if snapshot.changes.iter().any(Change::conflicted) {
                None
            } else {
                self.text(root, &["write-tree"]).ok()
            };
            // Never bless an unseen staged file by updating the index identity
            // from a path-only status query. Reload status before exposing it.
            if !invalidation.status && tree != previous.tree {
                return self.refresh(
                    previous,
                    &Invalidation {
                        status: true,
                        ..Default::default()
                    },
                );
            }
            snapshot.tree = tree;
        }
        Ok(snapshot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_batches_ignore_git_output_and_separate_files_from_repository_metadata() {
        let root = Path::new("/project");
        let metadata = [root.join(".git")];
        let event = |path: &str| {
            Event::new(EventKind::Modify(notify::event::ModifyKind::Any)).add_path(root.join(path))
        };
        let mut next = Invalidation::default();
        classify(root, &metadata, &event("src/中文.rs"), &mut next);
        assert_eq!(next.paths, BTreeSet::from([PathBuf::from("src/中文.rs")]));
        assert!(!next.status && !next.refs);
        classify(root, &metadata, &event(".git/objects/12/hash"), &mut next);
        classify(root, &metadata, &event(".git/index.lock"), &mut next);
        assert!(!next.status);
        classify(root, &metadata, &event(".git/index"), &mut next);
        assert!(next.status && next.paths.is_empty() && !next.refs);
        classify(root, &metadata, &event(".git/refs/heads/main"), &mut next);
        assert!(next.refs);
        let mut ignore = Invalidation::default();
        classify(root, &metadata, &event("nested/.gitignore"), &mut ignore);
        assert!(ignore.status);
        let mut nested = Invalidation::default();
        classify(root, &metadata, &event("nested/.git"), &mut nested);
        assert!(nested.repository);
        let mut flooded = Invalidation::default();
        for index in 0..300 {
            classify(
                root,
                &metadata,
                &event(&format!("src/file{index}")),
                &mut flooded,
            );
        }
        assert!(flooded.status && flooded.paths.is_empty());
    }
}
