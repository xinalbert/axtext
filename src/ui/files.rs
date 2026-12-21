//! File operations and the lifecycle of documents open in tabs.

pub(crate) mod comparison;

use super::{App, Prompt, Tab};
use super::workspace::{CloseDecision, WindowRequest};
use crate::buffer::{Buffer, DocumentVersion, SaveResult};
use crate::cmd::PanelKind;
use crate::file_io::{Encoding, FileStamp, LineEnding};
use crate::loading::{Load, BACKGROUND_OPEN_BYTES, MAX_LOADS};
use crate::prefs::Settings;
use std::collections::VecDeque;
use std::future::Future;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Poll, Wake, Waker};

#[derive(Default)]
pub(super) struct Files {
    close_request: Option<CloseRequest>,
    save_dialog: Option<SaveDialog>,
    save_conflict: Option<SaveConflict>,
    saving: Option<Saving>,
    save_queue: VecDeque<u64>,
    format_dialog: bool,
    reload_request: Option<(DocumentVersion, Option<Encoding>)>,
    last_disk_check: f64,
    loads: Vec<PendingLoad>,
    open_errors: VecDeque<OpenError>,
}

pub(crate) enum FileDialog<'a> {
    OpenError {
        path: &'a Path,
        error: &'a io::Error,
    },
    Conflict {
        path: &'a Path,
        same_file: bool,
        exists: bool,
    },
    Reload,
    Format,
    Close(&'a Tab),
}

struct OpenError {
    path: PathBuf,
    error: io::Error,
    document: Option<DocumentVersion>,
}

struct PendingLoad {
    path: PathBuf,
    replace: DocumentVersion,
    expected_page: Option<FileStamp>,
    indentation: (usize, bool, bool),
    worker: Load,
}

struct CloseRequest {
    tabs: Vec<u64>,
    discarded: Vec<u64>,
    kind: CloseKind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CloseKind {
    Tab,
    AllTabs,
    Window,
    Quit,
}

struct SaveConflict {
    source: DocumentVersion,
    path: PathBuf,
    observed: Option<FileStamp>,
    same_file: bool,
}

struct SaveDialog {
    source: DocumentVersion,
    picker: Option<SavePicker>,
}

type SavePicker = Pin<Box<dyn Future<Output = Option<rfd::FileHandle>> + Send>>;

struct SaveDialogWake(egui::Context, egui::ViewportId);

impl Wake for SaveDialogWake {
    fn wake(self: Arc<Self>) {
        self.0.request_repaint_of(self.1);
    }
}

struct Saving {
    tab: u64,
    path: PathBuf,
    result: std::sync::mpsc::Receiver<std::io::Result<SaveResult>>,
}

pub(super) fn should_load_in_background(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|metadata| metadata.len() >= BACKGROUND_OPEN_BYTES)
}

pub(super) fn startup_tabs(
    settings: &Settings,
    files: &[PathBuf],
    file_operations: &mut Files,
) -> (Vec<Tab>, VecDeque<u64>) {
    let mut tabs: Vec<Tab> = Vec::new();
    let mut startup_restore = VecDeque::new();
    let mut seen = std::collections::HashSet::new();
    for requested in files {
        let f = match std::path::absolute(requested) {
            Ok(path) => path,
            Err(error) => {
                file_operations.queue_open_error(requested.clone(), error, None);
                continue;
            }
        };
        if f.is_dir() || !seen.insert(f.clone()) {
            continue;
        }
        if files.len() > 1 || should_load_in_background(&f) {
            let tab = loading_tab(f, settings, None, None);
            startup_restore.push_back(tab.id);
            tabs.push(tab);
            continue;
        }
        match Buffer::from_file(&f, settings) {
            Ok(buf) => tabs.push(Tab::new(buf)),
            Err(error) => file_operations.queue_open_error(f, error, None),
        }
    }
    (tabs, startup_restore)
}

impl Files {
    pub(super) fn queue_open_error(
        &mut self,
        path: PathBuf,
        error: io::Error,
        document: Option<DocumentVersion>,
    ) {
        crate::diagnostics::record(crate::diagnostics::Event::FileOpenError);
        self.open_errors.push_back(OpenError {
            path,
            error,
            document,
        });
    }
}

fn loading_tab(path: PathBuf, settings: &Settings, encoding: Option<Encoding>, offset: Option<u64>) -> Tab {
    let mut tab = Tab::new(Buffer::untitled(settings));
    tab.buf.path = Some(path.clone());
    tab.pending_view = Some(crate::session::SavedTab {
        id: tab.id, path: Some(path), encoding, page_offset: offset,
        ..Default::default()
    });
    tab
}

impl App {
    pub(crate) fn is_saving(&self) -> bool {
        self.files.saving.is_some()
    }

    pub(crate) fn is_loading(&self) -> bool {
        !self.files.loads.is_empty() || !self.startup_restore.is_empty()
    }

    pub(super) fn tab_is_loading(&self, id: u64) -> bool {
        self.startup_restore.contains(&id) || self.files.loads.iter()
            .any(|load| load.replace.tab == id)
    }

    pub(crate) fn cancel_loads(&mut self) {
        self.files.loads.clear();
        self.startup_restore.clear();
        self.set_message("status-open-cancelled");
    }

