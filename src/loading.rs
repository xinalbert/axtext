use crate::buffer::Buffer;
use crate::file_io::{self, Encoding};
use crate::prefs::Settings;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver},
    Arc, Condvar, Mutex, OnceLock,
};

pub const BACKGROUND_OPEN_BYTES: u64 = 8 << 20;
const PREVIEW_BYTES: u64 = 1 << 30;
pub const MAX_LOADS: usize = 4;

// File bytes approximate the transient I/O cost. Preview jobs read one page.
#[derive(Default)]
struct LoadBudget {
    active: Mutex<Vec<(u64, u64)>>,
    changed: Condvar,
}

static LOAD_BUDGET: std::sync::LazyLock<LoadBudget> = std::sync::LazyLock::new(LoadBudget::default);

struct LoadPermit<'a> {
    budget: &'a LoadBudget,
    reservation: (u64, u64),
}

impl LoadBudget {
    fn acquire(&self, bytes: u64, limit: u64, cancel: &AtomicBool) -> io::Result<LoadPermit<'_>> {
        let bytes = bytes.clamp(1, limit);
        let mut active = self.active.lock().unwrap();
        loop {
            file_io::check_cancel(cancel)?;
            let effective_limit = active
                .iter()
                .fold(limit, |limit, &(_, other)| limit.min(other));
            let used: u64 = active.iter().map(|&(bytes, _)| bytes).sum();
            if used + bytes <= effective_limit {
                let reservation = (bytes, limit);
                active.push(reservation);
                return Ok(LoadPermit {
                    budget: self,
                    reservation,
                });
            }
            active = self.changed.wait(active).unwrap();
        }
    }

    fn cancel(&self, cancel: &AtomicBool) {
        // Synchronize with wait so a cancellation cannot wake the worker too early.
        let _active = self.active.lock().unwrap();
        cancel.store(true, Ordering::Relaxed);
        self.changed.notify_all();
    }
}

impl Drop for LoadPermit<'_> {
    fn drop(&mut self) {
        let mut active = self.budget.active.lock().unwrap();
        let index = active
            .iter()
            .position(|&entry| entry == self.reservation)
            .unwrap();
        active.swap_remove(index);
        self.budget.changed.notify_all();
    }
}

type Job = Box<dyn FnOnce() + Send>;

fn load_queue() -> mpsc::Sender<Job> {
    let (sender, requests) = mpsc::channel::<Job>();
    let requests = Arc::new(Mutex::new(requests));
    for index in 0..MAX_LOADS {
        let requests = Arc::clone(&requests);
        std::thread::Builder::new()
            .name(format!("axtext-open-{index}"))
            .spawn(move || loop {
                let job = requests.lock().unwrap().recv();
                let Ok(job) = job else { break };
                job();
            })
            .expect("could not start file loading worker");
    }
    sender
}

#[derive(Clone, Copy)]
pub struct Page {
    pub offset: u64,
    pub len: u64,
    /// An explicit encoding or a fallback already identified while paging.
    pub encoding: Option<Encoding>,
}

pub struct Loaded {
    pub buffer: Buffer,
    pub page: Option<Page>,
}

pub struct Load {
    cancel: Arc<AtomicBool>,
    result: Receiver<io::Result<Loaded>>,
}

impl Load {
    pub fn start(
        path: PathBuf,
        settings: Settings,
        encoding: Option<Encoding>,
        offset: Option<u64>,
        ctx: &egui::Context,
    ) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let token = Arc::clone(&cancel);
        let (sender, result) = mpsc::sync_channel(1);
        let ctx = ctx.clone();
        static QUEUE: OnceLock<mpsc::Sender<Job>> = OnceLock::new();
        let _ = QUEUE.get_or_init(load_queue).send(Box::new(move || {
            if token.load(Ordering::Relaxed) {
                return;
            }
            let result = load(&path, &settings, encoding, offset, &token);
            let _ = sender.send(result);
            ctx.request_repaint();
        }));
        Self { cancel, result }
    }

    pub fn poll(&self) -> Option<io::Result<Loaded>> {
        match self.result.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                Some(Err(io::Error::other("open worker stopped")))
            }
        }
    }
}

impl Drop for Load {
    fn drop(&mut self) {
        LOAD_BUDGET.cancel(&self.cancel);
    }
}

