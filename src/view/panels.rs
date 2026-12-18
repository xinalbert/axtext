//! Find, Replace, Console, and the inline file and line prompts.

use super::mono;
use crate::cmd::{Cmd, PanelKind};
use crate::theme::{self, Palette};
use crate::ui::{App, Prompt, PANEL_H, STATUS_H};
use egui::{
    vec2, Align, Button, FontId, Frame, Label, Layout, Margin, RichText, ScrollArea, Sides,
    TextEdit, Ui, Vec2,
};
use std::borrow::Cow;

const FIND_MARGIN: Margin = Margin::symmetric(8, 5);
const FIND_ROW_HEIGHT: f32 = 24.0;
const FIND_GAP: f32 = 4.0;
const FIND_FIELD_MIN_WIDTH: f32 = 96.0;

pub(super) fn bottom_panel(app: &mut App, ui: &mut Ui, ctx: &egui::Context) {
    if !app.panel_open {
        return;
    }
    let pal = app.pal;
    let response = match app.panel {
        PanelKind::Console => egui::Panel::bottom("panel")
            .exact_size(PANEL_H)
            .frame(
                Frame::new()
                    .fill(pal.panel_bg)
                    .inner_margin(Margin::symmetric(6, 4)),
            )
            .show(ui, |ui| console(app, ui, ctx, pal)),
        PanelKind::Find | PanelKind::Replace => {
            if app.tabs.is_empty() || app.table_preview_active() {
                return;
            }
            let layout = FindLayout::new(app, ui);
            egui::Panel::bottom("find_panel")
                .exact_size(layout.height())
                .show_separator_line(false)
                .frame(Frame::new().fill(pal.panel_bg).inner_margin(FIND_MARGIN))
                .show(ui, |ui| find_panel(app, ui, ctx, &layout))
        }
    };
    app.reg.panel = response.response.rect;
}

struct FindLayout {
    width: f32,
    replacing: bool,
    stacked: bool,
    compact_options: bool,
    select_in_options: bool,
    label_width: f32,
    action_width: f32,
}

impl FindLayout {
    fn new(app: &App, ui: &Ui) -> Self {
        let locale = app.locale;
        let replacing = matches!(app.panel, PanelKind::Replace);
        let width = (ui.available_width() - FIND_MARGIN.sum().x).max(0.0);
        let measure = |id| {
            ui.fonts_mut(|fonts| {
                fonts
                    .layout_no_wrap(
                        locale.text(id).into_owned(),
                        app.ui_font.clone(),
                        app.pal.panel_fg,
                    )
                    .size()
                    .x
                    .ceil()
            })
        };
        let label_width = measure("cmd-find").max(measure("cmd-replace"));
        let find_width = 3.0 * (FIND_ROW_HEIGHT + FIND_GAP) + measure("find-select-all") + 16.0;
        let replace_width =
            2.0 * (measure("cmd-replace").max(measure("cmd-replace-all")) + 16.0) + FIND_GAP;
        let action_width = find_width.max(replace_width);
        let stacked = width < label_width + action_width + 2.0 * FIND_GAP + FIND_FIELD_MIN_WIDTH;
        Self {
            width,
            replacing,
            stacked,
            compact_options: width < 420.0,
            select_in_options: width < find_width,
            label_width,
            action_width: action_width.min(width),
        }
    }

    fn height(&self) -> f32 {
        let input_rows = if self.replacing { 2 } else { 1 };
        let rows = (input_rows * if self.stacked { 2 } else { 1 } + 1) as f32;
        rows * FIND_ROW_HEIGHT + (rows - 1.0) * FIND_GAP + FIND_MARGIN.sum().y
    }

