use super::*;
use crate::buffer::{Buffer, Pt, Region};
use crate::cmd::Cmd;
use crate::prefs::Settings;
use std::fs;
use std::time::{Duration, Instant};

fn workspace(path: &std::path::Path) -> Workspace {
    let (store, saved) = WorkspaceStore::open(path.join("session.json")).unwrap();
    let root = App::new(Settings::default(), &[], None, None);
    Workspace::new(root, Some(store), saved, true)
}

fn finish_checkpoint(app: &mut Workspace) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !app.checkpoint().unwrap() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn saving_settings_updates_every_window_without_replacing_documents() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("Preferences.json");
    let ctx = Context::default();
    let mut root = App::new(Settings::default(), &[], None, None);
    root.preferences_path = Some(path);
    let mut other = root.fork();
    other.tabs[0].buf.insert("unsaved document", 0.0);
    let document = directory.path().join("project.txt");
    fs::write(&document, "  indentation\n").unwrap();
    fs::write(
        directory.path().join(".editorconfig"),
        "root = true\n[*]\nindent_style = space\nindent_size = 3\ntab_width = 3\n",
    )
    .unwrap();
    other.tabs.push(Tab::new(Buffer::from_file(&document, &other.settings).unwrap()));
    let version = other.tabs[0].document_version();
    let selection = other.tabs[0].buf.regions().to_vec();
    other.side_open = true;
    let mut app = Workspace::new(root, None, None, false);
    app.children.push(Child {
        id: 1,
        builder: viewport(&other),
        editor: Arc::new(Mutex::new(other)),
    });

    app.root.run(Cmd::OpenSettings, &ctx);
    let draft = &mut app.root.tabs[app.root.cur].buf;
    draft.select_all();
    draft.insert(
        r#"{"word_wrap":"off","theme":"light","font_size":19,"tab_size":8,
        "interface_language":"zh-CN","auto_close_brackets":false,
        "key_bindings":{"F8":"cmd-duplicate-line"}}"#,
        1.0,
    );
    app.root.run(Cmd::Save, &ctx);
    assert!(app.root.preferences_saved);
    app.refresh_preferences(&ctx, Instant::now());

    app.for_editors(|_, editor| {
        assert!(!editor.settings.wrap_enabled());
        assert_eq!(editor.pal.appearance, crate::theme::Scheme::Light);
        assert_eq!(editor.settings.font_size, 19.0);
        assert!(editor.metrics_dirty);
        assert_eq!(editor.tabs[0].buf.tab_size, 8);
        assert!(!editor.settings.auto_close_brackets);
        assert_eq!(editor.locale, crate::i18n::Locale::SimplifiedChinese);
        assert_eq!(
            editor.settings.key_bindings.command(egui::Key::F8, Default::default(), true),
            Some(&Cmd::DuplicateLine)
        );
    });
    let mut other = app.children[0].editor.lock().unwrap();
    let tab = &other.tabs[0];
    assert!(other.side_open);
    assert_eq!(tab.document_version(), version);
    assert_eq!(tab.buf.regions(), selection);
    assert_eq!(tab.buf.line_text(0), "unsaved document");
    assert!(tab.buf.dirty);
    let project = &mut other.tabs[1].buf;
    assert_eq!(project.tab_size, 3);
    project.insert_tab(1.0);
    assert_eq!(project.line_text(0), "     indentation");
}

#[test]
fn external_preferences_preserve_the_last_valid_settings_and_dirty_draft() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("Preferences.json");
    let ctx = Context::default();
    let initial = r#"{"word_wrap":"off"}"#;
    fs::write(&path, initial).unwrap();
    let start = std::env::current_dir().unwrap();
    let settings = Settings::reload_user_preferences(&start, &path).unwrap();
    let inherited_font = settings.font_size;
    let mut root = App::new(settings, &[], None, None);
    root.preferences_path = Some(path.clone());
    let mut app = Workspace::new(root, None, None, false);
    app.root.run(Cmd::OpenSettings, &ctx);
    let index = app.root.cur;
    let now = Instant::now();

    for (seconds, invalid) in [r#"{"font_size":20,"show_rulers":"invalid"}"#, r#"{"font_size":1e300}"#]
        .into_iter()
        .enumerate()
    {
        fs::write(&path, invalid).unwrap();
        app.refresh_preferences(&ctx, now + Duration::from_secs(seconds as u64));
        assert!(!app.root.settings.wrap_enabled());
        assert_eq!(app.root.settings.font_size, inherited_font);
        assert_eq!(app.root.tabs[index].buf.line_text(0), initial);
    }

    let external = r#"{"font_size":20}"#;
    fs::write(&path, external).unwrap();
    app.refresh_preferences(&ctx, now + Duration::from_secs(2));
    assert_eq!(app.root.settings.font_size, 20.0);
    assert_eq!(app.root.tabs[index].buf.line_text(0), external);
    assert!(app.root.settings.wrap_enabled());

    app.root.tabs[index].buf.select_all();
    let local = r#"{"font_size":22}"#;
    app.root.tabs[index].buf.insert(local, 0.0);
    fs::remove_file(&path).unwrap();
    app.refresh_preferences(&ctx, now + Duration::from_secs(3));
    assert_eq!(app.root.settings.font_size, inherited_font);
    assert_eq!(app.root.tabs[index].buf.line_text(0), local);
    assert!(app.root.tabs[index].buf.dirty);
    assert!(app.root.tabs[index].external_change);
    assert!(!app.root.save_settings(&ctx));
    assert!(!path.exists());
}

