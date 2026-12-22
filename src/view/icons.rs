//! Small native line icons shared by the activity bar and source control.

use crate::theme::Palette;
use egui::{pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Response, Sense, Stroke, Ui};

#[derive(Clone, Copy)]
pub(super) enum Icon {
    Files,
    Search,
    Git,
    Settings,
    Refresh,
    More,
    Plus,
    Minus,
    Open,
    Check,
    Sidebar,
    Console,
}

impl Icon {
    pub(super) fn paint(self, ui: &Ui, center: Pos2, color: Color32, size: f32) {
        let p = ui.painter();
        let scale = size / 24.0;
        let point = |x, y| center + vec2(x, y) * scale;
        let stroke = Stroke::new(1.5, color);
        let line = |a: (f32, f32), b: (f32, f32)| {
            p.line_segment([point(a.0, a.1), point(b.0, b.1)], stroke);
        };
        let circle = |x, y, radius| {
            p.circle_stroke(point(x, y), radius * scale, stroke);
        };
        match self {
            Self::Sidebar => {
                p.rect_stroke(
                    Rect::from_min_max(point(-9.0, -7.0), point(9.0, 7.0)),
                    1.5,
                    stroke,
                    egui::StrokeKind::Inside,
                );
                line((-3.0, -7.0), (-3.0, 7.0));
            }
            Self::Console => {
                p.line(vec![point(-7.0, -5.0), point(-1.0, 0.0), point(-7.0, 5.0)], stroke);
                line((1.0, 5.0), (8.0, 5.0));
            }
            Self::Files => {
                p.rect_stroke(
                    Rect::from_min_max(point(-5.0, -9.0), point(7.0, 7.0)),
                    1.5,
                    stroke,
                    egui::StrokeKind::Inside,
                );
                p.line(
                    vec![point(-8.0, -5.0), point(-8.0, 10.0), point(3.0, 10.0)],
                    stroke,
                );
                line((-1.0, -4.0), (3.0, -4.0));
                line((-1.0, 0.0), (3.0, 0.0));
            }
            Self::Search => {
                circle(-2.0, -2.0, 7.0);
                line((3.0, 3.0), (10.0, 10.0));
            }
            Self::Git => {
                circle(-5.0, -8.0, 2.5);
                circle(-5.0, 8.0, 2.5);
                circle(6.0, -5.0, 2.5);
                line((-5.0, -5.5), (-5.0, 5.5));
                p.line(
                    vec![point(-5.0, 4.0), point(2.0, 1.0), point(6.0, -2.5)],
                    stroke,
                );
            }
            Self::Settings => {
                circle(0.0, 0.0, 6.0);
                circle(0.0, 0.0, 2.3);
                for angle in 0..8 {
                    let angle = angle as f32 * std::f32::consts::FRAC_PI_4;
                    let dir = vec2(angle.cos(), angle.sin());
                    p.line_segment(
                        [center + dir * 6.0 * scale, center + dir * 9.0 * scale],
                        Stroke::new(2.5, color),
                    );
                }
            }
            Self::Refresh => {
                let points: Vec<_> = (0..=20)
                    .map(|step| {
                        let angle = -0.6 + step as f32 / 20.0 * 5.2;
                        point(angle.cos() * 7.0, angle.sin() * 7.0)
                    })
                    .collect();
                p.line(points, stroke);
                p.line(
                    vec![point(7.0, -8.0), point(6.0, -3.0), point(1.0, -4.0)],
                    stroke,
                );
            }
            Self::More => {
                for x in [-6.0, 0.0, 6.0] {
                    p.circle_filled(point(x, 0.0), 1.2 * scale, color);
                }
            }
            Self::Plus => {
                line((-6.0, 0.0), (6.0, 0.0));
                line((0.0, -6.0), (0.0, 6.0));
            }
            Self::Minus => line((-6.0, 0.0), (6.0, 0.0)),
            Self::Check => {
                p.line(
                    vec![point(-7.0, 0.0), point(-2.0, 5.0), point(8.0, -6.0)],
                    stroke,
                );
            }
            Self::Open => {
                p.line(
                    vec![
                        point(1.0, -7.0),
                        point(-7.0, -7.0),
                        point(-7.0, 7.0),
                        point(7.0, 7.0),
                        point(7.0, 0.0),
                    ],
                    stroke,
                );
                line((-1.0, 1.0), (8.0, -8.0));
                p.line(
                    vec![point(2.0, -8.0), point(8.0, -8.0), point(8.0, -2.0)],
                    stroke,
                );
            }
        }
    }

    pub(super) fn button(self, ui: &mut Ui, pal: Palette, label: &str, enabled: bool) -> Response {
        let (rect, response) = ui.allocate_exact_size(
            vec2(26.0, 26.0),
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let response = response.on_hover_text(label);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::accesskit::Role::Button,
                enabled && ui.is_enabled(),
                label,
            )
        });
        if enabled && ui.is_enabled() && response.hovered() {
            ui.painter()
                .rect_filled(rect.shrink(2.0), 4.0, pal.widget_button_hover);
        }
        self.paint(
            ui,
            rect.center(),
            if enabled && ui.is_enabled() {
                pal.side_bar_fg
            } else {
                pal.text_dim.gamma_multiply(0.5)
            },
            17.0,
        );
        super::outline_focused_button(ui, &response, pal);
        response
    }
}

pub(super) fn badge(ui: &Ui, center: Pos2, count: usize, pal: Palette) {
    let text = if count > 999 {
        "999+".into()
    } else {
        count.to_string()
    };
    let galley = ui
        .painter()
        .layout_no_wrap(text, FontId::proportional(10.0), Color32::WHITE);
    let rect = Rect::from_center_size(center, vec2((galley.size().x + 8.0).max(17.0), 17.0));
    ui.painter().rect_filled(rect, 8.5, pal.support);
    ui.painter().text(
        pos2(rect.center().x, rect.center().y),
        Align2::CENTER_CENTER,
        galley.text(),
        FontId::proportional(10.0),
        Color32::WHITE,
    );
}
