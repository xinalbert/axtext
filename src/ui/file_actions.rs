//! File-tree commands shared by sidebar menus and the application menus.

use super::{file_name, App};
use crate::file_io::FileStamp;
use crate::ui::split::{Direction, Split};
use crate::view::dialog;
use egui::{Context, Id, RichText, TextEdit};
use std::io;
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum FileAction {
    Open,
    OpenSide,
    OpenExternal,
    Reveal,
    CopyPath,
    CopyRelativePath,
    Rename,
    Trash,
    RemoveRoot,
}

impl FileAction {
    pub(crate) const ALL: [Self; 9] = [
        Self::Open,
        Self::OpenSide,
        Self::OpenExternal,
        Self::Reveal,
        Self::CopyPath,
        Self::CopyRelativePath,
        Self::Rename,
        Self::Trash,
        Self::RemoveRoot,
    ];

    pub(crate) fn message_id(self) -> &'static str {
        match self {
            Self::Open => "file-action-open",
            Self::OpenSide => "file-action-open-side",
            Self::OpenExternal => "file-action-open-external",
            Self::Reveal if cfg!(target_os = "macos") => "file-action-reveal-finder",
            Self::Reveal => "file-action-reveal",
            Self::CopyPath => "cmd-copy-path",
            Self::CopyRelativePath => "file-action-copy-relative",
            Self::Rename => "file-action-rename",
            Self::Trash => "file-action-trash",
            Self::RemoveRoot => "sidebar-remove-folder",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    pub path: PathBuf,
    pub root: Option<PathBuf>,
}

#[derive(Default)]
pub(crate) struct State {
    pub selected: Option<Target>,
    pub pending: Option<Operation>,
    pub(super) restore_focus: bool,
}

pub(crate) struct Operation {
    mutation: Mutation,
    pub(super) name: String,
    error: Option<String>,
    focus: bool,
}

#[derive(Clone)]
pub(crate) struct Mutation {
    pub target: Target,
    pub destination: Option<PathBuf>,
    pub stamp: FileStamp,
    pub directory: bool,
}

impl Mutation {
    pub(super) fn affects(&self, path: &Path) -> bool {
        path == self.target.path || (self.directory && path.starts_with(&self.target.path))
    }

    fn renamed(&self, path: &Path) -> PathBuf {
        let destination = self.destination.as_ref().expect("rename destination");
        if path == self.target.path {
            destination.clone()
        } else {
            destination.join(path.strip_prefix(&self.target.path).expect("affected path"))
        }
    }

    pub(super) fn execute(&self) -> io::Result<()> {
        if FileStamp::at(&self.target.path)?.as_ref() != Some(&self.stamp) {
            return Err(io::Error::other("file-action-changed"));
        }
        if let Some(destination) = &self.destination {
            rename_without_replacing(&self.target.path, destination)
        } else {
            trash::delete(&self.target.path).map_err(io::Error::other)
        }
    }
}

impl App {
    pub(crate) fn file_action_target(&self) -> Option<Target> {
        self.file_actions.selected.clone().or_else(|| {
            let path = self.buf()?.path.clone()?;
            let root = self
                .folders
                .iter()
                .filter(|root| path.starts_with(root))
                .max_by_key(|root| root.components().count())
                .cloned();
            Some(Target { path, root })
        })
    }