    fn cancel_tab_loads(&mut self, id: u64) {
        self.startup_restore.retain(|queued| *queued != id);
        self.files
            .loads
            .retain(|load| load.replace.tab != id);
    }

    pub(crate) fn open_path(&mut self, path: &Path, ctx: &egui::Context) {
        self.open_path_encoded(path, None, false, ctx);
    }

    pub(super) fn open_dropped_files(&mut self, ctx: &egui::Context) {
        if !self.accepts_external_paths() {
            return;
        }
        let files = ctx.input_mut(|input| std::mem::take(&mut input.raw.dropped_files));
        if files.is_empty() {
            return;
        }
        self.open_external_paths(files.into_iter().map(|file| file.path().to_owned()).collect(), ctx);
    }

    pub(super) fn accepts_external_paths(&self) -> bool {
        !self.suspended
            && !self.settings_prompt_open()
            && !self.file_modal_visible()
            && self.prompt == Prompt::None
    }

    pub(super) fn open_external_paths(&mut self, paths: Vec<PathBuf>, ctx: &egui::Context) {
        self.dragging = false;
        self.cancel_composition();
        self.close_overlay(ctx);
        self.open_paths(paths, ctx);
        self.sync_split();
    }

    pub(crate) fn open_paths(&mut self, paths: Vec<PathBuf>, ctx: &egui::Context) {
        let background = paths.len() > 1;
        for path in paths {
            self.open_path_encoded(&path, None, background, ctx);
        }
    }

    fn open_path_encoded(&mut self, path: &Path, encoding: Option<Encoding>, background: bool, ctx: &egui::Context) {
        let absolute = match std::path::absolute(path) {
            Ok(path) => path,
            Err(error) => {
                self.files.queue_open_error(path.to_owned(), error, None);
                ctx.request_repaint();
                return;
            }
        };
        let path = absolute.as_path();
        if path.is_dir() {
            let canonical = path.canonicalize().ok();
            let existing = self.folders.iter().find(|folder| {
                folder.as_path() == path || canonical.as_ref().is_some_and(|canonical| {
                    folder.canonicalize().is_ok_and(|folder| &folder == canonical)
                })
            });
            let folder = if let Some(existing) = existing {
                existing.clone()
            } else {
                self.folders.push(absolute.clone());
                absolute
            };
            self.side_open_dirs.entry(folder.clone()).or_default().insert(folder);
            self.side_open = true;
            self.settings.side_bar_visible = true;
            self.refresh_side();
            self.set_message("status-show-folder");
            ctx.request_repaint();
            return;
        }
        let existing = self.tabs.iter().position(|tab| !self.is_settings_tab(tab.id) && tab.buf.path.as_deref() == Some(path));
        if let Some(i) = existing {
            self.cur = i;
            if encoding.is_some()
                || (self.tabs[i].pending_view.is_some() && !self.tab_is_loading(self.tabs[i].id))
            {
                self.request_reload(encoding, ctx);
            }
            self.after_edit(ctx);
            self.focus_editor(ctx);
            self.set_status(&self.locale.with("status-switch-file", [("name", file_name(path).into())]));
            return;
        }
        if background || should_load_in_background(path) {
            self.start_load(path.to_owned(), encoding, None, None, None, ctx);
            self.focus_editor(ctx);
            return;
        }
        match Buffer::open(path, &self.settings, encoding) {
            Ok(buf) => {
                let reveal = buf.reveal;
                self.tabs.push(Tab::new(buf));
                self.cur = self.tabs.len() - 1;
                self.remember(path);
                if let Some(p) = reveal {
                    self.goto_line(p.line);
                }
                self.after_edit(ctx);
                self.focus_editor(ctx);
                self.set_status(&self.locale.with("status-open-file", [("name", file_name(path).into())]));
            }
            Err(error) => {
                self.files.queue_open_error(absolute, error, None);
                ctx.request_repaint();
            }
        }
    }

    pub(super) fn start_restored_loads(&mut self, ctx: &egui::Context) {
        while self.files.loads.len() < MAX_LOADS {
            let Some(id) = self.startup_restore.pop_front() else {
                break;
            };
            let Some(tab) = self.tabs.iter().find(|tab| tab.id == id) else {
                continue;
            };
            if let Some(view) = &tab.pending_view {
                if let Some(path) = &view.path {
                    self.start_load(
                        path.clone(), view.encoding, view.page_offset, Some(tab.document_version()), None, ctx,
                    );
                }
            }
        }
    }

    fn start_load(
        &mut self,
        path: PathBuf,
        encoding: Option<Encoding>,
        offset: Option<u64>,
        replace: Option<DocumentVersion>,
        expected_page: Option<FileStamp>,
        ctx: &egui::Context,
    ) {
        let replace = if let Some(version) = replace {
            self.cancel_tab_loads(version.tab);
            version
        } else {
            // Reserve the tab before starting I/O so completion order cannot
            // reorder files or replace the editor the user has switched to.
            let tab = loading_tab(path.clone(), &self.settings, encoding, offset);
            let version = tab.document_version();
            if self.tabs.len() == 1 && self.tabs[0].buf.path.is_none()
                && self.tabs[0].buf.is_empty_file() && !self.tabs[0].buf.dirty
                && !self.tabs[0].saving
            {
                self.tabs[0] = tab;
                self.cur = 0;
            } else {
                self.tabs.push(tab);
                self.cur = self.tabs.len() - 1;
            }
            version
        };
        let worker = Load::start(path.clone(), self.settings.clone(), encoding, offset, ctx);
        self.files.loads.push(PendingLoad {
            path,
            replace,
            expected_page,
            indentation: self.settings.indentation(),
            worker,
        });
        ctx.request_repaint();
    }

