//! Drawing: the chrome panels and the text area.
//!
//! `paint` runs during the frame from `eframe::App::ui`. The chrome (tab bar,
//! side bar, bottom panel, prompt line, status bar) is laid out with egui
//! panels; whatever is left over becomes the text area, which is painted by
//! hand from the cached galleys in `paint.rs`. Every interactive rect is stored
//! in `app.reg` so `ui.rs` can turn raw pointer positions back into buffer
//! positions on the next frame.
//!
//! Sizes and colours come from `theme.rs`; each number is listed in
//! `MECHANICS.md` with how it was measured.

pub(crate) mod dialog;
mod sidebar;
mod tab_drag;
mod outline;
mod git;
mod activity;
mod project_search;
mod icons;
mod invisibles;
mod selection;
pub(crate) mod settings;

use crate::buffer::{Pt, Region};
use crate::cmd::{Cmd, OverlayMode, PanelKind};
use crate::paint;
use crate::prefs::Settings;
use crate::theme::{self, Palette};
use crate::ui::{
    App, FileDialog, Prompt, Reg, Tab, GUTTER_PAD, MINIMAP_W, OVERLAY_ROWS, OVERLAY_W, PANEL_H,
    STATUS_H, TEXT_PAD,
};
use axeguiponent::{
    CommandPalette, CommandPaletteEvent, CommandPaletteStyle, StatusBar, StatusBarStyle,
    StatusItem, TabBar, TabBarEvent, TabBarStyle, TabItem,
};
use egui::{
    pos2, Align2, Color32, FontId, Frame, Id, Margin, Pos2, Rect, RichText, ScrollArea, Sense, Sides,
    Stroke, StrokeKind, TextEdit, Vec2,
};

/// A find hit as the two columns it covers on one line.
type Hit = (std::ops::Range<Pt>, bool);

/// Everything the text painter needs, snapshotted before painting so the draw
/// helpers can keep borrowing the tab they were handed.
struct Geo {
    locale: crate::i18n::Locale,
    text: Rect,
    gutter: f32,
    row_h: f32,
    glyph_w: f32,
    small: FontId,
    scroll: Vec2,
    head: Pt,
    regions: Vec<Region>,
    brackets: Option<[Pt; 2]>,
    focused: bool,
    caret: Color32,
    /// Text the input method is composing right now (shown at the caret).
    preedit: String,
}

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
    if app.settings_prompt_open() {
        ui.disable();
    }
    app.reg = Reg::default();

    if cfg!(target_os = "macos") {
        tab_bar(app, ui, &ctx);
        if app.uses_in_window_menu() {
            menu_bar(app, ui, &ctx);
        }
    } else {
        menu_bar(app, ui, &ctx);
        tab_bar(app, ui, &ctx);
    }
    if app.settings_open() {
        app.draw_settings_toolbar(ui);
    } else {
        status_bar(app, ui, &ctx);
        activity::show(app, ui, &ctx);
        sidebar::show(app, ui, &ctx);
    }
    bottom_panel(app, ui, &ctx);
    prompt_line(app, ui, &ctx);
    editor(app, ui, &ctx);
    overlay(app, &ctx);
    file_dialog(app, &ctx);
    app.draw_settings_confirmation(&ctx);
    app.draw_file_operation(&ctx);
    git::dialogs(app, &ctx);
}

fn menu_bar(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
    let pal = app.pal;
    egui::Panel::top("axtext.menu")
        .frame(
            Frame::new()
                .fill(app.pal.tab_bar_bg)
                .inner_margin(Margin::symmetric(6, 2)),
        )
        .show(ui, |ui| {
            egui::MenuBar::new()
                .config(egui::containers::menu::MenuConfig::new().style(pal.menu_style()))
                .ui(ui, |ui| {
                    for &(id, commands) in crate::menu::GROUPS {
                        ui.menu_button(app.locale.text(id).into_owned(), |ui| {
                            command_buttons(app, ui, ctx, commands);
                        });
                    }
                });
        });
}

