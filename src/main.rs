//! axtext — a small text editor in Rust.
//!
//! The interface metrics, colours and keybindings were measured from a
//! well-known desktop editor and are documented in `MECHANICS.md`; no code,
//! assets or text from it are used here.
//!
//! usage: axtext [--version] [--screenshot <out.png>] [file …]

#![cfg_attr(windows, windows_subsystem = "windows")]

mod accessibility;
mod asset_dirs;
mod buffer;
mod cmd;
mod code;
mod commands;
mod diagnostics;
mod editorconfig;
mod file_io;
mod grammars;
mod git;
mod diff;
mod i18n;
mod loading;
#[cfg(target_os = "macos")]
mod macos_open;
mod menu;
mod paint;
mod prefs;
mod project_search;
mod search;
mod session;
mod syntax;
mod table;
mod theme;
mod ui;
mod view;
#[cfg(windows)]
mod windows_file_types;

use std::path::PathBuf;
use std::sync::Arc;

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
                #[cfg(windows)]
                attach_parent_console();
                println!("usage: axtext [--version] [--screenshot <out.png>] [file …]");
                #[cfg(windows)]
                println!("       axtext --register-file-types | --unregister-file-types");
                return Ok(());
            }
            "-V" | "--version" => {
                #[cfg(windows)]
                attach_parent_console();
                println!("axtext {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            #[cfg(windows)]
            "--register-file-types" | "--unregister-file-types" => {
                attach_parent_console();
                if a == "--register-file-types" {
                    windows_file_types::register()?;
                    println!("Registered axtext. Choose file defaults in Windows Settings.");
                } else {
                    windows_file_types::unregister()?;
                    println!("Removed axtext file type registration.");
                }
                return Ok(());
            }
            other => files.push(PathBuf::from(other)),
        }
    }

    #[cfg(windows)]
    if shot.is_some() {
        attach_parent_console();
    }

    let start = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let (settings, loaded, preferences_path) = prefs::Settings::load_from_disk(&start);
    let restore = shot.is_none() && files.is_empty();
    for l in &loaded {
        eprintln!("using settings from {}", l.display());
    }

    let (store, saved) = if shot.is_none() {
        diagnostics::initialize(settings.log_retention_days);
        match session::session_dir().map(session::WorkspaceStore::open) {
            Some(Ok((store, saved))) => (Some(store), saved),
            Some(Err(error)) => {
                diagnostics::record(diagnostics::Event::WorkspaceUnavailable);
                eprintln!("could not open workspace: {error}");
                (None, None)
            }
            None => (None, None),
        }
    } else {
        (None, None)
    };
    let mut editor = ui::App::new(settings, &files, None, shot.clone());
    editor.grammars = Arc::new(grammars::Catalog::for_installation(&start));
    editor.preferences_path = shot.is_none().then_some(preferences_path);
    let workspace = ui::workspace::Workspace::new(editor, store, saved, restore);
    let opts = eframe::NativeOptions {
        viewport: workspace.viewport(),
        // In screenshot mode there is nobody to type to.
        clipboard_shortcuts: shot.is_none(),
        ..Default::default()
    };

    let create: eframe::AppCreator<'_> = Box::new(move |cc| Ok(Box::new(workspace.start(cc))));
    #[cfg(target_os = "macos")]
    let result = macos_open::run(opts, create);
    #[cfg(not(target_os = "macos"))]
    let result = eframe::run_native("axtext", opts, create);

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
    diagnostics::record(if result.is_ok() {
        diagnostics::Event::Exit
    } else {
        diagnostics::Event::WindowError
    });
    result?;
    if !ok {
        return Err("screenshot was blank or missing".into());
    }
    Ok(())
}

#[cfg(windows)]
fn attach_parent_console() {
    #[link(name = "kernel32")]
    extern "system" {
        fn AttachConsole(process_id: u32) -> i32;
        fn GetStdHandle(kind: u32) -> *mut std::ffi::c_void;
    }
    const STD_OUTPUT_HANDLE: u32 = -11_i32 as u32;
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    // SAFETY: These functions use only Win32 constants and do not dereference Rust pointers.
    unsafe {
        let stdout = GetStdHandle(STD_OUTPUT_HANDLE);
        // Keep an inherited stdout pipe or file intact for scripted invocations.
        if stdout.is_null() || stdout.addr() == usize::MAX {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}