    pub(crate) fn finish_loads(&mut self, ctx: &egui::Context) {
        let mut index = 0;
        let mut completed = 0;
        while index < self.files.loads.len() && completed < MAX_LOADS {
            let Some(result) = self.files.loads[index].worker.poll() else {
                index += 1;
                continue;
            };
            let load = self.files.loads.remove(index);
            completed += 1;
            let Some(tab) = self.tabs.iter_mut().find(|tab| {
                tab.document_version() == load.replace
                    && tab.buf.path.as_ref() == Some(&load.path)
                    && !tab.saving
            }) else {
                self.set_message("status-reload-skipped");
                continue;
            };
            match result {
                Ok(mut loaded) => {
                    if load
                        .expected_page
                        .as_ref()
                        .is_some_and(|stamp| loaded.buffer.disk_stamp.as_ref() != Some(stamp))
                    {
                        self.set_message("status-preview-changed");
                        continue;
                    }
                    let view = tab.pending_view.take();
                    let restored = view.is_some();
                    loaded.buffer.refresh_preferences(
                        &self.settings,
                        load.indentation != self.settings.indentation(),
                        loaded.page.is_none(),
                    );
                    tab.replace_buffer(loaded.buffer, loaded.page);
                    if let Some(view) = view {
                        view.restore_view(&mut tab.buf);
                    }
                    self.remember(&load.path);
                    self.set_status(&self.locale.with("status-open-file", [("name", file_name(&load.path).into())]));
                    if restored {
                        self.layout_dirty = true;
                        self.refresh_changed_directories();
                        ctx.request_repaint();
                    } else {
                        self.after_edit(ctx);
                    }
                }
                Err(error) => {
                    self.files.queue_open_error(load.path, error, Some(load.replace));
                    ctx.request_repaint();
                }
            }
        }
        if completed == MAX_LOADS && !self.files.loads.is_empty() {
            ctx.request_repaint();
        }
    }

    pub(super) fn open_preview_search_page(
        &mut self,
        preview: &crate::project_search::Preview,
        offset: u64,
        ctx: &egui::Context,
    ) -> bool {
        let Some(index) = self.tabs.iter().position(|tab| {
            tab.id == preview.tab
                && tab.buf.path.as_ref() == Some(&preview.path)
                && tab.buf.disk_stamp.as_ref() == Some(&preview.stamp)
                && tab.buf.format.encoding == preview.encoding
                && tab.page.is_some_and(|page| offset < page.len)
        }) else {
            return false;
        };
        if FileStamp::at(&preview.path).ok().flatten().as_ref() != Some(&preview.stamp) {
            return false;
        }
        self.cur = index;
        let tab = &self.tabs[index];
        if tab.page.is_some_and(|page| page.offset != offset) || self.tab_is_loading(tab.id) {
            self.start_load(
                preview.path.clone(),
                Some(preview.encoding),
                Some(offset),
                Some(tab.document_version()),
                Some(preview.stamp.clone()),
                ctx,
            );
        }
        self.sync_split();
        self.focus_editor(ctx);
        true
    }

    pub(crate) fn change_page(&mut self, forward: bool, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get(self.cur) else { return };
        let (Some(page), Some(path)) = (tab.page, tab.buf.path.clone()) else {
            return;
        };
        let offset = if forward {
            page.offset + crate::file_io::PAGE_BYTES
        } else {
            page.offset.saturating_sub(crate::file_io::PAGE_BYTES)
        };
        if offset != page.offset && offset < page.len {
            self.start_load(
                path,
                page.encoding,
                Some(offset),
                Some(tab.document_version()),
                tab.buf.disk_stamp.clone(),
                ctx,
            );
        }
    }

    pub(crate) fn close_tab(&mut self, index: usize, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get(index) else {
            return;
        };
        if self.is_settings_tab(tab.id) {
            self.close_settings_tab(ctx);
            return;
        }
        if tab.saving {
            self.set_message("status-wait-save");
            return;
        }
        if tab.buf.dirty {
            self.files.close_request = Some(CloseRequest {
                tabs: vec![tab.id],
                discarded: Vec::new(),
                kind: CloseKind::Tab,
            });
            ctx.request_repaint();
        } else {
            self.remove_tab(index, ctx);
        }
    }

    fn remove_tab(&mut self, index: usize, ctx: &egui::Context) {
        self.cancel_tab_loads(self.tabs[index].id);
        let mut tab = self.tabs.remove(index);
        if self.workspace_managed {
            self.closed_tabs.push(tab);
        } else {
            tab.clear_recovery();
        }
        self.finish_tab_removal(index, ctx);
    }

