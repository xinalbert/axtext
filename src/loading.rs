use crate::buffer::Buffer;
use crate::file_io::{self, Encoding};
use crate::prefs::Settings;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver},
    Arc, Mutex, OnceLock,
};

pub const BACKGROUND_BYTES: u64 = 8 << 20;
const PREVIEW_BYTES: u64 = 1 << 30;
pub const MAX_LOADS: usize = 4;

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
        self.cancel.store(true, Ordering::Relaxed);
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
    if offset.is_some() || len >= PREVIEW_BYTES {
        let (text, format, stamp, offset, len) =
            file_io::read_page(path, offset.unwrap_or(0), encoding, cancel)?;
        let buffer = Buffer::from_page(&text, path, format, stamp, settings);
        Ok(Loaded {
            buffer,
            page: Some(Page { offset, len }),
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
            let first = file_io::read_page(file.path(), 0, None, &cancel).unwrap();
            assert_eq!(first.0, text);
            let second =
                file_io::read_page(file.path(), file_io::PAGE_BYTES, None, &cancel).unwrap();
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
