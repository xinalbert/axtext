//! Focus, keyboard shortcuts, and ordered editor input for a window.

use super::{project_search, source_control, App, BLINK_PERIOD};
use crate::cmd::{Cmd, Intent, PanelKind};
use crate::view::widgets::CommandPalette;
use egui::{Color32, Id};

pub fn edit_id() -> Id {
    Id::unique("axtext_editor")
}
pub fn find_id() -> Id {
    Id::unique("find_field")
}
pub fn replace_id() -> Id {
    Id::unique("replace_field")
}
pub fn palette_id() -> Id {
    Id::unique("axtext.command_palette")
}
pub fn overlay_id() -> Id {
    CommandPalette::new(palette_id()).input_id()
}
pub fn prompt_id() -> Id {
    Id::unique("prompt_field")
}

pub(crate) fn console_id() -> Id {
    Id::unique("axtext.console.input")
}

pub(crate) fn console_output_id() -> Id {
    Id::unique("axtext.console.output")
}

pub(crate) fn outline_id(tab: u64) -> Id {
    Id::unique("axtext.outline.search").with(tab)
}

/// All of our text fields, so focus can be checked in one pass.
fn field_ids() -> [Id; 8] {
    let [query, filter] = project_search::field_ids();
    [
        overlay_id(),
        prompt_id(),
        find_id(),
        replace_id(),
        query,
        filter,
        console_id(),
        console_output_id(),
    ]
}

impl App {
    pub fn focus(&mut self, ctx: &egui::Context, id: Id) {
        self.file_actions.selected = None;
        self.cancel_composition();
        if id == edit_id() {
            self.edit_focus = true;
            // The text area is a plain focusable region, not a widget: drop the
            // fields first, then ask for it by id.
            ctx.memory_mut(|m| {
                for f in field_ids() {
                    m.surrender_focus(f);
                }
                m.request_focus(edit_id());
            });
        } else {
            self.edit_focus = false;
            ctx.memory_mut(|m| m.request_focus(id));
        }
        ctx.request_repaint();
    }

    pub fn focus_editor(&mut self, ctx: &egui::Context) {
        self.source_control.diff_active = false;
        self.blur_file_comparison();
        self.sync_settings_panel();
        if self.table_preview_active() {
            self.focus_comparison(ctx);
        } else {
            self.focus(ctx, edit_id());
        }
    }

    pub(crate) fn focus_comparison(&mut self, ctx: &egui::Context) {
        self.sync_settings_panel();
        self.cancel_composition();
        self.dragging = false;
        self.edit_focus = false;
        ctx.memory_mut(|memory| {
            if let Some(focused) = memory.focused() {
                memory.surrender_focus(focused);
            }
        });
        ctx.request_repaint();
    }

    /// Which of our text fields owns the keyboard right now (`None` = the text
    /// area, which is not an egui widget).
    pub fn focused_field(&self, ctx: &egui::Context) -> Option<Id> {
        let focused = ctx.memory(|memory| memory.focused());
        if self.settings_form_open() {
            return focused.filter(|id| *id != edit_id());
        }
        if focused.is_some_and(|id| field_ids().contains(&id) || source_control::field_ids().contains(&id)
            || self.tabs.iter().any(|tab| outline_id(tab.id) == id)
            || self.tabs.get(self.cur).is_some_and(|tab| tab.table_preview.is_some()
                && super::table_preview::Preview::filter_id(tab.id) == id)) {
            return focused;
        }
        // The palette already owns input while egui is sizing its new area.
        (self.overlay.is_some() && !self.edit_focus).then(overlay_id)
    }

    pub(super) fn editor_has_input(&self, ctx: &egui::Context) -> bool {
        !self.settings_form_open()
            && !self.tabs.is_empty()
            && !self.comparison_active()
            && !self.table_preview_active()
            && self.focused_field(ctx).is_none()
            && ctx.memory(|memory| match memory.focused() {
                Some(id) => id == edit_id(),
                None => !self.started && self.edit_focus,
            })
    }

    pub(super) fn cancel_composition(&mut self) {
        if self.ime_tab.is_some() {
            self.interrupt_ime = true;
            self.composition_cancelled = true;
        }
        self.preedit.clear();
    }

