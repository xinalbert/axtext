//! Read-only comparison inside the editor area, with shared vertical scrolling.

use crate::theme::{self, Palette};
use crate::ui::App;
use crate::view::icons::Icon;
use egui::{pos2, Align2, Color32, FontId, Margin, RichText, ScrollArea, Sense, Stroke};
use crate::git::diff::{Document, Kind};
use egui::{Align, Layout, UiBuilder};

pub(in crate::view) fn added(pal: Palette) -> Color32 {
    theme::hex(if pal.appearance == crate::theme::Scheme::Dark {
        0xa6da95
    } else {
        0x247234
    })
}

pub(in crate::view) fn removed(pal: Palette) -> Color32 {
    theme::hex(if pal.appearance == crate::theme::Scheme::Dark {
        0xf38ba8
    } else {
        0xad2336
    })
}

pub(crate) fn show(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
    let pal = app.pal;
    let locale = app.locale;
    let mut open = false;
    let document = app.source_control.diff.clone();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.add_space(10.0);
        let path = app
            .source_control
            .selected
            .as_ref()
            .map(|(change, _)| change.path.display().to_string())
            .unwrap_or_default();
        ui.add(egui::Label::new(RichText::new(path).size(12.0).color(pal.text_dim)).truncate());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(8.0);
            open = Icon::Open
                .button(ui, pal, &locale.text("git-open-file"), true)
                .clicked();
            if ui
                .small_button(locale.text(if app.source_control.diff_unified {
                    "git-side-by-side"
                } else {
                    "git-unified"
                }))
                .clicked()
            {
                app.source_control.diff_unified = !app.source_control.diff_unified;
            }
            if let Some(doc) = &document {
                ui.label(
                    RichText::new(format!("−{}", doc.removed))
                        .size(11.0)
                        .color(removed(pal)),
                );
                ui.label(
                    RichText::new(format!("+{}", doc.added))
                        .size(11.0)
                        .color(added(pal)),
                );
            }
        });
    });
    if let Some(error) = &app.source_control.error {
        ui.add(egui::Label::new(RichText::new(error).color(removed(pal))).wrap());
    }
    if app.source_control.foreground_busy() {
        ui.spinner();
    }
    let Some(doc) = document else { return };
    if doc.lines.is_empty() {
        ui.centered_and_justified(|ui| {
            ui.label(locale.text("git-no-diff"));
        });
    } else if app.source_control.diff_unified || ui.available_width() < 620.0 {
        unified(ui, &doc, pal);
    } else {
        let staged = app
            .source_control
            .selected
            .as_ref()
            .is_some_and(|(_, staged)| *staged);
        let left = locale.text(if staged {
            "git-original-head"
        } else {
            "git-original-index"
        });
        let right = locale.text(if staged { "git-staged" } else { "git-worktree" });
        let rect = ui.available_rect_before_wrap();
        let half = rect.width() / 2.0;
        let bounds = [
            rect.with_max_x(rect.left() + half - 1.0),
            rect.with_min_x(rect.left() + half + 1.0),
        ];
        let key = app
            .source_control
            .selected
            .as_ref()
            .map(|(change, staged)| (change.path.clone(), *staged));
        let scroll_id = ui.make_persistent_id(("git-diff-scroll", &key));
        let y = ui
            .ctx()
            .data(|data| data.get_temp::<f32>(scroll_id))
            .unwrap_or(0.0);
        let mut next_y = y;
        for side in 0..2 {
            let mut child = ui.new_child(
                UiBuilder::new()
                    .id_salt(("git-diff-pane", side, &key))
                    .max_rect(bounds[side]),
            );
            child.set_clip_rect(ui.clip_rect().intersect(bounds[side]));
            egui::Frame::new()
                .fill(theme::blend(pal.side_bar_bg, 0.65, pal.background))
                .inner_margin(Margin::symmetric(12, 5))
                .show(&mut child, |ui| {
                    ui.set_width((bounds[side].width() - 24.0).max(0.0));
                    ui.label(
                        RichText::new(if side == 0 {
                            left.as_ref()
                        } else {
                            right.as_ref()
                        })
                        .size(11.0)
                        .color(pal.text_dim),
                    );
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
                        paint_line(ui, &doc, line, side, content_w, row_h, pal);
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
            ctx.request_repaint();
        }
        ui.painter().vline(
            rect.center().x,
            rect.y_range(),
            Stroke::new(1.0, theme::blend(pal.foreground, 0.1, pal.background)),
        );
        ui.advance_cursor_after_rect(rect);
    }
    if open {
        if let (Some(snapshot), Some((change, _))) =
            (&app.source_control.snapshot, &app.source_control.selected)
        {
            let path = snapshot.root.join(&change.path);
            app.open_path(&path, ctx);
        }
    }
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
        Kind::Added => added(pal),
        Kind::Removed => removed(pal),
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
    let text = doc.content(index).replace('\t', "    ");
    ui.painter().text(
        pos2(rect.left() + 54.0, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        FontId::monospace(12.0),
        color,
    );
}

fn unified(ui: &mut egui::Ui, doc: &Document, pal: Palette) {
    let width = (doc.max_columns as f32 * 7.3 + 100.0).max(ui.available_width());
    ScrollArea::both()
        .id_salt("git-diff-unified")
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
    use egui::Rect;

    #[test]
    fn both_comparison_panes_follow_vertical_scroll_from_either_side() {
        let ctx = egui::Context::default();
        let mut app = App::new(crate::prefs::Settings::default(), &[], None, None);
        app.pal.apply(&ctx);
        let text = format!(
            "@@ -1,300 +1,300 @@\n{}",
            (1..=300)
                .map(|index| format!(" context_{index}\n"))
                .collect::<String>()
        );
        app.source_control.diff = Some(std::sync::Arc::new(Document::parse(text)));
        app.source_control.diff_active = true;
        let mut time = 0.0;
        let mut render = |app: &mut App, events| {
            time += 1.0 / 30.0;
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1000.0, 600.0),
                    )),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    show(app, ui, &ctx);
                },
            )
        };
        render(&mut app, vec![]).drop_without_applying_deltas();
        for x in [200.0, 800.0] {
            render(
                &mut app,
                vec![
                    egui::Event::PointerMoved(pos2(x, 300.0)),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0.0, -300.0),
                        source: egui::MouseWheelSource::Wheel,
                        phase: egui::TouchPhase::Move,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            )
            .drop_without_applying_deltas();
            let mut output = render(&mut app, vec![]);
            for _ in 0..12 {
                output = render(&mut app, vec![]);
            }
            let mut panes = [Vec::new(), Vec::new()];
            for shape in &output.shapes {
                if let egui::epaint::Shape::Text(text) = &shape.shape {
                    if text.galley.text().starts_with("context_")
                        && shape.clip_rect.contains(text.pos)
                    {
                        panes[usize::from(text.pos.x > 500.0)].push(text.galley.text().to_owned());
                    }
                }
            }
            assert!(!panes[0].is_empty());
            assert_ne!(panes[0][0], "context_1");
            assert_eq!(panes[0], panes[1]);
            output.drop_without_applying_deltas();
        }
    }
}
