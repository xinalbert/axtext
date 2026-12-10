use super::*;
use crate::buffer::Region;
use egui::Modifiers;
use crate::prefs::WhitespaceMode;
use egui::{Event, PointerButton, RawInput};

fn frame(app: &mut App, ctx: &egui::Context, events: Vec<Event>) {
    ctx.run_ui(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 700.0))),
            events,
            ..Default::default()
        },
        |ui| {
            app.process_input(ctx);
            view::paint(app, ui);
        },
    )
    .drop_without_applying_deltas();
}

#[test]
fn invisible_mode_picker_persists_only_selected_keys_and_never_edits_the_document() {
    let ctx = egui::Context::default();
    let settings = Settings {
        git_enabled: false,
        ..Settings::default()
    };
    let mut app = App::new(settings, &[], None, None);
    app.tabs[0] = Tab::new(Buffer::from_text("a \0 b\n", &app.settings));
    let directory = tempfile::tempdir().unwrap();
    let preferences = directory.path().join("Preferences.json");
    std::fs::write(
        &preferences,
        r##"{"font_size":18,"whitespace_color":"#999999"}"##,
    )
    .unwrap();
    app.preferences_path = Some(preferences.clone());
    frame(&mut app, &ctx, vec![]);
    let revision = app.buf().unwrap().revision();
    app.run(Cmd::SelectWhitespace, &ctx);
    assert_eq!(
        app.overlay.as_ref().unwrap().mode,
        crate::cmd::OverlayMode::Whitespace
    );
    assert_eq!(
        app.overlay.as_mut().unwrap().candidates.results("").len(),
        5
    );
    app.overlay_activate(Some(3), &ctx);
    assert_eq!(app.settings.draw_white_space, WhitespaceMode::Trailing);
    assert!(app.overlay.is_none());
    app.run(Cmd::ToggleLineEndings, &ctx);
    app.run(Cmd::ToggleControlCharacters, &ctx);
    frame(&mut app, &ctx, vec![]);
    let values: serde_json::Value =
        serde_json::from_slice(&std::fs::read(preferences).unwrap()).unwrap();
    assert_eq!(values["draw_white_space"], "trailing");
    assert_eq!(values["show_line_endings"], true);
    assert_eq!(values["show_control_characters"], false);
    assert_eq!(values["font_size"], 18);
    assert_eq!(values["whitespace_color"], "#999999");
    assert_eq!(values.as_object().unwrap().len(), 5);
    assert_eq!(app.buf().unwrap().revision(), revision);
    assert!(!app.buf().unwrap().dirty);
    app.run(Cmd::ToggleWhitespace, &ctx);
    assert_eq!(app.settings.draw_white_space, WhitespaceMode::None);
    app.run(Cmd::ToggleWhitespace, &ctx);
    assert_eq!(app.settings.draw_white_space, WhitespaceMode::All);
}

#[test]
fn mouse_hit_inside_control_label_edits_original_character_and_copy_stays_literal() {
    let ctx = egui::Context::default();
    let settings = Settings {
        git_enabled: false,
        ..Settings::default()
    };
    let mut app = App::new(settings, &[], None, None);
    app.tabs[0] = Tab::new(Buffer::from_text("a\0b\n", &app.settings));
    app.pal.apply(&ctx);
    frame(&mut app, &ctx, vec![]);
    let tab = &app.tabs[0];
    let galley = tab.doc.galley(0).unwrap();
    let caret = paint::caret_rect(galley, tab.doc.galley_column(0, 1) + 1, 0.0);
    let position = Pos2::new(
        app.reg.text.left() + view::gutter_width(app.glyph_w, 2) + TEXT_PAD + caret.left(),
        app.reg.text.top() + caret.center().y,
    );
    assert_eq!(app.pt_at(position), Some(Pt::new(0, 1)));
    let button = |pressed| Event::PointerButton {
        pos: position,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    frame(
        &mut app,
        &ctx,
        vec![button(true), button(false), Event::Text("X".into())],
    );
    assert_eq!(app.buf().unwrap().line_text(0), "aX\0b");
    app.run(Cmd::Undo, &ctx);
    app.tabs[0]
        .buf
        .set_regions(vec![Region::sel(Pt::new(0, 1), Pt::new(0, 2))]);
    assert_eq!(app.buf().unwrap().selection_text(), "\0");
    frame(&mut app, &ctx, vec![Event::Cut]);
    assert_eq!(app.buf().unwrap().line_text(0), "ab");
    app.run(Cmd::Undo, &ctx);
    assert_eq!(app.buf().unwrap().line_text(0), "a\0b");
}
