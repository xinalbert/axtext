//! Virtualized rendering shared by local comparisons and Git patches.

use crate::diff::{Document, Kind};
use crate::theme::{self, Palette};
use egui::{pos2, Align2, FontId, Id, Margin, RichText, ScrollArea, Sense, Stroke, UiBuilder};

pub(super) const SIDE_BY_SIDE_MIN_WIDTH: f32 = 620.0;

pub(super) fn show(
    ui: &mut egui::Ui,
    doc: &Document,
    pal: Palette,
    id: Id,
    labels: [&str; 2],
    use_unified: bool,
) {
    if use_unified || ui.available_width() < SIDE_BY_SIDE_MIN_WIDTH {
        unified(ui, doc, pal, id);
        return;
    }
    let rect = ui.available_rect_before_wrap();
    let half = rect.width() / 2.0;
    let bounds = [
        rect.with_max_x(rect.left() + half - 1.0),
        rect.with_min_x(rect.left() + half + 1.0),
    ];
    let scroll_id = id.with("vertical");
    let y = ui
        .ctx()
        .data(|data| data.get_temp::<f32>(scroll_id))
        .unwrap_or(0.0);
    let mut next_y = y;
    for side in 0..2 {
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt(id.with(side))
                .max_rect(bounds[side]),
        );
        child.set_clip_rect(ui.clip_rect().intersect(bounds[side]));
        egui::Frame::new()
            .fill(theme::blend(pal.side_bar_bg, 0.65, pal.background))
            .inner_margin(Margin::symmetric(12, 5))
            .show(&mut child, |ui| {
                ui.set_width((bounds[side].width() - 24.0).max(0.0));
                ui.add(
                    egui::Label::new(RichText::new(labels[side]).size(11.0).color(pal.text_dim))
                        .truncate(),
                )
                .on_hover_text(labels[side]);
            });
        let row_h = 20.0;
        let content_w = (doc.max_columns as f32 * 7.3 + 70.0).max(child.available_width());
        let output = ScrollArea::both()
            .id_salt("diff-content")
            .vertical_scroll_offset(y)
            .auto_shrink([false, false])
            .show_rows(&mut child, row_h, doc.rows.len(), |ui, rows| {
                for index in rows {
                    let row = &doc.rows[index];
                    let line = row.heading.or(if side == 0 { row.old } else { row.new });
                    paint_line(ui, doc, line, side, content_w, row_h, pal);
                }
            });
        if ui.ctx().input(|input| {
            input
                .pointer
                .hover_pos()
                .is_some_and(|pos| bounds[side].contains(pos))
        }) || (output.state.clamped_offset().y - y).abs() > 0.5
        {
            next_y = output.state.clamped_offset().y;
        }
    }
    if (next_y - y).abs() > 0.1 {
        ui.ctx()
            .data_mut(|data| data.insert_temp(scroll_id, next_y));
        ui.ctx().request_repaint();
    }
    ui.painter().vline(
        rect.center().x,
        rect.y_range(),
        Stroke::new(1.0, theme::blend(pal.foreground, 0.1, pal.background)),
    );
    ui.advance_cursor_after_rect(rect);
}

fn paint_line(
    ui: &mut egui::Ui,
    doc: &Document,
    line: Option<usize>,
    side: usize,
    width: f32,
    height: f32,
    pal: Palette,
) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
    let Some(index) = line else {
        ui.painter().rect_filled(
            rect,
            0.0,
            theme::blend(pal.side_bar_bg, 0.45, pal.background),
        );
        return;
    };
    let line = &doc.lines[index];
    let color = match line.kind {
        Kind::Added => pal.diff_added(),
        Kind::Removed => pal.diff_removed(),
        Kind::Hunk => pal.support,
        _ => pal.foreground,
    };
    if matches!(line.kind, Kind::Added | Kind::Removed | Kind::Hunk) {
        ui.painter()
            .rect_filled(rect, 0.0, theme::blend(color, 0.1, pal.background));
    }
    if let Some(number) = if side == 0 { line.old } else { line.new } {
        ui.painter().text(
            pos2(rect.left() + 40.0, rect.center().y),
            Align2::RIGHT_CENTER,
            number,
            FontId::monospace(11.0),
            pal.text_dim,
        );
    }
    if matches!(line.kind, Kind::Added | Kind::Removed) {
        ui.painter().text(
            pos2(rect.left() + 47.0, rect.center().y),
            Align2::CENTER_CENTER,
            if line.kind == Kind::Added { "+" } else { "−" },
            FontId::monospace(10.0),
            color,
        );
    }
    let text = doc.side_content(index, side == 1).replace('\t', "    ");
    ui.painter().text(
        pos2(rect.left() + 54.0, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        FontId::monospace(12.0),
        color,
    );
}

fn unified(ui: &mut egui::Ui, doc: &Document, pal: Palette, id: Id) {
    let width = (doc.max_columns as f32 * 7.3 + 100.0).max(ui.available_width());
    ScrollArea::both()
        .id_salt(id.with("unified"))
        .auto_shrink([false, false])
        .show_rows(ui, 20.0, doc.lines.len(), |ui, rows| {
            for index in rows {
                let line = &doc.lines[index];
                let side = usize::from(line.kind != Kind::Removed);
                paint_line(ui, doc, Some(index), side, width, 20.0, pal);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_comparisons_paint_one_context_row_and_wide_panes_paint_both() {
        let doc = Document::parse("@@ -1,2 +1,2 @@\n common\n-old\n+new\n".into());
        let app = crate::ui::App::new(crate::prefs::Settings::default(), &[], None, None);
        for (width, expected) in [(500.0, 1), (900.0, 2)] {
            let ctx = egui::Context::default();
            let frame = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 420.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    let id = ui.make_persistent_id("comparison-test");
                    show(ui, &doc, app.pal, id, ["left.txt", "right.txt"], false);
                },
            );
            let count = frame.shapes.iter().filter(|clipped| {
                matches!(&clipped.shape, egui::Shape::Text(text) if text.galley.text() == "common")
            }).count();
            assert_eq!(count, expected);
            frame.drop_without_applying_deltas();
        }
    }
}
