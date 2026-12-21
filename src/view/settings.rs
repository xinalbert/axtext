//! Builds settings controls from the registered keys and their JSON value types.

mod colors;
pub(crate) mod shortcuts;

use crate::buffer::Buffer;
use crate::i18n::Locale;
use crate::prefs::form::{self, Edit, Rule};
use crate::prefs::{Invisible, WhitespaceKind, control_name, whitespace_kind};
use crate::theme::{self, Palette};
use egui::{Align, Button, Color32, Frame, Layout, Margin, RichText, Stroke, Ui};
use serde_json::{Map, Value};
use std::borrow::Cow;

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
        let response = add_input(
            ui,
            egui::TextEdit::singleline(&mut self.query)
                .hint_text(locale.text("settings-search"))
                .desired_width(width)
                .margin(Margin {
                    left: 32,
                    right: 8,
                    top: 6,
                    bottom: 6,
                })
                .min_size(egui::vec2(0.0, 30.0))
                .background_color(palette.widget_bg),
        );
        super::icons::Icon::Search.paint(
            ui,
            response.rect.left_center() + egui::vec2(16.0, 0.0),
            palette.text_dim,
            15.0,
        );
        self.search_changed = response.changed();
    }

    fn select_category(&mut self, category: Option<usize>) {
        self.category = category;
        self.query.clear();
        self.search_changed = true;
    }

    fn categories(&mut self, ui: &mut Ui, locale: Locale, palette: Palette, wide: bool) {
        let current = self.category.filter(|_| self.query.trim().is_empty());
        let entries = || {
            std::iter::once((None, "settings-all")).chain(
                form::GROUPS
                    .iter()
                    .enumerate()
                    .map(|(index, group)| (Some(index), group.title.as_str())),
            )
        };
        let mut selected = None;
        if wide {
            ui.spacing_mut().item_spacing.y = 3.0;
            ui.spacing_mut().button_padding = egui::vec2(10.0, 5.0);
            ui.visuals_mut().selection.bg_fill =
                theme::blend(palette.support, 0.20, palette.background);
            for (category, title) in entries() {
                if ui
                    .add(
                        Button::selectable(current == category, locale.text(title))
                            .min_size(egui::vec2(ui.available_width(), 30.0))
                            .corner_radius(6.0),
                    )
                    .clicked()
                {
                    selected = Some(category);
                }
            }
        } else {
            let title = current.map_or("settings-all", |index| form::GROUPS[index].title.as_str());
            egui::ComboBox::from_id_salt("settings-category")
                .selected_text(locale.text(title))
                .show_ui(ui, |ui| {
                    for (category, title) in entries() {
                        if ui
                            .selectable_label(current == category, locale.text(title))
                            .clicked()
                        {
                            selected = Some(category);
                        }
                    }
                });
        }
        if let Some(category) = selected {
            self.select_category(category);
        }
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
        Frame::new()
            .inner_margin(Margin::symmetric(16, 12))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(16.0, 8.0);
                ui.visuals_mut().widgets.noninteractive.bg_stroke = Stroke::new(
                    1.0,
                    theme::blend(palette.foreground, 0.16, palette.background),
                );
                let wide = ui.available_width() >= 650.0;
                if wide {
                    ui.horizontal_top(|ui| {
                        let nav_size = egui::vec2(184.0, ui.available_height());
                        ui.allocate_ui_with_layout(nav_size, Layout::top_down(Align::Min), |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt("settings-categories")
                                .show(ui, |ui| {
                                    self.categories(ui, locale, palette, true);
                                });
                        });
                        ui.separator();
                        ui.vertical(|ui| self.show_groups(ui, locale, palette, inherited, editable))
                            .inner
                    })
                    .inner
                } else {
                    self.categories(ui, locale, palette, false);
                    ui.add_space(4.0);
                    self.show_groups(ui, locale, palette, inherited, editable)
                }
            })
            .inner
    }

    fn show_groups(
        &self,
        ui: &mut Ui,
        locale: Locale,
        palette: Palette,
        inherited: &Map<String, Value>,
        editable: bool,
    ) -> Option<(&'static str, Action)> {
        let draft = &self.draft.as_ref().expect("settings draft").1;
        let overrides = match draft {
            Ok(overrides) => overrides,
            Err(error) => {
                ui.label(RichText::new(locale.text("settings-fix-json")).strong());
                ui.label(RichText::new(error).color(palette.text_dim));
                return None;
            }
        };
        let query = self.query.trim().to_lowercase();
        let mut scroll = egui::ScrollArea::vertical().id_salt("settings-form");
        if self.search_changed {
            scroll = scroll.vertical_scroll_offset(0.0);
        }
        scroll
            .show(ui, |ui| {
                ui.set_width(ui.available_width().min(900.0));
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 4.0);
                let mut displayed = false;
                let mut change = None;
                for (index, group) in form::GROUPS.iter().enumerate() {
                    if query.is_empty() && self.category.is_some_and(|category| category != index) {
                        continue;
                    }
                    let title = locale.text(&group.title);
                    let mut rows = group
                        .settings
                        .iter()
                        .filter_map(|rule| {
                            let default = inherited.get(rule.key.as_str())?;
                            (query.is_empty() || matches_query(rule, &title, locale, &query))
                                .then_some((rule, default))
                        })
                        .peekable();
                    if rows.peek().is_none() {
                        continue;
                    }
                    if displayed {
                        ui.add_space(16.0);
                    }
                    displayed = true;
                    ui.label(RichText::new(title.as_ref()).size(20.0).strong());
                    ui.add_space(4.0);
                    Frame::new()
                        .fill(theme::blend(palette.widget_bg, 0.52, palette.background))
                        .stroke(Stroke::new(
                            1.0,
                            theme::blend(palette.foreground, 0.13, palette.background),
                        ))
                        .corner_radius(9.0)
                        .inner_margin(Margin::symmetric(12, 3))
                        .show(ui, |ui| {
                            for (index, (rule, default)) in rows.enumerate() {
                                if index > 0 {
                                    ui.separator();
                                }
                                let action = ui
                                    .push_id(&rule.key, |ui| {
                                        row(
                                            ui, locale, palette, rule, overrides, inherited,
                                            default, editable,
                                        )
                                    })
                                    .inner;
                                if let Some(action) = action {
                                    change = Some((rule.key.as_str(), action));
                                }
                            }
                        });
                }
                if !displayed {
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new(locale.text("settings-no-results")).color(palette.text_dim),
                    );
                }
                ui.add_space(12.0);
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
        locale.text(&rule.title),
        rule.description
            .as_deref()
            .map(|id| locale.text(id))
            .unwrap_or_default(),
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
    Frame::new()
        .inner_margin(Margin::symmetric(0, 5))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let title = locale.text(&rule.title);
            let label = |ui: &mut Ui| {
                let reset = ui
                    .horizontal_wrapped(|ui| {
                        ui.label(RichText::new(title.as_ref()).strong())
                            .on_hover_text(&rule.key);
                        current.is_some()
                            && ui
                                .add_enabled(
                                    editable,
                                    Button::new(locale.text("settings-reset"))
                                        .frame_when_inactive(false)
                                        .small(),
                                )
                                .clicked()
                    })
                    .inner;
                if let Some(description) = &rule.description {
                    ui.label(RichText::new(locale.text(description)).color(palette.text_dim));
                }
                reset
            };
            let widget = |ui: &mut Ui| {
                if rule.key == "key_bindings" {
                    return shortcuts::show(ui, locale, palette, value, editable);
                }
                ui.add_enabled_ui(editable, |ui| {
                    let edit = match rule.key.as_str() {
                        "ui_colors" => {
                            let preset = overrides
                                .get("theme")
                                .or_else(|| inherited.get("theme"))
                                .and_then(Value::as_str)
                                .unwrap_or("Default");
                            egui::CollapsingHeader::new(locale.text("settings-edit-colors"))
                                .id_salt("colors")
                                .show(ui, |ui| colors::show(ui, locale, preset, value))
                                .body_returned
                                .flatten()
                        }
                        "invisible_character_visibility" => {
                            invisible_checklist(ui, locale, value, |key| {
                                overrides.get(key).or_else(|| inherited.get(key))
                            })
                        }
                        _ => control(ui, locale, palette, rule, &title, value, default),
                    };
                    edit.map(Action::Edit)
                })
                .inner
            };
            let width = ui.available_width();
            let inline = !rule.choices.is_empty()
                || matches!(
                    value,
                    Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Null
                );
            let switch = rule.choices.is_empty() && value.is_boolean() && default.is_boolean();
            if (switch && width >= 230.0) || (width >= 490.0 && inline) {
                let control_width = if switch { 42.0 } else { 216.0 };
                let label_width = width - control_width - ui.spacing().item_spacing.x;
                ui.horizontal_top(|ui| {
                    let reset = ui
                        .allocate_ui_with_layout(
                            egui::vec2(label_width, 24.0),
                            Layout::top_down(Align::Min),
                            label,
                        )
                        .inner;
                    let edit = ui.with_layout(Layout::top_down(Align::Max), widget).inner;
                    if reset {
                        Some(Action::Edit(Edit::Reset))
                    } else {
                        edit
                    }
                })
                .inner
            } else {
                let reset = label(ui);
                let edit = widget(ui);
                if reset {
                    Some(Action::Edit(Edit::Reset))
                } else {
                    edit
                }
            }
        })
        .inner
}

