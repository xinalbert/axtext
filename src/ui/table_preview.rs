//! Document-scoped table previews and background parsing.

use super::{App, Tab};
use crate::buffer::DocumentVersion;
use crate::cmd::{Cmd, PanelKind};
use crate::table::{self, Data, Error};
use egui::{Context, Id};
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub(crate) struct Preview {
    version: DocumentVersion,
    delimiter: Option<u8>,
    pub(crate) content: Content,
    pub(crate) header: bool,
    pub(crate) query: String,
    pub(crate) sort: Option<(usize, bool)>,
    pub(crate) rows: Vec<usize>,
    pub(crate) reset_scroll: bool,
}

pub(crate) enum Content {
    Loading(Receiver<Result<Data, Error>>),
    Ready(Data),
    Failed(Error),
}

impl Preview {
    pub(crate) fn filter_id(tab: u64) -> Id {
        Id::unique(("axtext.table.filter", tab))
    }

    fn start(tab: &Tab, ctx: &Context) -> Self {
        let delimiter = tab.buf.path.as_deref().and_then(table::delimiter);
        let content = match delimiter {
            None => Content::Failed(Error::Unsupported),
            Some(_) if tab.page.is_some() => Content::Failed(Error::Paged),
            Some(delimiter) => {
                let snapshot = tab.buf.draft_snapshot();
                let (send, receive) = mpsc::sync_channel(1);
                let viewport = ctx.viewport_id();
                let wake = ctx.clone();
                match std::thread::Builder::new()
                    .name("table-preview".into())
                    .spawn(move || {
                        let result = snapshot
                            .text_within_limit(table::MAX_BYTES)
                            .ok_or(Error::TooLarge)
                            .and_then(|text| Data::parse(&text, delimiter));
                        let _ = send.send(result);
                        wake.request_repaint_of(viewport);
                    }) {
                    Ok(_) => Content::Loading(receive),
                    Err(_) => Content::Failed(Error::Invalid),
                }
            }
        };
        Self {
            version: tab.document_version(),
            delimiter,
            content,
            header: true,
            query: String::new(),
            sort: None,
            rows: Vec::new(),
            reset_scroll: true,
        }
    }

    pub(crate) fn refresh_rows(&mut self) {
        if let Content::Ready(data) = &self.content {
            self.rows = data.order(self.header, &self.query, self.sort);
        }
        self.reset_scroll = true;
    }
}

impl App {
    pub(crate) fn table_preview_active(&self) -> bool {
        self.tabs
            .get(self.cur)
            .is_some_and(|tab| tab.table_preview.is_some())
    }

    pub(crate) fn can_toggle_table_preview(&self) -> bool {
        !self.settings_active()
            && self.tabs.get(self.cur).is_some_and(|tab| {
                tab.table_preview.is_some()
                    || tab.buf.path.as_deref().and_then(table::delimiter).is_some()
            })
    }

    pub(crate) fn toggle_table_preview(&mut self, ctx: &Context) {
        let tab = &mut self.tabs[self.cur];
        if tab.table_preview.take().is_none() {
            tab.table_preview = Some(Preview::start(tab, ctx));
            if matches!(self.panel, PanelKind::Find | PanelKind::Replace) {
                self.panel_open = false;
            }
            self.chord = None;
            self.column_drag = None;
        }
        self.focus_editor(ctx);
        self.layout_dirty = true;
    }

    pub(crate) fn close_table_preview(&mut self, index: usize, ctx: &Context) {
        self.tabs[index].table_preview = None;
        if index == self.cur {
            self.focus_editor(ctx);
        }
        self.layout_dirty = true;
        ctx.request_repaint();
    }

    pub(super) fn poll_table_previews(&mut self, ctx: &Context) {
        for tab in &mut self.tabs {
            let version = tab.document_version();
            let Some(preview) = &mut tab.table_preview else {
                continue;
            };
            if preview.version != version
                || preview.delimiter != tab.buf.path.as_deref().and_then(table::delimiter)
            {
                tab.table_preview = Some(Preview::start(tab, ctx));
                continue;
            }
            let Content::Loading(receive) = &preview.content else {
                continue;
            };
            preview.content = match receive.try_recv() {
                Ok(Ok(data)) => Content::Ready(data),
                Ok(Err(error)) => Content::Failed(error),
                Err(TryRecvError::Disconnected) => Content::Failed(Error::Invalid),
                Err(TryRecvError::Empty) => continue,
            };
            preview.refresh_rows();
        }
    }

    pub(crate) fn table_preview_allows_command(&self, cmd: &Cmd) -> bool {
        if matches!(cmd, Cmd::ToggleTablePreview) {
            return self.can_toggle_table_preview();
        }
        !self.table_preview_active() || cmd.available_in_table_preview()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        buffer::{Buffer, Pt},
        cmd::Intent,
        prefs::Settings,
    };
    use std::time::Duration;

    #[test]
    fn preview_reads_unsaved_text_and_blocks_editor_actions_until_closed() {
        let ctx = Context::default();
        let mut app = App::new(Settings::default(), &[], None, None);
        let tab = &mut app.tabs[0];
        tab.buf = Buffer::from_text("name\nold", &app.settings);
        tab.buf.path = Some("sample.csv".into());
        tab.buf.set_single_caret(Pt::new(1, 3));
        tab.buf.insert(",unsaved", 0.0);
        let original = tab.document_version();

        app.run(Cmd::ToggleTablePreview, &ctx);
        let preview = app.tabs[0].table_preview.as_ref().unwrap();
        let Content::Loading(receive) = &preview.content else {
            panic!("expected worker")
        };
        let data = receive
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .unwrap();
        assert_eq!(data.cell(1, 1), "unsaved");
        app.run(Cmd::Paste("blocked".into()), &ctx);
        app.apply_intents(&[Intent::Insert("blocked".into())]);
        assert_eq!(app.tabs[0].document_version(), original);

        app.run(Cmd::ToggleTablePreview, &ctx);
        assert!(!app.table_preview_active());
        app.run(Cmd::Paste(" edit".into()), &ctx);
        assert_eq!(
            app.tabs[0].buf.as_text(&app.settings),
            "name\nold,unsaved edit"
        );
    }

    #[test]
    fn replacement_discards_an_already_completed_parse_of_the_previous_buffer() {
        let ctx = Context::default();
        let mut app = App::new(Settings::default(), &[], None, None);
        app.tabs[0].buf.path = Some("sample.tsv".into());
        app.run(Cmd::ToggleTablePreview, &ctx);
        let (send, receive) = mpsc::sync_channel(1);
        send.send(Data::parse("name\nold", b'\t')).unwrap();
        app.tabs[0].table_preview.as_mut().unwrap().content = Content::Loading(receive);

        let mut replacement = Buffer::from_text("name\nnew\tvalue", &app.settings);
        replacement.path = Some("sample.tsv".into());
        app.tabs[0].replace_buffer(replacement, None);
        app.poll_table_previews(&ctx);
        let preview = app.tabs[0].table_preview.as_ref().unwrap();
        assert_eq!(preview.version, app.tabs[0].document_version());
        let Content::Loading(receive) = &preview.content else {
            panic!("expected new worker")
        };
        let data = receive
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .unwrap();
        assert_eq!(data.cell(1, 0), "new");
        assert_eq!(data.cell(1, 1), "value");
    }
}
