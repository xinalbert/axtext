//! Window-owned Git jobs and UI state. No repository operation runs on the UI thread.

use super::App;
use crate::git::{Action, Change, Git, Snapshot};
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc,
};

pub enum Request {
    Refresh,
    Observe(PathBuf),
    Update(Arc<Snapshot>, crate::git::refresh::Invalidation),
    Init,
    Diff(Change, bool),
    Apply(Action),
}

type DiffUpdate = (PathBuf, bool, Arc<crate::git::diff::Document>);
enum Reply {
    Snapshot(
        Snapshot,
        bool,
        Option<crate::git::refresh::Watch>,
        Option<DiffUpdate>,
        PathBuf,
    ),
    SameRepository {
        root: PathBuf,
        canonical: PathBuf,
    },
    RepositoryMissing(Option<PathBuf>),
    Diff(crate::git::diff::Document),
}

pub const DIFF_TAB: u64 = u64::MAX;

struct Job {
    stop: Arc<AtomicBool>,
    result: mpsc::Receiver<Result<Reply, String>>,
    directory: PathBuf,
    mutation: bool,
    foreground: bool,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

struct Tracked {
    snapshot: Arc<Snapshot>,
    watch: Option<crate::git::refresh::Watch>,
    pending: crate::git::refresh::Invalidation,
    checked: f64,
}

#[derive(Default)]
pub struct State {
    pub open: bool,
    pub directory: Option<PathBuf>,
    pub snapshot: Option<Arc<Snapshot>>,
    pub message: String,
    pub user_name: String,
    pub user_email: String,
    pub new_branch: String,
    pub remote_name: String,
    pub remote_url: String,
    pub error: Option<String>,
    pub completed: bool,
    pub diff_open: bool,
    pub diff_active: bool,
    pub diff_unified: bool,
    pub diff: Option<Arc<crate::git::diff::Document>>,
    pub selected: Option<(Change, bool)>,
    pub confirm_init: bool,
    job: Option<Job>,
    last_refresh: f64,
    now: f64,
    repositories: std::collections::BTreeMap<PathBuf, Tracked>,
    observed: std::collections::BTreeMap<PathBuf, (PathBuf, Option<PathBuf>, f64)>,
    decorations: decorations::Cache,
    drafts: std::collections::BTreeMap<PathBuf, (String, String, String)>,
}

pub(crate) mod decorations;

pub fn field_ids() -> [egui::Id; 6] {
    [
        "message",
        "name",
        "email",
        "branch",
        "remote-name",
        "remote-url",
    ]
    .map(|name| egui::Id::unique("axtext.git.field").with(name))
}

impl State {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
    pub fn foreground_busy(&self) -> bool {
        self.job.as_ref().is_some_and(|job| job.foreground)
    }
    pub fn mutating(&self) -> bool {
        self.job.as_ref().is_some_and(|job| job.mutation)
    }

    pub fn select_directory(&mut self, path: PathBuf) {
        if self.foreground_busy() {
            return;
        }
        self.cancel_background();
        if let Some(previous) = self
            .snapshot
            .as_ref()
            .map(|repo| &repo.root)
            .or(self.directory.as_ref())
        {
            self.drafts.insert(
                previous.clone(),
                (
                    self.message.clone(),
                    self.user_name.clone(),
                    self.user_email.clone(),
                ),
            );
        }
        let snapshot = self.snapshot_for_directory(&path).cloned();
        let draft_key = snapshot.as_ref().map_or(&path, |repo| &repo.root);
        let (message, name, email) = self.drafts.get(draft_key).cloned().unwrap_or_default();
        self.message = message;
        self.user_name = name;
        self.user_email = email;
        self.new_branch.clear();
        self.remote_name = "origin".into();
        self.remote_url.clear();
        self.snapshot = snapshot;
        if let Some(snapshot) = &self.snapshot {
            if self.user_name.is_empty() {
                self.user_name = snapshot.user_name.clone();
            }
            if self.user_email.is_empty() {
                self.user_email = snapshot.user_email.clone();
            }
        }
        self.directory = Some(path);
        self.selected = None;
        self.diff = None;
        self.diff_open = false;
        self.diff_active = false;
        self.error = None;
        self.completed = false;
        self.last_refresh = f64::NEG_INFINITY;
    }

    fn cancel_background(&mut self) {
        if self.job.as_ref().is_some_and(|job| !job.foreground) {
            self.job = None;
            for tracked in self.repositories.values_mut() {
                tracked.pending = crate::git::refresh::Invalidation::all();
            }
        }
    }

