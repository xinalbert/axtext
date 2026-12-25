//! Text layout: syntax-styled layout jobs, soft-wrap geometry and hit-testing.
//!
//! Wrapping uses egui's own text layout — the same mechanism the studied editor
//! uses for soft-wrap: a buffer line laid out with a `max_width` comes back as
//! several visual rows, and only the first row of a paragraph carries a line
//! number in the gutter.
//!
//! Laying out a whole large file every frame would be far too slow, so each
//! line's galley is cached within the viewport. A text edit invalidates changed
//! rows and any syntax highlighting that depends on them.

use crate::buffer::{Buffer, Pt};
use crate::grammars::highlight::{Highlight, Span};
use crate::grammars::Catalog;
use crate::theme::Palette;
use egui::text::{CCursor, LayoutJob, TextWrapping};
use egui::{Color32, FontId, Galley, Pos2, Rect, TextFormat, Vec2};
use std::ops::Range;
use std::sync::Arc;
use std::time::Instant;

mod invisibles;
mod preedit;
mod selection;
use invisibles::Controls;
pub use selection::ColumnPoint;

const EXTRA_ROWS: usize = 24;
const MAX_GLYPHS: usize = 4096;

#[derive(Clone, PartialEq)]
struct Key {
    font: FontId,
    glyph_width: f32,
    pixels_per_point: f32,
    wrap: bool,
    width: f32,
    tab_size: usize,
    revision: u64,
    palette: Palette,
    plain: bool,
    controls: Controls,
}

struct Cell {
    galley: Arc<Galley>,
    text: Option<crate::buffer::WeakRow>,
    width_columns: usize,
    column: usize,
    bytes: Range<usize>,
    columns: Option<Vec<usize>>,
    len: usize,
    reaches_line_end: bool,
    pending_highlight: bool,
}

impl Cell {
    fn galley_column(&self, column: usize) -> usize {
        let local = column.saturating_sub(self.column).min(self.len);
        self.columns.as_ref().map_or(local, |cols| cols[local])
    }

    fn buffer_column(&self, rendered: usize) -> usize {
        let local = if let Some(cols) = &self.columns {
            match cols.binary_search(&rendered) {
                Ok(exact) => exact,
                Err(after) if after == cols.len() => self.len,
                Err(after) => {
                    let before = after - 1;
                    if rendered - cols[before] < cols[after] - rendered {
                        before
                    } else {
                        after
                    }
                }
            }
        } else {
            rendered.min(self.len)
        };
        self.column + local
    }
}

struct WrapHeight {
    rows: usize,
    text: crate::buffer::WeakRow,
}

/// The glyph cache is bounded by the viewport. Measured wrap heights are stored independently.
#[derive(Default)]
pub struct Doc {
    key: Option<Key>,
    controls: Controls,
    row_h: f32,
    lines: usize,
    cells: std::collections::BTreeMap<usize, Cell>,
    preedit: Option<preedit::Preedit>,
    extra_rows: std::collections::BTreeMap<usize, WrapHeight>,
    row_offsets: Vec<(usize, usize)>,
    widest_col: usize,
    hidden: Vec<std::ops::Range<usize>>,
    grammar_scope: Option<String>,
    highlight: Option<Highlight>,
}

pub fn new_doc() -> Doc {
    Doc::default()
}

impl Doc {
    pub fn configure_invisibles(&mut self, settings: &crate::prefs::Settings) {
        self.controls = Controls::from(settings);
    }

    pub fn row_height(&self) -> f32 {
        self.row_h.max(1.0)
    }

    pub fn total_height(&self) -> f32 {
        self.y_of(self.lines).max(self.row_height())
    }

    pub fn widest_col(&self) -> usize {
        self.widest_col
    }

    pub fn line_count(&self) -> usize {
        self.lines
    }

