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

fn paint_samples(app: &mut App, ctx: &egui::Context, label: &str, mut prepare: impl FnMut(&mut App, usize)) {
    let mut samples = Vec::new();
    for frame in 0..25 {
        prepare(app, frame);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1440.0, 900.0))),
            ..Default::default()
        };
        let elapsed = measured(|| {
            let output = ctx.run_ui(input.clone(), |ui| view::paint(app, ui));
            black_box(ctx.tessellate(output.shapes, output.pixels_per_point));
        });
        if frame >= 4 {
            samples.push(elapsed);
        }
    }
    samples.sort_unstable();
    eprintln!("{label}: {:.3} ms p95", samples[19].as_secs_f64() * 1000.0);
}

#[test]
#[ignore = "local release benchmark for editor frame and palette latency"]
fn interaction_performance_samples() {
    let ctx = egui::Context::default();
    let settings = Settings {
        code_outline: false,
        hide_minimap: true,
        side_bar_visible: false,
        panel_visible: false,
        git_enabled: false,
        ..Settings::default()
    };
    let mut app = App::new(settings, &[], None, None);
    app.focus_editor(&ctx);
    for count in [256, 100_000] {
        app.tabs[0] = Tab::new(Buffer::from_text(&("x\n".repeat(count) + &"z\n".repeat(100_000 - count)), &app.settings));
        app.tabs[0].buf.set_regions((0..count).map(|line| {
            crate::buffer::Region::sel(Pt::new(line, 0), Pt::new(line, 1))
        }).collect());
        paint_samples(&mut app, &ctx, &format!("{count} selections"), |_, _| {});
    }

    app.tabs[0] = Tab::new(Buffer::from_text(&("a".repeat(1024) + "\n").repeat(90), &app.settings));
    app.find_text = "[a]".into();
    app.find_regex = true;
    app.panel_open = true;
    app.panel = crate::cmd::PanelKind::Find;
    app.run_find(&ctx);
    finish_search(&mut app);
    assert_eq!(app.search.matches.as_ref().unwrap().items.len(), 92_160);
    paint_samples(&mut app, &ctx, "92,160 search matches", |_, _| {});
    app.run(Cmd::HidePanel, &ctx);

    ctx.set_pixels_per_point(2.0);
    let row = format!("fn fixture() {{ let value = \"{}\"; }}\n", "abcdefghij ".repeat(16));
    app.tabs[0] = Tab::new(Buffer::from_text(&row.repeat(2_000), &app.settings));
    app.grammars = Arc::new(crate::grammars::Catalog::load([
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("grammars"),
    ]));
    app.tabs[0].syntax = crate::grammars::Selection::Grammar("source.rust".into());
    assert!(app.grammars.session("source.rust").is_some());
    app.settings.word_wrap = "true".into();
    app.settings.wrap_width = 100;
    paint_samples(&mut app, &ctx, "Rust wrap unchanged (2x)", |_, _| {});
    assert!(app.tabs[0].doc.rows_of(0) > 1);
    assert!(app.tabs[0].doc.galley(0).unwrap().job.sections.iter()
        .any(|section| section.format.color == app.pal.string));
    paint_samples(&mut app, &ctx, "Rust wrap during edits (2x)", |app, frame| {
        app.tabs[0].buf.set_single_caret(Pt::new(18, 8));
        app.tabs[0].buf.insert("x", frame as f64 * 50.0);
    });

    ctx.set_pixels_per_point(1.0);
    app.tabs[0] = Tab::new(Buffer::from_text("test", &app.settings));
    app.console.open = true;
    for index in 0..400 {
        app.console.print(format!("{index:03} {}", "command output ".repeat(8)));
    }
    paint_samples(&mut app, &ctx, "400 console lines (forced rebuild)", |app, _| {
        app.console.output_revision += 1;
    });
    paint_samples(&mut app, &ctx, "400 console lines (cached)", |_, _| {});

    let folder = tempfile::tempdir().unwrap();
    for i in 0..30_000 {
        std::fs::File::create(folder.path().join(format!("sample{i:05}.txt"))).unwrap();
    }
    app.folders = vec![folder.path().to_owned()];
    let start = Instant::now();
    app.open_overlay(crate::cmd::OverlayMode::Files, &ctx);
    eprintln!("quick open submission: {:.3} ms", start.elapsed().as_secs_f64() * 1000.0);
    while app.overlay.as_ref().unwrap().file_scan.is_some() {
        app.poll_file_scan();
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::yield_now();
    }
    eprintln!("quick open including scan: {:.3} ms", start.elapsed().as_secs_f64() * 1000.0);
    let candidates = &mut app.overlay.as_mut().unwrap().candidates;
    assert_eq!(candidates.results("sample29999.txt")[0].label, "sample29999.txt");
    let mut samples: Vec<_> = (0..25).map(|index| {
        let query = format!("sample{:02}", index % 3);
        measured(|| { black_box(candidates.results(&query)); })
    }).collect();
    samples.sort_unstable();
    eprintln!("quick open fuzzy match (30,000 files): {:.3} ms p95", samples[23].as_secs_f64() * 1000.0);

    app.close_overlay(&ctx);
    let source: String = (0..2_000).map(|index| {
        format!(">sample-{index}\n{}\n", "ACGT".repeat(1_000))
    }).collect();
    app.tabs[0] = Tab::new(Buffer::from_text(&source, &app.settings));
    let mut submitted = Vec::new();
    let mut completed = Vec::new();
    for _ in 0..5 {
        app.console.input = "fasta_stats".into();
        let start = Instant::now();
        app.submit_console(&ctx);
        submitted.push(start.elapsed());
        app.finish_test_plugin(&ctx);
        completed.push(start.elapsed());
    }
    assert!(app.console.output_text().any(|line| line.contains("2,000") || line.contains("2000")));
    report("Starlark UI submission", submitted);
    report("Starlark including worker execution", completed);
}
