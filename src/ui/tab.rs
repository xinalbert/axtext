//! Tab identity, document caches, recovery, and tab order.

use super::App;
use super::console::DiagnosticMark;
use crate::buffer::{Buffer, DocumentVersion, Pt, Region};
use crate::prefs::Settings;
use crate::session::{self, Draft, Recovery, SavedTab};
use crate::paint;
use std::ops::Range;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

type WriteJob = Box<dyn FnOnce() + Send>;

#[derive(Default)]
pub(super) struct DraftWriter(Option<std::sync::mpsc::Sender<WriteJob>>);

impl DraftWriter {
    fn submit(&mut self, job: WriteJob) -> std::io::Result<()> {
        if self.0.is_none() {
            let (send, receive) = std::sync::mpsc::channel::<WriteJob>();
            std::thread::Builder::new().name("draft-writer".into()).spawn(move || {
                for job in receive {
                    job();
                }
            })?;
            self.0 = Some(send);
        }
        self.0.as_ref().unwrap().send(job).map_err(|_| {
            self.0 = None;
            std::io::Error::other("draft worker stopped")
        })
    }
}

/// One tab: a text buffer plus the wrap/layout cache that belongs to it.
pub struct Tab {
    pub id: u64,
    pub buf: Buffer,
    pub doc: paint::Doc,
    pub syntax: crate::grammars::Selection,
    pub locked: bool,
    pub(super) saving: bool,
    pub external_change: bool,
    pub page: Option<crate::loading::Page>,
    pub folds: Vec<std::ops::Range<usize>>,
    pub(crate) fold_ranges: crate::code::folds::Cache,
    pub outline: crate::code::blocks::Cache,
    pub outline_query: String,
    pub(crate) table_preview: Option<super::table_preview::Preview>,
    document_generation: u64,
    plugin_highlights: Option<(DocumentVersion, Vec<Range<Pt>>)>,
    diagnostic_marks: Option<(DocumentVersion, Vec<DiagnosticMark>)>,
    fold_version: Option<(u64, crate::syntax::Lang, usize)>,
    bracket_cache: Option<(u64, crate::syntax::Lang, Pt, Option<[Pt; 2]>)>,
    selection_count: Option<(u64, Vec<Region>, usize)>,
    recovery: Option<Arc<Mutex<Option<session::Recovery>>>>,
    draft_id: Option<String>,
    recovered_revision: Option<u64>,
    recovery_job: Option<std::sync::mpsc::Receiver<(u64, std::io::Result<()>)>>,
    pub(super) pending_view: Option<session::SavedTab>,
}

static NEXT_TAB_ID: AtomicU64 = AtomicU64::new(0);

impl Tab {
    pub fn new(buf: Buffer) -> Self {
        Self {
            id: Self::allocate_id(),
            buf,
            doc: paint::new_doc(),
            syntax: crate::grammars::Selection::Auto,
            locked: false,
            saving: false,
            external_change: false,
            page: None,
            folds: Vec::new(),
            fold_ranges: Default::default(),
            outline: Default::default(),
            outline_query: String::new(),
            table_preview: None,
            document_generation: 0,
            plugin_highlights: None,
            diagnostic_marks: None,
            fold_version: None,
            bracket_cache: None,
            selection_count: None,
            recovery: None,
            draft_id: None,
            recovered_revision: None,
            recovery_job: None,
            pending_view: None,
        }
    }

    pub fn is_read_only(&self) -> bool {
        self.locked || self.buf.read_only || self.saving || self.pending_view.is_some()
    }

    pub fn display_name(&self, locale: crate::i18n::Locale) -> String {
        if self.buf.path.is_none() {
            locale.text("untitled").into_owned()
        } else {
            self.buf.name()
        }
    }

    pub fn grammar_scope<'a>(&'a self, catalog: &'a crate::grammars::Catalog) -> Option<&'a str> {
        catalog.scope(&self.syntax, self.buf.path.as_deref(), &self.buf.first_line_probe())
    }