    pub(super) fn finish_tab_removal(&mut self, index: usize, ctx: &egui::Context) {
        if index < self.cur {
            self.cur -= 1;
        }
        self.cur = self.cur.min(self.tabs.len().saturating_sub(1));
        self.sync_split();
        self.cancel_composition();
        self.dragging = false;
        self.search.clear_results();
        if self.tabs.is_empty() {
            self.search.clear();
            self.reg.text = egui::Rect::NOTHING;
            self.reg.minimap = egui::Rect::NOTHING;
            if matches!(self.panel, PanelKind::Find | PanelKind::Replace) {
                self.panel_open = false;
            }
            if matches!(self.prompt, Prompt::GotoLine) {
                self.prompt = Prompt::None;
            }
        }
        self.refresh_changed_directories();
        self.after_edit(ctx);
        self.focus_editor(ctx);
    }

    pub(crate) fn close_all_tabs(&mut self, ctx: &egui::Context) {
        if self.is_saving() || self.file_modal_visible() {
            return;
        }
        if !self.prepare_settings_close(super::settings_page::Close::AllTabs, ctx) {
            ctx.request_repaint();
            return;
        }
        self.source_control.diff_open = false;
        self.source_control.diff_active = false;
        self.file_comparison = None;
        self.files.close_request = Some(CloseRequest {
            tabs: self.tabs.iter().map(|tab| tab.id).collect(),
            discarded: Vec::new(),
            kind: CloseKind::AllTabs,
        });
        self.advance_close(ctx);
    }

    pub fn request_quit(&mut self, ctx: &egui::Context) {
        self.window_request = Some(WindowRequest::Quit);
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }

    pub(crate) fn request_close_window(&mut self, ctx: &egui::Context) {
        if self.source_control.mutating() {
            self.set_message("git-wait-operation");
            return;
        }
        self.window_request = Some(WindowRequest::Close);
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }

    pub(super) fn begin_window_close(&mut self, kind: CloseKind, ctx: &egui::Context) -> bool {
        if self.is_saving() || self.file_modal_visible() || self.source_control.mutating() {
            return false;
        }
        let tabs = self
            .tabs
            .iter()
            .filter(|t| t.buf.dirty)
            .map(|t| t.id)
            .collect();
        self.files.close_request = Some(CloseRequest {
            tabs,
            discarded: Vec::new(),
            kind,
        });
        self.advance_close(ctx);
        true
    }

    pub fn finish_close(&mut self, discard: bool, ctx: &egui::Context) {
        let Some(request) = &mut self.files.close_request else {
            return;
        };
        let Some(id) = request.tabs.first().copied() else {
            return;
        };
        if self.tabs.iter().any(|tab| tab.id == id && tab.saving) {
            return;
        }
        if discard {
            request.discarded.push(id);
            self.advance_close(ctx);
        } else if self.save_tab(id, ctx) {
            self.finish_saved_close(id, ctx);
        }
    }

    fn advance_close(&mut self, ctx: &egui::Context) {
        let Some(mut request) = self.files.close_request.take() else {
            return;
        };
        if matches!(request.kind, CloseKind::Tab | CloseKind::AllTabs) {
            while let Some(id) = request.tabs.first().copied() {
                if let Some(index) = self.tabs.iter().position(|tab| tab.id == id) {
                    if self.tabs[index].buf.dirty && !request.discarded.contains(&id) {
                        self.files.close_request = Some(request);
                        break;
                    }
                    self.remove_tab(index, ctx);
                }
                request.tabs.remove(0);
            }
            ctx.request_repaint();
            return;
        }
        request.tabs.retain(|id| {
            self.tabs
                .iter()
                .any(|t| t.id == *id && t.buf.dirty && !request.discarded.contains(id))
        });
        if !request.tabs.is_empty() {
            self.files.close_request = Some(request);
        } else {
            match request.kind {
                CloseKind::Window => {
                    self.suspended = true;
                    self.close_decision = Some(CloseDecision::Window);
                }
                CloseKind::Quit => {
                    self.suspended = true;
                    self.close_decision = Some(CloseDecision::Quit(Some(request.discarded)));
                }
                CloseKind::Tab | CloseKind::AllTabs => unreachable!("handled tab closure above"),
            }
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
        ctx.request_repaint();
    }

    fn remember(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_path_buf());
        if self.recent.len() > 80 {
            self.recent.truncate(80);
        }
        self.refresh_changed_directories();
    }

    pub(crate) fn save_current(&mut self, ctx: &egui::Context) {
        if let Some(tab) = self.tabs.get(self.cur) {
            self.save_tab(tab.id, ctx);
        }
    }

    pub(crate) fn save_current_as(&mut self, ctx: &egui::Context) {
        let Some(source) = self.tabs.get(self.cur).map(Tab::document_version) else { return };
        self.request_save_dialog(source, ctx);
    }

    pub(crate) fn save_all(&mut self, ctx: &egui::Context) {
        if self.settings_dirty() && !self.save_settings(ctx) {
            return;
        }
        let mut pending: Vec<_> = self.tabs.iter().filter(|tab| tab.buf.dirty && !self.is_settings_tab(tab.id)).collect();
        pending.sort_by_key(|tab| tab.buf.path.is_none());
        self.files.save_queue = pending.into_iter().map(|tab| tab.id).collect();
        self.continue_save_all(ctx);
    }

