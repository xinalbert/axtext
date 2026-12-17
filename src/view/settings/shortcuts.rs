use super::Action;
use crate::cmd::Cmd;
use crate::i18n::Locale;
use crate::prefs::form::Edit;
use crate::prefs::key_bindings::{Bindings, Shortcut, COMMANDS};
use crate::theme::Palette;
use egui::{Button, ComboBox, RichText, Ui};
use serde_json::Value;

pub(crate) struct Target {
    pub cmd: Cmd,
    pub previous: Option<Shortcut>,
    pub override_key: Option<String>,
}

pub(super) fn show(
    ui: &mut Ui,
    locale: Locale,
    palette: Palette,
    value: &Value,
    editable: bool,
) -> Option<Action> {
    let bindings: Bindings = match serde_json::from_value(value.clone()) {
        Ok(bindings) => bindings,
        Err(error) => {
            ui.label(RichText::new(error.to_string()).color(palette.invalid));
            return None;
        }
    };
    let mut action = None;
    let os = ui.ctx().os();
    for (shortcut, cmd, override_key) in bindings.entries() {
        ui.push_id(shortcut, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(locale.text(cmd.describe().0));
                ui.label(RichText::new(shortcut.display(os)).monospace());
                if ui
                    .add_enabled(
                        editable,
                        Button::new(locale.text("settings-shortcut-change")),
                    )
                    .clicked()
                {
                    action = Some(Action::Record(Target {
                        cmd: cmd.clone(),
                        previous: Some(shortcut),
                        override_key: override_key.map(str::to_owned),
                    }));
                }
                if let Some(key) = override_key {
                    let label = if Bindings::has_default(cmd) {
                        "settings-reset"
                    } else {
                        "settings-remove-item"
                    };
                    if ui
                        .add_enabled(editable, Button::new(locale.text(label)))
                        .clicked()
                    {
                        action = Some(Action::Edit(Edit::Shortcut {
                            remove: Some(key.to_owned()),
                            bind: None,
                        }));
                    }
                } else {
                    ui.label(
                        RichText::new(locale.text("settings-shortcut-default"))
                            .color(palette.text_dim),
                    );
                }
            });
        });
    }

    ui.horizontal_wrapped(|ui| {
        let id = ui.make_persistent_id("shortcut-command");
        let mut selected = ui
            .data_mut(|data| data.get_temp::<Cmd>(id))
            .filter(|cmd| bindings.hint(cmd, os).is_none());
        let selected_text = selected.as_ref().map_or_else(
            || locale.text("settings-shortcut-choose"),
            |cmd| locale.text(cmd.describe().0),
        );
        ui.add_enabled_ui(editable, |ui| {
            ComboBox::from_id_salt(id)
                .selected_text(selected_text)
                .show_ui(ui, |ui| {
                    for cmd in COMMANDS
                        .iter()
                        .filter(|cmd| bindings.hint(cmd, os).is_none())
                    {
                        ui.selectable_value(
                            &mut selected,
                            Some(cmd.clone()),
                            locale.text(cmd.describe().0),
                        );
                    }
                });
        });
        if ui
            .add_enabled(
                editable && selected.is_some(),
                Button::new(locale.text("settings-shortcut-add")),
            )
            .clicked()
        {
            if let Some(cmd) = selected.clone() {
                action = Some(Action::Record(Target {
                    cmd,
                    previous: None,
                    override_key: None,
                }));
            }
        }
        if let Some(cmd) = selected {
            ui.data_mut(|data| data.insert_temp(id, cmd));
        }
    });
    action
}
