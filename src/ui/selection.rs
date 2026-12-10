//! Mouse selection gestures. Geometry belongs to Doc; Buffer owns the regions.

use super::{App, Intent, Pt, TEXT_PAD};
use crate::{paint, theme};
use egui::{Context, Modifiers, PointerButton, Pos2};

#[cfg(test)]
mod tests;

pub(super) struct ColumnDrag {
    anchor: paint::ColumnPoint,
    started: bool,
}

impl App {
    /// A pixel position inside the text area as a buffer position.
    pub fn pt_at(&self, pos: Pos2) -> Option<Pt> {
        let t = self.tabs.get(self.cur)?;
        let b = &t.buf;
        let y = pos.y - self.reg.text.min.y + b.scroll_y;
        let line = t.doc.line_at_y(y);
        let g = t.doc.galley(line)?;
        let column = t.doc.column_offset(line);
        let scroll_x = if self.settings.wrap_enabled() && !b.fast_layout {
            0.0
        } else {
            b.scroll_x
        };
        let dx = pos.x - self.reg.text.min.x + scroll_x - column as f32 * self.glyph_w;
        let dy = (y - t.doc.y_of(line)).max(0.0);
        let gutter = crate::view::gutter_width(self.glyph_w, b.lines().len());
        let mut point = paint::pt_in_line(g, dx - gutter - TEXT_PAD, dy, line);
        point.col = t.doc.buffer_column(line, point.col);
        Some(b.snap_grapheme(point))
    }

    pub(super) fn on_pointer_button(
        &mut self,
        pos: Pos2,
        pressed: bool,
        button: PointerButton,
        time: f64,
        modifiers: Modifiers,
        ctx: &Context,
    ) {
        if !pressed {
            if button == PointerButton::Primary && self.dragging {
                self.update_drag(pos, ctx);
                self.dragging = false;
                self.column_drag = None;
            }
            return;
        }
        if self.overlay.is_some() && self.reg.palette.contains(pos) {
            return;
        }
        if self.reg.minimap.contains(pos) && button == PointerButton::Primary {
            let fraction = (pos.y - self.reg.minimap.top()) / self.reg.minimap.height().max(1.0);
            self.intents.push(Intent::MinimapClick(fraction));
            return;
        }
        if !self.reg.text.contains(pos) || pos.x < self.reg.text.left() + 16.0 {
            return;
        }
        let Some(point) = self.pt_at(pos) else { return };
        if button == PointerButton::Secondary {
            if self
                .buf()
                .is_some_and(|buffer| !buffer.regions().iter().any(|r| r.range().contains(&point)))
            {
                self.intents.push(Intent::MoveCaret(point, false));
            }
            return;
        }
        if button != PointerButton::Primary {
            return;
        }
        self.focus_editor(ctx);
        self.dragging = true;
        let same_click = time - self.click_time < 0.45
            && self.drag_press.distance(pos) <= theme::CLICK_SPACING
            && point.line == self.click_line;
        self.drag_press = pos;
        self.drag_base = Some(point);
        self.column_drag = if modifiers.alt {
            self.column_point(pos).map(|anchor| ColumnDrag {
                anchor,
                started: false,
            })
        } else {
            None
        };
        if self.column_drag.is_some() {
            self.click_count = 0;
            self.intents.push(if modifiers.shift {
                Intent::BeginDrag(point)
            } else {
                Intent::AddCaret(point)
            });
            return;
        }
        if modifiers.shift {
            self.intents.push(Intent::MoveCaret(point, true));
            return;
        }
        self.click_count = if same_click {
            self.click_count % 3 + 1
        } else {
            1
        };
        self.click_time = time;
        self.click_line = point.line;
        let range = match self.click_count {
            2 => self.buf().and_then(|buffer| buffer.word_at(point)),
            3 => self.buf().map(|buffer| {
                Pt::new(point.line, 0)..Pt::new(point.line, buffer.line_len(point.line))
            }),
            _ => None,
        };
        if let Some(range) = range {
            self.drag_base = Some(range.start);
            self.intents.push(Intent::BeginDrag(range.start));
            self.intents.push(Intent::MoveCaret(range.end, true));
        } else {
            self.intents.push(Intent::BeginDrag(point));
        }
    }

