//! Stress the regular file and clipboard command entry points.
use super::*;
use crate::buffer::Region;
use std::fs;
use std::time::{Duration, Instant};

pub(super) fn wait_for_files(app: &mut App, ctx: &egui::Context) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while app.is_loading() {
        app.start_restored_loads(ctx);
        app.finish_loads(ctx);
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
}

#[test]
fn replace_all_shortcut_reads_the_focused_replacement_field_before_editing() {
    let ctx = egui::Context::default();
    ctx.set_os(egui::os::OperatingSystem::Mac);
    let settings = Settings::default();
    let mut app = App::new(settings.clone(), &[], None, None);
    app.tabs[0] = Tab::new(Buffer::from_text("foo bar foo", &settings));
    app.find_text = "foo".into();
    app.run(Cmd::Replace, &ctx);
    app.focus(&ctx, replace_id());

    for events in [
        vec![],
        vec![
            egui::Event::Text("baz".into()),
            egui::Event::Key {
                key: egui::Key::R,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND | egui::Modifiers::MAC_CMD | egui::Modifiers::ALT,
            },
        ],
    ] {
        ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
            app.measure(&ctx);
            app.process_input(&ctx);
            view::paint(&mut app, ui);
        })
        .drop_without_applying_deltas();
    }

    assert_eq!(app.replace_text, "baz");
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "baz bar baz");
    app.run(Cmd::Undo, &ctx);
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "foo bar foo");
}

