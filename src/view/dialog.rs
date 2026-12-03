use crate::theme::{self, Palette};
use egui::{
    Align, Button, Context, FontId, Id, Layout, Margin, Modal, ModalResponse, RichText, Ui,
};

pub(crate) fn show<T>(
    ctx: &Context,
    palette: Palette,
    id: Id,
    title: impl Into<String>,
    content: impl FnOnce(&mut Ui) -> T,
) -> ModalResponse<T> {
    let style = ctx.global_style();
    let frame = palette.popup_frame(&style, Margin::same(16));
    let width = ctx.content_rect().width().min(440.0);
    Modal::new(id)
        .area(Modal::default_area(id).default_width(width))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width((width - frame.total_margin().sum().x - 16.0).max(0.0));
            let style = ui.style_mut();
            style.visuals.override_text_color = Some(palette.overlay_fg);
            style.visuals.widgets.inactive.weak_bg_fill = palette.widget_button;
            style.visuals.widgets.hovered.weak_bg_fill = palette.widget_button_hover;
            style.visuals.widgets.active.weak_bg_fill = palette.widget_button_active;
            style.spacing.item_spacing = egui::vec2(8.0, 8.0);
            style.spacing.button_padding = egui::vec2(10.0, 5.0);
            ui.heading(
                RichText::new(title.into())
                    .font(FontId::proportional(16.0))
                    .strong(),
            );
            content(ui)
        })
}

pub(crate) fn actions<T>(ui: &mut Ui, buttons: impl FnOnce(&mut Ui) -> T) -> T {
    ui.add_space(4.0);
    ui.with_layout(
        Layout::right_to_left(Align::Center).with_main_wrap(true),
        buttons,
    )
    .inner
}

pub(crate) fn primary(
    ui: &mut Ui,
    palette: Palette,
    label: impl Into<egui::WidgetText>,
    enabled: bool,
) -> bool {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.weak_bg_fill = theme::blend(palette.support, 0.24, palette.overlay_bg);
        widgets.hovered.weak_bg_fill = theme::blend(palette.support, 0.34, palette.overlay_bg);
        widgets.active.weak_bg_fill = theme::blend(palette.support, 0.42, palette.overlay_bg);
        ui.add_enabled(enabled, Button::new(label)).clicked()
    })
    .inner
}
