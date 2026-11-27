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

use crate::buffer::{Buffer, Pt, Region};
use crate::cmd::{Cmd, Item, OverlayMode, PanelKind};
use crate::paint;
use crate::prefs::Settings;
use crate::theme::{self, Palette};
use crate::ui::{
    App, Prompt, Reg, Tab, GUTTER_PAD, MINIMAP_W, OVERLAY_ROWS, OVERLAY_W, PANEL_H, SIDE_W,
    STATUS_H, TEXT_PAD,
};
use egui::{
    Align, Align2, Color32, FontId, Frame, Layout, Margin, Order, Pos2, Rect, RichText,
    ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Vec2,
};

/// A find hit as the two columns it covers on one line.
type Hit = (usize, usize, usize);

/// Everything the text painter needs, snapshotted before painting so the draw
/// helpers can keep borrowing the tab they were handed.
struct Geo {
    text: Rect,
    gutter: f32,
    row_h: f32,
    glyph_w: f32,
    small: FontId,
    scroll: Vec2,
    head: Pt,
    regions: Vec<Region>,
    reveal: Option<Pt>,
    wrap: bool,
    focused: bool,
    caret: Color32,
}

pub fn paint(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    app.reg = Reg::default();

    tab_bar(app, ui, &ctx);
    side_bar(app, ui, &ctx);
    status_bar(app, ui, &ctx);
    bottom_panel(app, ui, &ctx);
    prompt_line(app, ui, &ctx);
    editor(app, ui, &ctx);
    overlay(app, &ctx);
}

fn mono(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Monospace)
}

fn clip(r: Rect, top: f32, bottom: f32) -> Rect {
    Rect::from_min_max(
        Pos2::new(r.left(), r.top().max(top)),
        Pos2::new(r.right(), r.bottom().min(bottom)),
    )
}

// ------------------------------------------------------------------ tab bar

fn tab_bar(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
    let pal = app.pal;
    let cur = app.cur;
    let names: Vec<(String, bool)> = app.tabs.iter().map(|t| (t.buf.name(), t.buf.dirty)).collect();
    let font = app.ui_font.clone();

    let frame = Frame::new()
        .fill(pal.tab_bar_bg)
        .inner_margin(Margin::symmetric(4i8, 2i8));
    let ir = egui::Panel::top("tabs")
        .exact_size(theme::TAB_BAR_H)
        .frame(frame)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                for (i, (name, dirty)) in names.iter().enumerate() {
                    let active = i == cur;
                    let fill = if active { pal.tab_active_bg } else { pal.widget_bg };
                    let fg = if active { pal.tab_fg } else { pal.tab_fg_dim };
                    let galley = ctx.fonts_mut(|f| f.layout_no_wrap(name.clone(), font.clone(), fg));
                    let w = (galley.size().x + 2.0 * theme::TAB_INNER_MARGIN + 26.0)
                        .clamp(theme::TAB_MIN_WIDTH, 240.0);
                    let rect = Rect::from_min_size(ui.cursor().min, Vec2::new(w, theme::TAB_BAR_H - 8.0));
                    let resp = ui.allocate_rect(rect, Sense::click());
                    let stroke = if resp.hovered() {
                        Stroke::new(1.0, pal.widget_button_hover)
                    } else {
                        Stroke::new(1.0, pal.border)
                    };
                    ui.painter().rect(
                        rect,
                        if active { 3.0 } else { 0.0 },
                        fill,
                        stroke,
                        StrokeKind::Inside,
                    );
                    if active {
                        // the measured accent line along the top of the live tab
                        ui.painter().rect_filled(
                            Rect::from_min_max(
                                rect.left_top(),
                                Pos2::new(rect.right(), rect.top() + 2.0),
                            ),
                            2.0,
                            pal.caret,
                        );
                    }
                    ui.painter().galley(
                        Pos2::new(
                            rect.left() + theme::TAB_INNER_MARGIN,
                            rect.center().y - galley.size().y / 2.0,
                        ),
                        galley,
                        fg,
                    );
                    let close = Rect::from_min_size(
                        Pos2::new(rect.right() - 20.0, rect.center().y - 8.0),
                        Vec2::new(18.0, 16.0),
                    );
                    let cr = ui.allocate_rect(close, Sense::click());
                    ui.painter().text(
                        close.center(),
                        Align2::CENTER_CENTER,
                        if *dirty { "●" } else { "×" },
                        mono(theme::UI_FONT_SM),
                        if *dirty {
                            pal.caret
                        } else if cr.hovered() {
                            pal.widget_fg
                        } else {
                            pal.tab_fg_dim
                        },
                    );
                    if cr.clicked() {
                        app.run(Cmd::Close, ctx);
                    }
                    if resp.clicked() {
                        app.cur = i;
                        app.layout_dirty = true;
                        app.focus_editor(ctx);
                    }
                    let _ = &resp;
                    ui.allocate_space(Vec2::new(w + 1.0, 0.0));
                }
                let plus = ui.add(
                    egui::Button::new("+")
                        .fill(pal.widget_button)
                        .min_size(Vec2::new(28.0, theme::TAB_BAR_H - 10.0)),
                );
                if plus.clicked() {
                    app.run(Cmd::New, ctx);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let b = ui.add(
                        egui::Button::new(if app.side_open { "▾" } else { "▸" })
                            .fill(pal.widget_button)
                            .small(),
                    );
                    if b.clicked() {
                        app.run(Cmd::ToggleSideBar, ctx);
                    }
                });
            });
        });
    app.reg.tabs = ir.response.rect;
}

