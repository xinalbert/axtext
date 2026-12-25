//! Command palette presentation and activation.

use super::mono;
use super::widgets::{CommandPalette, CommandPaletteEvent, CommandPaletteStyle};
use crate::cmd::OverlayMode;
use crate::theme;
use crate::ui::{App, OVERLAY_ROWS, OVERLAY_W};
use egui::{Color32, Margin, Stroke};

pub(super) fn overlay(app: &mut App, ctx: &egui::Context) {
    let Some(overlay) = app.overlay.as_mut() else {
        return;
    };
    let pal = app.pal;
    let id = crate::ui::palette_id();
    let plugins = overlay.mode == OverlayMode::Plugins;
    let frame = pal.popup_frame(&ctx.global_style(), Margin::ZERO);
    let mut style = CommandPaletteStyle {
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
    if plugins {
        style.detail_font = egui::FontId::proportional(theme::UI_FONT_SM);
        style.muted_text = theme::blend(pal.overlay_fg, 0.55, pal.text_dim);
        style.selection_fill = theme::blend(pal.overlay_fg, 0.12, pal.overlay_bg);
        style.hover_fill = theme::blend(pal.overlay_fg, 0.06, pal.overlay_bg);
    }
    let hint = app.locale.text("plugins-search-hint");
    let empty = app.locale.text("plugins-no-matches");
    let scanning = overlay.file_scan.as_ref().map(|_| app.locale.text("quick-open-loading"));
    let mut palette = CommandPalette::new(id)
        .prompt(prompt_text(overlay.mode))
        .width(OVERLAY_W)
        .top_offset(24.0 + app.reg.tabs.height().max(theme::TAB_BAR_H))
        .visible_rows(OVERLAY_ROWS)
        .style(style);
    if plugins {
        palette = palette
            .hint(&hint)
            .empty_message(&empty)
            .stacked_detail(true)
            .visible_rows(8);
    } else if let Some(scanning) = &scanning {
        palette = palette.empty_message(scanning);
    }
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
        painter.set(
            background,
            frame.paint(app.reg.palette - frame.total_margin()),
        );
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
        OverlayMode::Plugins
        | OverlayMode::Syntax
        | OverlayMode::Language
        | OverlayMode::Whitespace
        | OverlayMode::ExternalCommands => "",
    }
}
