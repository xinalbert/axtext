use super::*;
use crate::buffer::Region;
use egui::{Context, Event, Id, Key, Modifiers, PointerButton, RawInput};

#[test]
fn code_folds_follow_edits_and_undo_and_clear_when_switching_to_plain_text() {
    let ctx = Context::default();
    let mut app = App::new(Settings::default(), &[], None, None);
    app.tabs[0].buf = Buffer::from_text("// heading\nfn item() {\n    body();\n}\n", &app.settings);
    app.tabs[0].buf.lang = crate::syntax::Lang::Rust;
    app.tabs[0].toggle_fold(1);
    assert_eq!(app.tabs[0].folds, [2..4]);

    app.tabs[0].buf.set_regions(vec![
        Region::caret(Pt::default()),
        Region::caret(Pt::new(1, 0)),
    ]);
    app.run(Cmd::Paste("\n".to_owned()), &ctx);
    app.tabs[0].update_folds();
    assert_eq!(app.tabs[0].folds, [4..6]);

    app.run(Cmd::Undo, &ctx);
    app.tabs[0].update_folds();
    assert_eq!(app.tabs[0].folds, [2..4]);
    app.run(Cmd::Redo, &ctx);
    app.tabs[0].update_folds();
    assert_eq!(app.tabs[0].folds, [4..6]);

    app.run(Cmd::SetSyntax(crate::grammars::Selection::Plain), &ctx);
    app.tabs[0].update_folds();
    assert!(app.tabs[0].folds.is_empty());
}

#[test]
fn paste_removes_bidi_controls_by_default_and_can_be_disabled() {
    let ctx = Context::default();
    let mut app = App::new(Settings::default(), &[], None, None);
    app.tabs[0] = Tab::new(Buffer::untitled(&app.settings));

    app.run(Cmd::Paste("A\u{2068}B\u{2069}C".into()), &ctx);
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "ABC");

    app.run(Cmd::Undo, &ctx);
    assert!(app.buf().unwrap().is_empty_file());

    app.settings.remove_bidi_controls_on_paste = false;
    app.run(Cmd::Paste("A\u{2068}B\u{2069}C".into()), &ctx);
    assert_eq!(
        app.buf().unwrap().as_text(&app.settings),
        "A\u{2068}B\u{2069}C"
    );
}

#[test]
fn cut_without_a_selection_cuts_each_caret_line_once_and_undo_restores_them() {
    let ctx = Context::default();
    let mut app = App::new(Settings::default(), &[], None, None);
    let original = "a\r\nfirst\nkeep\r\nlast";
    let carets = vec![
        Region::caret(Pt::new(1, 1)),
        Region::caret(Pt::new(1, 3)),
        Region::caret(Pt::new(3, 2)),
    ];
    app.tabs[0].buf = Buffer::from_text(original, &app.settings);
    app.tabs[0].buf.set_regions(carets.clone());
    app.focus_editor(&ctx);
    let output = ctx.run_ui(
        RawInput { events: vec![Event::Cut], ..RawInput::default() },
        |_| app.process_input(&ctx),
    );
    assert!(output.platform_output.commands.contains(&egui::OutputCommand::CopyText("first\nlast\n".into())));
    output.drop_without_applying_deltas();
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "a\r\nkeep");
    app.run(Cmd::Undo, &ctx);
    assert_eq!(app.buf().unwrap().as_text(&app.settings), original);
    assert_eq!(app.buf().unwrap().regions(), carets);

    app.settings.copy_with_empty_selection = false;
    app.run(Cmd::Cut, &ctx);
    assert_eq!(app.buf().unwrap().as_text(&app.settings), original);
}

fn frame(app: &mut App, ctx: &Context, events: Vec<Event>) {
    render_frame(app, ctx, events).drop_without_applying_deltas();
}

#[test]
fn pointer_style_follows_the_editor_region_and_clears_on_exit() {
    use egui::CursorIcon;

    let ctx = Context::default();
    let settings = Settings {
        git_enabled: false,
        side_bar_visible: false,
        panel_visible: false,
        hide_minimap: true,
        ..Settings::default()
    };
    let mut app = App::new(settings, &[], None, None);
    app.tabs[0].buf = Buffer::from_text("sample text", &app.settings);
    #[cfg(target_os = "macos")]
    {
        app.traffic_lights_width = 72.0;
    }
    app.run(Cmd::SplitRight, &ctx);
    frame(&mut app, &ctx, vec![]);
    let panes = app.split.as_ref().unwrap().panes;
    let divider = Pos2::new(
        (panes[0].bounds.right() + panes[1].bounds.left()) / 2.0,
        panes[0].bounds.center().y,
    );
    let cursor = |app: &mut App, event| {
        let output = render_frame(app, &ctx, vec![event]);
        let icon = output.platform_output.cursor_icon;
        output.drop_without_applying_deltas();
        icon
    };
    for (pos, expected) in [
        (panes[0].text.center(), CursorIcon::Text),
        (panes[1].text.center(), CursorIcon::Text),
        (panes[1].text.left_center() + egui::vec2(8.0, 0.0), CursorIcon::Default),
        (divider, CursorIcon::ResizeHorizontal),
        (app.reg.status.center(), CursorIcon::Default),
    ] {
        assert_eq!(cursor(&mut app, Event::PointerMoved(pos)), expected, "at {pos:?}");
    }
    #[cfg(target_os = "macos")]
    for id in ["axtext.title_drag", "axtext.leading_title_drag"] {
        let title = ctx.read_response(Id::unique(id)).unwrap().interact_rect;
        assert!(title.is_positive());
        assert_eq!(cursor(&mut app, Event::PointerMoved(title.center())), CursorIcon::Default);
    }

    let text = panes[1].text.center();
    assert_eq!(cursor(&mut app, Event::PointerMoved(text)), CursorIcon::Text);
    assert_eq!(cursor(&mut app, Event::PointerGone), CursorIcon::Default);
    assert_eq!(cursor(&mut app, Event::PointerMoved(text)), CursorIcon::Text);
    assert_eq!(app.split.as_ref().unwrap().active, 1);
}

#[test]
fn console_button_runs_commands_in_the_active_pane() {
    let ctx = Context::default();
    let settings = Settings {
        git_enabled: false,
        side_bar_visible: false,
        panel_visible: false,
        hide_minimap: false,
        code_outline: false,
        interface_language: crate::i18n::Language::English,
        ..Settings::default()
    };
    let mut app = App::new(settings, &[], None, None);
    app.tabs[0] = Tab::new(Buffer::from_text("untouched", &app.settings));
    app.run(Cmd::SplitRight, &ctx);
    let target = app.cur;
    assert_ne!(target, 0);
    app.tabs[target].buf = Buffer::from_text("z\na\nb", &app.settings);
    frame(&mut app, &ctx, vec![]);
    let button_rect = || ctx.read_response(Id::unique("axtext.status.console")).unwrap().rect;
    let button = button_rect();
    assert!(app.reg.status.contains_rect(button));
    assert!((app.reg.status.right() - button.right() - theme::STATUS_MARGIN).abs() <= 1.0);
    assert!(app.reg.minimap.is_positive());
    assert_eq!(app.reg.minimap.bottom(), app.reg.status.top());
    let click = |app: &mut App| {
        assert_eq!(button_rect(), button);
        let pos = button.center();
        frame(app, &ctx, vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(app, &ctx, vec![Event::PointerButton {
                pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
            }]);
        }
    };
    click(&mut app);
    assert!(app.console.open);
    frame(&mut app, &ctx, vec![]);
    assert!(!app.reg.minimap.is_positive());
    assert_eq!(app.focused_field(&ctx), Some(console_id()));

    frame(&mut app, &ctx, vec![Event::Text("sort-lines".into()), key(Key::Enter, Modifiers::NONE)]);
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "a\nb\nz");
    assert_eq!(app.tabs[0].buf.line_text(0), "untouched");
    assert_eq!(app.focused_field(&ctx), Some(console_id()));
    assert!(app.console.output.iter().any(|line| line == "> sort-lines"));

    frame(&mut app, &ctx, vec![Event::Text("draft".into())]);
    frame(&mut app, &ctx, vec![key(Key::ArrowUp, Modifiers::NONE)]);
    assert_eq!(app.console.input, "sort-lines");
    frame(&mut app, &ctx, vec![key(Key::ArrowDown, Modifiers::NONE)]);
    assert_eq!(app.console.input, "draft");
    app.console.input.clear();
    frame(&mut app, &ctx, vec![Event::Text("undo".into()), key(Key::Enter, Modifiers::NONE)]);
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "z\na\nb");
    frame(
        &mut app,
        &ctx,
        vec![Event::Text("cmd-redo".into()), key(Key::Enter, Modifiers::NONE)],
    );
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "a\nb\nz");
    frame(&mut app, &ctx, vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(app.editor_has_input(&ctx));
    click(&mut app);
    assert!(!app.console.open);
    assert!(app.editor_has_input(&ctx));
    frame(&mut app, &ctx, vec![]);
    assert!(app.reg.minimap.is_positive());

    app.settings.hide_minimap = true;
    frame(&mut app, &ctx, vec![]);
    assert!(!app.reg.minimap.is_positive());
    click(&mut app);
    assert!(app.console.open);
    assert_eq!(app.focused_field(&ctx), Some(console_id()));
}

#[test]
fn console_runs_vim_style_commands_without_changing_editor_input() {
    let ctx = Context::default();
    let mut app = App::new(Settings::default(), &[], None, None);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("lines.txt");
    let original = "z\nc\nb\na\n";
    std::fs::write(&path, original).unwrap();
    app.open_path(&path, &ctx);
    let original_tab = app.tabs[app.cur].id;
    app.run(Cmd::ToggleConsole, &ctx);
    frame(&mut app, &ctx, vec![]);
    let submit = |app: &mut App, command: &str| {
        frame(app, &ctx, vec![Event::Text(command.into()), key(Key::Enter, Modifiers::NONE)]);
    };

    submit(&mut app, ":help sort");
    assert!(
        app.console
            .output
            .iter()
            .any(|line| line.contains(":2,5sort"))
    );
    assert_eq!(app.buf().unwrap().as_text(&app.settings), original);
    assert_eq!(app.focused_field(&ctx), Some(console_id()));

    submit(&mut app, ":$");
    assert_eq!(app.buf().unwrap().head(), Pt::new(3, 0));
    submit(&mut app, ":2");
    assert_eq!(app.buf().unwrap().head(), Pt::new(1, 0));
    submit(&mut app, ":2,99sort");
    assert_eq!(app.buf().unwrap().as_text(&app.settings), original);
    app.tabs[app.cur].buf.set_regions(vec![Region::sel(Pt::new(0, 0), Pt::new(0, 1))]);
    let selections = app.buf().unwrap().regions().to_vec();
    submit(&mut app, ":2,$sort");
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "z\na\nb\nc\n");
    assert_eq!(app.buf().unwrap().regions(), selections);
    assert_eq!(app.focused_field(&ctx), Some(console_id()));
    submit(&mut app, ":u");
    assert_eq!(app.buf().unwrap().as_text(&app.settings), original);
    submit(&mut app, ":redo");
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "z\na\nb\nc\n");
    submit(&mut app, ":%sort");
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "a\nb\nc\nz\n");

    submit(&mut app, ":w");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "a\nb\nc\nz\n");
    assert!(!app.buf().unwrap().dirty);
    frame(&mut app, &ctx, vec![key(Key::Escape, Modifiers::NONE)]);
    frame(&mut app, &ctx, vec![Event::Text("dd".into())]);
    assert!(app.buf().unwrap().as_text(&app.settings).contains("dd"));
    app.focus(&ctx, console_id());
    submit(&mut app, ":q");
    assert!(matches!(app.file_dialog(), Some(super::files::FileDialog::Close(tab)) if tab.id == original_tab));
    app.cancel_close();
}

#[test]
fn console_line_commands_share_ranges_help_and_completion() {
    let ctx = Context::default();
    let settings = Settings {
        interface_language: crate::i18n::Language::English,
        ..Settings::default()
    };
    let mut app = App::new(settings, &[], None, None);
    let text = "keep\r\nfirst\n  第二行\rthird\nend";
    app.tabs[0].buf = Buffer::from_text(text, &app.settings);
    let submit = |app: &mut App, command: &str| {
        app.console.input = command.to_owned();
        app.submit_console(&ctx);
    };

    app.console.input = ":2,4jo".to_owned();
    assert!(app.console.complete(app.locale));
    assert_eq!(app.console.input, ":2,4join");
    app.console.input = ":help :2,4de".to_owned();
    assert!(app.console.complete(app.locale));
    assert_eq!(app.console.input, ":help :2,4delete");
    for (topic, example) in [
        (":2,$p", ":2,5p"),
        (":d", ":2,5d"),
        ("join", ":2,5j"),
        (":%s/old/new/g", ":%s/old/new/g"),
    ] {
        submit(&mut app, &format!(":help {topic}"));
        assert!(app.console.output.iter().rev().take(3).any(|line| {
            line.starts_with("Example:") && line.contains(example)
        }));
    }

    submit(&mut app, ":2");
    submit(&mut app, ":.,3p");
    assert_eq!(app.console.output.iter().rev().nth(1).unwrap(), "first");
    assert_eq!(app.console.output.back().unwrap(), "  第二行");
    assert_eq!(app.buf().unwrap().as_text(&app.settings), text);

    submit(&mut app, ":2,4j");
    assert_eq!(
        app.buf().unwrap().as_text(&app.settings),
        "keep\r\nfirst 第二行 third\nend"
    );
    submit(&mut app, ":u");
    assert_eq!(app.buf().unwrap().as_text(&app.settings), text);
    submit(&mut app, ":3,$delete");
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "keep\r\nfirst");
    submit(&mut app, ":u");
    assert_eq!(app.buf().unwrap().as_text(&app.settings), text);

    submit(&mut app, ":4,2d");
    assert!(app.console.output.back().unwrap().contains("ascending range"));
    app.tabs[0].locked = true;
    submit(&mut app, ":%d");
    assert_eq!(app.buf().unwrap().as_text(&app.settings), text);
    submit(&mut app, ":$p");
    assert_eq!(app.console.output.back().unwrap(), "end");

    app.tabs[0].locked = false;
    app.tabs[0].buf = Buffer::from_text("first\nlast\n", &app.settings);
    submit(&mut app, ":%d");
    assert_eq!(app.buf().unwrap().plugin_text(), "");
    submit(&mut app, ":u");
    assert_eq!(app.buf().unwrap().plugin_text(), "first\nlast\n");

}

#[test]
fn console_substitution_replaces_matches_inside_the_addressed_lines() {
    let ctx = Context::default();
    let settings = Settings {
        interface_language: crate::i18n::Language::English,
        ..Settings::default()
    };
    let mut app = App::new(settings, &[], None, None);
    let original = "旧 A1 A2\r\n旧 A3 A4\n/path /path\n";
    app.tabs[0].buf = Buffer::from_text(original, &app.settings);
    let submit = |app: &mut App, command: &str| {
        app.console.input = command.to_owned();
        app.submit_console(&ctx);
    };

    submit(&mut app, ":2");
    submit(&mut app, r":s/A\d/X/");
    assert_eq!(
        app.buf().unwrap().as_text(&app.settings),
        "旧 A1 A2\r\n旧 X A4\n/path /path\n"
    );
    submit(&mut app, r":%s/A\d/新/g");
    assert_eq!(
        app.buf().unwrap().as_text(&app.settings),
        "旧 新 新\r\n旧 X 新\n/path /path\n"
    );
    submit(&mut app, r":3s/\/path/a\/b/g");
    assert_eq!(app.buf().unwrap().line_text(2), "a/b a/b");
    for _ in 0..3 {
        submit(&mut app, ":u");
    }
    assert_eq!(app.buf().unwrap().as_text(&app.settings), original);
    assert!(!app.buf().unwrap().dirty);

    submit(&mut app, ":%s/[/bad/g");
    assert!(app.console.output.back().unwrap().contains("Invalid regular expression"));
    submit(&mut app, ":%s/A/B/c");
    assert!(app.console.output.back().unwrap().contains("Type :help s"));
    assert_eq!(app.buf().unwrap().as_text(&app.settings), original);
}

#[test]
fn console_highlights_input_and_echo_with_the_active_palette() {
    let ctx = Context::default();
    let mut app = App::new(Settings::default(), &[], None, None);
    app.run(Cmd::ToggleConsole, &ctx);
    frame(&mut app, &ctx, vec![]);
    let pal = app.pal;
    let check = |mut frame: egui::FullOutput, text: &str, colors: &[(&str, egui::Color32)]| {
        frame.textures_delta.clear();
        let (job, start) = frame
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(shape) => shape
                    .galley
                    .text()
                    .match_indices(text)
                    .find(|(index, _)| {
                        let contents = shape.galley.text();
                        (*index == 0 || contents[..*index].ends_with('\n'))
                            && (contents.len() == index + text.len()
                                || contents[index + text.len()..].starts_with('\n'))
                    })
                    .map(|(index, _)| (shape.galley.job.as_ref(), index)),
                _ => None,
            })
            .unwrap_or_else(|| {
                let rendered: Vec<_> = frame
                    .shapes
                    .iter()
                    .filter_map(|shape| match &shape.shape {
                        egui::Shape::Text(shape) => Some(shape.galley.text()),
                        _ => None,
                    })
                    .collect();
                panic!("missing colored console command {text:?} in {rendered:?}");
            });
        for &(token, color) in colors {
            let index = egui::text::ByteIndex(start + text.find(token).unwrap());
            assert_eq!(job.format_at_byte(index).color, color, "{token}");
        }
    };
    for (input, colors) in [
        (
            ":help :2,$sort",
            &[
                ("help", pal.keyword),
                ("2", pal.number),
                ("sort", pal.keyword),
            ][..],
        ),
        (
            ":plugin.text-tools.tidy",
            &[("plugin.text-tools.tidy", pal.support)][..],
        ),
        (
            ":help :clean",
            &[("help", pal.keyword), ("clean", pal.support)][..],
        ),
    ] {
        frame(&mut app, &ctx, vec![Event::Text(input.into())]);
        assert_eq!(app.console.input, input);
        // TextEdit replaces the placeholder on the next frame after typing.
        check(render_frame(&mut app, &ctx, vec![]), input, colors);
        frame(&mut app, &ctx, vec![key(Key::Enter, Modifiers::NONE)]);
        check(
            render_frame(&mut app, &ctx, vec![]),
            &format!("> {input}"),
            colors,
        );
    }
}

#[test]
fn console_panel_click_routes_clipboard_to_the_command_input() {
    let ctx = Context::default();
    let mut app = App::new(Settings::default(), &[], None, None);
    let document = "editor text";
    app.tabs[0].buf = Buffer::from_text(document, &app.settings);
    app.run(Cmd::ToggleConsole, &ctx);
    frame(&mut app, &ctx, vec![]);
    assert_eq!(app.focused_field(&ctx), Some(console_id()));
    frame(&mut app, &ctx, vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(app.editor_has_input(&ctx));

    let pos = app.reg.console.center();
    frame(&mut app, &ctx, vec![Event::PointerMoved(pos)]);
    frame(
        &mut app,
        &ctx,
        vec![
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
            Event::Paste("help stats".into()),
        ],
    );
    frame(
        &mut app,
        &ctx,
        vec![Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }],
    );
    assert_eq!(app.focused_field(&ctx), Some(console_id()));
    assert_eq!(app.console.input, "help stats");

    frame(&mut app, &ctx, vec![key(Key::A, Modifiers::COMMAND)]);
    for event in [Event::Copy, Event::Cut] {
        let output = render_frame(&mut app, &ctx, vec![event]);
        assert!(output
            .platform_output
            .commands
            .contains(&egui::OutputCommand::CopyText("help stats".into())));
        output.drop_without_applying_deltas();
    }
    assert!(app.console.input.is_empty());
    assert_eq!(app.buf().unwrap().as_text(&app.settings), document);
}

