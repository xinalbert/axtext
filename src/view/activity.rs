//! A fixed activity rail remains available when the sidebar is collapsed.

use super::icons::{self, Icon};
use crate::{cmd::Cmd, theme, ui::App};
use egui::{vec2, Frame, Margin, Sense};

pub(super) fn show(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
    let pal = app.pal;
    egui::Panel::left("axtext.activity")
        .exact_size(theme::ACTIVITY_BAR_WIDTH)
        .resizable(false)
        .show_separator_line(false)
        .frame(
            Frame::new()
                .fill(theme::blend(pal.tab_bar_bg, 0.4, pal.side_bar_bg))
                .inner_margin(Margin::ZERO),
        )
        .show(ui, |ui| {
            ui.add_space(4.0);
            let selected_git = app.settings.git_enabled && app.source_control.open;
            let selected_search = app.project_search.open;
            for (icon, label, selected, action) in [
                (
                    Icon::Files,
                    app.locale.text("git-files"),
                    app.side_open && !selected_git && !selected_search,
                    0,
                ),
                (Icon::Search, app.locale.text("cmd-find-in-files"), app.side_open && selected_search, 1),
                (
                    Icon::Git,
                    app.locale.text("cmd-show-git"),
                    app.side_open && selected_git,
                    2,
                ),
            ] {
                if action == 2 && !app.settings.git_enabled {
                    continue;
                }
                let response = activity_button(ui, icon, &label, selected, pal);
                if action == 2 {
                    let count = app.source_control.changed_file_count();
                    if count > 0 {
                        icons::badge(
                            ui,
                            response.rect.right_center() + vec2(-9.0, 8.0),
                            count,
                            pal,
                        );
                    }
                }
                if response.clicked() {
                    match action {
                        0 => {
                            app.close_project_search(ctx);
                            app.side_open = !selected;
                            app.source_control.open = false;
                        }
                        1 if selected => {
                            app.close_project_search(ctx);
                            app.side_open = false;
                        }
                        1 => app.run(Cmd::FindInFiles, ctx),
                        _ if selected => app.side_open = false,
                        _ => app.show_source_control(ctx),
                    }
                }
            }
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                if activity_button(
                    ui,
                    Icon::Settings,
                    &app.locale.text("cmd-open-settings"),
                    false,
                    pal,
                )
                .clicked()
                {
                    app.run(Cmd::OpenSettings, ctx);
                }
            });
        });
}

fn activity_button(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    active: bool,
    pal: theme::Palette,
) -> egui::Response {
    let rect = ui.allocate_space(vec2(theme::ACTIVITY_BAR_WIDTH, 44.0)).1;
    let response = ui.interact(
        rect,
        egui::Id::unique("axtext.activity").with(icon as u8),
        Sense::click(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::accesskit::Role::Tab, ui.is_enabled(), active, label)
    });
    if response.hovered() {
        ui.painter().rect_filled(
            rect.shrink(4.0),
            5.0,
            theme::blend(pal.foreground, 0.06, pal.side_bar_bg),
        );
    }
    if active {
        ui.painter().rect_filled(
            rect.with_max_x(rect.left() + 2.0).shrink2(vec2(0.0, 7.0)),
            0.0,
            pal.support,
        );
    }
    icon.paint(
        ui,
        rect.center(),
        if active || response.hovered() {
            pal.foreground
        } else {
            pal.text_dim
        },
        24.0,
    );
    super::outline_focused_button(ui, &response, pal);
    response.on_hover_text(label)
}