fn control(
    ui: &mut Ui,
    locale: Locale,
    palette: Palette,
    rule: &Rule,
    title: &str,
    value: &Value,
    default: &Value,
) -> Option<Edit> {
    if !rule.choices.is_empty() {
        let mut choice = value.clone();
        let selected_label = rule
            .choices
            .iter()
            .find(|item| &item.value == value)
            .and_then(|item| item.label.as_deref());
        egui::ComboBox::from_id_salt("choice")
            .width(ui.available_width().min(184.0))
            .selected_text(choice_label(locale, value, selected_label))
            .show_ui(ui, |ui| {
                for item in &rule.choices {
                    ui.selectable_value(
                        &mut choice,
                        item.value.clone(),
                        choice_label(locale, &item.value, item.label.as_deref()),
                    );
                }
            });
        return (&choice != value).then_some(Edit::Set(choice));
    }
    match (value, default) {
        (Value::Bool(enabled), Value::Bool(_)) => {
            toggle(ui, palette, title, *enabled).then(|| Edit::Set(Value::Bool(!enabled)))
        }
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
            text_field(ui, &mut text, "", 196.0).then_some(Value::String(text))
        }
        _ => {
            ui.label(locale.text("settings-edit-in-json"));
            None
        }
    }
}

fn toggle(ui: &mut Ui, palette: Palette, label: &str, mut on: bool) -> bool {
    let (rect, mut response) = ui.allocate_exact_size(egui::vec2(42.0, 24.0), egui::Sense::click());
    if response.clicked() {
        on = !on;
        response.mark_changed();
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::accesskit::Role::Switch, ui.is_enabled(), on, label)
    });
    let track = rect.shrink2(egui::vec2(2.0, 3.0));
    let base = if on {
        palette.support
    } else {
        palette.foreground
    };
    let strength = if on { 0.82 } else { 0.25 };
    let strength = if response.hovered() {
        strength + 0.10
    } else {
        strength
    };
    let fill = theme::blend(base, strength, palette.background);
    let painter = ui.painter();
    painter.rect_filled(track, 9.0, fill);
    if response.has_focus() {
        painter.rect_stroke(
            rect,
            12.0,
            Stroke::new(1.0, palette.support),
            egui::StrokeKind::Inside,
        );
    }
    let x = if on {
        track.right() - 9.0
    } else {
        track.left() + 9.0
    };
    let thumb = if on && palette.appearance == theme::Scheme::Light {
        palette.background
    } else {
        palette.foreground
    };
    painter.circle_filled(egui::pos2(x, track.center().y), 6.0, thumb);
    response.changed()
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

