//! Caret movement and scrolling in document and viewport coordinates.

use crate::buffer::{Pt, Region};
use crate::ui::{App, Tab};

fn caret_y(tab: &Tab, point: Pt, row_h: f32) -> f32 {
    tab.doc.y_of(point.line)
        + tab.doc.galley(point.line).map_or(0.0, |galley| {
            crate::paint::caret_rect(galley, tab.doc.galley_column(point.line, point.col), row_h)
                .top()
                .max(0.0)
        })
}

impl App {
    /// Scroll so the caret is inside the viewport.
    pub fn scroll_to_caret(&mut self) {
        let view_h = self.view_h();
        let text_w = self.reg.text.width();
        let glyph_w = self.glyph_w;
        let Some(t) = self.tabs.get_mut(self.cur) else {
            return;
        };
        let head = t.buf.head();
        t.show_line(head.line);
        let row_h = self.row_h.max(1.0);
        let y = caret_y(t, head, row_h);
        let max = (t.doc.total_height().max(y + row_h) - view_h).max(0.0);
        if y < t.buf.scroll_y + row_h * 0.5 {
            t.buf.scroll_y = (y - row_h).max(0.0);
        } else if y + row_h > t.buf.scroll_y + view_h - row_h * 0.5 {
            t.buf.scroll_y = (y + row_h - view_h).min(max);
        }
        let x = t
            .doc
            .galley(head.line)
            .filter(|_| {
                (t.doc.visible_columns(head.line).start..=t.doc.visible_columns(head.line).end)
                    .contains(&head.col)
            })
            .map_or(head.col as f32 * glyph_w, |galley| {
                t.doc.column_offset(head.line) as f32 * glyph_w
                    + crate::paint::caret_rect(
                        galley,
                        t.doc.galley_column(head.line, head.col),
                        row_h,
                    )
                    .left()
            });
        if !text_w.is_finite() || text_w <= 0.0 {
            return;
        }
        if x < t.buf.scroll_x {
            t.buf.scroll_x = x.max(0.0);
        } else if x > t.buf.scroll_x + text_w - glyph_w * 2.0 {
            t.buf.scroll_x = (x - text_w + glyph_w * 2.0).max(0.0);
        }
    }

    pub(super) fn page(&mut self, forward: bool, extend: bool) {
        let page = self.view_h();
        let row_h = self.row_h.max(1.0);
        let dir = if forward { 1.0 } else { -1.0 };
        let Some(t) = self.tabs.get_mut(self.cur) else {
            return;
        };
        let last_line = t.buf.lines().len() - 1;
        let max = (t.doc.total_height() - page).max(0.0);
        t.buf.scroll_y = (t.buf.scroll_y + dir * page).clamp(0.0, max);
        let regions = t.buf.regions().iter().map(|region| {
            let head = region.head;
            let point = if t.doc.line_count() == t.buf.lines().len() {
                let y = caret_y(t, head, row_h) + dir * page;
                let line = t.doc.line_at_y(y);
                let col = if line == head.line && t.doc.rows_of(line) > 1 {
                    t.doc.galley(line).map_or(head.col, |galley| {
                        let x = crate::paint::caret_rect(galley, t.doc.galley_column(line, head.col), row_h).left();
                        let display_col = crate::paint::column_at(galley, x, y - t.doc.y_of(line) + row_h * 0.5);
                        t.doc.buffer_column(line, display_col)
                    })
                } else {
                    head.col
                };
                Pt::new(line, col)
            } else {
                let rows = (page / row_h).max(1.0) as isize;
                let step = if forward { rows } else { -rows };
                Pt::new(head.line.saturating_add_signed(step).min(last_line), head.col)
            };
            let point = t.buf.snap_grapheme(point);
            if extend {
                Region::sel(region.anchor, point)
            } else {
                Region::caret(point)
            }
        }).collect();
        t.buf.set_regions(regions);
        self.layout_dirty = true;
        self.scroll_to_caret();
    }

    pub(crate) fn scroll_page_or_edge(&mut self, forward: bool, edge: bool) {
        let page = self.view_h();
        let Some(t) = self.tabs.get_mut(self.cur) else {
            return;
        };
        let max = (t.doc.total_height() - page).max(0.0);
        t.buf.scroll_y = match (forward, edge) {
            (true, true) => max,
            (false, true) => 0.0,
            (true, false) => (t.buf.scroll_y + page).min(max),
            (false, false) => (t.buf.scroll_y - page).max(0.0),
        };
    }

    pub(crate) fn scroll_center_caret(&mut self) {
        let page = self.view_h();
        let row_h = self.row_h.max(1.0);
        let Some(t) = self.tabs.get_mut(self.cur) else {
            return;
        };
        let head = t.buf.head();
        t.show_line(head.line);
        let y = caret_y(t, head, row_h);
        let max = (t.doc.total_height() - page).max(0.0);
        t.buf.scroll_y = (y + (row_h - page) * 0.5).clamp(0.0, max);
    }

    pub(crate) fn goto_line(&mut self, line: usize) {
        self.goto_point(Pt::new(line, 0));
    }

    pub(crate) fn goto_point(&mut self, point: Pt) {
        let Some(t) = self.tabs.get_mut(self.cur) else {
            return;
        };
        let point = t.buf.clamp(point);
        t.show_line(point.line);
        let y = t.doc.y_of(point.line);
        t.buf.set_single_caret(point);
        t.buf.scroll_y = (y - 300.0).max(0.0);
        self.layout_dirty = true;
        if point.col != 0 {
            self.scroll_to_caret();
        }
    }