#[test]
fn broken_session_and_bad_draft_preserve_valid_drafts_and_original_data() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path();
    let mut app = workspace(path);
    app.root.tabs[0].buf.insert("keep this", 0.0);
    finish_checkpoint(&mut app);
    drop(app);
    fs::write(path.join("session.json"), "{invalid").unwrap();
    fs::write(path.join("recovery/broken.lock"), "").unwrap();
    fs::write(path.join("recovery/broken.json"), "{").unwrap();
    let mut app = workspace(path);
    assert_eq!(app.root.tabs[0].buf.line_text(0), "keep this");
    assert!(app.root.tabs[0].buf.dirty);
    assert!(!app.root.status.is_empty());
    app.commit(None, &BTreeSet::new()).unwrap();
    let backup = fs::read_dir(path).unwrap().flatten()
        .find(|entry| entry.file_name().to_string_lossy().starts_with("session-backup-"))
        .unwrap();
    assert_eq!(fs::read_to_string(backup.path()).unwrap(), "{invalid");
    assert!(path.join("recovery/broken.json").exists());
}

#[test]
fn file_arguments_keep_requested_order_and_recover_matching_and_unnamed_tabs() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path();
    let files = [path.join("a.txt"), path.join("b.txt")];
    for file in &files {
        fs::write(file, "disk").unwrap();
    }
    let mut app = workspace(path);
    app.root.tabs[0].buf.insert("unnamed", 0.0);
    app.root.open_path(&files[1], &Context::default());
    app.root.tabs[1].buf.insert("edited ", 0.0);
    finish_checkpoint(&mut app);
    drop(app);
    let (store, saved) = WorkspaceStore::open(path.join("session.json")).unwrap();
    let root = App::new(Settings::default(), &files, None, None);
    let mut app = Workspace::new(root, Some(store), saved, false);
    let ctx = Context::default();
    app.root.start_restored_loads(&ctx);
    wait_for_loads(&mut app.root, &ctx);
    assert_eq!(app.root.tabs.len(), 3);
    assert_eq!(app.root.tabs[0].buf.line_text(0), "disk");
    assert_eq!(app.root.tabs[1].buf.line_text(0), "edited disk");
    assert_eq!(app.root.tabs[2].buf.line_text(0), "unnamed");
    assert_eq!(fs::read_to_string(&files[1]).unwrap(), "disk");
}