// ----------------------------------------------------------------- side bar

fn side_bar(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
    if !app.side_open {
        return;
    }
    let pal = app.pal;
    let rows = app.side_rows.clone();
    let current = app.buf().and_then(|b| b.path.clone());
    let small = mono(theme::UI_FONT_SM);

    let frame = Frame::new()
        .fill(pal.side_bar_bg)
        .inner_margin(Margin::same(0))
        .stroke((1.0, pal.border));
    let ir = egui::Panel::left("side")
        .exact_size(SIDE_W)
        .frame(frame)
        .show(ui, |ui| {
            ScrollArea::vertical()
                .id_salt("side_tree")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let row_h = 2.0 * theme::SIDEBAR_ROW_PAD_T + ctx.fonts_mut(|f| f.row_height(&small));
                    for (idx, row) in rows.iter().enumerate() {
                        let text = format!(
                            "{}{}{}",
                            "  ".repeat(row.depth),
                            if row.dir {
                                if row.open {
                                    "▾ "
                                } else {
                                    "▸ "
                                }
                            } else {
                                "  "
                            },
                            row.label
                        );
                        let active = !row.dir
                            && match (&current, &row.path) {
                                (Some(a), Some(b)) => a == b,
                                _ => false,
                            };
                        let wt = RichText::new(text)
                            .font(small.clone())
                            .color(if active { pal.caret } else { pal.side_bar_fg });
                        let rect =
                            Rect::from_min_size(ui.cursor().min, Vec2::new(SIDE_W - 6.0, row_h));
                        let btn = egui::Button::new(wt)
                            .fill(if active {
                                pal.widget_button_active
                            } else if row.dir {
                                pal.side_bar_bg
                            } else {
                                Color32::TRANSPARENT
                            })
                            .stroke(Stroke::NONE);
                        let r = ui.put(rect, btn);
                        if r.clicked() {
                            app.side_click(idx, ctx);
                        }
                    }
                });
        });
    app.reg.side = ir.response.rect;
}

// --------------------------------------------------------------- status bar