    fn row(
        &self,
        ui: &mut Ui,
        label_text: &str,
        field: TextEdit<'_>,
        font: &FontId,
        actions: impl FnOnce(&mut Ui) -> Option<Cmd>,
    ) -> (egui::Response, Option<Cmd>) {
        let width = self.width;
        let field = |ui: &mut Ui, mut width: f32| {
            let label = if width >= self.label_width + FIND_GAP + FIND_FIELD_MIN_WIDTH {
                width -= self.label_width + FIND_GAP;
                Some(
                    ui.allocate_ui_with_layout(
                        vec2(self.label_width, FIND_ROW_HEIGHT),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.set_min_width(self.label_width);
                            ui.label(RichText::new(label_text).font(font.clone()))
                        },
                    )
                    .inner
                    .id,
                )
            } else {
                None
            };
            let field = if label.is_some() {
                field
            } else {
                field.hint_text(RichText::new(label_text).font(font.clone()))
            };
            let response = ui.add(
                field
                    .desired_width(width)
                    .min_size(vec2(0.0, FIND_ROW_HEIGHT)),
            );
            if let Some(label) = label {
                response.labelled_by(label)
            } else {
                response
            }
        };
        if self.stacked {
            let response = ui.horizontal(|ui| field(ui, width)).inner;
            let command = ui
                .horizontal(|ui| {
                    let offset = width - self.action_width;
                    if offset > 0.0 {
                        ui.add_space(offset);
                    }
                    actions(ui)
                })
                .inner;
            (response, command)
        } else {
            ui.horizontal(|ui| {
                let field = field(ui, width - self.action_width - FIND_GAP);
                (field, actions(ui))
            })
            .inner
        }
    }
}

fn find_panel(app: &mut App, ui: &mut Ui, ctx: &egui::Context, layout: &FindLayout) {
    let locale = app.locale;
    let font = app.ui_font.clone();
    let find_id = crate::ui::find_id();
    let replace_id = crate::ui::replace_id();
    let find_focus = app
        .focused_field(ctx)
        .filter(|id| *id == replace_id)
        .unwrap_or(find_id);
    let has_query = !app.find_text.is_empty();
    let can_select_all = app
        .search
        .matches
        .as_ref()
        .is_some_and(|matches| !matches.limited && !matches.items.is_empty());
    ui.spacing_mut().item_spacing = Vec2::splat(FIND_GAP);
    ui.spacing_mut().interact_size.y = FIND_ROW_HEIGHT;

    let (query, navigation) = layout.row(
        ui,
        &locale.text("cmd-find"),
        TextEdit::singleline(&mut app.find_text)
            .font(font.clone())
            .background_color(app.pal.widget_bg)
            .hint_text(locale.text("find-placeholder"))
            .return_key(None)
            .id(find_id),
        &font,
        |ui| {
            let icon_width = FIND_ROW_HEIGHT;
            let select_width = layout.action_width - 3.0 * (icon_width + FIND_GAP);
            if layout.select_in_options {
                ui.add_space((select_width + FIND_GAP).max(0.0));
            }
            [
                (
                    Cmd::FindPrev,
                    "↑".into(),
                    "find-previous-tip",
                    has_query,
                    icon_width,
                ),
                (
                    Cmd::FindNext,
                    "↓".into(),
                    "find-next-tip",
                    has_query,
                    icon_width,
                ),
                (
                    Cmd::FindAll,
                    locale.text("find-select-all"),
                    "find-select-matches",
                    can_select_all,
                    select_width,
                ),
                (Cmd::HidePanel, "×".into(), "find-close", true, icon_width),
            ]
            .into_iter()
            .filter(|(cmd, ..)| !layout.select_in_options || !matches!(cmd, Cmd::FindAll))
            .fold(None, |action, (cmd, label, tip, enabled, width)| {
                let clicked = find_button(ui, &font, &label, &locale.text(tip), enabled, width);
                clicked.then_some(cmd).or(action)
            })
        },
    );
    if query.changed() {
        app.preview_find(ctx);
    } else if !app
        .search
        .is_for_document(app.tabs[app.cur].document_version())
    {
        app.run_find(ctx);
    }

    let replacement = if layout.replacing {
        let can_replace = !app.tabs[app.cur].is_read_only()
            && app
                .search
                .matches
                .as_ref()
                .is_some_and(|matches| !matches.items.is_empty());
        let can_replace_all = can_replace
            && app
                .search
                .matches
                .as_ref()
                .is_some_and(|matches| !matches.limited);
        layout
            .row(
                ui,
                &locale.text("cmd-replace"),
                TextEdit::singleline(&mut app.replace_text)
                    .font(font.clone())
                    .background_color(app.pal.widget_bg)
                    .hint_text(locale.text("replace-placeholder"))
                    .return_key(None)
                    .id(replace_id),
                &font,
                |ui| {
                    let width = (layout.action_width - FIND_GAP) / 2.0;
                    let current = find_button(
                        ui,
                        &font,
                        &locale.text("cmd-replace"),
                        &locale.text("replace-next-tip"),
                        can_replace,
                        width,
                    );
                    let all = find_button(
                        ui,
                        &font,
                        &locale.text("cmd-replace-all"),
                        &locale.text("replace-all-tip"),
                        can_replace_all,
                        width,
                    );
                    if all {
                        Some(Cmd::ReplaceAll)
                    } else {
                        current.then_some(Cmd::ReplaceCurrent)
                    }
                },
            )
            .1
    } else {
        None
    };

    let status = find_status(app);
    let running = app.search.is_running();
    let error = app.search.error.clone();
    let dim = app.pal.text_dim;
    let (_, cancel) = Sides::new()
        .height(FIND_ROW_HEIGHT)
        .shrink_right()
        .truncate()
        .show(
            ui,
            |ui| {
                if layout.compact_options {
                    ui.menu_button(
                        RichText::new(locale.text("find-options")).font(font.clone()),
                        |ui| {
                            find_options(app, ui, ctx, find_focus);
                            if layout.select_in_options
                                && ui
                                    .add_enabled(
                                        can_select_all,
                                        Button::new(locale.text("find-select-matches")),
                                    )
                                    .clicked()
                            {
                                app.run(Cmd::FindAll, ctx);
                            }
                        },
                    );
                } else {
                    find_options(app, ui, ctx, find_focus);
                }
            },
            |ui| {
                let cancel = running
                    && ui
                        .button(locale.text("cancel"))
                        .on_hover_text(locale.text("find-cancel"))
                        .clicked();
                if !status.is_empty() && ui.available_width() > 0.0 {
                    let label =
                        Label::new(RichText::new(status.as_ref()).font(font.clone()).color(dim))
                            .truncate()
                            .show_tooltip_when_elided(error.is_none());
                    let response = ui.add(label);
                    if let Some(error) = error {
                        response.on_hover_text(error);
                    }
                }
                cancel
            },
        );
    if cancel {
        app.search.cancel();
        app.focus(ctx, find_focus);
    }

    if let Some(command) = navigation {
        if matches!(command, Cmd::FindNext | Cmd::FindPrev) {
            app.focus(ctx, find_focus);
        }
        app.run(command, ctx);
    } else if let Some(command) = replacement {
        app.focus(ctx, replace_id);
        app.run(command, ctx);
    }
    app.apply_find_actions(ctx);
}

