//! Full-width status bar and editor settings controls.

use super::{icons, mono, outline_focused_button};
use crate::cmd::Cmd;
use crate::git::Snapshot;
use crate::theme;
use crate::ui::{App, STATUS_H};
use axeguiponent::{StatusBar, StatusBarStyle, StatusItem};
use egui::text::{LayoutJob, TextWrapping};
use egui::{vec2, Frame, Id, Margin, Rect, Sense, Stroke, StrokeKind, Vec2};

pub(super) fn status_bar(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
    #[derive(Clone, Copy, Debug, Hash)]
    enum Action {
        Sidebar,
        Line,
        Encoding,
        Ending,
        Syntax,
        Reload,
        CancelOpen,
        PreviousPage,
        NextPage,
        Git,
    }
    let pal = app.pal;
    let locale = app.locale;
    let saving = locale.text("status-saving");
    let opening = locale.text("status-opening");
    let changed = locale.text("status-changed");
    let read_only = locale.text("status-read-only");
    let diff_read_only = locale.text("git-diff-readonly");
    let previous = locale.text("previous");
    let next = locale.text("next");
    let plain = locale.text("syntax-plain");
    let mixed = locale.text("status-mixed-endings");
    let repository = app.status_repository();
    let mut message = Vec::new();
    if app.is_saving() {
        message.push(StatusItem::text(&saving).color(pal.caret));
    } else if app.is_loading() {
        message.push(StatusItem::button(&opening, Action::CancelOpen).color(pal.caret));
    } else if app.time < app.status_until {
        message.push(StatusItem::text(app.status.as_str()).color(pal.caret));
    } else if app.tabs.get(app.cur).is_some_and(|tab| tab.external_change) {
        message.push(StatusItem::button(&changed, Action::Reload).color(pal.caret));
    }
    let mut right = Vec::new();
    let tab_info;
    let page_info;
    let selection_info;
    let selected_chars;
    if app.source_control.diff_active {
        right.push(StatusItem::text(&diff_read_only));
    } else if let Some(tab) = app.tabs.get_mut(app.cur) {
        let count = tab.selected_char_count();
        let buffer = &tab.buf;
        let head = buffer.head();
        if buffer.regions().len() > 1 {
            selection_info = locale.with(
                "status-selections", [("count", buffer.regions().len().into())],
            );
            right.push(StatusItem::text(&selection_info));
        }
        tab_info = (
            locale.with(
                if buffer.translate_tabs_to_spaces {
                    "status-spaces"
                } else {
                    "status-tabs"
                },
                [("count", buffer.tab_size.into())],
            ),
            locale.with(
                "status-position",
                [("line", (head.line + 1).into()), ("column", (head.col + 1).into())],
            ),
        );
        if buffer.dirty {
            right.push(StatusItem::text("●").color(pal.caret));
        }
        if tab.is_read_only() {
            right.push(StatusItem::text(&read_only));
        }
        if let Some(page) = tab.page {
            page_info = locale.with(
                "status-page",
                [
                    ("page", (page.offset / crate::file_io::PAGE_BYTES + 1).into()),
                    ("total", page.len.div_ceil(crate::file_io::PAGE_BYTES).into()),
                ],
            );
            right.extend([
                StatusItem::button(&previous, Action::PreviousPage),
                StatusItem::text(&page_info),
                StatusItem::button(&next, Action::NextPage),
            ]);
        }
        right.extend([
            StatusItem::button(
                tab.grammar_scope(&app.grammars)
                    .map_or(plain.as_ref(), |scope| app.grammars.name(Some(scope))),
                Action::Syntax,
            ),
            StatusItem::text(&tab_info.0),
            StatusItem::button(
                if buffer.format.mixed_endings.is_some() {
                    mixed.as_ref()
                } else {
                    buffer.line_ending_label()
                },
                Action::Ending,
            ),
            StatusItem::button(buffer.format.encoding.label(), Action::Encoding),
        ]);
        if count > 0 {
            selected_chars = locale.with("status-selected-chars", [("count", count.into())]);
            right.push(StatusItem::text(&selected_chars));
        }
        right.push(StatusItem::button(&tab_info.1, Action::Line));
    }

    let style = StatusBarStyle {
        font: mono(theme::UI_FONT_SM),
        text: pal.panel_fg,
        button_fill: pal.widget_bg,
        item_height: STATUS_H - 10.0,
    };
    let frame = Frame::new()
        .fill(pal.panel_bg)
        .inner_margin(Margin::symmetric(theme::STATUS_MARGIN as i8, 2i8));
    let panel = egui::Panel::bottom("status")
        .exact_size(STATUS_H)
        .frame(frame)
        .show(ui, |ui| {
            ui.spacing_mut().interact_size.y = ui.available_height();
            ui.horizontal(|ui| {
                let toggle = sidebar_toggle(app, ui);
                let git_clicked = repository
                    .as_deref()
                    .is_some_and(|repo| repository_button(app, ui, repo).clicked());
                let action = StatusBar::new(Id::unique("axtext.status"))
                    .style(style)
                    .show(ui, message.as_slice(), &right);
                if toggle.clicked() {
                    Some(Action::Sidebar)
                } else if git_clicked {
                    Some(Action::Git)
                } else {
                    action
                }
            }).inner
        });
    app.reg.status = panel.response.rect;
    match panel.inner {
        Some(Action::Sidebar) => app.run(Cmd::ToggleSideBar, ctx),
        Some(Action::Line) => app.run(Cmd::GotoLine, ctx),
        Some(Action::Encoding | Action::Ending) => app.run(Cmd::FileFormat, ctx),
        Some(Action::Syntax) => app.run(Cmd::SelectSyntax, ctx),
        Some(Action::Reload) => app.run(Cmd::Reload, ctx),
        Some(Action::CancelOpen) => app.run(Cmd::CancelOpen, ctx),
        Some(Action::PreviousPage) => app.run(Cmd::PreviousPage, ctx),
        Some(Action::NextPage) => app.run(Cmd::NextPage, ctx),
        Some(Action::Git) => {
            if let Some(repo) = repository {
                app.show_repository_source_control(&repo, ctx);
            }
        }
        None => {}
    }
}

