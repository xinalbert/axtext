//! Builds settings controls from the registered keys and their JSON value types.

mod colors;
pub(crate) mod shortcuts;

use crate::buffer::Buffer;
use crate::i18n::Locale;
use crate::prefs::form::{self, Edit, Rule};
use crate::prefs::{control_name, whitespace_kind, Invisible, WhitespaceKind};
use crate::theme::{self, Palette};
use egui::{Color32, Frame, Margin, RichText, Stroke, Ui};
use serde_json::{Map, Value};

pub(crate) enum Action {
    Edit(Edit),
    Record(shortcuts::Target),
}

#[derive(Default)]
pub(crate) struct State {
    query: String,
    search_changed: bool,
    category: Option<usize>,
    draft: Option<(u64, Result<Map<String, Value>, String>)>,
}

impl State {
    pub(crate) fn invalidate_draft(&mut self) {
        self.draft = None;
    }

    pub(crate) fn search(&mut self, ui: &mut Ui, locale: Locale, palette: Palette, width: f32) {
        self.search_changed = add_input(
            ui,
            egui::TextEdit::singleline(&mut self.query)
                .hint_text(locale.text("settings-search"))
                .desired_width(width)
                .background_color(palette.widget_bg),
        )
        .changed();
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut Ui,
        locale: Locale,
        palette: Palette,
        buffer: &Buffer,
        inherited: &Map<String, Value>,
        editable: bool,
    ) -> Option<(&'static str, Action)> {
        let revision = buffer.revision();
        if self
            .draft
            .as_ref()
            .is_none_or(|(cached, _)| *cached != revision)
        {
            self.draft = Some((
                revision,
                crate::prefs::parse_overrides(&form::source(buffer))
                    .map_err(|error| error.to_string()),
            ));
        }
        let draft = &self.draft.as_ref().expect("settings draft").1;
        Frame::new()
            .inner_margin(Margin::symmetric(22, 14))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(10.0, 8.0);
                let Ok(overrides) = draft else {
                    ui.label(locale.text("settings-fix-json"));
                    if let Err(error) = draft {
                        ui.label(RichText::new(error).color(palette.text_dim));
                    }
                    return None;
                };
                let query = self.query.trim().to_lowercase();
                let search_active = !query.is_empty();
                let mut category_changed = false;
                let mut change = None;
                ui.horizontal_top(|ui| {
                    if ui.available_width() >= 600.0 {
                        ui.allocate_ui_with_layout(
                            egui::vec2(
                                (ui.available_width() * 0.16).clamp(168.0, 240.0),
                                ui.available_height(),
                            ),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.add_space(5.0);
                                category_changed |= ui
                                    .selectable_value(
                                        &mut self.category,
                                        None,
                                        locale.text("settings-all"),
                                    )
                                    .changed();
                                for (index, group) in form::GROUPS.iter().enumerate() {
                                    category_changed |= ui
                                        .selectable_value(
                                            &mut self.category,
                                            Some(index),
                                            group.title.get(locale),
                                        )
                                        .changed();
                                }
                            },
                        );
                        ui.separator();
                    } else {
                        self.category = None;
                    }
                    let mut scroll = egui::ScrollArea::vertical().id_salt("settings-form");
                    if self.search_changed || category_changed {
                        scroll = scroll.vertical_scroll_offset(0.0);
                    }
                    let width = ui.available_width();
                    ui.allocate_ui_with_layout(
                        egui::vec2(width, ui.available_height()),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            scroll.show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let mut displayed = false;
                                for (index, group) in form::GROUPS.iter().enumerate() {
                                    if !search_active
                                        && self.category.is_some_and(|category| category != index)
                                    {
                                        continue;
                                    }
                                    let title = group.title.get(locale);
                                    let mut heading = false;
                                    for rule in &group.settings {
                                        let Some(default) = inherited.get(rule.key.as_str()) else {
                                            continue;
                                        };
                                        if search_active
                                            && !matches_query(rule, title, locale, &query)
                                        {
                                            continue;
                                        }
                                        if !heading {
                                            ui.add_space(10.0);
                                            ui.label(RichText::new(title).size(19.0).strong());
                                            ui.add_space(3.0);
                                            heading = true;
                                        }
                                        displayed = true;
                                        let response = ui.push_id(&rule.key, |ui| {
                                            row(
                                                ui, locale, palette, rule, overrides, inherited,
                                                default, editable,
                                            )
                                        });
                                        if let Some(edit) = response.inner {
                                            change = Some((rule.key.as_str(), edit));
                                        }
                                    }
                                }
                                if !displayed {
                                    ui.label(locale.text("settings-no-results"));
                                }
                            })
                        },
                    );
                });
                change
            })
            .inner
    }
}