#[test]
fn periodic_drafts_report_write_failure_and_retry_the_latest_text() {
    let directory = tempfile::tempdir().unwrap();
    let mut app = workspace(directory.path());
    app.root.tabs[0].buf.insert("old", 0.0);
    finish_checkpoint(&mut app);
    let id = app.root.tabs[0].draft_id().unwrap();
    let path = directory.path().join(format!("recovery/{id}.json"));
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    app.root.tabs[0].buf.insert(" plus", 1000.0);
    app.autosave(2.0);
    assert!(app.checkpoint_pending);
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.checkpoint_pending {
        assert!(Instant::now() < deadline);
        app.autosave(2.1);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(!app.root.status.is_empty());
    assert!(app.root.tabs[0].buf.dirty);
    fs::remove_dir(path).unwrap();
    app.root.tabs[0].buf.insert(" latest", 2000.0);
    app.autosave(4.0);
    assert!(app.checkpoint_pending);
    finish_checkpoint(&mut app);
    drop(app);
    assert_eq!(workspace(directory.path()).root.tabs[0].buf.line_text(0), "old plus latest");
}

#[test]
fn first_launch_opens_a_blank_untitled_document() {
    let directory = tempfile::tempdir().unwrap();
    let app = workspace(directory.path());
    let [tab] = &app.root.tabs[..] else {
        panic!("first launch should open one document");
    };
    assert!(tab.buf.is_empty_file());
    assert!(tab.buf.path.is_none());
    assert!(!tab.buf.dirty);
    assert_eq!(tab.buf.head(), Pt::default());
}

#[test]
fn branch_switch_checks_unsaved_documents_in_other_windows() {
    use crate::git::{Action, Git};
    use crate::ui::source_control::Request;
    use std::sync::atomic::AtomicBool;
    let directory = tempfile::tempdir().unwrap();
    let git = Git::new("git", Arc::new(AtomicBool::new(false)));
    git.init(directory.path()).unwrap();
    let path = directory.path().join("notes.txt");
    fs::write(&path, "disk").unwrap();
    let ctx = Context::default();
    ctx.set_embed_viewports(false);
    let mut app = workspace(&directory.path().join("session"));
    app.root.open_path(&path, &ctx);
    app.root.run(Cmd::MoveToNewWindow, &ctx);
    app.dispatch_requests(&ctx);
    {
        let mut child = app.children[0].editor.lock().unwrap();
        child.tabs[0].buf.insert("unsaved ", 0.0);
    }
    app.root.source_control.snapshot = Some(Arc::new(git.inspect(directory.path()).unwrap()));
    app.root
        .source_control
        .select_directory(directory.path().to_owned());
    app.root.source_control.snapshot = Some(Arc::new(git.inspect(directory.path()).unwrap()));
    app.root
        .git_request(Request::Apply(Action::SwitchBranch("other".into())), &ctx);
    app.dispatch_requests(&ctx);
    assert!(!app.root.source_control.busy());
    assert!(app.root.source_control.error.is_some());
    let child = app.children[0].editor.lock().unwrap();
    assert_eq!(child.tabs[0].buf.line_text(0), "unsaved disk");
    assert_eq!(fs::read_to_string(path).unwrap(), "disk");
}

#[test]
fn empty_windows_restore_without_placeholder_tabs_or_discarded_drafts() {
    let directory = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    ctx.set_embed_viewports(false);
    let mut app = workspace(directory.path());
    app.root.run(Cmd::CloseAll, &ctx);
    assert!(app.root.tabs.is_empty());
    app.root.open_path(directory.path(), &ctx);
    app.root.run(Cmd::New, &ctx);
    app.root.tabs[0].buf.insert("draft", 0.0);
    let moved = app.root.tabs[0].id;
    app.move_tab(app.root_id, moved, &ctx);
    assert!(app.root.tabs.is_empty());
    assert!(app.root.split.is_none());
    finish_checkpoint(&mut app);
    {
        let mut child = app.children[0].editor.lock().unwrap();
        child.run(Cmd::CloseAll, &ctx);
        child.finish_close(true, &ctx);
        assert!(child.tabs.is_empty());
    }
    app.commit(None, &BTreeSet::new()).unwrap();
    let snapshot = app.committed.as_ref().unwrap();
    assert_eq!(snapshot.windows.len(), 2);
    assert!(snapshot
        .windows
        .iter()
        .all(|window| window.tabs.is_empty() && window.active_tab.is_none()));
    drop(app);
    let mut restored = workspace(directory.path());
    assert!(restored.root.tabs.is_empty());
    assert_eq!(restored.root.folders, [directory.path()]);
    assert_eq!(restored.children.len(), 1);
    assert!(restored.children[0].editor.lock().unwrap().tabs.is_empty());
    assert!(crate::session::recover(&directory.path().join("recovery")).is_empty());
    restored.root.preferences_path = Some(directory.path().join("Preferences.json"));
    restored.root.run(Cmd::OpenSettings, &ctx);
    let empty = restored.root.snapshot(restored.root_id, &BTreeSet::new());
    assert!(empty.tabs.is_empty());
    assert!(empty.active_tab.is_none());
    restored.root.run(Cmd::Close, &ctx);
    assert!(restored.root.tabs.is_empty());
    restored.root.run(Cmd::New, &ctx);
    assert_eq!(restored.root.tabs.len(), 1);
    restored.root.run(Cmd::Close, &ctx);
    restored.quit = Some(Quit::Waiting);
    restored.progress_quit(&ctx);
    assert!(restored.root.exit_approved);
}

#[test]
fn dragging_a_tab_outside_the_bar_detaches_the_original_buffer() {
    use egui::{Event, Id, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2};
    let directory = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    ctx.set_embed_viewports(false);
    let mut app = workspace(directory.path());
    app.root.pal.apply(&ctx);
    app.root.tabs = vec![Tab::new(Buffer::untitled(&app.root.settings))];
    app.root.tabs[0].buf.insert("unsaved", 0.0);
    let id = app.root.tabs[0].id;
    let mut frame = |events| {
        let mut tab = Rect::NOTHING;
        let output = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 500.0))),
                events,
                ..Default::default()
            },
            |ui| {
                crate::view::paint(&mut app.root, ui);
                tab = ctx
                    .read_response(Id::unique("axtext.tabs").with(("tab", id)))
                    .unwrap()
                    .rect;
            },
        );
        assert!(!output.viewport_output[&ViewportId::ROOT]
            .commands
            .contains(&ViewportCommand::StartDrag));
        output.drop_without_applying_deltas();
        tab
    };
    let start = frame(vec![]).center();
    let end = start + Vec2::new(0.0, 100.0);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    frame(vec![Event::PointerMoved(start), button(start, true)]);
    frame(vec![Event::PointerMoved(end)]);
    frame(vec![button(end, false)]);
    assert!(matches!(app.root.window_request, Some(WindowRequest::Move(tab)) if tab == id));
    app.dispatch_requests(&ctx);
    assert_eq!(app.children.len(), 1);
    let mut child = app.children[0].editor.lock().unwrap();
    assert_eq!(child.tabs[0].id, id);
    assert_eq!(child.tabs[0].buf.line_text(0), "unsaved");
    child.run(Cmd::Undo, &ctx);
    assert!(child.tabs[0].buf.is_empty_file());
}

