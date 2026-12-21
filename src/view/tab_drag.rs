//! Preview the drop order without touching document state until release.
use super::widgets::TabItem;
use egui::{Align2, CursorIcon, FontId, Id, PointerButton, Rect, Stroke, StrokeKind, Ui};

pub(super) struct Drag {
    pub id: u64,
    pub target: usize,
    pub released: bool,
    offset: egui::Vec2,
}

fn rect(ui: &Ui, id: Id) -> Option<Rect> {
    let body = ui.ctx().read_response(id)?.rect;
    Some(body.union(ui.ctx().read_response(id.with("close"))?.rect))
}

pub(super) fn preview(
    ui: &Ui,
    tabs: &mut [TabItem<'_, u64>],
    bounds: Rect,
    clip: Rect,
) -> Option<Drag> {
    let ctx = ui.ctx();
    let key = Id::unique("axtext.tabs");
    let widget = ctx.dragged_id().or_else(|| ctx.drag_stopped_id())?;
    let from = tabs
        .iter()
        .position(|tab| key.with(("tab", tab.id)) == widget)?;
    let (pointer, press, released, down, dt) = ui.input(|i| {
        (
            i.pointer.interact_pos(),
            i.pointer.press_origin(),
            i.pointer.button_released(PointerButton::Primary),
            i.pointer.primary_down(),
            i.stable_dt,
        )
    });
    let pointer = pointer?;
    if !down && !released {
        return None;
    }
    let moving = rect(ui, widget)?;
    let offset_id = widget.with("grab-offset");
    let started = ctx.drag_started_id() == Some(widget);
    let offset = ctx.data_mut(|data| {
        if let Some(origin) = press {
            if started {
                data.insert_temp(offset_id, origin - moving.min);
            }
        }
        data.get_temp::<egui::Vec2>(offset_id)
            .unwrap_or(moving.size() * 0.5)
    });
    let id = tabs[from].id;
    let mut target = from;
    if bounds.contains(pointer) {
        // Previous responses reflect the preview order. Rebuild the original
        // centers so a stationary pointer cannot oscillate between slots.
        let rects = tabs
            .iter()
            .map(|t| rect(ui, key.with(("tab", t.id))))
            .collect::<Option<Vec<_>>>()?;
        let left = rects.iter().map(|r| r.left()).fold(f32::INFINITY, f32::min);
        let right = rects
            .iter()
            .map(|r| r.right())
            .fold(f32::NEG_INFINITY, f32::max);
        let gap = if tabs.len() > 1 {
            (right - left - rects.iter().map(|r| r.width()).sum::<f32>()) / (tabs.len() - 1) as f32
        } else {
            0.0
        };
        let mut x = left;
        target = 0;
        for (index, r) in rects.iter().enumerate() {
            if index != from && pointer.x > x + r.width() * 0.5 {
                target += 1;
            }
            x += r.width() + gap;
        }
        if from < target {
            tabs[from..=target].rotate_left(1);
        }
        if from > target {
            tabs[target..=from].rotate_right(1);
        }
        // Reserve the component's add button at the trailing edge.
        let edge = clip.right() - 28.0 - ui.spacing().item_spacing.x;
        let speed = if left < clip.left() - 1.0 && pointer.x < clip.left() + 32.0 {
            1.0
        } else if right > edge + 1.0 && pointer.x > edge - 32.0 {
            -1.0
        } else {
            0.0
        };
        if down && speed != 0.0 {
            ui.scroll_with_delta_animation(
                egui::vec2(speed * 600.0 * dt.min(0.05), 0.0),
                egui::style::ScrollAnimation::none(),
            );
            ctx.request_repaint();
        }
    }
    Some(Drag {
        id,
        target,
        released,
        offset,
    })
}

impl Drag {
    pub fn paint(
        &self,
        ui: &Ui,
        tab: &TabItem<'_, u64>,
        clip: Rect,
        font: FontId,
        pal: crate::theme::Palette,
    ) {
        if self.released {
            return;
        }
        let key = Id::unique("axtext.tabs").with(("tab", self.id));
        let Some(slot) = rect(ui, key) else { return };
        let Some(pos) = ui.input(|i| i.pointer.interact_pos()) else {
            return;
        };
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        let painter = ui.painter().with_clip_rect(clip);
        painter.rect_filled(slot, 0.0, pal.tab_bar_bg);
        painter.rect_filled(slot.shrink(2.0), 4.0, pal.caret.gamma_multiply(0.18));
        let ghost = Rect::from_min_size(pos - self.offset, slot.size());
        let painter = ui
            .ctx()
            .layer_painter(egui::LayerId::new(egui::Order::Tooltip, key));
        painter.rect(
            ghost,
            5.0,
            pal.tab_active_bg,
            Stroke::new(1.5, pal.caret),
            StrokeKind::Inside,
        );
        let text = ghost.shrink2(egui::vec2(8.0, 0.0));
        painter
            .with_clip_rect(text.with_max_x(text.right() - 14.0))
            .text(
                text.left_center(),
                Align2::LEFT_CENTER,
                tab.label,
                font.clone(),
                pal.foreground,
            );
        painter.text(
            ghost.right_center() - egui::vec2(11.0, 0.0),
            Align2::CENTER_CENTER,
            if tab.dirty { "●" } else { "×" },
            font,
            pal.caret,
        );
    }
}
