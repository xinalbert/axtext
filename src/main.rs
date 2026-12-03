//! axtext — a small text editor in Rust.
//!
//! The interface metrics, colours and keybindings were measured from a
//! well-known desktop editor and are documented in `MECHANICS.md`; no code,
//! assets or text from it are used here.
//!
//! usage: axtext [--screenshot <out.png>] [file …]

mod accessibility;
mod buffer;
mod cmd;
mod code;
mod commands;
mod editorconfig;
mod file_io;
mod grammars;
mod i18n;
mod loading;
mod menu;
mod paint;
mod prefs;
mod search;
mod session;
mod syntax;
mod theme;
mod ui;
mod view;

use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let launched = std::time::Instant::now();
    let mut args = std::env::args().skip(1);
    let mut files: Vec<PathBuf> = Vec::new();
    let mut shot: Option<std::sync::Arc<ui::Shot>> = None;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--screenshot" => {
                let p = args.next().unwrap_or_else(|| "axtext.png".to_owned());
                shot = Some(std::sync::Arc::new(ui::Shot {
                    path: PathBuf::from(p),
                    frames: 60,
                    launched,
                    done: std::sync::Arc::new(std::sync::Mutex::new(None)),
                }));
            }
            "-h" | "--help" => {
                println!("usage: axtext [--screenshot <out.png>] [file …]");
                return Ok(());
            }
            other => files.push(PathBuf::from(other)),
        }
    }

    let start = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let (settings, loaded) = prefs::Settings::load_from_disk(&start);
    let restore_drafts = shot.is_none() && files.is_empty() && settings.hot_exit;
    for l in &loaded {
        eprintln!("using settings from {}", l.display());
    }

    // Restore the previous window when launched without file arguments.
    let mut folder: Option<PathBuf> = None;
    if files.is_empty() && shot.is_none() {
        if let Some(p) = session::session_dir() {
            if let Some(s) = session::load_session(&p) {
                files = s.files;
                folder = s.folders.into_iter().next();
            }
        }
    }

    let window_size = [
        settings.window_width.max(320.0),
        settings.window_height.max(240.0),
    ];
    let mut app = ui::App::new(settings, &files, folder, shot.clone());
    app.grammars = grammars::Catalog::for_installation(&start);
    if restore_drafts {
        app.restore_drafts();
    }
    let viewport = egui::ViewportBuilder::default()
        .with_inner_size(window_size)
        .with_title(app.locale.text("app-name"));
    #[cfg(target_os = "macos")]
    let viewport = viewport
        .with_fullsize_content_view(true)
        .with_titlebar_shown(false)
        .with_title_shown(false)
        .with_titlebar_buttons_shown(true);
    let opts = eframe::NativeOptions {
        viewport,
        // In screenshot mode there is nobody to type to.
        clipboard_shortcuts: shot.is_none(),
        ..Default::default()
    };

    let result = eframe::run_native("axtext", opts, Box::new(move |cc| Ok(Box::new(app.start(cc)))));

    let mut ok = true;
    if let Some(s) = shot.as_ref() {
        match s.done.lock().ok().and_then(|d| d.clone()) {
            Some(img) => match ui::write_png(&s.path, &img) {
                Ok(()) => {
                    let (colours, spread) = ui::image_spread(&img);
                    println!(
                        "screenshot: {} ({}x{}), {} distinct colours, channel spread {}",
                        s.path.display(),
                        img.width(),
                        img.height(),
                        colours,
                        spread
                    );
                    if colours < 8 || spread < 40 {
                        eprintln!("screenshot looks blank");
                        ok = false;
                    }
                }
                Err(e) => {
                    eprintln!("screenshot write failed: {e}");
                    ok = false;
                }
            },
            None => {
                eprintln!("screenshot: the window never returned a frame");
                ok = false;
            }
        }
    }
    result?;
    if !ok {
        return Err("screenshot was blank or missing".into());
    }
    Ok(())
}