    pub fn set_folds(&mut self, folds: &[std::ops::Range<usize>]) {
        let mut hidden: Vec<std::ops::Range<usize>> = Vec::new();
        for fold in folds {
            if let Some(last) = hidden.last_mut().filter(|last| fold.start < last.end) {
                last.end = last.end.max(fold.end);
            } else {
                hidden.push(fold.clone());
            }
        }
        if self.hidden != hidden {
            self.hidden = hidden;
            self.rebuild_offsets();
        }
    }

    pub fn y_of(&self, line: usize) -> f32 {
        let hidden: usize = self
            .hidden
            .iter()
            .take_while(|range| range.start < line)
            .map(|range| range.end.min(line) - range.start)
            .sum();
        let index = self.row_offsets.partition_point(|&(at, _)| at < line);
        let additional = self
            .row_offsets
            .get(index.wrapping_sub(1))
            .map_or(0, |&(_, offset)| offset);
        let preedit_rows = self.preedit.as_ref()
            .filter(|preedit| preedit.line < line)
            .map_or(0, |preedit| preedit.extra_rows);
        (line - hidden + additional).saturating_add_signed(preedit_rows) as f32 * self.row_height()
    }

    pub fn line_at_y(&self, y: f32) -> usize {
        if self.lines == 0 {
            return (y.max(0.0) / self.row_height()) as usize;
        }
        let y = y.clamp(
            0.0,
            (self.total_height() - self.row_height() * 0.5).max(0.0),
        );
        let mut low = 0;
        let mut high = self.lines;
        while low + 1 < high {
            let middle = (low + high) / 2;
            if self.y_of(middle) <= y {
                low = middle;
            } else {
                high = middle;
            }
        }
        low
    }

    fn hidden_at(&self, line: usize) -> Option<&std::ops::Range<usize>> {
        let position = self.hidden.partition_point(|range| range.end <= line);
        self.hidden
            .get(position)
            .filter(|range| range.contains(&line))
    }

    pub fn visible_lines(&self, y: f32, height: f32) -> Vec<usize> {
        let mut lines = Vec::new();
        let mut line = self.line_at_y(y);
        let end = y + height;
        while line < self.lines && (lines.is_empty() || self.y_of(line) < end) {
            if let Some(hidden) = self.hidden_at(line) {
                line = hidden.end;
            } else {
                lines.push(line);
                line += 1;
            }
        }
        lines
    }

    pub fn next_visible(&self, from: usize, dir: i32) -> usize {
        let last = self.lines.saturating_sub(1);
        let target = from.saturating_add_signed(dir as isize).min(last);
        if let Some(hidden) = self.hidden_at(target) {
            if dir < 0 {
                hidden.start - 1
            } else if hidden.end <= last {
                hidden.end
            } else {
                from
            }
        } else {
            target
        }
    }

    pub fn rows_of(&self, line: usize) -> usize {
        if let Some(preedit) = self.preedit_on(line) {
            return preedit.galley.rows.len().max(1);
        }
        self.extra_rows
            .get(&line)
            .map_or(1, |height| height.rows + 1)
    }

