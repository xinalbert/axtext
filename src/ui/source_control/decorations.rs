//! Cached Git decorations: disk state from Git, independent of open/dirty tabs.

use crate::git::{Change, Snapshot};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Status {
    Untracked,
    Added,
    Modified,
    Renamed,
    Deleted,
    Conflict,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Decoration {
    pub status: Status,
    pub count: usize,
}

impl Status {
    pub fn letter(self) -> char {
        match self {
            Self::Untracked => 'U',
            Self::Added => 'A',
            Self::Modified => 'M',
            Self::Renamed => 'R',
            Self::Deleted => 'D',
            Self::Conflict => '!',
        }
    }
    pub fn message(self) -> &'static str {
        match self {
            Self::Untracked => "git-status-untracked",
            Self::Added => "git-status-added",
            Self::Modified => "git-status-modified",
            Self::Renamed => "git-status-renamed",
            Self::Deleted => "git-status-deleted",
            Self::Conflict => "git-status-conflict",
        }
    }
}

fn status(change: &Change) -> Status {
    if change.conflicted() {
        Status::Conflict
    } else if change.index == '?' {
        Status::Untracked
    } else if change.index == 'D' || change.worktree == 'D' {
        Status::Deleted
    } else if change.index == 'R' || change.worktree == 'R' {
        Status::Renamed
    } else if change.index == 'A' {
        Status::Added
    } else {
        Status::Modified
    }
}

#[derive(Default)]
struct Repository {
    files: BTreeMap<PathBuf, Decoration>,
    directories: BTreeMap<PathBuf, [usize; 6]>,
}

#[derive(Default)]
pub(super) struct Cache {
    repositories: BTreeMap<PathBuf, Repository>,
}

impl Cache {
    pub(super) fn remove(&mut self, root: &Path) {
        self.repositories.remove(root);
    }

    pub fn update(&mut self, snapshot: &Snapshot) {
        let repo = self.repositories.entry(snapshot.root.clone()).or_default();
        let next: BTreeMap<_, _> = snapshot
            .changes
            .iter()
            .map(|change| {
                (
                    snapshot.root.join(&change.path),
                    Decoration {
                        status: status(change),
                        count: 1,
                    },
                )
            })
            .collect();
        let changed: Vec<_> = repo
            .files
            .keys()
            .chain(next.keys())
            .filter(|path| {
                repo.files.get(*path).map(|item| item.status)
                    != next.get(*path).map(|item| item.status)
            })
            .cloned()
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        for path in changed {
            let old = repo.files.remove(&path);
            let new = next.get(&path).copied();
            for parent in path
                .ancestors()
                .skip(1)
                .take_while(|parent| parent.starts_with(&snapshot.root))
            {
                let counts = repo.directories.entry(parent.to_owned()).or_default();
                if let Some(old) = old {
                    counts[old.status as usize] = counts[old.status as usize].saturating_sub(1);
                }
                if let Some(new) = new {
                    counts[new.status as usize] += 1;
                }
                if counts.iter().all(|count| *count == 0) {
                    repo.directories.remove(parent);
                }
            }
            if let Some(new) = new {
                repo.files.insert(path, new);
            }
        }
    }

    pub fn get(&self, path: &Path, directory: bool) -> Option<Decoration> {
        let (_, repo) = self
            .repositories
            .iter()
            .filter(|(root, _)| path.starts_with(root))
            .max_by_key(|(root, _)| root.components().count())?;
        if directory {
            let counts = repo.directories.get(path)?;
            let status = [
                Status::Untracked,
                Status::Added,
                Status::Modified,
                Status::Renamed,
                Status::Deleted,
                Status::Conflict,
            ]
            .into_iter()
            .rev()
            .find(|status| counts[*status as usize] > 0)?;
            Some(Decoration {
                status,
                count: counts.iter().sum(),
            })
        } else {
            repo.files.get(path).copied()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{atomic::AtomicBool, Arc};

    #[test]
    fn marks_parent_directories_and_clears_only_the_updated_repository() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let git = crate::git::Git::new("git", Arc::new(AtomicBool::new(false)));
        let mut one = git.init(first.path()).unwrap();
        let mut two = git.init(second.path()).unwrap();
        one.changes = vec![
            Change {
                path: "src/main.rs".into(),
                original: None,
                index: ' ',
                worktree: 'M',
            },
            Change {
                path: "src/new.rs".into(),
                original: None,
                index: '?',
                worktree: '?',
            },
        ];
        two.changes = vec![Change {
            path: "other.txt".into(),
            original: None,
            index: 'A',
            worktree: ' ',
        }];
        let mut cache = Cache::default();
        cache.update(&one);
        cache.update(&two);
        assert_eq!(
            cache
                .get(&one.root.join("src/main.rs"), false)
                .unwrap()
                .status,
            Status::Modified
        );
        assert_eq!(
            cache
                .get(&one.root.join("src/new.rs"), false)
                .unwrap()
                .status,
            Status::Untracked
        );
        assert_eq!(cache.get(&one.root.join("src"), true).unwrap().count, 2);
        one.changes.clear();
        cache.update(&one);
        assert!(cache.get(&one.root.join("src"), true).is_none());
        assert_eq!(
            cache
                .get(&two.root.join("other.txt"), false)
                .unwrap()
                .status,
            Status::Added
        );
    }
}
