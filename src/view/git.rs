//! Compact source control sidebar. All repository work belongs to the worker.

mod diff;

use super::icons::Icon;
use super::dialog;
use crate::git::{Action, Change};
use crate::theme;
use crate::ui::App;
use egui::{pos2, Align2, FontId, Id, Rect, RichText, ScrollArea, Sense, Stroke, TextEdit};
use crate::ui::source_control::{self, Request};

pub(super) use diff::show as editor;
pub(super) use diff::{added, removed};

pub(super) fn sidebar(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
    if app.source_control.directory.is_none() {
        app.show_source_control(ctx);
    }
    app.source_control
        .refresh_if_due(&app.settings.git_executable, ctx);
    ui.spacing_mut().item_spacing = egui::vec2(4.0, 5.0);
    let locale = app.locale;
    let pal = app.pal;
    let busy = app.source_control.foreground_busy();
    let mut request = None;
    ui.horizontal(|ui| {
        ui.add_space(4.0);
        ui.label(
            RichText::new(locale.text("git-title"))
                .size(11.0)
                .color(pal.text_dim)
                .strong(),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let more = Icon::More.button(ui, pal, &locale.text("git-more"), !busy);
            egui::Popup::menu(&more).style(pal.menu_style()).show(|ui| {
                ui.set_min_width(220.0);
                overflow(app, ui, &mut request);
            });
            if Icon::Refresh
                .button(ui, pal, &locale.text("git-refresh"), !busy)
                .clicked()
                && !busy
            {
                request = Some(Request::Refresh);
            }
            if busy {
                ui.spinner();
            }
        });
    });
    ui.add_enabled_ui(!busy, |ui| {
        let selected = app.source_control.directory.clone();
        let label = selected
            .as_deref()
            .and_then(std::path::Path::file_name)
            .map_or_else(
                || locale.text("git-select-folder").into_owned(),
                |name| name.to_string_lossy().into_owned(),
            );
        egui::ComboBox::from_id_salt("git-repository")
            .selected_text(RichText::new(label).strong())
            .width((ui.available_width() - 8.0).max(40.0))
            .show_ui(ui, |ui| {
                let mut folders = app.folders.clone();
                if let Some(path) = &selected {
                    if !folders.contains(path) {
                        folders.push(path.clone());
                    }
                }
                for folder in folders {
                    if ui
                        .selectable_label(
                            selected.as_ref() == Some(&folder),
                            folder.display().to_string(),
                        )
                        .clicked()
                    {
                        app.source_control.select_directory(folder);
                    }
                }
                ui.separator();
                if ui.button(locale.text("git-select-folder")).clicked() {
                    if let Some(folder) = rfd::FileDialog::new()
                        .set_title(locale.text("git-select-folder"))
                        .pick_folder()
                    {
                        app.source_control.select_directory(folder);
                    }
                }
            });
    });
    let Some(snapshot) = app.source_control.snapshot.clone() else {
        ui.add_space(16.0);
        ui.add(egui::Label::new(locale.text("git-no-repository")).wrap());
        if ui
            .add_enabled(!busy, egui::Button::new(locale.text("git-init")))
            .clicked()
        {
            app.source_control.confirm_init = true;
        }
        error(app, ui);
        if let Some(request) = request {
            app.git_request(request, ctx);
        }
        return;
    };
    ui.add_enabled_ui(!busy, |ui| {
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(20.0, 22.0), Sense::hover());
            Icon::Git.paint(ui, rect.center(), pal.text_dim, 15.0);
            egui::ComboBox::from_id_salt("git-branch")
                .selected_text(RichText::new(&snapshot.branch).size(12.0))
                .width((ui.available_width() - 10.0).max(40.0))
                .show_ui(ui, |ui| {
                    for branch in &snapshot.branches {
                        if ui
                            .selectable_label(*branch == snapshot.branch, branch)
                            .clicked()
                            && *branch != snapshot.branch
                        {
                            request = Some(Request::Apply(Action::SwitchBranch(branch.clone())));
                        }
                    }
                    ui.separator();
                    ui.add(
                        TextEdit::singleline(&mut app.source_control.new_branch)
                            .id(source_control::field_ids()[3])
                            .hint_text(locale.text("git-new-branch").into_owned()),
                    );
                    if ui
                        .add_enabled(
                            !app.source_control.new_branch.trim().is_empty(),
                            egui::Button::new(locale.text("git-create-branch")),
                        )
                        .clicked()
                    {
                        request = Some(Request::Apply(Action::CreateBranch(
                            app.source_control.new_branch.trim().to_owned(),
                        )));
                        ui.close();
                    }
                });
        });
    });
    ui.add_space(3.0);
    ui.add_enabled_ui(!busy, |ui| {
        let input = ui.add(
            TextEdit::multiline(&mut app.source_control.message)
                .id(source_control::field_ids()[0])
                .hint_text(locale.text("git-message").into_owned())
                .desired_rows(2)
                .desired_width(f32::INFINITY)
                .margin(egui::vec2(8.0, 7.0)),
        );
        if input.has_focus() {
            app.edit_focus = false;
        }
        let ready = !app.source_control.message.trim().is_empty()
            && !app.source_control.user_name.trim().is_empty()
            && !app.source_control.user_email.trim().is_empty()
            && snapshot.changes.iter().any(Change::staged)
            && !snapshot.changes.iter().any(Change::conflicted);
        let response = ui.add_enabled(
            ready,
            egui::Button::new(
                RichText::new(format!("✓  {}", locale.text("git-commit-short")))
                    .color(pal.foreground),
            )
            .fill(theme::blend(pal.support, 0.38, pal.side_bar_bg))
            .stroke(Stroke::NONE)
            .min_size(egui::vec2(ui.available_width(), 28.0)),
        );
        if response.clicked()
            || (ready
                && input.has_focus()
                && ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter)))
        {
            request = Some(Request::Apply(Action::Commit {
                message: app.source_control.message.clone(),
                name: app.source_control.user_name.clone(),
                email: app.source_control.user_email.clone(),
            }));
        }
        egui::CollapsingHeader::new(locale.text("git-author"))
            .default_open(
                app.source_control.user_name.is_empty() || app.source_control.user_email.is_empty(),
            )
            .show(ui, |ui| author(app, ui));
    });
    error(app, ui);
    if app.tabs.iter().any(|tab| {
        tab.buf.dirty
            && tab.buf.path.as_ref().is_some_and(|path| {
                crate::ui::source_control::path_in_repository(path, &snapshot.root)
            })
    }) {
        ui.add(
            egui::Label::new(
                RichText::new(locale.text("git-saved-files-only"))
                    .size(10.0)
                    .color(pal.text_dim),
            )
            .wrap(),
        );
    }
    ui.add_space(5.0);
    let mut open = None;
    ScrollArea::vertical()
        .id_salt("git-changes")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_enabled_ui(!busy, |ui| {
                for staged in [true, false] {
                    change_group(app, ui, &snapshot, staged, &mut request, &mut open);
                }
                if snapshot.changes.is_empty() {
                    ui.add_space(20.0);
                    ui.vertical_centered(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(32.0, 32.0), Sense::hover());
                        Icon::Check.paint(ui, rect.center(), pal.text_dim, 26.0);
                        ui.label(RichText::new(locale.text("git-clean")).color(pal.text_dim));
                    });
                }
                egui::CollapsingHeader::new(locale.text("git-history"))
                    .default_open(false)
                    .show(ui, |ui| {
                        for commit in &snapshot.history {
                            ui.horizontal(|ui| {
                                let (rect, _) =
                                    ui.allocate_exact_size(egui::vec2(16.0, 24.0), Sense::hover());
                                ui.painter().circle_stroke(
                                    rect.center(),
                                    3.0,
                                    Stroke::new(1.2, pal.support),
                                );
                                ui.add(
                                    egui::Label::new(RichText::new(&commit.summary).size(12.0))
                                        .truncate(),
                                )
                                .on_hover_text(format!("{}\n{}", commit.id, commit.author));
                            });
                        }
                    });
            });
        });
    if let Some(path) = open {
        app.open_path(&path, ctx);
    }
    if let Some(request) = request {
        app.git_request(request, ctx);
    }
}

