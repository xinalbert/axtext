//! Discover visible folding ranges without scanning document text during paint.

use super::{can_fold, fold_range};
use crate::buffer::{Buffer, DocumentVersion};
use crate::syntax::Lang;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc,
};

type Key = (DocumentVersion, Lang, usize, bool);
type Ranges = HashMap<usize, Option<Range<usize>>>;

struct Job {
    key: Key,
    cancelled: Arc<AtomicBool>,
    result: mpsc::Receiver<Ranges>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub(crate) struct Cache {
    key: Option<Key>,
    ranges: Ranges,
    pending: Option<Job>,
}

impl Cache {
    pub(crate) fn update(
        &mut self,
        buffer: &Buffer,
        version: DocumentVersion,
        visible: &[usize],
        ctx: &egui::Context,
    ) {
        let key = fold_key(buffer, version);
        if self.key != Some(key) {
            self.key = Some(key);
            self.ranges.clear();
            if let Some(job) = &self.pending {
                job.cancelled.store(true, Ordering::Relaxed);
            }
        }
        if let Some(job) = &self.pending {
            match job.result.try_recv() {
                Ok(ranges) if job.key == key => self.ranges.extend(ranges),
                Err(mpsc::TryRecvError::Empty) => return,
                _ => {}
            }
            self.pending = None;
        }
        let candidates: Vec<_> = visible
            .iter()
            .copied()
            .filter(|line| !self.ranges.contains_key(line) && can_fold(buffer, *line))
            .collect();
        if candidates.is_empty() {
            return;
        }
        let snapshot = buffer.folding_snapshot();
        let ctx = ctx.clone();
        let viewport = ctx.viewport_id();
        let cancelled = Arc::new(AtomicBool::new(false));
        let stop = cancelled.clone();
        let (send, result) = mpsc::channel();
        self.pending = Some(Job {
            key,
            cancelled,
            result,
        });
        std::thread::spawn(move || {
            let ranges = candidates
                .into_iter()
                .take_while(|_| !stop.load(Ordering::Relaxed))
                .map(|line| (line, fold_range(&snapshot, line)))
                .collect();
            if send.send(ranges).is_ok() {
                ctx.request_repaint_of(viewport);
            }
        });
    }

    pub(crate) fn has_fold(&self, line: usize) -> bool {
        self.ranges.get(&line).is_some_and(Option::is_some)
    }

    pub(crate) fn range(
        &self,
        buffer: &Buffer,
        version: DocumentVersion,
        line: usize,
    ) -> Option<Range<usize>> {
        if self.key == Some(fold_key(buffer, version)) {
            if let Some(range) = self.ranges.get(&line) {
                return range.clone();
            }
        }
        fold_range(buffer, line)
    }
}

fn fold_key(buffer: &Buffer, version: DocumentVersion) -> Key {
    (version, buffer.lang, buffer.tab_size, buffer.fast_layout)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs::Settings;
    use crate::ui::Tab;

    #[test]
    fn fold_markers_only_use_ranges_from_the_current_document_version() {
        let ctx = egui::Context::default();
        let buffer = Buffer::from_text(
            "struct Widget {\n    int value;\n};\n",
            &Settings::default(),
        );
        let mut tab = Tab::new(buffer);
        tab.buf.lang = Lang::C;
        let mut cache = Cache::default();
        cache.update(&tab.buf, tab.document_version(), &[0], &ctx);
        assert!(cache.pending.is_some());
        assert!(!cache.has_fold(0));

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while cache.pending.is_some() {
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
            cache.update(&tab.buf, tab.document_version(), &[0], &ctx);
        }
        assert!(cache.has_fold(0));
        assert_eq!(cache.range(&tab.buf, tab.document_version(), 0), Some(1..3));

        tab.buf.insert("// ", 1.0);
        assert_eq!(cache.range(&tab.buf, tab.document_version(), 0), None);
        cache.update(&tab.buf, tab.document_version(), &[0], &ctx);
        assert!(!cache.has_fold(0));
    }
}
