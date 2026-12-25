use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align2, Area, AtomExt, Button, Color32, Context, Direction, Event, EventFilter, FocusDirection,
    FontId, Frame, Id, IdSalt, InnerResponse, Key, Margin, Order, Pos2, RichText, ScrollArea,
    Sense, Stroke, TextEdit, TextStyle, TextWrapMode, Vec2, WidgetAtom, WidgetText,
};
use std::fmt::Debug;
use std::hash::Hash;

/// One ordered result. Its ID belongs to the calling application.
pub struct PaletteItem<'a, T> {
    pub id: T,
    pub label: &'a str,
    pub title: Option<&'a str>,
    pub detail: &'a str,
}

const STACKED_LINE_GAP: f32 = 2.0;
const STACKED_ROW_PADDING: Margin = Margin::symmetric(10, 5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandPaletteEvent<T> {
    /// Enter submits even with an empty result list, so the host can interpret raw input.
    Submit(Option<T>),
    Dismiss,
}

/// Per-opening query, selection and scrolling state.
#[derive(Default, Debug)]
pub struct CommandPaletteState {
    query: String,
    selected: usize,
    selected_id: Option<IdSalt>,
    scroll_offset: Option<f32>,
    focus_requested: bool,
}

impl CommandPaletteState {
    /// Focus the query on the next interactive frame. Call this when opening.
    pub fn request_focus(&mut self) {
        self.focus_requested = true;
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    fn reset_selection(&mut self) {
        self.selected = 0;
        self.selected_id = None;
        self.scroll_offset = None;
    }

    fn navigate<T: Copy + Hash + Debug>(
        &mut self,
        keys: Vec<Navigation>,
        items: &[PaletteItem<'_, T>],
        page_rows: usize,
    ) -> Option<CommandPaletteEvent<T>> {
        let count = items.len();
        if let Some(id) = self.selected_id.filter(|&id| {
            items
                .get(self.selected)
                .is_none_or(|item| IdSalt::new(item.id) != id)
        }) {
            self.selected = items
                .iter()
                .position(|item| IdSalt::new(item.id) == id)
                .unwrap_or(self.selected);
        }
        self.selected = self.selected.min(count.saturating_sub(1));

        let mut action = None;
        for key in keys {
            let step = match key {
                Navigation::Move(step) => step,
                Navigation::Page(direction) => direction * page_rows as isize,
                Navigation::Submit => {
                    action = Some(CommandPaletteEvent::Submit(
                        items.get(self.selected).map(|item| item.id),
                    ));
                    break;
                }
                Navigation::Dismiss => {
                    action = Some(CommandPaletteEvent::Dismiss);
                    break;
                }
            };
            if count > 0 {
                self.selected = (self.selected as isize + step).rem_euclid(count as isize) as usize;
            }
        }
        self.selected_id = items.get(self.selected).map(|item| IdSalt::new(item.id));
        action
    }
}

/// Colors and fonts for the floating picker.
pub struct CommandPaletteStyle {
    pub fill: Color32,
    pub border: Stroke,
    pub accent: Color32,
    pub text: Color32,
    pub muted_text: Color32,
    pub selection_fill: Color32,
    pub hover_fill: Color32,
    pub font: FontId,
    pub detail_font: FontId,
}

impl CommandPaletteStyle {
    /// Derive the style from the current egui theme.
    pub fn from_context(ctx: &Context) -> Self {
        let style = ctx.global_style();
        let visuals = &style.visuals;
        Self {
            fill: visuals.panel_fill,
            border: visuals.window_stroke,
            accent: visuals.hyperlink_color,
            text: visuals.text_color(),
            muted_text: visuals.weak_text_color(),
            selection_fill: visuals.selection.bg_fill,
            hover_fill: visuals.widgets.hovered.weak_bg_fill,
            font: TextStyle::Body.resolve(&style),
            detail_font: TextStyle::Small.resolve(&style),
        }
    }

    fn title_font(&self) -> FontId {
        FontId::new(self.font.size, self.detail_font.family.clone())
    }

    fn show_result<T: Copy + Hash + Debug>(
        &self,
        ui: &mut egui::Ui,
        item: &PaletteItem<'_, T>,
        selected: bool,
        height: f32,
        stacked_detail: bool,
    ) -> egui::Response {
        ui.push_id(item.id, |ui| {
            let size = Vec2::new(ui.available_width(), height);
            let rect = egui::Rect::from_min_size(ui.cursor().min, size);
            let fill = if selected {
                self.selection_fill
            } else if ui.rect_contains_pointer(rect) {
                self.hover_fill
            } else {
                Color32::TRANSPARENT
            };
            if stacked_detail {
                let width = (size.x - STACKED_ROW_PADDING.sum().x).max(0.0);
                let mut heading =
                    LayoutJob::simple(item.label.to_owned(), self.font.clone(), self.text, width);
                if let Some(title) = item.title {
                    let format = TextFormat::simple(self.title_font(), self.text);
                    heading.append("  ·  ", 0.0, format.clone());
                    heading.append(title, 0.0, format);
                }
                heading.wrap.max_rows = 1;
                let heading = ui.fonts_mut(|fonts| fonts.layout_job(heading));
                let detail = WidgetText::from(
                    RichText::new(item.detail)
                        .font(self.detail_font.clone())
                        .color(if selected { self.text } else { self.muted_text }),
                )
                .into_galley(
                    ui,
                    Some(TextWrapMode::Truncate),
                    width,
                    TextStyle::Body,
                );
                let heading_elided = heading.elided;
                let detail_elided = detail.elided;
                let frame = Frame::new()
                    .inner_margin(STACKED_ROW_PADDING)
                    .corner_radius(5)
                    .fill(fill);
                let response = ui.add(
                    WidgetAtom::new((
                        heading.clone().atom_align(Align2::LEFT_CENTER),
                        detail.atom_align(Align2::LEFT_CENTER),
                    ))
                    .direction(Direction::TopDown)
                    .align2(Align2::LEFT_CENTER)
                    .gap(STACKED_LINE_GAP)
                    .min_size(size)
                    .frame(frame)
                    .sense(Sense::click()),
                );
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::accesskit::Role::Button,
                        ui.is_enabled(),
                        selected,
                        heading.text(),
                    )
                });
                if selected {
                    let rect = response.rect;
                    ui.painter().line_segment(
                        [
                            Pos2::new(rect.left() + 2.0, rect.top() + 6.0),
                            Pos2::new(rect.left() + 2.0, rect.bottom() - 6.0),
                        ],
                        Stroke::new(2.0, self.accent),
                    );
                }
                if heading_elided {
                    response.on_hover_text(format!("{}\n{}", heading.text(), item.detail))
                } else if detail_elided {
                    response.on_hover_text(item.detail)
                } else {
                    response
                }
            } else {
                let color = if selected { self.text } else { self.muted_text };
                let label = RichText::new(item.label)
                    .font(self.font.clone())
                    .color(color);
                let detail = RichText::new(item.detail)
                    .font(self.detail_font.clone())
                    .color(color);
                let button = Button::new(label).right_text(detail).truncate();
                ui.add_sized(
                    size,
                    button.stroke(Stroke::NONE).fill(fill).selected(selected),
                )
            }
        })
        .inner
    }
}