    pub(super) fn caret_edge(&mut self, to_end: bool, extend: bool) {
        let Some(t) = self.tabs.get_mut(self.cur) else {
            return;
        };
        let mut out = Vec::with_capacity(t.buf.regions().len());
        for r in t.buf.regions() {
            let line = r.head.line;
            let col = if to_end { t.buf.line_len(line) } else { 0 };
            let p = t.buf.clamp(Pt::new(line, col));
            out.push(if extend {
                Region::sel(r.anchor, p)
            } else {
                Region::caret(p)
            });
        }
        t.buf.set_regions(out);
        self.layout_dirty = true;
        self.scroll_to_caret();
    }

    pub(super) fn caret_word(&mut self, forward: bool, extend: bool, os: egui::os::OperatingSystem) {
        let Some(t) = self.tabs.get_mut(self.cur) else {
            return;
        };
        let mut out = Vec::with_capacity(t.buf.regions().len());
        for r in t.buf.regions() {
            let from = if !extend && !r.is_empty() {
                let rg = r.range();
                if forward {
                    rg.end
                } else {
                    rg.start
                }
            } else {
                r.head
            };
            let p = if !forward {
                t.buf
                    .word_before(from)
                    .map(|word| word.start)
                    .unwrap_or_else(|| {
                        if from.col == 0 && from.line > 0 {
                            Pt::new(from.line - 1, t.buf.line_len(from.line - 1))
                        } else {
                            Pt::new(from.line, 0)
                        }
                    })
            } else if os == egui::os::OperatingSystem::Windows {
                t.buf.next_word_start(from)
            } else {
                let line_end = t.buf.line_len(from.line);
                t.buf
                    .word_after(from)
                    .map(|word| word.end)
                    .unwrap_or_else(|| {
                        if from.col == line_end && from.line + 1 < t.buf.lines().len() {
                            Pt::new(from.line + 1, 0)
                        } else {
                            Pt::new(from.line, line_end)
                        }
                    })
            };
            let p = t.buf.snap_grapheme(p);
            out.push(if extend {
                Region::sel(r.anchor, p)
            } else {
                Region::caret(p)
            });
        }
        t.buf.set_regions(out);
        self.layout_dirty = true;
        self.scroll_to_caret();
    }

    pub fn select_document_edge(&mut self, to_end: bool, extend: bool) {
        let Some(t) = self.tabs.get_mut(self.cur) else {
            return;
        };
        let anchor = t.buf.regions().last().map_or_else(|| t.buf.head(), |region| region.anchor);
        let last = t.buf.lines().len().saturating_sub(1);
        let end = Pt::new(last, t.buf.line_len(last));
        let target = if to_end { end } else { Pt::new(0, 0) };
        t.buf.set_regions(vec![if extend {
            Region::sel(anchor, target)
        } else {
            Region::caret(target)
        }]);
        self.layout_dirty = true;
        self.scroll_to_caret();
    }

    pub(crate) fn move_paragraph(&mut self, forward: bool, extend: bool, os: egui::os::OperatingSystem) {
        use egui::os::OperatingSystem::{Mac, Nix};
        let Some(t) = self.tabs.get_mut(self.cur) else {
            return;
        };
        let last = t.buf.lines().len() - 1;
        let regions = t.buf.regions().iter().map(|region| {
            let head = region.head;
            let end = t.buf.line_len(head.line);
            let line = match (os, forward) {
                (Mac | Nix, true) if head.col < end => head.line,
                (Mac, false) if head.col > 0 => head.line,
                (Nix, false) => head.line.saturating_sub(1),
                (_, true) => (head.line + 1).min(last),
                (_, false) if head.col > 0 => head.line,
                (_, false) => head.line.saturating_sub(1),
            };
            let col = if forward && (matches!(os, Mac | Nix) || line == head.line) {
                t.buf.line_len(line)
            } else {
                0
            };
            let target = Pt::new(line, col);
            if extend { Region::sel(region.anchor, target) } else { Region::caret(target) }
        }).collect();
        t.buf.set_regions(regions);
        self.layout_dirty = true;
        self.scroll_to_caret();
    }

    /// Move every caret by rows / columns (⇧ extends the selection).
    pub fn move_caret_by(&mut self, dline: i32, dcol: i32, extend: bool) {
        let Some(t) = self.tabs.get_mut(self.cur) else {
            return;
        };
        let mut out = Vec::with_capacity(t.buf.regions().len());
        for r in t.buf.regions() {
            let mut p = if !extend && !r.is_empty() {
                let rg = r.range();
                if dcol < 0 {
                    rg.start
                } else {
                    rg.end
                }
            } else {
                r.head
            };
            if dcol != 0 && (extend || r.is_empty()) {
                p = t.buf.step_grapheme(p, dcol > 0);
            }
            if dline != 0 {
                let want = r.head.col;
                let last = t.buf.lines().len().saturating_sub(1);
                let line = if t.doc.line_count() == t.buf.lines().len() {
                    t.doc.next_visible(p.line, dline)
                } else {
                    p.line.saturating_add_signed(dline as isize).min(last)
                };
                p = Pt::new(line, want.min(t.buf.line_len(line)));
            }
            let p = t.buf.snap_grapheme(p);
            out.push(if extend {
                Region::sel(r.anchor, p)
            } else {
                Region::caret(p)
            });
        }
        t.buf.set_regions(out);
        let head = t.buf.head();
        t.buf.reveal = Some(head);
        self.layout_dirty = true;
        self.scroll_to_caret();
    }
}
