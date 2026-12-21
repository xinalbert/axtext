use egui::{Button, Color32, FontId, Label, RichText, Stroke, Ui, Vec2};
use std::fmt::Debug;
use std::hash::Hash;

/// A text status or a button with a caller-owned action ID.
pub struct StatusItem<'a, T> {
    label: &'a str,
    action: Option<T>,
    color: Option<Color32>,
}

impl<'a, T> StatusItem<'a, T> {
    pub fn text(label: &'a str) -> Self {
        Self {
            label,
            action: None,
            color: None,
        }
    }

    pub fn button(label: &'a str, action: T) -> Self {
        Self {
            label,
            action: Some(action),
            color: None,
        }
    }

    pub fn color(mut self, color: Color32) -> Self {
        self.color = Some(color);
        self
    }
}

/// Shared appearance for both sides of a status bar.
pub struct StatusBarStyle {
    pub font: FontId,
    pub text: Color32,
    pub button_fill: Color32,
    pub item_height: f32,
}

impl StatusBarStyle {
    pub fn show_item<T: Copy + Hash + Debug>(
        &self,
        ui: &mut Ui,
        item: &StatusItem<'_, T>,
    ) -> Option<T> {
        let text = RichText::new(item.label)
            .font(self.font.clone())
            .color(item.color.unwrap_or(self.text));
        if let Some(action) = item.action {
            ui.push_id(action, |ui| {
                ui.add(
                    Button::new(text)
                        .truncate()
                        .fill(self.button_fill)
                        .stroke(Stroke::NONE)
                        .min_size(Vec2::new(30.0, self.item_height)),
                )
            })
            .inner
            .clicked()
            .then_some(action)
        } else {
            ui.add(Label::new(text).truncate());
            None
        }
    }
}
