//! Rectangle hit testing against visible rows and on-demand offscreen layouts.

use super::{
    column_at, glyph_width, line_slice, style_job_text, wrap_setting, Cell, Doc, MAX_GLYPHS,
};
use crate::buffer::{Buffer, Pt, Region};
use crate::theme::Palette;
use egui::{Context, FontId};

/// A screen row and horizontal content coordinate, including space past EOL.
#[derive(Clone, Copy)]
pub struct ColumnPoint {
    pub line: usize,
    pub row: usize,
    pub x: f32,
}

impl Doc {
    /// Map a rectangle through the same glyph positions used for painting.
    /// Offscreen rows are measured on demand, since the viewport cache is bounded.
    pub fn column_regions(
        &self,
        buf: &Buffer,
        ctx: &Context,
        palette: &Palette,
        font: &FontId,
        anchor: ColumnPoint,
        head: ColumnPoint,
    ) -> Vec<Region> {
        let Some(key) = self.key else {
            return Vec::new();
        };
        let glyph_w = glyph_width(ctx, font);
        let (first, last) = if (anchor.line, anchor.row) <= (head.line, head.row) {
            (anchor, head)
        } else {
            (head, anchor)
        };
        let mut regions = Vec::new();
        let mut line = first.line;
        while line <= last.line && line < buf.lines().len() {
            if let Some(hidden) = self.hidden_at(line) {
                line = hidden.end;
                continue;
            }
            let measured;
            let cell = if let Some(cell) = self.cells.get(&line) {
                cell
            } else {
                let text = buf.line_text(line);
                let long = text.len() > MAX_GLYPHS;
                let column = if long && !key.wrap {
                    ((anchor.x.min(head.x).max(0.0) / glyph_w.max(1.0)) as usize)
                        .saturating_sub(8)
                        .min(buf.line_len(line))
                } else {
                    0
                };
                let display = if long {
                    line_slice(text, column, MAX_GLYPHS)
                } else {
                    text
                };
                let mut job = style_job_text(display, &[], palette, font, glyph_w, buf.tab_size);
                job.wrap = wrap_setting(key.wrap && !long, key.width);
                let mut offset = 0;
                let columns = display.contains('\t').then(|| {
                    std::iter::once(0)
                        .chain(display.chars().map(|ch| {
                            offset += if ch == '\t' {
                                buf.tab_size.clamp(1, 64)
                            } else {
                                1
                            };
                            offset
                        }))
                        .collect()
                });
                measured = Cell {
                    galley: ctx.fonts_mut(|fonts| fonts.layout_job(job)),
                    column,
                    columns,
                    len: display.chars().count(),
                    pending_highlight: false,
                };
                &measured
            };
            let first_row = if line == first.line { first.row } else { 0 };
            let last_row = if line == last.line {
                last.row
            } else {
                usize::MAX
            };
            for row in cell
                .galley
                .rows
                .iter()
                .skip(first_row)
                .take(last_row.saturating_sub(first_row).saturating_add(1))
            {
                let point = |x| {
                    let rendered = column_at(
                        &cell.galley,
                        x - cell.column as f32 * glyph_w,
                        row.rect().center().y,
                    );
                    buf.snap_grapheme(Pt::new(line, cell.buffer_column(rendered)))
                };
                regions.push(Region::sel(point(anchor.x), point(head.x)));
            }
            line += 1;
        }
        regions
    }
}
