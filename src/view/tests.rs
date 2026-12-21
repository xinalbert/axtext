use super::tabs::tab_bar;
use crate::cmd::Cmd;
use crate::prefs::Settings;
use crate::theme;
use crate::ui::{App, Tab};
use egui::{Event, Id, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2, ViewportCommand, ViewportId};

#[test]
fn word_wrap_menu_mark_follows_the_setting_after_clicking() {
    let ctx = egui::Context::default();
    let settings = Settings {
        interface_language: crate::i18n::Language::English,
        word_wrap: "off".into(),
        ..Settings::default()
    };
    let mut app = App::new(settings, &[], None, None);
    let frame = |app: &mut App, events, suffix: &str| {
        let output = ctx.run_ui(
            RawInput { events, ..RawInput::default() },
            |ui| { super::menu_items(app, ui, &ctx, false); },
        );
        let item = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text().ends_with(suffix) => Some((
                text.galley.text().to_string(),
                text.visual_bounding_rect().center(),
            )),
            _ => None,
        });
        output.drop_without_applying_deltas();
        item
    };
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let click = |app: &mut App, pos| {
        frame(app, vec![Event::PointerMoved(pos), button(pos, true)], "");
        frame(app, vec![button(pos, false)], "");
    };

    let (_, view) = frame(&mut app, vec![], "View").unwrap();
    click(&mut app, view);
    let (label, word_wrap) = frame(&mut app, vec![], "Word Wrap").unwrap();
    assert!(!label.starts_with('✓'));
    click(&mut app, word_wrap);
    assert!(app.settings.wrap_enabled());
    assert!(frame(&mut app, vec![], "Word Wrap").is_none());
    click(&mut app, view);
    let (label, _) = frame(&mut app, vec![], "Word Wrap").unwrap();
    assert!(label.starts_with('✓'));
}

struct TabFrame {
    window_drag: bool,
    rects: std::collections::HashMap<u64, Rect>,
}

fn tab_frame(app: &mut App, ctx: &egui::Context, events: Vec<Event>) -> TabFrame {
    let mut rects = std::collections::HashMap::new();
    let output = ctx.run_ui(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 500.0))),
            events,
            ..Default::default()
        },
        |ui| {
            tab_bar(app, ui, ctx);
            // Responses are current only inside the pass; outside it egui may
            // return the previous geometry after the widget buffers swap.
            rects = app
                .tabs
                .iter()
                .filter_map(|tab| {
                    let response =
                        ctx.read_response(Id::unique("axtext.tabs").with(("tab", tab.id)))?;
                    Some((tab.id, response.rect))
                })
                .collect();
        },
    );
    let starts_window_drag = output.viewport_output[&ViewportId::ROOT]
        .commands
        .contains(&ViewportCommand::StartDrag);
    output.drop_without_applying_deltas();
    TabFrame {
        window_drag: starts_window_drag,
        rects,
    }
}

fn drag_tab(app: &mut App, ctx: &egui::Context, start: Pos2, end: Pos2) {
    let button = |pos, pressed| Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    for events in [
        vec![Event::PointerMoved(start), button(start, true)],
        vec![Event::PointerMoved(end)],
        vec![button(end, false)],
    ] {
        assert!(!tab_frame(app, ctx, events).window_drag);
    }
}

#[test]
fn right_navigation_stays_stable_as_the_window_width_crosses_the_thresholds() {
    let ctx = egui::Context::default();
    let settings = Settings {
        git_enabled: false,
        side_bar_visible: false,
        hide_minimap: false,
        code_outline: false,
        ..Settings::default()
    };
    let mut app = App::new(settings, &[], None, None);
    let frame = |app: &mut App, pane_width| {
        ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(pane_width + theme::ACTIVITY_BAR_WIDTH, 500.0),
                )),
                ..Default::default()
            },
            |ui| {
                app.measure(&ctx);
                super::paint(app, ui);
            },
        )
        .drop_without_applying_deltas();
        app.reg.minimap.is_positive()
    };

    for (width, visible) in [
        (370.0, false),
        (384.0, true),
        (361.0, true),
        (375.0, true),
        (360.0, false),
        (361.0, false),
        (383.0, false),
        (384.0, true),
    ] {
        assert_eq!(frame(&mut app, width), visible, "pane width {width}");
    }
    app.settings.hide_minimap = true;
    assert!(!frame(&mut app, 500.0));
}