fn repository_button(app: &App, ui: &mut egui::Ui, repo: &Snapshot) -> egui::Response {
    let pal = app.pal;
    let count = repo.changes.len();
    let painter = ui.painter();
    let font = egui::FontId::proportional(theme::UI_FONT);
    let badge =
        (count > 0).then(|| painter.layout_no_wrap(count.to_string(), font.clone(), pal.panel_fg));
    let badge_width = badge.as_ref().map_or(0.0, |galley| galley.size().x + 12.0);
    let branch_width = (ui.available_width() * 0.24).clamp(32.0, 180.0);
    let mut job = LayoutJob::simple_singleline(repo.branch.clone(), font, pal.panel_fg);
    job.wrap = TextWrapping::truncate_at_width(branch_width);
    let branch = painter.layout_job(job);
    let (rect, response) = ui.allocate_exact_size(
        vec2(27.0 + branch.size().x + badge_width, ui.available_height()),
        Sense::click(),
    );
    let label = app.locale.with(
        "git-status-branch",
        [
            ("branch", repo.branch.as_str().into()),
            ("count", count.into()),
        ],
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::accesskit::Role::Button, ui.is_enabled(), &label)
    });
    let painter = ui.painter_at(rect);
    if response.hovered() {
        painter.rect_filled(rect.shrink(1.0), 3.0, pal.widget_button_hover);
    }
    let center = rect.left_center();
    icons::Icon::Git.paint(ui, center + vec2(11.0, 0.0), pal.panel_fg, 16.0);
    let branch_right = center.x + 21.0 + branch.size().x;
    let branch_top = center.y - branch.size().y * 0.5;
    painter.galley(egui::pos2(center.x + 21.0, branch_top), branch, pal.panel_fg);
    if let Some(badge) = badge {
        let badge_rect = Rect::from_center_size(
            egui::pos2(branch_right + 10.0 + badge.size().x * 0.5, center.y),
            vec2(badge.size().x + 8.0, badge.size().y + 2.0),
        );
        painter.rect_stroke(
            badge_rect,
            3.0,
            Stroke::new(1.0, pal.panel_fg),
            StrokeKind::Inside,
        );
        painter.galley(badge_rect.center() - badge.size() * 0.5, badge, pal.panel_fg);
    }
    outline_focused_button(ui, &response, pal);
    response.on_hover_text(format!("{label}\n{}", repo.root.display()))
}

fn sidebar_toggle(app: &App, ui: &mut egui::Ui) -> egui::Response {
    let label = app.locale.text(if app.side_open {
        "sidebar-hide"
    } else {
        "sidebar-show"
    });
    let rect = ui.allocate_space(Vec2::new(24.0, ui.available_height())).1;
    let response = ui.interact(rect, Id::unique("axtext.status.sidebar"), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::accesskit::Role::Button,
            ui.is_enabled(),
            app.side_open,
            &label,
        )
    });
    if response.hovered() || app.side_open {
        ui.painter().rect_filled(
            rect.shrink(1.0),
            3.0,
            if response.hovered() {
                app.pal.widget_button_hover
            } else {
                app.pal.widget_bg
            },
        );
    }
    icons::Icon::Sidebar.paint(
        ui,
        rect.center(),
        if app.side_open {
            app.pal.caret
        } else {
            app.pal.panel_fg
        },
        17.0,
    );
    outline_focused_button(ui, &response, app.pal);
    response.on_hover_text(label)
}
