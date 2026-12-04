//! Transfers editor state to and from the on-disk Workspace format.

use super::{viewport, App, Child, Geometry, Tab, Workspace};
use crate::buffer::Buffer;
use crate::prefs::Settings;
use crate::session::{
    self, Draft, Recovery, SavedTab, SavedWindow, SavedWorkspace, WorkspaceStore,
};
use crate::ui::{files, NEXT_TAB_ID};
use std::collections::BTreeSet;
use std::io;
use std::sync::{atomic::Ordering, Arc, Mutex};

impl Workspace {
    pub fn new(
        mut root: App,
        store: Option<WorkspaceStore>,
        saved: Option<SavedWorkspace>,
        restore: bool,
    ) -> Self {
        root.workspace_managed = store.is_some();
        let drafts = store
            .as_ref()
            .filter(|_| restore && root.settings.hot_exit)
            .map_or_else(Vec::new, |store| session::recover(&store.recovery));
        let ignored_drafts: BTreeSet<_> = saved
            .iter()
            .flat_map(|snapshot| snapshot.ignored_drafts.iter().cloned())
            .collect();
        let mut drafts: Vec<_> = drafts
            .into_iter()
            .filter_map(|(recovery, draft)| {
                if ignored_drafts.contains(&recovery.id()) {
                    recovery.discard();
                    None
                } else {
                    Some((recovery, draft))
                }
            })
            .collect();
        let windows = if restore {
            saved.as_ref().map_or(&[][..], |state| &state.windows)
        } else {
            &[]
        };
        if let Some(max_id) = windows
            .iter()
            .flat_map(|window| window.tabs.iter().map(|tab| tab.id))
            .chain(drafts.iter().filter_map(|(_, draft)| draft.tab))
            .max()
        {
            NEXT_TAB_ID.fetch_max(max_id.saturating_add(1), Ordering::Relaxed);
        }
        let root_id = windows.first().map_or(0, |window| window.id);
        let focused = saved
            .as_ref()
            .and_then(|state| state.active_window)
            .filter(|id| windows.iter().any(|window| window.id == *id))
            .unwrap_or(root_id);
        let next_window = windows.iter().map(|window| window.id).max().unwrap_or(0) + 1;
        let mut children = Vec::new();
        if let Some(first) = windows.first() {
            root.restore_window(first, &mut drafts);
            for window in &windows[1..] {
                let mut app = root.fork();
                app.restore_window(window, &mut drafts);
                children.push(Child {
                    id: window.id,
                    builder: viewport(&app, false).with_active(window.id == focused),
                    editor: Arc::new(Mutex::new(app)),
                });
            }
        }
        if !drafts.is_empty() {
            if root.tabs.len() == 1 && windows.first().is_none_or(|window| window.tabs.is_empty()) {
                root.tabs.clear();
            }
            let mut used: BTreeSet<_> = windows
                .iter()
                .flat_map(|window| window.tabs.iter().map(|tab| tab.id))
                .collect();
            for (recovery, draft) in drafts {
                // A recovery ID can outlive its workspace entry after a crash.
                // Give orphaned drafts their own tabs even when paths coincide.
                let mut tab = Tab::from_recovery(recovery, draft, &root.settings);
                if !used.insert(tab.id) {
                    tab.id = NEXT_TAB_ID.fetch_add(1, Ordering::Relaxed);
                }
                root.tabs.push(tab);
            }
            root.cur = root.cur.min(root.tabs.len() - 1);
            root.set_message("status-recovered");
            root.refresh_side();
        }
        #[cfg(target_os = "macos")]
        let menu_locale = root.locale;
        let interface_language = root.settings.interface_language;
        Self {
            root,
            root_id,
            root_open: true,
            children,
            next_window,
            focused,
            interface_language,
            can_hide_root: true,
            store,
            committed: saved,
            ignored_drafts,
            quit: None,
            last_checkpoint: 0.0,
            last_snapshot: 0.0,
            #[cfg(target_os = "macos")]
            menu: None,
            #[cfg(target_os = "macos")]
            menu_locale,
            #[cfg(target_os = "macos")]
            traffic_lights_width: 0.0,
        }
    }

    pub(super) fn checkpoint(&mut self) -> io::Result<bool> {
        let Some(directory) = self
            .store
            .as_ref()
            .map(|store| store.recovery.clone())
            .or_else(session::recovery_dir)
        else {
            return Err(io::Error::other("no recovery directory"));
        };
        let mut ready = Ok(true);
        self.for_editors(|_, editor| {
            let settings_tabs = editor.settings_page.as_ref().map(|page| page.tabs);
            for tab in &mut editor.tabs {
                if settings_tabs.is_some_and(|ids| ids.contains(&tab.id)) {
                    continue;
                }
                match tab.checkpoint(&directory) {
                    Err(error) if ready.is_ok() => ready = Err(error),
                    Ok(false) if ready.is_ok() => ready = Ok(false),
                    _ => {}
                }
            }
        });
        ready
    }