#[test]
fn renaming_a_sidebar_folder_updates_both_windows_and_recovery_paths() {
    use crate::ui::file_actions::{FileAction, Target};
    let directory = tempfile::tempdir().unwrap();
    let original = directory.path().join("original");
    let renamed = directory.path().join("renamed");
    let path = original.join("notes.txt");
    fs::create_dir(&original).unwrap();
    fs::write(&path, "disk").unwrap();
    let ctx = Context::default();
    ctx.set_embed_viewports(false);
    let mut app = workspace(directory.path());
    app.root.open_path(&original, &ctx);
    app.root.open_path(&path, &ctx);
    let moved = app.root.tabs[app.root.cur].id;
    app.root.run(Cmd::MoveToNewWindow, &ctx);
    app.dispatch_requests(&ctx);
    {
        let mut child = app.children[0].editor.lock().unwrap();
        child.tabs[0].buf.insert("edited ", 0.0);
    }
    app.root.open_path(&path, &ctx);
    finish_checkpoint(&mut app);
    app.root.file_actions.selected = Some(Target {
        path: original.clone(), root: Some(original.clone()),
    });
    app.root.run(Cmd::FileAction(FileAction::Rename), &ctx);
    app.root.file_actions.pending.as_mut().unwrap().name = "renamed".into();
    app.root.submit_file_operation(&ctx);
    app.dispatch_requests(&ctx);
    let new_path = renamed.join("notes.txt");
    assert!(!original.exists());
    assert_eq!(app.root.folders, [renamed.clone()]);
    assert_eq!(app.root.buf().unwrap().path.as_ref(), Some(&new_path));
    {
        let child = app.children[0].editor.lock().unwrap();
        assert_eq!(child.tabs[0].id, moved);
        assert_eq!(child.tabs[0].buf.path.as_ref(), Some(&new_path));
        assert_eq!(child.tabs[0].buf.line_text(0), "edited disk");
        assert_eq!(child.folders, [renamed]);
    }
    app.commit(None, &BTreeSet::new()).unwrap();
    drop(app);
    let app = workspace(directory.path());
    let child = app.children[0].editor.lock().unwrap();
    assert_eq!(child.tabs[0].buf.path.as_ref(), Some(&new_path));
    assert_eq!(child.tabs[0].buf.line_text(0), "edited disk");
}