#[test]
fn console_copies_selected_output_and_pastes_into_the_command_input() {
    let ctx = Context::default();
    let mut app = App::new(Settings::default(), &[], None, None);
    let document = "editor text";
    let transcript = "first row\n第二行";
    app.tabs[0].buf = Buffer::from_text(document, &app.settings);
    app.run(Cmd::ToggleConsole, &ctx);
    app.console
        .output
        .extend(transcript.lines().map(str::to_owned));
    frame(&mut app, &ctx, vec![]);
    let output = render_frame(&mut app, &ctx, vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(app.editor_has_input(&ctx));
    let text = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == transcript => Some(text),
            _ => None,
        })
        .expect("visible transcript");
    let first = text.galley.rows.first().unwrap().rect();
    let last = text.galley.rows.last().unwrap().rect();
    let from = text.pos + first.left_center().to_vec2();
    let to = text.pos + last.right_center().to_vec2();
    output.drop_without_applying_deltas();

    frame(&mut app, &ctx, vec![Event::PointerMoved(to)]);
    for pressed in [true, false] {
        frame(
            &mut app,
            &ctx,
            vec![Event::PointerButton {
                pos: to,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }],
        );
    }
    assert_eq!(app.focused_field(&ctx), Some(console_id()));
    frame(&mut app, &ctx, vec![key(Key::Escape, Modifiers::NONE)]);

    frame(&mut app, &ctx, vec![Event::PointerMoved(from)]);
    frame(
        &mut app,
        &ctx,
        vec![Event::PointerButton {
            pos: from,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }],
    );
    frame(&mut app, &ctx, vec![Event::PointerMoved(to)]);
    frame(
        &mut app,
        &ctx,
        vec![Event::PointerButton {
            pos: to,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }],
    );
    assert_eq!(app.focused_field(&ctx), Some(console_output_id()));

    let output = render_frame(&mut app, &ctx, vec![Event::Copy]);
    assert!(output
        .platform_output
        .commands
        .contains(&egui::OutputCommand::CopyText(transcript.into())));
    output.drop_without_applying_deltas();
    frame(&mut app, &ctx, vec![Event::Paste("help".into())]);
    assert_eq!(app.focused_field(&ctx), Some(console_id()));
    assert_eq!(app.console.input, "help");
    assert_eq!(
        app.console
            .output
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["first row", "第二行"]
    );
    assert_eq!(app.buf().unwrap().as_text(&app.settings), document);
}

#[test]
fn console_scrolling_keeps_older_output_in_view_until_returning_to_latest() {
    let ctx = Context::default();
    let mut app = App::new(Settings::default(), &[], None, None);
    let document = "editor text\n".repeat(150);
    app.tabs[0].buf = Buffer::from_text(&document, &app.settings);
    app.run(Cmd::ToggleConsole, &ctx);
    app.console
        .output
        .extend((0..180).map(|row| format!("Console row {row}")));
    frame(&mut app, &ctx, vec![]);

    let visible_row = |output: &egui::FullOutput| {
        output
            .shapes
            .iter()
            .flat_map(|shape| {
                let egui::Shape::Text(text) = &shape.shape else {
                    return Vec::new();
                };
                if !text.galley.text().starts_with("Console row ") {
                    return Vec::new();
                }
                text.galley
                    .rows
                    .iter()
                    .filter_map(|row| {
                        let pos = text.pos + row.rect().center().to_vec2();
                        if !shape.clip_rect.contains(pos) {
                            return None;
                        }
                        let line: String = row.glyphs.iter().map(|glyph| glyph.chr).collect();
                        let index = line.strip_prefix("Console row ")?.parse::<usize>().ok()?;
                        Some((index, pos))
                    })
                    .collect()
            })
            .max_by_key(|&(row, _)| row)
            .expect("visible console row")
    };
    let output = render_frame(&mut app, &ctx, vec![]);
    let (last, pos) = visible_row(&output);
    output.drop_without_applying_deltas();
    assert_eq!(last, 179);

    frame(
        &mut app,
        &ctx,
        vec![
            Event::PointerMoved(pos),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, 200.0),
                source: egui::MouseWheelSource::Trackpad,
                phase: egui::TouchPhase::Move,
                modifiers: Modifiers::NONE,
            },
        ],
    );
    let output = render_frame(&mut app, &ctx, vec![]);
    let (after_wheel, _) = visible_row(&output);
    output.drop_without_applying_deltas();
    assert!(after_wheel < last);
    assert_eq!(app.buf().unwrap().scroll_y, 0.0);

    let editor = app.reg.text.center();
    frame(
        &mut app,
        &ctx,
        vec![
            Event::PointerMoved(editor),
            key(Key::PageUp, Modifiers::NONE),
        ],
    );
    let output = render_frame(&mut app, &ctx, vec![]);
    let (older, _) = visible_row(&output);
    output.drop_without_applying_deltas();
    assert!(older < after_wheel);
    app.console.output.push_back("Console row 180".to_owned());

    let output = render_frame(&mut app, &ctx, vec![]);
    assert_eq!(visible_row(&output).0, older);
    let latest = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "↓" => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
        .expect("latest output button");
    output.drop_without_applying_deltas();
    frame(&mut app, &ctx, vec![Event::PointerMoved(latest)]);
    for pressed in [true, false] {
        frame(
            &mut app,
            &ctx,
            vec![Event::PointerButton {
                pos: latest,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }],
        );
    }
    frame(&mut app, &ctx, vec![]);
    let output = render_frame(&mut app, &ctx, vec![]);
    assert_eq!(visible_row(&output).0, 180);
    output.drop_without_applying_deltas();
    app.console.output.push_back("Console row 181".to_owned());
    frame(&mut app, &ctx, vec![]);
    let output = render_frame(&mut app, &ctx, vec![]);
    assert_eq!(visible_row(&output).0, 181);
    output.drop_without_applying_deltas();
}

#[test]
fn console_tab_suggests_and_completes_commands_without_running_them() {
    let ctx = Context::default();
    let settings = Settings {
        interface_language: crate::i18n::Language::English,
        ..Settings::default()
    };
    let mut app = App::new(settings, &[], None, None);
    let original = "z\na\nb";
    app.tabs[0].buf = Buffer::from_text(original, &app.settings);
    app.run(Cmd::ToggleConsole, &ctx);
    let type_and_complete = |text: &str| {
        let mut events = vec![Event::Text(text.into())];
        events.extend(tap_tab(Modifiers::NONE));
        events
    };
    frame(&mut app, &ctx, tap_tab(Modifiers::NONE));
    assert_eq!(app.focused_field(&ctx), Some(console_id()));
    let candidates = app.console.output.back().unwrap();
    assert!(candidates.contains(":sort") && candidates.contains("stats"));
    assert!(!candidates.contains("cmd-"));

    frame(&mut app, &ctx, type_and_complete(":so"));
    assert_eq!(app.console.input, ":so");
    let candidates = app.console.output.back().unwrap();
    assert!(candidates.contains(":sort") && candidates.contains(":sort-lines"));

    app.console.input.clear();
    egui::text_edit::TextEditState::default().store(&ctx, console_id());
    frame(&mut app, &ctx, type_and_complete(":%so"));
    assert_eq!(app.console.input, ":%sort");
    assert_eq!(app.buf().unwrap().as_text(&app.settings), original);
    assert_eq!(app.focused_field(&ctx), Some(console_id()));
    frame(&mut app, &ctx, vec![key(Key::Enter, Modifiers::NONE)]);
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "a\nb\nz");

    frame(&mut app, &ctx, type_and_complete(":hel"));
    assert_eq!(app.console.input, ":help ");
    frame(&mut app, &ctx, type_and_complete("stat"));
    assert_eq!(app.console.input, ":help stats");
    frame(&mut app, &ctx, vec![key(Key::Enter, Modifiers::NONE)]);
    assert!(app.console.output.back().unwrap().contains("Example"));

    frame(&mut app, &ctx, type_and_complete("not-a-command"));
    assert_eq!(app.console.input, "not-a-command");
    assert!(
        app.console
            .output
            .back()
            .unwrap()
            .starts_with("No matching")
    );

    let len = app.console.output.len();
    let mut composing = vec![Event::Ime(egui::ImeEvent::Preedit {
        text: "s".into(),
        active_range_chars: None,
    })];
    composing.extend(tap_tab(Modifiers::NONE));
    frame(&mut app, &ctx, composing);
    assert_eq!(app.console.output.len(), len);
    assert_eq!(app.focused_field(&ctx), Some(console_id()));
}

#[test]
fn console_help_shows_localized_usage_and_examples_for_commands_and_aliases() {
    use crate::i18n::Language;

    let ctx = Context::default();
    let topics = [
        ("help", ":help sort"),
        ("clear", ":clear"),
        ("stats", ":stats"),
        ("goto-line 12", ":goto-line 12"),
        ("<line>", ":12"),
        (":12", ":12"),
        (":$", ":$"),
        ("sort", ":%sort"),
        (":%sort", ":2,5sort"),
        (":2,5sort", ":2,$sort"),
        (":<first>,<last>sort", ":2,5sort"),
        ("w", ":w"),
        ("write", ":w"),
        ("q", ":q"),
        ("quit", ":q"),
        ("sort-lines", ":sort-lines"),
        ("cmd-sort-lines", ":sort-lines"),
        ("unique-lines", ":unique-lines"),
        ("cmd-unique-lines", ":unique-lines"),
        ("remove-blank-lines", ":remove-blank-lines"),
        ("cmd-remove-blank-lines", ":remove-blank-lines"),
        ("trim-lines", ":trim-lines"),
        ("cmd-trim-lines", ":trim-lines"),
        ("uppercase", ":uppercase"),
        ("lowercase", ":lowercase"),
        ("remove-bidi-controls", ":remove-bidi-controls"),
        ("select-all", ":select-all"),
        ("cmd-select-all", ":select-all"),
        ("u", ":u"),
        ("undo", ":u"),
        ("cmd-undo", ":u"),
        ("redo", ":redo"),
        ("cmd-redo", ":redo"),
    ];
    for (language, usage, example, unknown) in [
        (Language::English, "Usage", "Example", "No help for"),
        (Language::SimplifiedChinese, "用法", "示例", "没有找到"),
    ] {
        let mut app = App::new(
            Settings {
                interface_language: language,
                ..Settings::default()
            },
            &[],
            None,
            None,
        );
        let original = "z\na\nb";
        app.tabs[0].buf = Buffer::from_text(original, &app.settings);
        let regions = app.buf().unwrap().regions().to_vec();
        let revision = app.buf().unwrap().revision();
        for (topic, command) in topics {
            let start = app.console.output.len();
            app.console.input = format!(":help {topic}");
            app.submit_console(&ctx);
            let mut output = app.console.output.iter().skip(start + 1);
            let description = output.next().expect("command description");
            assert!(!description.starts_with("console-help-"), "{topic}");
            let usage_line = output.next().unwrap();
            assert!(
                usage_line.starts_with(usage) && !usage_line.contains("cmd-"),
                "{topic}"
            );
            assert!(
                output.any(|line| line.starts_with(example) && line.contains(command)),
                "{topic}"
            );
        }
        app.console.input = ":help unknown".to_owned();
        app.submit_console(&ctx);
        assert!(app.console.output.back().unwrap().starts_with(unknown));
        assert_eq!(app.buf().unwrap().as_text(&app.settings), original);
        assert_eq!(app.buf().unwrap().revision(), revision);
        assert_eq!(app.buf().unwrap().regions(), regions);
        assert!(app.file_dialog().is_none());
    }
}

#[test]
fn console_loads_starlark_plugins_and_rejects_external_commands() {
    let ctx = Context::default();
    let settings = Settings {
        interface_language: crate::i18n::Language::English,
        ..Settings::default()
    };
    let mut app = App::new(settings, &[], None, None);
    let directory = tempfile::tempdir().unwrap();
    app.preferences_path = Some(directory.path().join("Preferences.json"));
    let plugins = directory.path().join("plugins");
    std::fs::create_dir(&plugins).unwrap();
    std::fs::write(
        plugins.join("text-tools.star"),
        r#"# Commands for the active document
def tidy():
    """Tidy the #inventory list.""" # Optional comment
    run("trim-lines")
    run('remove-blank-lines') # Ignore empty lines
    run("unique-lines")
    run("sort-lines")

def select_text():
    run("cmd-select-all")

def upper_all():
    run("remove-bidi-controls")
    run("select-all")
    run("uppercase")
"#,
    )
    .unwrap();
    std::fs::write(
        plugins.join("invalid.star"),
        "def trim():\n    run(\"cmd-trim-lines\")\ndef launch():\n    run(\"cmd-run-external\")\n",
    )
    .unwrap();
    std::fs::write(plugins.join("invalid-import.star"), "import os\n").unwrap();
    std::fs::write(
        plugins.join("ignored.py"),
        "def ignored():\n    run('select-all')\n",
    )
    .unwrap();
    app.tabs[0].buf = Buffer::from_text(" z \n\na\n z ", &app.settings);
    app.run(Cmd::ToggleConsole, &ctx);
    let submit = |app: &mut App, command: &str| {
        app.console.input = command.to_owned();
        app.submit_console(&ctx);
    };
    assert!(
        app.console
            .output
            .iter()
            .any(|line| line.contains("invalid.star") && line.contains("cmd-run-external"))
    );
    assert!(
        app.console
            .output
            .iter()
            .any(|line| line.contains("invalid-import.star"))
    );
    let start = app.console.output.len();
    submit(&mut app, ":help");
    assert!(app.console.output.iter().any(|line| line == "sort-lines"));
    assert!(
        app.console
            .output
            .iter()
            .skip(start)
            .all(|line| !line.contains("cmd-"))
    );
    assert!(
        app.console
            .output
            .iter()
            .any(|line| line == ":<first>,<last>sort")
    );
    assert!(
        app.console
            .output
            .iter()
            .any(|line| line == "tidy")
    );
    assert!(
        app.console
            .output
            .iter()
            .any(|line| line == "select_text")
    );
    assert!(
        !app.console
            .output
            .iter()
            .any(|line| line == "trim")
    );
    assert!(
        !app.console
            .output
            .iter()
            .any(|line| line == "launch")
    );
    frame(&mut app, &ctx, vec![]);
    frame(
        &mut app,
        &ctx,
        vec![
            Event::Text(":help ti".into()),
            key(Key::Tab, Modifiers::NONE),
        ],
    );
    assert_eq!(app.console.input, ":help tidy");
    let start = app.console.output.len();
    submit(&mut app, ":help :plugin.text-tools.tidy");
    let lines: Vec<_> = app.console.output.iter().skip(start).collect();
    assert_eq!(lines[1], "Tidy the #inventory list.");
    assert!(lines[2].starts_with("Usage") && lines[2].contains(":tidy"));
    assert!(lines[3].starts_with("Example") && lines[3].contains(":tidy"));
    assert_eq!(
        lines[5],
        "trim-lines → remove-blank-lines → unique-lines → sort-lines",
    );
    assert!(app.console.plugins.resolve("ignored").is_none());
    submit(&mut app, "plugin.invalid.launch");
    submit(&mut app, "cmd-run-external");
    assert!(app.overlay.is_none());
    assert_eq!(app.buf().unwrap().as_text(&app.settings), " z \n\na\n z ");
    app.tabs[0].locked = true;
    submit(&mut app, ":tidy");
    assert_eq!(app.buf().unwrap().as_text(&app.settings), " z \n\na\n z ");
    app.tabs[0].locked = false;
    submit(&mut app, "plugin.text-tools.tidy");
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "a\nz");
    submit(&mut app, "goto-line 2");
    assert_eq!(app.buf().unwrap().head(), Pt::new(1, 0));
    submit(&mut app, "stats");
    assert!(app.console.output.back().unwrap().contains("2 lines"));
    submit(&mut app, "plugin.text-tools.select_text");
    assert_eq!(app.buf().unwrap().selected_char_count(), 3);
    submit(&mut app, ":help dedup");
    assert!(app.console.output.iter().rev().take(5).any(|line| {
        line.contains("first occurrence") && line.contains("original order")
    }));
    assert_eq!(app.console.output.back().unwrap(), "trim-lines → unique-lines");

    app.tabs[0].buf = Buffer::from_text("Straße\u{202e}\nCafé", &app.settings);
    submit(&mut app, ":upper_all");
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "STRASSE\nCAFÉ");
    submit(&mut app, ":2");
    submit(&mut app, ":lowercase");
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "STRASSE\ncafé");
    submit(&mut app, ":u");
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "STRASSE\nCAFÉ");
}

