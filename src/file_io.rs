use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::fs::{self, File, Metadata};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum Encoding {
    #[default]
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    Gbk,
    Gb18030,
    Big5,
    ShiftJis,
    EucKr,
    Windows1252,
    Latin1,
}

impl Encoding {
    pub const ALL: [Self; 11] = [
        Self::Utf8,
        Self::Utf8Bom,
        Self::Utf16Le,
        Self::Utf16Be,
        Self::Gbk,
        Self::Gb18030,
        Self::Big5,
        Self::ShiftJis,
        Self::EucKr,
        Self::Windows1252,
        Self::Latin1,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8 BOM",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
            Self::Gbk => "GBK",
            Self::Gb18030 => "GB18030",
            Self::Big5 => "Big5",
            Self::ShiftJis => "Shift_JIS",
            Self::EucKr => "EUC-KR",
            Self::Windows1252 => "Windows-1252",
            Self::Latin1 => "ISO-8859-1",
        }
    }

    pub fn from_setting(value: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|encoding| encoding.label().eq_ignore_ascii_case(value))
            .unwrap_or_default()
    }

    pub fn has_default_bom(self) -> bool {
        !self.bom().is_empty()
    }

    fn bom(self) -> &'static [u8] {
        match self {
            Self::Utf8Bom => b"\xef\xbb\xbf",
            Self::Utf16Le => b"\xff\xfe",
            Self::Utf16Be => b"\xfe\xff",
            _ => b"",
        }
    }

    fn legacy_codec(self) -> Option<&'static encoding_rs::Encoding> {
        match self {
            Self::Gbk => Some(encoding_rs::GBK),
            Self::Gb18030 => Some(encoding_rs::GB18030),
            Self::Big5 => Some(encoding_rs::BIG5),
            Self::ShiftJis => Some(encoding_rs::SHIFT_JIS),
            Self::EucKr => Some(encoding_rs::EUC_KR),
            Self::Windows1252 => Some(encoding_rs::WINDOWS_1252),
            Self::Utf8 | Self::Utf8Bom | Self::Utf16Le | Self::Utf16Be | Self::Latin1 => None,
        }
    }

    fn invalid_text(self) -> io::Error {
        io::Error::new(io::ErrorKind::InvalidData, InvalidText(self))
    }
}

#[derive(Debug)]
pub(crate) struct InvalidText(pub Encoding);

impl std::fmt::Display for InvalidText {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "invalid {} text", self.0.label())
    }
}

impl std::error::Error for InvalidText {}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub enum LineEnding {
    #[default]
    Lf,
    CrLf,
    Cr,
}

impl LineEnding {
    pub const ALL: [Self; 3] = [Self::Lf, Self::CrLf, Self::Cr];

