//! Find panel state, version-checked navigation, and buffer replacements.

use crate::buffer::{DocumentVersion, Pt};
use crate::cmd::PanelKind;
use crate::search::Navigation;
use crate::ui::App;
use std::ops::Range;

impl App {
    pub(super) fn open_find(&mut self, replace: bool, ctx: &egui::Context) {
        if self.focused_field(ctx).is_none() && (!self.search.in_selection || self.find_scope_stale())
        {
            let selection = self.editor_find_selection();
            if self.settings.find_selected_text
                && !self.find_regex
                && selection.as_ref().is_some_and(|(_, range)| {
                    range.start.line == range.end.line
                        && (1..120).contains(&(range.end.col - range.start.col))
                })
            {
                self.find_text = self.tabs[self.cur].buf.selection_text();
            }
            if selection.is_some() || !self.search.in_selection {
                self.search.selection = selection;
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

    fn editor_find_selection(&self) -> Option<(DocumentVersion, Range<Pt>)> {
        let tab = self.tabs.get(self.cur)?;
        let [region] = tab.buf.regions() else {
            return None;
        };
        (!region.is_empty()).then(|| (tab.document_version(), region.range()))
    }

    pub(crate) fn find_scope_stale(&self) -> bool {
        self.search.in_selection
            && self.search.selection.as_ref().is_none_or(|(version, _)| {
                self.tabs.get(self.cur).is_none_or(|tab| tab.document_version() != *version)
            })
    }

    fn find_scope_candidate(&self, ctx: &egui::Context) -> Option<(DocumentVersion, Range<Pt>)> {
        if self.edit_focus && self.focused_field(ctx).is_none() {
            return self.editor_find_selection();
        }
        let version = self.tabs.get(self.cur)?.document_version();
        self.search.selection
            .as_ref()
            .filter(|(document, _)| *document == version)
            .cloned()
    }

    pub(crate) fn can_toggle_find_scope(&self, ctx: &egui::Context) -> bool {
        self.search.in_selection || self.find_scope_candidate(ctx).is_some()
    }

    pub(crate) fn toggle_find_scope(&mut self, ctx: &egui::Context) {
        if self.search.in_selection {
            self.search.in_selection = false;
        } else if let Some(selection) = self.find_scope_candidate(ctx) {
            self.search.selection = Some(selection);
            self.search.in_selection = true;
        }
        self.preview_find(ctx);
    }

    pub fn run_find(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get(self.cur) else {
            return;
        };
        if self.find_scope_stale() {
            self.search.clear_results();
            return;
        }
        let key = crate::search::Key {
            document: tab.document_version(),
            query: crate::search::Query {
                text: self.find_text.clone(),
                regex: self.find_regex,
                case: self.find_case,
                word: self.find_word,
            },
            selection: self.search.selection
                .as_ref()
                .filter(|_| self.search.in_selection)
                .map(|(_, range)| range.clone()),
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
        let source = tab.buf.lines().clone();
        let replacements = results.replacements(hits, &source, &self.replace_text, preserve_case);
        let mut selection = self.search.selection.as_mut().filter(|_| self.search.in_selection);
        let tracked = selection.as_mut().map(|(_, range)| &mut range.end);
        let end = tab.buf
            .replace_ranges_tracking(replacements, self.time * 1000.0, tracked)
            .unwrap();
        if let Some((version, _)) = selection {
            *version = tab.document_version();
        }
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