#[test]
fn plugins_menu_runs_recipes_with_the_console_closed() {
    let ctx = Context::default();
    let settings = Settings {
        interface_language: crate::i18n::Language::English,
        ..Settings::default()
    };
    let mut app = App::new(settings, &[], None, None);
    app.tabs[0].buf = Buffer::from_text(" z \n\na\n z ", &app.settings);
    app.console.input = ":help ".to_owned();
    let click = |app: &mut App, label: &str| {
        let output = render_frame(app, &ctx, vec![]);
        let position = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == label => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        }).unwrap_or_else(|| panic!("missing menu label {label}"));
        output.drop_without_applying_deltas();
        frame(app, &ctx, vec![Event::PointerMoved(position)]);
        for pressed in [true, false] {
            frame(app, &ctx, vec![Event::PointerButton {
                pos: position,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
    };

    click(&mut app, "Plugins");
    click(&mut app, "Clean, Sort, and Deduplicate Lines");
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "a\nz");
    assert!(!app.console.open);
    assert_eq!(app.console.input, ":help ");
    assert!(app.console.output.iter().any(|line| line == "> :sort-unique"));
}

#[test]
fn starlark_plugins_commit_once_and_discard_failed_edits() {
    let ctx = Context::default();
    let mut app = App::new(Settings::default(), &[], None, None);
    let directory = tempfile::tempdir().unwrap();
    app.preferences_path = Some(directory.path().join("Preferences.json"));
    let plugins = directory.path().join("plugins");
    std::fs::create_dir(&plugins).unwrap();
    std::fs::write(
        plugins.join("labels.star"),
        r#"def organize():
    """整理标签列表。"""
    kept = []
    for raw in text().split("\n"):
        label = raw.strip()
        if label and label not in kept:
            kept.append(label)
    if "过期" in kept:
        kept.remove("过期")
    kept.append("待检查")
    replace_text("\n".join(kept) + "\n")
    run("select-all")
    run("uppercase")

def replace_selected():
    replace_selection(selection().lower())

def join_next():
    run("join-lines")

def broken():
    replace_text("partial")
    fail("script stopped")

def too_long():
    replace_text("partial")
    for i in range(1000000):
        pass
"#,
    )
    .unwrap();
    let original = "  Rust\n过期\nRust\nCafé\n";
    app.tabs[0].buf = Buffer::from_text(original, &app.settings);
    app.run(Cmd::ToggleConsole, &ctx);
    for command in [":broken", ":too_long"] {
        let revision = app.buf().unwrap().revision();
        app.console.input = command.to_owned();
        app.submit_console(&ctx);
        assert_eq!(app.buf().unwrap().revision(), revision);
        assert_eq!(app.buf().unwrap().plugin_text(), original);
        assert!(app.console.output.back().unwrap().contains(&command[1..]));
    }

    app.tabs[0].locked = true;
    app.console.input = ":organize".to_owned();
    app.submit_console(&ctx);
    assert_eq!(app.buf().unwrap().plugin_text(), original);
    app.tabs[0].locked = false;
    let revision = app.buf().unwrap().revision();
    app.console.input = ":organize".to_owned();
    app.submit_console(&ctx);
    assert_eq!(app.buf().unwrap().plugin_text(), "RUST\nCAFÉ\n待检查\n");
    assert_eq!(app.buf().unwrap().revision(), revision + 1);

    app.tabs[0].buf.set_regions(vec![Region::sel(Pt::new(1, 0), Pt::new(1, 4))]);
    app.console.input = ":replace_selected".to_owned();
    app.submit_console(&ctx);
    assert_eq!(app.buf().unwrap().plugin_text(), "RUST\ncafé\n待检查\n");
    app.console.input = ":u".to_owned();
    app.submit_console(&ctx);
    assert_eq!(app.buf().unwrap().plugin_text(), "RUST\nCAFÉ\n待检查\n");
    app.console.input = ":u".to_owned();
    app.submit_console(&ctx);
    assert_eq!(app.buf().unwrap().plugin_text(), original);
    assert!(!app.buf().unwrap().dirty);

    app.tabs[0].buf = Buffer::from_text("first\nlast\n", &app.settings);
    app.console.input = ":join_next".to_owned();
    app.submit_console(&ctx);
    assert_eq!(app.buf().unwrap().plugin_text(), "first last\n");
    app.console.input = ":u".to_owned();
    app.submit_console(&ctx);
    assert_eq!(app.buf().unwrap().plugin_text(), "first\nlast\n");
}

#[test]
fn bundled_cleanup_plugins_preserve_indentation_and_undo_individually() {
    let ctx = Context::default();
    let mut app = App::new(Settings::default(), &[], None, None);
    let original = "  Café \t\n\n \t\n\n\t下一行\t\n\n\n";
    app.tabs[0].buf = Buffer::from_text(original, &app.settings);
    let submit = |app: &mut App, command: &str| {
        app.console.input = command.to_owned();
        app.submit_console(&ctx);
    };

    submit(&mut app, ":rtrim");
    let trimmed = "  Café\n\n\n\n\t下一行\n\n\n";
    assert_eq!(app.buf().unwrap().plugin_text(), trimmed);
    submit(&mut app, ":squeeze");
    assert_eq!(app.buf().unwrap().plugin_text(), "  Café\n\n\t下一行\n\n");
    submit(&mut app, ":u");
    assert_eq!(app.buf().unwrap().plugin_text(), trimmed);
    submit(&mut app, ":u");
    assert_eq!(app.buf().unwrap().plugin_text(), original);

    app.tabs[0].buf = Buffer::from_text("A\n \n\t\nB", &app.settings);
    submit(&mut app, ":squeeze");
    assert_eq!(app.buf().unwrap().plugin_text(), "A\n \nB");
}

#[test]
fn bundled_reports_work_in_read_only_documents() {
    let ctx = Context::default();
    let settings = Settings {
        interface_language: crate::i18n::Language::English,
        ..Settings::default()
    };
    let mut app = App::new(settings, &[], None, None);
    let original = "Café\n Rust\n Rust\nCafé\ncafé\n \n Rust";
    app.tabs[0].buf = Buffer::from_text(original, &app.settings);
    app.tabs[0].locked = true;
    let regions = vec![Region::sel(Pt::default(), Pt::new(6, 0))];
    app.tabs[0].buf.set_regions(regions.clone());
    let revision = app.buf().unwrap().revision();
    let submit = |app: &mut App, command: &str| {
        app.console.input = command.to_owned();
        app.submit_console(&ctx);
    };

    app.run(Cmd::RunPlugin("plugin.built_in.line_freq".into()), &ctx);
    assert!(app.console.open);
    assert_eq!(
        app.console.output.iter().rev().nth(1).unwrap(),
        "2\t\" Rust\""
    );
    assert_eq!(app.console.output.back().unwrap(), "2\t\"Café\"");
    assert_eq!(app.buf().unwrap().regions(), regions);
    assert_eq!(app.buf().unwrap().revision(), revision);
    assert_eq!(app.buf().unwrap().plugin_text(), original);

    let table = "Item\tCount\tNotes\n\nPens\t3\t\nPencils\t7\n\t\t\nPaper\t5\tA4\tExtra\n";
    app.tabs[0].buf = Buffer::from_text(table, &app.settings);
    app.console.input = ":tsv-ch".to_owned();
    assert!(app.console.complete(app.locale));
    assert_eq!(app.console.input, ":tsv-check");
    submit(&mut app, ":tsv-check");
    let lines: Vec<_> = app
        .console
        .output
        .iter()
        .rev()
        .take(3)
        .map(String::as_str)
        .collect();
    assert_eq!(
        lines,
        [
            "Rows: 5 | Expected columns: 3 | Mismatched rows: 2",
            "Line 6: expected 3 columns, found 4.",
            "Line 4: expected 3 columns, found 2.",
        ]
    );
    assert_eq!(app.buf().unwrap().plugin_text(), table);
    assert!(!app.buf().unwrap().dirty);

    submit(&mut app, ":help tsv-check");
    assert!(app.console.output.iter().rev().take(3).any(|line| {
        line.contains("Empty fields count as columns")
    }));
    assert!(app.console.output.back().unwrap().contains(":tsv-check"));
}

#[test]
fn bundled_tsv_commands_share_help_completion_and_undo() {
    let ctx = Context::default();
    let settings = Settings {
        interface_language: crate::i18n::Language::English,
        ..Settings::default()
    };
    let mut app = App::new(settings, &[], None, None);
    let source = "Name\tCount\tGroup\r\nA\t10\tblue\r\nB\t2\tblue\r\nC\t2.0\t\r\nD\t\tgreen\r\n";
    app.tabs[0].buf = Buffer::from_text(source, &app.settings);
    let submit = |app: &mut App, command: &str| {
        app.console.input = command.to_owned();
        app.submit_console(&ctx);
    };

    app.console.input = "tsv-".into();
    assert!(!app.console.complete(app.locale));
    assert_eq!(
        app.console.output.back().unwrap(),
        "tsv-check  tsv-cut  tsv-freq  tsv-sort"
    );
    for (prefix, name, examples) in [
        ("tsv-cu", "tsv-cut", &["tsv-cut 2", "tsv-cut 1 3", "tsv-cut 3 1"][..]),
        ("tsv-so", "tsv-sort", &["tsv-sort 3", "tsv-sort 2 --no-header"]),
        ("tsv-fr", "tsv-freq", &["tsv-freq 2", "tsv-freq 1 --no-header"]),
        ("md-ta", "md-table", &["md-table"]),
    ] {
        app.console.input = prefix.into();
        assert!(app.console.complete(app.locale));
        assert_eq!(app.console.input.trim_end(), name);
        assert_eq!(app.console.input.ends_with(' '), name != "md-table");
        app.console.output.clear();
        submit(&mut app, &format!("help {name}"));
        let displayed: Vec<_> = app.console.output.iter()
            .filter_map(|line| line.strip_prefix("Example: :"))
            .collect();
        assert_eq!(displayed, examples);
    }
    app.run(Cmd::RunPlugin("plugin.built_in.tsv_cut".into()), &ctx);
    assert!(app.console.open);
    assert_eq!(app.console.input, "tsv-cut ");

    for (command, expected) in [
        ("tsv-cut 3 1", "Group\tName\r\nblue\tA\r\nblue\tB\r\n\tC\r\ngreen\tD\r\n"),
        (
            ":tsv-sort 2",
            "Name\tCount\tGroup\r\nB\t2\tblue\r\nC\t2.0\t\r\nA\t10\tblue\r\nD\t\tgreen\r\n",
        ),
    ] {
        submit(&mut app, command);
        assert_eq!(app.buf().unwrap().as_text(&app.settings), expected, "{command}");
        submit(&mut app, ":u");
        assert_eq!(app.buf().unwrap().as_text(&app.settings), source);
    }

    app.tabs[0].locked = true;
    let revision = app.buf().unwrap().revision();
    submit(&mut app, "tsv-freq 3");
    let counts: Vec<_> = app
        .console
        .output
        .iter()
        .rev()
        .take(4)
        .map(String::as_str)
        .collect();
    assert_eq!(counts, ["1\t\"green\"", "1\t\"\"", "2\t\"blue\"", "Count\tValue"]);
    assert_eq!(app.buf().unwrap().as_text(&app.settings), source);
    assert_eq!(app.buf().unwrap().revision(), revision);

    app.tabs[0].locked = false;
    app.tabs[0].buf = Buffer::from_text("z\t9007199254740993\na\t9007199254740992", &app.settings);
    submit(&mut app, "tsv-sort 2 --no-header");
    assert_eq!(
        app.buf().unwrap().plugin_text(),
        "a\t9007199254740992\nz\t9007199254740993"
    );
    submit(&mut app, "tsv-freq 1 --no-header");
    assert!(app.console.output.iter().rev().take(3).any(|line| line == "1\t\"a\""));

    app.tabs[0].buf = Buffer::from_text("Name\tCount\na\tN/A\nz\t5\n", &app.settings);
    submit(&mut app, "tsv-sort 2");
    assert_eq!(app.buf().unwrap().plugin_text(), "Name\tCount\nz\t5\na\tN/A\n");
    let revision = app.buf().unwrap().revision();
    submit(&mut app, "tsv-cut 3");
    assert!(app.console.output.back().unwrap().contains("Column 3 is outside"));
    assert_eq!(app.buf().unwrap().revision(), revision);

    let malformed = "Name\tCount\nz\n";
    app.tabs[0].buf = Buffer::from_text(malformed, &app.settings);
    submit(&mut app, "tsv-sort 2");
    assert!(app.console.output.back().unwrap().contains("Line 2: expected 2 columns"));
    assert_eq!(app.buf().unwrap().plugin_text(), malformed);
    assert!(!app.buf().unwrap().dirty);
}

#[test]
fn bundled_markdown_table_replaces_only_one_selection() {
    let ctx = Context::default();
    let mut app = App::new(Settings::default(), &[], None, None);
    let source = "Intro\n\nName\tNotes\na|b\tC:\\temp\n\nOutro\n";
    app.tabs[0].buf = Buffer::from_text(source, &app.settings);
    app.tabs[0].buf.set_regions(vec![Region::sel(Pt::new(2, 0), Pt::new(4, 0))]);
    app.run(Cmd::RunPlugin("plugin.built_in.md_table".into()), &ctx);
    assert_eq!(
        app.buf().unwrap().plugin_text(),
        "Intro\n\n| Name | Notes |\n| --- | --- |\n| a\\|b | C:\\\\temp |\n\nOutro\n"
    );
    app.console.input = ":u".into();
    app.submit_console(&ctx);
    assert_eq!(app.buf().unwrap().plugin_text(), source);

    let regions = vec![
        Region::sel(Pt::new(2, 0), Pt::new(2, 10)),
        Region::sel(Pt::new(3, 0), Pt::new(3, 11)),
    ];
    app.tabs[0].buf.set_regions(regions.clone());
    app.console.input = "md-table".into();
    app.submit_console(&ctx);
    assert!(app.console.output.back().unwrap().contains("Select one contiguous range"));
    assert_eq!(app.buf().unwrap().plugin_text(), source);
    assert_eq!(app.buf().unwrap().regions(), regions);

    app.tabs[0].buf = Buffer::from_text("Name\tNotes\nA\t", &app.settings);
    app.console.input = "md-table".into();
    app.submit_console(&ctx);
    assert_eq!(app.buf().unwrap().plugin_text(), "| Name | Notes |\n| --- | --- |\n| A |  |");
}

#[test]
fn example_plugins_report_without_editing() {
    let ctx = Context::default();
    let directory = tempfile::tempdir().unwrap();
    let mut app = App::new(Settings::default(), &[], None, None);
    app.preferences_path = Some(directory.path().join("Preferences.json"));
    let plugins = directory.path().join("plugins");
    std::fs::create_dir(&plugins).unwrap();
    for (name, source) in [
        (
            "text-stats.star",
            include_str!("../../examples/plugins/text-stats.star"),
        ),
        ("fasta.star", include_str!("../../examples/plugins/fasta.star")),
    ] {
        std::fs::write(plugins.join(name), source).unwrap();
    }
    assert!(app.refresh_plugins());
    let submit = |app: &mut App, command: &str| {
        app.console.input = command.to_owned();
        app.submit_console(&ctx);
    };
    let original = "Rust rust\n\nCafé\nignored";
    app.tabs[0].buf = Buffer::from_text(original, &app.settings);
    let regions = vec![Region::sel(Pt::default(), Pt::new(2, 4))];
    app.tabs[0].buf.set_regions(regions.clone());
    app.tabs[0].locked = true;
    let revision = app.buf().unwrap().revision();
    app.run(Cmd::RunPlugin("plugin.text-stats.word_count".into()), &ctx);
    assert!(app.console.open);
    assert_eq!(
        app.console.output.back().unwrap(),
        "Words: 3 | Nonblank lines: 2"
    );
    submit(&mut app, ":word_freq");
    assert_eq!(app.console.output.iter().rev().nth(1).unwrap(), "2\trust");
    assert_eq!(app.console.output.back().unwrap(), "1\tcafé");
    submit(&mut app, "word_freq 1");
    assert_eq!(app.console.output.iter().rev().nth(1).unwrap(), "> word_freq 1");
    assert_eq!(app.console.output.back().unwrap(), "2\trust");
    assert_eq!(app.buf().unwrap().plugin_text(), original);
    assert_eq!(app.buf().unwrap().regions(), regions);
    assert_eq!(app.buf().unwrap().revision(), revision);

    let original = ">sample-1 description\nA C\nGT\n\n>sample-2\nAAC\n";
    app.tabs[0].buf = Buffer::from_text(original, &app.settings);
    submit(&mut app, ":fasta.fasta_stats");
    assert_eq!(
        app.console.output.back().unwrap(),
        "Records: 2 | Total: 7 | Shortest: 3 | Longest: 4"
    );
    submit(&mut app, ":fasta.fasta_lengths");
    assert_eq!(app.console.output.iter().rev().nth(2).unwrap(), "ID\tLength");
    assert_eq!(app.console.output.iter().rev().nth(1).unwrap(), "sample-1\t4");
    assert_eq!(app.console.output.back().unwrap(), "sample-2\t3");
    assert_eq!(app.buf().unwrap().plugin_text(), original);
    assert!(!app.buf().unwrap().dirty);

    let malformed = ">missing-sequence\n>another\nAC\n";
    app.tabs[0].buf = Buffer::from_text(malformed, &app.settings);
    submit(&mut app, ":fasta.fasta_stats");
    assert!(app.console.output.back().unwrap().contains("Empty FASTA record"));
    assert_eq!(app.buf().unwrap().plugin_text(), malformed);
}

#[test]
fn example_plugins_load_text_tools_from_the_user_folder() {
    let ctx = Context::default();
    let directory = tempfile::tempdir().unwrap();
    let mut app = App::new(Settings::default(), &[], None, None);
    app.preferences_path = Some(directory.path().join("Preferences.json"));
    let plugins = directory.path().join("plugins");
    std::fs::create_dir(&plugins).unwrap();
    std::fs::write(
        plugins.join("text-tools.star"),
        include_str!("../../examples/plugins/text-tools.star"),
    )
    .unwrap();
    assert!(app.refresh_plugins());
    let submit = |app: &mut App, command: &str| {
        app.console.input = command.to_owned();
        app.submit_console(&ctx);
    };

    let source = "// TODO: Café\r\n\r\n  # FIXME: 调整\r\n";
    app.tabs[0].buf = Buffer::from_text(source, &app.settings);
    app.tabs[0].locked = true;
    app.run(Cmd::RunPlugin("plugin.text-tools.todo_list".into()), &ctx);
    assert_eq!(app.console.output.iter().rev().nth(1).unwrap(), "1\tTODO: Café");
    assert_eq!(app.console.output.back().unwrap(), "3\tFIXME: 调整");
    submit(&mut app, "todo_list 1");
    assert_eq!(app.console.output.iter().rev().nth(1).unwrap(), "1\tTODO: Café");
    assert_eq!(app.console.output.back().unwrap(), "Showing 1 of 2 matching lines");
    assert_eq!(app.buf().unwrap().as_text(&app.settings), source);
    assert!(!app.buf().unwrap().dirty);
    app.tabs[0].locked = false;

    app.console.input = "number_li".into();
    assert!(app.console.complete(app.locale));
    assert_eq!(app.console.input, "number_lines ");
    app.console.output.clear();
    assert!(!app.console.complete(app.locale));
    let tab_help = app.console.output.clone();
    for (index, example) in [":number_lines 100", ":number_lines 0", ":number_lines"].into_iter().enumerate() {
        assert!(tab_help.iter().rev().nth(index).unwrap().ends_with(example));
    }
    app.console.output.clear();
    submit(&mut app, "help number_lines");
    assert_eq!(app.console.output.pop_front().as_deref(), Some("> help number_lines"));
    assert!(tab_help.iter().any(|line| line.ends_with(":number_lines [start]")));
    assert_eq!(app.console.output, tab_help);
    submit(&mut app, "number_lines");
    assert_eq!(
        app.buf().unwrap().as_text(&app.settings),
        "1\t// TODO: Café\r\n2\t\r\n3\t  # FIXME: 调整\r\n"
    );
    submit(&mut app, ":u");
    assert_eq!(app.buf().unwrap().as_text(&app.settings), source);
    submit(&mut app, "number_lines 100");
    assert_eq!(
        app.buf().unwrap().as_text(&app.settings),
        "100\t// TODO: Café\r\n101\t\r\n102\t  # FIXME: 调整\r\n"
    );
    let revision = app.buf().unwrap().revision();
    submit(&mut app, "number_lines -1");
    assert!(app.console.output.iter().any(|line| line.contains("Expected a non-negative starting number")));
    assert_eq!(app.buf().unwrap().revision(), revision);

    app.tabs[0].buf = Buffer::from_text(" apple \n\n banana\n梨", &app.settings);
    submit(&mut app, "join_comma");
    assert_eq!(app.buf().unwrap().plugin_text(), "apple, banana, 梨");
}

#[test]
fn example_plugins_run_line_and_name_commands() {
    let ctx = Context::default();
    let directory = tempfile::tempdir().unwrap();
    let mut app = App::new(Settings::default(), &[], None, None);
    app.preferences_path = Some(directory.path().join("Preferences.json"));
    let plugins = directory.path().join("plugins");
    std::fs::create_dir(&plugins).unwrap();
    for (name, source) in [
        ("line-tools.star", include_str!("../../examples/plugins/line-tools.star")),
        ("name-tools.star", include_str!("../../examples/plugins/name-tools.star")),
    ] {
        std::fs::write(plugins.join(name), source).unwrap();
    }
    assert!(app.refresh_plugins());
    let submit = |app: &mut App, command: &str| {
        app.console.input = command.to_owned();
        app.submit_console(&ctx);
    };

    let source = "图10\r\n图2\r\n图02\r\n图02\r\n图2\r\n\r\n";
    app.tabs[0].buf = Buffer::from_text(source, &app.settings);
    for (command, expected) in [
        ("reverse_lines", "\r\n图2\r\n图02\r\n图02\r\n图2\r\n图10\r\n"),
        ("uniq_adjacent", "图10\r\n图2\r\n图02\r\n图2\r\n\r\n"),
        ("sort_natural", "\r\n图2\r\n图02\r\n图02\r\n图2\r\n图10\r\n"),
    ] {
        submit(&mut app, command);
        assert_eq!(app.buf().unwrap().as_text(&app.settings), expected, "{command}");
        submit(&mut app, ":u");
        assert_eq!(app.buf().unwrap().as_text(&app.settings), source);
    }
    app.tabs[0].buf = Buffer::from_text("file10b2\nfile2b10\nfile2b3", &app.settings);
    submit(&mut app, "sort_natural desc");
    assert_eq!(app.buf().unwrap().plugin_text(), "file10b2\nfile2b10\nfile2b3");
    app.tabs[0].buf = Buffer::from_text("Café\nCAFÉ\nother\ncafé\n", &app.settings);
    submit(&mut app, "uniq_adjacent ignore-case");
    assert_eq!(app.buf().unwrap().plugin_text(), "Café\nother\ncafé\n");

    let label = "ÉtatHTTP2Server_name";
    let source = format!("prefix {label} suffix\nother");
    app.tabs[0].buf = Buffer::from_text(&source, &app.settings);
    let region = Region::sel(Pt::new(0, 7), Pt::new(0, 7 + label.chars().count()));
    for (command, formatted) in [
        ("snake_case", "état_http2_server_name"),
        ("kebab_case", "état-http2-server-name"),
        ("camel_case", "étatHttp2ServerName"),
    ] {
        app.tabs[0].buf.set_regions(vec![region.clone()]);
        app.run(Cmd::RunPlugin(format!("plugin.name-tools.{command}")), &ctx);
        assert_eq!(app.buf().unwrap().plugin_text(), format!("prefix {formatted} suffix\nother"));
        submit(&mut app, ":u");
        assert_eq!(app.buf().unwrap().plugin_text(), source);
    }

    let revision = app.buf().unwrap().revision();
    for regions in [
        vec![Region::sel(Pt::new(0, 7), Pt::new(1, 5))],
        vec![region, Region::sel(Pt::new(1, 0), Pt::new(1, 5))],
        vec![Region::sel(Pt::default(), Pt::default())],
    ] {
        app.tabs[0].buf.set_regions(regions.clone());
        submit(&mut app, "snake_case");
        assert!(app.console.output.back().unwrap().contains("Select a name or phrase on one line"));
        assert_eq!(app.buf().unwrap().regions(), regions);
        assert_eq!(app.buf().unwrap().revision(), revision);
    }

    app.console.input = "help kebab_ca".into();
    assert!(app.console.complete(app.locale));
    app.submit_console(&ctx);
    assert!(app.console.output.back().unwrap().ends_with(":kebab_case"));
}

#[test]
fn example_plugins_required_arguments_use_the_same_command_in_help_menu_and_console() {
    let ctx = Context::default();
    let directory = tempfile::tempdir().unwrap();
    let mut app = App::new(Settings::default(), &[], None, None);
    app.preferences_path = Some(directory.path().join("Preferences.json"));
    let plugins = directory.path().join("plugins");
    std::fs::create_dir(&plugins).unwrap();
    std::fs::write(
        plugins.join("words.star"),
        r#"def echo_words():
    """Display the words passed to this command.
    Usage: <word> [word ...]
    Example: hello
    Example: hello 世界
    """
    print("|".join(args()))
"#,
    )
    .unwrap();
    assert!(app.refresh_plugins());

    app.run(Cmd::RunPlugin("plugin.words.echo_words".into()), &ctx);
    assert!(app.console.open);
    assert_eq!(app.console.input, "echo_words ");
    assert!(app.console.output.iter().rev().nth(1).unwrap().ends_with(":echo_words hello"));
    assert!(app.console.output.back().unwrap().ends_with(":echo_words hello 世界"));
    app.submit_console(&ctx);
    assert!(app.console.output.back().unwrap().ends_with(":echo_words hello 世界"));
    app.console.input = "echo_words   hello  世界".into();
    app.submit_console(&ctx);
    assert_eq!(app.console.output.back().unwrap(), "hello|世界");
}

#[test]
fn bundled_fasta_reports_have_help_and_preserve_the_document() {
    let ctx = Context::default();
    let settings = Settings {
        interface_language: crate::i18n::Language::English,
        ..Settings::default()
    };
    let mut app = App::new(settings, &[], None, None);
    let source = ">sample-1 description\nA c\nGN\n\n>sample-2\nGUR\n";
    app.tabs[0].buf = Buffer::from_text(source, &app.settings);
    let regions = vec![Region::sel(Pt::default(), Pt::new(2, 1))];
    app.tabs[0].buf.set_regions(regions.clone());
    app.tabs[0].locked = true;
    let revision = app.buf().unwrap().revision();
    let submit = |app: &mut App, command: &str| {
        app.console.input = command.to_owned();
        app.submit_console(&ctx);
    };

    for (command, output) in [
        ("fasta_stats", "Records: 2 | Total: 7 | Shortest: 3 | Longest: 4"),
        ("fasta_lengths", "sample-2\t3"),
        ("fasta_count", "A: 1 | C: 1 | G: 2 | T: 0 | U: 1 | N: 1 | Other: 1"),
        ("fasta_gc", "GC: 60.00% (3/5)"),
    ] {
        submit(&mut app, command);
        assert_eq!(app.console.output.back().unwrap(), output);
    }
    assert_eq!(app.buf().unwrap().plugin_text(), source);
    assert_eq!(app.buf().unwrap().regions(), regions);
    assert_eq!(app.buf().unwrap().revision(), revision);

    for (name, example) in [
        ("fasta_stats", "fasta_stats"),
        ("fasta_lengths", "fasta_lengths"),
        ("fasta_count", "fasta_count"),
        ("fasta_gc", "fasta_gc"),
        ("fasta_table", "fasta_table"),
        ("fasta_revcomp", "fasta_revcomp rna"),
        ("fasta_wrap", "fasta_wrap 120"),
        ("fasta_filter", "fasta_filter 100 1000"),
        ("fastq_stats", "fastq_stats"),
    ] {
        submit(&mut app, &format!("help {name}"));
        let example_line = app.console.output.back().unwrap();
        assert!(example_line.starts_with("Example") && example_line.ends_with(example));
    }
    app.console.input = "fasta_fil".into();
    assert!(app.console.complete(app.locale));
    assert_eq!(app.console.input, "fasta_filter ");
}

#[test]
fn bundled_fasta_table_converts_all_records_in_one_edit() {
    let ctx = Context::default();
    let mut app = App::new(Settings::default(), &[], None, None);
    let source = ">sample-1 description\r\nA c\r\nGN\r\n>sample-2\r\nGUR\r\n>sample-3\r\nNN\r\n";
    app.tabs[0].buf = Buffer::from_text(source, &app.settings);
    let submit = |app: &mut App, command: &str| {
        app.console.input = command.to_owned();
        app.submit_console(&ctx);
    };

    app.run(Cmd::RunPlugin("plugin.built_in.fasta_table".into()), &ctx);
    assert_eq!(
        app.buf().unwrap().as_text(&app.settings),
        "ID\tLength\tGC (%)\r\nsample-1\t4\t66.67\r\nsample-2\t3\t50.00\r\nsample-3\t2\tNA\r\n"
    );
    submit(&mut app, ":u");
    assert_eq!(app.buf().unwrap().as_text(&app.settings), source);

    let many: String = (0..410).map(|i| format!(">record-{i}\nAC\n")).collect();
    app.tabs[0].buf = Buffer::from_text(many.trim_end_matches('\n'), &app.settings);
    submit(&mut app, "fasta_table");
    let table = app.buf().unwrap().plugin_text();
    assert_eq!(table.lines().count(), 411);
    assert!(table.ends_with("record-409\t2\t50.00"));

    let malformed = ">valid\nAC\n>invalid\nPEP\n";
    app.tabs[0].buf = Buffer::from_text(malformed, &app.settings);
    submit(&mut app, "fasta_table");
    assert!(app.console.output.back().unwrap().contains("Invalid nucleotide"));
    assert_eq!(app.buf().unwrap().plugin_text(), malformed);
    assert!(!app.buf().unwrap().dirty);
}

#[test]
fn bundled_fasta_edits_keep_whole_records_and_undo_once() {
    let ctx = Context::default();
    let mut app = App::new(Settings::default(), &[], None, None);
    let submit = |app: &mut App, command: &str| {
        app.console.input = command.to_owned();
        app.submit_console(&ctx);
    };
    let source = ">dna description\r\nAa\r\nCRy\r\n>rna description\r\naUg\r\n";
    app.tabs[0].buf = Buffer::from_text(source, &app.settings);
    for (command, expected) in [
        ("fasta_revcomp", ">dna description\r\nrY\r\nGtT\r\n>rna description\r\ncAu\r\n"),
        ("fasta_wrap 2", ">dna description\r\nAa\r\nCR\r\ny\r\n>rna description\r\naU\r\ng\r\n"),
        ("fasta_filter 3 3", ">rna description\r\naUg\r\n"),
    ] {
        submit(&mut app, command);
        assert_eq!(app.buf().unwrap().as_text(&app.settings), expected, "{command}");
        submit(&mut app, ":u");
        assert_eq!(app.buf().unwrap().as_text(&app.settings), source, "{command}");
    }
    for command in ["fasta_wrap 0", "fasta_filter 6", "fasta_filter 5 3", "fasta_revcomp dna"] {
        let revision = app.buf().unwrap().revision();
        submit(&mut app, command);
        assert_eq!(app.buf().unwrap().as_text(&app.settings), source, "{command}");
        assert_eq!(app.buf().unwrap().revision(), revision, "{command}");
    }
    app.run(Cmd::RunPlugin("plugin.built_in.fasta_filter".into()), &ctx);
    assert!(app.console.open);
    assert_eq!(app.console.input, "fasta_filter ");
    assert_eq!(app.buf().unwrap().as_text(&app.settings), source);
    frame(&mut app, &ctx, vec![]);
    frame(&mut app, &ctx, vec![Event::Text("3 3".into())]);
    assert_eq!(app.console.input, "fasta_filter 3 3");

    app.tabs[0].buf = Buffer::from_text(">keep\nAC\n\n>drop\nACGT", &app.settings);
    submit(&mut app, "fasta_filter 2 2");
    assert_eq!(app.buf().unwrap().plugin_text(), ">keep\nAC");

    let rna_without_u = ">rna\nAAC";
    app.tabs[0].buf = Buffer::from_text(rna_without_u, &app.settings);
    submit(&mut app, ":fasta_revcomp rna");
    assert_eq!(app.buf().unwrap().plugin_text(), ">rna\nGUU");
    submit(&mut app, ":u");
    app.tabs[0].locked = true;
    submit(&mut app, "fasta_wrap 1");
    assert_eq!(app.buf().unwrap().plugin_text(), rna_without_u);

    let source = format!(">long\n{}", "ACT".repeat(100_000));
    app.tabs[0].locked = false;
    app.tabs[0].buf = Buffer::from_text(&source, &app.settings);
    submit(&mut app, "fasta_revcomp");
    assert!(
        app.buf().unwrap().plugin_text() == format!(">long\n{}", "AGT".repeat(100_000)),
        "{}",
        app.console.output.back().unwrap()
    );
}

#[test]
fn bundled_fastq_stats_validate_wrapped_quality_and_leave_input_intact() {
    let ctx = Context::default();
    let mut app = App::new(Settings::default(), &[], None, None);
    for (content, expected) in [
        ("@a description\nAC\nGT\n+a\n@!\n+#\n@b\nACG\n+\nIII",
         "Reads: 2 | Total: 7 | Shortest: 3 | Longest: 4 | Mean: 3.50"),
        ("@a\nAC\n+\n!", "Incomplete FASTQ record: a"),
        ("@a\nAC\n+\n!!!\n", "FASTQ sequence and quality lengths differ: a"),
        ("@a\nAC\n+wrong\n!!\n", "FASTQ identifier after + does not match: a"),
        ("@a\nAC\n+\n! \n", "Invalid FASTQ quality on line 4"),
    ] {
        app.tabs[0].buf = Buffer::from_text(content, &app.settings);
        app.tabs[0].locked = true;
        app.console.input = "fastq_stats".into();
        app.submit_console(&ctx);
        let output = app.console.output.back().unwrap();
        assert!(output.contains(expected), "{output}");
        assert_eq!(app.buf().unwrap().plugin_text(), content);
        assert!(!app.buf().unwrap().dirty);
    }
    let content = format!("@read\n{}\n+\n{}\n", "ACT".repeat(50), "I".repeat(150)).repeat(1000);
    app.tabs[0].buf = Buffer::from_text(&content, &app.settings);
    app.console.input = "fastq_stats".into();
    app.submit_console(&ctx);
    assert_eq!(
        app.console.output.back().unwrap(),
        "Reads: 1000 | Total: 150000 | Shortest: 150 | Longest: 150 | Mean: 150.00"
    );
}

#[test]
fn plugin_print_output_is_bounded_and_published_only_on_success() {
    let ctx = Context::default();
    let directory = tempfile::tempdir().unwrap();
    let mut app = App::new(Settings::default(), &[], None, None);
    app.preferences_path = Some(directory.path().join("Preferences.json"));
    let plugins = directory.path().join("plugins");
    std::fs::create_dir(&plugins).unwrap();
    std::fs::write(plugins.join("report.star"), r#"
def report():
    print("first\nsecond")

def failed_report():
    print("partial report")
    replace_text("partial edit")
    fail("report failed")

def too_many_lines():
    print("line\n" * 400)

def too_many_bytes():
    print("é" * 32768)
"#).unwrap();
    app.run(Cmd::ToggleConsole, &ctx);
    app.tabs[0].buf = Buffer::from_text("original", &app.settings);
    for (command, error) in [
        (":failed_report", "report failed"),
        (":too_many_lines", "Plugin output exceeds"),
        (":too_many_bytes", "Plugin output exceeds"),
    ] {
        app.console.output.clear();
        app.console.input = command.to_owned();
        app.submit_console(&ctx);
        assert_eq!(app.console.output.len(), 2);
        assert!(app.console.output.back().unwrap().contains(error));
        assert_eq!(app.buf().unwrap().plugin_text(), "original");
    }
    app.console.input = ":report".to_owned();
    app.submit_console(&ctx);
    assert_eq!(app.console.output.iter().rev().nth(1).unwrap(), "first");
    assert_eq!(app.console.output.back().unwrap(), "second");
}

#[test]
fn reloading_plugins_updates_commands_and_read_only_availability() {
    let ctx = Context::default();
    let mut app = App::new(Settings::default(), &[], None, None);
    let directory = tempfile::tempdir().unwrap();
    app.preferences_path = Some(directory.path().join("Preferences.json"));
    let plugins = directory.path().join("plugins");
    std::fs::create_dir(&plugins).unwrap();
    let file = plugins.join("tools.star");
    std::fs::write(&file, "def select():\n    run(\"select-all\")\n").unwrap();
    let select = Cmd::RunPlugin("plugin.tools.select".to_owned());
    let clean = Cmd::RunPlugin("plugin.built_in.clean".to_owned());
    app.run(Cmd::ReloadPlugins, &ctx);
    assert!(app.available_command(&select) && app.available_command(&clean));

    app.tabs[0].locked = true;
    assert!(app.available_command(&select) && !app.available_command(&clean));
    std::fs::remove_file(file).unwrap();
    app.run(Cmd::ReloadPlugins, &ctx);
    assert!(!app.available_command(&select));
    app.tabs[0].locked = false;
    assert!(app.available_command(&clean));
    assert!(!app.console.open);
}

#[test]
fn plugin_aliases_keep_reserved_commands_and_report_ambiguous_names() {
    let ctx = Context::default();
    let settings = Settings {
        interface_language: crate::i18n::Language::English,
        ..Settings::default()
    };
    let mut app = App::new(settings, &[], None, None);
    let dir = tempfile::tempdir().unwrap();
    app.preferences_path = Some(dir.path().join("Preferences.json"));
    let plugins = dir.path().join("plugins");
    std::fs::create_dir(&plugins).unwrap();
    std::fs::write(
        plugins.join("one.star"),
        "def tidy():\n    run('trim-lines')\ndef sort():\n    run('select-all')\ndef clean():\n    run('select-all')\n",
    ).unwrap();
    std::fs::write(plugins.join("two.star"), "def tidy():\n    run('remove-blank-lines')\n").unwrap();
    app.run(Cmd::ReloadPlugins, &ctx);

    let submit = |app: &mut App, command: &str| {
        app.console.input = command.to_owned();
        app.submit_console(&ctx);
    };
    app.tabs[0].buf = Buffer::from_text(" z \n\na", &app.settings);
    for command in [":tidy", ":help tidy"] {
        submit(&mut app, command);
        let output = app.console.output.back().unwrap();
        assert!(output.contains(":one.tidy") && output.contains(":two.tidy"));
        assert_eq!(app.buf().unwrap().as_text(&app.settings), " z \n\na");
    }
    app.console.input = ":ti".to_owned();
    assert!(!app.console.complete(app.locale));
    assert_eq!(app.console.output.back().unwrap(), ":one.tidy  :two.tidy");
    assert_eq!(app.console.plugins.resolve("clean"), Some("plugin.built_in.clean"));
    assert_eq!(app.console.plugins.resolve("sort"), None);
    submit(&mut app, ":one.sort");
    assert_eq!(app.buf().unwrap().selected_char_count(), 6);
    app.tabs[0].buf.set_regions(vec![Region::caret(Pt::default())]);
    submit(&mut app, ":clean");
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "z\na");

    std::fs::remove_file(plugins.join("two.star")).unwrap();
    app.run(Cmd::ReloadPlugins, &ctx);
    app.console.input = ":ti".to_owned();
    assert!(app.console.complete(app.locale));
    assert_eq!(app.console.input, ":tidy");
    app.console.input = ":plugin.one.t".to_owned();
    assert!(app.console.complete(app.locale));
    assert_eq!(app.console.input, ":plugin.one.tidy");
}

fn render_frame(app: &mut App, ctx: &Context, events: Vec<Event>) -> egui::FullOutput {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 700.0))),
        events,
        ..Default::default()
    };
    ctx.run_ui(input, |ui| {
        app.process_input(ctx);
        view::paint(app, ui);
    })
}