    pub fn text(self) -> &'static str {
        match self {
            Self::Lf => "\n",
            Self::CrLf => "\r\n",
            Self::Cr => "\r",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Lf => "LF",
            Self::CrLf => "CRLF",
            Self::Cr => "CR",
        }
    }

    pub fn from_setting(value: &str) -> Self {
        match value {
            "windows" | "dos" | "crlf" => Self::CrLf,
            "carriage_return" | "cr" => Self::Cr,
            _ => Self::Lf,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Format {
    pub encoding: Encoding,
    pub bom: bool,
    pub ending: LineEnding,
    /// Entries describe the separators between adjacent logical lines.
    pub mixed_endings: Option<imbl::Vector<LineEnding>>,
    #[serde(default)]
    pub encoding_override: bool,
    #[serde(default)]
    pub ending_override: bool,
}

fn detect_bom(bytes: &[u8]) -> Option<Encoding> {
    [Encoding::Utf8Bom, Encoding::Utf16Le, Encoding::Utf16Be]
        .into_iter()
        .find(|encoding| bytes.starts_with(encoding.bom()))
}

fn resolve_encoding(
    requested: Option<Encoding>,
    detected: Option<Encoding>,
    fallback: Encoding,
) -> (Encoding, bool) {
    let encoding = match (requested, detected) {
        (Some(Encoding::Utf8), Some(Encoding::Utf8Bom)) => Encoding::Utf8Bom,
        (Some(encoding), _) | (None, Some(encoding)) => encoding,
        (None, None) => fallback,
    };
    let bom = detected == Some(encoding);
    if encoding == Encoding::Utf8Bom && !bom {
        (Encoding::Utf8, false)
    } else {
        (encoding, bom)
    }
}

pub fn decode(
    bytes: &[u8],
    requested: Option<Encoding>,
    fallback: Encoding,
) -> io::Result<(Cow<'_, str>, Encoding, bool)> {
    let detected = detect_bom(bytes);
    if requested.is_none() && detected.is_none() {
        if let Ok(text) = std::str::from_utf8(bytes) {
            return Ok((Cow::Borrowed(text), Encoding::Utf8, false));
        }
    }
    let (encoding, bom) = resolve_encoding(requested, detected, fallback);
    let bytes = if bom {
        &bytes[encoding.bom().len()..]
    } else {
        bytes
    };
    Ok((decode_bytes(bytes, encoding)?, encoding, bom))
}

fn decode_bytes(bytes: &[u8], encoding: Encoding) -> io::Result<Cow<'_, str>> {
    let invalid = || encoding.invalid_text();
    Ok(match encoding {
        Encoding::Utf8 | Encoding::Utf8Bom => {
            Cow::Borrowed(std::str::from_utf8(bytes).map_err(|_| invalid())?)
        }
        Encoding::Utf16Le | Encoding::Utf16Be => {
            let words = bytes.chunks_exact(2);
            if !words.remainder().is_empty() {
                return Err(invalid());
            }
            let units = words.map(|word| match encoding {
                Encoding::Utf16Le => u16::from_le_bytes([word[0], word[1]]),
                _ => u16::from_be_bytes([word[0], word[1]]),
            });
            Cow::Owned(
                char::decode_utf16(units)
                    .collect::<Result<String, _>>()
                    .map_err(|_| invalid())?,
            )
        }
        Encoding::Latin1 => Cow::Owned(bytes.iter().map(|&byte| char::from(byte)).collect()),
        legacy => legacy
            .legacy_codec()
            .expect("legacy codec")
            .decode_without_bom_handling_and_without_replacement(bytes)
            .ok_or_else(invalid)?,
    })
}

pub fn encode(text: &str, format: &Format, writer: &mut impl Write) -> io::Result<()> {
    encode_parts(std::iter::once(text), format, writer)
}

pub(crate) fn encode_parts<'a>(
    parts: impl IntoIterator<Item = &'a str>,
    format: &Format,
    writer: &mut impl Write,
) -> io::Result<()> {
    let mut writer = io::BufWriter::with_capacity(64 * 1024, writer);
    let encoding = format.encoding;
    if format.bom {
        writer.write_all(encoding.bom())?;
    }
    let unmappable = || {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("some text cannot be encoded as {}", encoding.label()),
        )
    };
    match encoding {
        Encoding::Utf8 | Encoding::Utf8Bom => {
            for text in parts {
                writer.write_all(text.as_bytes())?;
            }
        }
        Encoding::Utf16Le | Encoding::Utf16Be => {
            for unit in parts.into_iter().flat_map(str::encode_utf16) {
                let bytes = if encoding == Encoding::Utf16Le {
                    unit.to_le_bytes()
                } else {
                    unit.to_be_bytes()
                };
                writer.write_all(&bytes)?;
            }
        }
        Encoding::Latin1 => {
            for character in parts.into_iter().flat_map(str::chars) {
                let byte = u8::try_from(character).map_err(|_| unmappable())?;
                writer.write_all(&[byte])?;
            }
        }
        legacy => {
            use encoding_rs::EncoderResult;
            let mut encoder = legacy.legacy_codec().expect("legacy codec").new_encoder();
            let mut buffer = [0; 8192];
            let chunks = parts.into_iter().map(|text| (text, false));
            for (mut text, last) in chunks.chain(std::iter::once(("", true))) {
                loop {
                    let (result, read, written) =
                        encoder.encode_from_utf8_without_replacement(text, &mut buffer, last);
                    writer.write_all(&buffer[..written])?;
                    match result {
                        EncoderResult::InputEmpty => break,
                        EncoderResult::OutputFull => text = &text[read..],
                        EncoderResult::Unmappable(_) => return Err(unmappable()),
                    }
                }
            }
        }
    }
    writer.flush()
}

