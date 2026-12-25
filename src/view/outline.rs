//! Searchable code outline and bounded content previews, rendered with egui.

use crate::buffer::Pt;
use crate::code::blocks::Block;
use crate::prefs::Settings;
use crate::theme::{self, Palette};
use crate::ui::Tab;
use egui::{Align2, FontId, Id, Margin, Rect, RichText, Sense, Stroke, StrokeKind, TextEdit, Vec2};

pub(super) enum Action {
    Jump(Pt),
    Minimap,
    Follow,
    Brackets,
}

pub(super) fn show(
    ui: &mut egui::Ui,
    tab: &mut Tab,
    rect: Rect,
    view_height: f32,
    settings: &Settings,
    pal: Palette,
    locale: crate::i18n::Locale,
) -> Option<Action> {
    tab.outline
        .update(&tab.buf, tab.document_version(), ui.ctx());
    let updating = tab.outline.running();
    ui.painter().rect_filled(rect, 0.0, pal.panel_bg);
    let mut action = None;
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(("outline", tab.id))
            .max_rect(rect.shrink2(Vec2::new(7.0, 5.0))),
    );
    child.set_clip_rect(ui.clip_rect().intersect(rect));
    child.spacing_mut().item_spacing = Vec2::new(4.0, 5.0);
    child.horizontal(|ui| {
        ui.label(RichText::new(locale.text("outline-title")).strong());
        if ui.small_button(locale.text("outline-minimap")).clicked() {
            action = Some(Action::Minimap);
        }
        if updating && !tab.outline.items.is_empty() {
            ui.spinner().on_hover_text(locale.text("outline-loading"));
        }
    });
    let search = child.add(
        TextEdit::singleline(&mut tab.outline_query)
            .id(crate::ui::outline_id(tab.id))
            .hint_text(locale.text("outline-search").into_owned())
            .desired_width(f32::INFINITY),
    );
    if search.has_focus() && child.input(|input| input.key_pressed(egui::Key::Escape)) {
        tab.outline_query.clear();
        search.surrender_focus();
    }
    let mut brackets = settings.outline_show_brackets;
    let mut follow = settings.outline_follow_editor;
    if child
        .checkbox(&mut brackets, locale.text("outline-brackets"))
        .changed()
    {
        action = Some(Action::Brackets);
    }
    if child
        .checkbox(&mut follow, locale.text("outline-follow"))
        .changed()
    {
        action = Some(Action::Follow);
    }
    child.separator();
    let query = tab.outline_query.trim().to_lowercase();
    let shown = tab.outline.matching(&query, brackets);
    if updating && tab.outline.items.is_empty() {
        child.label(locale.text("outline-loading"));
    } else if shown.is_empty() {
        child.label(RichText::new(locale.text("outline-empty")).color(pal.text_dim));
    }
    let caret_y = tab.doc.y_of(tab.buf.head().line);
    let caret_visible = caret_y >= tab.buf.scroll_y && caret_y < tab.buf.scroll_y + view_height;
    let reference_line = if caret_visible {
        tab.buf.head().line
    } else {
        tab.doc.line_at_y(tab.buf.scroll_y + view_height * 0.25)
    };
    let current = (!updating).then(|| tab
        .outline
        .items
        .iter()
        .enumerate()
        .filter(|(_, block)| {
            (brackets || block.kind.named())
                && if !block.kind.named() && caret_visible {
                    block.contains(tab.buf.head())
                } else {
                    block.start.line <= reference_line && reference_line <= block.end.line
                }
        })
        .max_by_key(|(_, block)| block.start)
        .map(|(index, _)| index)
        .or_else(|| {
            let first = tab.doc.line_at_y(tab.buf.scroll_y);
            let last = tab.doc.line_at_y(tab.buf.scroll_y + view_height);
            tab.outline
                .items
                .iter()
                .enumerate()
                .find_map(|(index, block)| {
                    (block.start.line >= first
                        && block.start.line <= last
                        && (brackets || block.kind.named()))
                    .then_some(index)
                })
        })).flatten();
    let row_height = child.spacing().interact_size.y;
    let mut list = egui::ScrollArea::vertical()
        .id_salt(("outline-list", tab.id))
        .auto_shrink([false, false]);
    // Move to the active entry only when its identity changes. Manual browsing
    // of the outline should remain possible while the editor stays on a block.
    if follow && query.is_empty() && !updating {
        let tracked = current.map(|index| tab.outline.items[index].start);
        let key = Id::unique("axtext.outline.follow").with(tab.id);
        let previous = child
            .ctx()
            .data(|data| data.get_temp::<(Option<Pt>, bool)>(key));
        if previous != Some((tracked, follow)) {
            if let Some(row) =
                current.and_then(|index| shown.iter().position(|item| *item == index))
            {
                let stride = row_height + child.spacing().item_spacing.y;
                let offset = (row as f32 * stride - child.available_height() * 0.35).max(0.0);
                list = list.vertical_scroll_offset(offset);
            }
            child
                .ctx()
                .data_mut(|data| data.insert_temp(key, (tracked, follow)));
        }
    } else if !follow || !query.is_empty() {
        child.ctx().data_mut(|data| {
            data.remove::<(Option<Pt>, bool)>(Id::unique("axtext.outline.follow").with(tab.id))
        });
    }
    list.show_rows(&mut child, row_height, shown.len(), |ui, rows| {
        for row_index in rows {
            let index = shown[row_index];
            let block = &tab.outline.items[index];
            let depth = if query.is_empty() {
                depth(&tab.outline.items, index, brackets)
            } else {
                0
            };
            ui.horizontal(|ui| {
                ui.add_space((depth.min(8) * 12) as f32);
                let label = format!("{}  {}", block.kind.icon(), block.label);
                let id = entry_id(tab.id, block.start);
                let row = entry(ui, id, &label, current == Some(index), !updating, pal, row_height);
                if row.clicked() {
                    action = Some(Action::Jump(block.start));
                }
                if !updating {
                    let mut tooltip = egui::Tooltip::for_enabled(&row).width(560.0);
                    tooltip.popup = tooltip
                        .popup
                        .frame(pal.popup_frame(ui.style(), Margin::same(8)));
                    tooltip.show(|ui| {
                        preview(ui, tab, block, pal, locale);
                    });
                }
            });
        }
    });
    action
}