fn key(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

fn tap_tab(modifiers: Modifiers) -> Vec<Event> {
    [true, false]
        .into_iter()
        .map(|pressed| Event::Key {
            key: Key::Tab,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        })
        .collect()
}

#[test]
fn arrows_keep_editor_focus_and_move_or_extend_the_caret() {
    let ctx = Context::default();
    let settings = Settings { git_enabled: false, ..Settings::default() };
    let mut app = App::new(settings, &[], None, None);
    app.tabs[0].replace_buffer(Buffer::from_text("abcd\n汉字xy\nwxyz", &app.settings), None);
    app.pal.apply(&ctx);
    frame(&mut app, &ctx, vec![]);
    app.focus_editor(&ctx);
    for (arrow, expected) in [
        (Key::ArrowRight, Pt::new(0, 1)),
        (Key::ArrowDown, Pt::new(1, 1)),
        (Key::ArrowLeft, Pt::new(1, 0)),
        (Key::ArrowUp, Pt::new(0, 0)),
    ] {
        frame(&mut app, &ctx, vec![key(arrow, Modifiers::NONE)]);
        assert_eq!(app.buf().unwrap().head(), expected);
        assert_eq!(ctx.memory(|memory| memory.focused()), Some(edit_id()), "{arrow:?}");
    }
    frame(&mut app, &ctx, vec![key(Key::ArrowRight, Modifiers::SHIFT)]);
    assert_eq!(app.buf().unwrap().selection_text(), "a");

    app.run(Cmd::Find, &ctx);
    frame(&mut app, &ctx, vec![Event::Text("xyz".into())]);
    let document = app.buf().unwrap().head();
    frame(&mut app, &ctx, vec![key(Key::ArrowLeft, Modifiers::NONE), Event::Text("!".into())]);
    assert_eq!(app.find_text, "xy!z");
    assert_eq!(app.buf().unwrap().head(), document);
    assert_eq!(app.focused_field(&ctx), Some(find_id()));
}

#[test]
fn tab_inserts_at_the_caret_without_moving_editor_focus() {
    let ctx = Context::default();
    let settings = Settings {
        git_enabled: false,
        tab_size: 4,
        translate_tabs_to_spaces: true,
        ..Settings::default()
    };
    let mut app = App::new(settings, &[], None, None);
    app.tabs[0].replace_buffer(Buffer::from_text("text", &app.settings), None);
    app.run(Cmd::Replace, &ctx);
    frame(&mut app, &ctx, vec![]);
    assert_eq!(app.focused_field(&ctx), Some(find_id()));

    app.focus_editor(&ctx);
    for (modifiers, expected) in [
        (Modifiers::NONE, "    text"),
        (Modifiers::NONE, "        text"),
        (Modifiers::SHIFT, "    text"),
        (Modifiers::SHIFT, "text"),
    ] {
        frame(&mut app, &ctx, tap_tab(modifiers));
        assert_eq!(app.buf().unwrap().line_text(0), expected);
        assert!(app.editor_has_input(&ctx));
    }
    frame(&mut app, &ctx, vec![Event::Text("!".into())]);
    assert_eq!(app.buf().unwrap().line_text(0), "!text");
    frame(&mut app, &ctx, tap_tab(Modifiers::NONE));
    assert_eq!(app.buf().unwrap().line_text(0), "!    text");
    assert_eq!(app.buf().unwrap().head(), Pt::new(0, 5));
    assert!(app.editor_has_input(&ctx));
    assert!(app.find_text.is_empty() && app.replace_text.is_empty());

    app.tabs[0].buf.set_regions(vec![Region::sel(Pt::new(0, 6), Pt::new(0, 8))]);
    frame(&mut app, &ctx, tap_tab(Modifiers::NONE));
    assert_eq!(app.buf().unwrap().line_text(0), "!    t    t");
    assert_eq!(app.buf().unwrap().regions(), [Region::caret(Pt::new(0, 10))]);
    assert!(app.editor_has_input(&ctx));
}

#[test]
fn macos_control_keys_edit_the_focused_document() {
    let ctx = Context::default();
    ctx.set_os(egui::os::OperatingSystem::Mac);
    let settings = Settings { git_enabled: false, ..Settings::default() };
    let mut app = App::new(settings, &[], None, None);
    let document = "first\n  e\u{301}xy";
    app.tabs[0].replace_buffer(Buffer::from_text(document, &app.settings), None);
    app.tabs[0].buf.set_single_caret(Pt::new(1, 2));
    frame(&mut app, &ctx, vec![]);
    app.focus_editor(&ctx);

    for (letter, expected) in [
        (Key::E, Pt::new(1, 6)),
        (Key::B, Pt::new(1, 5)),
        (Key::F, Pt::new(1, 6)),
        (Key::A, Pt::new(1, 0)),
        (Key::P, Pt::new(0, 0)),
        (Key::N, Pt::new(1, 0)),
        (Key::F, Pt::new(1, 1)),
        (Key::F, Pt::new(1, 2)),
        (Key::F, Pt::new(1, 4)),
    ] {
        frame(&mut app, &ctx, vec![key(letter, Modifiers::CTRL)]);
        assert_eq!(app.buf().unwrap().head(), expected, "{letter:?}");
        assert!(app.editor_has_input(&ctx), "{letter:?}");
    }

    frame(&mut app, &ctx, vec![
        Event::Ime(egui::ImeEvent::Preedit { text: "han".into(), active_range_chars: None }),
        key(Key::A, Modifiers::CTRL),
        key(Key::H, Modifiers::CTRL),
    ]);
    assert_eq!(app.preedit, "han");
    assert_eq!(app.buf().unwrap().head(), Pt::new(1, 4));
    assert_eq!(app.buf().unwrap().line_text(1), "  e\u{301}xy");
    app.cancel_composition();

    frame(&mut app, &ctx, vec![key(Key::H, Modifiers::CTRL)]);
    assert_eq!(app.buf().unwrap().line_text(1), "  xy");
    frame(&mut app, &ctx, vec![key(Key::D, Modifiers::CTRL)]);
    assert_eq!(app.buf().unwrap().line_text(1), "  y");

    let command = Modifiers::MAC_CMD | Modifiers::COMMAND;
    frame(&mut app, &ctx, vec![key(Key::A, command)]);
    assert_eq!(app.buf().unwrap().selection_text(), "first\n  y");

    app.run(Cmd::Find, &ctx);
    frame(&mut app, &ctx, vec![Event::Text("query".into())]);
    let regions = app.buf().unwrap().regions().to_vec();
    frame(&mut app, &ctx, vec![key(Key::A, Modifiers::CTRL), Event::Text("!".into())]);
    assert!(app.find_text.contains('!'));
    assert_eq!(app.buf().unwrap().regions(), regions);
    assert_eq!(app.focused_field(&ctx), Some(find_id()));
}

#[test]
fn macos_line_editing_keys_use_the_buffer_and_undo_history() {
    let ctx = Context::default();
    ctx.set_os(egui::os::OperatingSystem::Mac);
    let mut app = App::new(Settings::default(), &[], None, None);
    app.tabs[0].replace_buffer(Buffer::from_text("e\u{301}🙂tail\nnext", &app.settings), None);
    app.tabs[0].buf.set_single_caret(Pt::new(0, 2));
    frame(&mut app, &ctx, vec![]);
    app.focus_editor(&ctx);

    frame(&mut app, &ctx, vec![key(Key::T, Modifiers::CTRL)]);
    assert_eq!(app.buf().unwrap().line_text(0), "🙂e\u{301}tail");
    assert_eq!(app.buf().unwrap().head(), Pt::new(0, 3));
    frame(&mut app, &ctx, vec![key(Key::K, Modifiers::CTRL)]);
    assert_eq!(app.buf().unwrap().line_text(0), "🙂e\u{301}");
    frame(&mut app, &ctx, vec![key(Key::Y, Modifiers::CTRL)]);
    assert_eq!(app.buf().unwrap().line_text(0), "🙂e\u{301}tail");

    app.tabs[0].buf.set_single_caret(Pt::new(0, 3));
    frame(&mut app, &ctx, vec![key(Key::O, Modifiers::CTRL)]);
    assert_eq!(app.buf().unwrap().head(), Pt::new(0, 3));
    assert_eq!(app.buf().unwrap().line_text(1), "tail");
    let command = Modifiers::MAC_CMD | Modifiers::COMMAND;
    frame(&mut app, &ctx, vec![key(Key::Backspace, command)]);
    assert_eq!(app.buf().unwrap().line_text(0), "");
    frame(&mut app, &ctx, vec![key(Key::Z, command)]);
    assert_eq!(app.buf().unwrap().line_text(0), "🙂e\u{301}");
    frame(&mut app, &ctx, vec![key(Key::Z, command)]);
    assert_eq!(app.buf().unwrap().line_text(0), "🙂e\u{301}tail");

    app.tabs[0].locked = true;
    frame(&mut app, &ctx, vec![key(Key::K, Modifiers::CTRL)]);
    assert_eq!(app.buf().unwrap().line_text(0), "🙂e\u{301}tail");
}

#[test]
fn desktop_paragraph_navigation_and_selection_use_the_platform_keymap() {
    use egui::os::OperatingSystem::{Mac, Nix, Windows};
    let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
    for (os, modifiers, down, up, word_end) in [
        (Mac, Modifiers::ALT, Pt::new(1, 10), Pt::new(1, 0), None),
        (Windows, ctrl, Pt::new(2, 0), Pt::new(1, 0), Some(Pt::new(1, 6))),
        (Nix, ctrl, Pt::new(1, 10), Pt::new(0, 0), Some(Pt::new(1, 5))),
    ] {
        let ctx = Context::default();
        ctx.set_os(os);
        let mut app = App::new(Settings::default(), &[], None, None);
        let original = "first\nalpha beta\nthird";
        app.tabs[0].replace_buffer(Buffer::from_text(original, &app.settings), None);
        let start = Pt::new(1, 2);
        app.tabs[0].buf.set_single_caret(start);
        frame(&mut app, &ctx, vec![]);
        app.focus_editor(&ctx);
        let select = modifiers | Modifiers::SHIFT;
        frame(&mut app, &ctx, vec![key(Key::ArrowDown, select)]);
        assert_eq!(app.buf().unwrap().regions(), &[Region::sel(start, down)], "{os:?}");
        app.tabs[0].buf.set_single_caret(start);
        frame(&mut app, &ctx, vec![key(Key::ArrowUp, modifiers)]);
        assert_eq!(app.buf().unwrap().head(), up, "{os:?}");
        assert_eq!(app.buf().unwrap().line_text(1), "alpha beta");
        if let Some(point) = word_end {
            app.tabs[0].buf.set_single_caret(start);
            frame(&mut app, &ctx, vec![key(Key::ArrowRight, ctrl)]);
            assert_eq!(app.buf().unwrap().head(), point, "{os:?}");
            frame(&mut app, &ctx, vec![key(Key::ArrowDown, Modifiers::ALT | Modifiers::SHIFT)]);
            assert_eq!(app.buf().unwrap().line_text(2), "alpha beta", "{os:?}");
        }
    }
}

#[test]
fn platform_page_keys_follow_the_viewport_and_use_the_expected_direction() {
    use egui::os::OperatingSystem::{Mac, Nix, Windows};
    for os in [Mac, Nix, Windows] {
        let ctx = Context::default();
        ctx.set_os(os);
        let mut app = App::new(Settings::default(), &[], None, None);
        let text = "test\n".repeat(200);
        app.tabs[0].replace_buffer(Buffer::from_text(&text, &app.settings), None);
        let start = Pt::new(70, 2);
        app.tabs[0].buf.set_single_caret(start);
        frame(&mut app, &ctx, vec![]);
        app.focus_editor(&ctx);
        app.scroll_to_caret();
        let scroll = app.buf().unwrap().scroll_y;
        frame(&mut app, &ctx, vec![key(Key::PageDown, Modifiers::NONE)]);
        assert!(app.buf().unwrap().scroll_y > scroll, "{os:?}");
        if os == Mac {
            assert_eq!(app.buf().unwrap().head(), start);
            frame(&mut app, &ctx, vec![key(Key::Home, Modifiers::NONE)]);
            assert_eq!(app.buf().unwrap().scroll_y, 0.0);
            assert_eq!(app.buf().unwrap().head(), start);
        } else {
            assert!(app.buf().unwrap().head().line > start.line);
            let anchor = app.buf().unwrap().head();
            frame(&mut app, &ctx, vec![key(Key::PageUp, Modifiers::SHIFT)]);
            let region = app.buf().unwrap().regions()[0];
            assert_eq!(region.anchor, anchor);
            assert!(region.head.line < anchor.line, "{os:?}");
        }
    }
}

#[test]
fn project_search_shortcut_inputs_and_navigation_use_the_current_document_version() {
    let ctx = Context::default();
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("open.rs");
    std::fs::write(&path, "on disk").unwrap();
    let settings = Settings { git_enabled: false, ..Settings::default() };
    let mut app = App::new(settings, &[path], Some(temp.path().to_owned()), None);
    app.tabs[0].buf.insert("中文 target\n", 1.0);
    let modifiers = Modifiers { command: true, alt: true, shift: true, ..Modifiers::NONE };
    frame(&mut app, &ctx, vec![key(Key::F, modifiers)]);
    assert!(app.project_search.open);
    frame(&mut app, &ctx, vec![Event::Text("target".into())]);
    assert_eq!(app.project_search.query, "target");
    frame(&mut app, &ctx, vec![key(Key::Enter, Modifiers::NONE)]);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while app.project_search.search.running() && std::time::Instant::now() < deadline {
        app.project_search.search.poll();
        std::thread::yield_now();
    }
    assert_eq!(app.project_search.search.results.as_ref().unwrap().count, 1);
    app.open_project_hit(0, 0, &ctx);
    assert_eq!(app.buf().unwrap().selection_text(), "target");
    app.tabs[0].buf.insert("new text", 2.0);
    app.open_project_hit(0, 0, &ctx);
    assert_eq!(app.status, app.locale.text("project-search-stale"));
    assert!(app.buf().unwrap().selection_text().is_empty());
}

#[test]
fn project_search_opens_a_background_loaded_file_at_the_match() {
    use std::io::Write;
    let ctx = Context::default();
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("large.txt");
    let mut file = std::fs::File::create(&path).unwrap();
    file.write_all(b"first\r\nfind this\r\n").unwrap();
    file.write_all(&vec![b'a'; crate::loading::BACKGROUND_OPEN_BYTES as usize])
        .unwrap();
    drop(file);
    let settings = Settings { git_enabled: false, ..Settings::default() };
    let mut app = App::new(settings, &[], Some(temp.path().to_owned()), None);
    app.project_search.query = "find this".into();
    app.search_project(&ctx);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while app.project_search.search.running() && std::time::Instant::now() < deadline {
        app.project_search.search.poll();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(app.project_search.search.results.as_ref().unwrap().count, 1);
    app.open_project_hit(0, 0, &ctx);
    assert!(app.is_loading());
    while app.is_loading() && std::time::Instant::now() < deadline {
        app.finish_loads(&ctx);
        app.finish_project_jump(&ctx);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let buffer = app.buf().unwrap();
    assert_eq!(buffer.head(), Pt::new(1, 9));
    assert_eq!(buffer.selection_text(), "find this");
}

#[test]
fn typed_completion_follows_language_selection_and_keeps_paste_and_ime_literal() {
    let ctx = Context::default();
    let settings = Settings {
        translate_tabs_to_spaces: true,
        git_enabled: false,
        ..Settings::default()
    };
    let mut app = App::new(settings, &[], None, None);
    app.tabs[0] = Tab::new(Buffer::untitled(&app.settings));
    app.pal.apply(&ctx);
    frame(&mut app, &ctx, vec![]);
    app.focus_editor(&ctx);
    app.run(
        Cmd::SetSyntax(crate::grammars::Selection::Grammar("source.rust".into())),
        &ctx,
    );
    frame(
        &mut app,
        &ctx,
        vec![
            Event::Text("{".into()),
            key(Key::Enter, Modifiers::NONE),
            Event::Text("value".into()),
        ],
    );
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "{\n    value\n}");
    frame(&mut app, &ctx, vec![key(Key::Z, Modifiers::COMMAND)]);
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "{\n    \n}");
    frame(&mut app, &ctx, vec![key(Key::Z, Modifiers::COMMAND)]);
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "{}");
    frame(&mut app, &ctx, vec![key(Key::Backspace, Modifiers::NONE)]);
    assert!(app.buf().unwrap().is_empty_file());
    frame(
        &mut app,
        &ctx,
        vec![
            Event::Paste("(".into()),
            Event::Ime(egui::ImeEvent::Commit("[".into())),
        ],
    );
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "([");
    app.run(Cmd::SetSyntax(crate::grammars::Selection::Plain), &ctx);
    frame(&mut app, &ctx, vec![Event::Text("{".into())]);
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "([{");
    assert_eq!(app.buf().unwrap().lang, crate::syntax::Lang::Plain);
    app.run(
        Cmd::SetSyntax(crate::grammars::Selection::Grammar("source.python".into())),
        &ctx,
    );
    frame(&mut app, &ctx, vec![Event::Text("'".into())]);
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "([{'\'");
    app.run(Cmd::Find, &ctx);
    frame(&mut app, &ctx, vec![Event::Text("[".into())]);
    assert_eq!(app.find_text, "[");
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "([{'\'");
}