fn command_buttons(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context, commands: &[Cmd]) {
    for cmd in commands {
        if matches!(cmd, Cmd::FileAction(crate::ui::file_actions::FileAction::Open)) {
            ui.separator();
        }
        let enabled = if let Cmd::FileAction(action) = cmd {
            app.file_action_enabled(*action)
        } else if app.settings_open() {
            cmd.available_in_settings()
        } else {
            (!cmd.requires_document() || !app.tabs.is_empty())
                && (!cmd.edits_document() || !app.tabs.get(app.cur).is_some_and(Tab::is_read_only))
        };
        if ui
            .add_enabled(
                enabled,
                egui::Button::new(app.locale.text(cmd.describe().0).into_owned()),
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

fn tab_bar(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
    let traffic_lights_space = traffic_lights_space(app, ctx);
    let leading_drag_width = if traffic_lights_space > 0.0 {
        theme::TITLE_LEADING_DRAG_WIDTH
    } else {
        0.0
    };
    let leading_space = traffic_lights_space + leading_drag_width;
    let drag_width = if traffic_lights_space > 0.0 {
        theme::TITLE_DRAG_WIDTH
    } else {
        0.0
    };
    let pal = app.pal;
    let diff_tab = app.source_control.diff_open && !app.settings_open();
    let active = if app.settings_form_open() {
        app.settings_tab_ids().map(|ids| ids[1])
    } else if diff_tab && app.source_control.diff_active {
        Some(crate::ui::source_control::DIFF_TAB)
    } else { app.tabs.get(app.cur).map(|tab| tab.id) };
    let locale = app.locale;
    let settings_tabs = app.settings_tab_ids();
    let names: Vec<_> = app
        .tabs
        .iter()
        .filter(|tab| !app.settings_form_open() || Some(tab.id) == active)
        .filter(|tab| settings_tabs.is_none_or(|ids| ids.contains(&tab.id)))
        .map(|tab| (tab, app.tab_label(tab)))
        .collect();
    let mut tabs: Vec<_> = names
        .iter()
        .map(|(tab, name)| TabItem {
            id: tab.id,
            label: name,
            dirty: tab.buf.dirty,
        })
        .collect();
    let diff_label = app.source_control.selected.as_ref().map(|(change, _)| {
        format!("{} · {}", change.path.file_name().unwrap_or_default().to_string_lossy(), locale.text("git-diff"))
    }).unwrap_or_default();
    if diff_tab {
        tabs.push(TabItem { id: crate::ui::source_control::DIFF_TAB, label: &diff_label, dirty: false });
    }
    let style = TabBarStyle {
        height: theme::TAB_BAR_H,
        min_tab_width: theme::TAB_MIN_WIDTH,
        label_padding: theme::TAB_INNER_MARGIN,
        font: app.ui_font.clone(),
        active_fill: pal.tab_active_bg,
        inactive_fill: Color32::TRANSPARENT,
        active_text: pal.foreground,
        inactive_text: pal.tab_fg_dim,
        accent: pal.caret,
        border: pal.border,
        hover_border: pal.caret,
        button_fill: theme::blend(pal.tab_fg, 0.10, pal.tab_bar_bg),
    };
    let frame = Frame::new()
        .fill(pal.tab_bar_bg)
        .inner_margin(Margin::symmetric(4, 0));
    let panel = egui::Panel::top("tabs")
        .exact_size(theme::TAB_BAR_H)
        .show_separator_line(false)
        .frame(frame)
        .show(ui, |ui| {
            let height = style.height;
            let top = ui.cursor().top();
            let detach_bounds = Rect::from_min_max(
                Pos2::new(ui.max_rect().left(), top),
                Pos2::new(ui.max_rect().right(), top + height),
            ).expand(12.0);
            let sides = Sides::new().height(height).shrink_left();
            let settings_open = settings_tabs.is_some();
            let (((event, reorder), tabs_right), drag_right) = sides.show(
                ui,
                |ui| {
                    // The tab component starts nested horizontal layouts at the interaction height.
                    ui.spacing_mut().interact_size.y = height;
                    // Map a normal vertical wheel onto this horizontal tab list.
                    ui.style_mut().always_scroll_the_only_direction = true;
                    let tabs_limit = ui.max_rect();
                    let tab_clip = Rect::from_min_max(
                        Pos2::new(tabs_limit.left() + leading_space, tabs_limit.top()),
                        tabs_limit.max,
                    );
                    if leading_space > 0.0 {
                        // Keep scrolled tabs and their controls out of the reserved drag area.
                        ui.add_space(leading_space);
                        ui.set_clip_rect(ui.clip_rect().intersect(tab_clip));
                    }
                    let bar = TabBar::new(Id::unique("axtext.tabs")).style(style).connected();
                    let bar = if settings_open {
                        bar
                    } else {
                        bar.detach_outside(detach_bounds)
                    };
                    let event = bar.show(ui, &tabs, active);
                    let documents = if diff_tab { &tabs[..tabs.len() - 1] } else { &tabs[..] };
                    let reorder = if settings_open {
                        None
                    } else {
                        tab_drag::show(ui, documents, detach_bounds, tab_clip)
                    };
                    ((event, reorder), ui.min_rect().right().min(tabs_limit.right()))
                },
                |ui| {
                    let right = ui.max_rect().right();
                    // The right side is laid out first, reserving blank window-drag space.
                    ui.add_space(drag_width);
                    right
                },
            );
            if leading_drag_width > 0.0 {
                let left = ui.max_rect().left() + traffic_lights_space;
                let rect = Rect::from_min_max(
                    Pos2::new(left, top),
                    Pos2::new(left + leading_drag_width, top + height),
                );
                window_drag_area(ui, ctx, rect, "axtext.leading_title_drag");
            }
            if drag_width > 0.0 && tabs_right < drag_right {
                let rect = Rect::from_min_max(
                    Pos2::new(tabs_right, top),
                    Pos2::new(drag_right, top + height),
                );
                window_drag_area(ui, ctx, rect, "axtext.title_drag");
            }
            (event, reorder)
        });
    app.reg.tabs = panel.response.rect;
    let (event, reorder) = panel.inner;
    if let Some(drag) = reorder {
        if let Some(index) = app.tabs.iter().position(|tab| tab.id == drag.id) {
            if app.cur != index {
                app.cur = index;
                app.sync_split();
                app.layout_dirty = true;
                app.focus_editor(ctx);
            }
        }
        if drag.released {
            app.reorder_tab(drag.id, drag.target);
        }
    }
    match event {
        Some(TabBarEvent::Select(id)) => {
            if id == crate::ui::source_control::DIFF_TAB {
                app.activate_git_diff(ctx);
            } else if let Some(index) = app.tabs.iter().position(|tab| tab.id == id) {
                app.cur = index;
                app.sync_split();
                app.layout_dirty = true;
                app.focus_editor(ctx);
            }
        }
        Some(TabBarEvent::Close(id)) => {
            if id == crate::ui::source_control::DIFF_TAB {
                app.close_git_diff(ctx);
            } else if let Some(index) = app.tabs.iter().position(|tab| tab.id == id) {
                app.close_tab(index, ctx);
            }
        }
        Some(TabBarEvent::Detach(id)) if id != crate::ui::source_control::DIFF_TAB => app.move_to_new_window(id, ctx),
        Some(TabBarEvent::Detach(_)) => {},
        Some(TabBarEvent::New) if settings_tabs.is_some() => app.new_tab_from_settings(ctx),
        Some(TabBarEvent::New) => app.run(Cmd::New, ctx),
        None => {}
    }
}

fn window_drag_area(ui: &mut egui::Ui, ctx: &egui::Context, rect: Rect, id: &'static str) {
    let drag = ui
        .interact(rect, Id::unique(id), Sense::drag())
        .on_hover_cursor(egui::CursorIcon::Grab);
    if drag.drag_started_by(egui::PointerButton::Primary) {
        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
}

fn traffic_lights_space(_app: &App, _ctx: &egui::Context) -> f32 {
    #[cfg(target_os = "macos")]
    if !_ctx.input(|input| input.viewport().fullscreen.unwrap_or(false)) {
        return _app.traffic_lights_width / _ctx.zoom_factor();
    }
    0.0
}

// --------------------------------------------------------------- status bar

fn status_bar(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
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
    let mut message = Vec::new();
    let git_branch = app.source_control.snapshot.as_ref().filter(|_| app.settings.git_enabled)
        .map(|snapshot| format!("Git: {}", snapshot.branch));
    if let Some(branch) = &git_branch { message.push(StatusItem::button(branch, Action::Git)); }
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
                let action = StatusBar::new(Id::unique("axtext.status"))
                    .style(style)
                    .show(ui, message.as_slice(), &right);
                if toggle.clicked() { Some(Action::Sidebar) } else { action }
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
        Some(Action::Git) => app.run(Cmd::ShowGit, ctx),
        None => {}
    }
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

// ------------------------------------------------------------- bottom panel

fn bottom_panel(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
    if !app.panel_open
        || (app.tabs.is_empty() && matches!(app.panel, PanelKind::Find | PanelKind::Replace))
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
        let status = if app.search.is_running() {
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
        app.focus(ctx, cid);
    }
}

// -------------------------------------------------------------- prompt line

fn prompt_line(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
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

fn file_dialog(app: &mut App, ctx: &egui::Context) {
    use crate::file_io::{Encoding, LineEnding};
    use egui::containers::menu::{MenuButton, MenuConfig};

    let Some(dialog) = app.file_dialog() else {
        return;
    };
    let locale = app.locale;
    let cancel = locale.text("cancel");
    let id = Id::unique("axtext.file_dialog");
    let pal = app.pal;
    match dialog {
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

// ------------------------------------------------------------------- editor

fn editor(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
    use crate::ui::split::{Direction, Pane};

    app.sync_split();
    let frame = Frame::new().fill(app.pal.background).inner_margin(Margin::same(0));
    egui::CentralPanel::default().frame(frame).show(ui, |ui| {
        let rect = ui.available_rect_before_wrap();
        if app.settings_form_open() {
            app.apply_pane_geometry(Pane::default());
            app.draw_settings_form(ui);
            return;
        }
        if app.source_control.diff_active {
            app.apply_pane_geometry(Pane::default());
            git::editor(app, ui, ctx);
            return;
        }
        if app.tabs.is_empty() {
            app.apply_pane_geometry(Pane::default());
            ui.vertical_centered(|ui| {
                ui.add_space((rect.height() * 0.5 - 48.0).max(0.0));
                ui.label(RichText::new(app.locale.text("empty-editor")).color(app.pal.text_dim));
                ui.add_space(12.0);
                if ui.button(app.locale.text("cmd-new")).clicked() {
                    app.run(Cmd::New, ctx);
                }
                if ui.button(app.locale.text("cmd-open")).clicked() {
                    app.run(Cmd::Open, ctx);
                }
            });
            return;
        }
        let Some(split) = &mut app.split else {
            let geometry = editor_pane(app, ui, ctx, rect, app.cur, true);
            app.apply_pane_geometry(geometry);
            return;
        };
        let direction = split.direction;
        let active = split.active;
        let tabs = split.tabs;
        let horizontal = direction == Direction::Right;
        let length = if horizontal { rect.width() } else { rect.height() };
        let start = if horizontal { rect.left() } else { rect.top() };
        let grip_rect = |center| {
            if horizontal {
                Rect::from_min_max(pos2(center - 3.0, rect.top()), pos2(center + 3.0, rect.bottom()))
            } else {
                Rect::from_min_max(pos2(rect.left(), center - 3.0), pos2(rect.right(), center + 3.0))
            }
        };
        let grip = ui.interact(
            grip_rect(start + length * split.fraction),
            Id::unique("axtext.split.divider"),
            Sense::drag(),
        ).on_hover_and_drag_cursor(if horizontal { egui::CursorIcon::ResizeHorizontal } else { egui::CursorIcon::ResizeVertical });
        if let Some(pointer) = grip.interact_pointer_pos().filter(|_| grip.dragged()) {
            let axis = if horizontal { pointer.x } else { pointer.y };
            split.fraction = ((axis - start) / length.max(1.0)).clamp(0.1, 0.9);
        }
        let divider = grip_rect(start + length * split.fraction);
        let bounds = if horizontal {
            [rect.with_max_x(divider.left()), rect.with_min_x(divider.right())]
        } else {
            [rect.with_max_y(divider.top()), rect.with_min_y(divider.bottom())]
        };
        let color = if grip.hovered() || grip.dragged() { app.pal.caret } else { app.pal.border };
        ui.painter().rect_filled(divider, 0.0, app.pal.tab_bar_bg);
        if horizontal {
            ui.painter().vline(divider.center().x, divider.y_range(), Stroke::new(1.0, color));
        } else {
            ui.painter().hline(divider.x_range(), divider.center().y, Stroke::new(1.0, color));
        }
        let mut panes = [Pane::default(); 2];
        for pane in 0..2 {
            let Some(index) = app.tabs.iter().position(|tab| tab.id == tabs[pane]) else { continue };
            let mut child = ui.new_child(egui::UiBuilder::new().id_salt(("editor-pane", pane)).max_rect(bounds[pane]));
            child.set_clip_rect(ui.clip_rect().intersect(bounds[pane]));
            panes[pane] = editor_pane(app, &mut child, ctx, bounds[pane], index, pane == active);
        }
        if let Some(split) = &mut app.split {
            split.panes = panes;
        }
        app.apply_pane_geometry(panes[active]);
    });
}

fn editor_pane(
    app: &mut App,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    rect: Rect,
    index: usize,
    active: bool,
) -> crate::ui::split::Pane {
    use crate::ui::split::Pane;

    let locale = app.locale;
    let pal = app.pal;
    let plain = app.tabs[index].buf.fast_layout;
    let wrap = app.settings.wrap_enabled() && !plain;
    let show_mini = !plain && app.show_minimap() && rect.width() > 360.0;
    let show_outline = show_mini && app.settings.code_outline && !app.settings_open();
    let minimap_width = if show_outline {
        app.settings.outline_width.clamp(160.0, 480.0).min(rect.width() * 0.45)
    } else if show_mini { MINIMAP_W } else { 0.0 };
    let scrollbar_width = 10.0;
    let horizontal_height = if wrap { 0.0 } else { scrollbar_width };
    let text = Rect::from_min_max(
        rect.min,
        Pos2::new(
            (rect.right() - minimap_width - scrollbar_width).max(rect.left()),
            (rect.bottom() - horizontal_height).max(rect.top()),
        ),
    );
    let minimap = if show_mini {
        Rect::from_min_max(
            Pos2::new(rect.right() - minimap_width, rect.top()),
            rect.max,
        )
    } else {
        Rect::NOTHING
    };

    let editor_hit = if app.side_open && rect.left() == ui.max_rect().left() {
        // The sidebar splitter extends into the editor gutter.
        text.with_min_x(
            (text.left() + ui.style().interaction.resize_grab_radius_side).min(text.right()),
        )
    } else {
        text
    };
    let editor_id = crate::ui::edit_id();
    if active && !app.settings_prompt_open() {
        let resp = ui.interact(editor_hit, editor_id, Sense::click_and_drag());
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::MultilineTextInput, true, locale.text("editor-accessibility"))
        });
        if app.tabs[index].is_read_only() {
            ctx.accesskit_node_builder(editor_id, |node| node.set_read_only());
        }
        egui::Popup::context_menu(&resp).style(pal.menu_style()).show(|ui| {
            command_buttons(
                app,
                ui,
                ctx,
                &[
                    Cmd::Cut,
                    Cmd::Copy,
                    Cmd::RequestPaste,
                    Cmd::SelectAll,
                    Cmd::Find,
                    Cmd::Replace,
                ],
            );
        });
        if resp.clicked() {
            app.focus(ctx, editor_id);
        }
        ctx.memory_mut(|memory| {
            memory.set_focus_lock_filter(
                editor_id,
                egui::EventFilter {
                    tab: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    ..Default::default()
                },
            );
        });
    }
    let focused = active && ctx.memory(|m| m.focused() == Some(editor_id));

    let settings = app.settings.clone();
    let row_h = app.row_h;
    let glyph_w = app.glyph_w;
    let caret = app.caret_color();
    let font_id = app.font_id.clone();
    let find_on = app.panel_open
        && !app.find_text.is_empty()
        && matches!(app.panel, PanelKind::Find | PanelKind::Replace);
    let tab = &mut app.tabs[index];
    tab.update_folds();
    tab.doc.configure_invisibles(&settings);
    let grammar_scope = app.grammars.scope(
        &tab.syntax,
        tab.buf.path.as_deref(),
        tab.buf.line_text(0),
    );
    let grammar = grammar_scope.map(|scope| (app.grammars.as_ref(), scope));
    let gutter = gutter_width(glyph_w, tab.buf.lines().len());
    let content_width = (text.width() - gutter - TEXT_PAD).max(1.0);
    let ending_width = if crate::prefs::Invisible::endings().into_iter().any(|ending| {
        settings.invisible_character_visibility.get(ending).unwrap_or(settings.show_line_endings)
    }) {
        glyph_w * if settings.line_ending_style == crate::prefs::LineEndingStyle::Name { 5.0 } else { 2.0 }
    } else { 0.0 };
    let available_width = (content_width - ending_width).max(16.0);
    let wrap_width = if settings.wrap_width > 0 {
        available_width.min(settings.wrap_width as f32 * glyph_w)
    } else {
        available_width
    };
    let mut scroll = Vec2::new(if wrap { 0.0 } else { tab.buf.scroll_x }, tab.buf.scroll_y);
    tab.doc.sync(
        &tab.buf,
        grammar,
        ctx,
        &pal,
        &font_id,
        glyph_w,
        row_h,
        wrap,
        wrap_width,
        plain,
        scroll,
        text.height(),
    );
    let max_y = (tab.doc.total_height() - text.height()).max(0.0);
    if scroll.y > max_y {
        scroll.y = max_y;
        tab.buf.scroll_y = max_y;
        tab.doc.sync(
            &tab.buf,
            grammar,
            ctx,
            &pal,
            &font_id,
            glyph_w,
            row_h,
            wrap,
            wrap_width,
            plain,
            scroll,
            text.height(),
        );
    }
    let visible = tab.doc.visible_lines(scroll.y, text.height());
    if active {
        app.accessibility.update(
            ui,
            tab,
            &visible,
            Pos2::new(text.left() + gutter + TEXT_PAD - scroll.x, text.top() - scroll.y),
            glyph_w,
        );
    }
    let hits: Vec<Hit> = if find_on && app.search.is_for_document(tab.document_version()) {
        let current = app.search.current_index(tab.buf.regions());
        app.search
            .matches
            .as_ref()
            .map_or_else(Vec::new, |matches| {
                let first = visible.first().copied().unwrap_or(0);
                let last = visible.last().copied().unwrap_or(first);
                let start = matches
                    .items
                    .partition_point(|hit| hit.region.range().end.line < first);
                matches.items[start..]
                    .iter()
                    .take_while(|hit| hit.region.range().start.line <= last)
                    .enumerate()
                    .map(|(index, hit)| (hit.region.range(), current == Some(start + index)))
                    .collect()
            })
    } else {
        Vec::new()
    };
    let geo = Geo {
        locale,
        text,
        gutter,
        row_h,
        glyph_w,
        small: mono(theme::UI_FONT_SM),
        scroll,
        head: tab.buf.head(),
        regions: tab.buf.regions().to_vec(),
        brackets: tab.brackets(),
        focused,
        caret,
        preedit: if active { app.preedit.clone() } else { String::new() },
    };
    let doc_height = tab.doc.total_height();
    let fold = paint_text(ui, &pal, &settings, tab, &geo, &visible, &hits);
    let mut outline_action = if show_outline {
        outline::show(ui, tab, minimap, text.height(), &settings, pal, locale)
    } else { None };
    if show_mini && !show_outline {
        paint_minimap(ui, &pal, tab, minimap, text.height());
        let response = ui.interact(minimap, Id::unique("axtext.minimap").with(tab.id), Sense::hover());
        let mut switch = false;
        egui::Popup::context_menu(&response).style(pal.menu_style()).show(|ui| {
            if ui.button(locale.text("outline-title")).clicked() {
                switch = true;
                ui.close();
            }
        });
        if switch { outline_action = Some(outline::Action::Minimap); }
    }
    let vertical = Rect::from_min_max(
        Pos2::new(text.right(), text.top()),
        Pos2::new(text.right() + scrollbar_width, text.bottom()),
    );
    if let Some(value) = scrollbar(ui, vertical, true, scroll.y, text.height(), max_y, &pal) {
        tab.buf.scroll_y = value;
        ctx.request_repaint();
    }
    if !wrap {
        let horizontal = Rect::from_min_max(
            Pos2::new(text.left() + gutter, text.bottom()),
            Pos2::new(text.right(), text.bottom() + scrollbar_width),
        );
        let max_x = (tab.doc.widest_col() as f32 * glyph_w + ending_width - content_width).max(scroll.x);
        if let Some(value) =
            scrollbar(ui, horizontal, false, scroll.x, content_width, max_x, &pal)
        {
            tab.buf.scroll_x = value;
            ctx.request_repaint();
        }
    }
    if let Some(line) = fold {
        if active {
            app.run(Cmd::FoldAt(line), ctx);
        } else {
            tab.toggle_fold(line);
            ctx.request_repaint();
        }
    }
    if let Some(action) = outline_action {
        match action {
            outline::Action::Jump(point) => {
                if !active {
                    app.cur = index;
                    app.sync_split();
                }
                app.goto_line(point.line);
                app.tabs[index].buf.set_single_caret(point);
                app.after_edit(ctx);
                app.focus_editor(ctx);
            }
            outline::Action::Minimap => app.run(Cmd::ToggleCodeOutline, ctx),
            outline::Action::Follow => app.run(Cmd::ToggleOutlineFollow, ctx),
            outline::Action::Brackets => app.run(Cmd::ToggleOutlineBrackets, ctx),
        }
    }
    Pane { bounds: rect, text, minimap: if show_outline { Rect::NOTHING } else { minimap }, wrap_width, doc_height }

}

#[allow(clippy::too_many_arguments)]
fn scrollbar(
    ui: &mut egui::Ui,
    track: Rect,
    vertical: bool,
    offset: f32,
    size: f32,
    max: f32,
    palette: &Palette,
) -> Option<f32> {
    if max <= 0.0 || !track.is_positive() {
        return None;
    }
    let start = if vertical { track.top() } else { track.left() };
    let length = if vertical {
        track.height()
    } else {
        track.width()
    };
    let thumb = (length * size / (size + max)).max(14.0).min(length);
    let travel = length - thumb;
    let response = ui.interact(
        track,
        ui.scope_id().with(("editor_scroll", vertical)),
        Sense::click_and_drag(),
    );
    let next = if response.dragged() || response.clicked() {
        response.interact_pointer_pos().map(|point| {
            let position = if vertical { point.y } else { point.x };
            (position - start - thumb / 2.0).clamp(0.0, travel) / travel.max(1.0) * max
        })
    } else {
        None
    };
    let leading = start + travel * (next.unwrap_or(offset) / max).clamp(0.0, 1.0);
    let thumb = if vertical {
        Rect::from_min_size(
            Pos2::new(track.left() + 2.0, leading),
            Vec2::new(track.width() - 4.0, thumb),
        )
    } else {
        Rect::from_min_size(
            Pos2::new(leading, track.top() + 2.0),
            Vec2::new(thumb, track.height() - 4.0),
        )
    };
    ui.painter().rect_filled(track, 0.0, palette.gutter_bg);
    ui.painter().rect_filled(
        thumb,
        3.0,
        if response.hovered() || response.dragged() {
            palette.text_dim
        } else {
            palette.border
        },
    );
    next
}

pub(crate) fn gutter_width(glyph_w: f32, lines: usize) -> f32 {
    let digits = lines.max(1).to_string().len().max(2) as f32;
    digits * glyph_w + 2.0 * GUTTER_PAD
}

fn configured_color(hex: Option<&str>, fallback: Color32) -> Color32 {
    hex.and_then(|value| Color32::from_hex(value).ok())
        .unwrap_or(fallback)
}

fn paint_text(
    ui: &mut egui::Ui,
    pal: &Palette,
    settings: &Settings,
    tab: &Tab,
    g: &Geo,
    lines: &[usize],
    hits: &[Hit],
) -> Option<usize> {
    let document = &tab.buf;
    let gutter = Rect::from_min_max(
        g.text.min,
        Pos2::new(g.text.left() + g.gutter, g.text.bottom()),
    );
    let gutter_painter = ui.painter_at(gutter);
    if settings.show_line_numbers {
        gutter_painter.rect_filled(gutter, 0.0, pal.gutter_bg);
    }
    let content = Rect::from_min_max(Pos2::new(gutter.right(), g.text.top()), g.text.max);
    let painter = ui.painter_at(content);
    let left = content.left() + TEXT_PAD - g.scroll.x;
    let top_for = |line| content.top() + tab.doc.y_of(line) - g.scroll.y;
    if settings.highlight_line && lines.contains(&g.head.line) {
        let y = top_for(g.head.line);
        painter.rect_filled(
            Rect::from_min_max(
                Pos2::new(content.left(), y),
                Pos2::new(
                    content.right(),
                    y + tab.doc.rows_of(g.head.line) as f32 * g.row_h,
                ),
            ),
            0.0,
            configured_color(settings.highlight_line_color.as_deref(), pal.highlight_line),
        );
    }
    let ruler_stroke = Stroke::new(
        settings.ruler_width,
        configured_color(settings.ruler_color.as_deref(), pal.ruler),
    );
    let draw_ruler = |x| {
        if content.x_range().contains(x) {
            painter.line_segment(
                [Pos2::new(x, content.top()), Pos2::new(x, content.bottom())],
                ruler_stroke,
            );
        }
    };
    if settings.show_rulers {
        for column in &settings.rulers {
            draw_ruler(left + *column as f32 * g.glyph_w);
        }
    }
    if settings.draw_centered {
        draw_ruler(content.center().x);
    }

    selection::show(&painter, tab, g, lines, left, top_for, pal);
    let guides = !document.fast_layout && settings.indent_guides_enabled();
    let guide_stroke = Stroke::new(
        settings.indent_guide_width,
        configured_color(settings.indent_guide_color.as_deref(), pal.indent_guide),
    );
    let mut fold_clicked = None;
    for &line in lines {
        let Some(galley) = tab.doc.galley(line) else {
            continue;
        };
        let y = top_for(line);
        let columns = tab.doc.visible_columns(line);
        let x = left + columns.start as f32 * g.glyph_w;
        let coords = Vec2::new(x, y);
        let bound = |col| tab.doc.galley_column(line, col);

        if guides {
            let step = document.tab_size.max(1);
            let indentation = crate::buffer::leading_width(document.line_text(line), step);
            for col in (step..=indentation).step_by(step) {
                let x = left + col as f32 * g.glyph_w;
                if content.x_range().contains(x) {
                    painter.line_segment(
                        [
                            Pos2::new(x, y),
                            Pos2::new(x, y + tab.doc.rows_of(line) as f32 * g.row_h),
                        ],
                        guide_stroke,
                    );
                }
            }
        }

        for (range, current) in hits {
            if line < range.start.line || line > range.end.line {
                continue;
            }
            let color = if *current { pal.find_staged } else { pal.find_match };
            let first = if line == range.start.line {
                range.start.col
            } else {
                columns.start
            };
            let last = if line == range.end.line {
                range.end.col
            } else {
                columns.end
            };
            if range.is_empty() && (columns.start..=columns.end).contains(&first)
            {
                let marker =
                    paint::caret_rect(galley, bound(first), g.row_h).expand2(Vec2::new(1.0, 0.0));
                painter.rect_filled(marker.translate(coords), 0.0, color);
            } else {
                for rect in paint::range_rects(galley, bound(first), bound(last)) {
                    painter.rect_filled(rect.translate(coords), 0.0, color);
                }
            }
        }
        painter.galley(Pos2::new(x, y), galley.clone(), pal.foreground);

        if let Some(pair) = g.brackets {
            for point in pair
                .into_iter()
                .filter(|point| point.line == line && columns.contains(&point.col))
            {
                let rect = paint::caret_rect(galley, bound(point.col), g.row_h).translate(coords);
                painter.line_segment(
                    [
                        rect.left_bottom(),
                        rect.left_bottom() + Vec2::new(g.glyph_w, 0.0),
                    ],
                    Stroke::new(1.5, pal.bracket),
                );
            }
        }

        invisibles::show(&painter, tab, line, coords, g, settings, pal);

        let folded = tab.folds.iter().any(|range| range.start == line + 1);
        if folded
            || (crate::code::can_fold(document, line)
                && crate::code::fold_range(document, line).is_some())
        {
            let control =
                Rect::from_min_size(Pos2::new(gutter.left() + 2.0, y), Vec2::new(14.0, g.row_h));
            let button = ui
                .put(
                    control,
                    egui::Button::new(if folded { "+" } else { "-" }).frame(false),
                )
                .on_hover_text(g.locale.text(if folded { "editor-expand" } else { "editor-fold" }).into_owned());
            if button.clicked() {
                fold_clicked = Some(line);
            }
            if folded {
                let end = paint::caret_rect(galley, bound(columns.end), g.row_h).translate(coords);
                let label = end.right_center() + Vec2::new(8.0, 0.0);
                painter.text(
                    label,
                    Align2::LEFT_CENTER,
                    "…",
                    g.small.clone(),
                    pal.text_dim,
                );
            }
        }

        if settings.show_line_numbers {
            gutter_painter.text(
                Pos2::new(gutter.right() - GUTTER_PAD, y + g.row_h / 2.0),
                Align2::RIGHT_CENTER,
                (line + 1).to_string(),
                g.small.clone(),
                if line == g.head.line && g.focused {
                    pal.gutter_fg
                } else {
                    pal.text_dim
                },
            );
        }
    }

    if g.focused {
        for region in &g.regions {
            let point = region.head;
            let columns = tab.doc.visible_columns(point.line);
            if !lines.contains(&point.line) || !(columns.start..=columns.end).contains(&point.col) {
                continue;
            }
            let Some(galley) = tab.doc.galley(point.line) else {
                continue;
            };
            let local = paint::caret_rect(
                galley,
                tab.doc.galley_column(point.line, point.col),
                g.row_h,
            );
            let origin = Pos2::new(
                left + columns.start as f32 * g.glyph_w + local.left(),
                top_for(point.line) + local.top(),
            );
            let mut x = origin.x;
            if !g.preedit.is_empty() && point == g.head {
                let preedit = painter.layout(
                    g.preedit.clone(),
                    FontId::monospace(g.row_h.max(8.0)),
                    pal.foreground,
                    f32::INFINITY,
                );
                let width = preedit.size().x.max(g.glyph_w);
                painter.galley(origin, preedit, pal.foreground);
                painter.line_segment(
                    [
                        origin + Vec2::new(0.0, g.row_h - 1.0),
                        origin + Vec2::new(width, g.row_h - 1.0),
                    ],
                    Stroke::new(1.0, g.caret),
                );
                x += width;
            }
            painter.rect_filled(
                Rect::from_min_size(
                    Pos2::new(x, origin.y),
                    Vec2::new(theme::CARET_WIDTH, g.row_h),
                ),
                0.0,
                g.caret,
            );
        }
    }
    fold_clicked
}

// ------------------------------------------------------------------ minimap

fn paint_minimap(ui: &mut egui::Ui, pal: &Palette, tab: &Tab, rect: Rect, view_h: f32) {
    if !rect.is_positive() {
        return;
    }
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, pal.minimap_bg());
    let total = tab.doc.total_height().max(rect.height());
    let scale = rect.height() / total;
    let fg = pal.minimap_fg();
    let n = tab.buf.lines().len();
    let step = n.div_ceil(rect.height().max(1.0) as usize).max(1);
    let bar_w = (rect.width() - 4.0).max(4.0);
    for line in (0..n).step_by(step) {
        let rows = tab.doc.rows_of(line).max(1) as f32;
        let y = rect.top() + tab.doc.y_of(line) * scale;
        if y > rect.bottom() {
            break;
        }
        let len = tab.buf.line_len(line).min(160) as f32;
        let w = (len / 160.0 * bar_w).max(1.0);
        painter.rect_filled(
            Rect::from_min_max(
                Pos2::new(rect.left() + 2.0, y),
                Pos2::new(rect.left() + 2.0 + w, y + rows * scale),
            ),
            0.0,
            fg,
        );
    }
    let vh = (view_h * scale).max(4.0);
    let vy = rect.top() + tab.buf.scroll_y * scale;
    painter.rect_filled(
        Rect::from_min_max(Pos2::new(rect.left(), vy), Pos2::new(rect.right(), vy + vh)),
        0.0,
        pal.minimap_viewport,
    );
}

// ------------------------------------------------------------------ overlay

fn overlay(app: &mut App, ctx: &egui::Context) {
    let Some(overlay) = app.overlay.as_mut() else {
        return;
    };
    let pal = app.pal;
    let id = crate::ui::palette_id();
    let frame = pal.popup_frame(&ctx.global_style(), Margin::ZERO);
    let style = CommandPaletteStyle {
        fill: Color32::TRANSPARENT,
        border: Stroke::new(frame.stroke.width, Color32::TRANSPARENT),
        accent: pal.caret,
        text: pal.overlay_fg,
        muted_text: pal.text_dim,
        selection_fill: pal.widget_button_active,
        hover_fill: pal.widget_button_hover,
        font: mono(theme::UI_FONT),
        detail_font: mono(theme::UI_FONT_SM),
    };
    let palette = CommandPalette::new(id)
        .prompt(prompt_text(overlay.mode))
        .width(OVERLAY_W)
        .top_offset(24.0 + app.reg.tabs.height().max(theme::TAB_BAR_H))
        .visible_rows(OVERLAY_ROWS)
        .style(style);
    // Reserve the shared frame behind the palette widgets once the area is sized.
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, id));
    let background = egui::AreaState::load(ctx, id)
        .and_then(|state| state.size)
        .map(|_| painter.add(egui::Shape::Noop));
    let response = palette.show(ctx, &mut overlay.state, |query| {
        overlay.candidates.results(query)
    });
    app.reg.palette = response.response.rect;
    if let Some(background) = background {
        painter.set(background, frame.paint(app.reg.palette - frame.total_margin()));
    }
    match response.inner {
        Some(CommandPaletteEvent::Submit(id)) => app.overlay_activate(id, ctx),
        Some(CommandPaletteEvent::Dismiss) => app.close_overlay(ctx),
        None => {}
    }
}

fn prompt_text(mode: OverlayMode) -> &'static str {
    match mode {
        OverlayMode::Files => "> ",
        OverlayMode::Commands => ": ",
        OverlayMode::Symbols => "@",
        OverlayMode::Syntax | OverlayMode::Language | OverlayMode::Whitespace => "",
    }
}