    pub(crate) fn sync_editing_language(&mut self, catalog: &crate::grammars::Catalog) {
        use crate::{grammars::Selection, syntax::Lang};
        self.buf.lang = match &self.syntax {
            Selection::Plain => Lang::Plain,
            Selection::Grammar(scope) => Lang::from_scope(scope),
            Selection::Auto => self
                .buf
                .path
                .as_deref()
                .map(|path| Lang::from_path(&path.to_string_lossy()))
                .filter(|lang| *lang != Lang::Plain)
                .or_else(|| self.grammar_scope(catalog).map(Lang::from_scope))
                .unwrap_or(self.buf.lang),
        };
    }

    pub fn is_saving(&self) -> bool {
        self.saving
    }

    pub fn document_version(&self) -> DocumentVersion {
        DocumentVersion {
            tab: self.id,
            generation: self.document_generation,
            revision: self.buf.revision(),
        }
    }

    pub(crate) fn set_plugin_highlights(&mut self, mut ranges: Vec<Range<Pt>>) {
        ranges.sort_unstable_by_key(|range| range.start);
        // Keep the ranges disjoint so the renderer can look up both ends by line.
        ranges.dedup_by(|current, previous| {
            if current.start <= previous.end {
                previous.end = previous.end.max(current.end);
                true
            } else {
                false
            }
        });
        self.plugin_highlights = (!ranges.is_empty()).then(|| (self.document_version(), ranges));
    }

    pub(crate) fn plugin_highlights(&self) -> &[Range<Pt>] {
        self.plugin_highlights
            .as_ref()
            .filter(|(version, _)| *version == self.document_version())
            .map_or(&[], |(_, ranges)| ranges.as_slice())
    }

    pub(crate) fn set_diagnostic_marks(&mut self, mut marks: Vec<DiagnosticMark>) {
        marks
            .sort_unstable_by_key(|mark| (mark.range.start.line, mark.level, mark.range.start.col));
        self.diagnostic_marks = (!marks.is_empty()).then(|| (self.document_version(), marks));
    }

    pub(crate) fn diagnostic_marks(&self) -> &[DiagnosticMark] {
        self.diagnostic_marks
            .as_ref()
            .filter(|(version, _)| *version == self.document_version())
            .map_or(&[], |(_, marks)| marks.as_slice())
    }

    pub(super) fn clear_plugin_marks(&mut self) {
        self.plugin_highlights = None;
        self.diagnostic_marks = None;
    }

    pub(super) fn replace_buffer(&mut self, buffer: Buffer, page: Option<crate::loading::Page>) {
        self.clear_recovery();
        self.document_generation = self.document_generation.wrapping_add(1);
        self.clear_plugin_marks();
        self.buf = buffer;
        self.page = page;
        self.doc = paint::new_doc();
        self.folds.clear();
        self.fold_version = None;
        self.bracket_cache = None;
        self.selection_count = None;
        self.outline = Default::default();
        self.external_change = false;
    }

    pub fn update_folds(&mut self) {
        let version = (self.buf.revision(), self.buf.lang, self.buf.tab_size);
        if self.fold_version != Some(version) {
            self.folds = self
                .buf
                .line_anchors
                .lines()
                .filter_map(|line| crate::code::fold_range(&self.buf, line))
                .collect();
            self.folds.sort_unstable_by_key(|range| range.start);
            self.folds.dedup();
            self.retain_fold_headers();
            self.fold_version = Some(version);
        }
        self.doc.set_folds(&self.folds);
    }

    pub fn toggle_fold(&mut self, line: usize) {
        self.update_folds();
        if let Some(index) = self.folds.iter().position(|range| range.start == line + 1) {
            self.folds.remove(index);
            self.buf.line_anchors.retain(|header| header != line);
        } else if let Some(range) = self.fold_ranges.range(&self.buf, self.document_version(), line) {
            if range.contains(&self.buf.head().line) {
                self.buf
                    .set_single_caret(Pt::new(line, self.buf.line_len(line)));
            }
            self.buf.line_anchors.track(line);
            self.folds.push(range);
            self.folds.sort_unstable_by_key(|range| range.start);
        }
        self.doc.set_folds(&self.folds);
    }