#[test]
fn editor_outlines_literal_selection_matches_until_the_selection_clears() {
    use crate::buffer::{Buffer, Pt, Region};
    use egui::epaint::Shape;
    use egui::Color32;

    let ctx = egui::Context::default();
    let settings = Settings::default();
    let mut app = App::new(settings.clone(), &[], None, None);
    app.tabs[0] = Tab::new(Buffer::from_text("中.+ | 中.+\n中x+ 中.+", &settings));
    let selection = Region::sel(Pt::default(), Pt::new(0, 3));
    app.tabs[0].buf.set_regions(vec![selection]);
    let palette = app.pal;
    let frame = |app: &mut App| {
        let output = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 500.0))),
                ..Default::default()
            },
            |ui| {
                app.measure(&ctx);
                super::paint(app, ui);
            },
        );
        let mut outlined = 0;
        let mut selected = 0;
        for shape in &output.shapes {
            if let Shape::Rect(rect) = &shape.shape {
                if rect.stroke.color == palette.selection_match_border {
                    assert_eq!(rect.fill, Color32::TRANSPARENT);
                    outlined += 1;
                }
                if rect.fill == palette.selection || rect.fill == palette.selection_inactive {
                    selected += 1;
                }
            }
        }
        output.drop_without_applying_deltas();
        (outlined, selected)
    };
    assert_eq!(frame(&mut app), (2, 1));
    assert_eq!(app.tabs[0].buf.regions(), [selection]);
    app.tabs[0].buf.set_single_caret(Pt::default());
    assert_eq!(frame(&mut app), (0, 0));
}

#[test]
fn editor_highlights_regex_line_endings_including_empty_lines() {
    use crate::buffer::Buffer;
    use crate::cmd::PanelKind;
    use egui::epaint::Shape;

    let ctx = egui::Context::default();
    let settings = Settings {
        show_line_endings: false,
        ..Settings::default()
    };
    let mut app = App::new(settings.clone(), &[], None, None);
    app.tabs[0] = Tab::new(Buffer::from_text("word\r\n\r\nlast", &settings));
    app.panel_open = true;
    app.panel = PanelKind::Find;
    app.find_regex = true;
    app.find_text = r"\n".into();
    app.run_find(&ctx);

    let output = ctx.run_ui(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 500.0))),
            ..Default::default()
        },
        |ui| {
            app.measure(&ctx);
            super::paint(&mut app, ui);
        },
    );
    let highlights: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            Shape::Rect(rect) if rect.fill == app.pal.find_match => {
                Some(rect.rect.intersect(shape.clip_rect))
            }
            _ => None,
        })
        .collect();
    output.drop_without_applying_deltas();
    let [line_end, empty_line_end] = highlights.as_slice() else {
        panic!("expected two visible newline highlights, got {highlights:?}");
    };
    assert!(line_end.is_positive() && empty_line_end.is_positive());
    assert!(line_end.left() > empty_line_end.left());
    assert!(line_end.top() < empty_line_end.top());
}