    pub fn poll(&mut self) {
        let Some(job) = &self.job else { return };
        let reply = match job.result.try_recv() {
            Ok(reply) => reply,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("Git worker stopped".into()),
        };
        let job = self.job.take().unwrap();
        match reply {
            Ok(Reply::Snapshot(snapshot, committed, watch, diff, canonical)) => {
                let root = snapshot.root.clone();
                let retired = self
                    .observed
                    .get(&job.directory)
                    .and_then(|(directory, old, _)| {
                        let old = old.as_ref()?;
                        (directory == old && old != &root).then(|| old.clone())
                    });
                if let Some(retired) = retired {
                    self.retire_repository(&retired);
                }
                self.observed
                    .insert(root.clone(), (root.clone(), Some(root.clone()), self.now));
                self.observed.insert(
                    job.directory.clone(),
                    (canonical, Some(root.clone()), self.now),
                );
                let selected = self.directory.as_ref().is_some_and(|directory| {
                    directory == &job.directory
                        || self
                            .observed
                            .get(directory)
                            .is_some_and(|(_, repo, _)| repo.as_ref() == Some(&root))
                });
                let changed = self
                    .repositories
                    .get(&root)
                    .is_none_or(|old| old.snapshot.changes != snapshot.changes);
                if changed {
                    self.decorations.update(&snapshot);
                }
                let snapshot = self
                    .repositories
                    .get(&root)
                    .filter(|tracked| *tracked.snapshot == snapshot)
                    .map_or_else(|| Arc::new(snapshot), |tracked| tracked.snapshot.clone());
                let tracked = self
                    .repositories
                    .entry(root.clone())
                    .or_insert_with(|| Tracked {
                        snapshot: snapshot.clone(),
                        watch: None,
                        pending: Default::default(),
                        checked: self.now,
                    });
                tracked.snapshot = snapshot.clone();
                if watch.is_some() {
                    tracked.watch = watch;
                }
                tracked.checked = self.now;
                if selected {
                    if let Some(old) = self.snapshot.as_ref().filter(|old| old.root != root) {
                        self.detach_repository(old.root.clone());
                    }
                    if self.snapshot.is_none() {
                        if let Some((message, name, email)) = self.drafts.get(&root) {
                            self.message.clone_from(message);
                            self.user_name.clone_from(name);
                            self.user_email.clone_from(email);
                        }
                    }
                    if self.user_name.is_empty() {
                        self.user_name = snapshot.user_name.clone();
                    }
                    if self.user_email.is_empty() {
                        self.user_email = snapshot.user_email.clone();
                    }
                    self.snapshot = Some(snapshot);
                    if let Some((path, staged, text)) = diff {
                        if self
                            .selected
                            .as_ref()
                            .is_some_and(|(change, side)| change.path == path && *side == staged)
                        {
                            if self
                                .diff
                                .as_ref()
                                .is_none_or(|old| old.as_str() != text.as_str())
                            {
                                self.diff = Some(text);
                            }
                        }
                    }
                    if committed {
                        self.message.clear();
                    }
                }
            }
            Ok(Reply::SameRepository { root, canonical }) => {
                self.observed
                    .insert(job.directory.clone(), (canonical, Some(root), self.now));
            }
            Ok(Reply::RepositoryMissing(root)) => {
                if let Some(root) = root {
                    self.retire_repository(&root);
                }
                if self.directory.as_ref() == Some(&job.directory) {
                    if let Some(repo) = &self.snapshot {
                        self.detach_repository(repo.root.clone());
                    }
                }
                self.observed.insert(
                    job.directory.clone(),
                    (job.directory.clone(), None, self.now),
                );
            }
            Ok(Reply::Diff(text)) => self.diff = Some(Arc::new(text)),
            Err(error) if job.foreground => {
                self.error = Some(error);
                self.completed = false;
            }
            Err(_) => {
                self.observed
                    .entry(job.directory.clone())
                    .or_insert_with(|| (job.directory.clone(), None, self.now))
                    .2 = self.now;
                if let Some(tracked) = self.repositories.get_mut(&job.directory) {
                    tracked.pending = crate::git::refresh::Invalidation::all();
                    tracked.checked = self.now + 3.0;
                }
            }
        }
    }

    fn retire_repository(&mut self, root: &Path) {
        self.repositories.remove(root);
        self.decorations.remove(root);
        self.observed
            .retain(|_, (_, known, _)| known.as_deref() != Some(root));
        if self.snapshot.as_ref().is_some_and(|repo| repo.root == root) {
            self.detach_repository(root.to_owned());
        }
    }

