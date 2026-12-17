//! Controls and file labels for a local comparison tab.

use super::diff;
use crate::ui::App;
use egui::{Context, Label, RichText, Ui};

pub(super) fn show(app: &mut App, ui: &mut Ui, ctx: &Context) {
    let locale = app.locale;
    let pal = app.pal;
    let Some(comparison) = &mut app.file_comparison else {
        return;
    };
    let mut recompute = false;
    let wide = ui.available_width() >= diff::SIDE_BY_SIDE_MIN_WIDTH;
    ui.horizontal_wrapped(|ui| {
        ui.add_space(6.0);
        if ui.small_button(locale.text("compare-refresh")).clicked() {
            recompute = true;
        }
        if ui.small_button(locale.text("compare-swap")).clicked() {
            comparison.paths.swap(0, 1);
            recompute = true;
        }
        recompute |= ui
            .checkbox(
                &mut comparison.ignore_whitespace,
                locale.text("compare-ignore-whitespace"),
            )
            .changed();
        if ui
            .add_enabled_ui(wide, |ui| {
                ui.small_button(locale.text(if comparison.unified {
                    "git-side-by-side"
                } else {
                    "git-unified"
                }))
            })
            .inner
            .clicked()
        {
            comparison.unified = !comparison.unified;
        }
        if !recompute {
            if let Some(doc) = &comparison.document {
                ui.label(RichText::new(format!("+{}", doc.added)).color(pal.diff_added()));
                ui.label(RichText::new(format!("−{}", doc.removed)).color(pal.diff_removed()));
            }
        }
    });
    if recompute {
        app.refresh_file_comparison(ctx);
    }
    let comparison = app.file_comparison.as_ref().unwrap();
    let use_unified = comparison.unified || !wide;
    let [left, right] = comparison
        .paths
        .each_ref()
        .map(|path| path.display().to_string());
    let labels = [
        locale.with("compare-left-file", [("path", left.as_str().into())]),
        locale.with("compare-right-file", [("path", right.as_str().into())]),
    ];
    let has_diff = comparison
        .document
        .as_ref()
        .is_some_and(|doc| !doc.lines.is_empty());
    if use_unified || !has_diff {
        for label in &labels {
            ui.add(
                Label::new(RichText::new(label.as_ref()).size(11.0).color(pal.text_dim)).truncate(),
            )
            .on_hover_text(label.as_ref());
        }
    }
    if let Some(error) = &comparison.error {
        let error = locale.with("compare-error", [("error", error.as_str().into())]);
        ui.add(Label::new(RichText::new(error).color(pal.diff_removed())).wrap());
    } else if let Some(doc) = &comparison.document {
        if has_diff {
            let id = ui.make_persistent_id((
                "file-comparison",
                &comparison.paths,
                comparison.ignore_whitespace,
            ));
            diff::show(ui, doc, pal, id, [&labels[0], &labels[1]], use_unified);
        } else {
            ui.centered_and_justified(|ui| {
                ui.label(locale.text("compare-no-diff"));
            });
        }
    } else {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(locale.text("compare-working"));
        });
    }
}