#[test]
fn find_and_replace_fields_align_when_the_editor_narrows() {
    use crate::cmd::PanelKind;
    use crate::i18n::Language;
    use crate::ui::{find_id, replace_id};

    for language in [Language::English, Language::SimplifiedChinese] {
        let ctx = egui::Context::default();
        let settings = Settings {
            interface_language: language,
            side_bar_visible: true,
            ..Settings::default()
        };
        let mut app = App::new(settings, &[], None, None);
        app.panel_open = true;
        app.panel = PanelKind::Replace;
        app.find_text = "needle".into();
        for width in [1000.0, 480.0, 320.0, 1000.0] {
            ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 500.0))),
                    ..Default::default()
                },
                |ui| {
                    app.measure(&ctx);
                    super::paint(&mut app, ui);
                    let find = ctx.read_response(find_id()).unwrap().rect;
                    let replace = ctx.read_response(replace_id()).unwrap().rect;
                    assert_eq!(find.x_range(), replace.x_range(), "{language:?} at {width}");
                    assert!(find.bottom() < replace.top());
                    assert!(app.reg.panel.contains_rect(find));
                    assert!(app.reg.panel.contains_rect(replace));
                    assert!(
                        app.reg.panel.right() <= width + 0.1,
                        "{language:?} at {width}, panel: {:?}",
                        app.reg.panel
                    );
                },
            )
            .drop_without_applying_deltas();
        }
    }
}

#[test]
fn held_tab_previews_order_and_scrolls_before_release() {
    let ctx = egui::Context::default();
    let mut app = App::new(Settings::default(), &[], None, None);
    app.tabs = (0..30).map(|_| Tab::new(crate::buffer::Buffer::untitled(&app.settings))).collect();
    app.cur = 0;
    let first = app.tabs[0].id;
    let second = app.tabs[1].id;
    let start = tab_frame(&mut app, &ctx, vec![]).rects[&first].center();
    let button = |pos, pressed| Event::PointerButton {
        pos, pressed, button: PointerButton::Primary, modifiers: Modifiers::NONE,
    };
    tab_frame(&mut app, &ctx, vec![Event::PointerMoved(start), button(start, true)]);
    let edge = Pos2::new(app.reg.tabs.right() - 40.0, start.y);
    let preview = tab_frame(&mut app, &ctx, vec![Event::PointerMoved(edge)]);
    assert!(preview.rects[&first].left() > preview.rects[&second].left());
    let mut held = tab_frame(&mut app, &ctx, vec![]);
    for _ in 0..15 {
        held = tab_frame(&mut app, &ctx, vec![]);
    }
    assert!(held.rects[&second].left() < preview.rects[&second].left());
    assert_eq!(app.tabs[0].id, first);
    let drop = tab_frame(&mut app, &ctx, vec![button(edge, false)]);
    let target = drop.rects.values().filter(|r| r.left() < drop.rects[&first].left()).count();
    assert!(target > 1);
    assert_eq!(app.tabs[target].id, first);
}

#[test]
fn tab_drags_reorder_both_directions_and_preserve_the_original_buffer() {
    for zoom in [1.0, 2.0] {
        let ctx = egui::Context::default();
        ctx.set_zoom_factor(zoom);
        let settings = Settings::default();
        let mut app = App::new(settings, &[], None, None);
        app.pal.apply(&ctx);
        app.tabs = (0..3)
            .map(|_| Tab::new(crate::buffer::Buffer::untitled(&app.settings)))
            .collect();
        app.cur = 0;
        app.tabs[0].buf.insert("unsaved", 0.0);
        let ids: Vec<_> = app.tabs.iter().map(|tab| tab.id).collect();
        let frame = tab_frame(&mut app, &ctx, vec![]);
        let source = frame.rects[&ids[0]];
        assert_eq!(source.top(), app.reg.tabs.top());
        assert_eq!(source.bottom(), app.reg.tabs.bottom());
        let destination = frame.rects[&ids[2]];
        let start = source.center();
        let end = Pos2::new(destination.right() - 1.0, destination.center().y);
        drag_tab(&mut app, &ctx, start, end);
        assert_eq!(
            app.tabs.iter().map(|tab| tab.id).collect::<Vec<_>>(),
            [ids[1], ids[2], ids[0]]
        );
        assert_eq!(app.tabs[app.cur].id, ids[0]);
        assert_eq!(app.tabs[app.cur].buf.line_text(0), "unsaved");

        let frame = tab_frame(&mut app, &ctx, vec![]);
        let start = frame.rects[&ids[0]].center();
        let destination = frame.rects[&ids[1]];
        let end = Pos2::new(destination.left() + 1.0, destination.center().y);
        drag_tab(&mut app, &ctx, start, end);
        assert_eq!(app.tabs.iter().map(|tab| tab.id).collect::<Vec<_>>(), ids);
        app.run(Cmd::Undo, &ctx);
        assert!(app.tabs[0].buf.is_empty_file());
    }
}