pub fn create_parent(path: &Path) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    Ok(())
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct FileStamp {
    len: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    device: u64,
    #[cfg(unix)]
    inode: u64,
}

impl FileStamp {
    fn from_metadata(metadata: &Metadata) -> Self {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Self {
            len: metadata.len(),
            modified: metadata.modified().ok(),
            #[cfg(unix)]
            device: metadata.dev(),
            #[cfg(unix)]
            inode: metadata.ino(),
        }
    }

    pub fn at(path: &Path) -> io::Result<Option<Self>> {
        match fs::metadata(path) {
            Ok(metadata) => Ok(Some(Self::from_metadata(&metadata))),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err),
        }
    }

    #[cfg(unix)]
    pub fn same_identity(&self, other: &Self) -> bool {
        (self.device, self.inode) == (other.device, other.inode)
    }

    #[cfg(not(unix))]
    pub fn same_identity(&self, _: &Self) -> bool {
        false
    }
}

pub fn read_file_cancellable(
    path: &Path,
    cancel: &AtomicBool,
) -> io::Result<(Vec<u8>, FileStamp, bool)> {
    read_file_up_to(path, cancel, u64::MAX)
}

/// Feed UTF-8 blocks to a provisional buffer. On None the caller
/// discards all blocks and retries with the general encoding-aware reader.
pub(crate) fn read_utf8_blocks(
    path: &Path,
    cancel: &AtomicBool,
    min_bytes: u64,
    mut consume: impl FnMut(&str, bool),
) -> io::Result<Option<(FileStamp, bool, usize)>> {
    check_cancel(cancel)?;
    let metadata = fs::metadata(path)?;
    if !metadata.is_file() || metadata.len() < min_bytes {
        return Ok(None);
    }
    let mut file = File::open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Ok(None);
    }
    let stamp = FileStamp::from_metadata(&metadata);
    let size = usize::try_from(metadata.len()).map_err(io::Error::other)?;
    let mut block = vec![0; 1 << 20];
    let mut remaining = size;
    let mut carry = 0;
    loop {
        check_cancel(cancel)?;
        let read = remaining.min(block.len() - carry);
        let filled = carry + read;
        file.read_exact(&mut block[carry..filled])?;
        if remaining == size && detect_bom(&block[..filled]).is_some() {
            return Ok(None);
        }
        remaining -= read;
        let end = if remaining == 0 {
            filled
        } else if let Some(lf) = block[..filled].iter().rposition(|&b| b == b'\n') {
            lf + 1
        } else {
            // Continue a very wide row without splitting a scalar or CRLF.
            let mut end = filled;
            if let Err(err) = std::str::from_utf8(&block[..filled]) {
                if err.error_len().is_some() {
                    return Ok(None);
                }
                end = err.valid_up_to();
            }
            end - usize::from(block[..end].ends_with(b"\r"))
        };
        let Ok(text) = std::str::from_utf8(&block[..end]) else {
            return Ok(None);
        };
        consume(text, remaining == 0);
        if remaining == 0 {
            break;
        }
        block.copy_within(end..filled, 0);
        carry = filled - end;
    }
    if FileStamp::at(path)?.as_ref() != Some(&stamp) {
        return Err(io::Error::other("file changed while it was being read"));
    }
    Ok(Some((stamp, metadata.permissions().readonly(), size)))
}

