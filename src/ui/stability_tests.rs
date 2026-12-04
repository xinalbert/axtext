//! Clipboard command regressions.
use super::*;

#[test]
fn clipboard_events_preserve_all_selected_text_and_undo() {
    use egui::{Event, RawInput};
    let ctx = egui::Context::default();
    let mut app = App::new(Settings::default(), &[], None, None);
    app.tabs[0] = Tab::new(Buffer::from_text("abc中\ndefgh\nijkl", &app.settings));
    let regions = vec![
        Region::sel(Pt::new(0, 4), Pt::new(0, 1)),
        Region::caret(Pt::new(1, 0)),
        Region::sel(Pt::new(1, 2), Pt::new(2, 1)),
    ];
    app.tabs[0].buf.set_regions(regions.clone());
    let output = ctx.run_ui(
        RawInput {
            events: vec![Event::Cut],
            ..Default::default()
        },
        |_| {
            app.process_input(&ctx);
        },
    );
    let copied = output
        .platform_output
        .commands
        .iter()
        .find_map(|command| {
            if let egui::OutputCommand::CopyText(text) = command {
                Some(text.clone())
            } else {
                None
            }
        })
        .unwrap();
    assert_eq!(copied, "bc中\nfgh\ni");
    assert_eq!(app.tabs[0].buf.as_text(&app.settings), "a\ndejkl");
    app.run(Cmd::Undo, &ctx);
    assert_eq!(app.tabs[0].buf.regions(), regions);
    assert_eq!(app.tabs[0].buf.as_text(&app.settings), "abc中\ndefgh\nijkl");
    app.run(Cmd::New, &ctx);
    ctx.run_ui(
        RawInput {
            events: vec![Event::Paste(copied.clone())],
            ..Default::default()
        },
        |_| {
            app.process_input(&ctx);
        },
    )
    .drop_without_applying_deltas();
    assert_eq!(app.buf().unwrap().as_text(&app.settings), copied);
    assert_eq!(app.tabs[0].buf.line_text(0), "abc中");
    output.drop_without_applying_deltas();
}