fn status_bar(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
    let pal = app.pal;
    let small = mono(theme::UI_FONT_SM);
    let show_status = app.time < app.status_until;
    let status = app.status.clone();
    let cells: Vec<(String, Option<Cmd>)> = match app.buf() {
        Some(b) => {
            let head = b.head();
            vec![
                (b.lang.name().to_string(), None),
                (format!("Spaces: {}", b.tab_size), None),
                (b.line_end.clone(), None),
                (b.encoding.clone(), None),
                (
                    format!("Ln {}, Col {}", head.line + 1, head.col + 1),
                    Some(Cmd::GotoLine),
                ),
            ]
        }
        None => Vec::new(),
    };
    let dirty = app.buf().map(|b| b.dirty).unwrap_or(false);

    let frame = Frame::new()
        .fill(pal.status_bg)
        .inner_margin(Margin::symmetric(theme::STATUS_MARGIN as i8, 2i8));
    let ir = egui::Panel::bottom("status")
        .exact_size(STATUS_H)
        .frame(frame)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if show_status {
                    ui.label(RichText::new(status).font(small.clone()).color(pal.caret));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    for (txt, cmd) in cells.iter().rev() {
                        let wt = RichText::new(txt.clone())
                            .font(small.clone())
                            .color(pal.status_fg);
                        let clicked = ui
                            .add(
                                egui::Button::new(wt)
                                    .fill(pal.status_button)
                                    .stroke(Stroke::NONE)
                                    .min_size(Vec2::new(30.0, STATUS_H - 10.0)),
                            )
                            .clicked();
                        if let (true, Some(c)) = (clicked, cmd) {
                            let c = c.clone();
                            app.run(c, ctx);
                        }
                    }
                    if dirty {
                        ui.label(RichText::new("●").font(small.clone()).color(pal.caret));
                    }
                });
            });
        });
    app.reg.status = ir.response.rect;
}

// ------------------------------------------------------------- bottom panel

fn bottom_panel(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
    if !app.panel_open {
        return;
    }
    let kind = app.panel.clone();
    let h = match kind {
        PanelKind::Find | PanelKind::Replace => 74.0,
        PanelKind::Console | PanelKind::Results(_) => PANEL_H,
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
            PanelKind::Results(title) => {
                ui.label(
                    RichText::new(title)
                        .font(mono(theme::UI_FONT_SM))
                        .color(pal.panel_fg),
                );
                ui.label(
                    RichText::new("Find in Files is not rebuilt in this version.")
                        .font(mono(theme::UI_FONT_SM))
                        .color(pal.text_dim),
                );
            }
        });
    app.reg.panel = ir.response.rect;
}

