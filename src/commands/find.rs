//! Find panel state, version-checked navigation, and buffer replacements.

use crate::cmd::PanelKind;
use crate::search::Navigation;
use crate::ui::App;

impl App {
    pub(super) fn open_find(&mut self, replace: bool, ctx: &egui::Context) {
        if self.settings.find_selected_text && !self.find_regex && self.focused_field(ctx).is_none()
        {
            if let Some(buffer) = self.buf().filter(|buffer| buffer.regions().len() == 1) {
                let range = buffer.regions()[0].range();
                if range.start.line == range.end.line
                    && (1..120).contains(&(range.end.col - range.start.col))
                {
                    self.find_text = buffer.selection_text();
                }
            }
        }
        self.panel_open = true;
        self.settings.panel_visible = true;
        self.panel = if replace {
            PanelKind::Replace
        } else {
            PanelKind::Find
        };
        let id = crate::ui::find_id();
        self.focus(ctx, id);
        let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(self.find_text.chars().count()),
            )));
        state.store(ctx, id);
        self.preview_find(ctx);
    }

    pub fn run_find(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get(self.cur) else {
            return;
        };
        let key = crate::search::Key {
            document: tab.document_version(),
            query: crate::search::Query {
                text: self.find_text.clone(),
                regex: self.find_regex,
                case: self.find_case,
                word: self.find_word,
            },
        };
        if self.search.key.as_ref() != Some(&key) {
            self.search.start(key, &tab.buf, ctx);
        }
    }

    pub fn preview_find(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get(self.cur) else { return };
        let point = tab
            .buf
            .regions()
            .last()
            .unwrap()
            .range()
            .start;
        self.run_find(ctx);
        if self.panel_open && matches!(self.panel, PanelKind::Find | PanelKind::Replace) {
            self.search.request_navigation(Navigation::AtOrAfter(point));
            self.apply_find_navigation(ctx);
        }
    }

    pub fn apply_find_navigation(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get_mut(self.cur) else { return };
        if !self.search.is_for_document(tab.document_version()) {
            return;
        }
        if let Some((index, region)) = self.search.take_navigation() {
            tab.buf.set_regions(vec![region]);
            self.search.index = Some(index);
            self.scroll_to_caret();
            ctx.request_repaint();
        }
    }

    pub(super) fn find_step(&mut self, forward: bool, ctx: &egui::Context) {
        if self.find_text.is_empty() {
            self.open_find(false, ctx);
            return;
        }
        self.run_find(ctx);
        if self.search.cancelled {
            self.search.key = None;
            self.run_find(ctx);
        }
        if self
            .search
            .matches
            .as_ref()
            .is_some_and(|matches| matches.items.is_empty())
        {
            self.set_message("find-none");
            return;
        }
        let regions = self.tabs[self.cur].buf.regions();
        let region = regions.last().unwrap();
        let range = region.range();
        let current_zero_width = region.is_empty() && self.search.current_index(regions).is_some();
        let direction = if !forward {
            Navigation::Before(range.start)
        } else if current_zero_width {
            Navigation::After(range.end)
        } else {
            Navigation::AtOrAfter(range.end)
        };
        self.search.request_navigation(direction);
        self.apply_find_navigation(ctx);
    }

    pub(super) fn replace_current(&mut self, all: bool, ctx: &egui::Context) {
        self.run_find(ctx);
        let Some(results) = &self.search.matches else {
            return;
        };
        if results.items.is_empty() {
            self.set_message("find-none");
            return;
        }
        if all && results.limited {
            self.set_message("status-replace-narrow");
            return;
        }
        let tab = &mut self.tabs[self.cur];
        let hits = if all {
            &results.items[..]
        } else {
            let region = tab.buf.regions().last().unwrap();
            let index = results
                .index_of(region.range())
                .or_else(|| results.navigate(Navigation::AtOrAfter(region.head)))
                .unwrap();
            &results.items[index..=index]
        };
        let count = hits.len();
        let zero_width = hits[0].region.is_empty();
        let preserve_case = self.preserve_case && !self.find_case;
        let source = preserve_case.then(|| tab.buf.lines().clone());
        let replacements = hits.iter().rev().map(|hit| {
            (
                hit.region.range(),
                results.replacement(
                    hit,
                    &self.replace_text,
                    self.find_regex,
                    preserve_case,
                    source
                        .as_ref()
                        .map_or("", |lines| &lines[hit.region.range().start.line]),
                ),
            )
        });
        let end = tab
            .buf
            .replace_ranges(replacements, self.time * 1000.0)
            .unwrap();
        if !all {
            tab.buf.set_single_caret(end);
        }
        self.set_status(&self.locale.with("status-replaced", [("count", count.into())]));
        self.after_edit(ctx);
        self.run_find(ctx);
        if !all {
            self.search.request_navigation(if zero_width {
                Navigation::After(end)
            } else {
                Navigation::AtOrAfter(end)
            });
            self.apply_find_navigation(ctx);
        }
    }
}
