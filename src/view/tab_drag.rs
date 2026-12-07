//! Use the pinned tab component's stable responses to place a dragged tab.

use axeguiponent::TabItem;
use egui::{Id, PointerButton, Rect, Stroke, Ui};

pub(super) struct Drag {
    pub id: u64,
    pub target: usize,
    pub released: bool,
}

pub(super) fn show(ui: &Ui, tabs: &[TabItem<'_, u64>], bounds: Rect, clip: Rect) -> Option<Drag> {
    let ctx = ui.ctx();
    let pointer = ctx.input(|input| input.pointer.interact_pos())?;
    if !bounds.contains(pointer) {
        return None;
    }
    let id = Id::unique("axtext.tabs");
    let responses: Vec<_> = tabs
        .iter()
        .filter_map(|tab| {
            let body = ctx.read_response(id.with(("tab", tab.id)))?;
            let rect = ctx
                .read_response(body.id.with("close"))
                .map_or(body.rect, |close| body.rect.union(close.rect));
            Some((tab.id, body, rect))
        })
        .collect();
    let (moving, response, _) = responses.iter().find(|(_, response, _)| {
        response.dragged_by(PointerButton::Primary)
            || response.drag_stopped_by(PointerButton::Primary)
    })?;
    let others: Vec<_> = responses
        .iter()
        .filter(|(tab, _, _)| tab != moving)
        .collect();
    let target = others
        .iter()
        .take_while(|(_, _, rect)| pointer.x > rect.center().x)
        .count();
    let x = others
        .get(target)
        .map(|(_, _, rect)| rect.left())
        .or_else(|| others.last().map(|(_, _, rect)| rect.right()))?;
    ui.painter().with_clip_rect(clip).line_segment(
        [
            egui::pos2(x, clip.top() + 3.0),
            egui::pos2(x, clip.bottom() - 3.0),
        ],
        Stroke::new(2.0, ui.visuals().selection.stroke.color),
    );
    Some(Drag {
        id: *moving,
        target,
        released: response.drag_stopped_by(PointerButton::Primary),
    })
}