pub(crate) fn read_file_up_to(
    path: &Path,
    cancel: &AtomicBool,
    limit: u64,
) -> io::Result<(Vec<u8>, FileStamp, bool)> {
    check_cancel(cancel)?;
    if !fs::metadata(path)?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a regular file",
        ));
    }
    let mut file = File::open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a regular file",
        ));
    }
    let stamp = FileStamp::from_metadata(&metadata);
    let too_large = || io::Error::other("file exceeds the read limit");
    if metadata.len() > limit {
        return Err(too_large());
    }
    let capacity = usize::try_from(metadata.len()).map_err(io::Error::other)?;
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(capacity).map_err(io::Error::other)?;
    loop {
        check_cancel(cancel)?;
        let remaining = limit.saturating_sub(bytes.len() as u64);
        if (&mut file)
            .take(remaining.saturating_add(1).min(1024 * 1024))
            .read_to_end(&mut bytes)? == 0
        {
            break;
        }
        if bytes.len() as u64 > limit {
            return Err(too_large());
        }
    }
    if FileStamp::at(path)?.as_ref() != Some(&stamp) {
        return Err(io::Error::other("file changed while it was being read"));
    }
    Ok((bytes, stamp, metadata.permissions().readonly()))
}

pub fn check_cancel(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        Err(io::Error::new(io::ErrorKind::Interrupted, "open cancelled"))
    } else {
        Ok(())
    }
}

pub const PAGE_BYTES: u64 = 1 << 20;

pub fn read_page(
    path: &Path,
    offset: u64,
    encoding: Option<Encoding>,
    fallback: Encoding,
    cancel: &AtomicBool,
) -> io::Result<(String, Format, FileStamp, u64, u64)> {
    check_cancel(cancel)?;
    if !fs::metadata(path)?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a regular file",
        ));
    }
    let mut file = File::open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a regular file",
        ));
    }
    let stamp = FileStamp::from_metadata(&metadata);
    let len = metadata.len();
    let offset = offset.min(len.saturating_sub(1) / PAGE_BYTES * PAGE_BYTES);
    let mut head = [0; 3];
    let head = &mut head[..len.min(3) as usize];
    file.read_exact(head)?;
    let detected = detect_bom(head);
    let (initial, bom) = resolve_encoding(encoding, detected, Encoding::Utf8);
    let nominal_end = offset.saturating_add(PAGE_BYTES).min(len);
    let mut read = |encoding, bom| {
        let start = after_split_crlf(&mut file, offset, len, encoding)?;
        let end = after_split_crlf(&mut file, nominal_end, len, encoding)?;
        let bytes = start..end;
        if matches!(
            encoding,
            Encoding::Gbk | Encoding::Gb18030 | Encoding::Big5 | Encoding::ShiftJis | Encoding::EucKr
        ) {
            read_multibyte_page(&mut file, bytes, len, encoding, cancel)
        } else {
            read_aligned_page(&mut file, bytes, encoding, bom, cancel)
        }
    };
    let (text, encoding) = match read(initial, bom) {
        Err(error)
            if error.kind() == io::ErrorKind::InvalidData
                && encoding.is_none()
                && detected.is_none()
                && !matches!(fallback, Encoding::Utf8 | Encoding::Utf8Bom) =>
        {
            let (fallback, _) = resolve_encoding(None, None, fallback);
            (read(fallback, false)?, fallback)
        }
        result => (result?, initial),
    };
    if FileStamp::at(path)?.as_ref() != Some(&stamp) {
        return Err(io::Error::other("file changed while it was being read"));
    }
    let format = Format {
        encoding,
        bom,
        ..Format::default()
    };
    Ok((text, format, stamp, offset, len))
}

/// Assign both code units of a CRLF separator to the page containing CR.
fn after_split_crlf(
    file: &mut File,
    boundary: u64,
    len: u64,
    encoding: Encoding,
) -> io::Result<u64> {
    let (separator, unit): (&[u8], u64) = match encoding {
        Encoding::Utf16Le => (b"\r\0\n\0", 2),
        Encoding::Utf16Be => (b"\0\r\0\n", 2),
        _ => (b"\r\n", 1),
    };
    if boundary < unit || len - boundary < unit {
        return Ok(boundary);
    }
    let mut bytes = [0; 4];
    let pair = &mut bytes[..separator.len()];
    file.seek(SeekFrom::Start(boundary - unit))?;
    file.read_exact(pair)?;
    Ok(if pair == separator {
        boundary + unit
    } else {
        boundary
    })
}

