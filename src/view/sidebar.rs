pub(super) mod icons;

use self::icons::Icon;
use crate::theme::{self, Palette};
use crate::ui::file_actions::{FileAction, Target};
use crate::ui::{App, SideRow};
use egui::{
    accesskit::Role, pos2, vec2, Color32, Context, FontId, Frame, Margin, Painter, Popup, Rect,
    Response, ScrollArea, Sense, Stroke, Ui, WidgetInfo,
};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

enum Action {
    Click(usize),
    Command(Target, FileAction),
}

pub(super) fn show(app: &mut App, ui: &mut Ui, ctx: &Context) {
    if !app.side_open {
        return;
    }
    let pal = app.pal;
    let max_width =
        (ui.available_width() * theme::SIDEBAR_MAX_FRACTION).min(theme::SIDEBAR_MAX_WIDTH);
    let panel = egui::Panel::left("side")
        .default_size(app.side_width)
        .size_range(theme::SIDEBAR_MIN_WIDTH.min(max_width)..=max_width)
        .show_separator_line(false)
        .frame(
            Frame::new()
                .fill(pal.side_bar_bg)
                .inner_margin(Margin::symmetric(8, 0)),
        )
        .show(ui, |ui| {
            ui.add_space(8.0);
            if app.project_search.open {
                super::project_search::show(app, ui, ctx);
                return None;
            }
            if app.settings.git_enabled && app.source_control.open {
                super::git::sidebar(app, ui, ctx);
                return None;
            }
            let mut add_folder = false;
            ui.horizontal(|ui| {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(app.locale.text("git-files"))
                        .size(11.0)
                        .strong()
                        .color(pal.text_dim),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    add_folder = super::icons::Icon::Plus
                        .button(ui, pal, &app.locale.text("cmd-open-folder"), true)
                        .clicked();
                });
            });
            if add_folder {
                app.run(crate::cmd::Cmd::OpenFolder(None), ctx);
            }
            let current = app
                .buf()
                .and_then(|buffer| buffer.path.as_deref())
                .map(absolute_path);
            let open_files: HashSet<_> = app
                .tabs
                .iter()
                .filter_map(|tab| tab.buf.path.as_deref())
                .map(absolute_path)
                .collect();
            let mut selected = None;
            ScrollArea::vertical()
                .id_salt("side_tree")
                .auto_shrink([false, false])
                .show_rows(
                    ui,
                    theme::SIDEBAR_ROW_HEIGHT,
                    app.side_rows.len(),
                    |ui, range| {
                        for index in range {
                            let row = app.side_rows[index].clone();
                            let path = absolute_path(&row.path);
                            let active = !row.dir && current.as_ref() == Some(&path);
                            let opened = !row.dir && open_files.contains(&path);
                            let response = draw_row(
                                ui,
                                &row,
                                &app.folders[row.root],
                                active,
                                opened,
                                pal,
                                app.settings
                                    .git_enabled
                                    .then(|| {
                                        app.source_control.decoration(
                                            &row.path,
                                            row.dir,
                                            &app.folders[row.root],
                                        )
                                    })
                                    .flatten(),
                                app.locale,
                            );
                            if response.clicked() {
                                if row.dir {
                                    response.request_focus();
                                }
                                selected = Some(Action::Click(index));
                            }
                            let target = Target {
                                path: row.path.clone(),
                                root: Some(app.folders[row.root].clone()),
                            };
                            if response.secondary_clicked() {
                                app.file_actions.selected = Some(target.clone());
                                app.edit_focus = false;
                                response.request_focus();
                            }
                            Popup::context_menu(&response)
                                .style(pal.menu_style())
                                .show(|ui| {
                                    app.file_actions.selected = Some(target.clone());
                                    for action in FileAction::ALL {
                                        if matches!(
                                            action,
                                            FileAction::CopyPath | FileAction::Rename
                                        ) {
                                            ui.separator();
                                        }
                                        if action == FileAction::RemoveRoot
                                            && !(row.depth == 0 && row.dir)
                                        {
                                            continue;
                                        }
                                        if ui
                                            .add_enabled(
                                                app.file_action_enabled(action),
                                                egui::Button::new(
                                                    app.locale.text(action.message_id()),
                                                ),
                                            )
                                            .clicked()
                                        {
                                            selected =
                                                Some(Action::Command(target.clone(), action));
                                            ui.close();
                                        }
                                    }
                                });
                        }
                    },
                );
            selected
        });
    app.reg.side = panel.response.rect;
    app.side_width = panel.response.rect.width();
    match panel.inner {
        Some(Action::Click(index)) => {
            let row = app.side_rows[index].clone();
            app.side_click(index, ctx);
            if row.dir {
                app.file_actions.selected = Some(Target {
                    path: row.path,
                    root: Some(app.folders[row.root].clone()),
                });
                app.edit_focus = false;
            }
        }
        Some(Action::Command(target, action)) => {
            app.file_actions.selected = Some(target);
            app.run(crate::cmd::Cmd::FileAction(action), ctx);
        }
        None => {}
    }
}

