//! Command console in the editor's right pane.

mod syntax;

use crate::i18n::Locale;
use crate::theme::{self, Palette};
use crate::ui::{console, console_id, console_output_id};
use egui::{
    text::LayoutJob, Align, Align2, Event, ImeEvent, Key, Modifiers, Rect, RichText, ScrollArea,
    TextEdit, TextFormat, Ui, UiBuilder, Vec2,
};

pub(super) const MIN_HEIGHT: f32 = 72.0;

pub(super) enum Action {
    Toggle,
    Submit,
    FocusInput,
}

pub(super) fn show(
    ui: &mut Ui,
    rect: Rect,
    console: &mut console::Console,
    pal: Palette,
    locale: Locale,
) -> Option<Action> {
    ui.painter().rect_filled(rect, 0.0, pal.panel_bg);
    let inner = rect.shrink2(Vec2::new(6.0, 5.0));
    let header = inner.with_max_y(inner.top() + 20.0);
    let close = header.with_min_x(header.right() - 24.0);
    if ui
        .put(close, egui::Button::new("×"))
        .on_hover_text(locale.text("console-close"))
        .clicked()
    {
        return Some(Action::Toggle);
    }
    let input_rect = inner.with_min_y(inner.bottom() - 23.0);
    let log_rect = inner
        .with_min_y(header.bottom() + 4.0)
        .with_max_y(input_rect.top() - 4.0);
    let font = super::mono(theme::UI_FONT);
    let id = console_id();
    let mut log = ui.new_child(UiBuilder::new().id_salt("console-log").max_rect(log_rect));
    log.set_clip_rect(ui.clip_rect().intersect(log_rect));
    log.spacing_mut().scroll.floating = false;
    let jump_id = log.scope_id().with("latest");
    let jump = ui.data_mut(|data| data.remove_temp::<bool>(jump_id).unwrap_or_default());
    let page = if ui.memory(|memory| memory.has_focus(id) || memory.has_focus(console_output_id()))
        && !console.composing
    {
        ui.input_mut(|input| {
            let up = input.count_and_consume_key(Modifiers::NONE, Key::PageUp);
            let down = input.count_and_consume_key(Modifiers::NONE, Key::PageDown);
            (up as f32 - down as f32) * log_rect.height()
        })
    } else {
        0.0
    };
    let scroll = ScrollArea::vertical()
        .max_height(log_rect.height())
        .min_scrolled_height(0.0)
        .auto_shrink([false, false])
        .animated(false)
        .stick_to_bottom(true)
        .show(&mut log, |ui| {
            let selected = if console.output.is_empty() {
                ui.add(
                    egui::Label::new(
                        RichText::new(locale.text("console-hint")).color(pal.text_dim),
                    )
                    .selectable(false),
                );
                false
            } else {
                show_output(ui, console, &font, pal)
            };
            if jump {
                ui.scroll_to_cursor(Some(Align::BOTTOM));
            } else if page != 0.0 {
                ui.scroll_with_delta(egui::vec2(0.0, page));
            }
            selected
        });
    let latest = close.translate(egui::vec2(-close.width(), 0.0));
    let show_latest =
        scroll.content_size.y - scroll.inner_rect.height() - scroll.state.clamped_offset().y > 1.0;
    if show_latest
        && ui
            .put(latest, egui::Button::new("↓"))
            .on_hover_text(locale.text("console-latest"))
            .clicked()
    {
        ui.data_mut(|data| data.insert_temp(jump_id, true));
        ui.ctx().request_repaint();
    }
    let title_end = if show_latest {
        latest.left()
    } else {
        close.left()
    };
    ui.painter()
        .with_clip_rect(header.with_max_x(title_end))
        .text(
            header.left_center(),
            Align2::LEFT_CENTER,
            locale.text("console-title"),
            egui::FontId::proportional(theme::UI_FONT),
            pal.panel_fg,
        );

    let plugins = &console.plugins;
    let mut layouter = |ui: &Ui, text: &dyn egui::TextBuffer, _: f32| {
        let mut job = syntax::command_job(text.as_str(), &font, pal, |name| {
            plugins.resolve(name).is_some()
        });
        job.break_on_newline = false;
        job.keep_trailing_whitespace = true;
        ui.fonts_mut(|fonts| fonts.layout_job(job))
    };
    let field = TextEdit::singleline(&mut console.input)
        .id(id)
        .font(font.clone())
        .layouter(&mut layouter)
        .hint_text(locale.text("console-placeholder"))
        .char_limit(console::INPUT_LIMIT)
        .desired_width(input_rect.width())
        .return_key(None)
        .event_filter(egui::EventFilter {
            tab: true,
            horizontal_arrows: true,
            vertical_arrows: true,
            ..Default::default()
        });
    let response = ui.put(input_rect, field);
    let focus_on_show = std::mem::take(&mut console.focus_on_show);
    let clicked_in_panel =
        ui.rect_contains_pointer(rect) && ui.input(|input| input.pointer.primary_clicked());
    // A click on the pane hands the keyboard back to the prompt. Dragging or
    // double-clicking the transcript can leave a selection with its own focus.
    if ui.is_enabled()
        && !response.has_focus()
        && (focus_on_show || (clicked_in_panel && !scroll.inner))
    {
        console.composing = false;
        return Some(Action::FocusInput);
    }
    if !response.has_focus() {
        console.composing = false;
        return None;
    }
    let mut move_cursor = false;
    let mut tab_pressed = false;
    let submit = ui.input(|input| {
        for event in &input.raw.events {
            match event {
                Event::Ime(ImeEvent::Preedit { text, .. }) => console.composing = !text.is_empty(),
                Event::Ime(ImeEvent::Commit(_)) => console.composing = false,
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    repeat,
                    ..
                } if !modifiers.any() && !console.composing => match key {
                    Key::Enter => return true,
                    Key::Tab if !repeat => {
                        move_cursor |= console.complete(locale);
                        tab_pressed = true;
                    }
                    Key::ArrowUp | Key::ArrowDown => {
                        console.recall(*key == Key::ArrowUp);
                        move_cursor = true;
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        false
    });
    if submit {
        egui::text_edit::TextEditState::default().store(ui.ctx(), id);
        return Some(Action::Submit);
    }
    if move_cursor {
        let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
        let end = egui::text::CCursor::new(console.input.chars().count());
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::one(end)));
        state.store(ui.ctx(), id);
    }
    if move_cursor || tab_pressed {
        ui.ctx().request_repaint();
    }
    None
}

fn show_output(ui: &mut Ui, console: &console::Console, font: &egui::FontId, pal: Palette) -> bool {
    let mut job = LayoutJob::default();
    let format = TextFormat::simple(font.clone(), pal.panel_fg);
    for (index, line) in console.output.iter().enumerate() {
        if index > 0 {
            job.append("\n", 0.0, format.clone());
        }
        if line.starts_with("> ") {
            syntax::append_command(&mut job, line, font, pal, |name| {
                console.plugins.resolve(name).is_some()
            });
        } else {
            job.append(line, 0.0, format.clone());
        }
    }
    let mut text = job.text.as_str();
    let mut layouter = |ui: &Ui, _: &dyn egui::TextBuffer, width: f32| {
        let mut job = job.clone();
        job.wrap.max_width = width;
        job.keep_trailing_whitespace = true;
        ui.fonts_mut(|fonts| fonts.layout_job(job))
    };
    let output = TextEdit::multiline(&mut text)
        .id(console_output_id())
        .font(font.clone())
        .desired_width(f32::INFINITY)
        .desired_rows(1)
        .frame(egui::Frame::NONE)
        .layouter(&mut layouter)
        .show(ui);
    output.response.has_focus()
        && output
            .state
            .cursor
            .char_range()
            .is_some_and(|range| !range.is_empty())
}
