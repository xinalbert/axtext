//! Command console in the editor's right pane.

mod syntax;

use crate::i18n::Locale;
use crate::theme::{self, Palette};
use crate::ui::{console, console_id, console_output_id};
use egui::{
    Align, Align2, Event, ImeEvent, Key, Margin, Modifiers, Rect, RichText, ScrollArea, TextEdit,
    TextFormat, Ui, UiBuilder, Vec2, scroll_area::ScrollBarVisibility, text::LayoutJob,
};
use std::ops::Range;
use std::sync::Arc;

pub(super) const MIN_HEIGHT: f32 = 72.0;
pub(super) const DIVIDER_WIDTH: f32 = 6.0;
const INPUT_MIN_HEIGHT: f32 = 23.0;
const INPUT_MAX_ROWS: f32 = 5.0;
const INPUT_MARGIN: Margin = Margin::symmetric(5, 3);
const SECTION_GAP: f32 = 4.0;

pub(super) enum Action {
    Toggle,
    Submit,
    FocusInput,
    Diagnostic(console::DiagnosticTarget),
}

pub(super) fn resize(
    ui: &mut Ui,
    pane: Rect,
    scrollbar_width: f32,
    preferred_width: &mut Option<f32>,
    pal: Palette,
) -> f32 {
    let available = pane.width();
    let min = 96.0_f32.min(available * 0.4);
    let min_editor = 160.0_f32.min(available * 0.33);
    let max = available - min_editor - DIVIDER_WIDTH - scrollbar_width;
    let default_width = (available * 0.42).clamp(240.0, 420.0).min(available * 0.55);
    let mut width = preferred_width.unwrap_or(default_width).clamp(min, max);
    let divider = |width| {
        let right = pane.right() - width;
        pane.with_min_x(right - DIVIDER_WIDTH).with_max_x(right)
    };
    let id = ui.scope_id().with("console-divider");
    let grip = ui
        .interact(divider(width), id, egui::Sense::drag())
        .on_hover_and_drag_cursor(egui::CursorIcon::ResizeHorizontal);
    let offset_id = id.with("press-offset");
    if grip.drag_started_by(egui::PointerButton::Primary) {
        if let Some(origin) = ui.input(|input| input.pointer.press_origin()) {
            let offset = divider(width).right() - origin.x;
            ui.data_mut(|data| data.insert_temp(offset_id, offset));
        }
    }
    let released = grip.drag_stopped_by(egui::PointerButton::Primary);
    if grip.dragged_by(egui::PointerButton::Primary) || released {
        let offset = ui.data(|data| data.get_temp::<f32>(offset_id));
        if let (Some(offset), Some(pointer)) = (offset, grip.interact_pointer_pos()) {
            let next = (pane.right() - (pointer.x + offset)).clamp(min, max);
            if (next - width).abs() > f32::EPSILON {
                *preferred_width = Some(next);
                width = next;
            }
        }
    }
    if grip.drag_stopped() {
        ui.data_mut(|data| data.remove::<f32>(offset_id));
    }
    let line = divider(width);
    let color = if grip.hovered() || grip.dragged() { pal.caret } else { pal.border };
    ui.painter().vline(line.center().x, line.y_range(), egui::Stroke::new(1.0, color));
    width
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
    let font = super::mono(theme::UI_FONT);
    let row_height = ui.fonts_mut(|fonts| fonts.row_height(&font));
    let id = console_id();
    let plugins = &console.plugins;
    let layout_input = |ui: &Ui, text: &str, width: f32| {
        let mut job = syntax::command_job(text, &font, pal, |name| plugins.resolve(name).is_some());
        job.wrap.max_width = width;
        job.break_on_newline = false;
        job.keep_trailing_whitespace = true;
        ui.fonts_mut(|fonts| fonts.layout_job(job))
    };
    let measure_input = |width: f32| {
        let galley = layout_input(ui, &console.input, width - INPUT_MARGIN.sum().x);
        (galley.size().y + INPUT_MARGIN.sum().y)
            .ceil()
            .max(INPUT_MIN_HEIGHT)
    };
    let input_height = measure_input(inner.width());
    let input_limit = (row_height * INPUT_MAX_ROWS + INPUT_MARGIN.sum().y)
        .ceil()
        .min(inner.bottom() - header.bottom() - 2.0 * SECTION_GAP - row_height)
        .max(INPUT_MIN_HEIGHT);
    let input_rect = inner.with_min_y(inner.bottom() - input_height.min(input_limit));
    let reveal_end_id = id.with("reveal-end");
    let reveal_end =
        ui.data_mut(|data| data.remove_temp::<bool>(reveal_end_id).unwrap_or_default());
    let scroll_style = egui::style::ScrollStyle::thin();
    let overflow = input_height > input_limit;
    let scroll_offset = if !overflow {
        Some(0.0)
    } else if reveal_end {
        let height = measure_input(inner.width() - scroll_style.allocated_width());
        Some(height - input_rect.height())
    } else {
        None
    };
    let log_rect = inner
        .with_min_y(header.bottom() + SECTION_GAP)
        .with_max_y(input_rect.top() - SECTION_GAP);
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
            let selected = if console.output().is_empty() {
                ui.add(
                    egui::Label::new(
                        RichText::new(locale.text("console-hint")).color(pal.text_dim),
                    )
                    .selectable(false),
                );
                (false, None)
            } else {
                show_output(ui, console, &font, pal, locale)
            };
            if jump {
                ui.scroll_to_cursor(Some(Align::BOTTOM));
            } else if page != 0.0 {
                ui.scroll_with_delta(egui::vec2(0.0, page));
            }
            selected
        });
    let (output_selected, diagnostic) = scroll.inner;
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

    let mut layouter =
        |ui: &Ui, text: &dyn egui::TextBuffer, width: f32| layout_input(ui, text.as_str(), width);
    let was_empty = console.input.is_empty();
    let field = TextEdit::singleline(&mut console.input)
        .id(id)
        .font(font.clone())
        .align(Align2::LEFT_TOP)
        .margin(INPUT_MARGIN)
        .min_size(egui::vec2(0.0, INPUT_MIN_HEIGHT))
        .layouter(&mut layouter)
        .hint_text(locale.text("console-placeholder"))
        .char_limit(console::INPUT_LIMIT)
        .desired_width(f32::INFINITY)
        .return_key(None)
        .event_filter(egui::EventFilter {
            tab: true,
            horizontal_arrows: true,
            vertical_arrows: true,
            ..Default::default()
        });
    let mut input_ui = ui.new_child(
        UiBuilder::new()
            .id_salt("console-input")
            .max_rect(input_rect),
    );
    input_ui.set_clip_rect(ui.clip_rect().intersect(input_rect));
    input_ui.spacing_mut().scroll = scroll_style;
    let mut input_scroll = ScrollArea::vertical()
        .max_height(input_rect.height())
        .min_scrolled_height(0.0)
        .content_margin(Margin::ZERO)
        .auto_shrink([false, false])
        .animated(false)
        .scroll_bar_visibility(if overflow {
            ScrollBarVisibility::AlwaysVisible
        } else {
            ScrollBarVisibility::AlwaysHidden
        });
    if let Some(offset) = scroll_offset {
        input_scroll = input_scroll.vertical_scroll_offset(offset);
    }
    let response = input_scroll
        .show(&mut input_ui, |ui| field.show(ui).response)
        .inner;
    if response.changed() {
        // Egui paints the placeholder for the first edit of an empty field.
        if was_empty && !console.input.is_empty() {
            ui.data_mut(|data| data.insert_temp(reveal_end_id, true));
        }
        ui.ctx().request_repaint();
    }
    let focus_on_show = std::mem::take(&mut console.focus_on_show);
    if let Some(target) = diagnostic {
        console.composing = false;
        return Some(Action::Diagnostic(target));
    }
    let clicked_in_panel =
        ui.rect_contains_pointer(rect) && ui.input(|input| input.pointer.primary_clicked());
    // A click on the pane hands the keyboard back to the prompt. Dragging or
    // double-clicking the transcript can leave a selection with its own focus.
    if ui.is_enabled()
        && !response.has_focus()
        && (focus_on_show || (clicked_in_panel && !output_selected))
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
        ui.data_mut(|data| data.insert_temp(reveal_end_id, true));
    }
    if move_cursor || tab_pressed {
        ui.ctx().request_repaint();
    }
    None
}