    pub(super) fn commit(
        &mut self,
        closing: Option<u64>,
        discarded: &BTreeSet<u64>,
    ) -> io::Result<()> {
        let mut windows = Vec::new();
        let mut ignored = self.ignored_drafts.clone();
        self.for_editors(|id, editor| {
            let exclude = editor
                .tabs
                .iter()
                .filter(|tab| Some(id) == closing || discarded.contains(&tab.id));
            ignored.extend(
                editor
                    .closed_tabs
                    .iter()
                    .chain(exclude)
                    .filter_map(|tab| tab.draft_id.clone()),
            );
            if Some(id) != closing {
                windows.push(editor.snapshot(id, discarded));
            }
        });
        if let Some(store) = &self.store {
            let focused = windows
                .iter()
                .find(|window| window.id == self.focused)
                .or_else(|| windows.first())
                .map(|window| window.id);
            let snapshot = SavedWorkspace::new(windows, focused, ignored.into_iter().collect());
            if self.committed.as_ref() != Some(&snapshot) {
                store.save(&snapshot)?;
                self.ignored_drafts = snapshot.ignored_drafts.iter().cloned().collect();
                self.committed = Some(snapshot);
            }
        }
        self.for_editors(|_, editor| {
            for mut tab in editor.closed_tabs.drain(..) {
                tab.clear_recovery();
            }
        });
        if let Some(store) = &self.store {
            self.ignored_drafts.retain(|id| {
                match std::fs::symlink_metadata(store.recovery.join(format!("{id}.json"))) {
                    Ok(_) => true,
                    Err(error) => error.kind() != io::ErrorKind::NotFound,
                }
            });
        }
        Ok(())
    }
}

impl App {
    pub(super) fn restore_window(
        &mut self,
        window: &SavedWindow,
        drafts: &mut Vec<(Recovery, Draft)>,
    ) {
        self.geometry = Geometry {
            position: window.position,
            size: window.size,
            maximized: window.maximized,
        };
        self.folders = window.folders.clone();
        if self.folders.is_empty() {
            self.folders.extend(window.folder.iter().cloned());
        }
        let mut seen = BTreeSet::new();
        self.folders.retain(|folder| seen.insert(folder.clone()));
        self.side_open = window
            .sidebar
            .unwrap_or(!self.folders.is_empty() || self.settings.side_bar_visible);
        if let Some(width) = window.sidebar_width {
            self.side_width = width;
        }
        self.side_open_dirs = self
            .folders
            .iter()
            .map(|folder| (folder.clone(), [folder.clone()].into()))
            .collect();
        self.tabs.clear();
        for saved in &window.tabs {
            let recovery = saved
                .draft
                .as_ref()
                .and_then(|id| drafts.iter().position(|(recovery, _)| *id == recovery.id()))
                .or_else(|| {
                    drafts.iter().position(|(_, draft)| {
                        draft.tab == Some(saved.id) && draft.path == saved.path
                    })
                })
                .or_else(|| {
                    drafts.iter().position(|(_, draft)| {
                        draft.tab.is_none() && saved.path.is_some() && draft.path == saved.path
                    })
                });
            let mut tab = if let Some(index) = recovery {
                let (recovery, draft) = drafts.remove(index);
                self.set_message("status-recovered");
                Tab::from_recovery(recovery, draft, &self.settings)
            } else if let Some(path) = &saved.path {
                match (!files::should_load_in_background(path) && saved.page_offset.is_none())
                    .then(|| Buffer::open(path, &self.settings, saved.encoding))
                {
                    Some(Ok(buffer)) => Tab::new(buffer),
                    result => {
                        let mut placeholder = Tab::new(Buffer::untitled(&self.settings));
                        placeholder.buf.path = Some(path.clone());
                        placeholder.pending_view = Some(saved.clone());
                        if let Some(Err(error)) = result {
                            self.set_status(&self.locale.with(
                                "status-open-error",
                                [
                                    ("name", path.display().to_string().into()),
                                    ("error", error.to_string().into()),
                                ],
                            ));
                        } else {
                            self.startup_restore.push_back(saved.id);
                        }
                        placeholder
                    }
                }
            } else {
                Tab::new(Buffer::untitled(&self.settings))
            };
            tab.id = saved.id;
            if tab.pending_view.is_none() {
                saved.restore_view(&mut tab.buf);
            }
            self.tabs.push(tab);
        }
        if self.tabs.is_empty() {
            self.tabs.push(Tab::new(Buffer::untitled(&self.settings)));
        }
        self.cur = self
            .tabs
            .iter()
            .position(|tab| Some(tab.id) == window.active_tab)
            .unwrap_or(0);
        self.split = window.split.and_then(|split| super::super::split::Split::restore(split, &self.tabs, self.cur));
        self.recent = self
            .tabs
            .iter()
            .filter_map(|tab| tab.buf.path.clone())
            .collect();
        self.refresh_side();
        self.layout_dirty = true;
    }

    pub(super) fn snapshot(&self, id: u64, discarded: &BTreeSet<u64>) -> SavedWindow {
        let settings = self.settings_page.as_ref();
        let tabs: Vec<_> = self
            .tabs
            .iter()
            .filter(|tab| settings.is_none_or(|page| !page.tabs.contains(&tab.id)))
            .map(|tab| tab.snapshot(discarded.contains(&tab.id)))
            .collect();
        let active_tab = if let Some(page) = settings {
            Some(page.previous_tab)
        } else {
            self.tabs.get(self.cur).map(|tab| tab.id)
        };
        let split = if let Some(page) = settings {
            page.previous_split.as_ref()
        } else {
            self.split.as_ref()
        };
        SavedWindow {
            id,
            position: self.geometry.position,
            size: self.geometry.size,
            maximized: self.geometry.maximized,
            folder: None,
            folders: self.folders.clone(),
            sidebar: Some(self.side_open),
            sidebar_width: Some(self.side_width),
            active_tab,
            split: split.map(super::super::split::Split::snapshot),
            tabs,
        }
    }
}

impl Tab {
    fn from_recovery(recovery: Recovery, draft: Draft, settings: &Settings) -> Self {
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

    fn snapshot(&self, discarded: bool) -> SavedTab {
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
            encoding: Some(self.buf.format.encoding),
        }
    }
}