    fn detach_repository(&mut self, root: PathBuf) {
        let draft = (
            std::mem::take(&mut self.message),
            std::mem::take(&mut self.user_name),
            std::mem::take(&mut self.user_email),
        );
        self.drafts.insert(root, draft);
        self.snapshot = None;
        self.selected = None;
        self.diff = None;
        self.diff_open = false;
        self.diff_active = false;
        self.new_branch.clear();
        self.remote_url.clear();
        self.completed = false;
    }

    /// Native events only invalidate paths. Git status remains the source of truth.
    pub fn refresh_if_due(&mut self, executable: &str, ctx: &egui::Context) {
        self.now = ctx.input(|input| input.time);
        self.poll();
        if !self.busy()
            && self.snapshot.is_none()
            && self.directory.is_some()
            && self.open
            && self.now - self.last_refresh >= 3.0
        {
            self.start(Request::Refresh, executable, ctx);
        }
    }

    pub fn observe(&mut self, directories: &[PathBuf], executable: &str, ctx: &egui::Context) {
        self.now = ctx.input(|input| input.time);
        self.poll();
        if self.busy() {
            return;
        }
        for (root, tracked) in &mut self.repositories {
            if let Some(watch) = &tracked.watch {
                let invalidation = watch.take();
                if invalidation.repository {
                    for (canonical, _, checked) in self.observed.values_mut() {
                        if canonical.starts_with(root) {
                            *checked = f64::NEG_INFINITY;
                        }
                    }
                }
                tracked.pending.merge(invalidation);
            } else if self.now - tracked.checked >= 3.0 {
                tracked
                    .pending
                    .merge(crate::git::refresh::Invalidation::all());
            }
        }
        for directory in directories {
            if self
                .observed
                .get(directory)
                .is_none_or(|(_, _, checked)| self.now - checked >= 30.0)
            {
                self.start(Request::Observe(directory.clone()), executable, ctx);
                return;
            }
        }
        if self.now - self.last_refresh < 0.25 {
            return;
        }
        let selected = self
            .repositories
            .iter()
            .filter(|(_, tracked)| {
                !tracked.pending.is_empty() && self.now - tracked.checked >= 0.25
            })
            .min_by(|(_, a), (_, b)| a.checked.total_cmp(&b.checked))
            .map(|(root, _)| root.clone());
        if let Some(root) = selected {
            let tracked = self.repositories.get_mut(&root).unwrap();
            let request = Request::Update(
                tracked.snapshot.clone(),
                std::mem::take(&mut tracked.pending),
            );
            self.start(request, executable, ctx);
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
    }

    pub fn decoration(
        &self,
        path: &std::path::Path,
        directory: bool,
        folder: &std::path::Path,
    ) -> Option<decorations::Decoration> {
        let canonical = self.observed.get(folder).map(|(canonical, _, _)| canonical);
        let translated = canonical.and_then(|canonical| {
            path.strip_prefix(folder)
                .ok()
                .map(|relative| canonical.join(relative))
        });
        self.decorations
            .get(translated.as_deref().unwrap_or(path), directory)
    }

    pub fn changed_file_count(&self) -> usize {
        self.repositories
            .values()
            .map(|tracked| tracked.snapshot.changes.len())
            .sum()
    }

    fn snapshot_for_directory(&self, directory: &Path) -> Option<&Arc<Snapshot>> {
        let (_, root, _) = self.observed.get(directory)?;
        self.repositories
            .get(root.as_ref()?)
            .map(|tracked| &tracked.snapshot)
    }

    pub fn start(&mut self, request: Request, executable: &str, ctx: &egui::Context) {
        if self.foreground_busy() {
            return;
        }
        self.cancel_background();
        let directory = match &request {
            Request::Observe(path) => path.clone(),
            Request::Update(snapshot, _) => snapshot.root.clone(),
            _ => match &self.directory {
                Some(path) => path.clone(),
                None => return,
            },
        };
        // Resolve this once per background job, never once per painted file row.
        let snapshot = self.snapshot.clone();
        let previous_root = self
            .snapshot_for_directory(&directory)
            .map(|repo| repo.root.clone());
        let check_only = matches!(request, Request::Observe(_)) && previous_root.is_some();
        let mutation = matches!(request, Request::Apply(_) | Request::Init);
        let foreground = !matches!(request, Request::Observe(_) | Request::Update(..));
        let selected = if let Request::Update(previous, invalidation) = &request {
            self.selected
                .as_ref()
                .filter(|(change, _)| {
                    self.snapshot
                        .as_ref()
                        .is_some_and(|current| current.root == previous.root)
                        && invalidation.touches(change)
                })
                .cloned()
        } else if matches!(request, Request::Refresh | Request::Apply(_)) {
            self.selected.clone()
        } else {
            None
        };
        let needs_watch = match &request {
            Request::Update(previous, _) => self
                .repositories
                .get(&previous.root)
                .is_none_or(|tracked| tracked.watch.is_none()),
            _ => self
                .observed
                .get(&directory)
                .and_then(|(_, root, _)| root.as_ref())
                .and_then(|root| self.repositories.get(root))
                .is_none_or(|tracked| tracked.watch.is_none()),
        };
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = stop.clone();
        let executable = executable.to_owned();
        let (send, result) = mpsc::sync_channel(1);
        let wake = ctx.clone();
        if foreground && !matches!(request, Request::Refresh) {
            self.error = None;
        }
        if foreground {
            self.completed = mutation;
        }
        self.last_refresh = ctx.input(|input| input.time);
        if let Request::Diff(change, staged) = &request {
            self.selected = Some((change.clone(), *staged));
            self.diff = None;
            self.diff_open = true;
            self.diff_active = true;
        }
        let work_directory = directory.clone();
        std::thread::spawn(move || {
            let git = Git::new(executable, worker_stop);
            let snapshot_reply = |snapshot: Snapshot, committed: bool| {
                let watch = (needs_watch || previous_root.as_ref() != Some(&snapshot.root))
                    .then(|| {
                        let wake = wake.clone();
                        crate::git::refresh::Watch::new(&git, &snapshot.root, move || {
                            wake.request_repaint_after(std::time::Duration::from_millis(250))
                        })
                        .ok()
                    })
                    .flatten();
                let diff = selected.as_ref().and_then(|(change, staged)| {
                    let clean = Change {
                        index: ' ',
                        worktree: ' ',
                        ..change.clone()
                    };
                    let current = snapshot
                        .changes
                        .iter()
                        .find(|current| current.path == change.path)
                        .unwrap_or(&clean);
                    git.diff(&snapshot, current, *staged).ok().map(|text| {
                        (
                            change.path.clone(),
                            *staged,
                            Arc::new(crate::git::diff::Document::parse(text)),
                        )
                    })
                });
                Reply::Snapshot(
                    snapshot,
                    committed,
                    watch,
                    diff,
                    work_directory
                        .canonicalize()
                        .unwrap_or_else(|_| work_directory.clone()),
                )
            };
            let reply = match request {
                Request::Observe(_) if check_only => match git.discover(&work_directory) {
                    Ok(root) if previous_root.as_ref() == Some(&root) => {
                        let canonical = work_directory
                            .canonicalize()
                            .unwrap_or_else(|_| work_directory.clone());
                        Ok(Reply::SameRepository { root, canonical })
                    }
                    Ok(_) => git.inspect(&work_directory)
                        .map(|snapshot| snapshot_reply(snapshot, false)),
                    Err(_) => {
                        let removed = previous_root.filter(|root| {
                            std::fs::symlink_metadata(root.join(".git"))
                                .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
                        });
                        Ok(Reply::RepositoryMissing(removed))
                    }
                },
                Request::Refresh | Request::Observe(_) => git
                    .inspect(&work_directory)
                    .map(|snapshot| snapshot_reply(snapshot, false)),
                Request::Update(previous, invalidation) => git
                    .refresh(&previous, &invalidation)
                    .map(|snapshot| snapshot_reply(snapshot, false)),
                Request::Init => git
                    .init(&work_directory)
                    .map(|snapshot| snapshot_reply(snapshot, false)),
                Request::Diff(change, staged) => snapshot
                    .as_ref()
                    .ok_or_else(|| "No repository selected".to_owned())
                    .and_then(|snapshot| git.diff(snapshot, &change, staged))
                    .map(crate::git::diff::Document::parse)
                    .map(Reply::Diff),
                Request::Apply(action) => snapshot
                    .as_ref()
                    .ok_or_else(|| "No repository selected".to_owned())
                    .and_then(|snapshot| git.apply(snapshot, &action))
                    .map(|snapshot| {
                        snapshot_reply(snapshot, matches!(action, Action::Commit { .. }))
                    }),
            };
            let _ = send.send(reply);
            wake.request_repaint();
        });
        self.job = Some(Job {
            stop,
            result,
            directory,
            mutation,
            foreground,
        });
    }
}

impl App {
    fn active_file_directory(&self) -> Option<&Path> {
        self.buf()?.path.as_deref()?.parent()
    }