struct Transcript {
    revision: u64,
    palette: Palette,
    job: LayoutJob,
    links: Vec<(Range<usize>, console::DiagnosticTarget)>,
}

fn transcript(
    console: &console::Console,
    font: &egui::FontId,
    pal: Palette,
) -> Transcript {
    let mut job = LayoutJob::default();
    let mut links = Vec::new();
    let format = TextFormat::simple(font.clone(), pal.panel_fg);
    for (index, line) in console.output().iter().enumerate() {
        if index > 0 {
            job.append("\n", 0.0, format.clone());
        }
        if let console::OutputStyle::Diagnostic {
            severity_end,
            location_end,
            target: Some(target),
            ..
        } = line.style
        {
            let start = job.text.len();
            links.push((start + severity_end..start + location_end, target));
        }
        syntax::append_output(&mut job, line, font, pal, |name| {
            console.plugins.resolve(name).is_some()
        });
    }
    Transcript { revision: console.output_revision, palette: pal, job, links }
}

fn show_output(
    ui: &mut Ui,
    console: &console::Console,
    font: &egui::FontId,
    pal: Palette,
    locale: Locale,
) -> (bool, Option<console::DiagnosticTarget>) {
    let id = console_output_id().with((ui.ctx().viewport_id(), "transcript"));
    let cached = ui.data(|data| data.get_temp::<Arc<Transcript>>(id));
    let transcript = cached
        .filter(|cached| cached.revision == console.output_revision && cached.palette == pal)
        .unwrap_or_else(|| {
            let cached = Arc::new(transcript(console, font, pal));
            ui.data_mut(|data| data.insert_temp(id, cached.clone()));
            cached
        });
    let mut text = transcript.job.text.as_str();
    let mut layouter = |ui: &Ui, _: &dyn egui::TextBuffer, width: f32| {
        let mut job = transcript.job.clone();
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
    let selected = output.response.has_focus()
        && output
            .state
            .cursor
            .char_range()
            .is_some_and(|range| !range.is_empty());
    let pointer = output
        .response
        .hover_pos()
        .filter(|&point| !transcript.links.is_empty() && output.text_clip_rect.contains(point));
    let hovered = pointer.and_then(|pointer| {
        let index = output
            .galley
            .cursor_from_pos(pointer - output.galley_pos)
            .index;
        let (byte, _) = transcript.job.text.char_indices().nth(index.into())?;
        transcript.links
            .iter()
            .find(|(range, _)| range.contains(&byte))
            .map(|(_, location)| *location)
    });
    if hovered.is_some() {
        egui::Response::clone(&output.response)
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(locale.text("console-diagnostic-jump"));
    }
    (
        selected,
        hovered.filter(|_| output.response.clicked() && !selected),
    )
}