    fn column_point(&self, position: Pos2) -> Option<paint::ColumnPoint> {
        let tab = self.tabs.get(self.cur)?;
        let y = (position.y - self.reg.text.top() + tab.buf.scroll_y).max(0.0);
        let line = tab
            .doc
            .line_at_y(y)
            .min(tab.buf.lines().len().saturating_sub(1));
        let local_y = y - tab.doc.y_of(line);
        let row = tab
            .doc
            .galley(line)
            .and_then(|galley| {
                galley
                    .rows
                    .iter()
                    .enumerate()
                    .min_by(|(_, a), (_, b)| {
                        let distance = |rect: egui::Rect| {
                            (local_y - local_y.clamp(rect.top(), rect.bottom())).abs()
                        };
                        distance(a.rect()).total_cmp(&distance(b.rect()))
                    })
                    .map(|(index, _)| index)
            })
            .unwrap_or_else(|| {
                ((local_y / tab.doc.row_height()).max(0.0) as usize)
                    .min(tab.doc.rows_of(line).saturating_sub(1))
            });
        let scroll_x = if self.settings.wrap_enabled() && !tab.buf.fast_layout {
            0.0
        } else {
            tab.buf.scroll_x
        };
        let gutter = crate::view::gutter_width(self.glyph_w, tab.buf.lines().len());
        Some(paint::ColumnPoint {
            line,
            row,
            x: position.x - self.reg.text.left() - gutter - TEXT_PAD + scroll_x,
        })
    }

    pub(super) fn update_drag(&mut self, position: Pos2, ctx: &Context) {
        if !self.dragging || !self.reg.text.is_positive() {
            return;
        }
        if let Some(drag) = &mut self.column_drag {
            drag.started |= position.distance(self.drag_press) >= 3.0;
            if !drag.started {
                return;
            }
            let anchor = drag.anchor;
            let clamped = self.reg.text.clamp(position);
            let Some(head) = self.column_point(clamped) else {
                return;
            };
            let tab = &self.tabs[self.cur];
            let regions =
                tab.doc
                    .column_regions(&tab.buf, ctx, &self.pal, &self.font_id, anchor, head);
            if !regions.is_empty() {
                self.intents.push(Intent::SelectRegions(regions));
            }
        } else if position.distance(self.drag_press) >= 1.0 && self.reg.text.contains(position) {
            if let Some(point) = self.pt_at(position) {
                self.intents.push(Intent::DragTo(point));
            }
        }
    }

    /// Continue extending at an edge while the mouse is held outside the pane.
    pub(super) fn scroll_column_drag(&mut self, ctx: &Context) {
        if !self.dragging || self.column_drag.as_ref().is_none_or(|drag| !drag.started) {
            return;
        }
        let Some(position) = ctx.input(|input| input.pointer.hover_pos()) else {
            return;
        };
        let rect = self.reg.text;
        if !rect.is_positive() {
            return;
        }
        let distance = position.y - position.y.clamp(rect.top(), rect.bottom());
        if distance == 0.0 {
            return;
        }
        let dt = ctx.input(|input| input.stable_dt).clamp(0.001, 0.05);
        let tab = &mut self.tabs[self.cur];
        let max = (tab.doc.total_height() - rect.height()).max(0.0);
        let scroll = (tab.buf.scroll_y + distance.clamp(-160.0, 160.0) * 12.0 * dt).clamp(0.0, max);
        if scroll == tab.buf.scroll_y {
            return;
        }
        tab.buf.scroll_y = scroll;
        self.update_drag(position, ctx);
        let actions = std::mem::take(&mut self.intents);
        self.apply_intents(&actions);
        ctx.request_repaint();
    }
}