fn error(app: &App, ui: &mut egui::Ui) {
    if let Some(error) = &app.source_control.error {
        egui::CollapsingHeader::new(
            RichText::new(app.locale.text("git-operation-error")).color(app.pal.keyword),
        )
        .default_open(true)
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(RichText::new(error).size(11.0).color(app.pal.text_dim)).wrap(),
            );
        });
    }
}

fn author(app: &mut App, ui: &mut egui::Ui) {
    for (value, id, hint) in [
        (
            &mut app.source_control.user_name,
            source_control::field_ids()[1],
            "git-name",
        ),
        (
            &mut app.source_control.user_email,
            source_control::field_ids()[2],
            "git-email",
        ),
    ] {
        ui.add(
            TextEdit::singleline(value)
                .id(id)
                .hint_text(app.locale.text(hint).into_owned())
                .desired_width(f32::INFINITY),
        );
    }
}

fn overflow(app: &mut App, ui: &mut egui::Ui, request: &mut Option<Request>) {
    let locale = app.locale;
    ui.add_enabled_ui(!app.source_control.busy(), |ui| {
        for (label, action) in [
            ("git-fetch", Action::Fetch),
            ("git-pull", Action::Pull),
            ("git-push", Action::Push),
        ] {
            if ui.button(locale.text(label)).clicked() {
                *request = Some(Request::Apply(action));
                ui.close();
            }
        }
        ui.separator();
        egui::CollapsingHeader::new(locale.text("git-remotes")).show(ui, |ui| {
            if let Some(snapshot) = &app.source_control.snapshot {
                for remote in &snapshot.remotes {
                    ui.label(remote);
                }
            }
            ui.add(
                TextEdit::singleline(&mut app.source_control.remote_name)
                    .id(source_control::field_ids()[4])
                    .hint_text(locale.text("git-remote-name").into_owned()),
            );
            ui.add(
                TextEdit::singleline(&mut app.source_control.remote_url)
                    .id(source_control::field_ids()[5])
                    .hint_text(locale.text("git-remote-url").into_owned()),
            );
            if ui
                .add_enabled(
                    !app.source_control.remote_name.trim().is_empty()
                        && !app.source_control.remote_url.trim().is_empty(),
                    egui::Button::new(locale.text("git-add-remote")),
                )
                .clicked()
            {
                *request = Some(Request::Apply(Action::AddRemote {
                    name: app.source_control.remote_name.clone(),
                    url: app.source_control.remote_url.clone(),
                }));
                ui.close();
            }
        });
    });
}

