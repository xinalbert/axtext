//! Full-width status bar and editor settings controls.

use super::{icons, mono, outline_focused_button};
use crate::cmd::Cmd;
use crate::git::Snapshot;
use crate::theme;
use crate::ui::{App, STATUS_H};
use axeguiponent::{StatusBarStyle, StatusItem};
use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Align, Button, FontId, Frame, Id, Label, Layout, Margin, Rect, RichText, Sense, Sides, Stroke,
    StrokeKind, UiBuilder, vec2,
};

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

pub(super) fn status_bar(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
    let pal = app.pal;
    let locale = app.locale;
    let saving = locale.text("status-saving");
    let opening = locale.text("status-opening");
    let changed = locale.text("status-changed");
    let read_only = locale.text("status-read-only");
    let diff_read_only = locale.text(if app.file_comparison_active() {
        "compare-read-only"
    } else {
        "git-diff-readonly"
    });
    let table_read_only = locale.text("table-read-only");
    let previous = locale.text("previous");
    let next = locale.text("next");
    let plain = locale.text("syntax-plain");
    let mixed = locale.text("status-mixed-endings");
    let repository = app.status_repository();
    let message = if app.is_saving() {
        Some(StatusItem::text(&saving).color(pal.caret))
    } else if app.is_loading() {
        Some(StatusItem::button(&opening, Action::CancelOpen).color(pal.caret))
    } else if app.time < app.status_until {
        Some(StatusItem::text(app.status.as_str()).color(pal.caret))
    } else if !app.comparison_active() && app.tabs.get(app.cur).is_some_and(|tab| tab.external_change) {
        Some(StatusItem::button(&changed, Action::Reload).color(pal.caret))
    } else {
        None
    };
    let mut right = Vec::new();
    let tab_info;
    let page_info;
    let selection_info;
    let selected_chars;
    if app.comparison_active() {
        right.push(StatusItem::text(&diff_read_only));
    } else if app.table_preview_active() {
        right.push(StatusItem::text(&table_read_only));
    } else if let Some(tab) = app.tabs.get_mut(app.cur) {
        let count = tab.selected_char_count();
        let buffer = &tab.buf;
        let head = buffer.head();
        if count > 0 {
            selected_chars = locale.with("status-selected-chars", [("count", count.into())]);
            right.push(StatusItem::text(&selected_chars));
        }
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
        right.push(StatusItem::button(&tab_info.1, Action::Line));
    }

    let font = mono(theme::UI_FONT_SM);
    let item_height = STATUS_H - 10.0;
    let style = StatusBarStyle {
        font: font.clone(),
        text: pal.panel_fg,
        button_fill: pal.widget_bg,
        item_height,
    };
    let frame = Frame::new()
        .fill(pal.panel_bg)
        .inner_margin(Margin::symmetric(theme::STATUS_MARGIN as i8, 2i8));
    let panel = egui::Panel::bottom("status")
        .exact_size(STATUS_H)
        .frame(frame)
        .show(ui, |ui| {
            let available = ui.available_rect_before_wrap();
            let row =
                Rect::from_center_size(available.center(), vec2(available.width(), item_height));
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(row)
                    .layout(Layout::left_to_right(Align::Center)),
                |ui| {
                    ui.spacing_mut().interact_size.y = item_height;
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let toggle = sidebar_toggle(app, ui);
                    let git_clicked = repository
                        .as_deref()
                        .is_some_and(|repo| repository_button(app, ui, repo, &font).clicked());
                    let (left_action, right_action) = Sides::new().shrink_left().show(
                        ui,
                        |ui| {
                            ui.shrink_clip_rect(ui.max_rect());
                            message.as_ref().and_then(|item| status_item(ui, item, &style))
                        },
                        |ui| {
                            ui.shrink_clip_rect(ui.max_rect());
                            let mut action = None;
                            for item in right.iter().rev() {
                                action = status_item(ui, item, &style).or(action);
                            }
                            action
                        },
                    );
                    if toggle.clicked() {
                        Some(Action::Sidebar)
                    } else if git_clicked {
                        Some(Action::Git)
                    } else {
                        left_action.or(right_action)
                    }
                },
            )
            .inner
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

fn status_item(
    ui: &mut egui::Ui,
    item: &StatusItem<'_, Action>,
    style: &StatusBarStyle,
) -> Option<Action> {
    let text = RichText::new(item.label)
        .font(style.font.clone())
        .color(item.color.unwrap_or(style.text));
    if let Some(action) = item.action {
        let response = ui
            .push_id(action, |ui| {
                ui.add(
                    Button::new(text)
                        .truncate()
                        .fill(style.button_fill)
                        .stroke(Stroke::NONE)
                        .min_size(vec2(30.0, style.item_height)),
                )
            })
            .inner;
        response.clicked().then_some(action)
    } else {
        ui.add(Label::new(text).truncate());
        None
    }
}

fn repository_button(
    app: &App,
    ui: &mut egui::Ui,
    repo: &Snapshot,
    font: &FontId,
) -> egui::Response {
    let pal = app.pal;
    let count = repo.changes.len();
    let painter = ui.painter();
    let badge =
        (count > 0).then(|| painter.layout_no_wrap(count.to_string(), font.clone(), pal.panel_fg));
    let badge_width = badge.as_ref().map_or(0.0, |galley| galley.size().x + 12.0);
    let branch_width = (ui.available_width() * 0.24).clamp(32.0, 180.0);
    let mut job = LayoutJob::simple_singleline(repo.branch.clone(), font.clone(), pal.panel_fg);
    job.wrap = TextWrapping::truncate_at_width(branch_width);
    let branch = painter.layout_job(job);
    let (rect, response) = ui.allocate_exact_size(
        vec2(
            27.0 + branch.size().x + badge_width,
            ui.spacing().interact_size.y,
        ),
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
    let rect = ui.allocate_space(vec2(24.0, ui.spacing().interact_size.y)).1;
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
        16.0,
    );
    outline_focused_button(ui, &response, app.pal);
    response.on_hover_text(label)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;
    use crate::prefs::Settings;
    use crate::ui::Tab;
    use egui::{Pos2, RawInput, Shape};

    #[test]
    fn selection_count_leads_the_centered_status_items() {
        let ctx = egui::Context::default();
        let settings = Settings {
            interface_language: crate::i18n::Language::English,
            ..Settings::default()
        };
        let mut app = App::new(settings.clone(), &[], None, None);
        let mut buffer = Buffer::from_text("甲\n\t乙", &settings);
        buffer.dirty = true;
        buffer.select_all();
        app.tabs[0] = Tab::new(buffer);
        let message = "The editor shows a long status message on the left side";
        app.set_status(message);
        let count = app
            .locale
            .with("status-selected-chars", [("count", 4.into())]);
        let plain = app.locale.text("syntax-plain");
        let position = app.locale.with(
            "status-position",
            [("line", 2.into()), ("column", 3.into())],
        );

        for (width, message_visible) in [(1000.0, true), (560.0, true), (460.0, false)] {
            let mut toggle = Rect::NOTHING;
            let output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 500.0))),
                    ..Default::default()
                },
                |ui| {
                    status_bar(&mut app, ui, &ctx);
                    toggle = ctx
                        .read_response(Id::unique("axtext.status.sidebar"))
                        .unwrap()
                        .rect;
                },
            );
            let label_rect = |label: &str| {
                output
                    .shapes
                    .iter()
                    .find_map(|entry| match &entry.shape {
                        Shape::Text(text) if text.galley.text() == label => {
                            let rect = text.galley.rect.translate(text.pos.to_vec2());
                            let visible = rect.intersect(entry.clip_rect);
                            visible.is_positive().then_some(visible)
                        }
                        _ => None,
                    })
            };
            let center = app.reg.status.center().y;
            let message_rect = label_rect(message);
            let count_rect = label_rect(&count).unwrap();
            let dirty_rect = label_rect("●").unwrap();
            let plain_rect = label_rect(&plain).unwrap();
            let position_rect = label_rect(&position).unwrap();
            for rect in [toggle, count_rect, dirty_rect, plain_rect, position_rect]
                .into_iter()
                .chain(message_rect)
            {
                assert!(
                    (rect.center().y - center).abs() <= 1.0,
                    "{rect:?}, center {center}"
                );
            }
            assert_eq!(message_rect.is_some(), message_visible, "width {width}");
            if let Some(message_rect) = message_rect {
                assert!(toggle.right() <= message_rect.left());
                assert!(message_rect.right() <= count_rect.left());
            }
            assert!(count_rect.right() <= dirty_rect.left());
            assert!(dirty_rect.right() <= plain_rect.left());
            assert!(plain_rect.right() <= position_rect.left());
            output.drop_without_applying_deltas();
        }
    }
}