#[test]
fn outline_search_owns_text_and_navigation_unfolds_the_correct_split_document() {
    let ctx = Context::default();
    let settings = Settings {
        side_bar_visible: false,
        ..Settings::default()
    };
    let mut app = App::new(settings, &[], None, None);
    let source = "impl Sample {\n    fn alpha() {\n        call();\n    }\n    fn beta(value: i32) {\n        consume(value);\n    }\n}";
    app.tabs[0] = Tab::new(Buffer::from_text(source, &app.settings));
    app.tabs[0].buf.lang = crate::syntax::Lang::Rust;
    let id = app.tabs[0].id;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        frame(&mut app, &ctx, vec![]);
        if !app.tabs[0].outline.running() && !app.tabs[0].outline.items.is_empty() {
            break;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    ctx.memory_mut(|memory| memory.request_focus(outline_id(id)));
    frame(&mut app, &ctx, vec![Event::Text("beta".into())]);
    assert_eq!(app.tabs[0].outline_query, "beta");
    assert_eq!(app.tabs[0].buf.as_text(&app.settings), source);
    assert_eq!(app.tabs[0].outline.matching("beta", false).len(), 1);
    frame(&mut app, &ctx, vec![key(Key::Z, Modifiers::COMMAND)]);
    assert_eq!(app.tabs[0].buf.as_text(&app.settings), source);
    app.tabs[0].outline_query.clear();
    app.focus_editor(&ctx);
    app.run(Cmd::FoldAt(0), &ctx);
    assert!(!app.tabs[0].folds.is_empty());
    app.run(Cmd::New, &ctx);
    app.tabs[1].buf.insert("other document", 0.0);
    app.cur = 0;
    app.run(Cmd::SplitRight, &ctx);
    assert_eq!(app.cur, 1);
    frame(&mut app, &ctx, vec![]);
    frame(&mut app, &ctx, vec![]);
    let entry = Id::unique("axtext.outline.entry").with((id, 4usize, 0usize));
    let pos = ctx
        .read_response(entry)
        .expect("beta outline entry")
        .interact_rect
        .center();
    for pressed in [true, false] {
        frame(
            &mut app,
            &ctx,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
    }
    assert_eq!(app.cur, 0);
    assert_eq!(app.buf().unwrap().head().line, 4);
    assert!(app.tabs[0].folds.is_empty());
    assert_eq!(app.tabs[1].buf.line_text(0), "other document");
}

#[test]
fn outline_follows_distant_code_and_can_disable_following_through_settings() {
    let ctx = Context::default();
    let settings = Settings {
        side_bar_visible: false,
        ..Settings::default()
    };
    assert!(settings.code_outline && settings.outline_follow_editor && !settings.hide_minimap);
    let source = (0..80)
        .map(|i| format!("fn task_{i}() {{\n    run();\n}}\n\n"))
        .collect::<String>();
    let mut app = App::new(settings, &[], None, None);
    app.tabs[0] = Tab::new(Buffer::from_text(&source, &app.settings));
    app.tabs[0].buf.lang = crate::syntax::Lang::Rust;
    let id = app.tabs[0].id;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        frame(&mut app, &ctx, vec![]);
        if !app.tabs[0].outline.running() && !app.tabs[0].outline.items.is_empty() {
            break;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let settle = |app: &mut App| {
        for _ in 0..5 {
            frame(app, &ctx, vec![]);
        }
    };
    let distant = Id::unique("axtext.outline.entry").with((id, 300usize, 0usize));
    app.goto_line(300);
    app.after_edit(&ctx);
    settle(&mut app);
    let response = ctx
        .read_response(distant)
        .expect("follow must render an offscreen outline row");
    assert!(response.interact_rect.is_positive());
    assert!(
        response.rect.top() >= app.reg.text.top()
            && response.rect.bottom() <= app.reg.text.bottom(),
        "outline row must be fully visible: {:?}, editor {:?}",
        response.rect,
        app.reg.text
    );
    assert!(app
        .reg
        .text
        .contains(view::caret_rect(&app).unwrap().center()));
    app.goto_line(0);
    app.after_edit(&ctx);
    settle(&mut app);
    app.tabs[0].outline_query = "task_75".into();
    settle(&mut app);
    let pos = ctx.read_response(distant).unwrap().interact_rect.center();
    for pressed in [true, false] {
        frame(
            &mut app,
            &ctx,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
    }
    settle(&mut app);
    assert_eq!(app.buf().unwrap().head().line, 300);
    assert!(app
        .reg
        .text
        .contains(view::caret_rect(&app).unwrap().center()));
    app.tabs[0].outline_query.clear();
    app.goto_line(0);
    app.after_edit(&ctx);
    settle(&mut app);
    app.run(Cmd::ToggleOutlineFollow, &ctx);
    app.goto_line(300);
    app.after_edit(&ctx);
    settle(&mut app);
    assert!(ctx
        .read_response(distant)
        .is_none_or(|response| !response.interact_rect.is_positive()));
    app.run(Cmd::ToggleOutlineFollow, &ctx);
    settle(&mut app);
    assert!(ctx
        .read_response(distant)
        .is_some_and(|response| response.interact_rect.is_positive()));
    let preferences = tempfile::tempdir().unwrap();
    let path = preferences.path().join("Preferences.json");
    app.preferences_path = Some(path.clone());
    app.run(Cmd::ToggleOutlineBrackets, &ctx);
    app.run(Cmd::ToggleOutlineFollow, &ctx);
    let stored: serde_json::Value =
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(stored["outline_show_brackets"], true);
    assert_eq!(stored["outline_follow_editor"], false);
    app.run(Cmd::ToggleCodeOutline, &ctx);
    settle(&mut app);
    assert!(app.reg.minimap.is_positive());
}

#[test]
fn closing_the_last_file_leaves_an_empty_window_that_can_create_open_and_configure() {
    let ctx = Context::default();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("sample.txt");
    let preferences = directory.path().join("Preferences.json");
    std::fs::write(&path, "from disk").unwrap();
    std::fs::write(&preferences, "{}").unwrap();
    let mut app = App::new(Settings::default(), &[], None, None);
    app.preferences_path = Some(preferences);
    frame(&mut app, &ctx, vec![]);
    frame(
        &mut app,
        &ctx,
        vec![
            key(Key::W, Modifiers::COMMAND),
            Event::Text("ignored".into()),
            Event::Ime(egui::ImeEvent::Commit("忽略".into())),
            key(Key::ArrowDown, Modifiers::NONE),
        ],
    );
    assert!(app.tabs.is_empty());
    assert_eq!(app.cur, 0);
    assert!(app.split.is_none());
    assert!(!app.reg.text.is_positive());
    assert!(view::caret_rect(&app).is_none());
    assert!(!app.editor_has_input(&ctx));
    for (_, entries) in crate::menu::GROUPS {
        for cmd in crate::menu::commands(entries).filter(|cmd| cmd.requires_document()) {
            app.run(cmd.clone(), &ctx);
        }
    }
    ctx.run_ui(RawInput::default(), |ui| {
        app.tick(&ctx);
        app.draw(ui);
    })
    .drop_without_applying_deltas();
    assert!(app.tabs.is_empty());
    assert!(app.file_dialog().is_none());

    app.run(Cmd::OpenSettings, &ctx);
    assert!(app.settings_active());
    assert_eq!(app.tabs.len(), 2);
    app.run(Cmd::Close, &ctx);
    assert!(app.settings_page.is_none());
    assert!(app.tabs.is_empty());
    frame(
        &mut app,
        &ctx,
        vec![
            key(Key::N, Modifiers::COMMAND),
            Event::Text("new text".into()),
        ],
    );
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.buf().unwrap().line_text(0), "new text");
    app.run(Cmd::Close, &ctx);
    app.finish_close(true, &ctx);
    assert!(app.tabs.is_empty());
    app.open_path(&path, &ctx);
    frame(&mut app, &ctx, vec![Event::Text("edited ".into())]);
    assert_eq!(app.buf().unwrap().line_text(0), "edited from disk");
}

#[test]
fn close_all_preserves_unsaved_files_on_cancel_and_save_failure() {
    let ctx = Context::default();
    let directory = tempfile::tempdir().unwrap();
    let mut app = App::new(Settings::default(), &[], None, None);
    app.run(Cmd::New, &ctx);
    let first = app.tabs[app.cur].id;
    app.tabs[app.cur].buf.insert("first unsaved", 0.0);
    app.run(Cmd::New, &ctx);
    let second = app.tabs[app.cur].id;
    app.tabs[app.cur].buf.insert("second unsaved", 0.0);
    app.run(Cmd::SplitRight, &ctx);
    app.run(Cmd::CloseAll, &ctx);
    assert_eq!(app.tabs.len(), 2);
    assert!(matches!(app.file_dialog(), Some(FileDialog::Close(tab)) if tab.id == first));
    app.cancel_close();
    assert!(app.file_dialog().is_none());
    assert!(app.tabs.iter().all(|tab| tab.buf.dirty));
    app.run(Cmd::CloseAll, &ctx);
    app.finish_close(false, &ctx);
    app.finish_save_dialog(None, &ctx);
    assert!(app.file_dialog().is_none());
    assert_eq!(app.tabs.len(), 2);

    app.run(Cmd::CloseAll, &ctx);
    app.finish_close(false, &ctx);
    app.finish_save_dialog(Some(directory.path().join("missing/file.txt")), &ctx);
    assert!(matches!(app.file_dialog(), Some(FileDialog::Close(tab)) if tab.id == first));
    assert_eq!(app.tabs[0].buf.line_text(0), "first unsaved");
    app.finish_close(false, &ctx);
    let saved = directory.path().join("saved.txt");
    app.finish_save_dialog(Some(saved.clone()), &ctx);
    assert_eq!(std::fs::read_to_string(saved).unwrap(), "first unsaved");
    assert_eq!(app.tabs.len(), 1);
    assert!(matches!(app.file_dialog(), Some(FileDialog::Close(tab)) if tab.id == second));
    app.finish_close(true, &ctx);
    frame(&mut app, &ctx, vec![]);
    assert!(app.tabs.is_empty());
    assert!(app.split.is_none());
    assert!(app.file_dialog().is_none());
}

#[test]
fn close_all_cancels_background_opens_without_recreating_tabs() {
    let ctx = Context::default();
    let directory = tempfile::tempdir().unwrap();
    let paths: Vec<_> = (0..3)
        .map(|index| {
            let path = directory.path().join(format!("{index}.txt"));
            std::fs::write(&path, "background document").unwrap();
            path
        })
        .collect();
    let mut app = App::new(Settings::default(), &[], None, None);
    app.run(Cmd::CloseAll, &ctx);
    app.open_paths(paths, &ctx);
    assert!(app.is_loading());
    assert_eq!(app.tabs.len(), 3);
    frame(
        &mut app,
        &ctx,
        vec![key(
            Key::W,
            Modifiers {
                alt: true,
                ..Modifiers::COMMAND
            },
        )],
    );
    app.finish_loads(&ctx);
    assert!(!app.is_loading());
    assert!(app.tabs.is_empty());
    frame(&mut app, &ctx, vec![]);
    assert!(app.tabs.is_empty());
}

#[test]
fn close_all_waits_for_background_save_before_removing_the_last_tab() {
    let ctx = Context::default();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("saved.txt");
    std::fs::write(&path, "original").unwrap();
    let mut app = App::new(Settings::default(), &[path.clone()], None, None);
    app.tabs[0].buf.background_save = true;
    app.tabs[0].buf.insert("edited ", 0.0);
    let id = app.tabs[0].id;
    app.run(Cmd::CloseAll, &ctx);
    app.finish_close(false, &ctx);
    assert!(app.is_saving());
    assert_eq!(app.tabs[0].id, id);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while app.is_saving() {
        assert!(std::time::Instant::now() < deadline);
        app.finish_save(&ctx);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(app.tabs.is_empty());
    assert_eq!(std::fs::read_to_string(path).unwrap(), "edited original");
    frame(&mut app, &ctx, vec![]);
}

#[test]
fn sidebar_resizes_above_the_full_width_status_bar() {
    let ctx = Context::default();
    let settings = Settings {
        side_bar_visible: true,
        ..Settings::default()
    };
    let mut app = App::new(settings, &[], None, None);
    let directory = tempfile::tempdir().unwrap();
    let preferences = directory.path().join("Preferences.json");
    app.preferences_path = Some(preferences.clone());
    app.side_rows.push(SideRow {
        label: "long-file-name-".repeat(32),
        path: PathBuf::from("long-file-name"),
        root: 0,
        depth: 1,
        dir: false,
        open: false,
    });
    app.folders.push(PathBuf::from("."));
    frame(&mut app, &ctx, vec![]);
    let status = app.reg.status;
    assert_eq!(status.x_range(), egui::Rangef::new(0.0, 1000.0));
    assert_eq!(status.bottom(), 700.0);
    assert_eq!(app.reg.side.bottom(), status.top());
    assert_eq!(app.reg.side.width(), theme::SIDEBAR_DEFAULT_WIDTH);
    assert_eq!(app.reg.side.left(), theme::ACTIVITY_BAR_WIDTH);

    let grip = Pos2::new(app.reg.side.right() + 1.0, app.reg.side.center().y);
    let target = Pos2::new(app.reg.side.left() + 360.0, grip.y);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    let caret = app.tabs[app.cur].buf.head();
    frame(
        &mut app,
        &ctx,
        vec![Event::PointerMoved(grip), button(grip, true)],
    );
    frame(&mut app, &ctx, vec![Event::PointerMoved(target)]);
    assert!((app.reg.side.width() - 360.0).abs() <= 1.0);
    assert_eq!(app.reg.text.left(), app.reg.side.right());
    assert_eq!(app.tabs[app.cur].buf.head(), caret);
    frame(&mut app, &ctx, vec![button(target, false)]);
    let resized_width = app.reg.side.width();

    for visible in [false, true] {
        let toggle = ctx
            .read_response(Id::unique("axtext.status.sidebar"))
            .unwrap()
            .rect;
        assert!(status.contains_rect(toggle));
        assert!(toggle.right() < theme::ACTIVITY_BAR_WIDTH);
        let pos = toggle.center();
        frame(
            &mut app,
            &ctx,
            vec![Event::PointerMoved(pos), button(pos, true)],
        );
        frame(&mut app, &ctx, vec![button(pos, false)]);
        assert_eq!(app.side_open, visible);
        assert_eq!(app.reg.status, status);
        assert_eq!(app.tabs[app.cur].buf.head(), caret);
        let stored: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&preferences).unwrap()).unwrap();
        assert_eq!(stored["side_bar_visible"], visible);
    }
    assert_eq!(app.reg.side.width(), resized_width);
    app.run(Cmd::CloseAll, &ctx);
    frame(&mut app, &ctx, vec![]);
    assert!(app.tabs.is_empty());
    let pos = ctx
        .read_response(Id::unique("axtext.status.sidebar"))
        .unwrap()
        .rect
        .center();
    frame(
        &mut app,
        &ctx,
        vec![Event::PointerMoved(pos), button(pos, true)],
    );
    frame(&mut app, &ctx, vec![button(pos, false)]);
    assert!(!app.side_open);
    assert_eq!(app.reg.status, status);
}

#[test]
fn sidebar_expands_children_in_place_and_opens_files() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let folder = root.join("src");
    let nested = folder.join("lib");
    let document = nested.join("text.rs");
    std::fs::create_dir_all(&nested).unwrap();
    std::fs::write(&document, "sample").unwrap();
    std::fs::write(root.join("README.md"), "readme").unwrap();
    let ctx = Context::default();
    let mut app = App::new(Settings::default(), &[], Some(root.to_path_buf()), None);

    app.side_click(1, &ctx);
    app.side_click(2, &ctx);
    let rows: Vec<_> = app
        .side_rows
        .iter()
        .map(|row| (row.label.as_str(), row.depth))
        .collect();
    assert_eq!(&rows[1..], [("src", 1), ("lib", 2), ("text.rs", 3), ("README.md", 1)]);

    app.side_click(3, &ctx);
    assert_eq!(app.buf().unwrap().path.as_deref(), Some(document.as_path()));
    assert_eq!(app.side_rows.len(), 5);
    assert_eq!(app.side_rows[3].path, document);

    app.side_click(1, &ctx);
    assert_eq!(app.side_rows.len(), 3);
    assert_eq!(app.side_rows[2].label, "README.md");
    assert_eq!(app.buf().unwrap().path.as_deref(), Some(document.as_path()));
}

#[test]
fn split_panes_route_input_to_the_selected_file_in_both_directions() {
    let directory = tempfile::tempdir().unwrap();
    let left = directory.path().join("first.txt");
    let right = directory.path().join("second.txt");
    std::fs::write(&left, "first").unwrap();
    std::fs::write(&right, "second").unwrap();
    let ctx = Context::default();
    let mut app = App::new(Settings::default(), &[left, right], None, None);
    stability_tests::wait_for_files(&mut app, &ctx);
    app.run(Cmd::SplitRight, &ctx);
    frame(&mut app, &ctx, vec![]);
    let split = app.split.as_ref().unwrap();
    assert!(split.panes[0].bounds.right() < split.panes[1].bounds.left());
    assert!(split.panes.iter().all(|pane| pane.text.top() == pane.bounds.top()));
    assert_eq!(split.active, 1);
    frame(&mut app, &ctx, vec![Event::Text("R ".into())]);
    assert_eq!(app.tabs[1].buf.line_text(0), "R second");
    assert_eq!(app.tabs[0].buf.line_text(0), "first");

    app.run(Cmd::SplitDown, &ctx);
    frame(&mut app, &ctx, vec![]);
    let split = app.split.as_ref().unwrap();
    assert!(split.panes[0].bounds.bottom() < split.panes[1].bounds.top());
    assert!(split.panes.iter().all(|pane| pane.text.top() == pane.bounds.top()));
    let pos = split.panes[0].bounds.left_top() + egui::vec2(30.0, 10.0);
    frame(&mut app, &ctx, vec![
        Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE },
        Event::Text("L ".into()),
    ]);
    assert_eq!(app.tabs[0].buf.line_text(0), "L first");
    assert_eq!(app.tabs[1].buf.line_text(0), "R second");
    app.run(Cmd::CloseSplit, &ctx);
    assert!(app.split.is_none());
    assert_eq!(app.tabs.len(), 2);
}

