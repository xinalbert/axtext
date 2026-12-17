//! File picker, comparison worker and the temporary read-only tab.

use crate::diff::Document;
use crate::file_io::Encoding;
use crate::ui::App;
use egui::Context;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};

pub(crate) const TAB_ID: u64 = u64::MAX - 1;

pub(crate) struct Comparison {
    pub paths: [PathBuf; 2],
    pub active: bool,
    pub ignore_whitespace: bool,
    pub unified: bool,
    pub document: Option<Document>,
    pub error: Option<String>,
    worker: Option<Worker>,
}

struct Worker {
    result: mpsc::Receiver<io::Result<Document>>,
    cancel: Arc<AtomicBool>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl App {
    pub(crate) fn pick_comparison_files(&mut self, ctx: &Context) {
        let mut left = rfd::FileDialog::new().set_title(self.locale.text("compare-pick-left"));
        if let Some(parent) = self
            .buf()
            .and_then(|buf| buf.path.as_deref())
            .and_then(Path::parent)
        {
            left = left.set_directory(parent);
        }
        let Some(left) = left.pick_file() else { return };
        let mut right = rfd::FileDialog::new().set_title(self.locale.text("compare-pick-right"));
        if let Some(parent) = left.parent() {
            right = right.set_directory(parent);
        }
        if let Some(right) = right.pick_file() {
            self.open_file_comparison([left, right], ctx);
        }
    }

    pub(in crate::ui) fn open_file_comparison(&mut self, paths: [PathBuf; 2], ctx: &Context) {
        self.file_comparison = Some(Comparison {
            paths,
            active: false,
            ignore_whitespace: false,
            unified: false,
            document: None,
            error: None,
            worker: None,
        });
        self.activate_file_comparison(ctx);
        self.refresh_file_comparison(ctx);
    }

    pub(crate) fn refresh_file_comparison(&mut self, ctx: &Context) {
        let Some(comparison) = &mut self.file_comparison else {
            return;
        };
        comparison.worker = None;
        comparison.document = None;
        comparison.error = None;
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let paths = comparison.paths.clone();
        let ignore_whitespace = comparison.ignore_whitespace;
        let fallback = Encoding::from_setting(&self.settings.fallback_encoding);
        let wake = ctx.clone();
        let viewport = ctx.viewport_id();
        let (send, result) = mpsc::sync_channel(1);
        match std::thread::Builder::new()
            .name("axtext file comparison".into())
            .spawn(move || {
                let output = crate::diff::files(&paths, ignore_whitespace, fallback, &stop);
                if send.send(output).is_ok() {
                    wake.request_repaint_of(viewport);
                }
            }) {
            Ok(_) => comparison.worker = Some(Worker { result, cancel }),
            Err(error) => comparison.error = Some(error.to_string()),
        }
        ctx.request_repaint();
    }

    pub(in crate::ui) fn poll_file_comparison(&mut self) {
        let Some(comparison) = &mut self.file_comparison else {
            return;
        };
        let Some(worker) = &comparison.worker else {
            return;
        };
        match worker.result.try_recv() {
            Ok(Ok(document)) => comparison.document = Some(document),
            Ok(Err(error)) => comparison.error = Some(error.to_string()),
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                comparison.error = Some(self.locale.text("compare-worker-ended").into_owned());
            }
        }
        comparison.worker = None;
    }

    pub(crate) fn file_comparison_active(&self) -> bool {
        self.file_comparison
            .as_ref()
            .is_some_and(|comparison| comparison.active)
    }

    pub(crate) fn comparison_active(&self) -> bool {
        self.file_comparison_active() || self.source_control.diff_active
    }

    pub(crate) fn activate_file_comparison(&mut self, ctx: &Context) {
        if let Some(comparison) = &mut self.file_comparison {
            comparison.active = true;
            self.source_control.diff_active = false;
            self.focus_comparison(ctx);
        }
    }

    pub(crate) fn close_file_comparison(&mut self, ctx: &Context) {
        let active = self.file_comparison_active();
        self.file_comparison = None;
        if active {
            self.focus_editor(ctx);
        }
        ctx.request_repaint();
    }

    pub(crate) fn blur_file_comparison(&mut self) {
        if let Some(comparison) = &mut self.file_comparison {
            comparison.active = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cmd::Cmd;
    use crate::prefs::Settings;
    use std::time::Duration;

    #[test]
    fn replacing_a_comparison_discards_its_worker_and_keeps_the_editor_read_only() {
        let dir = tempfile::tempdir().unwrap();
        let left = dir.path().join("left.txt");
        let right = dir.path().join("right.txt");
        std::fs::write(&left, "old\n").unwrap();
        std::fs::write(&right, "new\n").unwrap();
        let ctx = Context::default();
        let mut app = App::new(Settings::default(), &[], None, None);
        let tab_id = app.active_tab_id().unwrap();

        app.open_file_comparison([left.clone(), right.clone()], &ctx);
        let stale = app
            .file_comparison
            .as_ref()
            .unwrap()
            .worker
            .as_ref()
            .unwrap()
            .cancel
            .clone();
        app.open_file_comparison([right, left], &ctx);
        assert!(stale.load(Ordering::Relaxed));
        let worker = app.file_comparison.as_mut().unwrap().worker.take().unwrap();
        let result = worker.result.recv_timeout(Duration::from_secs(5)).unwrap();
        let (send, recv) = mpsc::sync_channel(1);
        send.send(result).unwrap();
        app.file_comparison.as_mut().unwrap().worker = Some(Worker {
            result: recv,
            cancel: worker.cancel.clone(),
        });
        app.poll_file_comparison();
        let doc = app
            .file_comparison
            .as_ref()
            .unwrap()
            .document
            .as_ref()
            .unwrap();
        assert!(doc.as_str().contains("-new\n+old\n"));

        app.run(Cmd::CommandPalette, &ctx);
        app.close_overlay(&ctx);
        assert!(app.file_comparison_active());
        app.run(Cmd::Paste("unexpected".into()), &ctx);
        assert!(app.buf().unwrap().is_empty_file());
        app.select_tab(tab_id, &ctx);
        assert!(!app.file_comparison_active());
        app.activate_git_diff(&ctx);
        app.close_file_comparison(&ctx);
        assert!(app.source_control.diff_active);

        app.tabs.clear();
        app.open_file_comparison([PathBuf::new(), PathBuf::new()], &ctx);
        app.run(Cmd::Close, &ctx);
        assert!(app.file_comparison.is_none());
    }
}
