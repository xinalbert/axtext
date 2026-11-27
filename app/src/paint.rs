//! Text layout: syntax-styled layout jobs, soft-wrap geometry and hit-testing.
//!
//! Wrapping uses egui's own text layout — the same mechanism the studied editor
//! uses for soft-wrap: a buffer line laid out with a `max_width` comes back as
//! several visual rows, and only the first row of a paragraph carries a line
//! number in the gutter.
//!
//! Laying out a whole large file every frame would be far too slow, so each
//! line's galley is measured at most once per layout key (font size, wrap
//! width, text revision) and cached, with a per-frame budget for first passes.

use crate::buffer::{Buffer, Pt};
use crate::syntax;
use crate::theme::Palette;
use egui::text::{CCursor, LayoutJob, TextWrapping};
use egui::{Color32, FontId, Galley, Pos2, Rect, TextFormat, Vec2};
use std::sync::Arc;

/// Lines laid out per frame beyond the visible ones.
const MEASURE_BUDGET: usize = 512;

/// Everything that invalidates cached geometry.
#[derive(Clone, Copy, PartialEq)]
struct Key {
    font_size: f32,
    wrap_on: bool,
    wrap_width: f32,
    tab_size: usize,
    lang: syntax::Lang,
    revision: u64,
    theme_dark: bool,
}

struct Cell {
    galley: Option<Arc<Galley>>,
    rows: usize,
}

/// Cached document geometry: one visual row of height `row_h` per wrapped row.
pub struct Doc {
    key: Key,
    row_h: f32,
    cells: Vec<Cell>,
    /// Top y of each line, plus the total height at the end.
    ys: Vec<f32>,
    widest_col: usize,
}

pub fn new_doc() -> Doc {
    Doc {
        key: Key {
            font_size: -1.0,
            wrap_on: false,
            wrap_width: -1.0,
            tab_size: 0,
            lang: syntax::Lang::Plain,
            revision: u64::MAX,
            theme_dark: true,
        },
        row_h: 0.0,
        cells: Vec::new(),
        ys: Vec::new(),
        widest_col: 0,
    }
}

impl Doc {
    pub fn row_height(&self) -> f32 {
        self.row_h.max(1.0)
    }

    pub fn total_height(&self) -> f32 {
        self.ys.last().copied().unwrap_or(0.0).max(self.row_h)
    }

    pub fn widest_col(&self) -> usize {
        self.widest_col
    }

    pub fn line_count(&self) -> usize {
        self.cells.len()
    }

    /// Top y of a buffer line.
    pub fn y_of(&self, line: usize) -> f32 {
        self.ys.get(line).copied().unwrap_or_else(|| {
            self.cells.len().min(line) as f32 * self.row_h
        })
    }

    /// Last line whose top is above `y`.
    pub fn line_at_y(&self, y: f32) -> usize {
        match self.ys.binary_search_by(|v| v.partial_cmp(&y).unwrap_or(core::cmp::Ordering::Equal))
        {
            Ok(i) => i,
            Err(0) => 0,
            Err(i) => (i - 1).min(self.cells.len().saturating_sub(1)),
        }
    }

    /// Rows of one line (1 when not laid out yet).
    pub fn rows_of(&self, line: usize) -> usize {
        self.cells
            .get(line)
            .map(|c| c.rows.max(1))
            .unwrap_or(1)
    }

    /// Refresh the cache for this buffer and lay out the visible range.
    #[allow(clippy::too_many_arguments)]
    pub fn sync(
        &mut self,
        buf: &Buffer,
        ctx: &egui::Context,
        pal: &Palette,
        font_id: &FontId,
        glyph_w: f32,
        row_h: f32,
        wrap_on: bool,
        wrap_width: f32,
        first: usize,
        last: usize,
    ) {
        let key = Key {
            font_size: font_id.size,
            wrap_on,
            wrap_width,
            tab_size: buf.tab_size,
            lang: buf.lang,
            revision: buf.revision,
            theme_dark: pal.appearance == crate::theme::Scheme::Dark,
        };
        if self.key != key {
            self.key = key;
            self.cells.clear();
            self.widest_col = 0;
        }
        self.row_h = row_h;
        let n = buf.lines.len();
        self.cells.resize_with(n, || Cell {
            galley: None,
            rows: 1,
        });

        // visible lines first
        for i in first.min(n)..last.min(n) {
            self.measure(buf, ctx, pal, font_id, glyph_w, wrap_on, wrap_width, i);
        }
        // then a budget of the rest, so scrolling into unmeasured areas works
        let mut made = 0usize;
        let mut next = last.min(n);
        while made < MEASURE_BUDGET && next < n {
            if self.cells[next].galley.is_some() {
                next += 1;
                continue;
            }
            self.measure(buf, ctx, pal, font_id, glyph_w, wrap_on, wrap_width, next);
            next += 1;
            made += 1;
        }

        // cumulative tops
        self.ys.clear();
        self.ys.reserve(n + 1);
        let mut y = 0.0f32;
        for c in self.cells.iter() {
            self.ys.push(y);
            y += c.rows.max(1) as f32 * row_h;
        }
        self.ys.push(y);
    }