fn wait_for_loads(app: &mut App, ctx: &Context) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.is_loading() {
        assert!(Instant::now() < deadline);
        app.finish_loads(ctx);
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn dropped_files_and_folders_open_in_the_receiving_window() {
    use eframe::App as _;
    use egui::{DroppedFile, DroppedFileHandle, RawInput};
    use std::path::{Path, PathBuf};

    #[derive(Debug)]
    struct NativeDrop(PathBuf);

    impl DroppedFile for NativeDrop {
        fn path(&self) -> &Path {
            &self.0
        }

        fn bytes(&self) -> Result<Vec<u8>, String> {
            panic!("native drops should open by path")
        }
    }

    let directory = tempfile::tempdir().unwrap();
    let first = directory.path().join("first.txt");
    let second = directory.path().join("second.txt");
    let other_folder = directory.path().join("other");
    fs::write(&first, "first").unwrap();
    fs::write(&second, "second").unwrap();
    fs::create_dir(&other_folder).unwrap();
    let ctx = Context::default();
    ctx.set_embed_viewports(false);
    let mut app = workspace(directory.path());
    let existing = Path::new("Cargo.toml");
    app.root.open_path(existing, &ctx);
    let existing_tab = app.root.tabs[app.root.cur].id;
    app.root.run(Cmd::MoveToNewWindow, &ctx);
    app.dispatch_requests(&ctx);
    let child = &app.children[0];
    let viewport = child_viewport(child.id);

    let mut frame = eframe::Frame::_new_kittest();
    let output = ctx.run_ui(RawInput::default(), |ui| app.ui(ui, &mut frame));
    let draw_child = output.viewport_output[&viewport]
        .viewport_ui_cb
        .clone()
        .unwrap();
    output.drop_without_applying_deltas();

    let mut input = RawInput {
        viewport_id: viewport,
        dropped_files: [
            first.clone(),
            second.clone(),
            directory.path().to_path_buf(),
            other_folder.clone(),
            std::path::absolute(existing).unwrap(),
        ]
        .into_iter()
        .map(|path| Arc::new(NativeDrop(path)) as DroppedFileHandle)
        .collect(),
        ..RawInput::default()
    };
    input.viewports.entry(viewport).or_default().parent = Some(ViewportId::ROOT);
    ctx.run_ui(input, |ui| draw_child(ui))
        .drop_without_applying_deltas();

    assert_eq!(app.root.tabs.len(), 1);
    assert!(app.root.tabs[0].buf.path.is_none());
    assert!(app.root.folders.is_empty());
    let child = app.children[0].editor.lock().unwrap();
    assert_eq!(child.tabs.len(), 3);
    assert_eq!(child.tabs[child.cur].id, existing_tab);
    assert_eq!(child.tabs[1].buf.path.as_ref(), Some(&first));
    assert_eq!(child.tabs[2].buf.path.as_ref(), Some(&second));
    assert_eq!(child.folders, [directory.path().to_path_buf(), other_folder]);
    assert!(child.side_open);
}

#[test]
fn sidebar_roots_are_independent_and_restore_in_order() {
    let directory = tempfile::tempdir().unwrap();
    let parent = directory.path().join("parent");
    let child = parent.join("child");
    let file = child.join("example.txt");
    fs::create_dir_all(&child).unwrap();
    fs::write(&file, "example").unwrap();
    let ctx = Context::default();
    let mut app = workspace(directory.path());
    app.root.run(Cmd::OpenFolder(Some(parent.clone())), &ctx);
    app.root.run(Cmd::OpenFolder(Some(child.clone())), &ctx);
    app.root.open_path(&parent.join("."), &ctx);
    assert_eq!(app.root.folders, [parent.clone(), child.clone()]);

    app.root.side_click(1, &ctx);
    assert_eq!(app.root.side_rows.iter().filter(|row| row.path == file).count(), 2);
    app.root.side_click(0, &ctx);
    assert!(!app.root.side_rows[0].open);
    assert!(app.root.side_rows[1].open);
    assert!(app.root.file_items().iter().any(|item| item.detail == "child/example.txt"));
    app.root.side_click(2, &ctx);
    let tab = app.root.tabs[app.root.cur].id;
    assert_eq!(app.root.buf().unwrap().path.as_ref(), Some(&file));

    app.commit(None, &BTreeSet::new()).unwrap();
    drop(app);
    let mut app = workspace(directory.path());
    assert_eq!(app.root.folders, [parent, child.clone()]);
    app.root.remove_sidebar_folder(0, &ctx);
    assert_eq!(app.root.folders, [child]);
    assert_eq!(app.root.tabs[app.root.cur].id, tab);
    assert!(file.is_file());
}

#[test]
fn sidebar_restores_a_single_folder_from_a_version_one_workspace() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(
        directory.path().join("session.json"),
        serde_json::to_vec(&serde_json::json!({
            "version": 1,
            "windows": [{"id": 0, "maximized": false, "folder": directory.path(), "tabs": []}],
            "active_window": 0,
            "ignored_drafts": []
        })).unwrap(),
    ).unwrap();
    let app = workspace(directory.path());
    assert_eq!(app.root.folders, [directory.path()]);
    assert!(app.root.side_rows[0].open);
}

#[test]
fn workspace_restores_document_split_while_settings_is_open() {
    let directory = tempfile::tempdir().unwrap();
    let first = directory.path().join("first.txt");
    let second = directory.path().join("second.txt");
    fs::write(&first, "first").unwrap();
    fs::write(&second, "second").unwrap();
    let ctx = Context::default();
    let mut app = workspace(directory.path());
    app.root.open_path(&first, &ctx);
    app.root.open_path(&second, &ctx);
    app.root.run(Cmd::SplitDown, &ctx);
    let split = app.root.split.as_mut().unwrap();
    split.fraction = 0.6;
    let documents = split.tabs;
    let active = split.active;
    app.root.preferences_path = Some(directory.path().join("Preferences.json"));
    app.root.run(Cmd::OpenSettings, &ctx);
    assert!(app.root.settings_active());
    app.commit(None, &BTreeSet::new()).unwrap();
    drop(app);

    let restored = workspace(directory.path());
    assert!(restored.root.settings_page.is_none());
    let split = restored.root.split.as_ref().unwrap();
    assert_eq!(split.direction, crate::ui::split::Direction::Down);
    assert_eq!(split.fraction, 0.6);
    assert_eq!(split.tabs, documents);
    assert_eq!(split.active, active);
    assert!(restored.root.tabs.iter().all(|tab| {
        tab.buf.path.as_ref().is_none_or(|path| path == &first || path == &second)
    }));
}