    fn accessible_action(&mut self, request: egui::accesskit::ActionRequest, ctx: &egui::Context) {
        use egui::accesskit::{Action, ActionData};
        if self.settings_form_open() || self.comparison_active() || self.table_preview_active() || self.tabs.is_empty() || request.target_node != edit_id().accesskit_id() {
            return;
        }
        match (request.action, request.data) {
            (Action::Focus, _) => self.focus_editor(ctx),
            (Action::SetTextSelection, Some(ActionData::SetTextSelection(selection))) => {
                let tab = &mut self.tabs[self.cur];
                if let Some(region) = self.accessibility.selection(tab, &selection) {
                    tab.buf.set_regions(vec![region]);
                    self.focus_editor(ctx);
                    self.scroll_to_caret();
                }
            }
            (Action::ReplaceSelectedText, Some(ActionData::Value(value)))
                if self.editor_has_input(ctx) && self.accessibility.is_current(&self.tabs[self.cur]) =>
            {
                self.run(Cmd::Paste(value.into()), ctx);
            }
            (action @ (Action::ScrollUp | Action::ScrollDown), data) => {
                use egui::accesskit::ScrollUnit;
                let step = match data {
                    Some(ActionData::ScrollUnit(ScrollUnit::Item)) => self.row_h,
                    _ => self.view_h(),
                };
                let wheel = if action == Action::ScrollUp { step } else { -step };
                self.apply_intents(&[Intent::Wheel(wheel)]);
                ctx.request_repaint();
            }
            _ => {}
        }
    }

    pub fn caret_color(&self) -> Color32 {
        if self.caret_on {
            self.pal.caret
        } else {
            self.pal.caret.linear_multiply(0.35)
        }
    }

    // ------------------------------------------------------------------ input