    fn measure(
        &mut self,
        buf: &Buffer,
        ctx: &egui::Context,
        pal: &Palette,
        font_id: &FontId,
        glyph_w: f32,
        wrap_on: bool,
        wrap_width: f32,
        i: usize,
    ) {
        if i >= self.cells.len() || self.cells[i].galley.is_some() {
            return;
        }
        let g = layout_line(buf, i, ctx, pal, font_id, glyph_w, wrap_on, wrap_width);
        let rows = g.rows.len().max(1);
        if !wrap_on {
            let cols = (g.size().x / glyph_w.max(0.01)).ceil() as usize;
            if cols > self.widest_col {
                self.widest_col = cols;
            }
        }
        self.cells[i] = Cell {
            galley: Some(g),
            rows,
        };
    }

    /// The laid-out line, if it has been measured.
    pub fn galley(&self, line: usize) -> Option<&Arc<Galley>> {
        self.cells.get(line).and_then(|c| c.galley.as_ref())
    }
}

/// Monospace advance width at this font size.
pub fn glyph_width(ctx: &egui::Context, font_id: &FontId) -> f32 {
    ctx.fonts_mut(|f| {
        let g = f.layout_no_wrap("MMMMMMMMMM".to_owned(), font_id.clone(), Color32::WHITE);
        g.size().x / 10.0
    })
}

/// Height of one visual row of text at this font size (with `line_spacing`
/// applied by the caller).
pub fn text_row_height(ctx: &egui::Context, font_id: &FontId) -> f32 {
    ctx.fonts_mut(|f| {
        let g = f.layout_no_wrap("Hxg".to_owned(), font_id.clone(), Color32::WHITE);
        g.rows.first().map(|r| r.row.size.y).unwrap_or(font_id.size * 1.4)
    })
}

/// Style one buffer line (syntax colours, tabs as spaces) into a layout job.
/// The lexer reports character offsets; so does the galley.
pub fn style_job(buf: &Buffer, line: usize, pal: &Palette, font_id: &FontId, glyph_w: f32) -> LayoutJob {
    let text = buf.line_text(line);
    let mut state = buf.lang;
    let chars: Vec<char> = text.chars().collect();
    let toks = syntax::tokenize(text, buf.lang, &mut state);
    let tab_w = buf.tab_size.max(1) as f32 * glyph_w;
    let mut job = LayoutJob {
        text: String::new(),
        ..Default::default()
    };
    let mut last = 0usize;
    for t in toks.iter() {
        let s = t.start.min(chars.len());
        let e = t.end.min(chars.len());
        if s > last {
            push(&mut job, &slice(&chars, last, s), font_id, pal.foreground, glyph_w, tab_w);
        }
        if e > s {
            push(
                &mut job,
                &slice(&chars, s, e),
                font_id,
                pal.token(t.scope),
                glyph_w,
                tab_w,
            );
        }
        last = e;
    }
    if last < chars.len() {
        push(
            &mut job,
            &slice(&chars, last, chars.len()),
            font_id,
            pal.foreground,
            glyph_w,
            tab_w,
        );
    }
    if job.text.is_empty() {
        job.append(" ", 0.0, fmt(font_id, pal.foreground));
    }
    job.break_on_newline = false;
    job
}

fn slice(chars: &[char], a: usize, b: usize) -> String {
    let a = a.min(chars.len());
    let b = b.max(a).min(chars.len());
    chars[a..b].iter().collect()
}

