use super::{error_message, App};
use crate::prefs::form::{self, Edit};
use crate::prefs::key_bindings::{Bindings, CaptureError, Shortcut};
use crate::view::{dialog, settings::shortcuts::Target};
use egui::{Context, Event, FocusDirection, Id, Key, RichText};

pub(super) struct Capture {
    target: Target,
    feedback: Option<String>,
}

impl Capture {
    pub(super) fn new(target: Target) -> Self {
        Self {
            target,
            feedback: None,
        }
    }
}

impl App {
    pub(crate) fn shortcut_capture_open(&self) -> bool {
        self.settings_form_open()
            && self
                .settings_page
                .as_ref()
                .is_some_and(|page| page.capture.is_some())
    }

    pub(in crate::ui) fn process_shortcut_capture(
        &mut self,
        ctx: &Context,
        events: &[Event],
    ) -> bool {
        if !self.shortcut_capture_open() {
            return false;
        }
        // The capture owns keyboard input until it records a shortcut or closes.
        // Keep pointer events available for the dialog's Cancel button.
        ctx.input_mut(|input| {
            input.events.retain(|event| {
                !matches!(
                    event,
                    Event::Key { .. }
                        | Event::Text(_)
                        | Event::Copy
                        | Event::Cut
                        | Event::Paste(_)
                        | Event::Ime(_)
                )
            })
        });
        ctx.memory_mut(|memory| memory.move_focus(FocusDirection::None));
        for event in events {
            match event {
                Event::WindowFocused(false) => self.cancel_shortcut_capture(),
                Event::Key {
                    key: Key::Escape,
                    pressed: true,
                    modifiers,
                    ..
                } if !modifiers.any() => {
                    self.cancel_shortcut_capture();
                }
                Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } => {
                    self.capture_shortcut(ctx, Shortcut::capture(*key, *modifiers, ctx.os()));
                }
                _ => {}
            }
            if !self.shortcut_capture_open() {
                break;
            }
        }
        true
    }

    fn capture_shortcut(&mut self, ctx: &Context, shortcut: Result<Shortcut, CaptureError>) {
        let Some(index) = self.user_settings_index() else {
            return;
        };
        let page = self.settings_page.as_mut().expect("settings page");
        let capture = page.capture.as_mut().expect("shortcut capture");
        let locale = self.locale;
        let shortcut = match shortcut {
            Ok(shortcut) => shortcut,
            Err(error) => {
                let label = match error {
                    CaptureError::Unsupported => "settings-shortcut-unsupported",
                    CaptureError::Reserved => "settings-shortcut-reserved",
                };
                capture.feedback = Some(locale.text(label).into_owned());
                return;
            }
        };
        if Some(shortcut) == capture.target.previous {
            page.capture = None;
            return;
        }

        let tab = &mut self.tabs[index];
        let inherited = &page.inherited["key_bindings"];
        let mut apply = || -> std::io::Result<Option<String>> {
            let overrides = crate::prefs::parse_overrides(&form::source(&tab.buf))?;
            let configured = overrides.get("key_bindings").unwrap_or(inherited);
            let bindings: Bindings = serde_json::from_value(configured.clone())?;
            if let Some(command) = bindings.command_at(shortcut) {
                let label = locale.with(
                    "settings-shortcut-conflict",
                    [
                        ("shortcut", shortcut.display(ctx.os()).into()),
                        (
                            "command",
                            locale.text(command.describe().0).into_owned().into(),
                        ),
                    ],
                );
                return Ok(Some(label.into_owned()));
            }
            let edit = Edit::Shortcut {
                remove: capture.target.override_key.clone(),
                bind: Some((
                    shortcut.config_key(),
                    capture.target.cmd.describe().0.to_owned(),
                )),
            };
            form::update(
                &mut tab.buf,
                "key_bindings",
                edit,
                inherited,
                self.time * 1000.0,
            )?;
            Ok(None)
        };
        match apply() {
            Ok(None) => {
                page.feedback = None;
                page.capture = None;
            }
            Ok(Some(message)) => capture.feedback = Some(message),
            Err(error) => capture.feedback = Some(error_message(locale, error)),
        }
    }

    fn cancel_shortcut_capture(&mut self) {
        if let Some(page) = &mut self.settings_page {
            page.capture = None;
        }
    }

    pub(crate) fn draw_shortcut_capture(&mut self, ctx: &Context) {
        if !self.shortcut_capture_open() {
            return;
        }
        let capture = self
            .settings_page
            .as_ref()
            .and_then(|page| page.capture.as_ref())
            .unwrap();
        let locale = self.locale;
        let modal = dialog::show(
            ctx,
            self.pal,
            Id::unique("axtext.settings.capture"),
            locale.text("settings-shortcut-record"),
            |ui| {
                ui.label(locale.text(capture.target.cmd.describe().0));
                ui.label(locale.text("settings-shortcut-instructions"));
                if let Some(message) = &capture.feedback {
                    ui.label(RichText::new(message).color(self.pal.invalid));
                }
                dialog::actions(ui, |ui| ui.button(locale.text("cancel")).clicked())
            },
        );
        if modal.inner || modal.should_close() {
            self.cancel_shortcut_capture();
            ctx.request_repaint();
        }
    }
}
