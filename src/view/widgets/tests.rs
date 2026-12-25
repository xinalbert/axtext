use super::{
    CommandPalette, CommandPaletteEvent, CommandPaletteState, PaletteItem, StatusBarStyle,
    StatusItem, TabBar, TabBarEvent, TabBarStyle, TabItem,
};
use egui::{Context, Event, Id, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};

fn input(events: Vec<Event>) -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 500.0))),
        events,
        ..Default::default()
    }
}

fn run_frame(ctx: &Context, events: Vec<Event>, ui: impl FnMut(&mut egui::Ui)) {
    ctx.run_ui(input(events), ui).drop_without_applying_deltas();
}

fn key(key: Key) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

fn pointer(pos: Pos2, pressed: bool) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        },
    ]
}

#[test]
fn closing_an_inactive_tab_reports_its_stable_id() {
    let ctx = Context::default();
    let id = Id::unique("tabs");
    let tabs = [
        TabItem {
            id: 10,
            label: "First",
            dirty: false,
        },
        TabItem {
            id: 20,
            label: "Second",
            dirty: true,
        },
    ];
    let mut event = None;
    let mut frame = |events| {
        run_frame(&ctx, events, |ui| {
            event = TabBar::new(id)
                .show(ui, &tabs, Some(10), "New File")
                .or(event);
        });
        let close_id = id.with(("tab", 20_i32)).with("close");
        ctx.read_response(close_id)
            .expect("close button")
            .rect
            .center()
    };
    let close = frame(vec![]);
    frame(pointer(close, true));
    frame(pointer(close, false));
    assert_eq!(event, Some(TabBarEvent::Close(20)));
}

#[test]
fn new_tab_button_uses_a_centered_full_height_hit_area() {
    let ctx = Context::default();
    let id = Id::unique("new-tab-button");
    let tabs = [TabItem {
        id: 10,
        label: "First",
        dirty: true,
    }];
    let frame = |events| {
        let mut action = None;
        run_frame(&ctx, events, |ui| {
            action = TabBar::new(id).show(ui, &tabs, Some(10), "New File");
        });
        action
    };
    frame(vec![]);
    let new_id = id.with("new");
    let button = ctx.read_response(new_id).unwrap().interact_rect;
    let tab = ctx.read_response(id.with(("tab", 10_i32))).unwrap().rect;
    assert_eq!(button.y_range(), tab.y_range());
    assert!(button.left() >= tab.right());

    let top_edge = pos2(button.center().x, button.top() + 1.0);
    assert_eq!(frame(pointer(top_edge, true)), None);
    assert_eq!(frame(pointer(top_edge, false)), Some(TabBarEvent::New));

    ctx.memory_mut(|memory| memory.request_focus(new_id));
    assert_eq!(frame(vec![key(Key::Enter)]), Some(TabBarEvent::New));
}

#[test]
fn tab_drag_only_detaches_on_release_outside_the_bar() {
    let ctx = Context::default();
    let id = Id::unique("detach-tabs");
    let tabs = [
        TabItem {
            id: 10,
            label: "First",
            dirty: false,
        },
        TabItem {
            id: 20,
            label: "Second",
            dirty: true,
        },
    ];
    let bounds = Rect::from_min_max(Pos2::ZERO, pos2(800.0, 55.0));
    let frame = |events| {
        let mut action = None;
        run_frame(&ctx, events, |ui| {
            action = TabBar::new(id)
                .detach_outside(bounds)
                .show(ui, &tabs, Some(10), "New File")
                .or(action);
        });
        action
    };
    frame(vec![]);
    let body = ctx
        .read_response(id.with(("tab", 20_i32)))
        .unwrap()
        .rect
        .center();
    let outside = body + vec2(0.0, 100.0);
    assert_eq!(frame(pointer(body, true)), None);
    assert_eq!(frame(vec![Event::PointerMoved(outside)]), None);
    assert_eq!(
        frame(pointer(outside, false)),
        Some(TabBarEvent::Detach(20))
    );
    assert_eq!(frame(pointer(body, true)), None);
    assert_eq!(frame(vec![Event::PointerMoved(outside)]), None);
    assert_eq!(frame(pointer(body, false)), None);
    assert_eq!(frame(pointer(body, true)), None);
    assert_eq!(frame(pointer(body, false)), Some(TabBarEvent::Select(20)));
}