fn read_aligned_page(
    file: &mut File,
    page: Range<u64>,
    encoding: Encoding,
    bom: bool,
    cancel: &AtomicBool,
) -> io::Result<String> {
    file.seek(SeekFrom::Start(page.start))?;
    check_cancel(cancel)?;
    let length = page.end - page.start;
    let mut bytes = Vec::with_capacity(length as usize + 4);
    file.take(length + 4).read_to_end(&mut bytes)?;
    check_cancel(cancel)?;
    let mut start = if page.start == 0 && bom {
        encoding.bom().len()
    } else {
        0
    };
    let mut end = bytes.len().min(length as usize);
    if matches!(encoding, Encoding::Utf8 | Encoding::Utf8Bom) {
        let continuation = |b: u8| b & 0xc0 == 0x80;
        while page.start > 0 && start < end && continuation(bytes[start]) {
            start += 1;
        }
        while end < bytes.len() && continuation(bytes[end]) {
            end += 1;
        }
    } else if matches!(encoding, Encoding::Utf16Le | Encoding::Utf16Be) && end >= 2 {
        let unit = |i| {
            if encoding == Encoding::Utf16Le {
                u16::from_le_bytes([bytes[i], bytes[i + 1]])
            } else {
                u16::from_be_bytes([bytes[i], bytes[i + 1]])
            }
        };
        if page.start > 0 && (0xdc00..=0xdfff).contains(&unit(0)) {
            start = 2;
        }
        if end + 2 <= bytes.len() && (0xd800..=0xdbff).contains(&unit(end - 2)) {
            end += 2;
        }
    }
    let bytes = bytes
        .get(start..end)
        .ok_or_else(|| encoding.invalid_text())?;
    Ok(decode_bytes(bytes, encoding)?.into_owned())
}