fn find_row(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context, pal: Palette) {
    let replace = matches!(app.panel, PanelKind::Replace);
    let font = app.ui_font.clone();
    let fid = crate::ui::find_id();
    let rid = crate::ui::replace_id();

    ui.horizontal(|ui| {
        ui.label(
            RichText::new(if replace { "Replace" } else { "Find" })
                .font(font.clone())
                .color(pal.panel_fg),
        );
        let te = TextEdit::singleline(&mut app.find_text)
            .font(font.clone())
            .hint_text("find")
            .desired_width(220.0)
            .id_salt(fid);
        if ui.add(te).changed() {
            app.run_find();
        }
    });

    ui.horizontal(|ui| {
        for (txt, on, cmd) in [
            ("Aa", app.find_case, Cmd::ToggleCaseSensitive),
            ("≡", app.find_word, Cmd::ToggleWholeWord),
            ("↩", app.preserve_case, Cmd::TogglePreserveCase),
        ] {
            let wt = RichText::new(txt)
                .font(mono(theme::UI_FONT_SM))
                .color(if on { pal.caret } else { pal.panel_fg });
            let b = ui.add(
                egui::Button::new(wt)
                    .fill(if on {
                        pal.widget_button_active
                    } else {
                        pal.widget_button
                    })
                    .stroke((1.0, pal.border))
                    .min_size(Vec2::new(26.0, 20.0)),
            );
            if b.clicked() {
                app.run(cmd, ctx);
            }
        }
        let total = app.results.len();
        let pos = if total == 0 {
            "0/0".to_string()
        } else {
            format!("{}/{}", app.result_index + 1, total)
        };
        ui.label(RichText::new(pos).font(font.clone()).color(pal.text_dim));
        for (txt, cmd) in [("‹", Cmd::FindPrev), ("›", Cmd::FindNext), ("⏎", Cmd::FindAll)] {
            if ui
                .add(
                    egui::Button::new(txt)
                        .fill(pal.widget_button)
                        .min_size(Vec2::new(26.0, 20.0)),
                )
                .clicked()
            {
                app.run(cmd, ctx);
            }
        }
        if replace {
            ui.label(RichText::new("with").font(font.clone()).color(pal.panel_fg));
            let te = TextEdit::singleline(&mut app.replace_text)
                .font(font.clone())
                .hint_text("replace")
                .desired_width(160.0)
                .id_salt(rid);
            ui.add(te);
            if ui
                .add(
                    egui::Button::new("Replace")
                        .fill(pal.widget_button)
                        .min_size(Vec2::new(64.0, 20.0)),
                )
                .clicked()
            {
                app.run(Cmd::ReplaceCurrent, ctx);
            }
            if ui
                .add(
                    egui::Button::new("All")
                        .fill(pal.widget_button)
                        .min_size(Vec2::new(40.0, 20.0)),
                )
                .clicked()
            {
                app.run(Cmd::ReplaceAll, ctx);
            }
        }
        if ui
            .add(
                egui::Button::new("×")
                    .fill(pal.widget_button)
                    .min_size(Vec2::new(26.0, 20.0)),
            )
            .clicked()
        {
            app.run(Cmd::HidePanel, ctx);
        }
    });
}

fn console(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context, pal: Palette) {
    let font = mono(theme::UI_FONT);
    let cid = crate::ui::console_id();
    let lines = app.console_lines.clone();
    let h = (ui.available_size().y - 26.0).max(16.0);
    ScrollArea::vertical()
        .id_salt("console_log")
        .auto_shrink([false, false])
        .max_height(h)
        .stick_to_bottom(true)
        .show(ui, |ui| {
            for l in lines {
                ui.label(RichText::new(l).font(font.clone()).color(pal.panel_fg));
            }
        });
    ui.horizontal(|ui| {
        ui.label(RichText::new(">").font(font.clone()).color(pal.caret));
        let w = ui.available_width();
        let te = TextEdit::singleline(&mut app.console_text)
            .font(font.clone())
            .desired_width(w)
            .id_salt(cid);
        ui.add(te);
    });
    let enter = ctx.input(|i| i.key_pressed(egui::Key::Enter));
    if enter && ctx.memory(|m| m.focused() == Some(cid)) {
        app.console_submit(ctx);
    }
}

// -------------------------------------------------------------- prompt line

fn prompt_line(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
    if matches!(app.prompt, Prompt::None) {
        return;
    }
    let pal = app.pal;
    let what = match app.prompt {
        Prompt::GotoLine => "Go to Line:",
        Prompt::SaveAs => "Save As:",
        Prompt::None => "",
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
                ui.label(RichText::new(what).font(mono(theme::UI_FONT)).color(pal.panel_fg));
                let te = TextEdit::singleline(&mut app.prompt_text)
                    .font(mono(theme::UI_FONT))
                    .desired_width(340.0)
                    .id_salt(pid);
                ui.add(te);
            });
            let focused = ctx.memory(|m| m.focused() == Some(pid));
            if focused && ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
                app.prompt_submit(ctx);
            } else if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                app.prompt = Prompt::None;
                app.focus_editor(ctx);
            }
        });
}

// ------------------------------------------------------------------- editor