#[test]
fn connected_tabs_keep_selection_and_outline_keyboard_focus() {
    use egui::{Color32, epaint::Shape};

    let ctx = Context::default();
    let id = Id::unique("connected-tabs");
    let active_fill = Color32::from_rgb(16, 108, 224);
    let focus_border = Color32::from_rgb(213, 121, 18);
    let tabs = [
        TabItem {
            id: 10,
            label: "First",
            dirty: false,
        },
        TabItem {
            id: 20,
            label: "Second",
            dirty: false,
        },
    ];
    let draw = |events| {
        let output = ctx.run_ui(input(events), |ui| {
            let mut style = TabBarStyle::from_ui(ui);
            style.active_fill = active_fill;
            style.hover_border = focus_border;
            TabBar::new(id)
                .style(style)
                .show(ui, &tabs, Some(10), "New File");
        });
        let mut active_rects = 0;
        let mut focus_rects = 0;
        for shape in &output.shapes {
            if let Shape::Rect(rect) = &shape.shape {
                active_rects += usize::from(rect.fill == active_fill);
                focus_rects +=
                    usize::from(rect.stroke.color == focus_border && rect.stroke.width > 0.0);
            }
        }
        output.drop_without_applying_deltas();
        (active_rects, focus_rects)
    };
    assert_eq!(draw(vec![]), (1, 0));

    let inactive = id.with(("tab", 20_i32));
    let position = ctx.read_response(inactive).unwrap().rect.center();
    assert_eq!(draw(vec![Event::PointerMoved(position)]), (1, 0));

    ctx.memory_mut(|memory| memory.request_focus(inactive));
    assert_eq!(draw(vec![]), (1, 1));
}

fn run_palettes(
    ctx: &Context,
    events: Vec<Event>,
    first_state: &mut CommandPaletteState,
    second_state: &mut CommandPaletteState,
) -> (
    Option<CommandPaletteEvent<usize>>,
    Option<CommandPaletteEvent<usize>>,
) {
    let mut actions = (None, None);
    run_frame(ctx, events, |_| {
        let first = CommandPalette::new(Id::unique("first_palette"));
        let second = CommandPalette::new(Id::unique("second_palette")).top_offset(270.0);
        actions.0 = first
            .show(ctx, first_state, |query| {
                ["Open", "Save"]
                    .into_iter()
                    .enumerate()
                    .filter(|(_, label)| label.contains(query))
                    .map(|(id, label)| PaletteItem {
                        id,
                        label,
                        title: None,
                        detail: "",
                    })
                    .collect()
            })
            .inner
            .or(actions.0);
        actions.1 = second
            .show(ctx, second_state, |_| {
                vec![PaletteItem {
                    id: 42,
                    label: "Second palette",
                    title: None,
                    detail: "",
                }]
            })
            .inner
            .or(actions.1);
    });
    actions
}

#[test]
fn palette_uses_fresh_results_and_only_the_focused_instance_submits() {
    let ctx = Context::default();
    let mut first = CommandPaletteState::default();
    let mut second = CommandPaletteState::default();
    first.request_focus();
    run_palettes(&ctx, vec![], &mut first, &mut second);
    let actions = run_palettes(
        &ctx,
        vec![Event::Text("Sav".into()), key(Key::Enter)],
        &mut first,
        &mut second,
    );
    assert_eq!(first.query(), "Sav");
    assert_eq!(second.query(), "");
    assert_eq!(actions, (Some(CommandPaletteEvent::Submit(Some(1))), None));
}

