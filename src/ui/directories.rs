//! Project folder enumeration for quick open and the sidebar.

use super::{file_name, App, SideRow};
use crate::cmd::{Cmd, Item, OverlayCandidates};
use std::collections::HashSet;
use std::ffi::OsString;
use std::fs::{self, FileType};
use std::path::{Path, PathBuf};
use std::sync::{Arc, atomic::{AtomicBool, Ordering}, mpsc};
use std::time::SystemTime;

struct Entry {
    name: OsString,
    kind: Option<FileType>,
}

impl Entry {
    fn is_dir(&self, path: &Path) -> bool {
        match self.kind {
            Some(kind) if !kind.is_symlink() => kind.is_dir(),
            _ => path.is_dir(),
        }
    }
}

fn read_entries(path: &Path, cancelled: impl Fn() -> bool) -> std::io::Result<Vec<Entry>> {
    Ok(fs::read_dir(path)?
        .take_while(|_| !cancelled())
        .flatten()
        .map(|entry| Entry {
            name: entry.file_name(),
            kind: entry.file_type().ok(),
        })
        .collect())
}

fn directory_stamp(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).ok()?.modified().ok()
}

fn sidebar_entries(path: &Path) -> (Vec<(PathBuf, bool)>, Option<SystemTime>) {
    // Read the timestamp before enumeration so a concurrent change triggers another scan.
    let mut stamp = directory_stamp(path);
    let Ok(entries) = read_entries(path, || false) else {
        return (Vec::new(), None);
    };
    let mut children = Vec::new();
    for entry in entries {
        if entry.name.to_string_lossy().starts_with('.') {
            continue;
        }
        let child = path.join(&entry.name);
        if entry.kind.is_none_or(|kind| kind.is_symlink()) {
            // The target can change type without modifying the directory containing the link.
            stamp = None;
        }
        let is_dir = entry.is_dir(&child);
        children.push((entry.name, child, is_dir));
    }
    children.sort_unstable_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
    (
        children
            .into_iter()
            .map(|(_, path, dir)| (path, dir))
            .collect(),
        stamp,
    )
}

pub(crate) struct FileScan {
    cancelled: Arc<AtomicBool>,
    result: mpsc::Receiver<OverlayCandidates>,
}

impl Drop for FileScan {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

fn file_items(
    folders: &[PathBuf],
    recent: &[PathBuf],
    locale: crate::i18n::Locale,
    stopped: &AtomicBool,
) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    let cancelled = || stopped.load(Ordering::Relaxed);
    let recent_paths: HashSet<_> = recent.iter().collect();
    for folder in folders {
        let mut stack: Vec<(PathBuf, usize)> = vec![(folder.clone(), 0)];
        let mut seen = 0usize;
        while let Some((dir, depth)) = stack.pop() {
            if cancelled() {
                return Vec::new();
            }
            if seen > 3000 {
                break;
            }
            let Ok(mut entries) = read_entries(&dir, cancelled) else {
                continue;
            };
            seen += entries.len();
            entries.sort_unstable_by(|a, b| a.name.cmp(&b.name));
            for entry in entries {
                if cancelled() {
                    return Vec::new();
                }
                let name = entry.name.to_string_lossy();
                if name.starts_with('.') || name == "node_modules" || name == "target" {
                    continue;
                }
                let p = dir.join(&entry.name);
                let is_dir = entry.is_dir(&p);
                if !is_dir && recent_paths.contains(&p) {
                    continue;
                }
                let rel = p
                    .strip_prefix(folder)
                    .unwrap_or(&p)
                    .to_string_lossy()
                    .replace(std::path::MAIN_SEPARATOR, "/");
                let detail = if folders.len() > 1 {
                    format!("{}/{rel}", file_name(folder))
                } else {
                    rel
                };
                if is_dir {
                    out.push(Item {
                        label: format!("{name}/"),
                        title: None,
                        detail,
                        cmd: Cmd::OpenFolder(Some(p.clone())),
                    });
                    if depth < 2 {
                        stack.push((p, depth + 1));
                    }
                } else {
                    out.push(Item {
                        label: name.into_owned(),
                        title: None,
                        detail,
                        cmd: Cmd::OpenPath(p.to_string_lossy().to_string()),
                    });
                }
            }
        }
    }
    let mut listed = HashSet::new();
    for p in recent
        .iter()
        .filter(|path| listed.insert(*path))
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        let name = p
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| p.display().to_string());
        let abs = p.to_string_lossy().to_string();
        out.push(Item {
            label: name,
            title: None,
            detail: locale
                .with("item-recent", [("path", abs.as_str().into())])
                .into_owned(),
            cmd: Cmd::OpenPath(abs),
        });
    }
    out
}