#[test]
fn moving_settings_to_another_window_preserves_the_draft() {
    let directory = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    ctx.set_embed_viewports(false);
    let mut app = workspace(directory.path());
    let preferences = directory.path().join("Preferences.json");
    fs::write(&preferences, "{}").unwrap();
    app.root.preferences_path = Some(preferences.clone());
    let document = app.root.active_tab_id();
    app.root.run(Cmd::OpenSettings, &ctx);
    let settings = app.root.active_tab_id();
    app.root.tabs[app.root.cur].buf.insert(" ", 0.0);

    app.root.run(Cmd::MoveToNewWindow, &ctx);
    app.dispatch_requests(&ctx);
    assert_eq!(app.root.active_tab_id(), document);
    assert!(app.root.settings_page.is_none());
    let mut editor = app.children[0].editor.lock().unwrap();
    assert_eq!(editor.active_tab_id(), settings);
    assert_eq!(editor.visible_tabs().count(), 1);
    assert!(editor.settings_dirty());
    editor.run(Cmd::Save, &ctx);
    assert_eq!(fs::read_to_string(preferences).unwrap(), " {}");
}

#[test]
fn moving_an_untitled_tab_preserves_undo_and_restores_both_windows() {
    let directory = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    ctx.set_embed_viewports(false);
    let mut app = workspace(directory.path());
    app.root.tabs = vec![Tab::new(Buffer::untitled(&app.root.settings))];
    let root_id = app.root.tabs[0].id;
    app.root.tabs[0].buf.insert("first draft", 0.0);
    app.root.run(Cmd::New, &ctx);
    let moved_id = app.root.tabs[1].id;
    app.root.tabs[1].buf.insert("second draft", 0.0);
    app.root.run(Cmd::MoveToNewWindow, &ctx);
    app.dispatch_requests(&ctx);
    assert_eq!(app.root.tabs[0].id, root_id);
    assert_eq!(app.children.len(), 1);
    {
        let mut child = app.children[0].editor.lock().unwrap();
        assert_eq!(child.tabs[0].id, moved_id);
        child.run(Cmd::Undo, &ctx);
        assert!(child.tabs[0].buf.is_empty_file());
        child.tabs[0].buf.insert("unsaved after move", 1000.0);
        child.tabs[0].buf.set_regions(vec![
            Region::sel(Pt::new(0, 4), Pt::new(0, 0)),
            Region::caret(Pt::new(0, 7)),
        ]);
        child.tabs[0].buf.scroll_x = 3.0;
        child.tabs[0].buf.scroll_y = 5.0;
        child.side_open = true;
        child.side_width = 230.0;
    }
    app.quit = Some(Quit::Waiting);
    app.progress_quit(&ctx);
    assert!(!app.root.exit_approved);
    let deadline = Instant::now() + Duration::from_secs(5);
    while !app.root.exit_approved {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
        app.progress_quit(&ctx);
    }
    drop(app);

    let app = workspace(directory.path());
    assert_eq!(app.root.tabs.len(), 1);
    assert_eq!(app.root.tabs[0].id, root_id);
    assert_eq!(app.root.tabs[0].buf.line_text(0), "first draft");
    let child = app.children[0].editor.lock().unwrap();
    assert_eq!(child.tabs[0].id, moved_id);
    let buffer = &child.tabs[0].buf;
    assert!(buffer.dirty);
    assert_eq!(buffer.line_text(0), "unsaved after move");
    assert_eq!(
        buffer.regions(),
        [
            Region::sel(Pt::new(0, 4), Pt::new(0, 0)),
            Region::caret(Pt::new(0, 7)),
        ]
    );
    assert_eq!([buffer.scroll_x, buffer.scroll_y], [3.0, 5.0]);
    assert!(child.side_open);
    assert_eq!(child.side_width, 230.0);
}

#[test]
fn legacy_workspace_reserves_slots_for_background_loads() {
    let directory = tempfile::tempdir().unwrap();
    let slow = directory.path().join("slow.txt");
    let fast = directory.path().join("fast.txt");
    let mut large = fs::File::create(&slow).unwrap();
    use std::io::Write;
    large.write_all(b"background document\n").unwrap();
    large
        .set_len(crate::loading::BACKGROUND_OPEN_BYTES)
        .unwrap();
    fs::write(&fast, "second document").unwrap();
    fs::write(
        directory.path().join("session.json"),
        serde_json::to_vec(&serde_json::json!({
            "folders": [directory.path()],
            "files": [&slow, &fast],
            "settings": null
        }))
        .unwrap(),
    )
    .unwrap();

    let mut app = workspace(directory.path());
    assert_eq!(app.root.tabs.len(), 2);
    assert_eq!(app.root.tabs[0].buf.path.as_ref(), Some(&slow));
    assert!(app.root.tabs[0].is_read_only());
    assert_eq!(app.root.tabs[1].buf.line_text(0), "second document");
    app.root.cur = 1;
    let ctx = Context::default();
    app.root.start_restored_loads(&ctx);
    wait_for_loads(&mut app.root, &ctx);
    assert_eq!(app.root.tabs[0].buf.line_text(0), "background document");
    assert_eq!(app.root.tabs[0].buf.path.as_ref(), Some(&slow));
    assert_eq!(app.root.cur, 1);
    assert!(app.root.tabs[0].pending_view.is_none());
}