#[test]
#[ignore = "release stability sample with temporary files and large clipboard output"]
fn editor_stability_samples() {
    let ctx = egui::Context::default();
    let directory = tempfile::tempdir().unwrap();
    let sample = "let value = calculate(x, y); // source row\n".repeat(25_000);
    let paths: Vec<_> = (0..24)
        .map(|i| {
            let path = directory.path().join(format!("sample{i:02}.rs"));
            fs::write(&path, &sample).unwrap();
            path
        })
        .collect();
    let start = Instant::now();
    let mut app = App::new(Settings::default(), &paths, None, None);
    eprintln!(
        "24 startup files, request: {:.3} ms",
        start.elapsed().as_secs_f64() * 1000.0
    );
    wait_for_files(&mut app, &ctx);
    assert_eq!(app.tabs.len(), paths.len());
    let mut frames = Vec::new();
    for frame in 0..120 {
        app.run(Cmd::NextFile, &ctx);
        let start = Instant::now();
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 700.0))),
                ..Default::default()
            },
            |ui| {
                if frame == 0 {
                    app.measure(&ctx);
                }
                app.process_input(&ctx);
                view::paint(&mut app, ui);
            },
        )
        .drop_without_applying_deltas();
        frames.push(start.elapsed());
    }
    frames.sort_unstable();
    eprintln!(
        "120 tab switch/layout frames: p50 {:.3} ms, p95 {:.3} ms, max {:.3} ms",
        frames[60].as_secs_f64() * 1000.0,
        frames[114].as_secs_f64() * 1000.0,
        frames.last().unwrap().as_secs_f64() * 1000.0
    );
    app.focus_editor(&ctx);
    let payload = sample.repeat(9);
    let large_paths: Vec<_> = (0..8)
        .map(|index| {
            let path = directory.path().join(format!("large{index:02}.txt"));
            fs::write(&path, &payload).unwrap();
            path
        })
        .collect();
    let start = Instant::now();
    app.open_paths(large_paths, &ctx);
    eprintln!(
        "8 files of {} bytes, request: {:.3} ms",
        payload.len(),
        start.elapsed().as_secs_f64() * 1000.0
    );
    let start = Instant::now();
    wait_for_files(&mut app, &ctx);
    eprintln!(
        "8 large files, finish loading: {:.3} ms",
        start.elapsed().as_secs_f64() * 1000.0
    );
    assert_eq!(app.tabs.len(), 32);
    for tab in &app.tabs[24..] {
        assert_eq!(tab.buf.as_text(&app.settings), payload);
    }
    app.cur = 0;
    app.tabs[app.cur].buf.select_all();
    let start = Instant::now();
    app.run(Cmd::Copy, &ctx);
    eprintln!(
        "copy {} bytes: {:.3} ms",
        sample.len(),
        start.elapsed().as_secs_f64() * 1000.0
    );
    ctx.output_mut(|output| output.commands.clear());
    app.run(Cmd::New, &ctx);
    let large_paste = sample.repeat(10);
    let start = Instant::now();
    ctx.run_ui(
        egui::RawInput {
            events: vec![egui::Event::Paste(large_paste.clone())],
            ..Default::default()
        },
        |_| app.process_input(&ctx),
    )
    .drop_without_applying_deltas();
    eprintln!(
        "paste {} bytes through input events: {:.3} ms",
        large_paste.len(),
        start.elapsed().as_secs_f64() * 1000.0
    );
    assert_eq!(app.buf().unwrap().as_text(&app.settings), large_paste);
    app.run(Cmd::Undo, &ctx);
    assert!(app.buf().unwrap().is_empty_file());
    app.run(Cmd::Redo, &ctx);
    assert_eq!(app.buf().unwrap().as_text(&app.settings), large_paste);
    app.run(Cmd::New, &ctx);
    let start = Instant::now();
    for _ in 0..100 {
        app.run(Cmd::Paste(sample.clone()), &ctx);
        app.run(Cmd::SelectAll, &ctx);
        app.run(Cmd::Cut, &ctx);
        let commands = ctx.output_mut(|output| std::mem::take(&mut output.commands));
        assert!(commands.iter().any(|command| matches!(command,
            egui::OutputCommand::CopyText(text) if text == &sample)));
        assert!(app.buf().unwrap().is_empty_file());
        app.run(Cmd::Undo, &ctx);
        assert_eq!(app.buf().unwrap().as_text(&app.settings), sample);
        app.run(Cmd::Undo, &ctx);
        assert!(app.buf().unwrap().is_empty_file());
    }
    eprintln!(
        "100 paste/cut/undo rounds: {:.3} ms total",
        start.elapsed().as_secs_f64() * 1000.0
    );
    app.tabs[0] = Tab::new(Buffer::from_text(&"x\n".repeat(16_000), &app.settings));
    app.cur = 0;
    app.tabs[0].buf.set_regions(
        (0..16_000)
            .map(|line| Region::sel(Pt::new(line, 0), Pt::new(line, 1)))
            .collect(),
    );
    let start = Instant::now();
    app.run(Cmd::Cut, &ctx);
    eprintln!(
        "cut 16000 selections: {:.3} ms",
        start.elapsed().as_secs_f64() * 1000.0
    );
    let commands = ctx.output_mut(|output| std::mem::take(&mut output.commands));
    for command in commands {
        if let egui::OutputCommand::CopyText(text) = command {
            eprintln!("16000 selected characters, copied {} bytes", text.len());
            assert_eq!(
                text,
                (0..16_000).map(|_| "x").collect::<Vec<_>>().join("\n")
            );
        }
    }
    assert!(app.tabs[0].buf.lines().iter().all(|line| line.is_empty()));
    app.run(Cmd::Undo, &ctx);
    assert_eq!(app.tabs[0].buf.line_text(15_999), "x");
    let line = "x".repeat(1023) + "\n";
    app.tabs[0] = Tab::new(Buffer::from_text(&line.repeat(102_400), &app.settings));
    app.tabs[0].buf.select_all();
    let start = Instant::now();
    app.run(Cmd::Copy, &ctx);
    eprintln!(
        "copy 100 MiB: {:.3} ms",
        start.elapsed().as_secs_f64() * 1000.0
    );
    let commands = ctx.output_mut(|output| std::mem::take(&mut output.commands));
    assert!(commands.iter().any(|command| matches!(command,
        egui::OutputCommand::CopyText(text) if text.len() == 100 << 20)));
}

