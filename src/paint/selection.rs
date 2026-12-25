//! Rectangle hit testing against visible rows and on-demand offscreen layouts.

use super::{
    column_at, glyph_width, style_job_text, wrap_setting, Cell, Doc, MAX_GLYPHS,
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
        let Some(key) = &self.key else {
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
                let text = &buf.lines()[line];
                let long = text.len() > MAX_GLYPHS;
                let column = if long && !key.wrap {
                    ((anchor.x.min(head.x).max(0.0) / glyph_w.max(1.0)) as usize)
                        .saturating_sub(8)
                        .min(buf.line_len(line))
                } else {
                    0
                };
                let (bytes, slice) = text.slice(column, MAX_GLYPHS);
                let display = slice.as_ref();
                let mut job = style_job_text(
                    display,
                    &[],
                    palette,
                    font,
                    glyph_w,
                    buf.tab_size,
                    &self.controls,
                );
                job.wrap = wrap_setting(key.wrap && !long, key.width);
                let columns = super::invisibles::columns(display, buf.tab_size, &self.controls);
                measured = Cell {
                    galley: ctx.fonts_mut(|fonts| fonts.layout_job(job)),
                    text: None,
                    width_columns: 0,
                    column,
                    columns,
                    len: display.chars().count(),
                    reaches_line_end: bytes.end == text.len(),
                    bytes,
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
            let preedit = self.preedit_on(line);
            let galley = preedit.map_or(&cell.galley, |preedit| &preedit.galley);
            for row in galley.rows
                .iter()
                .skip(first_row)
                .take(last_row.saturating_sub(first_row).saturating_add(1))
            {
                let point = |x| {
                    let rendered = column_at(
                        galley,
                        x - cell.column as f32 * glyph_w,
                        row.rect().center().y,
                    );
                    let rendered = preedit
                        .map_or(rendered, |preedit| preedit.document_column(rendered));
                    buf.snap_grapheme(Pt::new(line, cell.buffer_column(rendered)))
                };
                regions.push(Region::sel(point(anchor.x), point(head.x)));
            }
            line += 1;
        }
        regions
    }
}
