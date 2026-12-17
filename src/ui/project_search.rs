use super::{App, Tab};
use crate::buffer::Region;
use crate::file_io::Encoding;
use crate::project_search::{Preview, Search, Source};
use crate::search::Query;
use egui::{Context, Id};

#[derive(Default)]
pub(crate) struct Panel {
    pub open: bool,
    pub query: String,
    pub filter: String,
    pub regex: bool,
    pub case: bool,
    pub search: Search,
    pub preview: Option<Preview>,
    jump: Option<Jump>,
}

struct Jump {
    tab: u64,
    source: Source,
    region: Region,
    page_offset: Option<u64>,
}

pub(crate) fn field_ids() -> [Id; 2] {
    [
        Id::unique("project_search_query"),
        Id::unique("project_search_filter"),
    ]
}

impl App {
    pub(crate) fn open_project_search(&mut self, ctx: &Context) {
        if self.project_search.preview.take().is_some() {
            self.project_search.search = Search::default();
            self.project_search.jump = None;
        }
        self.show_search_sidebar(ctx);
    }

    pub(crate) fn open_preview_search(&mut self, ctx: &Context) {
        let preview = self.tabs.get(self.cur).and_then(|tab| {
            tab.page?;
            Some(Preview {
                tab: tab.id,
                path: tab.buf.path.clone()?,
                stamp: tab.buf.disk_stamp.clone()?,
                encoding: tab.buf.format.encoding,
            })
        });
        let Some(preview) = preview else {
            self.set_message("preview-search-requires-preview");
            return;
        };
        if !preview.supports_search() {
            self.set_message("preview-search-encoding");
            return;
        }
        if self.project_search.preview.as_ref() != Some(&preview) {
            self.project_search.preview = Some(preview);
            self.project_search.search = Search::default();
            self.project_search.jump = None;
        }
        self.show_search_sidebar(ctx);
    }

    fn show_search_sidebar(&mut self, ctx: &Context) {
        self.project_search.open = true;
        self.side_open = true;
        self.source_control.open = false;
        self.focus(ctx, field_ids()[0]);
    }

    pub(crate) fn close_project_search(&mut self, ctx: &Context) {
        if std::mem::take(&mut self.project_search.open) {
            self.project_search.search.cancel();
            self.project_search.jump = None;
            if !self.edit_focus {
                self.focus_editor(ctx);
            }
        }
    }

    pub(crate) fn search_project(&mut self, ctx: &Context) {
        if let Some(preview) = self.project_search.preview.clone() {
            let panel = &mut self.project_search;
            panel.search.start_preview(
                preview,
                panel.query.clone(),
                panel.case,
                ctx.clone(),
            );
            return;
        }
        let open = self
            .tabs
            .iter()
            .filter_map(|tab| {
                if tab.page.is_some() || tab.pending_view.is_some() || self.tab_is_loading(tab.id) {
                    return None;
                }
                let path = tab.buf.path.clone()?;
                Some((path, tab.document_version(), tab.buf.lines().clone()))
            })
            .collect();
        let panel = &mut self.project_search;
        panel.search.start(
            self.folders.clone(),
            open,
            Query {
                text: panel.query.clone(),
                regex: panel.regex,
                case: panel.case,
                word: false,
            },
            &panel.filter,
            Encoding::from_setting(&self.settings.fallback_encoding),
            ctx.clone(),
        );
    }

    pub(crate) fn open_project_hit(&mut self, file_index: usize, hit_index: usize, ctx: &Context) {
        let Some(file) = self
            .project_search
            .search
            .results
            .as_ref()
            .and_then(|results| results.files.get(file_index))
        else {
            return;
        };
        let path = file.path.clone();
        let Some(hit) = file.hits.get(hit_index) else {
            return;
        };
        let region = hit.region;
        let page_offset = hit.page_offset;
        let source = file.source.clone();
        self.project_search.jump = None;
        let tab = match &source {
            Source::Preview(preview) => {
                let offset = page_offset.expect("paged search hit");
                if !self.open_preview_search_page(preview, offset, ctx) {
                    self.set_message("project-search-stale");
                    return;
                }
                preview.tab
            }
            Source::Open(version) => {
                let Some(index) = self
                    .tabs
                    .iter()
                    .position(|tab| tab.document_version() == *version)
                else {
                    self.set_message("project-search-stale");
                    return;
                };
                self.cur = index;
                self.sync_split();
                self.focus_editor(ctx);
                self.tabs[index].id
            }
            Source::Disk { .. } => {
                self.open_path(&path, ctx);
                let Some(tab) = self
                    .tabs
                    .get(self.cur)
                    .filter(|tab| tab.buf.path.as_ref() == Some(&path))
                else {
                    return;
                };
                tab.id
            }
        };
        self.project_search.jump = Some(Jump {
            tab,
            source,
            region,
            page_offset,
        });
        self.finish_project_jump(ctx);
    }

    pub(super) fn finish_project_jump(&mut self, ctx: &Context) {
        let Some(jump) = self.project_search.jump.take() else {
            return;
        };
        if self.tabs.get(self.cur).map(|tab| tab.id) != Some(jump.tab) {
            return;
        }
        if self.tab_is_loading(jump.tab) {
            self.project_search.jump = Some(jump);
            return;
        }
        let tab: &mut Tab = &mut self.tabs[self.cur];
        let current = match jump.source {
            Source::Open(version) => tab.document_version() == version,
            Source::Preview(preview) => {
                tab.buf.path.as_ref() == Some(&preview.path)
                    && tab.buf.disk_stamp.as_ref() == Some(&preview.stamp)
                    && tab.buf.format.encoding == preview.encoding
                    && tab.page.is_some_and(|page| Some(page.offset) == jump.page_offset)
            }
            Source::Disk { stamp, encoding } => {
                !tab.buf.dirty
                    && tab.buf.format.encoding == encoding
                    && tab.buf.disk_stamp.as_ref() == Some(&stamp)
            }
        };
        if !current || tab.page.is_some() != jump.page_offset.is_some() || tab.pending_view.is_some() {
            self.set_message("project-search-stale");
            return;
        }
        tab.show_line(jump.region.anchor.line);
        tab.buf.set_regions(vec![jump.region]);
        tab.buf.reveal = Some(jump.region.head);
        self.after_edit(ctx);
    }
}
