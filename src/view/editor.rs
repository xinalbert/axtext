//! Editor panes, text painting, scrolling, and caret geometry.

mod invisibles;
mod selection;

use super::{command_buttons, console, file_comparison, git, mono, outline};
use crate::buffer::{Buffer, Pt, Region};
use crate::cmd::{Cmd, PanelKind};
use crate::paint;
use crate::prefs::Settings;
use crate::theme::{self, Palette};
use crate::ui::{App, Tab, GUTTER_PAD, MINIMAP_W, TEXT_PAD};
use egui::{
    pos2, Align2, Color32, FontId, Frame, Id, Margin, Pos2, Rect, RichText, Sense, Stroke,
    StrokeKind, TextFormat, Vec2,
};

const RIGHT_NAV_HIDE_WIDTH: f32 = 360.0;
const RIGHT_NAV_SHOW_WIDTH: f32 = 384.0;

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
    brackets: Option<[Pt; 2]>,
    focused: bool,
    show_occurrences: bool,
    caret: Color32,
}

pub(super) fn editor(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
    use crate::ui::split::{Direction, Pane};

    app.sync_split();
    let frame = Frame::new().fill(app.pal.background).inner_margin(Margin::same(0));
    let mut console_action = None;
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
        if app.file_comparison_active() {
            app.apply_pane_geometry(Pane::default());
            file_comparison::show(app, ui, ctx);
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
        let Some(split) = app.visible_split_mut() else {
            let (geometry, action) = editor_pane(app, ui, ctx, rect, app.cur, true);
            app.apply_pane_geometry(geometry);
            console_action = action;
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
            let mut child = ui.new_child(egui::UiBuilder::new().id_salt(("editor-pane", pane, app.settings_active())).max_rect(bounds[pane]));
            let mut bounds = bounds[pane];
            if app.settings_active() {
                let label = if pane == 0 { "settings-default" } else { "settings-user" };
                child.label(RichText::new(app.locale.text(label)).color(app.pal.text_dim));
                bounds.min.y = child.cursor().top().min(bounds.bottom());
            }
            child.set_clip_rect(ui.clip_rect().intersect(bounds));
            let (geometry, action) = editor_pane(app, &mut child, ctx, bounds, index, pane == active);
            panes[pane] = geometry;
            if action.is_some() {
                console_action = action;
            }
        }
        if let Some(split) = app.visible_split_mut() {
            split.panes = panes;
        }
        app.apply_pane_geometry(panes[active]);
    });
    match console_action {
        Some(console::Action::Toggle) => app.run(Cmd::ToggleConsole, ctx),
        Some(console::Action::Submit) => app.submit_console(ctx),
        Some(console::Action::FocusInput) => app.focus(ctx, crate::ui::console_id()),
        Some(console::Action::Diagnostic(target)) => app.show_console_diagnostic(target, ctx),
        None => {}
    }
}