fn matches_query(rule: &Rule, group: &str, locale: Locale, query: &str) -> bool {
    let text = format!(
        "{} {} {} {}",
        group,
        rule.key.replace('_', " "),
        rule.title.get(locale),
        rule.description
            .as_ref()
            .map_or("", |description| description.get(locale)),
    )
    .to_lowercase();
    query
        .split_whitespace()
        .all(|word| text.contains(&word.replace('_', " ")))
}

fn row(
    ui: &mut Ui,
    locale: Locale,
    palette: Palette,
    rule: &Rule,
    overrides: &Map<String, Value>,
    inherited: &Map<String, Value>,
    default: &Value,
    editable: bool,
) -> Option<Action> {
    let current = overrides.get(rule.key.as_str());
    let value = current.unwrap_or(default);
    let background = if current.is_some() {
        theme::blend(palette.selection, 0.25, palette.background)
    } else {
        palette.background
    };
    let result = Frame::new()
        .fill(background)
        .corner_radius(4)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let label = |ui: &mut Ui| {
                let reset = ui
                .horizontal_wrapped(|ui| {
                    ui.label(RichText::new(rule.title.get(locale)).strong());
                    ui.label(
                        RichText::new(&rule.key)
                            .monospace()
                            .size(11.0)
                            .color(palette.text_dim),
                    );
                    current.is_some()
                        && ui
                            .add_enabled(
                                editable,
                                egui::Button::new(locale.text("settings-reset")).small(),
                            )
                            .clicked()
                })
                .inner;
                if let Some(description) = &rule.description {
                    ui.label(RichText::new(description.get(locale)).color(palette.text_dim));
                }
                reset
            };
            if rule.key == "key_bindings" {
                return if label(ui) {
                    Some(Action::Edit(Edit::Reset))
                } else {
                    shortcuts::show(ui, locale, palette, value, editable)
                };
            }
            let widget = |ui: &mut Ui| ui.add_enabled_ui(editable, |ui| {
                if rule.key == "ui_colors" {
                    let preset = overrides.get("theme").or_else(|| inherited.get("theme"))
                        .and_then(Value::as_str).unwrap_or("Default");
                    colors::show(ui, locale, preset, value)
                } else if rule.key == "invisible_character_visibility" {
                    invisible_checklist(ui, locale, value, |key| {
                        overrides.get(key).or_else(|| inherited.get(key))
                    })
                } else {
                    control(ui, locale, rule, value, default)
                }
            })
            .inner;
            let edit = if ui.available_width() >= 780.0
                && !matches!(rule.key.as_str(), "ui_colors" | "invisible_character_visibility")
                && !value.is_array()
            {
                ui.columns(2, |columns| {
                    if label(&mut columns[0]) {
                        Some(Edit::Reset)
                    } else {
                        widget(&mut columns[1])
                    }
                })
            } else if label(ui) {
                Some(Edit::Reset)
            } else {
                widget(ui)
            };
            edit.map(Action::Edit)
        })
        .inner;
    ui.separator();
    result
}