fn change_group(
    app: &App,
    ui: &mut egui::Ui,
    snapshot: &crate::git::Snapshot,
    staged: bool,
    request: &mut Option<Request>,
    open: &mut Option<std::path::PathBuf>,
) {
    let pal = app.pal;
    let locale = app.locale;
    let changes: Vec<_> = snapshot
        .changes
        .iter()
        .filter(|change| {
            if staged {
                change.staged()
            } else {
                change.unstaged()
            }
        })
        .collect();
    let header = egui::collapsing_header::CollapsingState::load_with_default_open(
        ui.ctx(),
        ui.make_persistent_id(("git-group", staged)),
        true,
    );
    header
        .show_header(ui, |ui| {
            ui.label(
                RichText::new(locale.text(if staged { "git-staged" } else { "git-changes" }))
                    .size(11.0)
                    .strong(),
            );
            ui.label(
                RichText::new(changes.len().to_string())
                    .size(10.0)
                    .color(pal.text_dim),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = locale.text(if staged {
                    "git-unstage-all"
                } else {
                    "git-stage-all"
                });
                if (if staged { Icon::Minus } else { Icon::Plus })
                    .button(ui, pal, &label, !changes.is_empty())
                    .clicked()
                    && !changes.is_empty()
                {
                    *request = Some(Request::Apply(if staged {
                        Action::Unstage(None)
                    } else {
                        Action::Stage(None)
                    }));
                }
            });
        })
        .body_unindented(|ui| {
            ScrollArea::vertical()
                .id_salt(("git-file-list", staged))
                .max_height(300.0)
                .auto_shrink([false, true])
                .show_rows(ui, theme::SIDEBAR_ROW_HEIGHT, changes.len(), |ui, rows| {
                    for index in rows {
                        change_row(
                            app,
                            ui,
                            changes[index],
                            staged,
                            request,
                            open,
                            &snapshot.root,
                        );
                    }
                });
        });
}

