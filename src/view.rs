//! Drawing: the chrome panels and the text area.
//!
//! `paint` runs during the frame from `eframe::App::ui`. The chrome (tab bar,
//! side bar, bottom panel, prompt line, status bar) is laid out with egui
//! panels; whatever is left over becomes the text area, which is painted by
//! hand from the cached galleys in `paint.rs`. Every interactive rect is stored
//! in `app.reg` for pointer hit testing in `ui/selection.rs`.
//!
//! Sizes and colours come from `theme.rs`; each number is listed in
//! `MECHANICS.md` with how it was measured.

pub(crate) mod about;
mod activity;
pub(crate) mod dialog;
mod diff;
mod editor;
mod file_comparison;
mod file_dialog;
mod git;
mod icons;
mod outline;
mod palette;
mod panels;
mod project_search;
pub(crate) mod settings;
mod sidebar;
mod status;
mod tab_drag;
mod tabs;
mod table_preview;
#[cfg(any(windows, test))]
mod title_bar;
pub(crate) mod widgets;
#[cfg(test)]
mod tests;

pub use editor::caret_rect;
pub(crate) use editor::gutter_width;

use crate::cmd::Cmd;
use crate::theme::Palette;
use crate::ui::{App, Reg, Tab};
use egui::{FontId, Frame, Margin, Stroke, StrokeKind};

pub fn paint(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    if app.source_control.confirm_init {
        // Block background text fields from consuming this frame's events
        // before the Git modal has been laid out.
        ui.disable();
        ctx.memory_mut(|memory| {
            if let Some(focused) = memory.focused() { memory.surrender_focus(focused); }
        });
    }
    if app.settings_prompt_open() || app.shortcut_capture_open() || app.about.is_some() {
        ui.disable();
    }
    app.reg = Reg::default();

    if cfg!(target_os = "macos") {
        tabs::tab_bar(app, ui, &ctx);
        if app.uses_in_window_menu() {
            menu_bar(app, ui, &ctx);
        }
    } else {
        #[cfg(windows)]
        title_bar::show(app, ui, &ctx);
        #[cfg(not(windows))]
        menu_bar(app, ui, &ctx);
        tabs::tab_bar(app, ui, &ctx);
    }
    app.sync_split();
    if app.settings_active() {
        app.draw_settings_toolbar(ui);
    } else {
        status::status_bar(app, ui, &ctx);
        activity::show(app, ui, &ctx);
        sidebar::show(app, ui, &ctx);
    }
    if !app.settings_form_open() {
        panels::bottom_panel(app, ui, &ctx);
        panels::prompt_line(app, ui, &ctx);
    }
    editor::editor(app, ui, &ctx);
    palette::overlay(app, &ctx);
    file_dialog::file_dialog(app, &ctx);
    app.draw_settings_confirmation(&ctx);
    app.draw_shortcut_capture(&ctx);
    app.draw_file_operation(&ctx);
    git::dialogs(app, &ctx);
    about::show(app, &ctx);
    #[cfg(windows)]
    title_bar::resize_edges(ui, &ctx);
}

fn menu_bar(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
    egui::Panel::top("axtext.menu")
        .frame(
            Frame::new()
                .fill(app.pal.tab_bar_bg)
                .inner_margin(Margin::symmetric(6, 2)),
        )
        .show(ui, |ui| {
            menu_items(app, ui, ctx, false);
        });
}

fn menu_items(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context, compact: bool) -> f32 {
    let pal = app.pal;
    let font = app.ui_font.clone();
    egui::MenuBar::new()
        .style(pal.menu_style())
        .config(egui::containers::menu::MenuConfig::new().style(pal.menu_style()))
        .ui(ui, |ui| {
            if compact {
                let label = egui::RichText::new(app.locale.text("menu-main")).font(font.clone());
                ui.menu_button(label, |ui| {
                    for &(id, commands) in crate::menu::GROUPS {
                        ui.menu_button(app.locale.text(id).into_owned(), |ui| {
                            command_buttons(app, ui, ctx, commands);
                        });
                    }
                });
            } else {
                for &(id, commands) in crate::menu::GROUPS {
                    let label = egui::RichText::new(app.locale.text(id)).font(font.clone());
                    ui.menu_button(label, |ui| command_buttons(app, ui, ctx, commands));
                }
            }
            ui.next_widget_position().x
        })
        .inner
}

fn command_buttons(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context, commands: &[Cmd]) {
    for cmd in commands {
        if matches!(cmd, Cmd::FileAction(crate::ui::file_actions::FileAction::Open)) {
            ui.separator();
        }
        let enabled = if let Cmd::FileAction(action) = cmd {
            app.file_action_enabled(*action)
        } else if app.settings_active() {
            cmd.available_in_settings_form()
                || (!app.settings_form_open() && cmd.available_in_settings())
        } else {
            app.available_command(cmd)
                && (!cmd.edits_document() || !app.tabs.get(app.cur).is_some_and(Tab::is_read_only))
        };
        if ui
            .add_enabled(
                enabled,
                egui::Button::new(app.locale.text(cmd.describe().0).into_owned())
                    .shortcut_text(app.settings.key_bindings.hint(cmd, ctx.os()).unwrap_or_default()),
            )
            .clicked()
        {
            ui.close();
            app.run(cmd.clone(), ctx);
        }
    }
}

fn mono(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Monospace)
}

fn outline_focused_button(ui: &egui::Ui, response: &egui::Response, pal: Palette) {
    if !response.has_focus() {
        return;
    }
    ui.painter().rect_stroke(
        response.rect,
        4.0,
        Stroke::new(1.0, pal.caret),
        StrokeKind::Inside,
    );
}
