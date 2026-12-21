use super::*;
use crate::buffer::{Buffer, Region};
use crate::cmd::Cmd;
use crate::prefs::Settings;
use crate::ui::{Tab, TEXT_PAD};
use egui::{Event, Key, RawInput, Rect};

fn frame(app: &mut App, ctx: &Context, events: Vec<Event>) {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 700.0))),
        time: Some(app.time + 0.02),
        events,
        ..Default::default()
    };
    ctx.run_ui(input, |ui| {
        if !app.started {
            app.measure(ctx);
            app.started = true;
        }
        app.process_input(ctx);
        crate::view::paint(app, ui);
    })
    .drop_without_applying_deltas();
}

fn editor(text: &str, wrap: usize) -> (App, Context) {
    let ctx = Context::default();
    crate::ui::install_fonts(&ctx, &Settings::default().font_face);
    // The headless Context does not install eframe's native system fallback.
    if cfg!(target_os = "macos") {
        let mut definitions = None;
        ctx.run_ui(RawInput::default(), |_| {
            definitions = Some(ctx.fonts(|fonts| fonts.definitions().clone()));
        })
        .drop_without_applying_deltas();
        let mut definitions = definitions.unwrap();
        let bytes = std::fs::read("/System/Library/Fonts/STHeiti Light.ttc").unwrap();
        definitions.font_data.insert(
            "column-test-cjk".into(),
            std::sync::Arc::new(egui::FontData::from_owned(bytes)),
        );
        definitions
            .families
            .get_mut(&egui::FontFamily::Monospace)
            .unwrap()
            .push("column-test-cjk".into());
        ctx.set_fonts(definitions);
    }
    let settings = Settings {
        git_enabled: false,
        word_wrap: if wrap > 0 { "true" } else { "false" }.into(),
        wrap_width: wrap,
        ..Settings::default()
    };
    let mut app = App::new(settings, &[], None, None);
    app.tabs[0] = Tab::new(Buffer::from_text(text, &app.settings));
    app.pal.apply(&ctx);
    frame(&mut app, &ctx, vec![]);
    app.focus_editor(&ctx);
    (app, ctx)
}

fn at(app: &App, point: Pt) -> Pos2 {
    let tab = &app.tabs[app.cur];
    let galley = tab.doc.galley(point.line).unwrap();
    let caret = paint::caret_rect(galley, tab.doc.galley_column(point.line, point.col), 0.0);
    let gutter = crate::view::gutter_width(app.glyph_w, tab.buf.lines().len());
    Pos2::new(
        app.reg.text.left()
            + gutter
            + TEXT_PAD
            + caret.left()
            + tab.doc.column_offset(point.line) as f32 * app.glyph_w
            - tab.buf.scroll_x,
        app.reg.text.top() + tab.doc.y_of(point.line) + caret.center().y - tab.buf.scroll_y,
    )
}

fn button(pos: Pos2, pressed: bool, modifiers: Modifiers) -> Event {
    Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers,
    }
}

