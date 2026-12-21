use super::super::icons::Icon;
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Response, Role, ScrollArea,
    Sense, Stroke, StrokeKind, TextStyle, Ui, Vec2, WidgetInfo,
};
use std::fmt::Debug;
use std::hash::Hash;

/// A tab with a caller-owned ID that stays stable through reordering and renames.
pub struct TabItem<'a, T> {
    pub id: T,
    pub label: &'a str,
    pub dirty: bool,
}

/// An action requested by a tab bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabBarEvent<T> {
    Select(T),
    Close(T),
    Detach(T),
    New,
}

/// Tab dimensions and colors in egui points.
pub struct TabBarStyle {
    pub height: f32,
    pub min_tab_width: f32,
    pub label_padding: f32,
    pub font: FontId,
    pub active_fill: Color32,
    pub inactive_fill: Color32,
    pub active_text: Color32,
    pub inactive_text: Color32,
    pub accent: Color32,
    pub hover_border: Color32,
    pub button_fill: Color32,
}

impl TabBarStyle {
    /// Derive the style from the current egui theme.
    pub fn from_ui(ui: &Ui) -> Self {
        let visuals = ui.visuals();
        Self {
            height: 26.0,
            min_tab_width: 48.0,
            label_padding: 10.0,
            font: TextStyle::Button.resolve(ui.style()),
            active_fill: visuals.selection.bg_fill,
            inactive_fill: visuals.widgets.inactive.weak_bg_fill,
            active_text: visuals.selection.stroke.color,
            inactive_text: visuals.text_color(),
            accent: visuals.hyperlink_color,
            hover_border: visuals.widgets.hovered.bg_stroke.color,
            button_fill: visuals.widgets.inactive.weak_bg_fill,
        }
    }

    fn show_tab<T: Copy>(
        &self,
        ui: &mut Ui,
        tab: &TabItem<'_, T>,
        id: Id,
        is_active: bool,
        selection_changed: bool,
        bar: &TabBar,
    ) -> Option<TabBarEvent<T>> {
        let color = if is_active {
            self.active_text
        } else {
            self.inactive_text
        };
        let galley = ui
            .painter()
            .layout_no_wrap(tab.label.to_owned(), self.font.clone(), color);
        let trailing_width = 20.0;
        let width = (galley.size().x + 2.0 * self.label_padding + trailing_width + 6.0)
            .clamp(self.min_tab_width.clamp(24.0, 240.0), 240.0);
        let (rect, _) =
            ui.allocate_exact_size(Vec2::new(width, self.height.max(18.0)), Sense::hover());
        let label_rect = rect.with_max_x(rect.right() - trailing_width);
        let trailing_rect = rect.with_min_x(label_rect.right());
        let sense = if bar.detach_bounds.is_some() {
            Sense::click_and_drag()
        } else {
            Sense::click()
        };
        let select = ui.interact(label_rect, id, sense);
        select.widget_info(|| WidgetInfo::selected(Role::Tab, true, is_active, tab.label));
        let close = ui.interact(trailing_rect, id.with("close"), Sense::click());
        close.widget_info(|| {
            WidgetInfo::labeled(Role::Button, true, format!("Close {}", tab.label))
        });
        let hovered = select.hovered() || close.hovered();
        let focused = select.has_focus() || close.has_focus();
        let stroke = if focused {
            Stroke::new(1.0, self.hover_border)
        } else {
            Stroke::NONE
        };
        ui.painter().rect(
            rect,
            CornerRadius {
                nw: 6,
                ne: 6,
                ..CornerRadius::ZERO
            },
            if is_active {
                self.active_fill
            } else if hovered {
                self.button_fill
            } else {
                self.inactive_fill
            },
            stroke,
            StrokeKind::Inside,
        );
        if is_active && selection_changed {
            select.scroll_to_me(Some(Align::Center));
        }
        let text_pos = Pos2::new(
            rect.left() + self.label_padding,
            rect.center().y - galley.size().y / 2.0,
        );
        ui.painter()
            .with_clip_rect(label_rect)
            .galley(text_pos, galley, color);
        ui.painter().text(
            trailing_rect.center(),
            Align2::CENTER_CENTER,
            if tab.dirty { "●" } else { "×" },
            self.font.clone(),
            if tab.dirty {
                self.accent
            } else if close.hovered() {
                self.active_text
            } else {
                self.inactive_text
            },
        );

        if close.clicked() {
            Some(TabBarEvent::Close(tab.id))
        } else if select.drag_stopped_by(egui::PointerButton::Primary)
            && bar.detach_bounds.is_some_and(|bounds| {
                select
                    .interact_pointer_pos()
                    .is_some_and(|position| !bounds.contains(position))
            })
        {
            Some(TabBarEvent::Detach(tab.id))
        } else if select.clicked() {
            Some(TabBarEvent::Select(tab.id))
        } else {
            None
        }
    }