    fn save_tab(&mut self, id: u64, ctx: &egui::Context) -> bool {
        if self.is_settings_tab(id) { return false; }
        let Some(tab) = self.tabs.iter().find(|t| t.id == id) else {
            return false;
        };
        if let Some(path) = tab.buf.path.clone() {
            self.request_write(id, path, ctx)
        } else {
            self.request_save_dialog(tab.document_version(), ctx);
            false
        }
    }

    fn continue_save_all(&mut self, ctx: &egui::Context) {
        while let Some(id) = self.files.save_queue.pop_front() {
            if !self.save_tab(id, ctx) {
                if self.files.saving.is_none()
                    && self.files.save_conflict.is_none()
                    && self.files.save_dialog.is_none()
                {
                    self.files.save_queue.clear();
                }
                break;
            }
        }
    }

    fn request_write(&mut self, id: u64, path: PathBuf, ctx: &egui::Context) -> bool {
        let path = match std::path::absolute(&path) {
            Ok(path) => path,
            Err(error) => return self.report_file_error(&error.to_string()),
        };
        let Some(tab) = self.tabs.iter().find(|t| t.id == id) else {
            return false;
        };
        if self.files.saving.is_some() {
            return self.report_file_error(&self.locale.text("status-other-save"));
        }
        if tab.page.is_some() {
            return self.report_file_error(&self.locale.text("status-preview-read-only"));
        }
        if tab.pending_view.is_some() {
            return self.report_file_error(&self.locale.text("status-window-busy"));
        }
        let observed = match FileStamp::at(&path) {
            Ok(observed) => observed,
            Err(error) => return self.report_file_error(&self.locale.with("file-system-error", [
                ("error", error.to_string().into()),
            ])),
        };
        let canonical = observed
            .is_some()
            .then(|| std::fs::canonicalize(&path).ok())
            .flatten();
        let aliases_target = |candidate: &Tab| {
            candidate.buf.path.as_ref().is_some_and(|open| {
                open == &path
                    || canonical.as_ref().is_some_and(|canonical| {
                        std::fs::canonicalize(open).is_ok_and(|open| &open == canonical)
                    })
                    || candidate
                        .buf
                        .disk_stamp
                        .as_ref()
                        .zip(observed.as_ref())
                        .is_some_and(|(open, observed)| open.same_identity(observed))
            })
        };
        let same_file = aliases_target(tab);
        if same_file && tab.is_read_only() {
            return self.report_file_error(&self.locale.text("status-copy-read-only"));
        }
        let expected = if same_file {
            tab.buf.disk_stamp.as_ref()
        } else {
            None
        };
        if self
            .tabs
            .iter()
            .any(|other| other.id != id && aliases_target(other))
        {
            return self.report_file_error(&self.locale.text("status-file-open-elsewhere"));
        }
        if observed.as_ref() != expected {
            self.files.save_conflict = Some(SaveConflict {
                source: tab.document_version(),
                path,
                observed,
                same_file,
            });
            return false;
        }
        self.write_tab(id, &path, observed.as_ref(), ctx)
    }

    pub fn confirm_write(&mut self, ctx: &egui::Context) {
        let Some(conflict) = self.files.save_conflict.take() else {
            return;
        };
        if !self.check_save_source(conflict.source) {
            return;
        }
        let id = conflict.source.tab;
        if self.write_tab(id, &conflict.path, conflict.observed.as_ref(), ctx) {
            self.finish_saved_close(id, ctx);
            self.continue_save_all(ctx);
        } else if self.files.saving.is_none() {
            self.files.save_queue.clear();
        }
    }

    pub fn conflict_save_as(&mut self, ctx: &egui::Context) {
        if let Some(conflict) = self.files.save_conflict.take() {
            if self.check_save_source(conflict.source) {
                self.request_save_dialog(conflict.source, ctx);
            }
        }
    }

    pub fn cancel_save_conflict(&mut self) {
        self.files.save_conflict = None;
        self.files.save_queue.clear();
        if self.files.close_request.as_ref().is_some_and(|request| request.kind == CloseKind::AllTabs) {
            self.cancel_close();
        }
    }

    pub fn cancel_close(&mut self) {
        if self.files.close_request.take().is_some_and(|request| request.kind == CloseKind::Quit) {
            self.close_decision = Some(CloseDecision::Quit(None));
        }
    }

    fn finish_saved_close(&mut self, id: u64, ctx: &egui::Context) {
        if !self
            .files
            .close_request
            .as_ref()
            .is_some_and(|r| r.tabs.first() == Some(&id))
        {
            return;
        }
        self.advance_close(ctx);
    }