fn change_row(
    app: &App,
    ui: &mut egui::Ui,
    change: &Change,
    staged: bool,
    request: &mut Option<Request>,
    open: &mut Option<std::path::PathBuf>,
    root: &std::path::Path,
) {
    let pal = app.pal;
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), theme::SIDEBAR_ROW_HEIGHT),
        Sense::click(),
    );
    let selected = app
        .source_control
        .selected
        .as_ref()
        .is_some_and(|(item, side)| item.path == change.path && *side == staged);
    if selected || response.hovered() {
        ui.painter().rect_filled(
            rect,
            3.0,
            theme::blend(
                pal.support,
                if selected { 0.23 } else { 0.1 },
                pal.side_bar_bg,
            ),
        );
    }
    let name = change
        .path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    let status = if change.conflicted() {
        '!'
    } else if staged {
        change.index
    } else if change.index == '?' {
        'U'
    } else {
        change.worktree
    };
    let color = match status {
        'A' | 'U' => diff::added(pal),
        'D' | '!' => diff::removed(pal),
        _ => pal.number,
    };
    super::sidebar::icons::Icon::file(&name).paint(
        ui.painter(),
        pos2(rect.left() + 10.0, rect.center().y),
        pal.appearance,
    );
    let hover = ui.input(|input| {
        input
            .pointer
            .hover_pos()
            .is_some_and(|pos| rect.contains(pos))
    }) || response.has_focus();
    let right = rect.right() - if hover { 65.0 } else { 24.0 };
    let mut job = egui::text::LayoutJob::default();
    job.append(
        &name,
        0.0,
        egui::TextFormat {
            font_id: FontId::proportional(12.0),
            color: pal.side_bar_fg,
            ..Default::default()
        },
    );
    if let Some(parent) = change
        .path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        job.append(
            &format!("  {}", parent.display()),
            0.0,
            egui::TextFormat {
                font_id: FontId::proportional(11.0),
                color: pal.text_dim,
                ..Default::default()
            },
        );
    }
    job.wrap.max_width = (right - rect.left() - 26.0).max(0.0);
    job.wrap.max_rows = 1;
    let galley = ui.painter().layout_job(job);
    ui.painter().with_clip_rect(rect).galley(
        pos2(rect.left() + 24.0, rect.center().y - galley.size().y / 2.0),
        galley,
        pal.side_bar_fg,
    );
    ui.painter().text(
        pos2(rect.right() - 9.0, rect.center().y),
        Align2::CENTER_CENTER,
        status,
        FontId::monospace(11.0),
        color,
    );
    let mut action_clicked = false;
    if hover {
        let mut buttons = ui.new_child(
            egui::UiBuilder::new()
                .id_salt((&change.path, staged))
                .max_rect(Rect::from_min_max(
                    pos2(rect.right() - 68.0, rect.top()),
                    pos2(rect.right() - 18.0, rect.bottom()),
                ))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        if Icon::Open
            .button(&mut buttons, pal, &app.locale.text("git-open-file"), true)
            .clicked()
        {
            *open = Some(root.join(&change.path));
            action_clicked = true;
        }
        let icon = if staged { Icon::Minus } else { Icon::Plus };
        if icon
            .button(
                &mut buttons,
                pal,
                &app.locale
                    .text(if staged { "git-unstage" } else { "git-stage" }),
                true,
            )
            .clicked()
        {
            *request = Some(Request::Apply(if staged {
                Action::Unstage(Some(change.clone()))
            } else {
                Action::Stage(Some(change.clone()))
            }));
            action_clicked = true;
        }
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::accesskit::Role::Button,
            ui.is_enabled(),
            selected,
            change.path.display().to_string(),
        )
    });
    super::outline_focused_button(ui, &response, pal);
    if response.clicked() && !action_clicked {
        *request = Some(Request::Diff(change.clone(), staged));
    }
    response.on_hover_text(change.path.display().to_string());
}

pub(super) fn dialogs(app: &mut App, ctx: &egui::Context) {
    if !app.source_control.confirm_init {
        return;
    }
    let locale = app.locale;
    let result = dialog::show(
        ctx,
        app.pal,
        Id::unique("axtext.git.init"),
        locale.text("git-init"),
        |ui| {
            if let Some(path) = &app.source_control.directory {
                ui.label(path.display().to_string());
            }
            dialog::actions(ui, |ui| {
                (
                    dialog::primary(ui, app.pal, locale.text("git-init"), true),
                    ui.button(locale.text("cancel")).clicked(),
                )
            })
        },
    );
    if result.inner.0 {
        app.source_control.confirm_init = false;
        app.git_request(Request::Init, ctx);
    } else if result.inner.1 || result.should_close() {
        app.source_control.confirm_init = false;
    }
}