#[test]
fn ruler_toggle_persists_only_visibility() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("Preferences.json");
    let mut app = App::new(Settings::default(), &[], None, None);
    app.preferences_path = Some(path.clone());
    let ctx = Context::default();

    app.run(Cmd::ToggleRulers, &ctx);
    assert!(!app.settings.show_rulers);
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(saved, serde_json::json!({ "show_rulers": false }));
}

#[test]
fn file_grammar_colors_the_editor_and_can_be_turned_off_per_tab() {
    let ctx = Context::default();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("sample.R");
    std::fs::write(&path, "# 中文\n\"open\n42\"").unwrap();
    let mut app = App::new(Settings::default(), &[path], None, None);
    app.grammars = Arc::new(crate::grammars::Catalog::load([
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("grammars"),
    ]));

    frame(&mut app, &ctx, vec![]);
    let tab = &app.tabs[0];
    assert_eq!(tab.grammar_scope(&app.grammars), Some("source.r"));
    let job = &tab.doc.galley(0).unwrap().job;
    assert_eq!(job.text, "# 中文");
    assert!(job.sections.iter().any(|section| section.format.color == app.pal.comment));
    let continued = &tab.doc.galley(2).unwrap().job;
    assert_eq!(continued.sections[0].format.color, app.pal.string);

    app.tabs[0].buf.set_single_caret(Pt::new(1, 0));
    app.tabs[0].buf.delete_forward(1.0);
    frame(&mut app, &ctx, vec![]);
    let edited = &app.tabs[0].doc.galley(2).unwrap().job;
    assert_eq!(edited.sections[0].format.color, app.pal.number);
    let revision = app.tabs[0].buf.revision();

    app.run(Cmd::SelectSyntax, &ctx);
    // Automatic and Plain Text are offered even when no grammars match the filename.
    app.overlay_activate(Some(1), &ctx);
    frame(&mut app, &ctx, vec![]);
    let job = &app.tabs[0].doc.galley(0).unwrap().job;
    assert!(job.sections.iter().all(|section| section.format.color == app.pal.foreground));
    assert_eq!(app.tabs[0].buf.revision(), revision);
}

#[test]
fn changing_interface_language_refreshes_commands_without_editing_the_document() {
    use crate::i18n::{Language, Locale};

    let ctx = Context::default();
    let mut app = App::new(Settings::default(), &[], None, None);
    app.apply_language(Language::English);
    app.run(Cmd::SelectLanguage, &ctx);
    let choices = &app.overlay.as_ref().unwrap().candidates;
    assert_eq!(choices.get(0).unwrap().label, "Follow System");
    assert_eq!(choices.get(2).unwrap().cmd, Cmd::SetLanguage(Language::SimplifiedChinese));
    app.close_overlay(&ctx);
    let text = app.buf().unwrap().lines().clone();

    app.apply_language(Language::SimplifiedChinese);
    assert_eq!(app.locale, Locale::SimplifiedChinese);
    assert!(app.command_items(ctx.os()).iter().any(|item| item.label == "新建文件  ·  文件"));
    assert_eq!(app.buf().unwrap().lines(), &text);
    assert_eq!(app.locale.with("find-current", [("index", 1.into()), ("total", 2.into())]),
        "第 1 项，共 2 项");
}

#[test]
fn command_palette_executes_once_and_returns_editing_focus() {
    let ctx = Context::default();
    let settings = Settings {
        interface_language: crate::i18n::Language::English,
        ..Settings::default()
    };
    let mut app = App::new(settings, &[], None, None);
    frame(&mut app, &ctx, vec![]);
    app.run(Cmd::SelectAll, &ctx);
    let original_text = app.buf().unwrap().lines().clone();
    frame(
        &mut app,
        &ctx,
        vec![key(Key::P, Modifiers::SHIFT | Modifiers::COMMAND)],
    );
    assert!(app.overlay.is_some());
    frame(&mut app, &ctx, vec![Event::Cut]);
    assert_eq!(app.buf().unwrap().lines(), &original_text);
    frame(
        &mut app,
        &ctx,
        vec![
            Event::Text("New File".to_owned()),
            key(Key::Enter, Modifiers::NONE),
        ],
    );
    assert!(app.overlay.is_none());
    assert_eq!(app.tabs.len(), 2);
    assert!(app.edit_focus);
    frame(
        &mut app,
        &ctx,
        vec![Event::Text("typed in editor".to_owned())],
    );
    assert_eq!(app.buf().unwrap().line_text(0), "typed in editor");
}

#[test]
fn command_palette_keeps_keyboard_selection_visible_after_clearing_search() {
    use egui::epaint::Shape;

    let ctx = Context::default();
    ctx.set_os(egui::os::OperatingSystem::Mac);
    let settings = Settings {
        interface_language: crate::i18n::Language::English,
        ..Settings::default()
    };
    let mut app = App::new(settings, &[], None, None);
    app.pal.apply(&ctx);
    frame(&mut app, &ctx, vec![]);
    let command = Modifiers::MAC_CMD | Modifiers::COMMAND;
    frame(
        &mut app,
        &ctx,
        vec![key(Key::P, command | Modifiers::SHIFT)],
    );
    frame(&mut app, &ctx, vec![Event::Text("New File".into())]);
    frame(&mut app, &ctx, vec![]);
    frame(
        &mut app,
        &ctx,
        vec![key(Key::A, command), key(Key::Backspace, Modifiers::NONE)],
    );
    assert_eq!(app.overlay.as_ref().unwrap().state.query(), "");

    let items = app.command_items(ctx.os());
    for (index, direction) in [
        (1, Key::ArrowDown),
        (0, Key::ArrowUp),
        (items.len() - 1, Key::ArrowUp),
    ] {
        let output = render_frame(&mut app, &ctx, vec![key(direction, Modifiers::NONE)]);
        let visible_selection = output.shapes.iter().any(|shape| {
            let Shape::Rect(rect) = &shape.shape else {
                return false;
            };
            rect.fill == app.pal.widget_button_active
                && output.shapes.iter().any(|label| {
                    matches!(&label.shape, Shape::Text(text)
                        if text.galley.text() == items[index].label
                            && rect.rect.contains(text.visual_bounding_rect().center())
                            && label.clip_rect.contains_rect(text.visual_bounding_rect()))
                })
        });
        output.drop_without_applying_deltas();
        assert!(
            visible_selection,
            "{} should be visibly selected",
            items[index].label,
        );
    }
}

#[test]
fn backtick_inserts_text_without_opening_the_bottom_panel() {
    let ctx = Context::default();
    ctx.set_os(egui::os::OperatingSystem::Mac);
    let mut app = App::new(Settings::default(), &[], None, None);
    frame(&mut app, &ctx, vec![]);

    frame(&mut app, &ctx, vec![key(Key::Backtick, Modifiers::CTRL)]);
    assert!(!app.panel_open);
    frame(&mut app, &ctx, vec![key(Key::Backtick, Modifiers::ALT)]);
    assert!(!app.panel_open);
    frame(
        &mut app,
        &ctx,
        vec![key(Key::Backtick, Modifiers::NONE), Event::Text("`".into())],
    );

    assert_eq!(app.buf().unwrap().line_text(0), "`");
    assert!(app.edit_focus);
    assert!(!app.panel_open);
}

#[test]
fn closing_an_inactive_tab_keeps_the_active_buffer() {
    let ctx = Context::default();
    let mut app = App::new(Settings::default(), &[], None, None);
    app.run(Cmd::New, &ctx);
    let inactive_id = app.tabs[0].id;
    let active_id = app.tabs[1].id;
    frame(&mut app, &ctx, vec![]);
    let pos = ctx
        .read_response(
            Id::unique("axtext.tabs")
                .with(("tab", inactive_id))
                .with("close"),
        )
        .expect("inactive tab close control")
        .rect
        .center();
    for pressed in [true, false] {
        frame(
            &mut app,
            &ctx,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
    }
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs[app.cur].id, active_id);
}