    fn write_tab(
        &mut self,
        id: u64,
        path: &Path,
        expected: Option<&FileStamp>,
        ctx: &egui::Context,
    ) -> bool {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return false;
        };
        if tab.buf.should_save_in_background() {
            let snapshot = tab.buf.draft_snapshot();
            let settings = self.settings.clone();
            let expected = expected.cloned();
            let destination = path.to_owned();
            let (send, result) = std::sync::mpsc::sync_channel(1);
            let wake = ctx.clone();
            tab.saving = true;
            self.cancel_tab_loads(id);
            std::thread::spawn(move || {
                let _ =
                    send.send(snapshot.prepare_save(&destination, &settings, expected.as_ref()));
                wake.request_repaint();
            });
            self.files.saving = Some(Saving {
                tab: id,
                path: path.to_owned(),
                result,
            });
            self.set_message("status-saving");
            return false;
        }
        match tab.buf.prepare_save(path, &self.settings, expected) {
            Ok(result) => self.commit_saved_tab(id, path, result),
            Err(error) => self.report_file_error(&self.locale.with("status-save-error", [("error", error.to_string().into())])),
        }
    }

    fn commit_saved_tab(&mut self, id: u64, path: &Path, result: SaveResult) -> bool {
        let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id) else {
            return false;
        };
        let encoding_conflict = result.encoding_conflict;
        tab.buf.commit_save(path, result, self.time * 1000.0);
        let encoding = tab.buf.format.encoding;
        tab.clear_recovery();
        tab.external_change = false;
        // Saving can replace the backing file or rebind the tab without editing its text.
        self.cancel_tab_loads(id);
        self.remember(path);
        if let Some(project_encoding) = encoding_conflict {
            let message = self.locale.with("status-saved-encoding-conflict", [
                ("name", file_name(path).into()),
                ("encoding", encoding.label().into()),
                ("project", project_encoding.label().into()),
            ]);
            self.log_line(&message);
            self.set_status(&message);
        } else {
            self.set_status(&self.locale.with("status-saved", [("name", file_name(path).into())]));
        }
        true
    }

    pub(crate) fn finish_save(&mut self, ctx: &egui::Context) {
        let Some(saving) = &self.files.saving else {
            return;
        };
        let result = match saving.result.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                Err(std::io::Error::other("save worker stopped"))
            }
        };
        let Some(saving) = self.files.saving.take() else {
            return;
        };
        if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == saving.tab) {
            tab.saving = false;
        }
        match result {
            Ok(result) => {
                if self.commit_saved_tab(saving.tab, &saving.path, result) {
                    self.finish_saved_close(saving.tab, ctx);
                }
                self.continue_save_all(ctx);
            }
            Err(error) => {
                self.report_file_error(&self.locale.with("status-save-error", [("error", error.to_string().into())]));
                self.files.save_queue.clear();
            }
        }
    }

    pub fn cancel_file_prompt(&mut self, ctx: &egui::Context) {
        self.prompt = Prompt::None;
        self.prompt_text.clear();
        self.focus_editor(ctx);
    }

    fn report_file_error(&mut self, text: &str) -> bool {
        crate::diagnostics::record(crate::diagnostics::Event::FileOperationError);
        self.log_line(text);
        self.set_status(text);
        false
    }

    pub fn request_reload(&mut self, encoding: Option<Encoding>, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get(self.cur) else { return };
        if tab.saving {
            self.set_message("status-wait-save");
        } else if tab.buf.path.is_none() {
            self.set_message("status-save-before-reload");
        } else if tab.buf.dirty {
            self.files.reload_request = Some((tab.document_version(), encoding));
        } else {
            self.reload_tab(tab.document_version(), encoding, ctx);
        }
    }

    pub fn finish_reload(&mut self, confirmed: bool, ctx: &egui::Context) {
        if let Some((version, encoding)) = self.files.reload_request.take() {
            if confirmed {
                self.reload_tab(version, encoding, ctx);
            }
        }
    }

    fn reload_tab(
        &mut self,
        version: DocumentVersion,
        encoding: Option<Encoding>,
        ctx: &egui::Context,
    ) {
        let Some(tab) = self
            .tabs
            .iter_mut()
            .find(|t| t.document_version() == version && !t.saving)
        else {
            self.set_message("status-reload-skipped");
            return;
        };
        let Some(path) = tab.buf.path.clone() else {
            return;
        };
        let encoding = encoding.or_else(|| {
            if let Some(view) = &tab.pending_view {
                view.encoding
            } else if let Some(page) = tab.page {
                page.encoding
            } else {
                Some(tab.buf.format.encoding)
            }
        });
        if tab.pending_view.is_some() || tab.page.is_some() || should_load_in_background(&path) {
            let offset = tab.pending_view.as_ref().and_then(|view| view.page_offset)
                .or_else(|| tab.page.map(|_| 0));
            self.start_load(path, encoding, offset, Some(version), None, ctx);
            return;
        }
        match Buffer::open(&path, &self.settings, encoding) {
            Ok(mut buffer) => {
                buffer.set_single_caret(tab.buf.head());
                tab.replace_buffer(buffer, None);
                self.cancel_tab_loads(version.tab);
                self.set_status(&self.locale.with("status-reloaded", [("name", file_name(&path).into())]));
                self.after_edit(ctx);
            }
            Err(error) => {
                self.files.queue_open_error(path, error, Some(version));
                ctx.request_repaint();
            }
        }
    }

    pub(super) fn poll_disk_changes(&mut self, ctx: &egui::Context) {
        if self.time - self.files.last_disk_check >= 1.0 {
            self.files.last_disk_check = self.time;
            self.check_current_file(ctx);
        }
    }

    pub(super) fn check_current_file(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get_mut(self.cur) else { return };
        if tab.pending_view.is_some() {
            return;
        }
        let Some(path) = tab.buf.path.as_deref() else {
            return;
        };
        let Ok(observed) = FileStamp::at(path) else {
            return;
        };
        if let Ok(metadata) = std::fs::metadata(path) {
            tab.buf.read_only = tab.page.is_some() || metadata.permissions().readonly();
        }
        let changed = observed != tab.buf.disk_stamp;
        if changed && !tab.external_change {
            tab.external_change = true;
            self.set_message("status-file-conflict");
            ctx.request_repaint();
        } else if !changed {
            tab.external_change = false;
        }
    }

    pub fn file_modal_visible(&self) -> bool {
        self.files.save_dialog.is_some() || self.file_dialog().is_some() || self.file_actions.pending.is_some()
            || self.source_control.confirm_init || self.about.is_some()
    }

    pub fn file_dialog(&self) -> Option<FileDialog<'_>> {
        if let Some(conflict) = &self.files.save_conflict {
            Some(FileDialog::Conflict {
                path: &conflict.path,
                same_file: conflict.same_file,
                exists: conflict.observed.is_some(),
            })
        } else if self.files.reload_request.is_some() {
            Some(FileDialog::Reload)
        } else if self.files.format_dialog {
            Some(FileDialog::Format)
        } else if self.files.save_dialog.is_some() {
            None
        } else {
            self.files
                .close_request
                .as_ref()
                .and_then(|request| request.tabs.first())
                .and_then(|id| self.tabs.iter().find(|tab| tab.id == *id))
                .map(FileDialog::Close)
                .or_else(|| {
                    self.files
                        .open_errors
                        .front()
                        .map(|failure| FileDialog::OpenError {
                            path: &failure.path,
                            error: &failure.error,
                        })
                })
        }
    }

    pub(crate) fn finish_open_error(&mut self, encoding: Option<Encoding>, ctx: &egui::Context) {
        let Some(failure) = self.files.open_errors.pop_front() else {
            return;
        };
        ctx.request_repaint();
        let Some(encoding) = encoding else {
            return;
        };
        if let Some(version) = failure.document {
            let Some(index) = self.tabs.iter().position(|tab| {
                tab.document_version() == version
                    && tab.buf.path.as_deref() == Some(failure.path.as_path())
            }) else {
                self.set_message("status-reload-skipped");
                return;
            };
            self.cur = index;
            self.sync_split();
            self.request_reload(Some(encoding), ctx);
        } else {
            self.open_path_encoded(&failure.path, Some(encoding), false, ctx);
        }
    }

    pub fn set_file_format_open(&mut self, open: bool) {
        self.files.format_dialog = open;
    }

    pub fn convert_encoding(&mut self, encoding: Encoding) {
        let tab = &mut self.tabs[self.cur];
        if !tab.is_read_only() {
            tab.buf.set_encoding(encoding, self.time * 1000.0);
        }
    }

    pub fn convert_line_ending(&mut self, ending: LineEnding) {
        let tab = &mut self.tabs[self.cur];
        if !tab.is_read_only() {
            tab.buf.set_line_ending(ending, self.time * 1000.0);
        }
    }

    pub fn submit_file_path(&mut self, path: PathBuf, ctx: &egui::Context) {
        let prompt = std::mem::replace(&mut self.prompt, Prompt::None);
        self.prompt_text.clear();
        if let Prompt::OpenEncoded(encoding) = prompt {
            self.open_path_encoded(&path, Some(encoding), false, ctx);
        }
        self.focus_editor(ctx);
    }

    fn request_save_dialog(&mut self, source: DocumentVersion, ctx: &egui::Context) {
        self.files.save_dialog = Some(SaveDialog { source, picker: None });
        ctx.request_repaint();
    }

    pub(super) fn poll_native_save_dialog(&mut self, ctx: &egui::Context) {
        let Some(save) = &mut self.files.save_dialog else { return };
        if save.picker.is_none() {
            let source = save.source;
            let Some(tab) = self.tabs.iter().find(|tab| tab.document_version() == source) else {
                self.files.save_dialog = None;
                self.check_save_source(source);
                ctx.request_repaint();
                return;
            };
            let mut dialog = rfd::AsyncFileDialog::new()
                .set_title(self.locale.text("cmd-save-as"))
                .set_file_name(tab.display_name(self.locale));
            if let Some(directory) = tab.buf.path.as_deref()
                .and_then(Path::parent)
                .or_else(|| self.folders.last().map(PathBuf::as_path))
            {
                dialog = dialog.set_directory(directory);
            }
            #[cfg(target_os = "macos")]
            let picker = super::macos_window::open_save_sheet(dialog);
            #[cfg(not(target_os = "macos"))]
            let picker = dialog.save_file();
            save.picker = Some(Box::pin(picker));
        }
        let waker = Waker::from(Arc::new(SaveDialogWake(ctx.clone(), ctx.viewport_id())));
        let picker = save.picker.as_mut().expect("native save dialog started");
        if let Poll::Ready(path) = picker.as_mut().poll(&mut std::task::Context::from_waker(&waker)) {
            self.finish_save_dialog(path.map(|file| file.path().to_path_buf()), ctx);
        }
    }

    pub(super) fn finish_save_dialog(&mut self, path: Option<PathBuf>, ctx: &egui::Context) {
        let Some(SaveDialog { source, .. }) = self.files.save_dialog.take() else { return };
        ctx.request_repaint();
        let Some(path) = path else {
            self.files.save_queue.clear();
            if self.files.close_request.as_ref().is_some_and(|request| request.kind == CloseKind::AllTabs) {
                self.cancel_close();
            }
            return;
        };
        if !self.check_save_source(source) {
            return;
        }
        if self.request_write(source.tab, path, ctx) {
            self.finish_saved_close(source.tab, ctx);
            self.continue_save_all(ctx);
        } else if self.files.saving.is_none() && self.files.save_conflict.is_none() {
            self.files.save_queue.clear();
        }
    }

    fn check_save_source(&mut self, source: DocumentVersion) -> bool {
        if self.tabs.iter().any(|tab| tab.document_version() == source) {
            return true;
        }
        self.files.save_queue.clear();
        self.set_message("status-save-skipped");
        false
    }
}