fn find_options(app: &mut App, ui: &mut Ui, ctx: &egui::Context, field: egui::Id) {
    let locale = app.locale;
    let options = [
        (
            "Aa".into(),
            "find-case",
            app.find_case,
            Cmd::ToggleCaseSensitive,
        ),
        (
            locale.text("find-word"),
            "find-word-tip",
            app.find_word,
            Cmd::ToggleWholeWord,
        ),
        (".*".into(), "find-regex", app.find_regex, Cmd::ToggleRegex),
    ];
    for (label, description, selected, cmd) in options {
        if ui
            .add(Button::new(RichText::new(label).font(app.ui_font.clone())).selected(selected))
            .on_hover_text(locale.text(description))
            .clicked()
        {
            app.run(cmd, ctx);
            app.focus(ctx, field);
        }
    }
    let scope_enabled = app.can_toggle_find_scope(ctx);
    let scope =
        Button::new(RichText::new(locale.text("find-in-selection")).font(app.ui_font.clone()))
            .selected(app.search.in_selection);
    if ui
        .add_enabled(scope_enabled, scope)
        .on_disabled_hover_text(locale.text("find-in-selection-tip"))
        .clicked()
    {
        app.toggle_find_scope(ctx);
        app.focus(ctx, field);
    }
    if matches!(app.panel, PanelKind::Replace)
        && ui
            .add(
                Button::new(RichText::new(locale.text("find-preserve")).font(app.ui_font.clone()))
                    .selected(app.preserve_case),
            )
            .on_hover_text(locale.text("find-preserve-tip"))
            .clicked()
    {
        app.run(Cmd::TogglePreserveCase, ctx);
        app.focus(ctx, field);
    }
}

