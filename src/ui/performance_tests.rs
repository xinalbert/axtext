//! Reproduce the editor performance review with release optimizations.

use super::*;
use crate::syntax::Lang;
use std::hint::black_box;
use std::time::{Duration, Instant};

fn measured(mut operation: impl FnMut()) -> Duration {
    let start = Instant::now();
    operation();
    start.elapsed()
}

fn report(label: &str, mut samples: Vec<Duration>) {
    samples.sort_unstable();
    eprintln!(
        "{label}: {:.3} ms median",
        samples[samples.len() / 2].as_secs_f64() * 1000.0
    );
}

fn finish_search(app: &mut App) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while app.search.is_running() {
        app.search.poll();
        assert!(Instant::now() < deadline, "search timed out");
        std::thread::yield_now();
    }
    assert!(app.search.matches.is_some());
}

#[test]
#[ignore = "local release benchmark with large temporary fixtures"]
fn editor_performance_samples() {
    let ctx = egui::Context::default();
    let mut app = App::new(Settings::default(), &[], None, None);
    let line = "    let val = calculate(x, y); // sample row\n";
    let mut buffer = Buffer::from_text(&line.repeat(50_000), &app.settings);
    buffer.lang = Lang::Rust;
    app.tabs[0] = Tab::new(buffer);
    let mut samples = Vec::new();
    for row in (49_993..50_000).rev() {
        app.tabs[0]
            .buf
            .set_single_caret(Pt::new(row, line.find('(').unwrap()));
        samples.push(measured(|| {
            assert!(black_box(app.tabs[0].brackets()).is_some());
        }));
    }
    eprintln!(
        "first bracket lookup: {:.3} ms",
        samples[0].as_secs_f64() * 1000.0
    );
    report("brackets", samples);
    let drafts = tempfile::tempdir().unwrap();
    let mut writer = tab::DraftWriter::default();
    let mut completed = Vec::new();
    let mut samples = Vec::new();
    for i in 0..5 {
        app.tabs[0].buf.insert("q", i as f64);
        let start = Instant::now();
        assert!(!app.tabs[0].checkpoint(drafts.path(), &mut writer).unwrap());
        samples.push(start.elapsed());
        while !app.tabs[0].poll_checkpoint().unwrap() {
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::yield_now();
        }
        completed.push(start.elapsed());
    }
    report("checkpoint submission", samples);
    report("checkpoint including disk write", completed);

    for count in [2_000, 8_000, 16_000] {
        let mut samples = Vec::new();
        for _ in 0..5 {
            app.tabs[0] = Tab::new(Buffer::from_text(&"x\n".repeat(count), &app.settings));
            app.find_text = "x".into();
            app.run_find(&ctx);
            finish_search(&mut app);
            app.run(Cmd::FindAll, &ctx);
            assert_eq!(app.tabs[0].buf.regions().len(), count);
            samples.push(measured(|| {
                app.apply_intents(&[Intent::Insert("q".into())])
            }));
            assert_eq!(app.tabs[0].buf.line_text(count - 1), "q");
        }
        report(&format!("{count} selections"), samples);
    }
    let line = "x".repeat(1023) + "\n";
    app.tabs[0] = Tab::new(Buffer::from_text(&line.repeat(102_400), &app.settings));
    app.panel_open = true;
    app.find_text = "no-match-here".into();
    app.run_find(&ctx);
    finish_search(&mut app);
    assert!(app.search.matches.as_ref().unwrap().items.is_empty());
    app.run(Cmd::HidePanel, &ctx);
    assert!(app.search.matches.is_none());

    let folder = tempfile::tempdir().unwrap();
    for i in 0..8_000 {
        std::fs::File::create(folder.path().join(format!("sample{i:05}.txt"))).unwrap();
    }
    app.open_path(folder.path(), &ctx);
    assert_eq!(app.file_items().len(), 8_000);
    report(
        "quick open",
        (0..5)
            .map(|_| {
                measured(|| {
                    black_box(app.file_items());
                })
            })
            .collect(),
    );
    report(
        "sidebar full refresh",
        (0..5).map(|_| measured(|| app.refresh_side())).collect(),
    );
    assert_eq!(app.side_rows.len(), 8_001);
    report(
        "unchanged sidebar",
        (0..5)
            .map(|_| measured(|| app.refresh_changed_directories()))
            .collect(),
    );
}
