//! Owns editor windows and commits one recovery snapshot for the application.

mod persistence;
mod preferences;
#[cfg(test)]
mod tests;

use super::files::CloseKind;
use super::settings_page::Close as SettingsClose;
use super::{App, Tab};
#[cfg(target_os = "macos")]
use crate::cmd::Cmd;
use crate::session::{SavedWorkspace, WorkspaceStore};
use egui::{Context, ViewportBuilder, ViewportCommand, ViewportId};
use std::collections::{BTreeSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::io;

pub(super) enum WindowRequest {
    Close,
    Quit,
    CancelQuit,
    Move(u64),
    FileMutation(super::file_actions::Mutation),
    Git(crate::git::Action),
}

pub(super) enum CloseDecision {
    Window,
    Quit(Option<Vec<u64>>),
}

#[derive(Clone, Copy, Default)]
pub(super) struct Geometry {
    position: Option<[f32; 2]>,
    size: Option<[f32; 2]>,
    maximized: bool,
}

impl Geometry {
    fn capture(&mut self, ctx: &Context) {
        ctx.input(|input| {
            let viewport = input.viewport();
            if viewport.minimized == Some(true) || viewport.fullscreen == Some(true) {
                return;
            }
            self.maximized = viewport.maximized.unwrap_or(false);
            if self.maximized && self.size.is_some() {
                return;
            }
            if let Some(rect) = viewport.outer_rect {
                self.position = Some([rect.min.x, rect.min.y]);
            }
            let size = viewport
                .inner_rect
                .map_or_else(|| input.content_rect().size(), |rect| rect.size());
            if size.x >= 320.0 && size.y >= 240.0 {
                self.size = Some([size.x, size.y]);
            }
        });
    }
}

struct Child {
    id: u64,
    editor: Arc<Mutex<App>>,
    builder: ViewportBuilder,
}

enum Quit {
    Waiting,
    Confirm {
        windows: VecDeque<u64>,
        prompting: Option<u64>,
        discarded: BTreeSet<u64>,
    },
}

pub struct Workspace {
    root: App,
    root_id: u64,
    root_open: bool,
    children: Vec<Child>,
    next_window: u64,
    focused: u64,
    interface_language: crate::i18n::Language,
    preferences: preferences::Reload,
    can_hide_root: bool,
    store: Option<WorkspaceStore>,
    committed: Option<SavedWorkspace>,
    ignored_drafts: BTreeSet<String>,
    quit: Option<Quit>,
    last_checkpoint: f64,
    writer: super::tab::DraftWriter,
    checkpoint_pending: bool,
    last_snapshot: f64,
    #[cfg(target_os = "macos")]
    menu: Option<crate::menu::macos::NativeMenu>,
    #[cfg(target_os = "macos")]
    menu_locale: crate::i18n::Locale,
    #[cfg(target_os = "macos")]
    traffic_lights_width: f32,
}

impl Workspace {
    fn mutate_file(&mut self, source: u64, mutation: super::file_actions::Mutation, ctx: &Context) {
        let mut result = Ok(());
        self.for_editors(|_, editor| {
            if result.is_ok() {
                result = editor.validate_file_mutation(&mutation);
            }
        });
        if self.store.as_ref().is_some_and(|store| {
            mutation.affects(&store.recovery) || mutation.affects(store.path())
                || mutation.affects(&store.path().with_extension("lock"))
        }) {
            result = Err(io::Error::other("file-action-busy"));
        }
        result = result.and_then(|()| mutation.execute());
        match result {
            Ok(()) => self.for_editors(|_, editor| editor.finish_file_mutation(&mutation, ctx)),
            Err(error) => {
                self.with_editor(source, |editor| editor.file_action_error(error.to_string()));
            }
        }
        ctx.request_repaint();
    }

    pub fn viewport(&self) -> ViewportBuilder {
        viewport(&self.root).with_active(self.focused == self.root_id)
    }

    pub fn start(mut self, cc: &eframe::CreationContext<'_>) -> Self {
        use raw_window_handle::HasDisplayHandle as _;

        self.can_hide_root = !cc.display_handle().ok().is_some_and(|handle| {
            matches!(
                handle.as_raw(),
                raw_window_handle::RawDisplayHandle::Wayland(_)
            )
        });
        self.root = self.root.start(cc);
        #[cfg(target_os = "macos")]
        {
            self.menu = crate::menu::macos::NativeMenu::install(&cc.egui_ctx, self.root.locale);
            self.root.native_menu = self.menu.is_some();
            if let Some(menu) = &self.menu {
                menu.update(&self.root);
            }
            self.traffic_lights_width = self.root.traffic_lights_width;
            for child in &self.children {
                let mut editor = child.editor.lock().unwrap();
                editor.native_menu = self.root.native_menu;
                editor.traffic_lights_width = self.root.traffic_lights_width;
            }
        }
        self
    }

    fn with_editor<T>(&mut self, id: u64, apply: impl FnOnce(&mut App) -> T) -> Option<T> {
        if self.root_open && id == self.root_id {
            return Some(apply(&mut self.root));
        }
        let child = self.children.iter().find(|child| child.id == id)?;
        Some(apply(&mut child.editor.lock().unwrap()))
    }

    fn for_editors(&mut self, mut apply: impl FnMut(u64, &mut App)) {
        if self.root_open {
            apply(self.root_id, &mut self.root);
        }
        for child in &self.children {
            apply(child.id, &mut child.editor.lock().unwrap());
        }
    }

    fn viewport_id(&self, window: u64) -> ViewportId {
        if window == self.root_id {
            ViewportId::ROOT
        } else {
            child_viewport(window)
        }
    }

    fn update_focus(&mut self, ctx: &Context) {
        let mut focused = None;
        ctx.input(|input| {
            for (id, viewport) in &input.raw.viewports {
                if viewport.focused != Some(true) {
                    continue;
                }
                if self.root_open && *id == ViewportId::ROOT {
                    focused = Some(self.root_id);
                } else if let Some(child) = self
                    .children
                    .iter()
                    .find(|child| child_viewport(child.id) == *id)
                {
                    focused = Some(child.id);
                }
            }
        });
        if let Some(id) = focused {
            self.focused = id;
        }
    }

    fn dispatch_requests(&mut self, ctx: &Context) {
        let mut requests = Vec::new();
        let mut decisions = Vec::new();
        self.for_editors(|id, editor| {
            if let Some(request) = editor.window_request.take() {
                requests.push((id, request));
            }
            if let Some(decision) = editor.close_decision.take() {
                decisions.push((id, decision));
            }
        });
        for (id, decision) in decisions {
            match decision {
                CloseDecision::Window => self.close_window(id, ctx),
                CloseDecision::Quit(result) => {
                    if let Some(Quit::Confirm {
                        prompting,
                        discarded,
                        ..
                    }) = &mut self.quit
                    {
                        if *prompting == Some(id) {
                            if let Some(tabs) = result {
                                discarded.extend(tabs);
                                *prompting = None;
                                self.with_editor(id, |editor| editor.suspended = true);
                            } else {
                                self.quit = None;
                                self.for_editors(|_, editor| editor.suspended = false);
                            }
                        }
                    }
                }
            }
        }
        for (id, request) in requests {
            if self.quit.is_some() && !matches!(request, WindowRequest::CancelQuit) {
                continue;
            }
            let viewport = self.viewport_id(id);
            match request {
                WindowRequest::Move(tab) => self.move_tab(id, tab, ctx),
                WindowRequest::FileMutation(mutation) => self.mutate_file(id, mutation, ctx),
                WindowRequest::Git(action) => {
                    let root = self
                        .with_editor(id, |editor| {
                            editor
                                .source_control
                                .snapshot
                                .as_ref()
                                .map(|snapshot| snapshot.root.clone())
                        })
                        .flatten();
                    if let Some(root) = root {
                        let mut blocked = false;
                        self.for_editors(|_, editor| {
                            blocked |= editor.tabs.iter().any(|tab| {
                                tab.buf.path.as_ref().is_some_and(|path| {
                                    super::source_control::path_in_repository(path, &root)
                                }) && (tab.buf.dirty || tab.is_saving())
                            });
                        });
                        self.with_editor(id, |editor| {
                            if blocked {
                                editor.source_control.error =
                                    Some(editor.locale.text("git-unsaved-blocked").into_owned());
                            } else {
                                editor.source_control.start(
                                    super::source_control::Request::Apply(action),
                                    &editor.settings.git_executable,
                                    ctx,
                                );
                            }
                        });
                    }
                }
                WindowRequest::Close => {
                    let accepted = self.with_editor(id, |editor| {
                        editor.prepare_settings_close(SettingsClose::Window, ctx)
                            .then(|| editor.begin_window_close(CloseKind::Window, ctx))
                    });
                    if accepted == Some(Some(false)) {
                        self.with_editor(id, |editor| editor.set_message("status-window-busy"));
                    }
                    ctx.request_repaint_of(viewport);
                }
                WindowRequest::Quit => self.quit = Some(Quit::Waiting),
                WindowRequest::CancelQuit => self.quit = None,
            }
        }
    }

    fn sync_language(&mut self, ctx: &Context) {
        let previous = self.interface_language;
        let mut changed = None;
        self.for_editors(|_, editor| {
            let language = editor.settings.interface_language;
            if language != previous {
                changed = Some(language);
            }
        });
        if let Some(language) = changed {
            self.interface_language = language;
            self.for_editors(|_, editor| {
                if editor.settings.interface_language != language {
                    editor.apply_language(language);
                }
            });
            for child in &self.children {
                ctx.request_repaint_of(child_viewport(child.id));
            }
        }
    }

    fn move_tab(&mut self, window: u64, id: u64, ctx: &Context) {
        if ctx.embed_viewports() {
            return;
        }
        let Some(Some(mut target)) = self.with_editor(window, |source| {
            let index = source.tabs.iter().position(|tab| tab.id == id)?;
            if source.file_modal_visible() || source.settings_prompt_open()
                || source.tabs[index].is_saving()
                || source.tab_is_loading(id)
            {
                source.set_message("status-window-busy");
                return None;
            }
            source.cancel_composition();
            source.dragging = false;
            source.drag_base = None;
            let mut target = source.fork();
            target.folders = source.folders.clone();
            target.side_open_dirs = source.side_open_dirs.clone();
            if let Some((page, tabs)) = source.take_settings(id, ctx) {
                target.receive_settings(page, tabs);
            } else {
                target.tabs = vec![source.tabs.remove(index)];
                target.cur = 0;
                source.finish_tab_removal(index, ctx);
            }
            target.refresh_side();
            source.refresh_side();
            source.layout_dirty = true;
            Some(target)
        }) else {
            return;
        };
        if let Some(position) = target.geometry.position.as_mut() {
            position[0] += 32.0;
            position[1] += 32.0;
        }
        let id = self.next_window;
        self.next_window += 1;
        self.focused = id;
        self.children.push(Child {
            id,
            builder: viewport(&target),
            editor: Arc::new(Mutex::new(target)),
        });
        ctx.request_repaint_of(self.viewport_id(window));
    }

    fn close_window(&mut self, id: u64, ctx: &Context) {
        if self.with_editor(id, |_| ()).is_none() {
            return;
        }
        if let Err(error) = self.commit(Some(id), &BTreeSet::new()) {
            self.report_error(id, error);
            return;
        }
        let viewport = self.viewport_id(id);
        self.with_editor(id, |editor| {
            for tab in editor.tabs.iter_mut().chain(&mut editor.closed_tabs) {
                tab.clear_recovery();
            }
        });
        if id == self.root_id {
            if self.children.is_empty() {
                self.root.approve_exit(ctx);
                return;
            }
            if self.can_hide_root {
                self.root = self.root.fork();
                self.root.suspended = true;
                self.root_open = false;
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            } else {
                // Wayland leaves the root surface mapped. Let it host a remaining
                // editor so the user's documents survive the root close request.
                let promoted = self.children.remove(0);
                let mut editor = promoted.editor.lock().unwrap();
                std::mem::swap(&mut self.root, &mut *editor);
                self.root_id = promoted.id;
                self.root.geometry = Geometry::default();
                self.root.started = false;
                #[cfg(target_os = "macos")]
                {
                    self.root.traffic_lights_width = self.traffic_lights_width;
                }
            }
        } else {
            self.children.retain(|child| child.id != id);
            if !self.root_open && self.children.is_empty() {
                self.root.approve_exit(ctx);
            }
        }
        if self.focused == id {
            self.focused = if self.root_open {
                self.root_id
            } else {
                self.children.first().map_or(self.root_id, |child| child.id)
            };
        }
        ctx.request_repaint_of(viewport);
    }

    fn progress_quit(&mut self, ctx: &Context) {
        let Some(mut quit) = self.quit.take() else {
            return;
        };
        let mut busy = false;
        self.for_editors(|_, editor| busy |= editor.is_saving() || editor.source_control.mutating());
        if busy {
            self.quit = Some(quit);
            return;
        }
        if matches!(quit, Quit::Waiting) {
            self.for_editors(|_, editor| busy |= editor.file_modal_visible());
            if busy {
                self.quit = Some(quit);
                return;
            }
            let mut dirty_settings = None;
            self.for_editors(|id, editor| {
                if dirty_settings.is_none() && editor.settings_dirty() {
                    dirty_settings = Some(id);
                    editor.prepare_settings_close(SettingsClose::Quit, ctx);
                }
            });
            if let Some(id) = dirty_settings {
                let viewport = self.viewport_id(id);
                if self.focused != id {
                    ctx.send_viewport_cmd_to(viewport, ViewportCommand::Focus);
                }
                ctx.request_repaint_of(viewport);
                self.quit = Some(quit);
                return;
            }
            self.for_editors(|_, editor| {
                editor.prepare_settings_close(SettingsClose::Quit, ctx);
            });
            if self.root.settings.hot_exit && self.store.is_some() {
                self.for_editors(|_, editor| {
                    editor.cancel_composition();
                    editor.suspended = true;
                });
                match self.checkpoint() {
                    Ok(true) => self.finish_quit(ctx, &BTreeSet::new()),
                    Ok(false) => self.quit = Some(quit),
                    Err(error) => self.report_error(self.focused, error),
                }
                return;
            }
            let mut windows = VecDeque::new();
            self.for_editors(|id, editor| {
                windows.push_back(id);
                editor.suspended = true;
            });
            if let Some(index) = windows.iter().position(|id| *id == self.focused) {
                windows.rotate_left(index);
            }
            quit = Quit::Confirm {
                windows,
                prompting: None,
                discarded: BTreeSet::new(),
            };
        }
        if let Quit::Confirm {
            windows,
            prompting,
            discarded,
        } = &mut quit
        {
            if prompting.is_none() {
                if let Some(id) = windows.pop_front() {
                    let viewport = self.viewport_id(id);
                    self.with_editor(id, |editor| {
                        editor.suspended = false;
                        editor.begin_window_close(CloseKind::Quit, ctx);
                    });
                    *prompting = Some(id);
                    ctx.send_viewport_cmd_to(viewport, ViewportCommand::Focus);
                } else {
                    self.finish_quit(ctx, discarded);
                    return;
                }
            }
        }
        self.quit = Some(quit);
    }

    fn finish_quit(&mut self, ctx: &Context, discarded: &BTreeSet<u64>) {
        if let Err(error) = self.commit(None, discarded) {
            self.report_error(self.focused, error);
            return;
        }
        self.for_editors(|_, editor| {
            for tab in &mut editor.tabs {
                if discarded.contains(&tab.id) {
                    tab.clear_recovery();
                }
            }
        });
        self.root.approve_exit(ctx);
    }

    fn report_error(&mut self, id: u64, error: io::Error) {
        crate::diagnostics::record(crate::diagnostics::Event::WorkspaceWriteError);
        self.for_editors(|_, editor| editor.suspended = false);
        self.with_editor(id, |editor| {
            let message = editor.locale.with(
                "status-workspace-error",
                [("error", error.to_string().into())],
            );
            editor.set_status(&message);
        });
        eprintln!("could not save workspace: {error}");
    }

    #[cfg(target_os = "macos")]
    fn native_commands(&mut self, ctx: &Context) {
        let commands = self
            .menu
            .as_ref()
            .map_or_else(Vec::new, |menu| menu.take_commands());
        for command in commands {
            if matches!(command, Cmd::Quit) {
                self.quit.get_or_insert(Quit::Waiting);
            } else {
                let window = self.focused;
                let viewport = self.viewport_id(window);
                if viewport == ViewportId::ROOT {
                    if self.root_open && self.root.menu_commands_active() {
                        self.root.run(command, ctx);
                    }
                } else {
                    self.with_editor(window, |editor| editor.native_commands.push(command));
                    ctx.request_repaint_of(viewport);
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn open_native_documents(editor: &mut App, ctx: &Context) {
        if editor.accepts_external_paths() && crate::macos_open::has_pending() {
            editor.open_external_paths(crate::macos_open::take_pending(), ctx);
        }
    }
}

impl eframe::App for Workspace {
    #[cfg(target_os = "macos")]
    fn raw_input_hook(&mut self, ctx: &Context, input: &mut egui::RawInput) {
        let viewport = input.viewport_id;
        let field_focused = if viewport == ViewportId::ROOT {
            self.root_open
                && self.root.menu_commands_active()
                && self.root.focused_field(ctx).is_some()
        } else {
            self.children
                .iter()
                .find(|child| child_viewport(child.id) == viewport)
                .is_some_and(|child| {
                    let app = child.editor.lock().unwrap();
                    app.menu_commands_active() && app.native_field_focused
                })
        };
        if input.focused && field_focused {
            if let Some(menu) = &self.menu {
                menu.route_field_edits(&mut input.events);
            }
        }
    }

    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.refresh_preferences(ctx, std::time::Instant::now());
        if self.root_open || self.root.exit_approved {
            self.root.geometry.capture(ctx);
            self.root.tick(ctx);
        } else if ctx.input(|input| input.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        }
        if self.root.shot.is_some() || self.root.exit_approved {
            return;
        }
        self.update_focus(ctx);
        #[cfg(target_os = "macos")]
        self.native_commands(ctx);
        let time = ctx.input(|input| input.time);
        self.dispatch_requests(ctx);
        self.sync_language(ctx);
        if self.root.exit_approved {
            return;
        }
        self.progress_quit(ctx);
        #[cfg(target_os = "macos")]
        if self.quit.is_none() && !self.root.exit_approved && crate::macos_open::has_pending() {
            if self.focused == self.root_id && self.root_open {
                Self::open_native_documents(&mut self.root, ctx);
            } else {
                ctx.request_repaint_of(self.viewport_id(self.focused));
            }
        }
        if self.quit.is_none() && !self.root.exit_approved {
            let closed_tabs = !self.root.closed_tabs.is_empty()
                || self
                    .children
                    .iter()
                    .any(|child| !child.editor.lock().unwrap().closed_tabs.is_empty());
            self.autosave(time);
            if closed_tabs || time - self.last_snapshot >= 2.0 {
                self.last_snapshot = time;
                if let Err(error) = self.commit(None, &BTreeSet::new()) {
                    self.report_error(self.focused, error);
                }
            }
        }
        let delay = if self.quit.is_some() || self.checkpoint_pending { 50 } else { 500 };
        ctx.request_repaint_after(std::time::Duration::from_millis(delay));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.root_open {
            self.root.draw(ui);
        }
        for child in &self.children {
            let editor = Arc::clone(&child.editor);
            #[cfg(target_os = "macos")]
            let receives_documents = self.quit.is_none() && self.focused == child.id;
            ctx.show_viewport_deferred(
                child_viewport(child.id),
                child.builder.clone(),
                move |ui, class| {
                    if class == egui::ViewportClass::EmbeddedWindow {
                        return;
                    }
                    let ctx = ui.ctx().clone();
                    let mut editor = editor.lock().unwrap();
                    editor.geometry.capture(&ctx);
                    editor.tick(&ctx);
                    #[cfg(target_os = "macos")]
                    if receives_documents {
                        Self::open_native_documents(&mut editor, &ctx);
                    }
                    editor.draw(ui);
                },
            );
        }
        #[cfg(target_os = "macos")]
        if let Some(menu) = &self.menu {
            let child = self.children.iter().find(|child| child.id == self.focused);
            let child = child.map(|child| child.editor.lock().unwrap());
            let editor = if self.root_open && self.focused == self.root_id {
                Some(&self.root)
            } else {
                child.as_deref()
            };
            if let Some(editor) = editor {
                if editor.locale != self.menu_locale {
                    menu.localize(editor.locale);
                    self.menu_locale = editor.locale;
                }
                menu.update(editor);
            }
        }
    }
}

fn child_viewport(id: u64) -> ViewportId {
    ViewportId::from_hash_of(("axtext.window", id))
}

pub(crate) fn app_icon() -> &'static Arc<egui::IconData> {
    static ICON: std::sync::OnceLock<Arc<egui::IconData>> = std::sync::OnceLock::new();
    ICON.get_or_init(|| {
        let png = include_bytes!("../../assets/app-icon/axtext.png");
        Arc::new(eframe::icon_data::from_png_bytes(png).expect("bundled app icon is a PNG"))
    })
}

fn window_icon() -> Arc<egui::IconData> {
    #[cfg(target_os = "macos")]
    {
        static HAS_BUNDLE_ICON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if *HAS_BUNDLE_ICON.get_or_init(|| {
            std::env::current_exe()
                .ok()
                .and_then(|executable| crate::asset_dirs::macos_bundle_resources(&executable))
                .is_some_and(|resources| resources.join("axtext.icns").is_file())
        }) {
            // An explicit empty icon tells eframe to keep the bundle icon.
            return Arc::new(egui::IconData::default());
        }
    }

    Arc::clone(app_icon())
}

fn viewport(editor: &App) -> ViewportBuilder {
    let size = editor
        .geometry
        .size
        .unwrap_or([editor.settings.window_width, editor.settings.window_height]);
    let mut builder = ViewportBuilder::default()
        .with_icon(window_icon())
        .with_inner_size([size[0].max(320.0), size[1].max(240.0)])
        .with_min_inner_size([320.0, 240.0])
        .with_maximized(editor.geometry.maximized)
        .with_title(editor.locale.text("app-name"));
    if let Some(position) = editor.geometry.position {
        builder = builder.with_position(position);
    }
    #[cfg(windows)]
    {
        builder = builder.with_decorations(false);
    }
    #[cfg(target_os = "macos")]
    {
        builder = builder
            .with_movable_by_background(false)
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false)
            .with_titlebar_buttons_shown(true);
    }
    builder
}

impl App {
    fn fork(&self) -> Self {
        let mut target = Self::new(self.settings.clone(), &[], None, None);
        target.preferences_path = self.preferences_path.clone();
        target.console.plugins = self.console.plugins.clone();
        target.grammars = Arc::clone(&self.grammars);
        target.workspace_managed = self.workspace_managed;
        target.side_open = self.side_open;
        target.side_width = self.side_width;
        target.geometry = Geometry {
            maximized: false,
            ..self.geometry
        };
        #[cfg(target_os = "macos")]
        {
            target.native_menu = self.native_menu;
            target.traffic_lights_width = self.traffic_lights_width;
        }
        target
    }
}