fn find_status(app: &App) -> Cow<'static, str> {
    let locale = app.locale;
    let total = app
        .search
        .matches
        .as_ref()
        .map_or(0, |matches| matches.items.len());
    if app.find_scope_stale() {
        locale.text("find-selection-stale")
    } else if app.search.is_running() {
        locale.text("find-searching")
    } else if app.search.cancelled {
        locale.text("find-cancelled")
    } else if app.search.error.is_some() {
        locale.text("find-invalid")
    } else if app.find_text.is_empty() {
        "".into()
    } else if app
        .search
        .matches
        .as_ref()
        .is_some_and(|matches| matches.limited)
    {
        locale.with("find-limited", [("total", total.into())])
    } else if let Some(index) = app.search.current_index(app.tabs[app.cur].buf.regions()) {
        locale.with(
            "find-current",
            [("index", (index + 1).into()), ("total", total.into())],
        )
    } else if total == 0 {
        locale.text("find-none")
    } else {
        locale.with("find-count", [("total", total.into())])
    }
}

fn find_button(
    ui: &mut Ui,
    font: &FontId,
    label: &str,
    description: &str,
    enabled: bool,
    width: f32,
) -> bool {
    let size = vec2(width.max(0.0), FIND_ROW_HEIGHT);
    let button = Button::new(RichText::new(label).font(font.clone()))
        .min_size(size)
        .truncate();
    let response = ui
        .allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
            ui.add_enabled(enabled, button)
        })
        .inner;
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, description));
    response
        .on_hover_text(description)
        .on_disabled_hover_text(description)
        .clicked()
}

fn console(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context, pal: Palette) {
    let font = mono(theme::UI_FONT);
    let cid = crate::ui::console_id();
    let lines = app.console_lines.clone();
    let help = ["console-help-palette", "console-help-navigation"].map(|id| app.locale.text(id));
    let h = (ui.available_size().y - 26.0).max(16.0);
    ScrollArea::vertical()
        .id_salt("console_log")
        .auto_shrink([false, false])
        .max_height(h)
        .stick_to_bottom(true)
        .show(ui, |ui| {
            for l in help.into_iter().chain(lines.into_iter().map(std::borrow::Cow::Owned)) {
                ui.label(RichText::new(l).font(font.clone()).color(pal.panel_fg));
            }
        });
    ui.horizontal(|ui| {
        ui.label(RichText::new(">").font(font.clone()).color(pal.caret));
        let w = ui.available_width();
        let te = TextEdit::singleline(&mut app.console_text)
            .font(font.clone())
            .desired_width(w)
            .id(cid);
        ui.add(te);
    });
    let enter = ctx.input(|i| i.key_pressed(egui::Key::Enter));
    if enter && ctx.memory(|m| m.had_focus_last_frame(cid) || m.focused() == Some(cid)) {
        app.console_submit(ctx);
        if app.overlay.is_none() && app.panel_open && matches!(app.panel, PanelKind::Console) {
            app.focus(ctx, cid);
        }
    }
}

pub(super) fn prompt_line(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
    if matches!(app.prompt, Prompt::None) {
        return;
    }
    let pal = app.pal;
    let locale = app.locale;
    let what = match app.prompt {
        Prompt::GotoLine => "prompt-line",
        Prompt::OpenEncoded(_) => "prompt-open",
        Prompt::None => return,
    };
    let pid = crate::ui::prompt_id();
    let frame = Frame::new()
        .fill(pal.panel_bg)
        .inner_margin(Margin::symmetric(6i8, 3i8));
    egui::Panel::bottom("prompt")
        .exact_size(STATUS_H + 2.0)
        .frame(frame)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(locale.text(what)).font(mono(theme::UI_FONT)).color(pal.panel_fg));
                let te = TextEdit::singleline(&mut app.prompt_text)
                    .font(mono(theme::UI_FONT))
                    .desired_width(340.0)
                    .id(pid);
                ui.add(te);
                if matches!(app.prompt, Prompt::OpenEncoded(_))
                    && ui.button(locale.text("browse").into_owned()).clicked()
                {
                    let path = rfd::FileDialog::new().set_title(locale.text(what)).pick_file();
                    if let Some(path) = path {
                        app.submit_file_path(path, ctx);
                    }
                }
            });
            let focused = ctx.memory(|m| m.had_focus_last_frame(pid) || m.focused() == Some(pid));
            if focused && ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
                app.prompt_submit(ctx);
            } else if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                app.cancel_file_prompt(ctx);
            }
        });
}