fn entry_id(tab: u64, point: Pt) -> Id {
    Id::unique("axtext.outline.entry").with((tab, point.line, point.col))
}

fn entry(
    ui: &mut egui::Ui,
    id: Id,
    text: &str,
    selected: bool,
    enabled: bool,
    pal: Palette,
    height: f32,
) -> egui::Response {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let response = ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, selected, text));
    if enabled && (selected || response.hovered()) {
        ui.painter().rect_filled(
            rect,
            3.0,
            if selected {
                pal.widget_button_active
            } else {
                pal.widget_button_hover
            },
        );
    }
    if response.has_focus() {
        ui.painter()
            .rect_stroke(rect, 3.0, Stroke::new(1.0, pal.caret), StrokeKind::Inside);
    }
    ui.painter()
        .with_clip_rect(ui.clip_rect().intersect(rect))
        .text(
            rect.left_center() + Vec2::new(4.0, 0.0),
            Align2::LEFT_CENTER,
            text,
            FontId::proportional(theme::UI_FONT_SM),
            pal.foreground,
        );
    response
}

fn depth(blocks: &[Block], index: usize, brackets: bool) -> usize {
    let mut parent = blocks[index].parent;
    let mut depth = 0;
    while let Some(index) = parent {
        if brackets || blocks[index].kind.named() {
            depth += 1;
        }
        parent = blocks[index].parent;
    }
    depth
}

fn preview(ui: &mut egui::Ui, tab: &Tab, block: &Block, pal: Palette, locale: crate::i18n::Locale) {
    ui.label(RichText::new(&block.label).strong());
    ui.label(locale.with(
        "outline-range",
        [
            ("start", (block.start.line + 1).into()),
            ("end", (block.end.line + 1).into()),
        ],
    ));
    ui.separator();
    let last = block.end.line.min(block.start.line + 23);
    for line in block.start.line..=last {
        let text: String = tab.buf.line_text(line).chars().take(160).collect();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{:>4}", line + 1))
                    .monospace()
                    .color(pal.text_dim),
            );
            ui.add(egui::Label::new(RichText::new(text).monospace()).truncate());
        });
    }
    if last < block.end.line {
        ui.label(locale.text("outline-more"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code::blocks::Kind;

    #[test]
    fn outline_filters_brackets_and_matches_each_query_word() {
        let make = |kind, label: &str| Block {
            start: Pt::default(),
            end: Pt::default(),
            kind,
            label: label.into(),
            parent: None,
        };
        let mut cache = crate::code::blocks::Cache::default();
        cache.items = vec![
            make(Kind::Class, "class View"),
            make(Kind::Function, "fn render_view()"),
            make(Kind::Brackets('('), "render_view(args)"),
        ];
        assert_eq!(&*cache.matching("", false), [0, 1]);
        assert_eq!(&*cache.matching("view fn", false), [1]);
        assert_eq!(&*cache.matching("args", true), [2]);
    }
}