#[test]
fn scrolled_tabs_reorder_using_screen_coordinates() {
    for zoom in [1.0, 2.0] {
        let ctx = egui::Context::default();
        ctx.set_zoom_factor(zoom);
        let mut app = App::new(Settings::default(), &[], None, None);
        app.pal.apply(&ctx);
        ctx.global_style_mut(|style| {
            style.scroll_animation = egui::style::ScrollAnimation::none()
        });
        #[cfg(target_os = "macos")]
        {
            app.traffic_lights_width = 72.0;
        }
        app.tabs = (0..20)
            .map(|_| Tab::new(crate::buffer::Buffer::untitled(&app.settings)))
            .collect();
        let ids: Vec<_> = app.tabs.iter().map(|tab| tab.id).collect();
        tab_frame(&mut app, &ctx, vec![]);
        app.cur = 19;
        // Allow the active-tab scroll request and its resulting geometry to settle.
        for _ in 0..10 {
            tab_frame(&mut app, &ctx, vec![]);
        }
        let frame = tab_frame(&mut app, &ctx, vec![]);
        assert!(frame.rects[&ids[0]].right() < app.reg.tabs.left());
        let source = frame.rects[&ids[19]];
        let destination = frame.rects[&ids[18]];
        assert!(app.reg.tabs.contains(source.center()));
        assert!(app.reg.tabs.contains(destination.center()));
        drag_tab(&mut app, &ctx, source.center(), destination.left_center());
        assert_eq!(app.tabs[18].id, ids[19]);
        assert_eq!(app.tabs[19].id, ids[18]);
        assert_eq!(app.tabs[app.cur].id, ids[19]);
    }
}