fn key(key: Key) -> Event {
    Event::Key {
        key,
        pressed: true,
        physical_key: None,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

fn drag(app: &mut App, ctx: &Context, from: Pos2, to: Pos2, modifiers: Modifiers) {
    frame(
        app,
        ctx,
        vec![Event::PointerMoved(from), button(from, true, modifiers)],
    );
    frame(app, ctx, vec![Event::PointerMoved(to)]);
    frame(app, ctx, vec![button(to, false, Modifiers::NONE)]);
}

#[test]
fn alt_click_toggles_and_alt_drag_replaces_with_directional_columns() {
    let (mut app, ctx) = editor("abcdef\nabcdef\nabcdef", 0);
    let click = at(&app, Pt::new(0, 4));
    frame(
        &mut app,
        &ctx,
        vec![
            button(click, true, Modifiers::ALT),
            button(click, false, Modifiers::ALT),
        ],
    );
    assert_eq!(app.buf().unwrap().regions().len(), 2);
    frame(
        &mut app,
        &ctx,
        vec![
            button(click, true, Modifiers::ALT),
            button(click, false, Modifiers::ALT),
        ],
    );
    assert_eq!(
        app.buf().unwrap().regions(),
        &[Region::caret(Pt::new(0, 0))]
    );

    let from = at(&app, Pt::new(2, 4));
    let to = at(&app, Pt::new(0, 1));
    drag(&mut app, &ctx, from, to, Modifiers::ALT);
    assert_eq!(
        app.buf().unwrap().regions(),
        &(0..3)
            .map(|line| Region::sel(Pt::new(line, 4), Pt::new(line, 1)))
            .collect::<Vec<_>>()
    );
    assert!(!app.dragging);
    frame(&mut app, &ctx, vec![key(Key::Escape)]);
    assert_eq!(
        app.buf().unwrap().regions(),
        &[Region::caret(Pt::new(2, 1))]
    );
    frame(&mut app, &ctx, vec![Event::Text("X".into())]);
    assert_eq!(app.buf().unwrap().line_text(2), "aXbcdef");
}

#[test]
fn columns_keep_blank_space_x_and_map_tabs_short_lines_and_edit_history() {
    let source = "\talpha\nx\n123456";
    let (mut app, ctx) = editor(source, 0);
    let from = at(&app, Pt::new(2, 4));
    let to = at(&app, Pt::new(2, 6));
    let from = Pos2::new(from.x, at(&app, Pt::new(0, 1)).y);
    drag(&mut app, &ctx, from, to, Modifiers::ALT | Modifiers::SHIFT);
    assert_eq!(
        app.buf().unwrap().regions(),
        &[
            Region::sel(Pt::new(0, 1), Pt::new(0, 3)),
            Region::caret(Pt::new(1, 1)),
            Region::sel(Pt::new(2, 4), Pt::new(2, 6)),
        ]
    );
    assert_eq!(app.buf().unwrap().selection_text(), "al\n56");
    frame(&mut app, &ctx, vec![Event::Paste("A".into())]);
    assert_eq!(
        app.buf().unwrap().as_text(&app.settings),
        "\tApha\nxA\n1234A"
    );
    app.run(Cmd::Undo, &ctx);
    assert_eq!(app.buf().unwrap().as_text(&app.settings), source);
    app.run(Cmd::Redo, &ctx);
    assert_eq!(
        app.buf().unwrap().as_text(&app.settings),
        "\tApha\nxA\n1234A"
    );

    app.run(Cmd::Undo, &ctx);
    frame(&mut app, &ctx, vec![Event::Text("中".into())]);
    assert_eq!(
        app.buf().unwrap().as_text(&app.settings),
        "\t中pha\nx中\n1234中"
    );
    frame(&mut app, &ctx, vec![key(Key::Backspace)]);
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "\tpha\nx\n1234");

    // Start after the short line's end: its clamped caret must not become x.
    frame(&mut app, &ctx, vec![]);
    let mut from = at(&app, Pt::new(2, 2));
    from.y = at(&app, Pt::new(1, 1)).y;
    let to = at(&app, Pt::new(2, 4));
    drag(&mut app, &ctx, from, to, Modifiers::ALT);
    assert_eq!(
        app.buf().unwrap().regions(),
        &[
            Region::caret(Pt::new(1, 1)),
            Region::sel(Pt::new(2, 2), Pt::new(2, 4)),
        ]
    );
}

#[test]
fn unicode_columns_use_glyph_positions_and_never_split_graphemes() {
    let (mut app, ctx) = editor("甲乙丙丁\n甲乙丙丁\ne\u{301}👨‍👩‍👧‍👦Z\ne\u{301}👨‍👩‍👧‍👦Z", 0);
    let from = at(&app, Pt::new(0, 1));
    let to = at(&app, Pt::new(1, 3));
    drag(&mut app, &ctx, from, to, Modifiers::ALT);
    assert_eq!(app.buf().unwrap().selection_text(), "乙丙\n乙丙");
    frame(&mut app, &ctx, vec![Event::Text("好".into())]);
    assert_eq!(app.buf().unwrap().line_text(0), "甲好丁");
    assert_eq!(app.buf().unwrap().line_text(1), "甲好丁");
    let from = at(&app, Pt::new(2, 1)); // inside combining sequence
    let to = at(&app, Pt::new(3, 5)); // inside joined Emoji
    drag(&mut app, &ctx, from, to, Modifiers::ALT);
    for region in app.buf().unwrap().regions() {
        assert_eq!(
            region.anchor,
            app.buf().unwrap().snap_grapheme(region.anchor)
        );
        assert_eq!(region.head, app.buf().unwrap().snap_grapheme(region.head));
    }
}

#[test]
fn wrapped_screen_rows_are_independent_and_folded_lines_are_excluded() {
    let (mut app, ctx) = editor("aaaa bbbb cccc dddd eeee ffff\nnext", 10);
    let galley = app.tabs[0].doc.galley(0).unwrap();
    assert!(galley.rows.len() >= 3);
    let base = at(&app, Pt::new(0, 0));
    let from = Pos2::new(base.x + app.glyph_w, base.y);
    let to = Pos2::new(
        base.x + app.glyph_w * 3.0,
        app.reg.text.top() + galley.rows[2].rect().center().y,
    );
    drag(&mut app, &ctx, from, to, Modifiers::ALT);
    assert_eq!(app.buf().unwrap().regions().len(), 3);
    assert_eq!(app.buf().unwrap().selection_text(), "aa\ncc\nee");
    frame(&mut app, &ctx, vec![Event::Text("X".into())]);
    assert_eq!(
        app.buf().unwrap().line_text(0),
        "aXa bbbb cXc dddd eXe ffff"
    );

    let (mut app, ctx) = editor("fn main() {\n    hidden();\n}\nafter", 0);
    app.run(
        Cmd::SetSyntax(crate::grammars::Selection::Grammar("source.rust".into())),
        &ctx,
    );
    app.run(Cmd::FoldAt(0), &ctx);
    frame(&mut app, &ctx, vec![]);
    let from = at(&app, Pt::new(0, 1));
    let to = at(&app, Pt::new(3, 3));
    drag(&mut app, &ctx, from, to, Modifiers::ALT);
    assert_eq!(
        app.buf()
            .unwrap()
            .regions()
            .iter()
            .map(|r| r.head.line)
            .collect::<Vec<_>>(),
        vec![0, 3]
    );
}

#[test]
fn dragging_from_find_field_returns_keyboard_to_editor_and_stays_in_split_pane() {
    let (mut app, ctx) = editor("abcd\nabcd", 0);
    app.run(Cmd::Find, &ctx);
    frame(&mut app, &ctx, vec![]);
    assert!(!app.editor_has_input(&ctx));
    let from = at(&app, Pt::new(0, 1));
    let to = at(&app, Pt::new(1, 3));
    drag(&mut app, &ctx, from, to, Modifiers::ALT);
    assert!(app.editor_has_input(&ctx));
    frame(&mut app, &ctx, vec![Event::Text("X".into())]);
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "aXd\naXd");
    assert_eq!(app.find_text, "");
    app.run(Cmd::HidePanel, &ctx);
    app.split_editor(crate::ui::split::Direction::Right, &ctx);
    let other = app.cur;
    app.tabs[other].buf = Buffer::from_text("1234\n1234", &app.settings);
    frame(&mut app, &ctx, vec![]);
    let from = at(&app, Pt::new(0, 1));
    let to = Pos2::new(app.reg.text.left() - 50.0, at(&app, Pt::new(1, 3)).y);
    drag(&mut app, &ctx, from, to, Modifiers::ALT);
    assert_eq!(app.cur, other);
    frame(&mut app, &ctx, vec![Event::Text("Y".into())]);
    assert_eq!(app.tabs[other].buf.as_text(&app.settings), "Y234\nY234");
    assert_eq!(app.tabs[1 - other].buf.as_text(&app.settings), "aXd\naXd");
}

