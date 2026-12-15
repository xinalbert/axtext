//! Tab strip layout, ordering gestures, and native title-bar drag regions.

use super::tab_drag;
use crate::cmd::Cmd;
use crate::theme;
use crate::ui::App;
use axeguiponent::{TabBar, TabBarEvent, TabBarStyle, TabItem};
use egui::{Color32, Frame, Id, Margin, Pos2, Rect, Sense, Sides};

pub(super) fn tab_bar(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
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
        font: egui::FontId {
            size: app.ui_font.size + 4.0,
            ..app.ui_font.clone()
        },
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
                    let count = names.len();
                    let reorder = if settings_open {
                        None
                    } else {
                        tab_drag::preview(ui, &mut tabs[..count], detach_bounds, tab_clip)
                    };
                    let font = style.font.clone();
                    let bar = TabBar::new(Id::unique("axtext.tabs")).style(style).connected();
                    let bar = if settings_open {
                        bar
                    } else {
                        bar.detach_outside(detach_bounds)
                    };
                    let event = bar.show(ui, &tabs, active);
                    if let Some(drag) = &reorder {
                        let right = tab_clip.right() - 28.0 - ui.spacing().item_spacing.x;
                        drag.paint(ui, &tabs[drag.target], tab_clip.with_max_x(right), font, pal);
                    }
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