#[test]
fn dirty_close_waits_for_a_successful_save_or_discard() {
    let ctx = Context::default();
    let paths = tempfile::tempdir().unwrap();
    let mut app = App::new(Settings::default(), &[], None, None);
    app.run(Cmd::New, &ctx);
    let tab = app.tabs[app.cur].id;
    app.tabs[app.cur].buf.insert("unsaved", 0.0);
    app.run(Cmd::Close, &ctx);
    assert!(matches!(app.file_dialog(), Some(FileDialog::Close(target)) if target.id == tab));
    frame(&mut app, &ctx, vec![]);
    frame(&mut app, &ctx, vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(app.file_dialog().is_none());
    assert!(app.buf().unwrap().dirty);
    app.run(Cmd::Close, &ctx);
    app.finish_close(false, &ctx);
    app.finish_save_dialog(Some(paths.path().join("missing/file.txt")), &ctx);
    assert!(matches!(app.file_dialog(), Some(FileDialog::Close(_))));
    assert!(app.buf().unwrap().path.is_none());
    assert_eq!(app.buf().unwrap().line_text(0), "unsaved");

    app.finish_close(false, &ctx);
    let saved = paths.path().join("saved.txt");
    app.finish_save_dialog(Some(saved.clone()), &ctx);
    assert!(app.file_dialog().is_none());
    assert!(app.tabs.iter().all(|item| item.id != tab));
    assert_eq!(std::fs::read_to_string(saved).unwrap(), "unsaved");

    app.run(Cmd::New, &ctx);
    app.tabs[app.cur].buf.insert("discard", 0.0);
    app.run(Cmd::Close, &ctx);
    app.finish_close(true, &ctx);
    assert_eq!(app.tabs.len(), 1);
}

#[test]
fn external_content_requires_confirmation_before_overwrite() {
    let ctx = Context::default();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("sample.txt");
    std::fs::write(&path, "original").unwrap();
    let mut app = App::new(Settings::default(), &[path.clone()], None, None);
    app.tabs[0].buf.insert("edit ", 10.0);
    std::fs::write(&path, "externally modified").unwrap();
    app.check_current_file(&ctx);
    assert!(app.tabs[0].external_change);
    app.run(Cmd::Save, &ctx);
    assert!(matches!(
        app.file_dialog(),
        Some(FileDialog::Conflict { .. })
    ));
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "externally modified"
    );
    std::fs::write(&path, "a second external version").unwrap();
    app.confirm_write(&ctx);
    assert!(app.buf().unwrap().dirty);
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "a second external version"
    );
    app.run(Cmd::Save, &ctx);
    app.confirm_write(&ctx);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "edit original");
}

#[test]
fn search_validates_the_document_and_groups_replacements() {
    let ctx = Context::default();
    let settings = Settings::default();
    let mut app = App::new(settings.clone(), &[], None, None);
    app.tabs[0].replace_buffer(Buffer::from_text("head\none one one", &settings), None);
    app.tabs[0].buf.set_single_caret(Pt::new(1, 4));
    app.find_text = "one".into();
    app.replace_text = "two".into();
    app.run(Cmd::FindPrev, &ctx);
    assert_eq!(app.buf().unwrap().regions()[0].range().start, Pt::new(1, 0));
    assert_eq!(app.search.matches.as_ref().unwrap().items.len(), 3);
    app.run(Cmd::ReplaceAll, &ctx);
    assert_eq!(app.buf().unwrap().line_text(1), "two two two");
    app.run(Cmd::Undo, &ctx);
    assert_eq!(app.buf().unwrap().line_text(1), "one one one");

    app.run_find(&ctx);
    app.run(Cmd::New, &ctx);
    app.tabs[app.cur].buf.insert("unchanged", 0.0);
    app.run(Cmd::ReplaceCurrent, &ctx);
    assert_eq!(app.buf().unwrap().line_text(0), "unchanged");
}