/// A foreground search field with a scrollable, keyboard-operable result list.
pub struct CommandPalette<'a> {
    id: Id,
    prompt: &'a str,
    hint: &'a str,
    empty: &'a str,
    stacked_detail: bool,
    width: f32,
    top_offset: f32,
    visible_rows: usize,
    style: Option<CommandPaletteStyle>,
}

impl<'a> CommandPalette<'a> {
    /// Give each palette instance a distinct egui ID.
    pub fn new(id: Id) -> Self {
        Self {
            id,
            prompt: "Search",
            hint: "",
            empty: "",
            stacked_detail: false,
            width: 560.0,
            top_offset: 32.0,
            visible_rows: 12,
            style: None,
        }
    }

    /// Stable focus ID for hosts that route keyboard input.
    pub fn input_id(&self) -> Id {
        self.id.with("query")
    }

    pub fn prompt(mut self, prompt: &'a str) -> Self {
        self.prompt = prompt;
        self
    }

    pub fn hint(mut self, hint: &'a str) -> Self {
        self.hint = hint;
        self
    }

    pub fn empty_message(mut self, empty: &'a str) -> Self {
        self.empty = empty;
        self
    }

    pub fn stacked_detail(mut self, stacked: bool) -> Self {
        self.stacked_detail = stacked;
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// Vertical offset from the top of the viewport, in egui points.
    pub fn top_offset(mut self, top_offset: f32) -> Self {
        self.top_offset = top_offset;
        self
    }

    pub fn visible_rows(mut self, rows: usize) -> Self {
        self.visible_rows = rows.max(1);
        self
    }

    pub fn style(mut self, style: CommandPaletteStyle) -> Self {
        self.style = Some(style);
        self
    }

    /// Ask for ordered results after processing this frame's query edits.
    ///
    /// The result list can change per frame. The closure runs once per call to
    /// `show`, so callers may cache rankings by query when sorting large inputs.
    pub fn show<'item, T: Copy + Hash + Debug>(
        self,
        ctx: &Context,
        state: &mut CommandPaletteState,
        results: impl FnOnce(&str) -> Vec<PaletteItem<'item, T>>,
    ) -> InnerResponse<Option<CommandPaletteEvent<T>>> {
        let input_id = self.input_id();
        let style = self
            .style
            .unwrap_or_else(|| CommandPaletteStyle::from_context(ctx));
        let frame = Frame::new()
            .fill(style.fill)
            .stroke(style.border)
            .inner_margin(Margin::symmetric(8, 6));
        let screen = ctx.content_rect();
        let width = self.width.min(screen.width() - 16.0).max(0.0);
        let top = screen.top()
            + self
                .top_offset
                .clamp(0.0, (screen.height() - 100.0).max(0.0));
        let pos = Pos2::new(screen.center().x - width / 2.0, top);
        Area::new(self.id)
            .order(Order::Foreground)
            .fixed_pos(pos)
            .fade_in(false)
            .default_width(width)
            .show(ctx, |ui| {
                frame
                    .show(ui, |ui| {
                        ui.set_width((width - frame.total_margin().sum().x).max(0.0));
                        let input_font = if self.stacked_detail {
                            let spacing = ui.spacing_mut();
                            spacing.item_spacing.y = 3.0;
                            spacing.scroll.floating = false;
                            spacing.scroll.bar_width = 5.0;
                            style.title_font()
                        } else {
                            style.font.clone()
                        };
                        if state.focus_requested {
                            ctx.memory_mut(|memory| {
                                if !memory.has_focus(input_id) {
                                    memory.request_focus(input_id);
                                }
                            });
                            state.focus_requested = ui.is_sizing_pass();
                        }
                        let keys = if !ui.is_sizing_pass()
                            && ctx.memory(|memory| memory.has_focus(input_id))
                        {
                            let keys = take_navigation_keys(ctx);
                            if !keys.is_empty() {
                                ctx.memory_mut(|memory| memory.move_focus(FocusDirection::None));
                            }
                            keys
                        } else {
                            Vec::new()
                        };
                        let query = ui
                            .horizontal(|ui| {
                                if !self.prompt.is_empty() {
                                    ui.label(
                                        RichText::new(self.prompt)
                                            .font(style.font.clone())
                                            .color(style.accent),
                                    );
                                }
                                ui.add(
                                    TextEdit::singleline(&mut state.query)
                                        .id(input_id)
                                        .font(input_font)
                                        .hint_text(self.hint.to_owned())
                                        .desired_width(ui.available_width().max(0.0))
                                        .return_key(None)
                                        .event_filter(EventFilter {
                                            tab: true,
                                            horizontal_arrows: true,
                                            vertical_arrows: true,
                                            escape: true,
                                        }),
                                )
                            })
                            .inner;
                        if query.changed() {
                            state.reset_selection();
                        }

                        let items = results(&state.query);
                        let row_height = if self.stacked_detail {
                            let text_height = ui.fonts_mut(|fonts| {
                                fonts
                                    .row_height(&style.font)
                                    .max(fonts.row_height(&style.title_font()))
                                    + fonts.row_height(&style.detail_font)
                            });
                            (text_height + STACKED_ROW_PADDING.sum().y + STACKED_LINE_GAP).ceil()
                        } else {
                            22.0
                        };
                        let stride = row_height + ui.spacing().item_spacing.y;
                        let available_height =
                            (screen.bottom() - ui.cursor().min.y - 22.0).max(row_height);
                        let page_rows = self
                            .visible_rows
                            .min((available_height / stride).floor().max(1.0) as usize);
                        let previous_selection = state.selected;
                        let action = state.navigate(keys, &items, page_rows);

                        ui.separator();
                        if items.is_empty() && !self.empty.is_empty() {
                            ui.label(RichText::new(self.empty).color(style.muted_text));
                            return action;
                        }
                        let view_height = page_rows as f32 * stride - ui.spacing().item_spacing.y;
                        let mut list = ScrollArea::vertical()
                            .id_salt(self.id.with("results"))
                            .max_height(view_height)
                            // Let the list grow back after the enclosing area shrinks to fit a short query.
                            .min_scrolled_height(view_height);
                        if state.scroll_offset.is_none() || previous_selection != state.selected {
                            let lower =
                                ((state.selected as f32 + 1.0) * stride - view_height).max(0.0);
                            let upper = state.selected as f32 * stride;
                            let offset = state
                                .scroll_offset
                                .unwrap_or(0.0)
                                .clamp(lower.min(upper), upper);
                            list = list.vertical_scroll_offset(offset);
                        }
                        let list = list.show_rows(ui, row_height, items.len(), |ui, visible| {
                            let mut clicked = None;
                            for index in visible {
                                let item = &items[index];
                                let selected = index == state.selected;
                                if style
                                    .show_result(
                                        ui,
                                        item,
                                        selected,
                                        row_height,
                                        self.stacked_detail,
                                    )
                                    .clicked()
                                {
                                    clicked = Some(CommandPaletteEvent::Submit(Some(item.id)));
                                }
                            }
                            clicked
                        });
                        state.scroll_offset = Some(list.state.clamped_offset().y);
                        action.or(list.inner)
                    })
                    .inner
            })
    }
}

enum Navigation {
    Move(isize),
    Page(isize),
    Submit,
    Dismiss,
}

fn take_navigation_keys(ctx: &Context) -> Vec<Navigation> {
    ctx.input_mut(|input| {
        let mut keys = Vec::new();
        input.events.retain(|event| {
            let Event::Key {
                key,
                modifiers,
                pressed: true,
                repeat,
                ..
            } = event
            else {
                return true;
            };
            let nav = match key {
                Key::Tab if modifiers.shift_only() => Navigation::Move(-1),
                _ if modifiers.any() => return true,
                Key::ArrowUp => Navigation::Move(-1),
                Key::ArrowDown | Key::Tab => Navigation::Move(1),
                Key::PageUp => Navigation::Page(-1),
                Key::PageDown => Navigation::Page(1),
                Key::Enter if !repeat => Navigation::Submit,
                Key::Escape if !repeat => Navigation::Dismiss,
                _ => return true,
            };
            keys.push(nav);
            false
        });
        keys
    })
}