#[test]
fn edge_drag_scrolls_and_retains_columns_above_the_layout_cache() {
    let source = (0..180).map(|_| "abcdef").collect::<Vec<_>>().join("\n");
    let (mut app, ctx) = editor(&source, 0);
    let from = at(&app, Pt::new(0, 1));
    let to = Pos2::new(from.x + app.glyph_w * 2.0, app.reg.text.bottom() + 100.0);
    frame(&mut app, &ctx, vec![button(from, true, Modifiers::ALT)]);
    frame(&mut app, &ctx, vec![Event::PointerMoved(to)]);
    for _ in 0..45 {
        frame(&mut app, &ctx, vec![]);
    }
    frame(&mut app, &ctx, vec![button(to, false, Modifiers::NONE)]);
    assert!(app.buf().unwrap().scroll_y > app.reg.text.height());
    let regions = app.buf().unwrap().regions();
    assert!(regions.len() > 60);
    assert_eq!(regions[0], Region::sel(Pt::new(0, 1), Pt::new(0, 3)));
    for region in regions {
        assert_eq!(region.anchor.col, 1);
        assert_eq!(region.head.col, 3);
    }
    frame(&mut app, &ctx, vec![Event::Text("X".into())]);
    assert_eq!(app.buf().unwrap().line_text(0), "aXdef");
    app.run(Cmd::Undo, &ctx);
    assert_eq!(app.buf().unwrap().as_text(&app.settings), source);
}

