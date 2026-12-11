//! Open errors and file operation confirmations.

use super::dialog;
use crate::ui::{App, FileDialog, Prompt};
use egui::Id;

pub(super) fn file_dialog(app: &mut App, ctx: &egui::Context) {
    use crate::file_io::{Encoding, InvalidText, LineEnding};
    use egui::containers::menu::{MenuButton, MenuConfig};

    let Some(dialog) = app.file_dialog() else {
        return;
    };
    let locale = app.locale;
    let cancel = locale.text("cancel");
    let id = Id::unique("axtext.file_dialog");
    let pal = app.pal;
    match dialog {
        FileDialog::OpenError { path, error } => {
            let invalid_text = error
                .get_ref()
                .and_then(|cause| cause.downcast_ref::<InvalidText>());
            let response = dialog::show(ctx, pal, id, locale.text("file-open-error"), |ui| {
                ui.add(egui::Label::new(crate::ui::file_name(path)).truncate())
                    .on_hover_text(path.display().to_string());
                if let Some(InvalidText(encoding)) = invalid_text {
                    ui.label(locale.with(
                        "file-invalid-encoding",
                        [("encoding", encoding.label().into())],
                    ));
                } else {
                    ui.label(error.to_string());
                }
                dialog::actions(ui, |ui| {
                    let done = dialog::primary(ui, pal, locale.text("done"), true);
                    let retry = if invalid_text.is_some() {
                        MenuButton::new(locale.text("file-open-with-encoding"))
                            .config(MenuConfig::new().style(pal.menu_style()))
                            .ui(ui, |ui| {
                                let selected = Encoding::ALL
                                    .into_iter()
                                    .find(|encoding| ui.button(encoding.label()).clicked());
                                if selected.is_some() {
                                    ui.close();
                                }
                                selected
                            })
                            .1
                            .and_then(|response| response.inner)
                    } else {
                        None
                    };
                    (done, retry)
                })
            });
            let (done, retry) = response.inner;
            if done || retry.is_some() || response.should_close() {
                app.finish_open_error(retry, ctx);
            }
        }
        FileDialog::Conflict {
            path,
            same_file,
            exists,
        } => {
            let title = if same_file {
                "file-changed"
            } else {
                "file-exists"
            };
            let response = dialog::show(ctx, pal, id, locale.text(title), |ui| {
                ui.label(path.display().to_string());
                dialog::actions(ui, |ui| {
                    let action = if exists { "file-overwrite" } else { "file-recreate" };
                    if dialog::primary(ui, pal, locale.text(action), true) {
                        return Some(0);
                    }
                    if ui.button(locale.text("cmd-save-as").into_owned()).clicked() {
                        return Some(1);
                    }
                    ui.button(cancel.as_ref()).clicked().then_some(2)
                })
            });
            match response.inner {
                Some(0) => app.confirm_write(ctx),
                Some(1) => app.conflict_save_as(ctx),
                Some(2) => app.cancel_save_conflict(),
                _ if response.should_close() => app.cancel_save_conflict(),
                _ => {}
            }
        }
        FileDialog::Reload => {
            let response = dialog::show(ctx, pal, id, locale.text("file-reload-title"), |ui| {
                ui.label(locale.text("file-reload-body").into_owned());
                dialog::actions(ui, |ui| (
                    dialog::primary(ui, pal, locale.text("file-reload"), true),
                    ui.button(cancel.as_ref()).clicked(),
                ))
            });
            if response.inner.0 || response.inner.1 || response.should_close() {
                app.finish_reload(response.inner.0, ctx);
            }
        }
        FileDialog::Format => {
            let readonly = app.tabs[app.cur].is_read_only();
            let response = dialog::show(ctx, pal, id, locale.text("file-format"), |ui| {
                let menu = || MenuConfig::new().style(pal.menu_style());
                let mut close = false;
                ui.add_enabled_ui(!readonly, |ui| {
                    MenuButton::new(locale.text("file-format-convert-encoding"))
                        .config(menu())
                        .ui(ui, |ui| {
                            for encoding in Encoding::ALL {
                                if ui.button(encoding.label()).clicked() {
                                    app.convert_encoding(encoding);
                                    close = true;
                                    ui.close();
                                }
                            }
                        });
                    MenuButton::new(locale.text("file-format-convert-ending"))
                        .config(menu())
                        .ui(ui, |ui| {
                            for ending in LineEnding::ALL {
                                if ui.button(ending.label()).clicked() {
                                    app.convert_line_ending(ending);
                                    close = true;
                                    ui.close();
                                }
                            }
                        });
                });
                if app.buf().is_some_and(|buffer| buffer.path.is_some()) {
                    MenuButton::new(locale.text("file-format-reopen"))
                        .config(menu())
                        .ui(ui, |ui| {
                            for encoding in Encoding::ALL {
                                if ui.button(encoding.label()).clicked() {
                                    app.request_reload(Some(encoding), ctx);
                                    close = true;
                                    ui.close();
                                }
                            }
                        });
                }
                MenuButton::new(locale.text("file-format-open"))
                    .config(menu())
                    .ui(ui, |ui| {
                        for encoding in Encoding::ALL {
                            if ui.button(encoding.label()).clicked() {
                                app.open_prompt(Prompt::OpenEncoded(encoding), ctx);
                                close = true;
                                ui.close();
                            }
                        }
                    });
                let done = dialog::actions(ui, |ui| {
                    dialog::primary(ui, pal, locale.text("done"), true)
                });
                close || done
            });
            if response.inner || response.should_close() {
                app.set_file_format_open(false);
            }
        }
        FileDialog::Close(tab) => {
            let response = dialog::show(ctx, pal, id, locale.text("file-save-changes"), |ui| {
                ui.label(tab.display_name(locale));
                dialog::actions(ui, |ui| {
                    if dialog::primary(ui, pal, locale.text("cmd-save"), !tab.is_saving()) {
                        return Some(0);
                    }
                    if ui
                        .add_enabled(!tab.is_saving(), egui::Button::new(locale.text("discard").into_owned()))
                        .clicked()
                    {
                        return Some(1);
                    }
                    ui.button(cancel.as_ref()).clicked().then_some(2)
                })
            });
            match response.inner {
                Some(0) => app.finish_close(false, ctx),
                Some(1) => app.finish_close(true, ctx),
                Some(2) => app.cancel_close(),
                _ if response.should_close() => app.cancel_close(),
                _ => {}
            }
        }
    }
}