fn absolute_path(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

fn draw_row(
    ui: &mut Ui,
    row: &SideRow,
    root_path: &Path,
    active: bool,
    opened: bool,
    pal: Palette,
    git: Option<crate::ui::source_control::decorations::Decoration>,
    locale: crate::i18n::Locale,
) -> Response {
    let size = vec2(ui.available_width(), theme::SIDEBAR_ROW_HEIGHT);
    let rect = ui.allocate_space(size).1;
    let response = ui.interact(
        rect,
        ui.make_persistent_id((root_path, &row.path)),
        Sense::click(),
    );
    response
        .widget_info(|| WidgetInfo::selected(Role::Button, ui.is_enabled(), active, &row.label));
    if row.dir {
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_expanded(row.open));
    }
    let painter = ui.painter();
    let fill = if active {
        theme::blend(pal.support, 0.36, pal.side_bar_bg)
    } else if opened {
        theme::blend(pal.support, 0.16, pal.side_bar_bg)
    } else if response.hovered() {
        theme::blend(pal.side_bar_fg, 0.08, pal.side_bar_bg)
    } else {
        Color32::TRANSPARENT
    };
    painter.rect_filled(rect.shrink2(vec2(0.0, 1.0)), 4.0, fill);
    super::outline_focused_button(ui, &response, pal);

    let indent = (row.depth as f32 * theme::SIDEBAR_INDENT).min((rect.width() - 66.0).max(0.0));
    let chevron = pos2(rect.left() + 7.0 + indent, rect.center().y);
    let icon = chevron + vec2(15.0, 0.0);
    if row.dir {
        let points = if row.open {
            [vec2(-3.0, -1.5), vec2(0.0, 1.5), vec2(3.0, -1.5)]
        } else {
            [vec2(-1.5, -3.0), vec2(1.5, 0.0), vec2(-1.5, 3.0)]
        };
        painter.line(
            points.map(|point| chevron + point).to_vec(),
            Stroke::new(1.2, pal.text_dim),
        );
        Icon::folder(&row.label, row.open).paint(painter, icon, pal.appearance);
    } else {
        Icon::file(&row.label).paint(painter, icon, pal.appearance);
    }

    let root = row.depth == 0 && row.dir;
    draw_label(
        painter,
        if git.is_some() {
            rect.with_max_x(rect.right() - 22.0)
        } else {
            rect
        },
        icon.x + 12.0,
        row.label.clone(),
        if root {
            theme::UI_FONT + 1.0
        } else {
            theme::UI_FONT
        },
        if let Some(item) = git {
            match item.status {
                crate::ui::source_control::decorations::Status::Added
                | crate::ui::source_control::decorations::Status::Untracked => {
                    super::git::added(pal)
                }
                crate::ui::source_control::decorations::Status::Deleted
                | crate::ui::source_control::decorations::Status::Conflict => {
                    super::git::removed(pal)
                }
                _ => pal.number,
            }
        } else if root {
            pal.foreground
        } else {
            pal.side_bar_fg
        },
    );
    let tooltip = if let Some(item) = git {
        let color = match item.status {
            crate::ui::source_control::decorations::Status::Added
            | crate::ui::source_control::decorations::Status::Untracked => super::git::added(pal),
            crate::ui::source_control::decorations::Status::Deleted
            | crate::ui::source_control::decorations::Status::Conflict => super::git::removed(pal),
            _ => pal.number,
        };
        if row.dir {
            painter.circle_filled(pos2(rect.right() - 10.0, rect.center().y), 3.0, color);
        } else {
            painter.text(
                pos2(rect.right() - 10.0, rect.center().y),
                egui::Align2::CENTER_CENTER,
                item.status.letter(),
                FontId::monospace(11.0),
                color,
            );
        }
        let status = if row.dir {
            locale
                .with("git-status-directory", [("count", item.count.into())])
                .into_owned()
        } else {
            locale.text(item.status.message()).into_owned()
        };
        format!("{}\n{}", row.path.display(), status)
    } else {
        row.path.display().to_string()
    };
    response.on_hover_text(tooltip)
}

fn draw_label(
    painter: &Painter,
    rect: Rect,
    text_left: f32,
    text: String,
    size: f32,
    color: Color32,
) {
    let text_width = (rect.right() - text_left - 5.0).max(0.0);
    let mut label =
        egui::text::LayoutJob::simple(text, FontId::proportional(size), color, text_width);
    label.wrap.max_rows = 1;
    let label = painter.layout_job(label);
    let position = pos2(text_left, rect.center().y - label.size().y / 2.0);
    painter.with_clip_rect(rect).galley(position, label, color);
}