    pub(super) fn observe_source_control(&mut self, ctx: &egui::Context) {
        let mut directories = Vec::new();
        if let Some(directory) = self.active_file_directory() {
            directories.push(directory.to_owned());
        }
        for directory in self.folders.iter().chain(&self.source_control.directory) {
            if !directories.contains(directory) {
                directories.push(directory.clone());
            }
        }
        self.source_control
            .observe(&directories, &self.settings.git_executable, ctx);
    }

    pub(crate) fn status_repository(&self) -> Option<Arc<Snapshot>> {
        if !self.settings.git_enabled {
            return None;
        }
        if self.source_control.diff_active {
            return self.source_control.snapshot.clone();
        }
        self.source_control
            .snapshot_for_directory(self.active_file_directory()?)
            .cloned()
    }

    pub(crate) fn show_repository_source_control(&mut self, repo: &Snapshot, ctx: &egui::Context) {
        if self
            .source_control
            .snapshot
            .as_ref()
            .is_none_or(|current| current.root != repo.root)
        {
            self.source_control.select_directory(repo.root.clone());
        }
        self.show_source_control(ctx);
    }

    pub(crate) fn activate_git_diff(&mut self, ctx: &egui::Context) {
        self.source_control.diff_active = true;
        self.sync_settings_panel();
        self.cancel_composition();
        self.dragging = false;
        self.edit_focus = false;
        ctx.memory_mut(|memory| {
            if let Some(focused) = memory.focused() {
                memory.surrender_focus(focused);
            }
        });
        ctx.request_repaint();
    }