#[test]
fn clipboard_events_preserve_all_selected_text_and_undo() {
    use egui::{Event, RawInput};
    let ctx = egui::Context::default();
    let mut app = App::new(Settings::default(), &[], None, None);
    app.tabs[0] = Tab::new(Buffer::from_text("abc中\ndefgh\nijkl", &app.settings));
    let regions = vec![
        Region::sel(Pt::new(0, 4), Pt::new(0, 1)),
        Region::caret(Pt::new(1, 0)),
        Region::sel(Pt::new(1, 2), Pt::new(2, 1)),
    ];
    app.tabs[0].buf.set_regions(regions.clone());
    let output = ctx.run_ui(
        RawInput {
            events: vec![Event::Cut],
            ..Default::default()
        },
        |_| {
            app.process_input(&ctx);
        },
    );
    let copied = output
        .platform_output
        .commands
        .iter()
        .find_map(|command| {
            if let egui::OutputCommand::CopyText(text) = command {
                Some(text.clone())
            } else {
                None
            }
        })
        .unwrap();
    assert_eq!(copied, "bc中\nfgh\ni");
    assert_eq!(app.tabs[0].buf.as_text(&app.settings), "a\ndejkl");
    app.run(Cmd::Undo, &ctx);
    assert_eq!(app.tabs[0].buf.regions(), regions);
    assert_eq!(app.tabs[0].buf.as_text(&app.settings), "abc中\ndefgh\nijkl");
    app.run(Cmd::New, &ctx);
    ctx.run_ui(
        RawInput {
            events: vec![Event::Paste(copied.clone())],
            ..Default::default()
        },
        |_| {
            app.process_input(&ctx);
        },
    )
    .drop_without_applying_deltas();
    assert_eq!(app.buf().unwrap().as_text(&app.settings), copied);
    assert_eq!(app.tabs[0].buf.line_text(0), "abc中");
    output.drop_without_applying_deltas();
}

#[test]
fn batch_open_keeps_order_focus_and_edits_while_files_finish() {
    let ctx = egui::Context::default();
    let directory = tempfile::tempdir().unwrap();
    let paths: Vec<_> = (0..20)
        .map(|i| {
            let path = directory.path().join(format!("file{i:02}.txt"));
            fs::write(&path, format!("document {i}\n")).unwrap();
            path
        })
        .collect();
    let mut app = App::new(Settings::default(), &[], None, None);
    app.run(Cmd::New, &ctx);
    let scratch = app.tabs[app.cur].id;
    app.run(Cmd::Paste("working document".into()), &ctx);
    app.open_paths(paths.clone(), &ctx);
    let first_file = app.tabs.len() - paths.len();
    assert!(app.is_loading());
    assert!(app.tabs[first_file..].iter().all(Tab::is_read_only));
    app.open_path(&paths[5], &ctx);
    assert_eq!(app.tabs.len(), first_file + paths.len());
    app.cur = app.tabs.iter().position(|tab| tab.id == scratch).unwrap();
    app.apply_intents(&[Intent::Insert("still editing ".into())]);
    let focused = app.cur;
    wait_for_files(&mut app, &ctx);
    assert_eq!(app.cur, focused);
    assert_eq!(
        app.tabs[focused].buf.line_text(0),
        "working documentstill editing "
    );
    for (i, tab) in app.tabs[first_file..].iter().enumerate() {
        assert_eq!(tab.buf.path.as_ref(), Some(&paths[i]));
        assert_eq!(tab.buf.line_text(0), format!("document {i}"));
        assert!(!tab.is_read_only());
    }
}

#[test]
fn cancelling_and_closing_pending_files_cannot_reopen_them() {
    let ctx = egui::Context::default();
    let directory = tempfile::tempdir().unwrap();
    let paths: Vec<_> = (0..12)
        .map(|i| {
            let path = directory.path().join(format!("file{i}.txt"));
            fs::write(&path, "sample text").unwrap();
            path
        })
        .collect();
    let mut app = App::new(Settings::default(), &paths, None, None);
    app.start_restored_loads(&ctx);
    app.cur = 0;
    app.run(Cmd::Close, &ctx);
    assert!(app
        .tabs
        .iter()
        .all(|tab| tab.buf.path.as_ref() != Some(&paths[0])));
    app.run(Cmd::CancelOpen, &ctx);
    assert!(!app.is_loading());
    app.open_path(&paths[5], &ctx);
    wait_for_files(&mut app, &ctx);
    assert_eq!(app.buf().unwrap().line_text(0), "sample text");
    assert!(app
        .tabs
        .iter()
        .all(|tab| tab.buf.path.as_ref() != Some(&paths[0])));
}

