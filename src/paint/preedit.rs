//! Temporary layout for the editor's inline IME text.

use super::{caret_rect, Doc};
use crate::buffer::{byte_at_col, Pt};
use egui::{text::LayoutJob, Context, Galley, Rect, TextFormat};
use std::{ops::Range, sync::Arc};

pub(super) struct Preedit {
    pub(super) line: usize,
    pub(super) galley: Arc<Galley>,
    pub(super) extra_rows: isize,
    replaced: Range<usize>,
    inserted: usize,
    cursor: usize,
}

impl Preedit {
    pub(super) fn display_column(&self, column: usize) -> usize {
        if column >= self.replaced.end {
            self.replaced.start + self.inserted + (column - self.replaced.end)
        } else {
            column.min(self.replaced.start)
        }
    }

    pub(super) fn document_column(&self, column: usize) -> usize {
        let end = self.replaced.start + self.inserted;
        if column >= end {
            self.replaced.end + (column - end)
        } else {
            column.min(self.replaced.start)
        }
    }
}

impl Doc {
    pub(super) fn preedit_on(&self, line: usize) -> Option<&Preedit> {
        self.preedit.as_ref().filter(|preedit| preedit.line == line)
    }

    pub(crate) fn set_preedit(
        &mut self,
        ctx: &Context,
        range: Range<Pt>,
        text: &str,
        cursor: Option<usize>,
        format: TextFormat,
    ) {
        let line = range.start.line;
        let Some(cell) = self.cells.get(&line) else {
            return;
        };
        if text.is_empty()
            || range.start.line != range.end.line
            || !(cell.column..=cell.column + cell.len).contains(&range.start.col)
        {
            return;
        }
        let replaced = cell.galley_column(range.start.col)..cell.galley_column(range.end.col);
        let source = &cell.galley.job;
        // An empty document line has a synthetic space in its normal layout.
        let end = if cell.len == 0 { 0 } else { source.text.len() };
        let prefix = 0..byte_at_col(&source.text, replaced.start);
        let suffix = byte_at_col(&source.text, replaced.end)..end;
        let mut job = LayoutJob {
            wrap: source.wrap.clone(),
            break_on_newline: source.break_on_newline,
            ..Default::default()
        };
        append_sections(&mut job, source, prefix);
        job.append(text, 0.0, format);
        append_sections(&mut job, source, suffix);

        let galley = ctx.fonts_mut(|fonts| fonts.layout_job(job));
        let inserted = text.chars().count();
        self.preedit = Some(Preedit {
            line,
            extra_rows: galley.rows.len().max(1) as isize - cell.galley.rows.len().max(1) as isize,
            galley,
            cursor: replaced.start + cursor.unwrap_or(inserted).min(inserted),
            replaced,
            inserted,
        });
    }

    pub(crate) fn preedit_caret(&self, line: usize) -> Option<Rect> {
        let preedit = self.preedit_on(line)?;
        Some(caret_rect(
            &preedit.galley,
            preedit.cursor,
            self.row_height(),
        ))
    }
}

fn append_sections(job: &mut LayoutJob, source: &LayoutJob, range: Range<usize>) {
    for section in &source.sections {
        let start = section.byte_range.start.0.max(range.start);
        let end = section.byte_range.end.0.min(range.end);
        if start < end {
            job.append(&source.text[start..end], 0.0, section.format.clone());
        }
    }
}