    pub(crate) fn close_git_diff(&mut self, ctx: &egui::Context) {
        self.source_control.diff_open = false;
        self.source_control.diff_active = false;
        self.focus_editor(ctx);
        ctx.request_repaint();
    }

    pub(crate) fn show_source_control(&mut self, ctx: &egui::Context) {
        self.close_project_search(ctx);
        self.side_open = true;
        self.source_control.open = true;
        if self.source_control.directory.is_none() {
            if let Some(path) = self
                .folders
                .first()
                .cloned()
                .or_else(|| {
                    self.buf()
                        .and_then(|buffer| buffer.path.as_ref())
                        .and_then(|path| path.parent())
                        .map(PathBuf::from)
                })
                .or_else(|| std::env::current_dir().ok())
            {
                self.source_control.select_directory(path);
            }
        }
        ctx.request_repaint();
    }

    pub(crate) fn git_request(&mut self, request: Request, ctx: &egui::Context) {
        if self.source_control.foreground_busy() || !self.settings.git_enabled {
            return;
        }
        let blocked = match &request {
            Request::Apply(action) => {
                let root = self
                    .source_control
                    .snapshot
                    .as_ref()
                    .map(|snapshot| &snapshot.root);
                self.tabs.iter().any(|tab| {
                    let affected = tab.buf.path.as_ref().is_some_and(|path| {
                        root.is_some_and(|root| path_in_repository(path, root))
                    });
                    affected && (tab.is_saving() || (tab.buf.dirty && action.changes_worktree()))
                })
            }
            _ => false,
        };
        if blocked {
            self.source_control.error = Some(self.locale.text("git-unsaved-blocked").into_owned());
            return;
        }
        if let Request::Apply(action) = &request {
            if action.changes_worktree() && (self.workspace_managed || !ctx.embed_viewports()) {
                self.window_request = Some(super::workspace::WindowRequest::Git(action.clone()));
                ctx.request_repaint_of(egui::ViewportId::ROOT);
                return;
            }
        }
        if matches!(request, Request::Refresh) {
            self.source_control.error = None;
        }
        if matches!(request, Request::Diff(..)) {
            self.activate_git_diff(ctx);
        }
        self.source_control
            .start(request, &self.settings.git_executable, ctx);
    }
}

pub(crate) fn path_in_repository(path: &std::path::Path, root: &std::path::Path) -> bool {
    path.starts_with(root)
        || path.canonicalize().is_ok_and(|path| path.starts_with(root))
        || path
            .parent()
            .and_then(|parent| parent.canonicalize().ok())
            .is_some_and(|parent| parent.starts_with(root))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cmd::Cmd;
    use crate::prefs::Settings;
    use std::fs;
    use std::time::{Duration, Instant};

    fn fixture() -> tempfile::TempDir {
        let directory = tempfile::tempdir().unwrap();
        let git = Git::new("git", Arc::new(AtomicBool::new(false)));
        git.init(directory.path()).unwrap();
        for (key, value) in [
            ("commit.gpgsign", "false"),
            ("core.hooksPath", ".git/axtext-no-hooks"),
        ] {
            assert!(std::process::Command::new("git")
                .current_dir(directory.path())
                .args(["config", key, value])
                .status()
                .unwrap()
                .success());
        }
        fs::write(directory.path().join("notes.txt"), "disk text\n").unwrap();
        directory
    }

    fn wait(state: &mut State) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while state.busy() {
            assert!(Instant::now() < deadline);
            state.poll();
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(state.error.is_none(), "{:?}", state.error);
    }

    fn frame(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) {
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1000.0, 700.0),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                app.process_input(ctx);
                crate::view::paint(app, ui);
            },
        )
        .drop_without_applying_deltas();
    }

    #[test]
    fn status_rediscovers_a_nested_repository_after_its_git_directory_changes() {
        let parent = fixture();
        let nested = parent.path().join("nested");
        fs::create_dir(&nested).unwrap();
        let path = nested.join("notes.txt");
        fs::write(&path, "nested").unwrap();
        let ctx = egui::Context::default();
        let mut app = App::new(Settings::default(), &[path], None, None);
        let observe = |app: &mut App, time| {
            ctx.run_ui(egui::RawInput { time: Some(time), ..Default::default() }, |_| {
                app.observe_source_control(&ctx);
            }).drop_without_applying_deltas();
            wait(&mut app.source_control);
        };
        let parent_root = parent.path().canonicalize().unwrap();
        observe(&mut app, 0.0);
        assert_eq!(app.status_repository().unwrap().root, parent_root);

        assert!(std::process::Command::new("git")
            .current_dir(&nested)
            .args(["init", "--quiet"])
            .status()
            .unwrap()
            .success());
        observe(&mut app, 31.0);
        assert_eq!(app.status_repository().unwrap().root, nested.canonicalize().unwrap());

        fs::rename(nested.join(".git"), parent.path().join("saved-nested-git")).unwrap();
        observe(&mut app, 62.0);
        assert_eq!(app.status_repository().unwrap().root, parent_root);
        assert_eq!(app.source_control.repositories.len(), 1);

        let repository = app.status_repository().unwrap();
        app.show_repository_source_control(&repository, &ctx);
        fs::rename(parent.path().join(".git"), parent.path().join("saved-parent-git")).unwrap();
        observe(&mut app, 93.0);
        assert!(app.status_repository().is_none());
        assert!(app.source_control.snapshot.is_none());
        assert!(app.source_control.repositories.is_empty());
    }

    #[test]
    fn status_tracks_the_active_document_with_an_unrelated_sidebar_repository() {
        let sidebar = fixture();
        let active = fixture();
        let outside = tempfile::tempdir().unwrap();
        let nested = active.path().join("nested");
        fs::create_dir(&nested).unwrap();
        fs::write(nested.join("active.txt"), "active\n").unwrap();
        fs::write(outside.path().join("outside.txt"), "outside\n").unwrap();
        let paths = [
            nested.join("active.txt"),
            outside.path().join("outside.txt"),
            sidebar.path().join("notes.txt"),
        ];
        let ctx = egui::Context::default();
        let mut app = App::new(
            Settings::default(),
            &paths,
            Some(sidebar.path().to_owned()),
            None,
        );
        app.side_open = false;
        app.source_control.select_directory(sidebar.path().to_owned());
        app.source_control.start(Request::Refresh, "git", &ctx);
        wait(&mut app.source_control);
        let sidebar_root = sidebar.path().canonicalize().unwrap();

        app.observe_source_control(&ctx);
        wait(&mut app.source_control);
        let repository = app.status_repository().unwrap();
        assert_eq!(repository.root, active.path().canonicalize().unwrap());
        assert_eq!(repository.changes.len(), 2);
        assert_eq!(app.source_control.snapshot.as_ref().unwrap().root, sidebar_root);
        assert!(!app.side_open);

        app.cur = 1;
        assert!(app.status_repository().is_none());
        app.observe_source_control(&ctx);
        wait(&mut app.source_control);
        assert!(app.status_repository().is_none());

        app.cur = 2;
        assert_eq!(app.status_repository().unwrap().root, sidebar_root);
        app.show_repository_source_control(&repository, &ctx);
        assert!(app.side_open && app.source_control.open);
        assert_eq!(app.source_control.snapshot.as_ref().unwrap().root, repository.root);

        app.cur = 0;
        fs::remove_file(active.path().join("notes.txt")).unwrap();
        app.source_control.start(
            Request::Update(repository, crate::git::refresh::Invalidation::all()),
            "git",
            &ctx,
        );
        wait(&mut app.source_control);
        assert_eq!(app.status_repository().unwrap().changes.len(), 1);
        app.settings.git_enabled = false;
        assert!(app.status_repository().is_none());
    }

    #[test]
    fn sidebar_input_diff_stage_commit_and_repository_drafts_stay_in_their_owners() {
        let directory = fixture();
        let other = fixture();
        let ctx = egui::Context::default();
        let mut app = App::new(
            Settings::default(),
            &[directory.path().join("notes.txt")],
            Some(directory.path().to_owned()),
            None,
        );
        app.pal.apply(&ctx);
        app.run(Cmd::ShowGit, &ctx);
        frame(&mut app, &ctx, vec![]);
        wait(&mut app.source_control);
        frame(&mut app, &ctx, vec![]);
        assert!(app.source_control.open);
        let change = app.source_control.snapshot.as_ref().unwrap().changes[0].clone();
        ctx.memory_mut(|memory| memory.request_focus(field_ids()[0]));
        frame(&mut app, &ctx, vec![egui::Event::Text("GUI commit".into())]);
        assert_eq!(app.source_control.message, "GUI commit");
        assert_eq!(app.buf().unwrap().line_text(0), "disk text");
        app.git_request(Request::Diff(change.clone(), false), &ctx);
        wait(&mut app.source_control);
        frame(
            &mut app,
            &ctx,
            vec![egui::Event::Text("must not edit".into())],
        );
        assert!(app
            .source_control
            .diff
            .as_ref()
            .unwrap()
            .contains("+disk text"));
        assert_eq!(app.buf().unwrap().line_text(0), "disk text");
        assert_eq!(app.source_control.message, "GUI commit");
        assert!(app.source_control.diff_active && !app.file_modal_visible());
        app.close_git_diff(&ctx);
        app.git_request(Request::Apply(Action::Stage(Some(change))), &ctx);
        wait(&mut app.source_control);
        app.git_request(
            Request::Apply(Action::Commit {
                message: app.source_control.message.clone(),
                name: "GUI Test".into(),
                email: "gui@example.invalid".into(),
            }),
            &ctx,
        );
        wait(&mut app.source_control);
        assert!(app.source_control.message.is_empty());
        assert_eq!(
            app.source_control.snapshot.as_ref().unwrap().history[0].summary,
            "GUI commit"
        );
        app.source_control.message = "first repo draft".into();
        app.source_control.user_name = "First Identity".into();
        app.source_control.select_directory(other.path().to_owned());
        assert!(app.source_control.snapshot.is_none());
        assert!(app.source_control.user_name.is_empty());
        assert!(app.source_control.message.is_empty());
        app.git_request(Request::Refresh, &ctx);
        app.source_control
            .select_directory(directory.path().to_owned());
        assert_eq!(app.source_control.directory.as_deref(), Some(other.path()));
        wait(&mut app.source_control);
        assert_eq!(
            app.source_control.snapshot.as_ref().unwrap().root,
            other.path().canonicalize().unwrap()
        );
        app.source_control
            .select_directory(directory.path().to_owned());
        assert_eq!(app.source_control.message, "first repo draft");
        assert_eq!(app.source_control.user_name, "First Identity");
    }

    #[test]
    fn unsaved_documents_block_worktree_operations_and_missing_git_is_reported() {
        let directory = fixture();
        let ctx = egui::Context::default();
        let mut app = App::new(
            Settings::default(),
            &[directory.path().join("notes.txt")],
            None,
            None,
        );
        app.source_control
            .select_directory(directory.path().to_owned());
        app.git_request(Request::Refresh, &ctx);
        wait(&mut app.source_control);
        app.tabs[0].buf.insert("memory edit ", 0.0);
        app.git_request(Request::Apply(Action::SwitchBranch("other".into())), &ctx);
        assert!(!app.source_control.busy());
        assert!(app.source_control.error.is_some());
        assert_eq!(app.buf().unwrap().line_text(0), "memory edit disk text");
        assert_eq!(
            fs::read_to_string(directory.path().join("notes.txt")).unwrap(),
            "disk text\n"
        );
        let mut state = State::default();
        state.select_directory(directory.path().to_owned());
        state.start(Request::Refresh, "/missing/axtext-git", &ctx);
        let deadline = Instant::now() + Duration::from_secs(3);
        while state.busy() {
            assert!(Instant::now() < deadline);
            state.poll();
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(state.error.is_some());
        assert!(state.snapshot.is_none());
    }

    #[test]
    fn activity_switches_panels_and_diff_tabs_never_edit_or_close_the_document() {
        let directory = fixture();
        let ctx = egui::Context::default();
        let mut app = App::new(
            Settings::default(),
            &[directory.path().join("notes.txt")],
            Some(directory.path().to_owned()),
            None,
        );
        app.pal.apply(&ctx);
        app.run(Cmd::ShowGit, &ctx);
        frame(&mut app, &ctx, vec![]);
        wait(&mut app.source_control);
        frame(&mut app, &ctx, vec![]);
        fn click_activity(app: &mut App, ctx: &egui::Context, icon: u8) {
            let pos = ctx
                .read_response(egui::Id::unique("axtext.activity").with(icon))
                .unwrap()
                .rect
                .center();
            for pressed in [true, false] {
                frame(
                    app,
                    ctx,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
        }
        click_activity(&mut app, &ctx, 2);
        assert!(!app.side_open);
        frame(
            &mut app,
            &ctx,
            vec![egui::Event::Key {
                key: egui::Key::G,
                physical_key: None,
                pressed: true,
                modifiers: egui::Modifiers {
                    ctrl: true,
                    shift: true,
                    command: !cfg!(target_os = "macos"),
                    ..Default::default()
                },
                repeat: false,
            }],
        );
        assert!(app.side_open && app.source_control.open);
        click_activity(&mut app, &ctx, 0);
        assert!(app.side_open && !app.source_control.open);
        click_activity(&mut app, &ctx, 2);
        assert!(app.side_open && app.source_control.open);
        let change = app.source_control.snapshot.as_ref().unwrap().changes[0].clone();
        app.git_request(Request::Diff(change, false), &ctx);
        wait(&mut app.source_control);
        frame(&mut app, &ctx, vec![]);
        let original_tab = app.tabs[0].id;
        assert!(app.source_control.diff_active);
        assert!(ctx
            .read_response(egui::Id::unique("axtext.tabs").with(("tab", DIFF_TAB)))
            .is_some());
        frame(
            &mut app,
            &ctx,
            vec![
                egui::Event::Text("hidden edit".into()),
                egui::Event::Paste("hidden paste".into()),
                egui::Event::Key {
                    key: egui::Key::Backspace,
                    physical_key: None,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                    repeat: false,
                },
            ],
        );
        assert_eq!(app.buf().unwrap().line_text(0), "disk text");
        assert!(!app.buf().unwrap().dirty);
        app.run(Cmd::Close, &ctx);
        assert_eq!(app.tabs[0].id, original_tab);
        assert!(!app.source_control.diff_open && !app.source_control.diff_active);
        app.source_control.diff_open = true;
        app.activate_git_diff(&ctx);
        app.run(Cmd::New, &ctx);
        assert_eq!(app.tabs.len(), 2);
        assert!(!app.source_control.diff_active && app.source_control.diff_open);
        app.run(Cmd::CloseAll, &ctx);
        assert!(app.tabs.is_empty() && !app.source_control.diff_open);
        app.source_control.diff_open = true;
        app.activate_git_diff(&ctx);
        frame(&mut app, &ctx, vec![]);
        app.run(Cmd::Close, &ctx);
        assert!(app.tabs.is_empty() && !app.source_control.diff_open);
    }
    #[test]
    fn background_updates_preserve_repository_ownership_and_only_replace_the_affected_diff() {
        let directory = fixture();
        let other = fixture();
        let ctx = egui::Context::default();
        let mut state = State::default();
        state.select_directory(directory.path().to_owned());
        state.start(Request::Refresh, "git", &ctx);
        wait(&mut state);
        let first = state.snapshot.clone().unwrap();
        let change = first.changes[0].clone();
        state.start(Request::Diff(change.clone(), false), "git", &ctx);
        wait(&mut state);
        let diff = state.diff.clone().unwrap();
        state.message = "keep this draft".into();
        state.start(Request::Observe(other.path().to_owned()), "git", &ctx);
        assert!(!state.foreground_busy());
        wait(&mut state);
        let other_root = other.path().canonicalize().unwrap();
        let second = state.repositories[&other_root].snapshot.clone();
        fs::write(other.path().join("notes.txt"), "other repository changed\n").unwrap();
        state.start(
            Request::Update(
                second,
                crate::git::refresh::Invalidation {
                    paths: [PathBuf::from("notes.txt")].into(),
                    ..Default::default()
                },
            ),
            "git",
            &ctx,
        );
        wait(&mut state);
        assert_eq!(state.snapshot.as_ref().unwrap().root, first.root);
        assert!(Arc::ptr_eq(&diff, state.diff.as_ref().unwrap()));
        fs::write(directory.path().join("notes.txt"), "new disk contents\n").unwrap();
        state.start(
            Request::Update(
                first,
                crate::git::refresh::Invalidation {
                    paths: [PathBuf::from("notes.txt")].into(),
                    ..Default::default()
                },
            ),
            "git",
            &ctx,
        );
        wait(&mut state);
        assert!(state.diff.as_ref().unwrap().contains("+new disk contents"));
        assert!(!Arc::ptr_eq(&diff, state.diff.as_ref().unwrap()));
        assert_eq!(state.message, "keep this draft");
        assert!(state.diff_active && state.diff_open);
        assert!(state
            .decoration(&other.path().join("notes.txt"), false, other.path())
            .is_some());
    }
}
