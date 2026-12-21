use super::{add_input, Edit, Locale, Palette, Ui, Value};
use egui::{Color32, RichText};

pub(super) fn show(ui: &mut Ui, locale: Locale, name: &str, value: &Value) -> Option<Edit> {
    let mut preset = Palette::preset(name);
    let mut values = value.as_object()?.clone();
    let mut changed = false;
    for (key, en, zh, base) in preset.colors() {
        ui.push_id(key, |ui| {
            ui.horizontal_wrapped(|ui| {
                let custom = values.get(key).and_then(Value::as_str);
                let mut text = custom.map(str::to_owned).unwrap_or_else(|| base.to_hex());
                let mut color = Color32::from_hex(&text).unwrap_or(*base);
                if ui.color_edit_button_srgba(&mut color).changed() {
                    text = color.to_hex();
                    values.insert(key.into(), Value::String(text.clone()));
                    changed = true;
                }
                let valid = Color32::from_hex(&text).is_ok();
                let mut field = egui::TextEdit::singleline(&mut text).desired_width(100.0);
                if !valid {
                    field = field.text_color(ui.visuals().error_fg_color);
                }
                if add_input(ui, field).changed() {
                    values.insert(key.into(), Value::String(text));
                    changed = true;
                }
                ui.label(RichText::new(match locale {
                    Locale::English => en,
                    Locale::SimplifiedChinese => zh,
                }))
                .on_hover_text(key);
                if values.contains_key(key)
                    && ui.small_button(locale.text("settings-reset")).clicked()
                {
                    values.remove(key);
                    changed = true;
                }
            });
        });
    }
    changed.then(|| Edit::Set(Value::Object(values)))
}