fn editor_pane(
    app: &mut App,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    rect: Rect,
    index: usize,
    active: bool,
) -> (crate::ui::split::Pane, Option<console::Action>) {
    use crate::ui::split::Pane;

    if app.tabs[index].table_preview.is_some() {
        if super::table_preview::show(ui, &mut app.tabs[index], app.locale, app.pal) {
            if index == app.cur {
                app.run(Cmd::ToggleTablePreview, ctx);
            } else {
                app.close_table_preview(index, ctx);
            }
        }
        return (Pane { bounds: rect, ..Pane::default() }, None);
    }

    let locale = app.locale;
    let pal = app.pal;
    let plain = app.tabs[index].buf.fast_layout;
    let wrap = app.settings.wrap_enabled() && !plain;
    let navigation_id = ui.scope_id().with((ctx.viewport_id(), "right-navigation"));
    let navigation_visible = ctx.data_mut(|data| {
        let was_visible = data.get_temp::<bool>(navigation_id).unwrap_or(false);
        let fits = if was_visible {
            rect.width() > RIGHT_NAV_HIDE_WIDTH
        } else {
            rect.width() >= RIGHT_NAV_SHOW_WIDTH
        };
        let visible = !plain && app.show_minimap() && fits;
        data.insert_temp(navigation_id, visible);
        visible
    });
    let show_console = active && app.console.open && !app.settings_active()
        && rect.height() >= console::MIN_HEIGHT && rect.width() >= 160.0;
    let show_mini = navigation_visible && !show_console;
    let show_outline = show_mini && app.settings.code_outline && !app.settings_active();
    let scrollbar_width = 10.0;
    let (right_width, divider_width) = if show_console {
        (
            console::resize(ui, rect, scrollbar_width, &mut app.console.width, pal),
            console::DIVIDER_WIDTH,
        )
    } else if show_outline {
        (app.settings.outline_width.clamp(160.0, 480.0).min(rect.width() * 0.45), 0.0)
    } else if show_mini {
        (MINIMAP_W, 0.0)
    } else {
        (0.0, 0.0)
    };
    let horizontal_height = if wrap { 0.0 } else { scrollbar_width };
    let text = Rect::from_min_max(
        rect.min,
        Pos2::new(
            (rect.right() - right_width - divider_width - scrollbar_width).max(rect.left()),
            (rect.bottom() - horizontal_height).max(rect.top()),
        ),
    );
    let right = rect.with_min_x(rect.right() - right_width);
    let minimap = if show_mini { right } else { Rect::NOTHING };

    let editor_hit = if app.side_open && rect.left() == ui.max_rect().left() {
        // The sidebar splitter extends into the editor gutter.
        text.with_min_x(
            (text.left() + ui.style().interaction.resize_grab_radius_side).min(text.right()),
        )
    } else {
        text
    };
    let gutter = gutter_width(app.glyph_w, app.tabs[index].buf.lines().len());
    let editor_id = crate::ui::edit_id();
    let response = if app.settings_prompt_open() {
        None
    } else {
        let (id, sense) = if active {
            (editor_id, Sense::click_and_drag())
        } else {
            (ui.make_persistent_id("editor-hover"), Sense::hover())
        };
        let response = ui.interact(editor_hit, id, sense);
        if response.hover_pos().is_some_and(|pos| {
            editor_hit.contains(pos) && pos.x >= text.left() + gutter
        }) {
            ctx.set_cursor_icon(egui::CursorIcon::Text);
        }
        Some(response)
    };
    if let Some(resp) = response.filter(|_| active) {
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
        &tab.buf.first_line_probe(),
    );
    let grammar = grammar_scope.map(|scope| (app.grammars.as_ref(), scope));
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
    let sync = |doc: &mut paint::Doc, buf: &Buffer, scroll| {
        doc.sync(
            buf,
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
        if focused && !app.preedit.is_empty() {
            let head = buf.head();
            let range = buf
                .regions()
                .last()
                .map(Region::range)
                .filter(|range| range.start.line == range.end.line)
                .unwrap_or(head..head);
            doc.set_preedit(
                ctx,
                range,
                &app.preedit,
                app.preedit_cursor,
                TextFormat {
                    font_id: font_id.clone(),
                    color: pal.foreground,
                    underline: Stroke::new(1.0, pal.caret),
                    ..Default::default()
                },
            );
        }
    };
    sync(&mut tab.doc, &tab.buf, scroll);
    let max_y = (tab.doc.total_height() - text.height()).max(0.0);
    if scroll.y > max_y {
        scroll.y = max_y;
        tab.buf.scroll_y = max_y;
        sync(&mut tab.doc, &tab.buf, scroll);
    }
    let visible = tab.doc.visible_lines(scroll.y, text.height());
    tab.fold_ranges
        .update(&tab.buf, tab.document_version(), &visible, ctx);
    if active {
        app.accessibility.update(
            ui,
            tab,
            &visible,
            Pos2::new(text.left() + gutter + TEXT_PAD - scroll.x, text.top() - scroll.y),
            glyph_w,
        );
    }
    let (hits, current_hit) = if find_on && app.search.is_for_document(tab.document_version()) {
        let hits = app.search.matches.as_ref().map_or(&[][..], |matches| matches.items.as_slice());
        (hits, app.search.current_index(tab.buf.regions()))
    } else {
        (&[][..], None)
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
        brackets: tab.brackets(),
        focused,
        show_occurrences: active && !find_on,
        caret,
    };
    let doc_height = tab.doc.total_height();
    let fold = paint_text(ui, &pal, &settings, tab, &geo, &visible, hits, current_hit);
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
        let bottom = rect.with_min_y(text.bottom());
        if settings.show_line_numbers {
            let footer = bottom.with_max_x((text.left() + gutter).min(text.right()));
            ui.painter().rect_filled(footer, 0.0, pal.gutter_bg);
        }
        let horizontal = Rect::from_min_max(
            Pos2::new(text.left() + gutter, text.bottom()),
            Pos2::new(text.right(), rect.bottom()),
        );
        let max_x = (tab.doc.widest_col() as f32 * glyph_w + ending_width - content_width).max(scroll.x);
        if max_x > 0.0 || max_y > 0.0 {
            let corner = bottom.with_min_x(text.right()).with_max_x(vertical.right().min(rect.right()));
            ui.painter().rect_filled(corner, 0.0, pal.gutter_bg);
        }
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
    let action = if show_console {
        app.reg.console = right;
        console::show(ui, right, &mut app.console, pal, locale)
    } else {
        None
    };
    let geometry = Pane { bounds: rect, text, minimap: if show_outline { Rect::NOTHING } else { minimap }, wrap_width, doc_height };
    (geometry, action)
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
    hits: &[crate::search::Match],
    current_hit: Option<usize>,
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
    let coords_for = |line| {
        Vec2::new(
            left + tab.doc.column_offset(line) as f32 * g.glyph_w,
            top_for(line),
        )
    };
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

    let plugin_highlights = tab.plugin_highlights();
    if !plugin_highlights.is_empty() {
        for &line in lines {
            let first = plugin_highlights.partition_point(|range| range.end.line < line);
            let coords = coords_for(line);
            for range in plugin_highlights[first..]
                .iter()
                .take_while(|range| range.start.line <= line)
            {
                for rect in tab.doc.range_rects_on_line(line, range, g.glyph_w) {
                    painter.rect_filled(rect.translate(coords), 0.0, pal.find_match);
                }
            }
        }
    }
    let visible_regions = || {
        let mut previous = None;
        lines
            .chunk_by(|left, right| left + 1 == *right)
            .flat_map(|run| document.regions_in_lines(run[0], run[run.len() - 1]))
            .filter(move |&region| {
                // One selection can span more than one run of unfolded lines.
                let address = std::ptr::from_ref(region);
                previous.replace(address) != Some(address)
            })
    };
    selection::show(&painter, tab, g, lines, visible_regions(), left, top_for, pal);
    let occurrences = if g.show_occurrences {
        selection::Occurrences::new(document)
    } else {
        None
    };
    let occurrence_stroke = Stroke::new(theme::SELECTION_BORDER_WIDTH, pal.selection_match_border);
    let guides = !document.fast_layout && settings.indent_guides_enabled();
    let guide_stroke = Stroke::new(
        settings.indent_guide_width,
        configured_color(settings.indent_guide_color.as_deref(), pal.indent_guide),
    );
    let diagnostic_marks = tab.diagnostic_marks();
    let mut fold_clicked = None;
    for &line in lines {
        let Some(galley) = tab.doc.galley(line) else {
            continue;
        };
        let columns = tab.doc.visible_columns(line);
        let coords = coords_for(line);
        let Vec2 { x, y } = coords;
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

        let first_hit = hits.partition_point(|hit| hit.region.range().end.line < line);
        for (offset, hit) in hits[first_hit..]
            .iter()
            .take_while(|hit| hit.region.range().start.line <= line)
            .enumerate()
        {
            let range = hit.region.range();
            let color = if current_hit == Some(first_hit + offset) { pal.find_staged } else { pal.find_match };
            let fill = |rect: Rect| {
                let rect = rect.translate(coords);
                if painter.clip_rect().intersects(rect) {
                    painter.rect_filled(rect, 0.0, color);
                }
            };
            if range.is_empty() {
                let column = range.start.col;
                if (columns.start..=columns.end).contains(&column) {
                    let marker = paint::caret_rect(galley, bound(column), g.row_h)
                        .expand2(Vec2::new(1.0, 0.0));
                    fill(marker);
                }
            } else {
                for rect in tab.doc.range_rects_on_line(line, &range, g.glyph_w) {
                    fill(rect);
                }
            }
        }
        if let Some(occurrences) = &occurrences {
            for range in occurrences.columns(
                document.line_text(line),
                line,
                tab.doc.visible_bytes(line),
                columns.start,
            ) {
                for rect in paint::range_rects(galley, bound(range.start), bound(range.end)) {
                    let rect = rect.translate(coords);
                    if painter.clip_rect().intersects(rect) {
                        let inset = (rect.height() * 0.1).min(1.0);
                        painter.rect_stroke(
                            rect.shrink2(Vec2::new(0.0, inset)),
                            2.0,
                            occurrence_stroke,
                            StrokeKind::Inside,
                        );
                    }
                }
            }
        }
        painter.galley(Pos2::new(x, y), galley.clone(), pal.foreground);

        let first_mark = diagnostic_marks.partition_point(|mark| mark.range.start.line < line);
        for mark in diagnostic_marks[first_mark..]
            .iter()
            .take_while(|mark| mark.range.start.line == line)
        {
            let stroke = Stroke::new(1.5, super::diagnostic_color(mark.level, pal));
            let underline = |rect: Rect| {
                let rect = rect.translate(coords);
                let y = rect.bottom() - 1.0;
                painter.line_segment(
                    [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
                    stroke,
                );
            };
            if mark.range.is_empty() {
                let column = mark.range.start.col;
                if (columns.start..=columns.end).contains(&column) {
                    let rect = paint::caret_rect(galley, bound(column), g.row_h);
                    underline(rect.with_max_x(rect.left() + g.glyph_w));
                }
            } else {
                for rect in tab.doc.range_rects_on_line(line, &mark.range, g.glyph_w) {
                    underline(rect);
                }
            }
        }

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
        if folded || tab.fold_ranges.has_fold(line) {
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
        for region in visible_regions() {
            let point = region.head;
            if lines.binary_search(&point.line).is_err() {
                continue;
            }
            let columns = tab.doc.visible_columns(point.line);
            if !(columns.start..=columns.end).contains(&point.col) {
                continue;
            }
            let Some(galley) = tab.doc.galley(point.line) else {
                continue;
            };
            let local = (point == g.head)
                .then(|| tab.doc.preedit_caret(point.line))
                .flatten()
                .unwrap_or_else(|| {
                    paint::caret_rect(galley, tab.doc.galley_column(point.line, point.col), g.row_h)
                });
            let origin = Pos2::new(
                left + columns.start as f32 * g.glyph_w + local.left(),
                top_for(point.line) + local.top(),
            );
            painter.rect_filled(
                Rect::from_min_size(
                    origin,
                    Vec2::new(theme::CARET_WIDTH, g.row_h),
                ),
                0.0,
                g.caret,
            );
        }
    }
    fold_clicked
}

fn paint_minimap(ui: &mut egui::Ui, pal: &Palette, tab: &Tab, rect: Rect, view_h: f32) {
    if !rect.is_positive() {
        return;
    }
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, pal.minimap_bg());
    // The minimap spans the scrollbar row, but the text viewport excludes it.
    let total = tab.doc.total_height().max(view_h).max(1.0);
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
    let local = tab.doc.preedit_caret(p.line).unwrap_or_else(|| {
        paint::caret_rect(galley, tab.doc.galley_column(p.line, p.col), app.row_h)
    });
    let scroll = if app.settings.wrap_enabled() && !tab.buf.fast_layout {
        0.0
    } else {
        tab.buf.scroll_x
    };
    Some(local.translate(Vec2::new(left - scroll, top)))
}