#[test]
fn overflowing_tabs_scroll_in_both_directions_with_wheel_or_trackpad() {
    use egui::{MouseWheelSource, MouseWheelUnit, TouchPhase};
    for zoom in [1.0, 2.0] {
        for (unit, delta, source) in [
            (
                MouseWheelUnit::Line,
                Vec2::new(0.0, -6.0),
                MouseWheelSource::Wheel,
            ),
            (
                MouseWheelUnit::Line,
                Vec2::new(0.0, -6.0),
                MouseWheelSource::Unknown,
            ),
            (
                MouseWheelUnit::Point,
                Vec2::new(-160.0, 0.0),
                MouseWheelSource::Trackpad,
            ),
        ] {
            let ctx = egui::Context::default();
            ctx.set_zoom_factor(zoom);
            let mut app = App::new(Settings::default(), &[], None, None);
            app.pal.apply(&ctx);
            app.tabs = (0..20)
                .map(|_| Tab::new(crate::buffer::Buffer::untitled(&app.settings)))
                .collect();
            let ids: Vec<_> = app.tabs.iter().map(|tab| tab.id).collect();
            let initial = tab_frame(&mut app, &ctx, vec![]).rects[&ids[0]];
            let wheel = |delta| Event::MouseWheel {
                unit,
                delta,
                source,
                phase: TouchPhase::Move,
                modifiers: Modifiers::NONE,
            };
            let settle = |app: &mut App| {
                tab_frame(
                    app,
                    &ctx,
                    vec![Event::MouseWheel {
                        unit,
                        delta: Vec2::ZERO,
                        source,
                        phase: TouchPhase::End,
                        modifiers: Modifiers::NONE,
                    }],
                );
                // Include smoothing and the trackpad's edge bounce before measuring.
                for _ in 0..60 {
                    tab_frame(app, &ctx, vec![]);
                }
                tab_frame(app, &ctx, vec![]).rects[&ids[0]]
            };
            tab_frame(
                &mut app,
                &ctx,
                vec![Event::PointerMoved(initial.center()), wheel(delta)],
            );
            let scrolled = settle(&mut app);
            assert!(
                scrolled.left() < initial.left() - 10.0,
                "{zoom} {source:?}: wheel must reveal later tabs"
            );
            tab_frame(&mut app, &ctx, vec![wheel(-delta)]);
            let returned = settle(&mut app);
            assert!(
                returned.left() > scrolled.left() + 10.0,
                "{zoom} {source:?}: reverse wheel must reveal earlier tabs"
            );
            tab_frame(
                &mut app,
                &ctx,
                vec![Event::PointerMoved(Pos2::new(500.0, 200.0)), wheel(delta)],
            );
            let outside = settle(&mut app);
            assert!(
                (outside.left() - returned.left()).abs() < 0.1,
                "{zoom} {source:?}: returned={returned:?} outside={outside:?}"
            );
            assert_eq!(app.tabs.iter().map(|tab| tab.id).collect::<Vec<_>>(), ids);
            assert_eq!(app.cur, 0);
            assert!(!ctx.global_style().always_scroll_the_only_direction);
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn crowded_tab_bar_reserves_window_drag_space_away_from_tabs() {
    for zoom in [1.0, 2.0] {
        let ctx = egui::Context::default();
        ctx.set_zoom_factor(zoom);
        let settings = Settings::default();
        let mut app = App::new(settings, &[], None, None);
        app.pal.apply(&ctx);
        app.traffic_lights_width = 72.0;
        for _ in 0..20 {
            app.run(Cmd::New, &ctx);
        }
        app.cur = 0;
        let first_tab = app.tabs[0].id;
        let mut frame = |events| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(320.0, 240.0))),
                events,
                ..Default::default()
            };
            let output = ctx.run_ui(input, |ui| tab_bar(&mut app, ui, &ctx));
            let starts_drag = output.viewport_output[&ViewportId::ROOT]
                .commands
                .contains(&ViewportCommand::StartDrag);
            output.drop_without_applying_deltas();
            starts_drag
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };

        // Zoom changes can begin with a sizing pass; read settled hit regions.
        for _ in 0..3 {
            frame(vec![]);
        }
        let drag = ctx
            .read_response(Id::unique("axtext.title_drag"))
            .unwrap()
            .interact_rect;
        assert!(drag.width() >= theme::TITLE_DRAG_WIDTH);
        let leading = ctx
            .read_response(Id::unique("axtext.leading_title_drag"))
            .unwrap()
            .interact_rect;
        assert_eq!(leading.width(), theme::TITLE_LEADING_DRAG_WIDTH);
        assert!(leading.left() >= 72.0 / zoom);
        let tab = ctx
            .read_response(Id::unique("axtext.tabs").with(("tab", first_tab)))
            .unwrap()
            .interact_rect;
        assert!(tab.is_positive() && tab.right() <= drag.left());
        assert!(leading.right() <= tab.left());
        let tab_center = tab.center();
        let drag_center = drag.center();
        assert!(!frame(vec![
            Event::PointerMoved(tab_center),
            button(tab_center, true),
        ]));
        assert!(!frame(vec![Event::PointerMoved(drag_center)]));
        assert!(!frame(vec![button(drag_center, false)]));
        assert!(
            frame(vec![button(drag_center, true)]),
            "zoom={zoom} right={drag:?} leading={leading:?} tab={tab:?}"
        );
        frame(vec![button(drag_center, false)]);
        // Crossing into the leading gap keeps ownership with the dragged tab.
        frame(vec![
            Event::PointerMoved(tab_center),
            button(tab_center, true),
        ]);
        assert!(!frame(vec![Event::PointerMoved(leading.center())]));
        assert!(!frame(vec![button(leading.center(), false)]));
        assert!(frame(vec![button(leading.center(), true)]));
        frame(vec![button(leading.center(), false)]);
    }
}
