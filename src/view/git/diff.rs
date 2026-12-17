//! Read-only comparison inside the editor area, with shared vertical scrolling.

use crate::theme::Palette;
use crate::ui::App;
use crate::view::icons::Icon;
use egui::{Align, Color32, Layout, RichText};

pub(in crate::view) fn added(pal: Palette) -> Color32 {
    pal.diff_added()
}

pub(in crate::view) fn removed(pal: Palette) -> Color32 {
    pal.diff_removed()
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
        let key = app
            .source_control
            .selected
            .as_ref()
            .map(|(change, staged)| (&change.path, *staged));
        let id = ui.make_persistent_id(("git-diff", key));
        crate::view::diff::show(
            ui,
            &doc,
            pal,
            id,
            [&left, &right],
            app.source_control.diff_unified,
        );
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::Document;
    use egui::{pos2, Rect};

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