#[test]
fn about_blocks_editor_input_and_can_open_from_settings() {
    let ctx = Context::default();
    let mut app = App::new(Settings::default(), &[], None, None);
    app.run(Cmd::About, &ctx);
    frame(&mut app, &ctx, vec![Event::Text("ignored".into())]);
    assert!(app.about.is_some());
    assert!(app.tabs[0].buf.is_empty_file());
    frame(&mut app, &ctx, vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(app.about.is_none());
    let dir = tempfile::tempdir().unwrap();
    app.preferences_path = Some(dir.path().join("Preferences.json"));
    app.run(Cmd::OpenSettings, &ctx);
    app.run(Cmd::About, &ctx);
    assert!(app.settings_active() && app.about.is_some());
}

#[test]
fn tab_and_font_shortcuts_follow_platform_modifiers() {
    use egui::os::OperatingSystem::{Mac, Nix, Windows};
    for os in [Mac, Windows, Nix] {
        let ctx = Context::default();
        ctx.set_os(os);
        let command = Modifiers::COMMAND | if os == Mac { Modifiers::MAC_CMD } else { Modifiers::CTRL };
        let ctrl = if os == Mac { Modifiers::CTRL } else { command };
        let mut app = App::new(Settings::default(), &[], None, None);
        app.run(Cmd::New, &ctx);
        app.run(Cmd::New, &ctx);
        frame(&mut app, &ctx, vec![key(Key::Num1, command), Event::Text("first".into())]);
        assert_eq!(app.tabs[0].buf.line_text(0), "first");
        for (k, modifiers, index) in [
            (Key::Num8, command, 0),
            (Key::Num9, command, 2),
            (Key::Tab, ctrl, 0),
            (Key::Tab, ctrl | Modifiers::SHIFT, 2),
            (Key::PageUp, command, 1),
            (Key::PageDown, command, 2),
        ] {
            frame(&mut app, &ctx, vec![key(k, modifiers)]);
            assert_eq!(app.cur, index, "{os:?} {k:?}");
        }
        let initial = app.settings.font_size;
        for (k, modifiers, delta) in [
            (Key::Plus, command | Modifiers::SHIFT, 1.0),
            (Key::Equals, command, 2.0),
            (Key::Minus, command, 1.0),
            (Key::Num0, command, 0.0),
        ] {
            frame(&mut app, &ctx, vec![key(k, modifiers)]);
            assert_eq!(app.settings.font_size, initial + delta, "{os:?} {k:?}");
        }
    }
}

#[test]
fn platform_shortcuts_and_ime_commit_use_the_editor() {
    let ctx = Context::default();
    ctx.set_os(egui::os::OperatingSystem::Windows);
    let mut app = App::new(Settings::default(), &[], None, None);
    app.run(Cmd::New, &ctx);
    frame(&mut app, &ctx, vec![Event::Text("first\nlast".to_owned())]);
    frame(
        &mut app,
        &ctx,
        vec![key(Key::Home, Modifiers::CTRL | Modifiers::COMMAND)],
    );
    assert_eq!(app.buf().unwrap().head(), Pt::default());
    frame(
        &mut app,
        &ctx,
        vec![Event::Ime(egui::ImeEvent::Preedit {
            text: "han".to_owned(),
            active_range_chars: None,
        })],
    );
    assert_eq!(app.preedit, "han");
    frame(
        &mut app,
        &ctx,
        vec![Event::Ime(egui::ImeEvent::Commit("汉字".to_owned()))],
    );
    assert_eq!(app.buf().unwrap().line_text(0), "汉字first");
    assert!(app.preedit.is_empty());
    app.run(Cmd::Undo, &ctx);
    assert_eq!(app.buf().unwrap().line_text(0), "first");
}

#[test]
fn ime_preedit_reserves_visual_space_without_editing_the_document() {
    let ctx = Context::default();
    let settings = Settings {
        word_wrap: "on".into(),
        wrap_width: 12,
        translate_tabs_to_spaces: false,
        ..Settings::default()
    };
    let mut app = App::new(settings, &[], None, None);
    app.tabs[0].replace_buffer(Buffer::from_text("甲旧乙\nnext", &app.settings), None);
    let selection = Region::sel(Pt::new(0, 2), Pt::new(0, 1));
    app.tabs[0].buf.set_regions(vec![selection]);
    app.focus_editor(&ctx);
    frame(&mut app, &ctx, vec![]);
    let original = app.tabs[0].doc.y_of(1);
    let revision = app.tabs[0].buf.revision();

    let preedit = "正在组字正在组字正在组字";
    let mut events = vec![Event::Ime(egui::ImeEvent::Preedit {
        text: preedit.into(),
        active_range_chars: Some(2..2),
    })];
    events.extend(tap_tab(Modifiers::NONE));
    let rendered = render_frame(&mut app, &ctx, events);
    let tab = &app.tabs[0];
    let galley = tab.doc.galley(0).unwrap();
    assert_eq!(galley.text(), format!("甲{preedit}乙"));
    assert!(rendered.shapes.iter().any(|shape| {
        matches!(&shape.shape, egui::Shape::Text(text) if std::sync::Arc::ptr_eq(&text.galley, galley))
    }));
    rendered.drop_without_applying_deltas();
    assert!(tab.doc.y_of(1) > original);
    assert_eq!(tab.doc.buffer_column(0, 6), 1);
    assert_eq!(tab.doc.buffer_column(0, tab.doc.galley_column(0, 2)), 2);
    assert_eq!(
        tab.doc.preedit_caret(0).unwrap(),
        crate::paint::caret_rect(galley, 3, app.row_h)
    );
    assert_eq!(tab.buf.revision(), revision);
    assert_eq!(tab.buf.regions(), [selection]);
    assert_eq!(tab.buf.line_text(0), "甲旧乙");
    assert!(app.editor_has_input(&ctx));

    frame(&mut app, &ctx, vec![Event::Ime(egui::ImeEvent::Preedit {
        text: String::new(),
        active_range_chars: None,
    })]);
    assert_eq!(app.tabs[0].doc.galley(0).unwrap().text(), "甲旧乙");
    assert_eq!(app.tabs[0].doc.y_of(1), original);
    assert_eq!(app.tabs[0].buf.revision(), revision);

    frame(&mut app, &ctx, vec![Event::Ime(egui::ImeEvent::Commit("汉".into()))]);
    assert_eq!(app.buf().unwrap().line_text(0), "甲汉乙");
    assert!(app.tabs[0].doc.preedit_caret(0).is_none());
    app.run(Cmd::Undo, &ctx);
    assert_eq!(app.buf().unwrap().line_text(0), "甲旧乙");
    assert_eq!(app.buf().unwrap().regions(), [selection]);
    frame(&mut app, &ctx, tap_tab(Modifiers::NONE));
    assert_eq!(app.buf().unwrap().line_text(0), "甲\t乙");
}

#[test]
fn macos_direct_ime_commits_reach_the_focused_text_target() {
    let ctx = Context::default();
    ctx.set_os(egui::os::OperatingSystem::Mac);
    let mut app = App::new(Settings::default(), &[], None, None);
    app.run(Cmd::New, &ctx);
    let direct_commit = |text: &str| {
        vec![
            Event::Ime(egui::ImeEvent::Preedit {
                text: text.into(),
                active_range_chars: Some(0..0),
            }),
            Event::Ime(egui::ImeEvent::Preedit {
                text: String::new(),
                active_range_chars: None,
            }),
            Event::Ime(egui::ImeEvent::Commit(text.into())),
        ]
    };

    frame(&mut app, &ctx, vec![Event::Text("prefix".into())]);
    for punctuation in ["，", "。"] {
        frame(&mut app, &ctx, direct_commit(punctuation));
    }
    assert_eq!(app.buf().unwrap().line_text(0), "prefix，。");
    app.run(Cmd::Undo, &ctx);
    assert_eq!(app.buf().unwrap().line_text(0), "prefix，");
    app.run(Cmd::Redo, &ctx);
    assert_eq!(app.buf().unwrap().line_text(0), "prefix，。");

    app.run(Cmd::Find, &ctx);
    frame(&mut app, &ctx, vec![]);
    for punctuation in ["，", "。"] {
        frame(&mut app, &ctx, direct_commit(punctuation));
    }
    assert_eq!(app.find_text, "，。");
    assert_eq!(app.buf().unwrap().line_text(0), "prefix，。");
}

#[test]
fn composition_does_not_follow_the_user_to_another_tab() {
    let ctx = Context::default();
    let mut app = App::new(Settings::default(), &[], None, None);
    app.run(Cmd::New, &ctx);
    let preedit = |text: &str| Event::Ime(egui::ImeEvent::Preedit {
        text: text.to_owned(), active_range_chars: None,
    });
    frame(&mut app, &ctx, vec![preedit("han")]);
    frame(&mut app, &ctx, vec![
        key(Key::Tab, Modifiers::CTRL),
        Event::Ime(egui::ImeEvent::Commit("汉".to_owned())),
    ]);
    assert!(app.preedit.is_empty());
    assert!(!app.tabs[0].buf.dirty);
    assert!(!app.tabs[1].buf.dirty);
    app.run(Cmd::NextFile, &ctx);
    frame(&mut app, &ctx, vec![preedit("zi"), preedit(""),
        Event::Ime(egui::ImeEvent::Commit("字".to_owned()))]);
    assert_eq!(app.buf().unwrap().line_text(0), "字");
    app.run(Cmd::Undo, &ctx);
    assert!(app.buf().unwrap().is_empty_file());
}

#[test]
fn accessible_document_exposes_graphemes_and_accepts_current_selection() {
    use egui::accesskit::{Action, ActionData, ActionRequest, Role, TextPosition, TextSelection, TreeId};
    let settings = Settings::default();
    let mut app = App::new(settings.clone(), &[], None, None);
    app.tabs[0].replace_buffer(Buffer::from_text("a\t汉e\u{301}\n👩‍🔬", &settings), None);
    let ctx = Context::default();
    ctx.enable_accesskit();
    app.focus_editor(&ctx);
    let mut output = ctx.run_ui(RawInput::default(), |ui| view::paint(&mut app, ui));
    let tree = output.platform_output.accesskit_update.take().unwrap();
    output.drop_without_applying_deltas();
    let editor_id = edit_id().accesskit_id();
    let editor = tree.nodes.iter().find(|(id, _)| *id == editor_id).unwrap();
    assert_eq!(editor.1.role(), Role::MultilineTextInput);
    let first = tree.nodes.iter().find(|(_, node)| node.value() == Some("a\t汉e\u{301}\n")).unwrap();
    let second = tree.nodes.iter().find(|(_, node)| node.value() == Some("👩‍🔬")).unwrap();
    assert_eq!(first.1.character_lengths(), [1, 1, 3, 3, 1]);
    assert_eq!(second.1.character_lengths(), [11]);
    let descendants = |node: &egui::accesskit::Node| {
        let mut visited = Vec::new();
        let mut pending = node.children().to_vec();
        while let Some(id) = pending.pop() {
            visited.push(id);
            if let Some((_, child)) = tree.nodes.iter().find(|(candidate, _)| *candidate == id) {
                pending.extend_from_slice(child.children());
            }
        }
        visited
    };
    let descendants = descendants(&editor.1);
    assert!(descendants.contains(&first.0));
    assert!(descendants.contains(&second.0));

    let select = Event::AccessKitActionRequest(ActionRequest {
        action: Action::SetTextSelection,
        target_node: editor_id,
        target_tree: TreeId::ROOT,
        data: Some(ActionData::SetTextSelection(TextSelection {
            anchor: TextPosition { node: first.0, character_index: 2 },
            focus: TextPosition { node: second.0, character_index: 1 },
        })),
    });
    frame(&mut app, &ctx, vec![select.clone()]);
    assert_eq!(app.buf().unwrap().selection_text(), "汉e\u{301}\n👩‍🔬");
    app.run(Cmd::New, &ctx);
    frame(&mut app, &ctx, vec![select]);
    assert_eq!(app.buf().unwrap().regions(), [Region::caret(Pt::default())]);
}

#[test]
fn stationary_controls_keep_plain_input_out_of_the_document() {
    let ctx = Context::default();
    let mut app = App::new(Settings::default(), &[], None, None);
    app.started = true;
    app.run(Cmd::New, &ctx);
    let control = Id::unique("test.accessible_control");
    ctx.memory_mut(|memory| memory.request_focus(control));
    let input = RawInput {
        events: vec![Event::Text("misrouted".to_owned()), key(Key::Tab, Modifiers::NONE)],
        ..Default::default()
    };
    ctx.run_ui(input, |ui| {
        ui.interact(ui.max_rect(), control, egui::Sense::focusable_noninteractive());
        app.process_input(&ctx);
    }).drop_without_applying_deltas();
    assert!(app.buf().unwrap().is_empty_file());
    assert!(!app.buf().unwrap().dirty);
}

#[test]
fn text_before_new_tab_in_the_same_frame_stays_in_the_old_tab() {
    let ctx = Context::default();
    let mut app = App::new(Settings::default(), &[], None, None);
    app.run(Cmd::New, &ctx);
    let index = app.cur;
    frame(
        &mut app,
        &ctx,
        vec![
            Event::Text("original tab".to_owned()),
            key(Key::N, Modifiers::COMMAND),
        ],
    );
    assert_eq!(app.tabs[index].buf.line_text(0), "original tab");
    assert!(app.buf().unwrap().is_empty_file());
}

#[test]
fn find_field_receives_text_and_save_as_does_not_open_an_inline_prompt() {
    let ctx = Context::default();
    let settings = Settings::default();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("save.txt");
    let mut app = App::new(settings.clone(), &[], None, None);
    app.tabs[0].replace_buffer(Buffer::from_text("one\nneedle\n", &settings), None);
    frame(&mut app, &ctx, vec![key(Key::F, Modifiers::COMMAND)]);
    frame(&mut app, &ctx, vec![Event::Text("needle".to_owned())]);
    assert_eq!(app.find_text, "needle");
    assert_eq!(app.search.matches.as_ref().unwrap().items.len(), 1);
    assert_eq!(app.buf().unwrap().line_text(0), "one");
    app.run(Cmd::HidePanel, &ctx);
    assert!(app.search.matches.is_none() && app.search.key.is_none());
    app.run(Cmd::SaveAs, &ctx);
    assert!(app.prompt == Prompt::None);
    assert!(app.file_modal_visible());
    assert!(!app.panel_open);
    app.finish_save_dialog(Some(path.clone()), &ctx);
    assert_eq!(std::fs::read_to_string(path).unwrap(), "one\nneedle\n");
}

#[test]
fn find_enter_keeps_focus_and_escape_returns_to_the_document() {
    let ctx = Context::default();
    let settings = Settings::default();
    let mut app = App::new(settings.clone(), &[], None, None);
    app.started = true;
    app.tabs[0].replace_buffer(Buffer::from_text("one\nneedle\nneedle", &settings), None);
    app.focus_editor(&ctx);
    frame(&mut app, &ctx, vec![key(Key::F, Modifiers::COMMAND)]);
    frame(&mut app, &ctx, vec![Event::Text("needle".to_owned())]);

    assert_eq!(app.buf().unwrap().regions()[0].range().start.line, 1);
    assert_eq!(app.search.index, Some(0));
    for line in [2, 1, 2] {
        frame(
            &mut app,
            &ctx,
            vec![
                key(Key::Enter, Modifiers::NONE),
                Event::Key {
                    key: Key::Enter,
                    physical_key: None,
                    pressed: false,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        assert_eq!(app.buf().unwrap().regions()[0].range().start.line, line);
        assert_eq!(app.focused_field(&ctx), Some(find_id()));
    }

    frame(
        &mut app,
        &ctx,
        vec![
            key(Key::Escape, Modifiers::NONE),
            Event::Text("edited".to_owned()),
        ],
    );
    assert!(!app.panel_open);
    assert_eq!(app.buf().unwrap().line_text(2), "edited");
}

#[test]
fn reopening_find_selects_the_query_and_can_seed_from_document_selection() {
    let ctx = Context::default();
    let settings = Settings::default();
    let mut app = App::new(settings.clone(), &[], None, None);
    app.tabs[0].replace_buffer(Buffer::from_text("apple pear pear", &settings), None);
    app.find_text = "apple".to_owned();
    app.tabs[0]
        .buf
        .set_regions(vec![Region::sel(Pt::new(0, 6), Pt::new(0, 10))]);
    app.focus_editor(&ctx);
    frame(&mut app, &ctx, vec![key(Key::F, Modifiers::COMMAND)]);
    assert_eq!(app.find_text, "pear");
    frame(&mut app, &ctx, vec![Event::Text("apple".to_owned())]);
    assert_eq!(app.find_text, "apple");
    assert_eq!(app.buf().unwrap().selection_text(), "apple");
}

#[test]
fn replace_enter_uses_the_new_field_text_and_advances_to_the_next_match() {
    let ctx = Context::default();
    let settings = Settings::default();
    let mut app = App::new(settings.clone(), &[], None, None);
    app.tabs[0].replace_buffer(Buffer::from_text("one one one", &settings), None);
    app.find_text = "one".to_owned();
    app.run(Cmd::Replace, &ctx);
    frame(&mut app, &ctx, vec![]);
    frame(&mut app, &ctx, tap_tab(Modifiers::NONE));
    assert_eq!(app.focused_field(&ctx), Some(replace_id()));
    frame(
        &mut app,
        &ctx,
        vec![
            Event::Text("one!".to_owned()),
            key(Key::Enter, Modifiers::NONE),
        ],
    );
    assert_eq!(app.buf().unwrap().line_text(0), "one! one one");
    assert_eq!(app.buf().unwrap().regions()[0].range().start, Pt::new(0, 5));
    assert_eq!(app.focused_field(&ctx), Some(replace_id()));
    frame(&mut app, &ctx, tap_tab(Modifiers::SHIFT));
    assert_eq!(app.focused_field(&ctx), Some(find_id()));
    app.run(Cmd::Undo, &ctx);
    assert_eq!(app.buf().unwrap().line_text(0), "one one one");
}

#[test]
fn replace_in_selection_keeps_its_range_across_navigation_and_replacements() {
    use egui::accesskit::{Action, ActionRequest, TreeId};
    let ctx = Context::default();
    ctx.enable_accesskit();
    let settings = Settings::default();
    let mut app = App::new(settings.clone(), &[], None, None);
    let original = "一=12 一=23\n一=34 一=45";
    app.tabs[0].replace_buffer(Buffer::from_text(original, &settings), None);
    app.tabs[0].buf.set_regions(vec![Region::sel(Pt::new(1, 4), Pt::new(0, 5))]);
    app.find_text = "一=(\\d+)".into();
    app.find_regex = true;
    app.replace_text = "number\n$1".into();
    app.focus_editor(&ctx);
    app.run(Cmd::Replace, &ctx);
    let mut output = ctx.run_ui(RawInput::default(), |ui| view::paint(&mut app, ui));
    let tree = output.platform_output.accesskit_update.take().unwrap();
    output.drop_without_applying_deltas();
    let scope_label = app.locale.text("find-in-selection");
    let scope_button = tree.nodes.iter()
        .find(|(_, node)| node.label() == Some(scope_label.as_ref()))
        .unwrap().0;
    frame(&mut app, &ctx, vec![Event::AccessKitActionRequest(ActionRequest {
        action: Action::Click,
        target_node: scope_button,
        target_tree: TreeId::ROOT,
        data: None,
    })]);
    assert_eq!(app.search.matches.as_ref().unwrap().items.len(), 2);
    app.run(Cmd::ReplaceCurrent, &ctx);
    assert_eq!(app.search.matches.as_ref().unwrap().items.len(), 1);
    app.run(Cmd::ReplaceAll, &ctx);
    assert_eq!(app.buf().unwrap().as_text(&settings), "一=12 number\n23\nnumber\n34 一=45");

    app.run(Cmd::Undo, &ctx);
    app.run(Cmd::Undo, &ctx);
    assert_eq!(app.buf().unwrap().as_text(&settings), original);
    app.run(Cmd::ReplaceAll, &ctx);
    assert!(app.find_scope_stale());
    assert_eq!(app.buf().unwrap().as_text(&settings), original);

    app.focus_editor(&ctx);
    app.tabs[0].buf.set_regions(vec![Region::sel(Pt::new(0, 0), Pt::new(0, 4))]);
    app.run(Cmd::Replace, &ctx);
    app.run(Cmd::ReplaceAll, &ctx);
    assert_eq!(app.buf().unwrap().as_text(&settings), "number\n12 一=23\n一=34 一=45");
}

#[test]
fn scrolling_a_c_header_past_a_quoted_include_keeps_folding_available() {
    let ctx = Context::default();
    let settings = Settings {
        git_enabled: false,
        ..Settings::default()
    };
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("widget.h");
    let padding = "\n".repeat(100);
    let text = format!(
        "{padding}#include \"dependency.h\"\n\nstruct Widget {{\n    int value;\n}};\n{padding}"
    );
    std::fs::write(&path, text).unwrap();
    let mut app = App::new(settings, &[path], None, None);
    frame(&mut app, &ctx, vec![]);
    assert_eq!(app.buf().unwrap().scroll_y, 0.0);

    let pos = app.reg.text.center();
    let delta = egui::vec2(0.0, -99.0 * app.row_h);
    frame(
        &mut app,
        &ctx,
        vec![
            Event::PointerMoved(pos),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta,
                source: egui::MouseWheelSource::Trackpad,
                phase: egui::TouchPhase::Move,
                modifiers: Modifiers::NONE,
            },
        ],
    );
    let header = 102;
    let tab = &app.tabs[0];
    assert!(tab.buf.scroll_y > 0.0);
    assert!(tab
        .doc
        .visible_lines(tab.buf.scroll_y, app.reg.text.height())
        .contains(&header));

    app.run(Cmd::FoldAt(header), &ctx);
    assert_eq!(app.tabs[0].doc.next_visible(header, 1), header + 3);
}

#[test]
fn a_search_hit_inside_a_fold_reveals_its_document_line() {
    let ctx = Context::default();
    let settings = Settings::default();
    let mut app = App::new(settings.clone(), &[], None, None);
    let buffer = Buffer::from_text("fn main() {\n    marker();\n}\nnext();\n", &settings);
    app.tabs[0].replace_buffer(buffer, None);
    app.tabs[0].buf.lang = crate::syntax::Lang::Rust;
    app.run(Cmd::FoldAt(0), &ctx);
    frame(&mut app, &ctx, vec![]);
    assert_eq!(app.tabs[0].folds, [1..3]);
    assert_eq!(app.tabs[0].doc.next_visible(0, 1), 3);
    app.find_text = "marker".to_owned();
    app.run(Cmd::FindNext, &ctx);
    assert_eq!(app.buf().unwrap().head().line, 1);
    assert!(app.tabs[0].folds.is_empty());
}

#[test]
fn reload_rejects_previous_accesskit_selection() {
    use egui::accesskit::{
        Action, ActionData, ActionRequest, TextPosition, TextSelection, TreeId,
    };
    let ctx = Context::default();
    ctx.enable_accesskit();
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("document.txt");
    std::fs::write(&path, "old text").unwrap();
    let mut app = App::new(Settings::default(), std::slice::from_ref(&path), None, None);
    app.focus_editor(&ctx);
    let mut output = ctx.run_ui(RawInput::default(), |ui| view::paint(&mut app, ui));
    let tree = output.platform_output.accesskit_update.take().unwrap();
    output.drop_without_applying_deltas();
    let old_node = tree
        .nodes
        .iter()
        .find(|(_, node)| node.value() == Some("old text"))
        .unwrap()
        .0;

    let original_version = app.tabs[0].document_version();
    std::fs::write(&path, "new text").unwrap();
    app.run(Cmd::Reload, &ctx);
    assert_ne!(app.tabs[0].document_version(), original_version);
    assert_eq!(app.buf().unwrap().line_text(0), "new text");
    frame(&mut app, &ctx, vec![]);
    let select = Event::AccessKitActionRequest(ActionRequest {
        action: Action::SetTextSelection,
        target_node: edit_id().accesskit_id(),
        target_tree: TreeId::ROOT,
        data: Some(ActionData::SetTextSelection(TextSelection {
            anchor: TextPosition {
                node: old_node,
                character_index: 0,
            },
            focus: TextPosition {
                node: old_node,
                character_index: 3,
            },
        })),
    });
    frame(&mut app, &ctx, vec![select]);
    assert_eq!(app.buf().unwrap().selection_text(), "");
}

#[test]
fn background_save_commits_the_tab_that_started_it() {
    let ctx = Context::default();
    let settings = Settings::default();
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("first.txt");
    std::fs::write(&path, "first").unwrap();
    let mut app = App::new(settings, &[path.clone()], None, None);
    app.tabs[0].buf.background_save = true;
    app.tabs[0].buf.insert("new ", 0.0);
    app.run(Cmd::Save, &ctx);
    assert!(app.tabs[0].is_saving() && app.tabs[0].buf.dirty);
    app.run(Cmd::New, &ctx);
    app.tabs[app.cur].buf.insert("second", 0.0);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while app.is_saving() && std::time::Instant::now() < deadline {
        app.finish_save(&ctx);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(!app.is_saving());
    assert!(!app.tabs[0].buf.dirty);
    assert_eq!(app.buf().unwrap().line_text(0), "second");
    assert_eq!(std::fs::read_to_string(path).unwrap(), "new first");
}

#[test]
fn snippet_tab_expands_and_navigates_placeholders_in_the_editor() {
    let ctx = Context::default();
    let settings = Settings {
        tab_size: 4,
        translate_tabs_to_spaces: true,
        ..Settings::default()
    };
    let mut app = App::new(settings, &[], None, None);
    let mut buffer = Buffer::from_text("class Example:\n    def", &app.settings);
    buffer.path = Some("example.py".into());
    buffer.set_single_caret(Pt::new(1, 7));
    app.tabs[0].replace_buffer(buffer, None);
    frame(&mut app, &ctx, vec![]);
    app.focus_editor(&ctx);
    let tab = key(Key::Tab, Modifiers::NONE);

    frame(&mut app, &ctx, vec![tab.clone()]);
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "class Example:\n    def name(args):\n        pass");
    assert_eq!(app.buf().unwrap().selection_text(), "name");
    app.run(Cmd::Undo, &ctx);
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "class Example:\n    def");
    assert_eq!(app.buf().unwrap().head(), Pt::new(1, 7));

    frame(&mut app, &ctx, vec![tab.clone(), Event::Text("名称".into()), tab.clone()]);
    assert_eq!(app.buf().unwrap().selection_text(), "args");
    frame(&mut app, &ctx, vec![key(Key::Tab, Modifiers::SHIFT)]);
    assert_eq!(app.buf().unwrap().selection_text(), "名称");
    frame(&mut app, &ctx, vec![tab.clone(), tab.clone()]);
    assert_eq!(app.buf().unwrap().selection_text(), "pass");
    frame(&mut app, &ctx, vec![Event::Text("return 1\n        # done".into()), tab]);
    assert_eq!(app.buf().unwrap().head(), Pt::new(3, 14));
    assert!(!app.buf().unwrap().has_active_snippet());
    assert_eq!(app.buf().unwrap().as_text(&app.settings),
        "class Example:\n    def 名称(args):\n        return 1\n        # done");
}

#[test]
fn custom_editor_shortcut_runs_a_text_command_and_respects_find_focus() {
    let ctx = Context::default();
    ctx.set_os(egui::os::OperatingSystem::Windows);
    let settings = Settings {
        key_bindings: serde_json::from_str(r#"{"F8":"cmd-sort-lines"}"#).unwrap(),
        ..Settings::default()
    };
    let mut app = App::new(settings, &[], None, None);
    let text = "z\na\n";
    app.tabs[0].replace_buffer(Buffer::from_text(text, &app.settings), None);
    frame(&mut app, &ctx, vec![]);
    app.focus_editor(&ctx);
    let modifiers = Modifiers::CTRL | Modifiers::COMMAND | Modifiers::SHIFT;
    app.run(Cmd::Find, &ctx);
    frame(&mut app, &ctx, vec![key(Key::F8, Modifiers::NONE)]);
    assert_eq!(app.buf().unwrap().as_text(&app.settings), text);
    assert_eq!(app.focused_field(&ctx), Some(find_id()));

    app.focus_editor(&ctx);
    frame(&mut app, &ctx, vec![key(Key::B, modifiers)]);
    assert_eq!(app.buf().unwrap().as_text(&app.settings), text);
    frame(&mut app, &ctx, vec![key(Key::F8, Modifiers::NONE)]);
    assert_eq!(app.buf().unwrap().as_text(&app.settings), "a\nz\n");
    app.run(Cmd::Undo, &ctx);
    assert_eq!(app.buf().unwrap().as_text(&app.settings), text);
}

#[cfg(unix)]
#[test]
fn external_command_uses_palette_context_and_streams_process_output() {
    let ctx = Context::default();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("test file; name.py");
    std::fs::write(&file, "saved").unwrap();
    let settings = Settings {
        git_enabled: false,
        interface_language: crate::i18n::Language::English,
        external_commands: serde_json::from_value(serde_json::json!([
            {
                "name": "Check Python file",
                "command": "/bin/sh",
                "args": ["-c", "printf '%s\\n%s\\n' \"$1\" \"$PWD\"; printf 'fixture error' >&2; exit 7", "fixture", "${file}"],
                "cwd": "${project_dir}",
                "extensions": ["PY"]
            },
            {"name": "Other file", "command":"/usr/bin/true", "extensions":["rs"]}
        ])).unwrap(),
        ..Settings::default()
    };
    let mut app = App::new(settings, &[file.clone()], Some(dir.path().to_owned()), None);
    app.run(Cmd::RunExternalCommand, &ctx);
    let overlay = app.overlay.as_ref().unwrap();
    assert_eq!(overlay.candidates.get(0).unwrap().label, "Check Python file");
    assert!(overlay.candidates.get(1).is_none());
    app.overlay_activate(Some(0), &ctx);
    assert!(app.panel_open && matches!(app.panel, PanelKind::Output));
    finish_external_command(&mut app, &ctx);
    assert!(app.output_lines.contains(&file.display().to_string()), "{:?}", app.output_lines);
    assert!(app.output_lines.contains(&dir.path().canonicalize().unwrap().display().to_string())
        || app.output_lines.contains(&dir.path().display().to_string()));
    assert!(app.output_lines.contains(&"[stderr] fixture error".to_owned()));
    assert!(app.output_lines.last().unwrap().contains("(7)"));

    frame(&mut app, &ctx, vec![]);
    frame(&mut app, &ctx, vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(!app.panel_open);
    frame(
        &mut app,
        &ctx,
        vec![key(Key::P, Modifiers::SHIFT | Modifiers::COMMAND)],
    );
    frame(
        &mut app,
        &ctx,
        vec![Event::Text("Show Output".into()), key(Key::Enter, Modifiers::NONE)],
    );
    assert!(app.panel_open && matches!(app.panel, PanelKind::Output));
    frame(&mut app, &ctx, vec![Event::Text("edited".into())]);
    assert!(app.buf().unwrap().line_text(0).contains("edited"));
}

#[cfg(unix)]
#[test]
fn external_command_shortcut_respects_focus_and_can_stop_a_job() {
    let ctx = Context::default();
    let settings = Settings {
        git_enabled: false,
        interface_language: crate::i18n::Language::English,
        external_commands: serde_json::from_str(r#"[
            {"name":"Wait fixture","command":"/bin/sleep","args":["30"],"shortcut":"F8"},
            {"name":"Needs file","command":"/usr/bin/printf","args":["${file}"]}
        ]"#).unwrap(),
        ..Settings::default()
    };
    let mut app = App::new(settings, &[], None, None);
    app.run(Cmd::LaunchExternalCommand("Needs file".into()), &ctx);
    assert!(!app.external_command_running());
    assert!(app.status.contains("${file}"));
    frame(&mut app, &ctx, vec![]);
    app.run(Cmd::Find, &ctx);
    frame(&mut app, &ctx, vec![key(Key::F8, Modifiers::NONE)]);
    assert!(!app.external_command_running());
    let mut release = key(Key::F8, Modifiers::NONE);
    if let Event::Key { pressed, .. } = &mut release {
        *pressed = false;
    }
    app.focus_editor(&ctx);
    frame(&mut app, &ctx, vec![release, key(Key::F8, Modifiers::NONE)]);
    assert!(app.external_command_running());
    app.run(Cmd::StopExternalCommand, &ctx);
    finish_external_command(&mut app, &ctx);
    assert!(app.output_lines.last().unwrap().contains("stopped"), "{:?}", app.output_lines);
}

#[cfg(unix)]
fn finish_external_command(app: &mut App, ctx: &Context) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while app.external_command_running() && std::time::Instant::now() < deadline {
        app.poll_external_command(ctx);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(!app.external_command_running(), "{:?}", app.output_lines);
}

#[test]
fn preview_search_jumps_to_another_page_and_rejects_a_changed_file() {
    use crate::file_io::{read_page, Encoding, PAGE_BYTES};
    use std::io::{Seek, SeekFrom, Write};
    use std::sync::atomic::AtomicBool;
    let ctx = Context::default();
    let mut file = tempfile::NamedTempFile::new().unwrap();
    file.as_file_mut().seek(SeekFrom::Start(PAGE_BYTES - 2)).unwrap();
    file.write_all("\r\n第二页 needle\n".as_bytes()).unwrap();
    file.flush().unwrap();
    let settings = Settings { git_enabled: false, ..Settings::default() };
    let mut app = App::new(settings, &[], None, None);
    let (text, format, stamp, offset, len) = read_page(
        file.path(), 0, Some(Encoding::Utf8), Encoding::Utf8, &AtomicBool::new(false),
    ).unwrap();
    let buffer = Buffer::from_page(&text, file.path(), format, stamp, &app.settings);
    app.tabs[0].replace_buffer(buffer, Some(crate::loading::Page {
        offset,
        len,
        encoding: Some(Encoding::Utf8),
    }));

    frame(&mut app, &ctx, vec![]);
    app.run(Cmd::FindInLargeFile, &ctx);
    frame(&mut app, &ctx, vec![Event::Text("needle".into())]);
    assert_eq!(app.project_search.query, "needle");
    frame(&mut app, &ctx, vec![key(Key::Enter, Modifiers::NONE)]);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while app.project_search.search.running() && std::time::Instant::now() < deadline {
        app.project_search.search.poll();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(app.project_search.search.results.as_ref().unwrap().count, 1);
    app.open_project_hit(0, 0, &ctx);
    assert!(app.is_loading());
    while app.is_loading() && std::time::Instant::now() < deadline {
        app.finish_loads(&ctx);
        app.finish_project_jump(&ctx);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(app.tabs[0].page.unwrap().offset, PAGE_BYTES);
    assert_eq!(app.buf().unwrap().selection_text(), "needle");

    file.write_all(b"changed\n").unwrap();
    app.open_project_hit(0, 0, &ctx);
    assert_eq!(app.status, app.locale.text("project-search-stale"));
}

#[test]
fn table_filter_consumes_typing_and_escape_restores_document_input() {
    let ctx = Context::default();
    let mut app = App::new(Settings::default(), &[], None, None);
    app.tabs[0].buf = Buffer::from_text("name\nAlpha\nBeta", &app.settings);
    app.tabs[0].buf.path = Some("sample.csv".into());
    app.started = true;
    app.run(Cmd::ToggleTablePreview, &ctx);
    let data = crate::table::Data::parse("name\nAlpha\nBeta", b',').unwrap();
    let preview = app.tabs[0].table_preview.as_mut().unwrap();
    preview.content = table_preview::Content::Ready(data);
    preview.refresh_rows();
    frame(&mut app, &ctx, vec![]);
    let filter = table_preview::Preview::filter_id(app.tabs[0].id);
    ctx.memory_mut(|memory| memory.request_focus(filter));

    frame(&mut app, &ctx, vec![Event::Text("beta".into())]);
    let preview = app.tabs[0].table_preview.as_ref().unwrap();
    assert_eq!(preview.query, "beta");
    assert_eq!(preview.rows, [2]);
    assert_eq!(app.tabs[0].buf.as_text(&app.settings), "name\nAlpha\nBeta");

    frame(&mut app, &ctx, vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(!app.table_preview_active());
    frame(&mut app, &ctx, vec![Event::Text("X".into())]);
    assert_eq!(app.tabs[0].buf.as_text(&app.settings), "Xname\nAlpha\nBeta");
}
