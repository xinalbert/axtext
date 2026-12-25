//! Primary monospace font selection and glyph fallback from installation directories.

use egui::{FontData, FontDefinitions};
use epaint::text::{FallbackRequest, FontInsert, FontTweak};
use skrifa::{FontRef, GlyphId, MetadataProvider};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

const MUSIC_FONT: &str = "NotoMusic-Regular.ttf";
const BUNDLED_FALLBACKS: &[&str] = &[
    "SymbolsNerdFontMono-Regular.ttf",
    "NotoSansSymbols2-Regular.ttf",
    "NotoSansSymbols[wght].ttf",
    MUSIC_FONT,
];

/// Prefer a system monospace face over egui's built-in one (Menlo on macOS).
pub(super) fn install_fonts(ctx: &egui::Context, face: &str) {
    set_primary_font(ctx, face);
    let start = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    add_fallback_fonts(ctx, crate::asset_dirs::for_installation("fonts", &start).rev());
}

pub(super) fn set_primary_font(ctx: &egui::Context, face: &str) {
    let mut defs = FontDefinitions::default();
    let files = system_font_files();
    let mut paths: Vec<PathBuf> = Vec::new();
    if let Ok(f) = std::env::var("AXTEXT_FONT") {
        paths.push(PathBuf::from(f));
    }
    let face = font_name(face);
    if !face.is_empty() {
        paths.extend(files.iter().filter_map(|(name, path)| {
            let name = font_name(name.rsplit_once('.').map_or(name, |(stem, _)| stem));
            (name == face || name.strip_suffix("regular") == Some(face.as_str()))
                .then(|| path.clone())
        }));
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

fn font_name(name: &str) -> String {
    name.chars().filter(|ch| ch.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn add_fallback_fonts(ctx: &egui::Context, roots: impl IntoIterator<Item = PathBuf>) {
    let fonts = fallback_fonts(roots);
    // eframe registers its native system provider before creating the app.
    ctx.add_font_provider(Arc::new(move |request: &FallbackRequest<'_>| {
        let character = request.cluster.chars().next()?;
        fonts.iter().find_map(|font| font.for_character(character))
    }));
}

struct FallbackFont {
    name: String,
    paths: Vec<PathBuf>,
    data: OnceLock<Option<FontData>>,
}

impl FallbackFont {
    fn for_character(&self, character: char) -> Option<FontInsert> {
        let data = self.data.get_or_init(|| {
            self.paths.iter().find_map(|path| {
                let bytes = fs::read(path).ok()?;
                FontRef::new(&bytes).ok()?;
                let data = FontData::from_owned(bytes);
                if path.file_name().is_some_and(|name| name == MUSIC_FONT) {
                    // Tall clefs extend above the editor's fixed-height rows at full size.
                    Some(data.tweak(FontTweak {
                        scale: 0.55,
                        ..FontTweak::default()
                    }))
                } else {
                    Some(data)
                }
            })
        });
        let data = data.as_ref()?;
        let face = FontRef::new(data.bytes()).ok()?;
        let glyph = face.charmap().map(character)?;
        // egui adds the discovered face to the requesting family.
        (glyph != GlyphId::NOTDEF).then(|| FontInsert::new(&self.name, data.clone(), vec![]))
    }
}

fn fallback_fonts(roots: impl IntoIterator<Item = PathBuf>) -> Vec<FallbackFont> {
    let mut visited = BTreeSet::new();
    let mut indices = BTreeMap::new();
    let mut fonts = Vec::<FallbackFont>::new();
    for root in roots {
        let Ok(root) = root.canonicalize() else { continue };
        if !visited.insert(root.clone()) {
            continue;
        }
        let Ok(entries) = fs::read_dir(root) else { continue };
        let mut files: Vec<_> = entries
            .flatten()
            .filter(|entry| is_fallback_font_file(&entry.path()))
            .collect();
        files.sort_by_cached_key(|entry| {
            let name = entry.file_name();
            let priority = BUNDLED_FALLBACKS.iter().position(|known| name == *known);
            (priority.unwrap_or(BUNDLED_FALLBACKS.len()), name)
        });
        for entry in files {
            let name = entry.file_name();
            let index = *indices.entry(name.clone()).or_insert_with(|| {
                let index = fonts.len();
                fonts.push(FallbackFont {
                    name: format!("axtext-fallback:{index}:{}", name.to_string_lossy()),
                    paths: Vec::new(),
                    data: OnceLock::new(),
                });
                index
            });
            fonts[index].paths.push(entry.path());
        }
    }
    fonts
}

fn is_fallback_font_file(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        extension.eq_ignore_ascii_case("ttf") || extension.eq_ignore_ascii_case("otf")
    }) && path.is_file()
}

fn system_font_files() -> Vec<(String, PathBuf)> {
    let roots = if cfg!(target_os = "macos") {
        let mut roots = vec![PathBuf::from("/System/Library/Fonts"), PathBuf::from("/Library/Fonts")];
        roots.extend(std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Library/Fonts")));
        roots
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

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, FontId, RawInput};

    fn bundled_fonts_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("fonts")
    }

    #[test]
    fn installed_font_provider_covers_nerd_icons_and_unicode_symbols() {
        let ctx = Context::default();
        add_fallback_fonts(&ctx, [bundled_fonts_dir()]);
        ctx.run_ui(RawInput::default(), |ui| {
            ui.ctx().fonts_mut(|fonts| {
                for id in [FontId::monospace(14.0), FontId::proportional(14.0)] {
                    for character in [
                        '\u{F09B}', '\u{F0001}', '\u{1FB00}', '\u{1FA00}', 'ↁ', '↋', '𝄞', '𝄢', '𝅘𝅥𝅮',
                    ] {
                        assert!(fonts.has_glyph(&id, character), "missing {character:?}");
                    }
                }
            });
        })
        .drop_without_applying_deltas();
    }

    #[test]
    fn music_fallback_keeps_clefs_in_the_row_and_shapes_combining_notes() {
        let ctx = Context::default();
        add_fallback_fonts(&ctx, [bundled_fonts_dir()]);
        ctx.run_ui(RawInput::default(), |ui| {
            ui.ctx().fonts_mut(|fonts| {
                for size in [12.0, 24.0] {
                    let font = FontId::monospace(size);
                    let mut layout = |text: &str| {
                        fonts.layout_no_wrap(text.to_owned(), font.clone(), egui::Color32::WHITE)
                    };
                    let height = layout("Hxg").size().y;
                    let bounds = layout("𝄞 𝄢 𝄡 𝄣").mesh_bounds;
                    assert!(
                        bounds.top() >= 0.0 && bounds.bottom() <= height,
                        "{bounds:?}, {height}"
                    );
                    let combined = layout("𝅘𝅥𝅮").mesh_bounds;
                    assert!(combined.top() < layout("𝅘").mesh_bounds.top());
                    assert!(combined.width() <= layout("𝅘𝅥𝅮").mesh_bounds.width() + 1.0);
                }
            });
        })
        .drop_without_applying_deltas();
    }

    #[test]
    fn directories_support_font_overrides_and_skip_invalid_files() {
        let custom = tempfile::tempdir().unwrap();
        let bundled = bundled_fonts_dir();
        let &[nerd_name, noto_name, ..] = BUNDLED_FALLBACKS else { unreachable!() };
        let nerd = bundled.join(nerd_name);
        let noto = bundled.join(noto_name);
        // Replace the Nerd face with Noto and provide the Nerd face under a new name.
        fs::copy(&noto, custom.path().join(nerd_name)).unwrap();
        fs::copy(&nerd, custom.path().join("custom.TTF")).unwrap();
        fs::write(custom.path().join(noto_name), b"invalid font").unwrap();
        fs::create_dir(custom.path().join("directory.ttf")).unwrap();

        let fonts = fallback_fonts([custom.path().to_path_buf(), bundled]);
        assert_eq!(fonts.len(), BUNDLED_FALLBACKS.len() + 1);
        assert!(fonts.iter().all(|font| font.data.get().is_none()));
        assert!(fonts[0].for_character('\u{F09B}').is_none());
        assert!(fonts[0].for_character('\u{1FB00}').is_some());
        assert!(fonts[1].for_character('\u{1FB00}').is_some());
        assert!(fonts[2].for_character('\u{F09B}').is_some());
    }
}
