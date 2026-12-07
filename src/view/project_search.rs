use crate::cmd::Cmd;
use crate::ui::{project_search::field_ids, App};
use egui::{Button, Context, Key, Label, RichText, ScrollArea, TextEdit, Ui};

pub(super) fn show(app: &mut App, ui: &mut Ui, ctx: &Context) {
    let locale = app.locale;
    ui.label(RichText::new(locale.text("project-search-title")).strong());
    if app.folders.is_empty() {
        ui.label(locale.text("project-search-open-folder"));
        if ui.button(locale.text("cmd-open-folder")).clicked() {
            app.run(Cmd::OpenFolder(None), ctx);
        }
        return;
    }

    let panel = &mut app.project_search;
    let running = panel.search.running();
    let [query_id, filter_id] = field_ids();
    let enter = ui.input(|input| input.key_pressed(Key::Enter));
    let mut submit = false;
    let mut changed = false;
    ui.add_enabled_ui(!running, |ui| {
        let query = ui.add(
            TextEdit::singleline(&mut panel.query)
                .id(query_id)
                .hint_text(locale.text("find-placeholder"))
                .desired_width(f32::INFINITY),
        );
        let filter = ui.add(
            TextEdit::singleline(&mut panel.filter)
                .id(filter_id)
                .hint_text(locale.text("project-search-filter"))
                .desired_width(f32::INFINITY),
        );
        submit = (query.lost_focus() || filter.lost_focus()) && enter;
        changed = query.changed() || filter.changed();
        ui.horizontal_wrapped(|ui| {
            changed |= ui
                .checkbox(&mut panel.case, locale.text("project-search-case"))
                .changed();
            changed |= ui
                .checkbox(&mut panel.regex, locale.text("project-search-regex"))
                .changed();
        });
    });
    if running {
        if ui.button(locale.text("project-search-cancel")).clicked() {
            panel.search.cancel();
        }
    } else {
        let button = egui::Button::new(locale.text("cmd-find"));
        submit |= ui.add_enabled(!panel.query.is_empty(), button).clicked();
    }
    if changed {
        panel.search = Default::default();
    }
    if submit {
        app.search_project(ctx);
    }

    let search = &app.project_search.search;
    if search.cancelled {
        ui.label(locale.text("project-search-cancelled"));
    } else if search.running() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(locale.text("project-search-running"));
        });
    } else if let Some(error) = &search.error {
        ui.label(locale.with("project-search-error", [("error", error.as_str().into())]));
    }
    let Some(results) = &search.results else {
        return;
    };
    ui.label(locale.with(
        "project-search-summary",
        [
            ("hits", results.count.into()),
            ("files", results.files.len().into()),
        ],
    ));
    if results.limited {
        ui.label(locale.text("project-search-limited"));
    }
    if results.skipped > 0 {
        ui.label(locale.with(
            "project-search-skipped",
            [("files", results.skipped.into())],
        ));
    }

    let mut rows = Vec::with_capacity(results.files.len() + results.count);
    for (index, file) in results.files.iter().enumerate() {
        rows.push((index, None));
        rows.extend((0..file.hits.len()).map(|hit| (index, Some(hit))));
    }
    let mut selected = None;
    let row_height = crate::theme::SIDEBAR_ROW_HEIGHT;
    ScrollArea::vertical()
        .id_salt("project-search-results")
        .show_rows(ui, row_height, rows.len(), |ui, range| {
            for (file, hit) in rows[range].iter().copied() {
                let group = &results.files[file];
                if let Some(hit) = hit {
                    let found = &group.hits[hit];
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        let line = format!("{}  {}", found.region.anchor.line + 1, found.snippet);
                        let row = ui.add(
                            Button::new(line)
                                .frame_when_inactive(false)
                                .truncate()
                                .min_size(egui::vec2(0.0, row_height)),
                        );
                        if row.clicked() {
                            selected = Some((file, hit));
                        }
                    });
                } else {
                    ui.horizontal(|ui| {
                        ui.set_min_height(row_height);
                        ui.add(
                            Label::new(RichText::new(group.label.to_string_lossy()).strong())
                                .truncate(),
                        )
                        .on_hover_text(group.path.to_string_lossy());
                    });
                }
            }
        });
    if let Some((file, hit)) = selected {
        app.open_project_hit(file, hit, ctx);
    }
}