    fn show_new_button(&self, ui: &mut Ui, id: Id, height: f32, label: &str) -> Response {
        let (_, slot) = ui.allocate_space(Vec2::new(TabBar::NEW_BUTTON_WIDTH, height));
        let response = ui.interact(slot, id, Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), label));

        let highlighted = response.hovered() || response.is_pointer_button_down_on();
        let focused = response.has_focus();
        if highlighted || focused {
            let background = Rect::from_center_size(slot.center(), Vec2::splat(height.min(22.0)));
            let fill = if highlighted {
                self.button_fill
            } else {
                Color32::TRANSPARENT
            };
            let stroke = if focused {
                Stroke::new(1.0, self.hover_border)
            } else {
                Stroke::NONE
            };
            ui.painter().rect(background, 5.0, fill, stroke, StrokeKind::Inside);
        }
        let color = if highlighted || focused {
            self.active_text
        } else {
            self.inactive_text
        };
        Icon::Plus.paint(ui, slot.center(), color, 20.0);
        response.on_hover_text(label)
    }
}

/// A horizontally scrolling document tab list with rounded top corners.
pub struct TabBar {
    id: Id,
    style: Option<TabBarStyle>,
    detach_bounds: Option<Rect>,
}

impl TabBar {
    pub const NEW_BUTTON_WIDTH: f32 = 28.0;

    /// Give each tab bar instance a distinct egui ID.
    pub fn new(id: Id) -> Self {
        Self {
            id,
            style: None,
            detach_bounds: None,
        }
    }

    pub fn style(mut self, style: TabBarStyle) -> Self {
        self.style = Some(style);
        self
    }

    /// Emit a detach event when a primary drag ends outside these screen bounds.
    pub fn detach_outside(mut self, bounds: Rect) -> Self {
        self.detach_bounds = Some(bounds);
        self
    }

    /// Render inside the caller's layout and return at most one action.
    pub fn show<T: Copy + Eq + Hash + Debug>(
        mut self,
        ui: &mut Ui,
        tabs: &[TabItem<'_, T>],
        active: Option<T>,
        new_label: &str,
    ) -> Option<TabBarEvent<T>> {
        let style = self
            .style
            .take()
            .unwrap_or_else(|| TabBarStyle::from_ui(ui));
        let height = style.height.max(18.0);
        let active_id = active.map(|id| self.id.with(("tab", id)));
        let selection_changed = ui.ctx().data_mut(|data| {
            let previous = data.get_temp::<Id>(self.id);
            if let Some(id) = active_id {
                data.insert_temp(self.id, id);
            } else {
                data.remove::<Id>(self.id);
            }
            previous != active_id
        });

        ui.horizontal(|ui| {
            let controls_width = Self::NEW_BUTTON_WIDTH + ui.spacing().item_spacing.x;
            let list_width = (ui.available_width() - controls_width).max(0.0);
            let event = ScrollArea::horizontal()
                .id_salt(self.id.with("scroll"))
                .auto_shrink([true, true])
                .max_width(list_width)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 1.0;
                    ui.horizontal(|ui| {
                        let mut event = None;
                        for tab in tabs {
                            let id = self.id.with(("tab", tab.id));
                            let is_active = Some(tab.id) == active;
                            if let Some(tab_event) =
                                style.show_tab(ui, tab, id, is_active, selection_changed, &self)
                            {
                                event = Some(tab_event);
                            }
                        }
                        event
                    })
                    .inner
                })
                .inner;

            let add = style.show_new_button(ui, self.id.with("new"), height, new_label);
            if add.clicked() {
                Some(TabBarEvent::New)
            } else {
                event
            }
        })
        .inner
    }
}