    pub fn show_line(&mut self, line: usize) {
        self.update_folds();
        self.folds.retain(|range| !range.contains(&line));
        self.retain_fold_headers();
        self.doc.set_folds(&self.folds);
    }

    fn retain_fold_headers(&mut self) {
        self.buf.line_anchors.retain(|header| {
            self.folds
                .binary_search_by_key(&(header + 1), |range| range.start)
                .is_ok()
        });
    }

    pub fn brackets(&mut self) -> Option<[Pt; 2]> {
        let key = (self.buf.revision(), self.buf.lang, self.buf.head());
        if let Some((revision, lang, caret, pair)) = self.bracket_cache {
            if key == (revision, lang, caret) {
                return pair;
            }
        }
        let pair = crate::code::bracket_pair(&self.buf, key.2);
        self.bracket_cache = Some((key.0, key.1, key.2, pair));
        pair
    }

    pub(crate) fn selected_char_count(&mut self) -> usize {
        let revision = self.buf.revision();
        let regions = self.buf.regions();
        if let Some((cached_revision, cached_regions, count)) = &self.selection_count {
            if *cached_revision == revision && cached_regions == regions {
                return *count;
            }
        }
        let count = self.buf.selected_char_count();
        self.selection_count = (count > 0).then(|| (revision, regions.to_vec(), count));
        count
    }

    pub(super) fn clear_recovery(&mut self) {
        if let Some(recovery) = self.recovery.take() {
            if let Ok(mut slot) = recovery.lock() {
                if let Some(recovery) = slot.take() {
                    recovery.discard();
                }
            }
        }
        self.recovered_revision = None;
        self.recovery_job = None;
        self.draft_id = None;
    }

    pub(super) fn poll_checkpoint(&mut self) -> std::io::Result<bool> {
        if let Some(job) = &self.recovery_job {
            match job.try_recv() {
                Ok((revision, result)) => {
                    self.recovery_job = None;
                    result?;
                    self.recovered_revision = Some(revision);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return Ok(false),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.recovery_job = None;
                    return Err(std::io::Error::other("draft worker stopped"));
                }
            }
        }
        Ok(true)
    }

    pub(super) fn checkpoint(&mut self, directory: &Path, writer: &mut DraftWriter) -> std::io::Result<bool> {
        if !self.buf.dirty {
            self.clear_recovery();
            return Ok(true);
        }
        if !self.poll_checkpoint()? {
            return Ok(false);
        }
        if self.recovered_revision != Some(self.buf.revision()) {
            let slot = match &self.recovery {
                Some(slot) => Arc::clone(slot),
                None => {
                    let recovery = session::Recovery::new(directory)?;
                    self.draft_id = Some(recovery.id());
                    let cell = Arc::new(Mutex::new(Some(recovery)));
                    self.recovery = Some(Arc::clone(&cell));
                    cell
                }
            };
            let snapshot = self.buf.draft_snapshot();
            let revision = self.buf.revision();
            let tab_id = self.id;
            let (send, receive) = std::sync::mpsc::sync_channel(1);
            writer.submit(Box::new(move || {
                let result = slot.lock()
                    .map_err(|_| std::io::Error::other("recovery lock poisoned"))
                    .and_then(|slot| match &*slot {
                        Some(recovery) => recovery.write(Some(tab_id), &snapshot),
                        None => Ok(()),
                    });
                let _ = send.send((revision, result));
            }))?;
            self.recovery_job = Some(receive);
        }
        Ok(self.recovered_revision == Some(self.buf.revision()))
    }

    pub(super) fn allocate_id() -> u64 {
        NEXT_TAB_ID.fetch_add(1, Ordering::Relaxed)
    }

    pub(super) fn reserve_ids_through(id: u64) {
        NEXT_TAB_ID.fetch_max(id.saturating_add(1), Ordering::Relaxed);
    }

    pub(super) fn draft_id(&self) -> Option<&str> {
        self.draft_id.as_deref()
    }