#[test]
fn pixel_columns_survive_horizontal_scroll_and_font_zoom() {
    let (mut app, ctx) = editor(
        &format!("{}甲乙丙丁\n{}甲乙丙丁", "a".repeat(180), "a".repeat(180)),
        0,
    );
    app.settings.font_size = 21.0;
    ctx.run_ui(RawInput::default(), |_| app.measure(&ctx))
        .drop_without_applying_deltas();
    app.tabs[0].buf.scroll_x = app.glyph_w * 160.0;
    frame(&mut app, &ctx, vec![]);
    let from = at(&app, Pt::new(0, 181));
    let to = at(&app, Pt::new(1, 183));
    assert!(app.reg.text.contains(from));
    drag(&mut app, &ctx, from, to, Modifiers::ALT);
    assert_eq!(app.buf().unwrap().selection_text(), "乙丙\n乙丙");
    frame(&mut app, &ctx, vec![key(Key::Delete)]);
    assert!(app.buf().unwrap().line_text(0).ends_with("甲丁"));
    app.run(Cmd::Undo, &ctx);
    assert!(app.buf().unwrap().line_text(0).ends_with("甲乙丙丁"));
}

#[test]
fn column_edit_starts_a_new_undo_group_after_recent_typing() {
    let (mut app, ctx) = editor("abcd\nabcd", 0);
    frame(&mut app, &ctx, vec![Event::Text("!".into())]);
    let from = at(&app, Pt::new(0, 1));
    let to = at(&app, Pt::new(1, 3));
    drag(&mut app, &ctx, from, to, Modifiers::ALT);
    let regions = app.buf().unwrap().regions().to_vec();
    frame(&mut app, &ctx, vec![Event::Text("X".into())]);
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "!Xcd\naXd");
    app.run(Cmd::Undo, &ctx);
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "!abcd\nabcd");
    assert_eq!(app.buf().unwrap().regions(), regions);
    app.run(Cmd::Undo, &ctx);
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "abcd\nabcd");
}