fn load(
    path: &Path,
    settings: &Settings,
    encoding: Option<Encoding>,
    offset: Option<u64>,
    cancel: &AtomicBool,
) -> io::Result<Loaded> {
    let len = std::fs::metadata(path)?.len();
    let preview = offset.is_some() || len >= PREVIEW_BYTES;
    let bytes = if preview {
        len.min(file_io::PAGE_BYTES)
    } else {
        len
    };
    let limit = u64::from(settings.background_load_budget_mib.get()) << 20;
    let _permit = LOAD_BUDGET.acquire(bytes, limit, cancel)?;
    if preview {
        let fallback = crate::editorconfig::Rules::for_path(path)
            .encoding
            .unwrap_or_else(|| Encoding::from_setting(&settings.fallback_encoding));
        let (text, format, stamp, offset, len) =
            file_io::read_page(path, offset.unwrap_or(0), encoding, fallback, cancel)?;
        let encoding =
            (encoding.is_some() || format.encoding != Encoding::Utf8).then_some(format.encoding);
        let buffer = Buffer::from_page(&text, path, format, stamp, settings);
        Ok(Loaded {
            buffer,
            page: Some(Page {
                offset,
                len,
                encoding,
            }),
        })
    } else {
        let buffer = Buffer::open_cancellable(path, settings, encoding, cancel)?;
        Ok(Loaded { buffer, page: None })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Seek, SeekFrom, Write};

    #[test]
    fn large_preview_uses_fallback_after_an_ascii_page() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.seek(SeekFrom::Start(file_io::PAGE_BYTES)).unwrap();
        file.write_all(&[0xd6, 0xd0, b'\n']).unwrap(); // 中 in GBK
        file.as_file().set_len(PREVIEW_BYTES).unwrap();
        let settings = Settings {
            fallback_encoding: "GBK".to_owned(),
            ..Settings::default()
        };
        let stop = AtomicBool::new(false);
        let first = load(file.path(), &settings, None, None, &stop).unwrap();
        assert_eq!(first.buffer.format.encoding, Encoding::Utf8);
        assert_eq!(first.page.unwrap().encoding, None);
        let offset = Some(file_io::PAGE_BYTES);
        let second = load(file.path(), &settings, None, offset, &stop).unwrap();
        assert_eq!(second.buffer.line_text(0), "中");
        assert_eq!(second.page.unwrap().encoding, Some(Encoding::Gbk));
        assert!(load(file.path(), &settings, Some(Encoding::Utf8), offset, &stop).is_err());
    }

    #[test]
    fn large_preview_keeps_crlf_on_one_page() {
        for encoding in [Encoding::Utf8, Encoding::Utf16Le, Encoding::Utf16Be, Encoding::Gbk] {
            let format = file_io::Format {
                encoding,
                bom: encoding.has_default_bom(),
                ..Default::default()
            };
            let mut bom = Vec::new();
            file_io::encode("", &format, &mut bom).unwrap();
            let unit = if matches!(encoding, Encoding::Utf16Le | Encoding::Utf16Be) {
                2
            } else {
                1
            };
            let prefix = "a".repeat((file_io::PAGE_BYTES as usize - bom.len()) / unit - 1);
            let mut file = tempfile::NamedTempFile::new().unwrap();
            file_io::encode(&format!("{prefix}\r\nnext"), &format, &mut file).unwrap();
            let stop = AtomicBool::new(false);
            let read = |offset| {
                file_io::read_page(file.path(), offset, Some(encoding), Encoding::Utf8, &stop)
                    .unwrap()
                    .0
            };
            assert_eq!(&read(0)[prefix.len()..], "\r\n");
            assert_eq!(read(file_io::PAGE_BYTES), "next");
        }
    }

    #[test]
    fn background_budget_releases_capacity_and_cancels_waiters() {
        use std::time::Duration;
        let budget = LoadBudget::default();
        let active = AtomicBool::new(false);
        let stop = AtomicBool::new(false);
        let first = budget.acquire(7, 10, &active).unwrap();
        std::thread::scope(|scope| {
            let (sender, receiver) = mpsc::channel();
            let budget_ref = &budget;
            let stop_ref = &stop;
            scope.spawn(move || {
                let result = budget_ref.acquire(4, 10, stop_ref);
                sender.send(result.err().map(|error| error.kind())).unwrap();
            });
            assert!(receiver.recv_timeout(Duration::from_millis(30)).is_err());
            budget.cancel(&stop);
            assert_eq!(
                receiver.recv_timeout(Duration::from_secs(2)).unwrap(),
                Some(io::ErrorKind::Interrupted)
            );
        });
        drop(first);
        let oversized = budget.acquire(20, 10, &active).unwrap();
        assert_eq!(oversized.reservation, (10, 10));
        drop(oversized);
        assert!(budget.acquire(4, 10, &active).is_ok());
    }

    #[test]
    fn preview_keeps_internal_bom_characters_at_page_start() {
        for encoding in [Encoding::Utf8Bom, Encoding::Utf16Le, Encoding::Utf16Be] {
            let mut bytes = Vec::new();
            let format = file_io::Format {
                encoding,
                bom: true,
                ..Default::default()
            };
            file_io::encode("", &format, &mut bytes).unwrap();
            let ascii_bytes = if encoding == Encoding::Utf8Bom { 1 } else { 2 };
            let text = "a".repeat((file_io::PAGE_BYTES as usize - bytes.len()) / ascii_bytes);
            let mut file = tempfile::NamedTempFile::new().unwrap();
            file_io::encode(&format!("{text}\u{feff}next"), &format, &mut file).unwrap();
            let cancel = AtomicBool::new(false);
            let first = file_io::read_page(file.path(), 0, None, Encoding::Utf8, &cancel).unwrap();
            assert_eq!(first.0, text);
            let second =
                file_io::read_page(file.path(), file_io::PAGE_BYTES, None, Encoding::Utf8, &cancel)
                    .unwrap();
            assert_eq!(second.0, "\u{feff}next");
            assert_eq!(second.1.encoding, encoding);
            assert!(second.1.bom);
        }
    }

    #[test]
    fn file_loading_workers_limit_concurrent_jobs() {
        use std::sync::{atomic::AtomicUsize, Condvar};
        use std::time::Duration;
        let queue = load_queue();
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        let active = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let (started, starts) = mpsc::channel();
        let (finished, finishes) = mpsc::channel();
        for _ in 0..12 {
            let (gate, active, peak) = (gate.clone(), active.clone(), peak.clone());
            let (started, finished) = (started.clone(), finished.clone());
            queue
                .send(Box::new(move || {
                    let count = active.fetch_add(1, Ordering::SeqCst) + 1;
                    peak.fetch_max(count, Ordering::SeqCst);
                    started.send(()).unwrap();
                    let (lock, signal) = &*gate;
                    let _guard = signal
                        .wait_while(lock.lock().unwrap(), |open| !*open)
                        .unwrap();
                    active.fetch_sub(1, Ordering::SeqCst);
                    finished.send(()).unwrap();
                }))
                .unwrap();
        }
        for _ in 0..MAX_LOADS {
            starts.recv_timeout(Duration::from_secs(5)).unwrap();
        }
        assert!(starts.try_recv().is_err());
        *gate.0.lock().unwrap() = true;
        gate.1.notify_all();
        for _ in 0..12 {
            finishes.recv_timeout(Duration::from_secs(5)).unwrap();
        }
        assert_eq!(peak.load(Ordering::SeqCst), MAX_LOADS);
    }

    #[test]
    fn large_preview_reads_a_page_and_preserves_utf8_at_its_edge() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(b"header\n").unwrap();
        file.as_file_mut()
            .seek(SeekFrom::Start(file_io::PAGE_BYTES - 1))
            .unwrap();
        file.write_all("汉next".as_bytes()).unwrap();
        file.as_file().set_len(PREVIEW_BYTES).unwrap();
        let settings = Settings::default();
        let cancel = AtomicBool::new(false);
        let first = load(file.path(), &settings, None, None, &cancel).unwrap();
        assert!(first.buffer.read_only && first.buffer.fast_layout);
        assert_eq!(first.page.unwrap().offset, 0);
        assert!(first.buffer.line_text(1).ends_with('汉'));
        let second = load(
            file.path(),
            &settings,
            None,
            Some(file_io::PAGE_BYTES),
            &cancel,
        )
        .unwrap();
        assert!(second.buffer.line_text(0).starts_with("next"));
        cancel.store(true, Ordering::Relaxed);
        assert!(load(file.path(), &settings, None, None, &cancel).is_err());
    }

    #[test]
    fn large_preview_preserves_legacy_characters_split_between_pages() {
        let cases: [(Encoding, &[u8], &str); 4] = [
            (Encoding::Gb18030, &[0x95, 0x32, 0x82, 0x36], "𠀀"),
            (Encoding::Big5, &[0xc1, 0x63], "繁"),
            (Encoding::ShiftJis, &[0x93, 0xfa], "日"),
            (Encoding::EucKr, &[0xc7, 0xd1], "한"),
        ];
        let settings = Settings::default();
        let cancel = AtomicBool::new(false);
        for (encoding, bytes, character) in cases {
            let mut file = tempfile::NamedTempFile::new().unwrap();
            file.as_file_mut()
                .seek(SeekFrom::Start(file_io::PAGE_BYTES - 3))
                .unwrap();
            file.write_all(b"\n[").unwrap();
            file.write_all(bytes).unwrap();
            file.write_all(b"]\n").unwrap();
            file.as_file().set_len(PREVIEW_BYTES).unwrap();
            let first = load(file.path(), &settings, Some(encoding), None, &cancel).unwrap();
            assert_eq!(first.buffer.format.encoding, encoding);
            assert_eq!(first.buffer.line_text(1), "[");
            let second = load(
                file.path(),
                &settings,
                Some(encoding),
                Some(file_io::PAGE_BYTES),
                &cancel,
            )
            .unwrap();
            assert_eq!(second.buffer.format.encoding, encoding);
            assert_eq!(second.buffer.line_text(0), format!("{character}]"));
        }
    }
}