fn editor(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
    let pal = app.pal;
    let frame = Frame::new()
        .fill(pal.background)
        .inner_margin(Margin::same(0));
    egui::CentralPanel::default().frame(frame).show(ui, |ui| {
        let rect = ui.available_rect_before_wrap();
        let show_mini = !app.settings.hide_minimap && rect.width() > 360.0;
        let mm_w = if show_mini { MINIMAP_W } else { 0.0 };
        let text = Rect::from_min_max(rect.min, Pos2::new(rect.right() - mm_w, rect.bottom()));
        app.reg.text = text;
        app.reg.minimap = if show_mini {
            Rect::from_min_max(Pos2::new(rect.right() - mm_w, rect.top()), rect.max)
        } else {
            Rect::NOTHING
        };

        let resp = ui.interact(text, crate::ui::edit_id(), Sense::click_and_drag());
        if resp.clicked() {
            app.focus(ctx, crate::ui::edit_id());
        }
        let focused = resp.has_focus() || ctx.memory(|m| m.focused() == Some(crate::ui::edit_id()));

        if app.tabs.is_empty() {
            ui.label(
                RichText::new("no documents open — ⌘N for a new one")
                    .font(mono(theme::UI_FONT))
                    .color(pal.text_dim),
            );
            return;
        }

        let settings = app.settings.clone();
        let wrap = settings.wrap_enabled();
        let row_h = app.row_h;
        let glyph_w = app.glyph_w;
        let scroll_y = app.buf().map(|b| b.scroll_y).unwrap_or(0.0);
        let first = (scroll_y / row_h).floor().max(0.0) as usize;
        let last = first + (text.height() / row_h) as usize + 8;
        let find_on = app.panel_open
            && !app.find_text.is_empty()
            && matches!(app.panel, PanelKind::Find | PanelKind::Replace);
        let hits: Vec<Hit> = if find_on {
            app.results
                .iter()
                .map(|r| {
                    let rg = r.range();
                    (rg.start.line, rg.start.col, rg.end.col)
                })
                .collect()
        } else {
            Vec::new()
        };
        let wrap_width = (text.width() - glyph_w * 4.0).max(80.0);
        let caret = app.caret_color();
        let font_id = app.font_id.clone();
        let view_h = app.view_h();

        let mut tabs = std::mem::take(&mut app.tabs);
        let idx = app.cur.min(tabs.len() - 1);
        {
            let tab = &mut tabs[idx];
            tab.doc.sync(
                &tab.buf, ctx, &pal, &font_id, glyph_w, row_h, wrap, wrap_width, first, last,
            );
            let geo = Geo {
                text,
                gutter: gutter_width(glyph_w, tab.buf.lines().len()),
                row_h,
                glyph_w,
                small: mono(theme::UI_FONT_SM),
                scroll: Vec2::new(tab.buf.scroll_x, tab.buf.scroll_y),
                head: tab.buf.head(),
                regions: tab.buf.regions.clone(),
                reveal: tab.buf.reveal,
                wrap,
                focused,
                caret,
            };
            app.doc_height = tab.doc.total_height();
            paint_text(ui, &pal, &settings, tab, &geo, &hits);
            if show_mini {
                paint_minimap(ui, &pal, tab, app.reg.minimap, view_h);
            }
        }
        app.tabs = tabs;
        let _ = &mut app.wrap_width;
        app.wrap_width = wrap_width;
    });
}

fn gutter_width(glyph_w: f32, lines: usize) -> f32 {
    let digits = lines.max(1).to_string().len().max(2) as f32;
    digits * glyph_w + 2.0 * GUTTER_PAD
}