    pub(crate) fn file_action_enabled(&self, action: FileAction) -> bool {
        if self.settings_open() || self.file_modal_visible() || self.suspended || self.exit_approved
        {
            return false;
        }
        let Some(target) = self.file_action_target() else {
            return false;
        };
        let directory = target.path.is_dir();
        match action {
            FileAction::Open => !directory && target.path.is_file(),
            FileAction::OpenSide => {
                !directory
                    && target.path.is_file()
                    && self
                        .buf()
                        .is_some_and(|buffer| buffer.path.as_ref() != Some(&target.path))
            }
            FileAction::CopyPath => true,
            FileAction::CopyRelativePath => target.root.is_some(),
            FileAction::RemoveRoot => self.folders.contains(&target.path),
            _ => target.path.exists(),
        }
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn file_action_mask(&self) -> u16 {
        FileAction::ALL
            .iter()
            .enumerate()
            .fold(0, |mask, (index, action)| {
                mask | (u16::from(self.file_action_enabled(*action)) << index)
            })
    }

    pub(crate) fn run_file_action(&mut self, action: FileAction, ctx: &Context) {
        if !self.file_action_enabled(action) {
            return;
        }
        let target = self
            .file_action_target()
            .expect("enabled file action has a target");
        let result = match action {
            FileAction::Open => {
                self.open_path(&target.path, ctx);
                self.sync_split();
                self.focus_editor(ctx);
                Ok(())
            }
            FileAction::OpenSide => {
                let first = self.tabs.get(self.cur).map(|tab| tab.id);
                self.open_path(&target.path, ctx);
                let second = self.tabs.get(self.cur).map(|tab| tab.id);
                if let Some((first, second)) = first.zip(second).filter(|(first, second)| first != second) {
                    self.split = Some(Split::new(Direction::Right, [first, second], 1));
                }
                self.sync_split();
                self.focus_editor(ctx);
                Ok(())
            }
            FileAction::CopyPath => {
                ctx.copy_text(target.path.to_string_lossy().into_owned());
                Ok(())
            }
            FileAction::CopyRelativePath => {
                let root = target.root.as_ref().expect("relative path has a root");
                let path = target.path.strip_prefix(root).unwrap_or(&target.path);
                let text = if path.as_os_str().is_empty() {
                    ".".into()
                } else {
                    path.to_string_lossy().into_owned()
                };
                ctx.copy_text(text);
                Ok(())
            }
            FileAction::RemoveRoot => {
                if let Some(index) = self.folders.iter().position(|root| root == &target.path) {
                    self.remove_sidebar_folder(index, ctx);
                }
                self.file_actions.selected = None;
                Ok(())
            }
            FileAction::Rename | FileAction::Trash => {
                self.begin_file_operation(target, action, ctx)
            }
            FileAction::OpenExternal => launch_external(&target.path, false),
            FileAction::Reveal => launch_external(&target.path, true),
        };
        if let Err(error) = result {
            self.file_action_error(error.to_string());
        }
        ctx.request_repaint();
    }

    fn begin_file_operation(
        &mut self,
        target: Target,
        action: FileAction,
        ctx: &Context,
    ) -> io::Result<()> {
        let stamp =
            FileStamp::at(&target.path)?.ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        let name = file_name(&target.path);
        let directory = target.path.is_dir();
        self.file_actions.pending = Some(Operation {
            mutation: Mutation {
                destination: (action == FileAction::Rename).then(|| target.path.clone()),
                target,
                stamp,
                directory,
            },
            name,
            error: None,
            focus: true,
        });
        self.cancel_composition();
        self.dragging = false;
        ctx.request_repaint();
        Ok(())
    }

    pub(crate) fn draw_file_operation(&mut self, ctx: &Context) {
        let Some(operation) = &mut self.file_actions.pending else {
            return;
        };
        let locale = self.locale;
        let rename = operation.mutation.destination.is_some();
        let title = if rename {
            "file-action-rename-confirm"
        } else {
            "file-action-trash-confirm"
        };
        let response = dialog::show(
            ctx,
            self.pal,
            Id::unique("axtext.file_operation"),
            locale.text(title),
            |ui| {
                ui.label(operation.mutation.target.path.display().to_string());
                if rename {
                    let input = ui.add(
                        TextEdit::singleline(&mut operation.name).desired_width(f32::INFINITY),
                    );
                    if operation.focus && !ui.is_sizing_pass() {
                        input.request_focus();
                        operation.focus = false;
                    }
                } else {
                    ui.label(locale.text("file-action-trash-body"));
                }
                if let Some(error) = &operation.error {
                    ui.label(RichText::new(error).color(self.pal.invalid));
                }
                dialog::actions(ui, |ui| {
                    let confirm = dialog::primary(ui, self.pal, locale.text(title), true);
                    let cancel = ui.button(locale.text("cancel")).clicked();
                    (cancel, confirm)
                })
            },
        );
        let enter = rename && ctx.input(|input| input.key_pressed(egui::Key::Enter));
        if response.should_close() || response.inner.0 {
            self.file_actions.pending = None;
            self.focus_editor(ctx);
        } else if response.inner.1 || enter {
            self.submit_file_operation(ctx);
        }
    }

    pub(super) fn submit_file_operation(&mut self, ctx: &Context) {
        let Some(operation) = &mut self.file_actions.pending else {
            return;
        };
        if operation.mutation.destination.is_some() {
            let name = Path::new(&operation.name);
            let valid = !operation.name.is_empty()
                && name.components().count() == 1
                && matches!(name.components().next(), Some(Component::Normal(_)))
                && !operation.name.contains(['/', '\\', '\0']);
            if !valid {
                operation.error = Some(self.locale.text("file-action-invalid-name").into_owned());
                return;
            }
            let Some(parent) = operation.mutation.target.path.parent() else {
                return;
            };
            let destination = parent.join(name);
            if destination == operation.mutation.target.path {
                self.file_actions.pending = None;
                self.file_actions.restore_focus = true;
                return;
            }
            operation.mutation.destination = Some(destination);
        }
        let mutation = operation.mutation.clone();
        if self.workspace_managed {
            self.window_request = Some(super::workspace::WindowRequest::FileMutation(mutation));
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        } else {
            let result = self
                .validate_file_mutation(&mutation)
                .and_then(|()| mutation.execute());
            match result {
                Ok(()) => self.finish_file_mutation(&mutation, ctx),
                Err(error) => self.file_action_error(error.to_string()),
            }
        }
    }

    pub(super) fn file_action_error(&mut self, error: String) {
        let message = match error.as_str() {
            "file-action-changed" => Some("file-action-changed"),
            "file-action-busy" => Some("file-action-busy"),
            "file-action-dirty" => Some("file-action-dirty"),
            _ => None,
        };
        let error = message.map_or(error, |id| self.locale.text(id).into_owned());
        if let Some(operation) = &mut self.file_actions.pending {
            operation.error = Some(error);
        } else {
            self.set_status(&error);
        }
    }

    pub(super) fn validate_file_mutation(&self, mutation: &Mutation) -> io::Result<()> {
        let affected_tabs = self
            .tabs
            .iter()
            .filter(|tab| {
                tab.buf
                    .path
                    .as_deref()
                    .is_some_and(|path| mutation.affects(path))
            })
            .collect::<Vec<_>>();
        if !affected_tabs.is_empty()
            && (self.suspended || self.file_dialog().is_some() || self.settings_open())
        {
            return Err(io::Error::other("file-action-busy"));
        }
        for tab in affected_tabs {
            if tab.is_saving()
                || self.tab_is_loading(tab.id)
                || tab.pending_view.is_some()
                || tab.recovery_job.is_some()
            {
                return Err(io::Error::other("file-action-busy"));
            }
            if mutation.destination.is_none() && tab.buf.dirty {
                return Err(io::Error::other("file-action-dirty"));
            }
        }
        if self
            .preferences_path
            .as_deref()
            .is_some_and(|path| mutation.affects(path))
        {
            return Err(io::Error::other("file-action-busy"));
        }
        Ok(())
    }

    pub(super) fn finish_file_mutation(&mut self, mutation: &Mutation, ctx: &Context) {
        let mut recovery_error = None;
        if mutation.destination.is_some() {
            for tab in &mut self.tabs {
                if let Some(path) = &tab.buf.path {
                    if mutation.affects(path) {
                        let path = mutation.renamed(path);
                        tab.buf.retarget(&path);
                        tab.document_generation = tab.document_generation.wrapping_add(1);
                        tab.recovered_revision = None;
                        tab.doc = crate::paint::new_doc();
                        // Existing drafts must follow the renamed path even when the text revision is unchanged.
                        if let Some(recovery) = &tab.recovery {
                            if let Ok(slot) = recovery.lock() {
                                if let Some(recovery) = &*slot {
                                    match recovery.write(Some(tab.id), &tab.buf) {
                                        Ok(()) => tab.recovered_revision = Some(tab.buf.revision()),
                                        Err(error) => recovery_error = Some(error.to_string()),
                                    }
                                }
                            }
                        }
                    }
                }
            }
            for path in &mut self.recent {
                if mutation.affects(path) {
                    *path = mutation.renamed(path);
                }
            }
            for path in &mut self.folders {
                if mutation.affects(path) {
                    *path = mutation.renamed(path);
                }
            }
            self.side_open_dirs = std::mem::take(&mut self.side_open_dirs)
                .into_iter()
                .map(|(root, dirs)| {
                    let remap = |path: PathBuf| {
                        if mutation.affects(&path) {
                            mutation.renamed(&path)
                        } else {
                            path
                        }
                    };
                    (remap(root), dirs.into_iter().map(remap).collect())
                })
                .collect();
        } else {
            for index in (0..self.tabs.len()).rev() {
                if self.tabs[index]
                    .buf
                    .path
                    .as_deref()
                    .is_some_and(|path| mutation.affects(path))
                {
                    self.close_tab(index, ctx);
                }
            }
            self.recent.retain(|path| !mutation.affects(path));
            self.folders.retain(|path| !mutation.affects(path));
            self.side_open_dirs
                .retain(|root, _| !mutation.affects(root));
            for dirs in self.side_open_dirs.values_mut() {
                dirs.retain(|path| !mutation.affects(path));
            }
        }
        if self
            .file_actions
            .selected
            .as_ref()
            .is_some_and(|target| mutation.affects(&target.path))
        {
            self.file_actions.selected = None;
        }
        if self
            .file_actions
            .pending
            .as_ref()
            .is_some_and(|operation| mutation.affects(&operation.mutation.target.path))
        {
            self.file_actions.pending = None;
            self.file_actions.restore_focus = true;
        }
        self.search.clear();
        self.refresh_side();
        self.sync_split();
        self.layout_dirty = true;
        if let Some(error) = recovery_error {
            self.set_status(&error);
        }
        ctx.request_repaint();
    }
}

#[cfg(unix)]
fn rename_without_replacing(source: &Path, destination: &Path) -> io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let source = CString::new(source.as_os_str().as_bytes())?;
    let destination = CString::new(destination.as_os_str().as_bytes())?;
    // SAFETY: Both paths are valid, terminated strings, and the OS owns no passed memory.
    #[cfg(target_os = "macos")]
    let result =
        unsafe { libc::renamex_np(source.as_ptr(), destination.as_ptr(), libc::RENAME_EXCL) };
    #[cfg(target_os = "linux")]
    let result = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            source.as_ptr(),
            libc::AT_FDCWD,
            destination.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(windows)]
fn rename_without_replacing(source: &Path, destination: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn MoveFileW(source: *const u16, destination: *const u16) -> i32;
    }
    let source: Vec<_> = source.as_os_str().encode_wide().chain(Some(0)).collect();
    let destination: Vec<_> = destination
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    // SAFETY: Both UTF-16 paths are terminated and valid for the duration of the call.
    if unsafe { MoveFileW(source.as_ptr(), destination.as_ptr()) } != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

fn launch_external(path: &Path, reveal: bool) -> io::Result<()> {
    use std::process::Command;
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = Command::new("open");
        if reveal {
            command.arg("-R");
        }
        command.arg(path);
        command
    };
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = Command::new("explorer.exe");
        if reveal && path.is_file() {
            let mut argument = std::ffi::OsString::from("/select,");
            argument.push(path);
            command.arg(argument);
        } else {
            command.arg(path);
        }
        command
    };
    #[cfg(target_os = "linux")]
    let mut command = {
        let mut command = Command::new("xdg-open");
        command.arg(if reveal && path.is_file() {
            path.parent().unwrap_or(path)
        } else {
            path
        });
        command
    };
    // Reap the launcher without blocking the editor's event loop.
    let mut child = command.spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{cmd::Cmd, prefs::Settings, view};
    use egui::{Event, PointerButton, RawInput, Rect};

    fn select(app: &mut App, path: &Path, root: &Path) {
        app.file_actions.selected = Some(Target {
            path: path.to_path_buf(),
            root: Some(root.to_path_buf()),
        });
    }

    fn paint(app: &mut App, ctx: &Context, events: Vec<Event>) -> egui::FullOutput {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1000.0, 700.0),
            )),
            events,
            ..Default::default()
        };
        ctx.run_ui(input, |ui| {
            app.tick(ctx);
            view::paint(app, ui);
        })
    }

    #[test]
    fn sidebar_right_click_and_edit_menu_use_the_selected_path() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let first = root.join("a.txt");
        let second = root.join("b.txt");
        std::fs::write(&first, "first").unwrap();
        std::fs::write(&second, "second").unwrap();
        let ctx = Context::default();
        let mut app = App::new(
            Settings::default(),
            &[first.clone()],
            Some(root.to_path_buf()),
            None,
        );
        let output = paint(&mut app, &ctx, vec![]);
        let pos = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "b.txt" => {
                    Some(text.pos + text.galley.size() * 0.5)
                }
                _ => None,
            })
            .expect("sidebar file label");
        output.drop_without_applying_deltas();
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        paint(&mut app, &ctx, vec![Event::PointerMoved(pos), button(true)])
            .drop_without_applying_deltas();
        paint(&mut app, &ctx, vec![button(false)]).drop_without_applying_deltas();
        assert_eq!(app.file_action_target().unwrap().path, second);
        assert_eq!(app.buf().unwrap().path.as_ref(), Some(&first));
        assert!(crate::menu::GROUPS
            .iter()
            .find(|(id, _)| *id == "menu-edit")
            .unwrap()
            .1
            .contains(&Cmd::FileAction(FileAction::CopyRelativePath)));
        let output = ctx.run_ui(RawInput::default(), |_| {
            app.run(Cmd::FileAction(FileAction::CopyRelativePath), &ctx);
        });
        assert!(output.platform_output.commands.iter().any(|command| {
            matches!(command, egui::OutputCommand::CopyText(text) if text == "b.txt")
        }));
        output.drop_without_applying_deltas();
        egui::Popup::close_all(&ctx);
        app.focus_editor(&ctx);
        assert_eq!(app.file_action_target().unwrap().path, first);
    }

    #[test]
    fn rename_preserves_dirty_text_and_undo_and_rejects_existing_targets() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let source = root.join("source.txt");
        let occupied = root.join("occupied.txt");
        let destination = root.join("renamed.py");
        std::fs::write(&source, "original").unwrap();
        std::fs::write(&occupied, "keep").unwrap();
        let ctx = Context::default();
        let mut app = App::new(
            Settings::default(),
            &[source.clone()],
            Some(root.to_path_buf()),
            None,
        );
        app.tabs[0].buf.insert("edit ", 0.0);
        select(&mut app, &source, root);
        app.run(Cmd::FileAction(FileAction::Rename), &ctx);
        app.file_actions.pending.as_mut().unwrap().name = "occupied.txt".into();
        app.submit_file_operation(&ctx);
        assert!(app.file_actions.pending.as_ref().unwrap().error.is_some());
        assert_eq!(std::fs::read_to_string(&occupied).unwrap(), "keep");
        app.file_actions.pending.as_mut().unwrap().name = "renamed.py".into();
        app.submit_file_operation(&ctx);
        assert!(app.file_actions.pending.is_none());
        assert!(!source.exists());
        assert_eq!(std::fs::read_to_string(&destination).unwrap(), "original");
        assert_eq!(app.tabs[0].buf.path.as_ref(), Some(&destination));
        assert_eq!(app.tabs[0].buf.lang, crate::syntax::Lang::Python);
        assert_eq!(app.tabs[0].buf.line_text(0), "edit original");
        assert!(app.tabs[0].buf.dirty);
        app.run(Cmd::Undo, &ctx);
        assert_eq!(app.tabs[0].buf.line_text(0), "original");
    }

    #[test]
    fn rename_rejects_path_traversal_and_files_changed_after_prompting() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("source.txt");
        std::fs::write(&source, "original").unwrap();
        let ctx = Context::default();
        let mut app = App::new(Settings::default(), &[source.clone()], None, None);
        app.run(Cmd::FileAction(FileAction::Rename), &ctx);
        app.file_actions.pending.as_mut().unwrap().name = "../elsewhere".into();
        app.submit_file_operation(&ctx);
        assert!(source.exists());
        app.file_actions.pending.as_mut().unwrap().name = "new.txt".into();
        std::fs::write(&source, "modified by another process").unwrap();
        app.submit_file_operation(&ctx);
        assert!(!directory.path().join("new.txt").exists());
        assert!(app.file_actions.pending.as_ref().unwrap().error.is_some());
    }

    #[test]
    fn open_to_side_uses_the_selected_file_and_trash_preserves_unsaved_edits() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let first = root.join("first.txt");
        let second = root.join("second.txt");
        std::fs::write(&first, "first").unwrap();
        std::fs::write(&second, "second").unwrap();
        let ctx = Context::default();
        let mut app = App::new(
            Settings::default(),
            &[first.clone()],
            Some(root.to_path_buf()),
            None,
        );
        select(&mut app, &second, root);
        app.run(Cmd::FileAction(FileAction::OpenSide), &ctx);
        assert_eq!(
            app.split.as_ref().unwrap().tabs,
            [app.tabs[0].id, app.tabs[1].id]
        );
        app.tabs[1].buf.insert("edit ", 0.0);
        app.run(Cmd::FileAction(FileAction::Trash), &ctx);
        app.submit_file_operation(&ctx);
        assert!(second.exists());
        assert_eq!(app.tabs[1].buf.line_text(0), "edit second");
        assert!(app.file_actions.pending.as_ref().unwrap().error.is_some());
        app.tabs[1].buf.undo(0.0);
        app.submit_file_operation(&ctx);
        assert!(!second.exists());
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tabs[0].buf.path.as_ref(), Some(&first));
    }
}
