//! Windows title bar and window controls.

use crate::{theme::Palette, ui::App};
use egui::{
    pos2, vec2, Context, CursorIcon, Frame, Id, Margin, PointerButton, Rect, ResizeDirection,
    RichText, Sense, Sides, Stroke, StrokeKind, Ui, ViewportCommand,
};

const HEIGHT: f32 = 36.0;
const BUTTON_WIDTH: f32 = 42.0;
const RESIZE_EDGE: f32 = 5.0;

pub(super) fn show(app: &mut App, ui: &mut Ui, ctx: &Context) {
    let pal = app.pal;
    let locale = app.locale;
    let maximized = ctx.input(|input| input.viewport().maximized == Some(true));
    egui::Panel::top("axtext.title_bar")
        .exact_size(HEIGHT)
        .show_separator_line(false)
        .frame(Frame::new().fill(pal.tab_bar_bg).inner_margin(Margin {
            left: 10,
            right: RESIZE_EDGE as i8,
            top: RESIZE_EDGE as i8,
            bottom: 0,
        }))
        .show(ui, |ui| {
            let height = HEIGHT - RESIZE_EDGE;
            let compact = ui.available_width() < 370.0;
            let (_, close) = Sides::new().height(height).shrink_left().show(
                ui,
                |ui| {
                    ui.spacing_mut().interact_size.y = height;
                    let title = locale.text("app-name");
                    ui.add(
                        egui::Label::new(
                            RichText::new(title)
                                .font(app.ui_font.clone())
                                .color(pal.tab_fg)
                                .strong(),
                        )
                        .selectable(false),
                    );
                    ui.add_space(10.0);
                    let menu_and_drag = ui.available_rect_before_wrap();
                    let menu_end = super::menu_items(app, ui, ctx, compact);
                    if menu_end < menu_and_drag.right() {
                        let drag = ui.interact(
                            menu_and_drag.with_min_x(menu_end),
                            Id::unique("axtext.title_drag"),
                            Sense::click_and_drag(),
                        );
                        if drag.double_clicked_by(PointerButton::Primary) {
                            ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
                        } else if drag.drag_started_by(PointerButton::Primary) {
                            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                        }
                    }
                },
                |ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let mut close = false;
                    for control in [
                        Control::Close,
                        Control::Maximize(maximized),
                        Control::Minimize,
                    ] {
                        if control.button(ui, pal, locale, height) {
                            match control {
                                Control::Close => close = true,
                                Control::Maximize(value) => {
                                    ctx.send_viewport_cmd(ViewportCommand::Maximized(!value))
                                }
                                Control::Minimize => {
                                    ctx.send_viewport_cmd(ViewportCommand::Minimized(true))
                                }
                            }
                        }
                    }
                    close
                },
            );
            if close {
                app.request_close_window(ctx);
            }
        });
}

#[derive(Clone, Copy)]
enum Control {
    Close,
    Maximize(bool),
    Minimize,
}

impl Control {
    fn button(self, ui: &mut Ui, pal: Palette, locale: crate::i18n::Locale, height: f32) -> bool {
        let (rect, response) = ui.allocate_exact_size(vec2(BUTTON_WIDTH, height), Sense::click());
        let label = locale.text(match self {
            Self::Close => "cmd-close-window",
            Self::Maximize(false) => "window-maximize",
            Self::Maximize(true) => "window-restore",
            Self::Minimize => "window-minimize",
        });
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::accesskit::Role::Button, ui.is_enabled(), &label)
        });
        let response = response.on_hover_text(label.as_ref());
        self.paint(ui, rect, response.hovered(), pal);
        super::outline_focused_button(ui, &response, pal);
        response.clicked()
    }

    fn paint(self, ui: &Ui, rect: Rect, hover: bool, pal: Palette) {
        let painter = ui.painter();
        let mut color = pal.tab_fg;
        if hover {
            let fill = match self {
                Self::Close => {
                    color = egui::Color32::WHITE;
                    crate::theme::hex(0xc42b1c)
                }
                _ => pal.widget_button_hover,
            };
            painter.rect_filled(rect, 3.0, fill);
        }
        let stroke = Stroke::new(1.0, color);
        let center = rect.center();
        let square = Rect::from_center_size(center, vec2(10.0, 10.0));
        match self {
            Self::Close => {
                painter.line_segment([square.left_top(), square.right_bottom()], stroke);
                painter.line_segment([square.right_top(), square.left_bottom()], stroke);
            }
            Self::Minimize => {
                painter.line_segment([center - vec2(5.0, 0.0), center + vec2(5.0, 0.0)], stroke);
            }
            Self::Maximize(false) => {
                painter.rect_stroke(square, 0.0, stroke, StrokeKind::Inside);
            }
            Self::Maximize(true) => {
                let front = Rect::from_center_size(center + vec2(-1.0, 1.0), vec2(8.0, 8.0));
                let back = front.translate(vec2(2.0, -2.0));
                painter.line(
                    vec![
                        pos2(back.left(), front.top()),
                        back.left_top(),
                        back.right_top(),
                        back.right_bottom(),
                        pos2(front.right(), back.bottom()),
                    ],
                    stroke,
                );
                painter.rect_stroke(front, 0.0, stroke, StrokeKind::Inside);
            }
        }
    }
}

