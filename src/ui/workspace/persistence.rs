//! Transfers editor state to and from the on-disk Workspace format.

use super::{viewport, App, Child, Geometry, Tab, Workspace};
use crate::buffer::Buffer;
use crate::session::{self, SavedWindow, SavedWorkspace, WorkspaceStore};
use crate::ui::files;
use std::collections::BTreeSet;
use std::io;
use std::sync::{Arc, Mutex};

impl Workspace {
    pub fn new(
        mut root: App,
        store: Option<WorkspaceStore>,
        saved: Option<SavedWorkspace>,
        restore: bool,
    ) -> Self {
        root.workspace_managed = store.is_some();
        let ignored_drafts: BTreeSet<_> = saved
            .iter()
            .flat_map(|snapshot| snapshot.ignored_drafts.iter().cloned())
            .collect();
        let mut drafts = Vec::new();
        let mut warning = store.as_ref().and_then(|s| s.read_warning.clone());
        if let Some(store) = store.as_ref().filter(|_| root.settings.hot_exit) {
            // Convert each draft immediately so only one decoded text string is retained.
            let result = session::scan_drafts(&store.recovery, |recovery, draft| {
                if ignored_drafts.contains(&recovery.id()) {
                    recovery.discard();
                } else {
                    drafts.push((draft.tab, Tab::from_recovery(recovery, draft, &root.settings)));
                }
            });
            if let Err(error) = result {
                warning = Some(error.to_string());
            }
        }
        let windows = if restore {
            saved.as_ref().map_or(&[][..], |state| &state.windows)
        } else {
            &[]
        };
        if let Some(max_id) = windows
            .iter()
            .flat_map(|window| window.tabs.iter().map(|tab| tab.id))
            .chain(drafts.iter().map(|(_, tab)| tab.id))
            .max()
        {
            Tab::reserve_ids_through(max_id);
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
                    builder: viewport(&app).with_active(window.id == focused),
                    editor: Arc::new(Mutex::new(app)),
                });
            }
        }
        if !drafts.is_empty() {
            if root.tabs.len() == 1 && root.tabs[0].buf.path.is_none()
                && windows.first().is_none_or(|window| window.tabs.is_empty()) {
                root.tabs.clear();
            }
            if !restore {
                for requested in &mut root.tabs {
                    if let Some(index) = drafts.iter().position(|(_, tab)| {
                        tab.buf.path.is_some() && tab.buf.path == requested.buf.path
                    }) {
                        let (_, mut tab) = drafts.remove(index);
                        tab.id = requested.id;
                        root.startup_restore.retain(|id| *id != requested.id);
                        *requested = tab;
                    }
                }
            }
            let mut used: BTreeSet<_> = windows
                .iter()
                .flat_map(|window| window.tabs.iter().map(|tab| tab.id))
                .collect();
            used.extend(root.tabs.iter().map(|tab| tab.id));
            for (_, mut tab) in drafts {
                // A recovery ID can outlive its workspace entry after a crash.
                // Give orphaned drafts their own tabs even when paths coincide.
                if !used.insert(tab.id) {
                    tab.id = Tab::allocate_id();
                }
                root.tabs.push(tab);
            }
            root.cur = root.cur.min(root.tabs.len() - 1);
            root.set_message("status-recovered");
            root.refresh_side();
        }
        if let Some(error) = warning {
            crate::diagnostics::record(crate::diagnostics::Event::RecoveryReadError);
            let message = root.locale.with("status-recovery-read-error", [("error", error.into())]);
            root.set_status(&message);
        }
        #[cfg(target_os = "macos")]
        let menu_locale = root.locale;
        let interface_language = root.settings.interface_language;
        let preferences = super::preferences::Reload::new(&root);
        Self {
            root,
            root_id,
            root_open: true,
            children,
            next_window,
            focused,
            interface_language,
            preferences,
            can_hide_root: true,
            store,
            committed: saved,
            ignored_drafts,
            quit: None,
            last_checkpoint: 0.0,
            writer: Default::default(),
            checkpoint_pending: false,
            last_snapshot: 0.0,
            #[cfg(target_os = "macos")]
            menu: None,
            #[cfg(target_os = "macos")]
            menu_locale,
            #[cfg(target_os = "macos")]
            traffic_lights_width: 0.0,
        }
    }

    pub(super) fn autosave(&mut self, time: f64) {
        let start = self.root.settings.hot_exit && time - self.last_checkpoint >= 2.0;
        if !start && !self.checkpoint_pending {
            return;
        }
        if start {
            self.last_checkpoint = time;
        }
        if let Err(error) = self.process_drafts(start) {
            crate::diagnostics::record(crate::diagnostics::Event::DraftWriteError);
            self.with_editor(self.focused, |editor| {
                let message = editor.locale.with("status-draft-error", [("error", error.to_string().into())]);
                editor.set_status(&message);
            });
        }
    }

    pub(super) fn checkpoint(&mut self) -> io::Result<bool> {
        self.process_drafts(true)
    }

    fn process_drafts(&mut self, start: bool) -> io::Result<bool> {
        let Some(directory) = self
            .store
            .as_ref()
            .map(|store| store.recovery.clone())
            .or_else(session::recovery_dir)
        else {
            return Err(io::Error::other("no recovery directory"));
        };
        let mut writer = std::mem::take(&mut self.writer);
        let mut pending = false;
        let mut failure = None;
        self.for_editors(|_, editor| {
            let settings_tabs = editor.settings_page.as_ref().map(|page| page.tabs);
            for tab in &mut editor.tabs {
                if settings_tabs.is_some_and(|ids| ids.contains(&tab.id)) {
                    continue;
                }
                let result = if start {
                    tab.checkpoint(&directory, &mut writer)
                } else {
                    tab.poll_checkpoint()
                };
                match result {
                    Err(error) => failure = Some(error),
                    Ok(false) => pending = true,
                    _ => {}
                }
            }
        });
        self.writer = writer;
        self.checkpoint_pending = pending;
        failure.map_or(Ok(!pending), Err)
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
                    .filter_map(|tab| tab.draft_id().map(str::to_owned)),
            );
            if Some(id) != closing {
                windows.push(editor.snapshot(id, discarded));
            }
        });
        if let Some(store) = &mut self.store {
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
        drafts: &mut Vec<(Option<u64>, Tab)>,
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
                .and_then(|id| drafts.iter().position(|(_, tab)| tab.draft_id() == Some(id.as_str())))
                .or_else(|| {
                    drafts.iter().position(|(id, tab)| {
                        *id == Some(saved.id) && tab.buf.path == saved.path
                    })
                })
                .or_else(|| {
                    drafts.iter().position(|(id, tab)| {
                        id.is_none() && saved.path.is_some() && tab.buf.path == saved.path
                    })
                });
            let mut tab = if let Some(index) = recovery {
                self.set_message("status-recovered");
                drafts.remove(index).1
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
                            placeholder.id = saved.id;
                            self.files.queue_open_error(
                                path.clone(),
                                error,
                                Some(placeholder.document_version()),
                            );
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
        let active_tab = self.tabs.get(self.cur)
            .filter(|tab| !self.is_settings_tab(tab.id))
            .map(|tab| tab.id)
            .or_else(|| settings.and_then(|page| page.previous_tab))
            .filter(|id| tabs.iter().any(|tab| tab.id == *id))
            .or_else(|| tabs.first().map(|tab| tab.id));
        let split = self.split.as_ref();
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