fn control(
    ui: &mut Ui,
    locale: Locale,
    rule: &Rule,
    value: &Value,
    default: &Value,
) -> Option<Edit> {
    if !rule.choices.is_empty() {
        let mut choice = value.clone();
        egui::ComboBox::from_id_salt("choice")
            .selected_text(choice_label(locale, value))
            .show_ui(ui, |ui| {
                for item in &rule.choices {
                    ui.selectable_value(&mut choice, item.clone(), choice_label(locale, item));
                }
            });
        return (&choice != value).then_some(Edit::Set(choice));
    }
    match (value, default) {
        (Value::Array(items), Value::Array(defaults)) => {
            let mut change = None;
            for (index, item) in items.iter().enumerate() {
                ui.push_id(index, |ui| {
                    ui.horizontal(|ui| {
                        if let Some(edited) =
                            scalar(ui, locale, item, defaults.first().unwrap_or(item))
                        {
                            change = Some(Edit::SetItem(index, edited));
                        }
                        if ui
                            .small_button(locale.text("settings-remove-item"))
                            .clicked()
                        {
                            change = Some(Edit::RemoveItem(index));
                        }
                    })
                });
            }
            if let Some(item) = defaults.first() {
                let new = match item {
                    Value::String(_) => Value::String(String::new()),
                    _ => item.clone(),
                };
                if ui.small_button(locale.text("settings-add-item")).clicked() {
                    change = Some(Edit::Append(new));
                }
            }
            change
        }
        (Value::Null | Value::String(_), Value::Null) => {
            let mut color = value.as_str().unwrap_or("").to_owned();
            let edit = ui
                .horizontal(|ui| {
                    let result = text_field(ui, &mut color, "#RRGGBB[AA]", 164.0);
                    if let Ok(swatch) = Color32::from_hex(&color) {
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(20.0, 18.0), egui::Sense::hover());
                        ui.painter().rect_filled(rect, 3.0, swatch);
                        ui.painter().rect_stroke(
                            rect,
                            3.0,
                            (1.0, Color32::GRAY),
                            egui::StrokeKind::Inside,
                        );
                    }
                    result
                })
                .inner;
            edit.then(|| {
                Edit::Set(if color.is_empty() {
                    Value::Null
                } else {
                    Value::String(color)
                })
            })
        }
        _ if std::mem::discriminant(value) == std::mem::discriminant(default) => {
            scalar(ui, locale, value, default).map(Edit::Set)
        }
        _ => {
            ui.label(locale.text("settings-edit-in-json"));
            None
        }
    }
}

fn invisible_checklist<'a>(
    ui: &mut Ui,
    locale: Locale,
    value: &Value,
    setting: impl Fn(&str) -> Option<&'a Value>,
) -> Option<Edit> {
    let mut visibility = value.as_object()?.clone();
    let all_whitespace = setting("draw_white_space").and_then(Value::as_str) == Some("all");
    let enabled = |key| setting(key).and_then(Value::as_bool).unwrap_or(false);
    let mut changed = false;
    for (title, items) in [
        (
            "settings-invisibles-whitespace",
            Invisible::whitespace().collect::<Vec<_>>(),
        ),
        ("settings-invisibles-endings", Invisible::endings().to_vec()),
        (
            "settings-invisibles-controls",
            Invisible::controls().collect(),
        ),
    ] {
        egui::CollapsingHeader::new(locale.text(title))
            .id_salt(title)
            .default_open(title != "settings-invisibles-controls")
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for item in items {
                        let key = item.key();
                        let label = match item {
                            Invisible::Character(' ') => locale.text("settings-invisible-space"),
                            Invisible::Character('\t') => locale.text("settings-invisible-tab"),
                            Invisible::Character('\u{a0}') => {
                                locale.text("settings-invisible-nbsp")
                            }
                            Invisible::Character('\u{202f}') => {
                                locale.text("settings-invisible-narrow-nbsp")
                            }
                            Invisible::Character('\u{3000}') => {
                                locale.text("settings-invisible-ideographic-space")
                            }
                            Invisible::Character('\u{200b}') => {
                                locale.text("settings-invisible-zwsp")
                            }
                            Invisible::Character(ch) => match control_name(ch) {
                                Some(name) if !name.is_empty() => name.into(),
                                _ => key.as_str().into(),
                            },
                            Invisible::Ending(_) => key.as_str().into(),
                        };
                        let mut visible = visibility
                            .get(&key)
                            .and_then(Value::as_bool)
                            .unwrap_or_else(|| match item {
                                Invisible::Ending(_) => enabled("show_line_endings"),
                                Invisible::Character(ch) => match whitespace_kind(ch) {
                                    Some(kind) => {
                                        all_whitespace
                                            && enabled(match kind {
                                                WhitespaceKind::Space => "show_spaces",
                                                WhitespaceKind::Tab => "show_tabs",
                                                WhitespaceKind::Unicode => {
                                                    "show_unicode_whitespace"
                                                }
                                            })
                                    }
                                    None => enabled("show_control_characters"),
                                },
                            });
                        if ui
                            .checkbox(&mut visible, label)
                            .on_hover_text(&key)
                            .changed()
                        {
                            visibility.insert(key, Value::Bool(visible));
                            changed = true;
                        }
                    }
                });
            });
    }
    changed.then_some(Edit::Set(Value::Object(visibility)))
}

