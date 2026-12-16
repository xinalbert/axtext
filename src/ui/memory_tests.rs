//! Isolated memory samples. Run each case in a fresh release test process.
use super::*;
use std::fs;
use std::hint::black_box;
use std::time::{Duration, Instant};

fn report_memory(label: &str) {
    #[repr(C)]
    #[derive(Default)]
    struct Statistics {
        blocks: u32,
        in_use: usize,
        high_water: usize,
        allocated: usize,
    }
    unsafe extern "C" {
        fn malloc_zone_statistics(zone: *mut std::ffi::c_void, statistics: *mut Statistics);
    }
    let mut statistics = Statistics::default();
    // macOS reports all malloc zones when the zone pointer is null.
    unsafe { malloc_zone_statistics(std::ptr::null_mut(), &mut statistics) };
    eprintln!("{label}: {} KiB live malloc", statistics.in_use / 1024);
    let result = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output();
    if let Ok(result) = result {
        eprintln!(
            "{label}: {} KiB RSS",
            String::from_utf8_lossy(&result.stdout).trim()
        );
    }
}

#[test]
#[ignore = "isolated release memory samples with temporary documents"]
fn editor_memory_samples() {
    const CASE: &str = "AXTEXT_MEMORY_CASE";
    let Ok(case) = std::env::var(CASE) else {
        for case in [
            "short-lines", "source-lines", "large-file", "regex-search", "mixed-undo",
        ] {
            let output = std::process::Command::new("/usr/bin/time")
                .args(["-l"])
                .arg(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "ui::memory_tests::editor_memory_samples",
                    "--ignored",
                    "--nocapture",
                ])
                .env(CASE, case)
                .output()
                .unwrap();
            eprintln!(
                "memory case {case}\n{}",
                String::from_utf8_lossy(&output.stdout)
            );
            for line in String::from_utf8_lossy(&output.stderr)
                .lines()
                .filter(|line| {
                    line.contains("RSS")
                        || line.contains("live malloc")
                        || line.contains("maximum resident")
                        || line.contains("panic")
                })
            {
                eprintln!("{line}");
            }
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        return;
    };
    let settings = Settings::default();
    report_memory("initial");
    match case.as_str() {
        "short-lines" | "source-lines" => {
            let directory = tempfile::tempdir().unwrap();
            let text = if case == "short-lines" {
                "fn main() {\n    let value = 42;\n}\n".repeat(25_000)
            } else {
                (0..25_000)
                    .map(|index| {
                        format!("    let value_{index} = calculate(x, y); // row {index}\n")
                    })
                    .collect()
            };
            let paths: Vec<_> = (0..24)
                .map(|index| {
                    let path = directory.path().join(format!("file{index:02}.rs"));
                    fs::write(&path, &text).unwrap();
                    path
                })
                .collect();
            drop(text);
            let ctx = egui::Context::default();
            let mut app = App::new(settings, &paths, None, None);
            super::stability_tests::wait_for_files(&mut app, &ctx);
            report_memory("all files open");
            assert_eq!(app.tabs.len(), 24);
            black_box(&app);
            drop(app);
            report_memory("files dropped");
        }
        "large-file" => {
            let mut file = tempfile::NamedTempFile::new().unwrap();
            use std::io::Write;
            let row = "x".repeat(1023) + "\n";
            for _ in 0..102_400 {
                file.write_all(row.as_bytes()).unwrap();
            }
            let mut buffer = Buffer::from_file(file.path(), &settings).unwrap();
            report_memory("100 MiB file open");
            buffer.select_all();
            let copy = buffer.selection_text();
            assert_eq!(copy.len(), 100 << 20);
            report_memory("clipboard text retained");
            drop(copy);
            let mut app = App::new(settings, &[], None, None);
            app.tabs[0] = Tab::new(buffer);
            app.find_text = "no-match-here".into();
            app.run_find(&egui::Context::default());
            let deadline = Instant::now() + Duration::from_secs(30);
            while app.search.is_running() {
                app.search.poll();
                assert!(Instant::now() < deadline);
                std::thread::yield_now();
            }
            assert!(app.search.matches.as_ref().unwrap().items.is_empty());
            report_memory("zero-match search retained");
            app.search.clear();
            report_memory("search cleared");
            black_box(&app);
        }
        "regex-search" => {
            use std::io::Write;

            let mut file = tempfile::NamedTempFile::new().unwrap();
            let fill = "x".repeat(1015);
            for index in 0..102_400 {
                writeln!(file, "{index:08}{fill}").unwrap();
            }
            let buffer = Buffer::from_file(file.path(), &settings).unwrap();
            let mut app = App::new(settings, &[], None, None);
            app.tabs[0] = Tab::new(buffer);
            app.find_regex = true;
            report_memory("100 MiB unique rows open");
            for (pattern, label) in [
                (r"^00001234x+", "line-local regex results retained"),
                (r"x\n00001234x+", "cross-line regex results retained"),
            ] {
                app.find_text = pattern.into();
                app.run_find(&egui::Context::default());
                let deadline = Instant::now() + Duration::from_secs(30);
                while app.search.is_running() {
                    app.search.poll();
                    assert!(Instant::now() < deadline);
                    std::thread::yield_now();
                }
                assert_eq!(app.search.matches.as_ref().unwrap().items.len(), 1);
                report_memory(label);
            }
            black_box(&app);
        }
        "mixed-undo" => {
            let mut buffer = Buffer::from_text(&"row\r\nrow\n".repeat(100_000), &settings);
            report_memory("mixed endings document");
            for index in 0..200 {
                buffer.insert_transaction("x", index as f64 * 1000.0);
            }
            report_memory("200 mixed-ending undo steps");
            for _ in 0..200 {
                buffer.undo(0.0);
            }
            assert!(buffer.line_text(0).starts_with("row"));
            black_box(&buffer);
        }
        _ => panic!("unknown memory case"),
    }
}
