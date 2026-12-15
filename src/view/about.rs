use super::dialog;
use crate::diagnostics;
use crate::ui::{file_actions::launch_external, workspace::app_icon, App};
use egui::{Context, Id, RichText, TextureHandle};
use std::path::Path;

#[derive(Default)]
pub(crate) struct State {
    icon: Option<TextureHandle>,
    preview: Option<String>,
    feedback: Option<String>,
}

pub(super) fn show(app: &mut App, ctx: &Context) {
    let Some(state) = &mut app.about else { return };
    let locale = app.locale;
    let days = app.settings.log_retention_days.get();
    let pal = app.pal;
    let mut close = false;
    let mut result = Ok(());
    let response = dialog::show(
        ctx,
        pal,
        Id::unique("axtext.about"),
        locale.text("native-about"),
        |ui| {
            egui::ScrollArea::vertical()
                .max_height((ctx.content_rect().height() - 108.0).max(80.0))
                .show(ui, |ui| {
                    if let Some(report) = &state.preview {
                        ui.label(locale.text("about-privacy"));
                        ui.monospace(report);
                        ui.horizontal_wrapped(|ui| {
                            if ui.button(locale.text("about-copy")).clicked() {
                                ctx.copy_text(report.clone());
                                state.feedback = Some(locale.text("about-copied").into_owned());
                            }
                            if dialog::primary(ui, pal, locale.text("about-continue"), true) {
                                result = launch_external(
                                    Path::new(&diagnostics::issue_with_log(report)),
                                    false,
                                );
                            }
                        });
                    } else {
                        let icon = state.icon.get_or_insert_with(|| {
                            let data = app_icon();
                            let pixels = egui::ColorImage::from_rgba_unmultiplied(
                                [data.width as usize, data.height as usize],
                                &data.rgba,
                            );
                            ctx.load_texture(
                                "axtext.about.icon",
                                pixels,
                                egui::TextureOptions::LINEAR,
                            )
                        });
                        ui.horizontal(|ui| {
                            ui.image((icon.id(), egui::Vec2::splat(56.0)));
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(format!("axtext {}", env!("CARGO_PKG_VERSION")))
                                        .size(19.0)
                                        .strong(),
                                );
                                ui.label(format!(
                                    "{} · {}",
                                    std::env::consts::OS,
                                    std::env::consts::ARCH
                                ));
                            });
                        });
                        if ui.link(diagnostics::REPOSITORY).clicked() {
                            result = launch_external(Path::new(diagnostics::REPOSITORY), false);
                        }
                        ui.separator();
                        ui.label(locale.with("about-retention", [("days", days.to_string().into())]));
                        ui.horizontal_wrapped(|ui| {
                            if dialog::primary(ui, pal, locale.text("about-issue"), true) {
                                result = launch_external(Path::new(diagnostics::ISSUE), false);
                            }
                            if ui.button(locale.text("about-report")).clicked() {
                                state.feedback = None;
                                result = diagnostics::report()
                                    .map(|report| state.preview = Some(report));
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            if ui.button(locale.text("about-logs")).clicked() {
                                result = diagnostics::directory()
                                    .and_then(|dir| launch_external(dir, false));
                            }
                            if ui.button(locale.text("about-copy")).clicked() {
                                ctx.copy_text(diagnostics::summary());
                                state.feedback = Some(locale.text("about-copied").into_owned());
                            }
                        });
                    }
                    if let Err(error) = result {
                        state.feedback = Some(
                            locale
                                .with("about-error", [("error", error.to_string().into())])
                                .into_owned(),
                        );
                    }
                    if let Some(message) = &state.feedback {
                        ui.label(message);
                    }
                });
            dialog::actions(ui, |ui| {
                close = ui.button(locale.text("about-close")).clicked();
                if state.preview.is_some() && ui.button(locale.text("settings-back")).clicked() {
                    state.preview = None;
                    state.feedback = None;
                }
            });
        },
    );
    if close || response.should_close() {
        app.about = None;
        if !app.settings_form_open() && !app.source_control.diff_active && !app.tabs.is_empty() {
            app.focus_editor(ctx);
        }
    }
}