fn fmt(font_id: &FontId, color: Color32) -> TextFormat {
    TextFormat {
        font_id: font_id.clone(),
        color,
        ..Default::default()
    }
}

fn push(job: &mut LayoutJob, s: &str, font_id: &FontId, color: Color32, glyph_w: f32, tab_w: f32) {
    if s.is_empty() {
        return;
    }
    let f = fmt(font_id, color);
    if !s.contains('\t') {
        job.append(s, 0.0, f);
        return;
    }
    let n = (tab_w / glyph_w.max(0.01)).round().max(1.0) as usize;
    let gap = " ".repeat(n.min(64));
    for (i, part) in s.split('\t').enumerate() {
        if i > 0 {
            job.append(&gap, 0.0, f.clone());
        }
        if !part.is_empty() {
            job.append(part, 0.0, f.clone());
        }
    }
}

pub fn wrap_setting(wrap_on: bool, width: f32) -> TextWrapping {
    TextWrapping {
        max_width: if wrap_on { width.max(16.0) } else { f32::INFINITY },
        max_rows: usize::MAX,
        break_anywhere: true,
        overflow_character: None,
    }
}

pub fn layout_line(
    buf: &Buffer,
    line: usize,
    ctx: &egui::Context,
    pal: &Palette,
    font_id: &FontId,
    glyph_w: f32,
    wrap_on: bool,
    wrap_width: f32,
) -> Arc<Galley> {
    let mut job = style_job(buf, line, pal, font_id, glyph_w);
    job.wrap = wrap_setting(wrap_on, wrap_width);
    ctx.fonts_mut(|f| f.layout_job(job))
}

/// Character column of a pixel offset inside a laid-out line.
pub fn column_at(g: &Galley, dx: f32, dy: f32) -> usize {
    g.cursor_from_pos(Vec2::new(dx, dy)).index.0
}

/// Buffer position of a pixel offset inside a laid-out line.
pub fn pt_in_line(g: &Galley, dx: f32, dy: f32, line: usize) -> Pt {
    Pt::new(line, column_at(g, dx, dy))
}

/// Caret rectangle of a character column, in galley-local coordinates.
pub fn caret_rect(g: &Galley, col: usize, height: f32) -> Rect {
    let r = g.pos_from_cursor(CCursor::new(col));
    let mut rect = r;
    if rect.width() < 0.5 {
        rect.set_right(rect.left() + 1.0);
    }
    if height > 0.0 && (rect.height() - height).abs() > 0.5 {
        let cy = (rect.top() + rect.bottom()) * 0.5;
        rect.set_top(cy - height / 2.0);
        rect.set_bottom(cy + height / 2.0);
    }
    rect
}

/// Which visual row of the line a character column lands on.
pub fn row_of_col(g: &Galley, col: usize) -> usize {
    let lc = g.layout_from_cursor(CCursor::new(col));
    lc.row
}

/// Rectangles covering character range `a..b` of a laid-out line, in
/// galley-local coordinates. Wrapped lines give one rect per row.
pub fn range_rects(g: &Galley, a: usize, b: usize) -> Vec<Rect> {
    let mut out = Vec::new();
    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
    if hi <= lo {
        return out;
    }
    let mut start = 0usize;
    for pr in g.rows.iter() {
        let count = pr.char_count_including_newline().0;
        let end = start + count;
        let l = lo.max(start);
        let r = hi.min(end);
        if r > l {
            let left = if l == start {
                pr.rect_without_leading_space().left()
            } else {
                g.pos_from_cursor(CCursor::new(l)).left()
            };
            let right = if r == end {
                pr.rect().right()
            } else {
                g.pos_from_cursor(CCursor::new(r)).left()
            };
            let mut rect = Rect::from_min_max(Pos2::new(left, pr.rect().top()), Pos2::new(right.max(left), pr.rect().bottom()));
            if rect.width() < 1.0 {
                rect.set_right(rect.left() + 1.0);
            }
            out.push(rect);
        }
        start = end;
    }
    out
}

/// Origin of a laid-out line's row inside the document (for the minimap).
pub fn rows_of_line(g: &Galley) -> usize {
    g.rows.len().max(1)
}

pub const ATLAS_MAX_SIDE: usize = 2048;