#[test]
fn hot_exit_waits_for_the_latest_revision_and_preserves_edits_on_failure() {
    let directory = tempfile::tempdir().unwrap();
    let mut app = workspace(directory.path());
    let ctx = Context::default();
    app.root.tabs = vec![Tab::new(Buffer::untitled(&app.root.settings))];
    app.root.tabs[0].buf.fast_layout = true;
    app.root.tabs[0].buf.insert("old", 0.0);
    assert!(!app.checkpoint().unwrap());
    app.root.tabs[0].buf.insert(" + new", 1000.0);
    app.quit = Some(Quit::Waiting);
    let deadline = Instant::now() + Duration::from_secs(5);
    while !app.root.exit_approved {
        assert!(Instant::now() < deadline);
        app.progress_quit(&ctx);
        std::thread::sleep(Duration::from_millis(1));
    }
    drop(app);
    let restored = workspace(directory.path());
    assert_eq!(restored.root.tabs[0].buf.line_text(0), "old + new");

    let failure = tempfile::tempdir().unwrap();
    let mut app = workspace(failure.path());
    let original = app.root.tabs[0].buf.line_text(0).to_owned();
    app.root.tabs[0].buf.insert("kept ", 0.0);
    fs::write(
        failure.path().join("recovery"),
        "blocks creating recovery directory",
    )
    .unwrap();
    app.quit = Some(Quit::Waiting);
    app.progress_quit(&ctx);
    assert!(!app.root.exit_approved);
    assert!(!app.root.suspended);
    assert!(app.root.tabs[0].buf.dirty);
    assert_eq!(
        app.root.tabs[0].buf.line_text(0),
        format!("kept {original}")
    );
    assert!(!failure.path().join("session.json").exists());
}

#[test]
fn window_close_excludes_its_draft_even_if_cleanup_is_interrupted() {
    let directory = tempfile::tempdir().unwrap();
    let mut app = workspace(directory.path());
    let ctx = Context::default();
    ctx.set_embed_viewports(false);
    app.root.tabs = vec![Tab::new(Buffer::untitled(&app.root.settings))];
    app.root.tabs[0].buf.insert("discard me", 0.0);
    app.move_tab(app.root_id, app.root.tabs[0].id, &ctx);
    let id = app.children[0].id;
    finish_checkpoint(&mut app);
    app.commit(None, &BTreeSet::new()).unwrap();
    let draft_id = app.children[0].editor.lock().unwrap().tabs[0]
        .draft_id()
        .map(str::to_owned)
        .unwrap();
    // Simulate interruption after the exclusion was committed, before unlinking the draft.
    app.commit(Some(id), &BTreeSet::new()).unwrap();
    drop(app);
    assert!(directory
        .path()
        .join("recovery")
        .join(format!("{draft_id}.json"))
        .exists());
    let restored = workspace(directory.path());
    assert!(restored.children.is_empty());
    assert!(restored.root.tabs.is_empty());
    assert!(!directory
        .path()
        .join("recovery")
        .join(format!("{draft_id}.json"))
        .exists());
}

#[test]
fn disabling_hot_exit_keeps_the_save_discard_cancel_flow() {
    let directory = tempfile::tempdir().unwrap();
    let mut app = workspace(directory.path());
    let ctx = Context::default();
    app.root.settings.hot_exit = false;
    app.root.tabs[0].buf.insert("uncommitted", 0.0);
    app.root.run(Cmd::Quit, &ctx);
    app.dispatch_requests(&ctx);
    app.progress_quit(&ctx);
    assert!(app.root.file_modal_visible());
    app.root.cancel_close();
    app.dispatch_requests(&ctx);
    assert!(app.quit.is_none());
    assert!(!app.root.exit_approved);
    assert!(!app.root.suspended);
    assert!(app.root.tabs[0].buf.dirty);
    assert!(!directory.path().join("session.json").exists());
}

#[test]
fn closing_root_without_window_hiding_promotes_a_live_editor() {
    let directory = tempfile::tempdir().unwrap();
    let mut app = workspace(directory.path());
    let ctx = Context::default();
    ctx.set_embed_viewports(false);
    app.can_hide_root = false;
    app.root.run(Cmd::New, &ctx);
    app.root.tabs[1].buf.insert("still editable", 0.0);
    let tab_id = app.root.tabs[1].id;
    app.move_tab(app.root_id, tab_id, &ctx);
    let child_id = app.children[0].id;
    app.root.request_close_window(&ctx);
    app.dispatch_requests(&ctx);
    app.dispatch_requests(&ctx);
    assert!(app.root_open);
    assert!(!app.root.exit_approved);
    assert_eq!(app.root_id, child_id);
    assert!(app.children.is_empty());
    assert_eq!(app.root.tabs[0].id, tab_id);
    assert_eq!(app.root.tabs[0].buf.line_text(0), "still editable");
    app.root.run(Cmd::Undo, &ctx);
    assert!(app.root.tabs[0].buf.is_empty_file());
}