    /// Apply each raw event before routing the next one, since commands can
    /// change the focused field, active document, or modal state.
    pub(super) fn process_input(&mut self, ctx: &egui::Context) {
        self.intents.clear();
        self.find_actions.clear();
        let (events, time) = ctx.input(|i| (i.raw.events.clone(), i.time));
        self.time = time;
        if self.process_shortcut_capture(ctx, &events) {
            return;
        }
        if self.shot.is_some()
            || self.settings_prompt_open()
            || self.file_modal_visible()
            || egui::Popup::is_any_open(ctx)
        {
            self.dragging = false;
            return;
        }
        // The caret fades over about a second, then returns (caret_style "smooth").
        let phase = (time % BLINK_PERIOD) / BLINK_PERIOD;
        self.caret_on = phase < 0.62;
        if !self.tabs.is_empty() && ctx.input(|i| i.focused) {
            let next = if self.caret_on { 0.62 } else { 1.0 };
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                (next - phase) * BLINK_PERIOD,
            ));
        }

        for ev in events {
            if self.settings_prompt_open() || self.file_modal_visible() || self.exit_approved {
                break;
            }
            if matches!(ev, egui::Event::Text(_) | egui::Event::Paste(_))
                && self.focused_field(ctx) == Some(console_output_id())
            {
                self.focus(ctx, console_id());
            }
            let tab_before_event = self.tabs.get(self.cur).map(|tab| tab.id);
            if self.comparison_active() && matches!(ev,
                egui::Event::PointerButton { .. } | egui::Event::PointerMoved(_)
                    | egui::Event::MouseWheel { .. } | egui::Event::AccessKitActionRequest(_)
            ) {
                continue;
            }
            match ev {
                egui::Event::Key {
                    key,
                    physical_key: _,
                    pressed: true,
                    modifiers,
                    repeat,
                } => {
                    if !repeat || self.focused_field(ctx).is_none() {
                        self.on_key(key, &modifiers, repeat, ctx);
                    }
                }
                egui::Event::Text(t) => {
                    if self.editor_has_input(ctx) && self.preedit.is_empty() {
                        let text: String = t
                            .chars()
                            .filter(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
                            .collect();
                        if !text.is_empty() {
                            self.intents.push(Intent::Insert(text));
                        }
                    }
                }
                egui::Event::Ime(ime) => {
                    // The text area is not an egui `TextEdit`, so egui's own
                    // IME handling never runs. Take the input method's events
                    // ourselves: `Preedit` is the composition in progress,
                    // `Commit` is the finished text (one undo group).
                    if self.editor_has_input(ctx) && !self.tabs[self.cur].is_read_only() {
                        let tab = self.tabs[self.cur].id;
                        match ime {
                            egui::ImeEvent::Preedit { text, active_range_chars } => {
                                if !text.is_empty() {
                                    self.ime_tab = Some(tab);
                                    self.interrupt_ime = false;
                                    self.composition_cancelled = false;
                                }
                                self.preedit = text;
                                self.preedit_cursor = active_range_chars.map(|range| range.end);
                                ctx.request_repaint();
                            }
                            egui::ImeEvent::Commit(text) => {
                                let owner = self.ime_tab.take();
                                if !text.is_empty()
                                    && !self.composition_cancelled
                                    && owner.is_none_or(|owner| owner == tab)
                                {
                                    self.intents.push(Intent::CommitIme(text));
                                }
                                self.interrupt_ime = false;
                                self.composition_cancelled = false;
                                self.preedit.clear();
                                ctx.request_repaint();
                            }
                            egui::ImeEvent::DeleteSurrounding {
                                before_chars,
                                after_chars,
                            } => {
                                if self.composition_cancelled || self.ime_tab.is_some_and(|owner| owner != tab) {
                                    continue;
                                }
                                self.intents.push(Intent::DeleteIme {
                                    before: before_chars,
                                    after: after_chars,
                                });
                                self.preedit.clear();
                            }
                            _ => {}
                        }
                    }
                }
                egui::Event::AccessKitActionRequest(request) => self.accessible_action(request, ctx),
                egui::Event::Copy if self.editor_has_input(ctx) => {
                    self.intents.push(Intent::Cmd(Cmd::Copy))
                }
                egui::Event::Cut if self.editor_has_input(ctx) => {
                    self.intents.push(Intent::Cmd(Cmd::Cut))
                }
                egui::Event::Paste(t) => {
                    if self.editor_has_input(ctx) {
                        self.intents.push(Intent::Cmd(Cmd::Paste(t)));
                    }
                }
                egui::Event::PointerButton {
                    pos,
                    pressed,
                    button,
                    modifiers,
                } => {
                    if pressed {
                        self.activate_pane_at(pos, ctx);
                        // A paste later in this frame belongs to the console.
                        if button == egui::PointerButton::Primary
                            && self.console.open
                            && self.reg.console.contains(pos)
                            && self.overlay.is_none()
                            && self.focused_field(ctx) != Some(console_output_id())
                        {
                            self.focus(ctx, console_id());
                        }
                    }
                    if !self.table_preview_active() {
                        self.on_pointer_button(pos, pressed, button, time, modifiers, ctx);
                    }
                }
                egui::Event::PointerMoved(pos) if !self.table_preview_active() => self.update_drag(pos, ctx),
                egui::Event::MouseWheel { unit, delta, .. } => {
                    if self.overlay.is_none()
                        && ctx.input(|input| input.pointer.hover_pos())
                            .is_some_and(|pos| self.scroll_inactive_pane(pos, delta, unit))
                    {
                        ctx.request_repaint();
                        continue;
                    }
                    let over_document = ctx.input(|input| {
                        input.pointer.hover_pos().is_some_and(|pos| {
                            (self.reg.text.contains(pos) || self.reg.minimap.contains(pos))
                                && (self.overlay.is_none() || !self.reg.palette.contains(pos))
                        })
                    });
                    if !over_document || self.reg.text.height() < 1.0 {
                        continue;
                    }
                    let scale = match unit {
                        egui::MouseWheelUnit::Point => egui::Vec2::splat(1.0),
                        egui::MouseWheelUnit::Line => {
                            egui::vec2(self.glyph_w * 3.0, self.row_h * 3.0)
                        }
                        egui::MouseWheelUnit::Page => self.reg.text.size(),
                    };
                    let speed = if self.settings.scroll_speed > 0.0 {
                        self.settings.scroll_speed
                    } else {
                        1.0
                    };
                    self.intents.push(Intent::Wheel(delta.y * scale.y * speed));
                    if !self.settings.wrap_enabled()
                        || self.buf().is_some_and(|buffer| buffer.fast_layout)
                    {
                        self.intents.push(Intent::WheelH(delta.x * scale.x * speed));
                    }
                }
                egui::Event::WindowFocused(false) => {
                    self.cancel_composition();
                    self.dragging = false;
                }
                _ => {}
            }
            let mut actions = std::mem::take(&mut self.intents);
            for action in actions.drain(..) {
                if let Intent::Cmd(cmd) = action {
                    self.run(cmd, ctx);
                } else {
                    self.apply_intents(std::slice::from_ref(&action));
                }
            }
            self.intents = actions;
            if self.tabs.get(self.cur).map(|tab| tab.id) != tab_before_event {
                self.cancel_composition();
                self.sync_split();
            }
        }
        self.scroll_column_drag(ctx);
        if self.panel_open && !self.table_preview_active() && matches!(self.panel, PanelKind::Find | PanelKind::Replace) {
            self.run_find(ctx);
        }
        self.search.poll();
        if !self.table_preview_active() {
            self.apply_find_navigation(ctx);
        }
    }

    pub(crate) fn apply_find_actions(&mut self, ctx: &egui::Context) {
        for command in std::mem::take(&mut self.find_actions) {
            self.run(command, ctx);
        }
    }
}