fn read_multibyte_page(
    file: &mut File,
    page: Range<u64>,
    len: u64,
    encoding: Encoding,
    cancel: &AtomicBool,
) -> io::Result<String> {
    let mut buffer = vec![0; 64 * 1024];
    let mut start = page.start;
    while start > 0 {
        let block = start.saturating_sub(buffer.len() as u64);
        let size = (start - block) as usize;
        check_cancel(cancel)?;
        file.seek(SeekFrom::Start(block))?;
        file.read_exact(&mut buffer[..size])?;
        // These ASCII bytes cannot appear inside a multibyte sequence in these encodings.
        if let Some(index) = buffer[..size].iter().rposition(|&byte| byte < 0x30) {
            start = block + index as u64 + 1;
            break;
        }
        start = block;
    }

    let mut decoder = encoding
        .legacy_codec()
        .expect("legacy codec")
        .new_decoder_without_bom_handling();
    let mut text = String::new();
    let mut decode = |bytes: &[u8], output: &mut String, last| {
        let capacity = decoder
            .max_utf8_buffer_length_without_replacement(bytes.len())
            .expect("bounded page input");
        output.reserve(capacity);
        let (result, _) = decoder.decode_to_string_without_replacement(bytes, output, last);
        match result {
            encoding_rs::DecoderResult::InputEmpty => Ok(()),
            _ => Err(encoding.invalid_text()),
        }
    };
    file.seek(SeekFrom::Start(start))?;
    while start < page.start {
        check_cancel(cancel)?;
        let size = (page.start - start).min(buffer.len() as u64) as usize;
        file.read_exact(&mut buffer[..size])?;
        decode(&buffer[..size], &mut text, false)?;
        text.clear();
        start += size as u64;
    }
    check_cancel(cancel)?;
    buffer.resize((page.end - page.start) as usize, 0);
    file.read_exact(&mut buffer)?;
    // A character completed beyond this page's byte range appears on the next page.
    decode(&buffer, &mut text, page.end == len)?;
    Ok(text)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn copy_extended_attributes(source: &File, destination: &File) -> io::Result<()> {
    use xattr::FileExt;

    let names = match source.list_xattr() {
        Err(error) if error.kind() == io::ErrorKind::Unsupported => return Ok(()),
        result => result?,
    };
    for name in names {
        if let Some(value) = source.get_xattr(&name)? {
            if destination.get_xattr(&name)?.as_deref() != Some(value.as_slice()) {
                destination.set_xattr(&name, &value)?;
            }
        }
    }
    Ok(())
}

/// Checks the expected disk version immediately before replacing the destination.
/// For a symlink, replace the resolved file and preserve the link itself.
pub fn atomic_write(
    path: &Path,
    expected: Option<&FileStamp>,
    write: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<FileStamp> {
    let destination: PathBuf = match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_symlink() => fs::canonicalize(path)?,
        Ok(_) => path.to_owned(),
        Err(err) if err.kind() == io::ErrorKind::NotFound => path.to_owned(),
        Err(err) => return Err(err),
    };
    let changed = || io::Error::new(io::ErrorKind::AlreadyExists, "destination changed on disk");
    if FileStamp::at(&destination)?.as_ref() != expected {
        return Err(changed());
    }
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    if expected.is_some() {
        let metadata = fs::metadata(&destination)?;
        if !metadata.is_file() || metadata.permissions().readonly() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "destination is not a writable file",
            ));
        }
        temporary
            .as_file()
            .set_permissions(metadata.permissions())?;
    }
    write(temporary.as_file_mut())?;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if expected.is_some() {
        copy_extended_attributes(&File::open(&destination)?, temporary.as_file())?;
    }
    temporary.as_file().sync_all()?;
    if FileStamp::at(path)?.as_ref() != expected
        || FileStamp::at(&destination)?.as_ref() != expected
    {
        return Err(changed());
    }
    let stamp = FileStamp::from_metadata(&temporary.as_file().metadata()?);
    let file = if expected.is_some() {
        temporary.persist(&destination)?
    } else {
        temporary.persist_noclobber(&destination)?
    };
    #[cfg(unix)]
    if let Ok(directory) = File::open(parent) {
        let _ = directory.sync_all();
    }
    drop(file);
    Ok(stamp)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn saving_a_document_preserves_extended_attributes() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("sample.txt");
        fs::write(&path, "before").unwrap();
        let name = "user.axtext-test";
        let value = b"original attribute\0with binary bytes";
        xattr::set(&path, name, value).unwrap();
        let ctx = egui::Context::default();
        let mut app = crate::ui::App::new(
            crate::prefs::Settings::default(),
            std::slice::from_ref(&path),
            None,
            None,
        );
        app.tabs[0].buf.insert("after ", 0.0);
        app.run(crate::cmd::Cmd::Save, &ctx);
        assert_eq!(fs::read_to_string(&path).unwrap(), "after before");
        assert_eq!(
            xattr::get(&path, name).unwrap().as_deref(),
            Some(value.as_slice())
        );
    }

    #[test]
    fn atomic_write_preserves_symlinks_permissions_and_the_old_file_on_failure() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target.txt");
        let link = dir.path().join("link.txt");
        fs::write(&target, b"first").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o640)).unwrap();
        symlink(&target, &link).unwrap();
        let expected = FileStamp::at(&link).unwrap().unwrap();
        assert!(atomic_write(&link, Some(&expected), |file| {
            file.write_all(b"incomplete")?;
            Err(io::Error::other("injected failure"))
        })
        .is_err());
        assert_eq!(fs::read(&target).unwrap(), b"first");
        atomic_write(&link, Some(&expected), |file| file.write_all(b"second")).unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(fs::read(&target).unwrap(), b"second");
        assert_eq!(
            fs::metadata(target).unwrap().permissions().mode() & 0o777,
            0o640
        );
    }
}