#[test]
fn relative_documents_survive_a_different_launch_directory() {
    const TEST_DIR: &str = "AXTEXT_TEST_RELATIVE_WORKSPACE";
    if let Some(directory) = std::env::var_os(TEST_DIR) {
        // Only this isolated test process changes its working directory.
        let directory = std::path::PathBuf::from(directory);
        let original = directory.join("original");
        let elsewhere = directory.join("elsewhere");
        fs::create_dir(&original).unwrap();
        fs::create_dir(&elsewhere).unwrap();
        for folder in [&original, &elsewhere] {
            fs::write(folder.join("notes.txt"), folder.file_name().unwrap().as_encoded_bytes()).unwrap();
            fs::write(folder.join("draft.txt"), "disk").unwrap();
        }
        use std::io::Write;
        let mut paged = fs::File::create(original.join("paged.txt")).unwrap();
        paged.write_all(b"original first page\n").unwrap();
        paged.set_len(1 << 30).unwrap();
        drop(paged);
        fs::write(elsewhere.join("paged.txt"), "another file").unwrap();
        let ctx = Context::default();
        std::env::set_current_dir(&original).unwrap();
        let root = App::new(Settings::default(), &["notes.txt".into()], None, None);
        let (store, saved) = WorkspaceStore::open(directory.join("session.json")).unwrap();
        let mut app = Workspace::new(root, Some(store), saved, false);
        app.root.open_path(std::path::Path::new("draft.txt"), &ctx);
        app.root.tabs[1].buf.insert("edited ", 0.0);
        app.root.open_path(std::path::Path::new("paged.txt"), &ctx);
        wait_for_loads(&mut app.root, &ctx);
        assert!(app.root.tabs[2].page.is_some());
        finish_checkpoint(&mut app);
        app.commit(None, &BTreeSet::new()).unwrap();
        drop(app);
        std::env::set_current_dir(&elsewhere).unwrap();
        let mut app = workspace(&directory);
        assert_eq!(app.root.tabs[0].buf.line_text(0), "original");
        assert_eq!(app.root.tabs[1].buf.line_text(0), "edited disk");
        assert_eq!(app.root.tabs[1].buf.path.as_ref().unwrap().canonicalize().unwrap(),
                   original.join("draft.txt").canonicalize().unwrap());
        app.root.start_restored_loads(&ctx);
        wait_for_loads(&mut app.root, &ctx);
        assert_eq!(app.root.tabs[2].buf.line_text(0), "original first page");
        assert!(app.root.tabs[2].page.is_some());
        app.root.cur = 1;
        app.root.run(Cmd::Save, &ctx);
        assert_eq!(fs::read_to_string(original.join("draft.txt")).unwrap(), "edited disk");
        assert_eq!(fs::read_to_string(elsewhere.join("draft.txt")).unwrap(), "disk");
        drop(app);
        std::env::set_current_dir(&original).unwrap();
        let (store, _) = WorkspaceStore::open(directory.join("session.json")).unwrap();
        let mut legacy_draft = Buffer::from_file(std::path::Path::new("notes.txt"), &Settings::default()).unwrap();
        legacy_draft.insert("recovered ", 0.0);
        let recovery = crate::session::Recovery::new(&store.recovery).unwrap();
        recovery.write(Some(0), &legacy_draft).unwrap();
        drop(recovery);
        drop(store);
        fs::write(directory.join("session.json"), r#"{"folders":[],"files":["notes.txt"]}"#).unwrap();
        let app = workspace(&directory);
        assert_eq!(app.root.tabs.len(), 1);
        assert_eq!(app.root.tabs[0].buf.line_text(0), "recovered original");
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "ui::workspace::tests::relative_documents_survive_a_different_launch_directory", "--nocapture"])
        .env(TEST_DIR, directory.path().canonicalize().unwrap())
        .output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
}

#[test]
fn quick_open_and_sidebar_reflect_directory_changes() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let ctx = Context::default();
    let mut app = App::new(Settings::default(), &[], Some(root.to_owned()), None);
    std::thread::sleep(Duration::from_secs(1));
    fs::write(root.join("new.txt"), "created externally").unwrap();
    fs::create_dir(root.join("sub")).unwrap();
    fs::write(root.join(".hidden"), "").unwrap();
    app.open_path(&root.join("new.txt"), &ctx);
    assert_eq!(app.side_rows.iter().skip(1).map(|row| row.label.as_str()).collect::<Vec<_>>(), ["sub", "new.txt"]);
    let items = app.file_items();
    assert_eq!(items.iter().filter(|item| item.label == "new.txt").count(), 1);
    assert_eq!(items.len(), 2);
    std::thread::sleep(Duration::from_secs(1));
    fs::remove_file(root.join("new.txt")).unwrap();
    app.refresh_changed_directories();
    assert_eq!(app.side_rows.len(), 2);
}