#[test]
fn palette_pages_keeps_the_selected_id_after_reordering_and_dismisses() {
    let ctx = Context::default();
    let mut state = CommandPaletteState::default();
    let id = Id::unique("page_palette");
    state.request_focus();
    let mut frame = |events, reordered| {
        let mut action = None;
        run_frame(&ctx, events, |_| {
            action = CommandPalette::new(id)
                .visible_rows(4)
                .show(&ctx, &mut state, |_| {
                    (0..30)
                        .map(|position| PaletteItem {
                            id: if reordered {
                                (position + 1) % 30
                            } else {
                                position
                            },
                            label: "Result",
                            title: None,
                            detail: "",
                        })
                        .collect()
                })
                .inner
                .or(action);
        });
        action
    };
    assert_eq!(frame(vec![], false), None);
    assert_eq!(
        frame(vec![key(Key::PageDown), key(Key::ArrowDown)], false),
        None
    );
    assert_eq!(
        frame(vec![key(Key::Enter)], true),
        Some(CommandPaletteEvent::Submit(Some(5)))
    );
    assert_eq!(
        frame(vec![key(Key::Escape)], true),
        Some(CommandPaletteEvent::Dismiss)
    );
}

#[test]
fn palette_stacked_details_fit_and_share_the_result_hit_area() {
    let ctx = Context::default();
    let id = Id::unique("description_palette");
    let mut state = CommandPaletteState::default();
    state.request_focus();
    let detail = "A long plugin description that should fit on one line in a narrow palette.";
    let mut draw = |events| {
        let mut action = None;
        let output = ctx.run_ui(input(events), |_| {
            action = CommandPalette::new(id)
                .width(300.0)
                .stacked_detail(true)
                .show(&ctx, &mut state, |_| {
                    vec![
                        PaletteItem {
                            id: 7,
                            label: "first",
                            title: Some("First plugin"),
                            detail,
                        },
                        PaletteItem {
                            id: 8,
                            label: "second_plugin",
                            title: None,
                            detail: "Another description",
                        },
                    ]
                })
                .inner
                .or(action);
        });
        (action, output)
    };
    draw(vec![]).1.drop_without_applying_deltas();
    let (_, output) = draw(vec![]);
    let text = |expected| {
        output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == expected => {
                    assert!(shape.clip_rect.contains_rect(text.visual_bounding_rect()));
                    Some(text)
                }
                _ => None,
            })
            .unwrap()
    };
    let first = text("first  ·  First plugin");
    let description = text(detail);
    let second = text("second_plugin");
    let bounds = description.visual_bounding_rect();
    assert!(description.galley.elided);
    assert!(first.visual_bounding_rect().bottom() < bounds.top());
    assert!(bounds.bottom() + 4.0 < second.visual_bounding_rect().top());
    assert_eq!(first.pos.x, description.pos.x);
    assert_eq!(first.pos.x, second.pos.x);
    assert_eq!(second.pos.x, text("Another description").pos.x);
    assert_eq!(
        first.galley.job.sections[0].format.color,
        description.galley.job.sections[0].format.color
    );
    output.drop_without_applying_deltas();
    let pos = bounds.center();
    for (pressed, expected) in [
        (true, None),
        (false, Some(CommandPaletteEvent::Submit(Some(7)))),
    ] {
        let (action, output) = draw(pointer(pos, pressed));
        output.drop_without_applying_deltas();
        assert_eq!(action, expected);
    }
}

#[test]
fn status_items_only_emit_actions_for_buttons() {
    let ctx = Context::default();
    let frame = |events| {
        let mut action = None;
        run_frame(&ctx, events, |ui| {
            let style = StatusBarStyle {
                font: egui::TextStyle::Small.resolve(ui.style()),
                text: ui.visuals().text_color(),
                button_fill: ui.visuals().widgets.inactive.weak_bg_fill,
                item_height: ui.spacing().interact_size.y,
            };
            let (left, right) = egui::Sides::new().shrink_left().show(
                ui,
                |ui| style.show_item(ui, &StatusItem::text("Ready")),
                |ui| style.show_item(ui, &StatusItem::button("Go to line", 28)),
            );
            action = left.or(right).or(action);
        });
        action
    };
    assert_eq!(frame(vec![]), None);
    assert_eq!(frame(pointer(pos2(18.0, 15.0), true)), None);
    assert_eq!(frame(pointer(pos2(18.0, 15.0), false)), None);
    assert_eq!(frame(pointer(pos2(770.0, 15.0), true)), None);
    assert_eq!(frame(pointer(pos2(770.0, 15.0), false)), Some(28));
}