/// The caret rect in window space, used by the screenshot check and by tests.
pub fn caret_rect(app: &App) -> Option<Rect> {
    let tab = app.tabs.get(app.cur)?;
    let p = tab.buf.head();
    let galley = tab.doc.galley(p.line)?;
    let g = &app.reg.text;
    let offset = tab.doc.column_offset(p.line);
    let left = g.left()
        + gutter_width(app.glyph_w, tab.buf.lines().len())
        + TEXT_PAD
        + offset as f32 * app.glyph_w;
    let top = g.top() + tab.doc.y_of(p.line) - tab.buf.scroll_y;
    let local = paint::caret_rect(galley, tab.doc.galley_column(p.line, p.col), app.row_h);
    let scroll = if app.settings.wrap_enabled() && !tab.buf.fast_layout {
        0.0
    } else {
        tab.buf.scroll_x
    };
    Some(local.translate(Vec2::new(left - scroll, top)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, RawInput, ViewportCommand, ViewportId};

    struct TabFrame {
        window_drag: bool,
        rects: std::collections::HashMap<u64, Rect>,
    }

    fn tab_frame(app: &mut App, ctx: &egui::Context, events: Vec<Event>) -> TabFrame {
        let mut rects = std::collections::HashMap::new();
        let output = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 500.0))),
                events,
                ..Default::default()
            },
            |ui| {
                tab_bar(app, ui, ctx);
                // Responses are current only inside the pass; outside it egui may
                // return the previous geometry after the widget buffers swap.
                rects = app
                    .tabs
                    .iter()
                    .filter_map(|tab| {
                        let response =
                            ctx.read_response(Id::unique("axtext.tabs").with(("tab", tab.id)))?;
                        Some((tab.id, response.rect))
                    })
                    .collect();
            },
        );
        let starts_window_drag = output.viewport_output[&ViewportId::ROOT]
            .commands
            .contains(&ViewportCommand::StartDrag);
        output.drop_without_applying_deltas();
        TabFrame {
            window_drag: starts_window_drag,
            rects,
        }
    }

    fn drag_tab(app: &mut App, ctx: &egui::Context, start: Pos2, end: Pos2) {
        let button = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        for events in [
            vec![Event::PointerMoved(start), button(start, true)],
            vec![Event::PointerMoved(end)],
            vec![button(end, false)],
        ] {
            assert!(!tab_frame(app, ctx, events).window_drag);
        }
    }

    #[test]
    fn tab_drags_reorder_both_directions_and_preserve_the_original_buffer() {
        for zoom in [1.0, 2.0] {
            let ctx = egui::Context::default();
            ctx.set_zoom_factor(zoom);
            let settings = Settings::default();
            let mut app = App::new(settings, &[], None, None);
            app.pal.apply(&ctx);
            app.tabs = (0..3)
                .map(|_| Tab::new(crate::buffer::Buffer::untitled(&app.settings)))
                .collect();
            app.cur = 0;
            app.tabs[0].buf.insert("unsaved", 0.0);
            let ids: Vec<_> = app.tabs.iter().map(|tab| tab.id).collect();
            let frame = tab_frame(&mut app, &ctx, vec![]);
            let source = frame.rects[&ids[0]];
            assert_eq!(source.top(), app.reg.tabs.top());
            assert_eq!(source.bottom(), app.reg.tabs.bottom());
            let destination = frame.rects[&ids[2]];
            let start = source.center();
            let end = Pos2::new(destination.right() - 1.0, destination.center().y);
            drag_tab(&mut app, &ctx, start, end);
            assert_eq!(
                app.tabs.iter().map(|tab| tab.id).collect::<Vec<_>>(),
                [ids[1], ids[2], ids[0]]
            );
            assert_eq!(app.tabs[app.cur].id, ids[0]);
            assert_eq!(app.tabs[app.cur].buf.line_text(0), "unsaved");

            let frame = tab_frame(&mut app, &ctx, vec![]);
            let start = frame.rects[&ids[0]].center();
            let destination = frame.rects[&ids[1]];
            let end = Pos2::new(destination.left() + 1.0, destination.center().y);
            drag_tab(&mut app, &ctx, start, end);
            assert_eq!(app.tabs.iter().map(|tab| tab.id).collect::<Vec<_>>(), ids);
            app.run(Cmd::Undo, &ctx);
            assert!(app.tabs[0].buf.is_empty_file());
        }
    }

    #[test]
    fn scrolled_tabs_reorder_using_screen_coordinates() {
        for zoom in [1.0, 2.0] {
            let ctx = egui::Context::default();
            ctx.set_zoom_factor(zoom);
            let mut app = App::new(Settings::default(), &[], None, None);
            app.pal.apply(&ctx);
            ctx.global_style_mut(|style| {
                style.scroll_animation = egui::style::ScrollAnimation::none()
            });
            #[cfg(target_os = "macos")]
            {
                app.traffic_lights_width = 72.0;
            }
            app.tabs = (0..20)
                .map(|_| Tab::new(crate::buffer::Buffer::untitled(&app.settings)))
                .collect();
            let ids: Vec<_> = app.tabs.iter().map(|tab| tab.id).collect();
            tab_frame(&mut app, &ctx, vec![]);
            app.cur = 19;
            // Allow the active-tab scroll request and its resulting geometry to settle.
            for _ in 0..10 {
                tab_frame(&mut app, &ctx, vec![]);
            }
            let frame = tab_frame(&mut app, &ctx, vec![]);
            assert!(frame.rects[&ids[0]].right() < app.reg.tabs.left());
            let source = frame.rects[&ids[19]];
            let destination = frame.rects[&ids[18]];
            assert!(app.reg.tabs.contains(source.center()));
            assert!(app.reg.tabs.contains(destination.center()));
            drag_tab(&mut app, &ctx, source.center(), destination.left_center());
            assert_eq!(app.tabs[18].id, ids[19]);
            assert_eq!(app.tabs[19].id, ids[18]);
            assert_eq!(app.tabs[app.cur].id, ids[19]);
        }
    }

    #[test]
    fn overflowing_tabs_scroll_in_both_directions_with_wheel_or_trackpad() {
        use egui::{MouseWheelSource, MouseWheelUnit, TouchPhase};
        for zoom in [1.0, 2.0] {
            for (unit, delta, source) in [
                (
                    MouseWheelUnit::Line,
                    Vec2::new(0.0, -6.0),
                    MouseWheelSource::Wheel,
                ),
                (
                    MouseWheelUnit::Line,
                    Vec2::new(0.0, -6.0),
                    MouseWheelSource::Unknown,
                ),
                (
                    MouseWheelUnit::Point,
                    Vec2::new(-160.0, 0.0),
                    MouseWheelSource::Trackpad,
                ),
            ] {
                let ctx = egui::Context::default();
                ctx.set_zoom_factor(zoom);
                let mut app = App::new(Settings::default(), &[], None, None);
                app.pal.apply(&ctx);
                app.tabs = (0..20)
                    .map(|_| Tab::new(crate::buffer::Buffer::untitled(&app.settings)))
                    .collect();
                let ids: Vec<_> = app.tabs.iter().map(|tab| tab.id).collect();
                let initial = tab_frame(&mut app, &ctx, vec![]).rects[&ids[0]];
                let wheel = |delta| Event::MouseWheel {
                    unit,
                    delta,
                    source,
                    phase: TouchPhase::Move,
                    modifiers: Modifiers::NONE,
                };
                let settle = |app: &mut App| {
                    tab_frame(
                        app,
                        &ctx,
                        vec![Event::MouseWheel {
                            unit,
                            delta: Vec2::ZERO,
                            source,
                            phase: TouchPhase::End,
                            modifiers: Modifiers::NONE,
                        }],
                    );
                    // Include smoothing and the trackpad's edge bounce before measuring.
                    for _ in 0..60 {
                        tab_frame(app, &ctx, vec![]);
                    }
                    tab_frame(app, &ctx, vec![]).rects[&ids[0]]
                };
                tab_frame(
                    &mut app,
                    &ctx,
                    vec![Event::PointerMoved(initial.center()), wheel(delta)],
                );
                let scrolled = settle(&mut app);
                assert!(
                    scrolled.left() < initial.left() - 10.0,
                    "{zoom} {source:?}: wheel must reveal later tabs"
                );
                tab_frame(&mut app, &ctx, vec![wheel(-delta)]);
                let returned = settle(&mut app);
                assert!(
                    returned.left() > scrolled.left() + 10.0,
                    "{zoom} {source:?}: reverse wheel must reveal earlier tabs"
                );
                tab_frame(
                    &mut app,
                    &ctx,
                    vec![Event::PointerMoved(Pos2::new(500.0, 200.0)), wheel(delta)],
                );
                let outside = settle(&mut app);
                assert!(
                    (outside.left() - returned.left()).abs() < 0.1,
                    "{zoom} {source:?}: returned={returned:?} outside={outside:?}"
                );
                assert_eq!(app.tabs.iter().map(|tab| tab.id).collect::<Vec<_>>(), ids);
                assert_eq!(app.cur, 0);
                assert!(!ctx.global_style().always_scroll_the_only_direction);
            }
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn crowded_tab_bar_reserves_window_drag_space_away_from_tabs() {
        for zoom in [1.0, 2.0] {
            let ctx = egui::Context::default();
            ctx.set_zoom_factor(zoom);
            let settings = Settings::default();
            let mut app = App::new(settings, &[], None, None);
            app.pal.apply(&ctx);
            app.traffic_lights_width = 72.0;
            for _ in 0..20 {
                app.run(Cmd::New, &ctx);
            }
            app.cur = 0;
            let first_tab = app.tabs[0].id;
            let mut frame = |events| {
                let input = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(320.0, 240.0))),
                    events,
                    ..Default::default()
                };
                let output = ctx.run_ui(input, |ui| tab_bar(&mut app, ui, &ctx));
                let starts_drag = output.viewport_output[&ViewportId::ROOT]
                    .commands
                    .contains(&ViewportCommand::StartDrag);
                output.drop_without_applying_deltas();
                starts_drag
            };
            let button = |pos, pressed| Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            };

            // Zoom changes can begin with a sizing pass; read settled hit regions.
            for _ in 0..3 {
                frame(vec![]);
            }
            let drag = ctx
                .read_response(Id::unique("axtext.title_drag"))
                .unwrap()
                .interact_rect;
            assert!(drag.width() >= theme::TITLE_DRAG_WIDTH);
            let leading = ctx
                .read_response(Id::unique("axtext.leading_title_drag"))
                .unwrap()
                .interact_rect;
            assert_eq!(leading.width(), theme::TITLE_LEADING_DRAG_WIDTH);
            assert!(leading.left() >= 72.0 / zoom);
            let tab = ctx
                .read_response(Id::unique("axtext.tabs").with(("tab", first_tab)))
                .unwrap()
                .interact_rect;
            assert!(tab.is_positive() && tab.right() <= drag.left());
            assert!(leading.right() <= tab.left());
            let tab_center = tab.center();
            let drag_center = drag.center();
            assert!(!frame(vec![
                Event::PointerMoved(tab_center),
                button(tab_center, true),
            ]));
            assert!(!frame(vec![Event::PointerMoved(drag_center)]));
            assert!(!frame(vec![button(drag_center, false)]));
            assert!(
                frame(vec![button(drag_center, true)]),
                "zoom={zoom} right={drag:?} leading={leading:?} tab={tab:?}"
            );
            frame(vec![button(drag_center, false)]);
            // Crossing into the leading gap keeps ownership with the dragged tab.
            frame(vec![
                Event::PointerMoved(tab_center),
                button(tab_center, true),
            ]);
            assert!(!frame(vec![Event::PointerMoved(leading.center())]));
            assert!(!frame(vec![button(leading.center(), false)]));
            assert!(frame(vec![button(leading.center(), true)]));
            frame(vec![button(leading.center(), false)]);
        }
    }
}