#[test]
fn a_failed_batch_file_does_not_block_other_tabs_or_retry() {
    let ctx = egui::Context::default();
    let directory = tempfile::tempdir().unwrap();
    let broken = directory.path().join("broken.txt");
    let good = directory.path().join("good.txt");
    fs::write(&broken, [0xff, 0xff, 0xff]).unwrap();
    fs::write(&good, "valid file").unwrap();
    let mut app = App::new(Settings::default(), &[], None, None);
    app.open_paths(vec![broken.clone(), good.clone()], &ctx);
    wait_for_files(&mut app, &ctx);
    let failed = app
        .tabs
        .iter()
        .position(|tab| tab.buf.path.as_ref() == Some(&broken))
        .unwrap();
    let loaded = app
        .tabs
        .iter()
        .find(|tab| tab.buf.path.as_ref() == Some(&good))
        .unwrap();
    assert_eq!(loaded.buf.line_text(0), "valid file");
    assert!(!loaded.is_read_only());
    assert!(app.tabs[failed].is_read_only());
    assert!(matches!(
        app.file_dialog(),
        Some(FileDialog::OpenError { path, error })
            if path == broken && error.kind() == std::io::ErrorKind::InvalidData
    ));
    app.finish_open_error(Some(crate::file_io::Encoding::Latin1), &ctx);
    wait_for_files(&mut app, &ctx);
    assert_eq!(app.cur, failed);
    assert_eq!(app.buf().unwrap().line_text(0), "ÿÿÿ");
    assert!(!app.tabs[failed].is_read_only());
    assert!(app.file_dialog().is_none());
}

#[test]
fn open_error_dialog_keeps_the_current_panel_and_retries_the_failed_path() {
    let ctx = egui::Context::default();
    let directory = tempfile::tempdir().unwrap();
    let broken = directory.path().join("encoded.txt");
    fs::write(&broken, [0xe9]).unwrap();
    let settings = Settings {
        panel_visible: false,
        ..Settings::default()
    };
    let mut app = App::new(settings.clone(), &[], None, None);
    let original_tab = app.tabs[0].id;
    let log_count = app.console_lines.len();

    app.open_path(&broken, &ctx);
    assert!(matches!(app.file_dialog(), Some(FileDialog::OpenError { path, .. }) if path == broken));
    assert!(!app.panel_open);
    assert_eq!(app.console_lines.len(), log_count);
    assert_eq!(app.tabs[app.cur].id, original_tab);

    app.finish_open_error(Some(crate::file_io::Encoding::Latin1), &ctx);
    assert!(app.file_dialog().is_none());
    assert_eq!(app.buf().unwrap().path.as_deref(), Some(broken.as_path()));
    assert_eq!(app.buf().unwrap().line_text(0), "é");
    assert!(!app.panel_open);

    let missing = directory.path().join("missing.txt");
    let mut startup = App::new(settings, std::slice::from_ref(&missing), None, None);
    assert!(matches!(
        startup.file_dialog(),
        Some(FileDialog::OpenError { path, error })
            if path == missing && error.kind() == std::io::ErrorKind::NotFound
    ));
    startup.finish_open_error(None, &ctx);
    assert!(!startup.file_modal_visible());
    assert!(startup.buf().unwrap().is_empty_file());
}

#[test]
fn wide_row_view_and_edits_keep_chunks() {
    exercise_wide_row(1, 3);
}

#[test]
#[ignore = "release layout and input timing for very wide rows"]
fn wide_row_performance() {
    for size in [16, 100] {
        exercise_wide_row(size, 40);
    }
}

fn exercise_wide_row(mib: usize, count: usize) {
    let ctx = egui::Context::default();
    let mut app = App::new(Settings::default(), &[], None, None);
    app.tabs[0] = Tab::new(Buffer::from_text(&"x".repeat(mib << 20), &app.settings));
    for mode in ["static", "scroll", "insert"] {
        let mut times = Vec::new();
        for i in 0..count {
            let start = Instant::now();
            match mode {
                "scroll" => app.tabs[0].buf.scroll_x = i as f32 * 120.0,
                "insert" => app.apply_intents(&[Intent::Insert("a".into())]),
                _ => {}
            }
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 700.0))),
                    ..Default::default()
                },
                |ui| {
                    if mode == "static" && i == 0 {
                        app.measure(&ctx);
                    }
                    app.process_input(&ctx);
                    view::paint(&mut app, ui);
                },
            )
            .drop_without_applying_deltas();
            times.push(start.elapsed());
            assert!(app.tabs[0].buf.lines()[0].is_chunked_without_copy(), "{mode}");
        }
        times.sort_unstable();
        eprintln!("{mib} MiB {mode} median {:?}", times[count / 2]);
    }
    assert_eq!(app.tabs[0].buf.line_len(0), (mib << 20) + count);
}