pub(crate) fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cmd::Cmd;
    use egui::Context;

    #[test]
    fn background_open_uses_preferences_changed_during_load() {
        let ctx = Context::default();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("source.rs");
        std::fs::write(&path, "fn example() {}\n").unwrap();
        let mut app = App::new(Settings::default(), &[], None, None);

        app.start_load(path, None, None, None, None, &ctx);
        app.settings.tab_size = 7;
        app.settings.detect_indentation = false;
        app.settings.auto_close_brackets = false;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while app.is_loading() {
            assert!(std::time::Instant::now() < deadline);
            app.finish_loads(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }

        let buffer = &mut app.tabs[app.cur].buf;
        assert_eq!(buffer.tab_size, 7);
        buffer.type_text("(", 0.0);
        assert_eq!(buffer.line_text(0), "(fn example() {}");
    }

    #[test]
    fn save_as_outlives_background_reload() {
        let ctx = Context::default();
        let settings = Settings::default();
        let root = tempfile::tempdir().unwrap();
        let original = root.path().join("original.txt");
        let destination = root.path().join("copy.txt");
        std::fs::write(&original, "small source\n").unwrap();
        let mut app = App::new(settings, std::slice::from_ref(&original), None, None);

        let line = "external update\n";
        let external_text = line.repeat((BACKGROUND_OPEN_BYTES as usize).div_ceil(line.len()));
        std::fs::write(&original, external_text).unwrap();
        app.run(Cmd::Reload, &ctx);
        assert!(app.is_loading());

        app.run(Cmd::SaveAs, &ctx);
        app.finish_save_dialog(Some(destination.clone()), &ctx);
        assert_eq!(
            app.buf().unwrap().path.as_deref(),
            Some(destination.as_path())
        );
        assert_eq!(
            std::fs::read_to_string(&destination).unwrap(),
            "small source\n"
        );

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while app.is_loading() && std::time::Instant::now() < deadline {
            app.finish_loads(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(!app.is_loading(), "reload is still pending");
        assert_eq!(
            app.buf().unwrap().path.as_deref(),
            Some(destination.as_path())
        );
        assert_eq!(app.buf().unwrap().line_text(0), "small source");
    }

    #[test]
    fn save_dialog_ignores_a_path_for_a_replaced_document() {
        let ctx = Context::default();
        let root = tempfile::tempdir().unwrap();
        let original = root.path().join("original.txt");
        let destination = root.path().join("copy.txt");
        std::fs::write(&original, "old text").unwrap();
        let mut app = App::new(
            Settings::default(),
            std::slice::from_ref(&original),
            None,
            None,
        );

        app.run(Cmd::SaveAs, &ctx);
        assert!(app.files.save_dialog.is_some());
        assert!(app.prompt == Prompt::None);
        std::fs::write(&original, "new text").unwrap();
        app.run(Cmd::Reload, &ctx);
        assert_eq!(app.buf().unwrap().line_text(0), "new text");

        app.finish_save_dialog(Some(destination.clone()), &ctx);
        assert!(!destination.exists());
        assert_eq!(app.buf().unwrap().path.as_deref(), Some(original.as_path()));
    }

    #[test]
    fn save_all_uses_one_native_destination_at_a_time_and_stops_on_cancel() {
        let ctx = Context::default();
        let root = tempfile::tempdir().unwrap();
        let first_path = root.path().join("first.txt");
        let mut app = App::new(Settings::default(), &[], None, None);
        app.run(Cmd::New, &ctx);
        let first = app.tabs[app.cur].id;
        app.tabs[app.cur].buf.insert("first draft", 0.0);
        app.run(Cmd::New, &ctx);
        let second = app.tabs[app.cur].id;
        app.tabs[app.cur].buf.insert("second draft", 1.0);

        app.run(Cmd::SaveAll, &ctx);
        assert_eq!(app.files.save_dialog.as_ref().map(|dialog| dialog.source.tab), Some(first));
        assert!(app.prompt == Prompt::None && !app.panel_open);
        app.finish_save_dialog(Some(first_path.clone()), &ctx);
        assert_eq!(app.files.save_dialog.as_ref().map(|dialog| dialog.source.tab), Some(second));
        app.finish_save_dialog(None, &ctx);
        assert!(!app.file_modal_visible());
        assert!(app.files.save_queue.is_empty());
        assert_eq!(std::fs::read_to_string(first_path).unwrap(), "first draft");
        assert!(app.tabs[app.cur].buf.path.is_none() && app.tabs[app.cur].buf.dirty);
    }
}