fn scalar(ui: &mut Ui, locale: Locale, value: &Value, default: &Value) -> Option<Value> {
    match value {
        Value::Bool(enabled) => {
            let mut choice = *enabled;
            ui.checkbox(&mut choice, locale.text("settings-enabled"))
                .changed()
                .then_some(Value::Bool(choice))
        }
        Value::Number(number) => {
            if default.is_u64() {
                let mut number = number.as_u64()?;
                add_input(
                    ui,
                    egui::DragValue::new(&mut number).update_while_editing(false),
                )
                .changed()
                .then(|| Value::from(number))
            } else {
                let mut number = number.as_f64()?;
                add_input(
                    ui,
                    egui::DragValue::new(&mut number)
                        .speed(0.1)
                        .update_while_editing(false),
                )
                .changed()
                .then(|| Value::from(number))
            }
        }
        Value::String(value) => {
            let mut text = value.clone();
            text_field(ui, &mut text, "", 230.0).then_some(Value::String(text))
        }
        _ => {
            ui.label(locale.text("settings-edit-in-json"));
            None
        }
    }
}

fn text_field(ui: &mut Ui, value: &mut String, hint: &str, width: f32) -> bool {
    let id = ui.scope_id().with("value");
    add_input(
        ui,
        egui::TextEdit::singleline(value)
            .id(id)
            .hint_text(hint)
            .desired_width(width),
    )
    .changed()
}

fn add_input(ui: &mut Ui, widget: impl egui::Widget) -> egui::Response {
    ui.scope(|ui| {
        let visuals = ui.visuals_mut();
        let background = visuals.text_edit_bg_color();
        let foreground = visuals.text_color();
        let border = Stroke::new(1.0, theme::blend(foreground, 0.60, background));
        let hovered = Stroke::new(1.0, theme::blend(foreground, 0.75, background));
        let focused = Stroke::new(1.0, visuals.hyperlink_color);
        visuals.widgets.noninteractive.bg_stroke = border;
        visuals.widgets.inactive.bg_stroke = border;
        visuals.widgets.hovered.bg_stroke = hovered;
        visuals.widgets.active.bg_stroke = focused;
        visuals.selection.stroke = focused;
        ui.add(widget)
    })
    .inner
}

fn choice_label(locale: Locale, value: &Value) -> String {
    let label = match value {
        Value::Null => "settings-inherit",
        Value::Bool(true) => "settings-enabled",
        Value::Bool(false) => "settings-disabled",
        Value::String(text) => return text.clone(),
        _ => return value.to_string(),
    };
    locale.text(label).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_keeps_an_outline_at_rest_and_when_focused() {
        for scheme in [theme::Scheme::Dark, theme::Scheme::Light] {
            let ctx = egui::Context::default();
            let palette = Palette::new(scheme);
            palette.apply(&ctx);
            let id = egui::Id::unique("settings-test-input");
            let mut text = "Editable".to_owned();
            for focused in [false, true] {
                let mut rect = egui::Rect::NOTHING;
                let output = ctx.run_ui(egui::RawInput::default(), |ui| {
                    if focused {
                        ui.memory_mut(|memory| memory.request_focus(id));
                    }
                    rect = add_input(ui, egui::TextEdit::singleline(&mut text).id(id)).rect;
                });
                let color = if focused {
                    palette.support
                } else {
                    theme::blend(palette.foreground, 0.60, palette.background)
                };
                assert!(
                    output.shapes.iter().any(|shape| matches!(
                        &shape.shape,
                        egui::Shape::Rect(frame) if frame.rect.contains(rect.center())
                            && frame.stroke == Stroke::new(1.0, color)
                    )),
                    "{scheme:?}, focused = {focused}"
                );
                output.drop_without_applying_deltas();
            }
        }
    }
}
