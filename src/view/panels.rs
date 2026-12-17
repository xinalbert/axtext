//! Find, Replace, Console, and the inline file and line prompts.

use super::mono;
use crate::cmd::{Cmd, PanelKind};
use crate::theme::{self, Palette};
use crate::ui::{App, Prompt, PANEL_H, STATUS_H};
use egui::{Frame, Margin, RichText, ScrollArea, Sides, TextEdit, Vec2};

pub(super) fn bottom_panel(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
    if !app.panel_open
        || ((app.tabs.is_empty() || app.table_preview_active()) && matches!(app.panel, PanelKind::Find | PanelKind::Replace))
    {
        return;
    }
    let kind = app.panel.clone();
    let h = match kind {
        PanelKind::Find => 58.0,
        PanelKind::Replace => 86.0,
        PanelKind::Console => PANEL_H,
    };
    let pal = app.pal;
    let frame = Frame::new()
        .fill(pal.panel_bg)
        .inner_margin(Margin::symmetric(6i8, 4i8));
    let ir = egui::Panel::bottom("panel")
        .exact_size(h)
        .frame(frame)
        .show(ui, |ui| match kind {
            PanelKind::Find | PanelKind::Replace => find_row(app, ui, ctx, pal),
            PanelKind::Console => console(app, ui, ctx, pal),
        });
    app.reg.panel = ir.response.rect;
}

fn find_row(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context, pal: Palette) {
    let locale = app.locale;
    let replacing = matches!(app.panel, PanelKind::Replace);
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
    ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);

    let (query_changed, navigation) = Sides::new().height(22.0).shrink_left().show(
        ui,
        |ui| {
            ui.label(RichText::new(locale.text("cmd-find")).font(font.clone()).color(pal.panel_fg));
            let field = TextEdit::singleline(&mut app.find_text)
                .font(font.clone())
                .background_color(pal.widget_bg)
                .hint_text(locale.text("find-placeholder").into_owned())
                .desired_width(ui.available_width())
                .return_key(None)
                .id(find_id);
            ui.add(field).changed()
        },
        |ui| {
            let close = find_button(ui, "×", &locale.text("find-close"), true);
            let select = find_button(
                ui,
                &locale.text("find-select-all"),
                &locale.text("find-select-matches"),
                can_select_all,
            );
            let next = find_button(ui, "↓", &locale.text("find-next-tip"), has_query);
            let previous = find_button(ui, "↑", &locale.text("find-previous-tip"), has_query);
            if close {
                Some(Cmd::HidePanel)
            } else if select {
                Some(Cmd::FindAll)
            } else if next {
                Some(Cmd::FindNext)
            } else if previous {
                Some(Cmd::FindPrev)
            } else {
                None
            }
        },
    );
    if query_changed {
        app.preview_find(ctx);
    } else if !app
        .search
        .is_for_document(app.tabs[app.cur].document_version())
    {
        app.run_find(ctx);
    }

    ui.horizontal(|ui| {
        let options = [
            ("Aa".into(), "find-case", app.find_case, Cmd::ToggleCaseSensitive),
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
                .add(egui::Button::new(label.into_owned()).selected(selected))
                .on_hover_text(locale.text(description).into_owned())
                .clicked()
            {
                app.run(cmd, ctx);
                app.focus(ctx, find_focus);
            }
        }
        let scope_enabled = app.can_toggle_find_scope(ctx);
        let scope = egui::Button::new(locale.text("find-in-selection").into_owned())
            .selected(app.search.in_selection);
        if ui.add_enabled(scope_enabled, scope)
            .on_disabled_hover_text(locale.text("find-in-selection-tip").into_owned())
            .clicked()
        {
            app.toggle_find_scope(ctx);
            app.focus(ctx, find_focus);
        }
        if replacing
            && ui
                .add(egui::Button::new(locale.text("find-preserve").into_owned()).selected(app.preserve_case))
                .on_hover_text(locale.text("find-preserve-tip").into_owned())
                .clicked()
        {
            app.run(Cmd::TogglePreserveCase, ctx);
            app.focus(ctx, find_focus);
        }

        let total = app
            .search
            .matches
            .as_ref()
            .map_or(0, |matches| matches.items.len());
        let status = if app.find_scope_stale() {
            locale.text("find-selection-stale")
        } else if app.search.is_running() {
            if ui.button(locale.text("find-cancel").into_owned()).clicked() {
                app.search.cancel();
            }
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
            locale.with("find-current", [("index", (index + 1).into()), ("total", total.into())])
        } else if total == 0 {
            locale.text("find-none")
        } else {
            locale.with("find-count", [("total", total.into())])
        };
        if !status.is_empty() {
            let label = ui.label(RichText::new(status).font(font.clone()).color(pal.text_dim));
            if let Some(error) = &app.search.error {
                label.on_hover_text(error);
            }
        }
    });

    let replacement = if replacing {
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
        Sides::new()
            .height(22.0)
            .shrink_left()
            .show(
                ui,
                |ui| {
                    ui.label(
                        RichText::new(locale.text("cmd-replace"))
                            .font(font.clone())
                            .color(pal.panel_fg),
                    );
                    let field = TextEdit::singleline(&mut app.replace_text)
                        .font(font.clone())
                        .background_color(pal.widget_bg)
                        .hint_text(locale.text("replace-placeholder").into_owned())
                        .desired_width(ui.available_width())
                        .return_key(None)
                        .id(replace_id);
                    ui.add(field);
                },
                |ui| {
                    let all = find_button(ui, &locale.text("cmd-replace-all"), &locale.text("replace-all-tip"), can_replace_all);
                    let current = find_button(
                        ui,
                        &locale.text("cmd-replace"),
                        &locale.text("replace-next-tip"),
                        can_replace,
                    );
                    if all {
                        Some(Cmd::ReplaceAll)
                    } else if current {
                        Some(Cmd::ReplaceCurrent)
                    } else {
                        None
                    }
                },
            )
            .1
    } else {
        None
    };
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

fn find_button(ui: &mut egui::Ui, label: &str, description: &str, enabled: bool) -> bool {
    let response = ui.add_enabled(enabled, egui::Button::new(label));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, description));
    response.on_hover_text(description).clicked()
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
