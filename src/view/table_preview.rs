//! Read-only table controls and virtualized rows.

use crate::i18n::Locale;
use crate::table::Error;
use crate::theme::Palette;
use crate::ui::{
    table_preview::{Content, Preview},
    Tab,
};
use egui::text::LayoutJob;
use egui::{
    Button, Direction, Frame, Label, Layout, Margin, Response, RichText, ScrollArea, TextEdit,
    TextStyle,
};
use egui_extras::{Column, TableBuilder};
use std::borrow::Cow;

const ROW_HEIGHT: f32 = 22.0;
const HEADER_HEIGHT: f32 = 26.0;
const MAX_PREVIEW_BYTES: usize = 4096;
const MAX_TOOLTIP_ROWS: usize = 16;

pub(super) fn show(ui: &mut egui::Ui, tab: &mut Tab, locale: Locale, pal: Palette) -> bool {
    let preview = tab.table_preview.as_mut().expect("table preview");
    let mut close = false;
    let mut refresh = false;
    Frame::new()
        .fill(pal.panel_bg)
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                close = ui.button(locale.text("table-edit-text")).clicked();
                if let Content::Ready(data) = &preview.content {
                    refresh |= ui
                        .checkbox(&mut preview.header, locale.text("table-header"))
                        .changed();
                    refresh |= ui
                        .add(
                            TextEdit::singleline(&mut preview.query)
                                .id(Preview::filter_id(tab.id))
                                .hint_text(locale.text("table-filter"))
                                .desired_width(160.0)
                                .char_limit(256),
                        )
                        .changed();
                    let count = data.row_count(preview.header);
                    if !refresh {
                        ui.label(
                            RichText::new(locale.with(
                                "table-count",
                                [
                                    ("shown", preview.rows.len().into()),
                                    ("total", count.into()),
                                ],
                            ))
                            .color(pal.text_dim),
                        );
                    }
                }
            });
        });
    if close {
        return true;
    }
    if refresh {
        preview.refresh_rows();
    }
    let data = match &preview.content {
        Content::Loading(_) => {
            ui.spinner();
            ui.label(locale.text("table-loading"));
            return false;
        }
        Content::Failed(error) => {
            ui.label(locale.text(match error {
                Error::TooLarge => "table-byte-limit",
                Error::TooManyRecords => "table-record-limit",
                Error::TooManyColumns => "table-column-limit",
                Error::Invalid => "table-parse-error",
                Error::Paged => "table-paged",
                Error::Unsupported => "table-unsupported",
            }));
            return false;
        }
        Content::Ready(data) => data,
    };
    if data.columns == 0 {
        ui.label(locale.text("table-empty"));
        return false;
    }

    let mut clicked_column = None;
    let height = (ui.available_height()
        - HEADER_HEIGHT
        - ui.spacing().item_spacing.y * 2.0
        - ui.spacing().scroll.allocated_width())
    .max(0.0);
    let reset = std::mem::take(&mut preview.reset_scroll);
    ScrollArea::horizontal()
        .id_salt(("table-horizontal", tab.id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let mut table = TableBuilder::new(ui)
                .id_salt(("table", tab.id))
                .striped(true)
                .resizable(true)
                .cell_layout(Layout::centered_and_justified(Direction::LeftToRight))
                .max_scroll_height(height)
                .min_scrolled_height(0.0)
                .auto_shrink([true, false])
                .column(Column::exact(54.0).resizable(false))
                .columns(
                    Column::initial(140.0).at_least(56.0).clip(true),
                    data.columns,
                );
            if reset {
                table = table.vertical_scroll_offset(0.0);
            }
            table
                .header(HEADER_HEIGHT, |mut row| {
                    row.col(|ui| {
                        ui.strong("#");
                    });
                    for column in 0..data.columns {
                        let heading = if preview.header {
                            data.cell(0, column)
                        } else {
                            ""
                        };
                        let heading = if heading.is_empty() {
                            locale.with("table-column", [("column", (column + 1).into())])
                        } else {
                            Cow::Borrowed(heading)
                        };
                        row.col(|ui| {
                            let summary = single_line(&heading);
                            let omitted = summary.as_ref() != heading.as_ref();
                            let title = match preview.sort {
                                Some((sorted, descending)) if sorted == column => Cow::Owned(
                                    format!("{} {summary}", if descending { "↓" } else { "↑" }),
                                ),
                                _ => summary,
                            };
                            let width = ui.available_width();
                            let response =
                                ui.add(Button::new(title.as_ref()).truncate().frame(false));
                            show_overflow(&response, &heading, omitted, width, locale);
                            if response.clicked() {
                                clicked_column = Some(column);
                            }
                        });
                    }
                })
                .body(|body| {
                    body.rows(ROW_HEIGHT, preview.rows.len(), |mut row| {
                        let record = preview.rows[row.index()];
                        row.col(|ui| {
                            let number = record + 1 - usize::from(preview.header);
                            ui.label(RichText::new(number.to_string()).color(pal.text_dim));
                        });
                        for column in 0..data.columns {
                            row.col(|ui| {
                                let value = data.cell(record, column);
                                let summary = single_line(value);
                                let width = ui.available_width();
                                let response = ui.add(
                                    Label::new(summary.as_ref())
                                        .truncate()
                                        .selectable(false)
                                        .show_tooltip_when_elided(false),
                                );
                                show_overflow(
                                    &response,
                                    value,
                                    summary.as_ref() != value,
                                    width,
                                    locale,
                                );
                            });
                        }
                    });
                });
        });
    if let Some(column) = clicked_column {
        preview.sort = match preview.sort {
            Some((sorted, false)) if sorted == column => Some((column, true)),
            Some((sorted, true)) if sorted == column => None,
            _ => Some((column, false)),
        };
        preview.refresh_rows();
        ui.ctx().request_repaint();
    }
    false
}

fn single_line(value: &str) -> Cow<'_, str> {
    let first = display_prefix(value)
        .split(['\r', '\n'])
        .next()
        .unwrap_or("");
    if first.len() < value.len() {
        Cow::Owned(format!("{first}…"))
    } else {
        Cow::Borrowed(first)
    }
}

fn display_prefix(value: &str) -> &str {
    &value[..value.floor_char_boundary(value.len().min(MAX_PREVIEW_BYTES))]
}

fn show_overflow(response: &Response, value: &str, omitted: bool, width: f32, locale: Locale) {
    let too_wide = response.intrinsic_size().is_some_and(|size| size.x > width);
    if value.is_empty() || !(omitted || too_wide) {
        return;
    }
    response.clone().on_hover_ui(|ui| {
        let prefix = display_prefix(value);
        let text = if prefix.contains('\r') {
            prefix.replace("\r\n", "\n").replace('\r', "\n")
        } else {
            prefix.to_owned()
        };
        let width = ui
            .spacing()
            .tooltip_width
            .min(ui.ctx().content_rect().width() * 0.8);
        let mut job = LayoutJob::simple(
            text,
            TextStyle::Body.resolve(ui.style()),
            ui.visuals().text_color(),
            width,
        );
        job.wrap.max_rows = MAX_TOOLTIP_ROWS;
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        let abbreviated = prefix.len() < value.len() || galley.elided;
        ui.add(
            Label::new(galley)
                .selectable(false)
                .show_tooltip_when_elided(false),
        );
        if abbreviated {
            ui.label(RichText::new(locale.text("table-tooltip-abbreviated")).weak());
        }
    });
}
