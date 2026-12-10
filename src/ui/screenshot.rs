//! Native frame capture for the screenshot CLI.

use super::App;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Screenshot mode: after a few painted frames the GL backend is asked for the
/// window's own pixels; they land in `done`, `main` writes the PNG. This is
/// eframe's real read-back path, so the picture proves what was drawn.
pub struct Shot {
    pub path: PathBuf,
    pub frames: usize,
    pub launched: std::time::Instant,
    pub done: std::sync::Arc<Mutex<Option<std::sync::Arc<egui::ColorImage>>>>,
}

/// Write an RGBA image out as a PNG (the `image` crate, png only).
pub fn write_png(path: &Path, img: &egui::ColorImage) -> Result<(), String> {
    use image::{ImageBuffer, Rgba};
    let (w, h) = (img.width() as u32, img.height() as u32);
    let wide = img.width();
    let buf: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_fn(w, h, |x, y| {
        let [r, g, b, a] = img.pixels[(y as usize) * wide + (x as usize)].to_array();
        Rgba([r, g, b, a])
    });
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
    buf.save(path).map_err(|e| e.to_string())
}

/// How far an image is from one flat colour: how many distinct colours it holds
/// and its widest channel range. This is how a capture is proven not blank.
pub fn image_spread(img: &egui::ColorImage) -> (usize, usize) {
    let mut min = [255u8; 4];
    let mut max = [0u8; 4];
    let mut distinct = std::collections::HashSet::new();
    for c in img.pixels.iter() {
        let a = c.to_array();
        for i in 0..4 {
            min[i] = min[i].min(a[i]);
            max[i] = max[i].max(a[i]);
        }
        if distinct.len() < 8192 {
            distinct.insert(a);
        }
    }
    let range = max
        .iter()
        .zip(min.iter())
        .map(|(hi, lo)| (*hi as usize) - (*lo as usize))
        .max()
        .unwrap_or(0);
    (distinct.len(), range)
}

impl App {
    pub(super) fn maybe_screenshot(&mut self, ctx: &egui::Context) {
        let Some(shot) = self.shot.clone() else {
            return;
        };
        if !self.shot_sent && self.frames >= shot.frames && !self.is_loading() {
            self.shot_sent = true;
            self.shot_at = Some(self.frames);
            let done = shot.done.clone();
            let c = ctx.clone();
            ctx.request_screenshot(move |img| {
                if let Ok(mut g) = done.lock() {
                    *g = Some(img);
                }
                c.request_repaint();
            });
            ctx.request_repaint();
            return;
        }
        let have = shot
            .done
            .lock()
            .ok()
            .map(|g| g.is_some())
            .unwrap_or(false);
        if have {
            self.approve_exit(ctx);
        } else if self.shot_at.map(|f| self.frames > f + 40).unwrap_or(false) {
            // The callback never fired (no windowing, for instance): give up.
            eprintln!("screenshot: the window never returned a frame");
            self.approve_exit(ctx);
        }
    }
}

/// What a fresh window shows. Written for this program; it exercises the
/// highlighter, the wrap cache, the gutter and the minimap at once.
pub(super) const SAMPLE: &str = r#"// axtext — a small editor, painted by hand
// 中文：用输入法打字可以显示汉字
//
// Every colour, size and shortcut in this build is listed in MECHANICS.md.

use std::sync::Arc;

// 中文与 Japanese 仮名: 这些字形需要系统里的中日韩字体。
// Typing with an input method lands here, one undo group per word.
pub struct Doc {
    pub rows: Vec<Row>,
    pub widest: usize,
}

impl Doc {
    /// One wrapped visual row per line of text.
    pub fn row_height(&self) -> f32 {
        self.rows.first().map(|r| r.h).unwrap_or(18.0)
    }
}

fn main() {
    let doc = Doc { rows: vec![], widest: 0 };
    println!("rows: {} height: {}", doc.rows.len(), doc.row_height());
    // ⌘P goto anything · ⌘⇧P command palette · ⌘D add next occurrence
}
"#;