fn choice_label<'a>(locale: Locale, value: &'a Value, label: Option<&'a str>) -> Cow<'a, str> {
    if let Some(id) = label {
        locale.text(id)
    } else {
        match value {
            Value::String(text) => Cow::Borrowed(text),
            _ => Cow::Owned(value.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_settings_open_first_and_category_survives_a_narrower_window() {
        let ctx = egui::Context::default();
        let locale = Locale::English;
        let palette = Palette::new(theme::Scheme::Dark);
        palette.apply(&ctx);
        let buffer = Buffer::from_text("{}", &crate::prefs::Settings::default());
        let inherited =
            crate::prefs::parse_overrides(include_str!("../../data/Preferences.default.jsonc"))
                .unwrap();
        let mut state = State::default();
        let mut draw = |width, events| {
            let output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 650.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    state.show(ui, locale, palette, &buffer, &inherited, true);
                },
            );
            let labels = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(text)
                        if shape
                            .clip_rect
                            .contains(text.visual_bounding_rect().center()) =>
                    {
                        Some((
                            text.galley.text().to_owned(),
                            text.visual_bounding_rect().center(),
                        ))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            output.drop_without_applying_deltas();
            labels
        };
        let labels = draw(1000.0, vec![]);
        assert!(labels.iter().any(|(label, _)| label == "Font size"));
        let (_, category) = labels
            .iter()
            .find(|(label, pos)| label == "Editor display" && pos.x < 200.0)
            .unwrap();
        let button = |pressed| egui::Event::PointerButton {
            pos: *category,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        draw(
            1000.0,
            vec![egui::Event::PointerMoved(*category), button(true)],
        );
        draw(1000.0, vec![button(false)]);
        let labels = draw(380.0, vec![]);
        assert!(labels.iter().any(|(label, _)| label == "Line numbers"));
        assert!(!labels.iter().any(|(label, _)| label == "Font size"));
    }

    #[test]
    fn form_search_matches_translated_labels_and_preference_keys() {
        let locale = Locale::SimplifiedChinese;
        let group = form::GROUPS
            .iter()
            .find(|group| group.title == "settings-group-interface")
            .unwrap();
        let rule = group
            .settings
            .iter()
            .find(|rule| rule.key == "font_size")
            .unwrap();
        let title = locale.text(&group.title);
        for query in ["字号", "界面与文字", "逻辑点", "font_size"] {
            assert!(matches_query(rule, &title, locale, query), "{query}");
        }
        assert!(!matches_query(rule, &title, locale, "line spacing"));
    }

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