    pub(super) fn is_checkpointing(&self) -> bool {
        self.recovery_job.is_some()
    }

    pub(super) fn retarget(&mut self, path: &Path) -> std::io::Result<()> {
        self.buf.retarget(path);
        self.document_generation = self.document_generation.wrapping_add(1);
        self.recovered_revision = None;
        self.doc = paint::new_doc();

        // Update the draft's path even when the text revision is unchanged.
        if let Some(slot) = &self.recovery {
            if let Ok(slot) = slot.lock() {
                if let Some(recovery) = &*slot {
                    recovery.write(Some(self.id), &self.buf)?;
                    self.recovered_revision = Some(self.buf.revision());
                }
            }
        }
        Ok(())
    }

    pub(super) fn from_recovery(recovery: Recovery, draft: Draft, settings: &Settings) -> Self {
        let id = draft.tab;
        let mut tab = Self::new(Buffer::from_draft(draft, settings));
        if let Some(id) = id {
            tab.id = id;
        }
        tab.draft_id = Some(recovery.id());
        tab.recovered_revision = Some(tab.buf.revision());
        tab.recovery = Some(Arc::new(Mutex::new(Some(recovery))));
        tab
    }

    pub(super) fn snapshot(&self, discarded: bool) -> SavedTab {
        if let Some(saved) = &self.pending_view {
            let mut saved = saved.clone();
            saved.draft = None;
            return saved;
        }
        let (draft, selections, scroll) = if discarded {
            (None, Vec::new(), [0.0; 2])
        } else {
            (
                self.recovered_revision.and(self.draft_id.clone()),
                self.buf.regions().to_vec(),
                [self.buf.scroll_x, self.buf.scroll_y],
            )
        };
        SavedTab {
            id: self.id,
            path: self.buf.path.clone(),
            draft,
            selections,
            scroll,
            page_offset: self.page.map(|page| page.offset),
            encoding: self.page.map_or(Some(self.buf.format.encoding), |page| page.encoding),
        }
    }
}

impl App {
    pub(crate) fn visible_tabs(&self) -> impl DoubleEndedIterator<Item = (usize, &Tab)> {
        let defaults = self.settings_tab_ids().map(|ids| ids[0]);
        self.tabs.iter().enumerate().filter(move |(_, tab)| Some(tab.id) != defaults)
    }

    pub(crate) fn active_tab_id(&self) -> Option<u64> {
        let id = self.tabs.get(self.cur)?.id;
        Some(self.settings_tab_ids().filter(|ids| ids.contains(&id)).map_or(id, |ids| ids[1]))
    }

    pub(crate) fn select_tab(&mut self, id: u64, ctx: &egui::Context) {
        let id = self.settings_tab_ids().filter(|ids| ids[1] == id)
            .and_then(|ids| self.settings_pane_tab().map(|pane| ids[pane]))
            .unwrap_or(id);
        let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else { return };
        self.cur = index;
        self.focus_editor(ctx);
        self.sync_split();
        self.layout_dirty = true;
    }

    pub(crate) fn move_tab(&mut self, dir: i32) {
        let Some(id) = self.active_tab_id() else { return };
        let indices: Vec<_> = self.visible_tabs().collect();
        let Some(from) = indices.iter().position(|(_, tab)| tab.id == id) else { return };
        let to = if dir < 0 {
            from.saturating_sub(1)
        } else {
            (from + 1).min(indices.len() - 1)
        };
        if to != from {
            self.reorder_tab(id, indices[to].0);
        }
    }

    pub(crate) fn reorder_tab(&mut self, id: u64, target: usize) {
        let Some(from) = self.tabs.iter().position(|tab| tab.id == id) else {
            return;
        };
        let current = self.tabs[self.cur].id;
        let target = target.min(self.tabs.len() - 1);
        if from != target {
            let tab = self.tabs.remove(from);
            self.tabs.insert(target, tab);
        }
        self.cur = self.tabs.iter().position(|tab| tab.id == current).unwrap();
        self.sync_split();
        self.layout_dirty = true;
    }
}