pub(super) fn resize_edges(ui: &Ui, ctx: &Context) {
    if ctx.input(|input| {
        let viewport = input.viewport();
        viewport.maximized == Some(true) || viewport.fullscreen == Some(true)
    }) {
        return;
    }
    let rect = ctx.viewport_rect();
    let [left, top, right, bottom] = [rect.left(), rect.top(), rect.right(), rect.bottom()];
    let edge = RESIZE_EDGE;
    let interior = rect.shrink(edge);
    let regions = [
        (
            pos2(interior.left(), top),
            pos2(interior.right(), top + edge),
            ResizeDirection::North,
            CursorIcon::ResizeVertical,
        ),
        (
            pos2(interior.left(), bottom - edge),
            pos2(interior.right(), bottom),
            ResizeDirection::South,
            CursorIcon::ResizeVertical,
        ),
        (
            pos2(left, interior.top()),
            pos2(left + edge, interior.bottom()),
            ResizeDirection::West,
            CursorIcon::ResizeHorizontal,
        ),
        (
            pos2(right - edge, interior.top()),
            pos2(right, interior.bottom()),
            ResizeDirection::East,
            CursorIcon::ResizeHorizontal,
        ),
        (
            rect.left_top(),
            interior.left_top(),
            ResizeDirection::NorthWest,
            CursorIcon::ResizeNwSe,
        ),
        (
            pos2(interior.right(), top),
            pos2(right, interior.top()),
            ResizeDirection::NorthEast,
            CursorIcon::ResizeNeSw,
        ),
        (
            pos2(left, interior.bottom()),
            pos2(interior.left(), bottom),
            ResizeDirection::SouthWest,
            CursorIcon::ResizeNeSw,
        ),
        (
            interior.right_bottom(),
            rect.right_bottom(),
            ResizeDirection::SouthEast,
            CursorIcon::ResizeNwSe,
        ),
    ];
    for (index, (min, max, direction, cursor)) in regions.into_iter().enumerate() {
        let response = ui
            .interact(
                Rect::from_min_max(min, max),
                Id::unique(("axtext.window_resize", index)),
                Sense::drag(),
            )
            .on_hover_cursor(cursor);
        if response.drag_started_by(PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{i18n::Language, prefs::Settings};
    use egui::{Event, Modifiers, Pos2, RawInput, ViewportId};

    #[test]
    fn menu_and_window_gestures_have_separate_hit_targets() {
        for width in [320.0, 900.0] {
            let ctx = Context::default();
            let settings = Settings {
                interface_language: Language::English,
                ..Settings::default()
            };
            let mut app = App::new(settings, &[], None, None);
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(width, 400.0));
            let mut frame = |events: Vec<Event>| {
                let mut drag_rect = Rect::NOTHING;
                let output = ctx.run_ui(
                    RawInput {
                        screen_rect: Some(screen),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        show(&mut app, ui, &ctx);
                        resize_edges(ui, &ctx);
                        drag_rect = ctx
                            .read_response(Id::unique("axtext.title_drag"))
                            .unwrap()
                            .rect;
                    },
                );
                let commands = output.viewport_output[&ViewportId::ROOT].commands.clone();
                output.drop_without_applying_deltas();
                (commands, drag_rect)
            };
            let button = |pos, pressed| Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            };

            let (_, drag) = frame(vec![]);
            assert_eq!(drag.top(), RESIZE_EDGE);
            assert_eq!(drag.bottom(), HEIGHT);
            assert!(drag.width() > 0.0);
            let blank = drag.center();
            frame(vec![Event::PointerMoved(blank), button(blank, true)]);
            frame(vec![button(blank, false)]);
            frame(vec![button(blank, true)]);
            let (commands, _) = frame(vec![button(blank, false)]);
            assert!(commands.contains(&ViewportCommand::Maximized(true)));

            frame(vec![button(blank, true)]);
            let (commands, _) = frame(vec![Event::PointerMoved(blank + vec2(12.0, 0.0))]);
            assert!(commands.contains(&ViewportCommand::StartDrag));
            frame(vec![button(blank, false)]);

            let menu = pos2(73.0, blank.y);
            frame(vec![Event::PointerMoved(menu), button(menu, true)]);
            let (commands, _) = frame(vec![button(menu, false)]);
            assert!(egui::Popup::is_any_open(&ctx));
            assert!(commands.is_empty());

            egui::Popup::close_all(&ctx);
            frame(vec![]);
            let top = pos2(width * 0.5, 2.0);
            let (commands, _) = frame(vec![Event::PointerMoved(top), button(top, true)]);
            assert!(commands.contains(&ViewportCommand::BeginResize(ResizeDirection::North)));
        }
    }
}