fn paint_text(
    ui: &mut egui::Ui,
    pal: &Palette,
    settings: &Settings,
    tab: &Tab,
    g: &Geo,
    hits: &[Hit],
) {
    let painter = ui.painter_at(g.text);
    let buf = &tab.buf;
    let n = buf.lines().len();
    let first = (g.scroll.y / g.row_h).floor().max(0.0) as usize;
    let last = (first + (g.text.height() / g.row_h) as usize + 3).min(n);
    let tab_size = buf.tab_size.max(1);
    let guides = settings
        .indent_guide_options
        .iter()
        .any(|s| s != "none");
    let dots = matches!(
        settings.draw_white_space.as_str(),
        "all" | "selection" | "boundary" | "tracking"
    );
    let numbers = settings.show_line_numbers;
    let left = g.text.left() + g.gutter + TEXT_PAD - if g.wrap { 0.0 } else { g.scroll.x };

    if numbers {
        painter.rect_filled(
            Rect::from_min_max(
                g.text.min,
                Pos2::new(g.text.left() + g.gutter, g.text.bottom()),
            ),
            0.0,
            pal.gutter_bg,
        );
    }

    if settings.highlight_line {
        let y = g.text.top() + tab.doc.y_of(g.head.line) - g.scroll.y;
        let rows = tab.doc.rows_of(g.head.line).max(1) as f32;
        painter.rect_filled(
            clip(
                Rect::from_min_max(
                    Pos2::new(g.text.left(), y),
                    Pos2::new(g.text.right(), y + rows * g.row_h),
                ),
                g.text.top(),
                g.text.bottom(),
            ),
            0.0,
            pal.highlight_line,
        );
    }

    for r in &settings.rulers {
        let x = left + *r as f32 * g.glyph_w;
        if x > g.text.left() + g.gutter && x < g.text.right() {
            painter.line_segment(
                [Pos2::new(x, g.text.top()), Pos2::new(x, g.text.bottom())],
                Stroke::new(1.0, pal.ruler),
            );
        }
    }
    if settings.draw_centered {
        let x = g.text.left() + g.gutter + (g.text.width() - g.gutter) / 2.0;
        if x > g.text.left() && x < g.text.right() {
            painter.line_segment(
                [Pos2::new(x, g.text.top()), Pos2::new(x, g.text.bottom())],
                Stroke::new(1.0, pal.ruler),
            );
        }
    }

    for line in first..last {
        let Some(galley) = tab.doc.galley(line) else {
            continue;
        };
        let galley = galley.clone();
        let top = g.text.top() + tab.doc.y_of(line) - g.scroll.y;
        let rows = tab.doc.rows_of(line).max(1);
        let bottom = top + rows as f32 * g.row_h;
        let len = buf.line_len(line);

        if guides {
            let indent = leading_indent(buf, line, tab_size);
            let mut c = tab_size;
            while c < indent.saturating_add(1) {
                let x = left + c as f32 * g.glyph_w;
                if x > g.text.left() + g.gutter && x < g.text.right() {
                    painter.line_segment(
                        [Pos2::new(x, top), Pos2::new(x, bottom)],
                        Stroke::new(1.0, pal.indent_guide),
                    );
                }
                c += tab_size;
            }
        }

        for r in &g.regions {
            let rg = r.range();
            if rg.end.line < line || rg.start.line > line || rg.start == rg.end {
                continue;
            }
            let a = if rg.start.line == line { rg.start.col } else { 0 };
            let b = if rg.end.line == line {
                rg.end.col
            } else {
                len + 1
            };
            if a >= b {
                continue;
            }
            let color = if g.focused {
                pal.selection
            } else {
                pal.selection_inactive
            };
            for sub in paint::range_rects(&galley, a, b) {
                let rr = Rect::from_min_max(
                    sub.min + Vec2::new(left, top),
                    sub.max + Vec2::new(left, top),
                );
                painter.rect_filled(clip(rr, g.text.top(), g.text.bottom()), 0.0, color);
            }
        }

        for (l0, a, b) in hits {
            if l0 > &line {
                break;
            }
            if l0 != &line {
                continue;
            }
            if a >= b {
                continue;
            }
            for sub in paint::range_rects(&galley, *a, *b) {
                let rr = Rect::from_min_max(
                    sub.min + Vec2::new(left, top),
                    sub.max + Vec2::new(left, top),
                );
                painter.rect_filled(clip(rr, g.text.top(), g.text.bottom()), 0.0, pal.find_match);
            }
        }

        painter.galley(Pos2::new(left, top), galley.clone(), pal.foreground);

        if dots {
            let txt = buf.line_text(line);
            for (i, c) in txt.chars().enumerate() {
                if c != ' ' && c != '\t' {
                    continue;
                }
                let x = left + i as f32 * g.glyph_w;
                if x < g.text.left() + g.gutter || x > g.text.right() {
                    continue;
                }
                let row = paint::row_of_col(&galley, i).min(rows - 1);
                let y = top + row as f32 * g.row_h + g.row_h * 0.62;
                painter.circle_filled(Pos2::new(x + g.glyph_w / 2.0, y), 1.1, pal.text_dim);
            }
        }

        if numbers {
            painter.text(
                Pos2::new(g.text.left() + g.gutter - GUTTER_PAD, top + g.row_h / 2.0),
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

    if let Some(p) = g.reveal {
        if let Some(galley) = tab.doc.galley(p.line) {
            let top = g.text.top() + tab.doc.y_of(p.line) - g.scroll.y;
            let local = paint::caret_rect(galley, p.col, g.row_h);
            painter.rect_stroke(
                Rect::from_min_max(
                    Pos2::new(left + local.left() - 1.0, top),
                    Pos2::new(left + local.left() + g.glyph_w + 1.0, top + g.row_h),
                ),
                0.0,
                Stroke::new(1.0, pal.bracket),
                StrokeKind::Inside,
            );
        }
    }

    if g.focused {
        for r in &g.regions {
            let p = r.head;
            if p.line < first || p.line >= last {
                continue;
            }
            let Some(galley) = tab.doc.galley(p.line) else {
                continue;
            };
            let top = g.text.top() + tab.doc.y_of(p.line) - g.scroll.y;
            let local = paint::caret_rect(galley, p.col, g.row_h);
            let x = left + local.left();
            if x >= g.text.left() - 1.0 && x < g.text.right() {
                painter.rect_filled(
                    Rect::from_min_max(
                        Pos2::new(x, g.text.top().max(top)),
                        Pos2::new(x + theme::CARET_WIDTH, g.text.bottom().min(top + g.row_h)),
                    ),
                    0.0,
                    g.caret,
                );
            }
        }
    }
}

fn leading_indent(buf: &Buffer, line: usize, tab_size: usize) -> usize {
    let mut w = 0usize;
    for c in buf.line_text(line).chars() {
        match c {
            ' ' => w += 1,
            '\t' => w += tab_size,
            _ => break,
        }
    }
    w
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
    let n = tab.buf.lines().len().min(40000);
    let bar_w = (rect.width() - 4.0).max(4.0);
    for line in 0..n {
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
    let Some(ov) = app.overlay.clone() else {
        return;
    };
    let pal = app.pal;
    let screen = ctx.content_rect();
    let width = OVERLAY_W.min(screen.width() - 40.0);
    let pos = Pos2::new(
        screen.center().x - width / 2.0,
        screen.top() + 24.0 + app.reg.tabs.height().max(theme::TAB_BAR_H),
    );
    let items: Vec<Item> = ov.items.iter().take(OVERLAY_ROWS).cloned().collect();
    let selected = if items.is_empty() {
        0
    } else {
        ov.selected.min(items.len() - 1)
    };
    let mode = ov.mode;
    let query = ov.query.clone();
    let total = ov.items.len();
    let oid = crate::ui::overlay_id();
    let mut new_query: Option<String> = None;
    let mut clicked: Option<usize> = None;

    egui::Area::new(oid)
        .order(Order::Foreground)
        .fixed_pos(pos)
        .default_width(width)
        .show(ctx, |ui| {
            let frame = Frame::new()
                .fill(pal.overlay_bg)
                .inner_margin(Margin::symmetric(8i8, 6i8))
                .stroke((1.0, pal.border));
            frame.show(ui, |ui| {
                let font = mono(theme::UI_FONT);
                let mut q = query.clone();
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(prompt_text(mode))
                            .font(font.clone())
                            .color(pal.caret),
                    );
                    let te = TextEdit::singleline(&mut q)
                        .font(font.clone())
                        .desired_width(ui.available_width())
                        .id_salt(oid);
                    if ui.add(te).changed() {
                        new_query = Some(q.clone());
                    }
                });
                ui.separator();
                for (i, it) in items.iter().enumerate() {
                    let rect = Rect::from_min_size(
                        ui.cursor().min,
                        Vec2::new(ui.available_width(), 22.0),
                    );
                    let wt = RichText::new(it.label.clone())
                        .font(font.clone())
                        .color(if i == selected {
                            pal.overlay_fg
                        } else {
                            pal.text_dim
                        });
                    let hovered = ui.rect_contains_pointer(rect);
                    let btn = egui::Button::new(wt)
                        .fill(if i == selected {
                            pal.widget_button_active
                        } else if hovered {
                            pal.widget_button_hover
                        } else {
                            Color32::TRANSPARENT
                        })
                        .stroke(Stroke::NONE);
                    let r = ui.put(rect, btn);
                    if !it.detail.is_empty() {
                        ui.painter().text(
                            Pos2::new(rect.right() - theme::OVERLAY_ROW_PAD_LR, rect.center().y),
                            Align2::RIGHT_CENTER,
                            it.detail.clone(),
                            mono(theme::UI_FONT_SM),
                            pal.text_dim,
                        );
                    }
                    if r.clicked() {
                        clicked = Some(i);
                    }
                }
                let more = total.saturating_sub(items.len());
                if more > 0 {
                    ui.label(
                        RichText::new(format!("{more} more — keep typing"))
                            .font(mono(theme::UI_FONT_SM))
                            .color(pal.text_dim),
                    );
                }
            });
        });

    if let Some(q) = new_query {
        if let Some(o) = app.overlay.as_mut() {
            o.query = q;
        }
        app.overlay_filter();
    }
    if let Some(i) = clicked {
        if let Some(o) = app.overlay.as_mut() {
            o.selected = i;
        }
        app.overlay_activate(ctx);
        return;
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Enter)) && ctx.memory(|m| m.focused() == Some(oid)) {
        app.overlay_activate(ctx);
    }
}

fn prompt_text(mode: OverlayMode) -> &'static str {
    match mode {
        OverlayMode::Files => "> ",
        OverlayMode::Commands => ": ",
        OverlayMode::Symbols => "@",
        OverlayMode::Projects => "# ",
    }
}

/// The caret rect in window space, used by the screenshot check and by tests.
pub fn caret_rect(app: &App) -> Option<Rect> {
    let tab = app.tabs.get(app.cur)?;
    let p = tab.buf.head();
    let galley = tab.doc.galley(p.line)?;
    let g = &app.reg.text;
    let left = g.left() + gutter_width(app.glyph_w, tab.buf.lines().len()) + TEXT_PAD;
    let top = g.top() + tab.doc.y_of(p.line) - tab.buf.scroll_y;
    let local = paint::caret_rect(galley, p.col, app.row_h);
    let x = left + local.left() - if app.settings.wrap_enabled() { 0.0 } else { tab.buf.scroll_x };
    Some(Rect::from_min_max(
        Pos2::new(x, top),
        Pos2::new(x + theme::CARET_WIDTH, top + app.row_h),
    ))
}

#[allow(dead_code)]
fn _keep_imports(_: &Region, _: &Prompt) {}