    fn rebuild_offsets(&mut self) {
        let mut total = 0;
        self.row_offsets = self
            .extra_rows
            .iter()
            .filter(|(line, _)| self.hidden_at(**line).is_none())
            .map(|(&line, height)| {
                total += height.rows;
                (line, total)
            })
            .collect();
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sync(
        &mut self,
        buf: &Buffer,
        grammar: Option<(&Catalog, &str)>,
        ctx: &egui::Context,
        palette: &Palette,
        font: &FontId,
        glyph_width: f32,
        row_height: f32,
        wrap: bool,
        width: f32,
        plain: bool,
        scroll: Vec2,
        height: f32,
    ) {
        self.preedit = None;
        let key = Key {
            font: font.clone(),
            glyph_width,
            pixels_per_point: ctx.pixels_per_point(),
            wrap,
            width,
            tab_size: buf.tab_size,
            revision: buf.revision(),
            palette: *palette,
            plain,
            controls: self.controls.clone(),
        };
        let grammar = grammar.filter(|_| !plain);
        let scope = grammar.map(|(_, scope)| scope);
        let grammar_changed = self.grammar_scope.as_deref() != scope;
        let mut unchanged_syntax = usize::MAX;
        if grammar_changed {
            self.grammar_scope = scope.map(str::to_owned);
            self.highlight = grammar
                .and_then(|(catalog, scope)| catalog.session(scope))
                .map(Highlight::new);
        } else if self.key.as_ref().is_some_and(|old| old.revision != key.revision) {
            if let Some(highlight) = &mut self.highlight {
                unchanged_syntax = highlight.retain_unchanged(buf);
            }
        }
        if self.key.as_ref() != Some(&key) || grammar_changed {
            let revision = key.revision;
            let same_layout = !grammar_changed && self.key.take().is_some_and(|mut old| {
                old.revision = revision;
                old == key
            });
            self.key = Some(key);
            if same_layout {
                self.cells.retain(|&line, cell| {
                    line < unchanged_syntax && buf.lines().get(line).is_some_and(|text| {
                        cell.text.as_ref().is_some_and(|old| old.matches(text))
                    })
                });
                self.extra_rows.retain(|line, height| {
                    // Lexical highlighting affects color only, so wrap heights
                    // can keep using their row identity below a syntax change.
                    buf.lines().get(*line).is_some_and(|text| height.text.matches(text))
                });
            } else {
                self.cells.clear();
                self.extra_rows.clear();
            }
            self.rebuild_offsets();
            self.widest_col = self.cells.values().map(|cell| cell.width_columns).max().unwrap_or(0);
        }
        self.row_h = row_height;
        self.lines = buf.lines().len();
        let mut changed = false;
        let initial_line = if self.cells.is_empty() && self.row_offsets.is_empty() {
            (scroll.y / self.row_height()) as usize
        } else {
            self.line_at_y(scroll.y)
        };
        let visible = self.visible_lines(scroll.y, height + EXTRA_ROWS as f32 * row_height);
        if let (Some(&first), Some(&last)) = (visible.first(), visible.last()) {
            self.cells
                .retain(|line, _| (first.saturating_sub(EXTRA_ROWS)..=last).contains(line));
        }
        let highlight_started = Instant::now();
        for line in visible {
            let text = &buf.lines()[line];
            let long = text.len() > MAX_GLYPHS;
            let clip = long && !wrap;
            let column = if clip {
                ((scroll.x / glyph_width.max(1.0)) as usize)
                    .saturating_sub(8)
                    .min(buf.line_len(line))
            } else {
                0
            };
            if self
                .cells
                .get(&line)
                .is_some_and(|cell| cell.column == column && !cell.pending_highlight)
            {
                continue;
            }
            let (bytes, slice) = text.slice(column, MAX_GLYPHS);
            let display = slice.as_ref();
            let len = display.chars().count();
            let spans = self.highlight
                .as_mut()
                .filter(|_| !long)
                .map(|highlight| highlight.spans(buf, line, highlight_started, MAX_GLYPHS));
            let pending_highlight = spans.as_ref().is_some_and(Option::is_none);
            if pending_highlight {
                ctx.request_repaint();
            }
            let mut job = style_job_text(
                display,
                spans.as_ref().and_then(Option::as_deref).unwrap_or_default(),
                palette,
                font,
                glyph_width,
                buf.tab_size,
                &self.controls,
            );
            job.wrap = wrap_setting(wrap && !long, width);
            let galley = ctx.fonts_mut(|fonts| fonts.layout_job(job));
            let width_columns = if clip {
                buf.line_len(line)
            } else if !wrap || long {
                (galley.size().x / glyph_width.max(0.01)).ceil() as usize
            } else {
                0
            };
            self.widest_col = self.widest_col.max(width_columns);
            let extra = galley.rows.len().saturating_sub(1);
            if extra > 0 {
                let text = text.downgrade().expect("only short lines wrap");
                let previous = self
                    .extra_rows
                    .insert(line, WrapHeight { rows: extra, text });
                changed |= previous.is_none_or(|height| height.rows != extra);
            } else {
                changed |= self.extra_rows.remove(&line).is_some();
            }
            let columns = invisibles::columns(display, buf.tab_size, &self.controls);
            self.cells.insert(
                line,
                Cell {
                    galley,
                    text: text.downgrade(),
                    width_columns,
                    column,
                    reaches_line_end: bytes.end == text.len(),
                    bytes,
                    columns,
                    len,
                    pending_highlight,
                },
            );
        }
        if changed {
            self.rebuild_offsets();
            let now = self.line_at_y(scroll.y);
            if now < initial_line && !self.cells.contains_key(&now) {
                ctx.request_repaint();
            }
        }
    }

    pub fn galley(&self, line: usize) -> Option<&Arc<Galley>> {
        if let Some(preedit) = self.preedit_on(line) {
            return Some(&preedit.galley);
        }
        self.cells.get(&line).map(|cell| &cell.galley)
    }

    pub fn column_offset(&self, line: usize) -> usize {
        self.cells.get(&line).map_or(0, |cell| cell.column)
    }

    pub fn visible_columns(&self, line: usize) -> std::ops::Range<usize> {
        self.cells
            .get(&line)
            .map_or(0..0, |cell| cell.column..cell.column + cell.len)
    }

    /// The original UTF-8 bytes represented by this line's galley.
    pub fn visible_bytes(&self, line: usize) -> Range<usize> {
        self.cells.get(&line).map_or(0..0, |cell| cell.bytes.clone())
    }

    /// Visible rectangles for a document range on one logical line.
    pub fn range_rects_on_line(&self, line: usize, range: &Range<Pt>, glyph_w: f32) -> Vec<Rect> {
        let Some(cell) = self.cells.get(&line) else {
            return Vec::new();
        };
        let galley = self.galley(line).unwrap_or(&cell.galley);
        let columns = self.visible_columns(line);
        let first = if line == range.start.line { range.start.col } else { columns.start };
        let last = if line == range.end.line { range.end.col } else { columns.end };
        let last = self.galley_column(line, last);
        let mut rects = range_rects(galley, self.galley_column(line, first), last);
        if line < range.end.line && cell.reaches_line_end {
            let end = caret_rect(galley, last, 0.0);
            let right = end.left() + glyph_w;
            if let Some(rect) = rects.last_mut() {
                rect.set_right(rect.right().max(right));
            } else {
                rects.push(end.with_max_x(right));
            }
        }
        rects
    }

    pub fn galley_column(&self, line: usize, column: usize) -> usize {
        let Some(cell) = self.cells.get(&line) else {
            return column;
        };
        let rendered = cell.galley_column(column);
        self.preedit_on(line)
            .map_or(rendered, |preedit| preedit.display_column(rendered))
    }

    pub fn buffer_column(&self, line: usize, rendered: usize) -> usize {
        let Some(cell) = self.cells.get(&line) else {
            return rendered;
        };
        let column = self
            .preedit_on(line)
            .map_or(rendered, |preedit| preedit.document_column(rendered));
        cell.buffer_column(column)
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
/// TextMate ranges use UTF-8 bytes. Appending slices preserves galley columns.
fn style_job_text(
    text: &str,
    spans: &[Span],
    pal: &Palette,
    font_id: &FontId,
    glyph_w: f32,
    tab_size: usize,
    controls: &Controls,
) -> LayoutJob {
    let tab_w = tab_size.max(1) as f32 * glyph_w;
    let mut job = LayoutJob {
        text: String::new(),
        ..Default::default()
    };
    let mut last = 0usize;
    for span in spans {
        let Some(before) = text.get(last..span.start) else {
            continue;
        };
        let Some(token) = text.get(span.start..span.end) else {
            continue;
        };
        push(&mut job, before, font_id, pal.foreground, glyph_w, tab_w, controls, pal);
        push(&mut job, token, font_id, pal.token(span.scope), glyph_w, tab_w, controls, pal);
        last = span.end;
    }
    push(&mut job, &text[last..], font_id, pal.foreground, glyph_w, tab_w, controls, pal);
    if job.text.is_empty() {
        job.append(" ", 0.0, fmt(font_id, pal.foreground));
    }
    job.break_on_newline = false;
    job
}

fn fmt(font_id: &FontId, color: Color32) -> TextFormat {
    TextFormat {
        font_id: font_id.clone(),
        color,
        ..Default::default()
    }
}

#[allow(clippy::too_many_arguments)]
fn push(job: &mut LayoutJob, s: &str, font_id: &FontId, color: Color32, glyph_w: f32, tab_w: f32, controls: &Controls, palette: &Palette) {
    if s.is_empty() {
        return;
    }
    let f = fmt(font_id, color);
    let n = (tab_w / glyph_w.max(0.01)).round().max(1.0) as usize;
    let mut start = 0;
    for (at, ch) in s.char_indices() {
        let label = controls.label(ch);
        if ch != '\t' && label.is_none() { continue; }
        if start < at { job.append(&s[start..at], 0.0, f.clone()); }
        if ch == '\t' {
            job.append(&" ".repeat(n.min(64)), 0.0, f.clone());
        } else if let Some(label) = label {
            job.append(&label, 0.0, fmt(font_id, controls.color.unwrap_or(palette.invalid)));
        }
        start = at + ch.len_utf8();
    }
    if start < s.len() { job.append(&s[start..], 0.0, f); }
}

pub fn wrap_setting(wrap_on: bool, width: f32) -> TextWrapping {
    TextWrapping {
        max_width: if wrap_on { width.max(16.0) } else { f32::INFINITY },
        max_rows: usize::MAX,
        break_anywhere: false,
        overflow_character: None,
    }
}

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
        if end >= hi {
            break;
        }
        start = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs::Settings;

    #[test]
    fn wrap_geometry_and_tab_columns_stay_in_document_coordinates() {
        let settings = Settings::default();
        let buffer = Buffer::from_text("\talpha beta gamma delta epsilon\nsecond", &settings);
        let context = egui::Context::default();
        let palette = Palette::new(crate::theme::Scheme::Dark);
        let font = FontId::monospace(14.0);
        let mut document = new_doc();
        context
            .run_ui(egui::RawInput::default(), |_| {
                let advance = glyph_width(&context, &font);
                let row = text_row_height(&context, &font);
                document.sync(
                    &buffer, None, &context, &palette, &font, advance, row, true, advance * 12.0,
                    false, Vec2::ZERO, 400.0,
                );
                assert!(document.rows_of(0) > 1);
                assert_eq!(document.line_at_y(document.y_of(1) + row * 0.5), 1);
                assert_eq!(document.galley_column(0, 1), 4);
                assert_eq!(document.buffer_column(0, 4), 1);
                let galley = document.galley(0).unwrap();
                let column = document.galley_column(0, 19);
                let rect = caret_rect(galley, column, row);
                let snapped = column_at(galley, rect.left() - 0.01, rect.center().y);
                assert_eq!(document.buffer_column(0, snapped), 19);
            })
            .drop_without_applying_deltas();
    }

    #[test]
    fn soft_wrap_prefers_word_boundaries_over_splitting_words() {
        let context = egui::Context::default();
        let font = FontId::monospace(14.0);
        context.run_ui(egui::RawInput::default(), |_| {
            let advance = glyph_width(&context, &font);
            let mut job = LayoutJob::single_section(
                "alpha bravo charlie".to_owned(),
                TextFormat::simple(font.clone(), Color32::WHITE),
            );
            job.wrap = wrap_setting(true, advance * 8.5);
            let galley = context.fonts_mut(|fonts| fonts.layout_job(job));
            let first_row: String = galley.rows[0].glyphs.iter().map(|glyph| glyph.chr).collect();
            assert_eq!(first_row.trim_end(), "alpha");
        }).drop_without_applying_deltas();
    }
}
