//! System monospace font discovery and window font registration.

use egui::{FontData, FontDefinitions};
use std::path::PathBuf;
use std::sync::Arc;

/// Prefer a system monospace face over egui's built-in one (Menlo on macOS,
/// which is what the studied editor's own defaults name). No font file is
/// shipped with this program; the system one is loaded at run time.
pub(super) fn install_fonts(ctx: &egui::Context) {
    let mut defs = FontDefinitions::default();
    let files = system_font_files();
    let mut paths: Vec<PathBuf> = Vec::new();
    if let Ok(f) = std::env::var("AXTEXT_FONT") {
        paths.push(PathBuf::from(f));
    }
    for pattern in ["menlo", "consola", "dejavusansmono", "mono", "courier"] {
        paths.extend(files.iter().filter(|(name, _)| name.contains(pattern)).map(|(_, path)| path.clone()));
    }
    for path in paths {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        if bytes.len() < 1024 {
            continue;
        }
        let name = "axtext-mono".to_string();
        defs.font_data
            .insert(name.clone(), Arc::new(FontData::from_owned(bytes)));
        defs.families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .insert(0, name);
        eprintln!("font: monospace from {}", path.display());
        break;
    }
    ctx.set_fonts(defs);
}

fn system_font_files() -> Vec<(String, PathBuf)> {
    let roots = if cfg!(target_os = "macos") {
        vec![PathBuf::from("/System/Library/Fonts"), PathBuf::from("/Library/Fonts")]
    } else if cfg!(target_os = "windows") {
        std::env::var_os("WINDIR").into_iter().map(|root| PathBuf::from(root).join("Fonts")).collect()
    } else {
        vec![PathBuf::from("/usr/share/fonts"), PathBuf::from("/usr/local/share/fonts")]
    };
    let mut result = Vec::new();
    let mut directories: Vec<_> = roots.into_iter().map(|path| (path, 0)).collect();
    while let Some((directory, depth)) = directories.pop() {
        let Ok(entries) = std::fs::read_dir(directory) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if depth < 5 && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                directories.push((path, depth + 1));
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if [".ttf", ".otf", ".ttc"].iter().any(|ext| name.ends_with(ext)) {
                result.push((name, path));
            }
        }
    }
    result.sort_by(|(first, first_path), (second, second_path)| {
        let styled = |name: &str| ["bold", "italic", "oblique", "light", "black"]
            .iter().any(|style| name.contains(style));
        (styled(first), first, first_path).cmp(&(styled(second), second, second_path))
    });
    result
}