impl App {
    #[cfg(test)]
    pub fn file_items(&self) -> Vec<Item> {
        file_items(&self.folders, &self.recent, self.locale, &AtomicBool::new(false))
    }

    pub(crate) fn scan_quick_open(&self, ctx: &egui::Context) -> Option<FileScan> {
        let folders = self.folders.clone();
        let recent = self.recent.clone();
        let locale = self.locale;
        let cancelled = Arc::new(AtomicBool::new(false));
        let stop = cancelled.clone();
        let wake = ctx.clone();
        let (send, result) = mpsc::sync_channel(1);
        if let Err(error) = std::thread::Builder::new().name("axtext-quick-open".into()).spawn(move || {
            let items = file_items(&folders, &recent, locale, &stop);
            if !stop.load(Ordering::Relaxed) {
                let candidates = OverlayCandidates::new(items, true);
                let _ = send.send(candidates);
                wake.request_repaint();
            }
        }) {
            eprintln!("Could not start quick open scan: {error}");
            return None;
        }
        Some(FileScan { cancelled, result })
    }

    pub(super) fn poll_file_scan(&mut self) {
        let Some(overlay) = &mut self.overlay else { return };
        let Some(scan) = &overlay.file_scan else { return };
        match scan.result.try_recv() {
            Ok(candidates) => {
                overlay.candidates = candidates;
                overlay.file_scan = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => overlay.file_scan = None,
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    // ------------------------------------------------------------- side bar

    /// Flatten the expanded folder tree in display order.
    pub fn refresh_side(&mut self) {
        self.sidebar_stamps.clear();
        let mut rows: Vec<SideRow> = Vec::new();
        for (root, folder) in self.folders.iter().enumerate() {
            let expanded = self.side_open_dirs.get(folder);
            let mut stack = vec![vec![(folder.clone(), true)].into_iter()];
            loop {
                let depth = stack.len().saturating_sub(1);
                let Some(entries) = stack.last_mut() else {
                    break;
                };
                let Some((path, dir)) = entries.next() else {
                    stack.pop();
                    continue;
                };
                let open = dir && expanded.is_some_and(|dirs| dirs.contains(&path));
                if open {
                    let (children, stamp) = sidebar_entries(&path);
                    self.sidebar_stamps.push((path.clone(), stamp));
                    stack.push(children.into_iter());
                }
                rows.push(SideRow {
                    label: file_name(&path),
                    path,
                    root,
                    depth,
                    dir,
                    open,
                });
            }
        }
        self.side_rows = rows;
        self.layout_dirty = true;
    }

    pub(super) fn refresh_changed_directories(&mut self) {
        if self
            .sidebar_stamps
            .iter()
            .any(|(path, stamp)| stamp.is_none() || directory_stamp(path) != *stamp)
        {
            self.refresh_side();
        }
    }

    /// Toggle a folder row, or open a file row.
    pub fn side_click(&mut self, index: usize, ctx: &egui::Context) {
        let Some(row) = self.side_rows.get(index).cloned() else {
            return;
        };
        let path = row.path;
        if row.dir {
            let dirs = self
                .side_open_dirs
                .entry(self.folders[row.root].clone())
                .or_default();
            if !dirs.remove(&path) {
                dirs.insert(path);
            }
            self.refresh_side();
            ctx.request_repaint();
            return;
        }
        self.open_path(&path, ctx);
        if !self.file_modal_visible() {
            self.focus_editor(ctx);
        }
        self.sync_split();
    }

    pub(crate) fn remove_sidebar_folder(&mut self, index: usize, ctx: &egui::Context) {
        let folder = self.folders.remove(index);
        self.side_open_dirs.remove(&folder);
        self.refresh_side();
        ctx.request_repaint();
    }
}
