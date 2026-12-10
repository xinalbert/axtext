use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::fs::{self, File, Metadata};
use std::io::{self, Read, Seek, SeekFrom, Write};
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
    Latin1,
}

impl Encoding {
    pub const ALL: [Self; 6] = [
        Self::Utf8,
        Self::Utf8Bom,
        Self::Utf16Le,
        Self::Utf16Be,
        Self::Gbk,
        Self::Latin1,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8 BOM",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
            Self::Gbk => "GBK",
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
        matches!(self, Self::Utf8Bom | Self::Utf16Le | Self::Utf16Be)
    }

    fn bom(self) -> &'static [u8] {
        match self {
            Self::Utf8Bom => b"\xef\xbb\xbf",
            Self::Utf16Le => b"\xff\xfe",
            Self::Utf16Be => b"\xfe\xff",
            _ => b"",
        }
    }
}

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

pub fn decode(
    bytes: &[u8],
    requested: Option<Encoding>,
    fallback: Encoding,
) -> io::Result<(Cow<'_, str>, Encoding, bool)> {
    let detected = [Encoding::Utf8Bom, Encoding::Utf16Le, Encoding::Utf16Be]
        .into_iter()
        .find(|encoding| bytes.starts_with(encoding.bom()));
    let encoding = match (requested, detected) {
        (Some(Encoding::Utf8), Some(Encoding::Utf8Bom)) => Encoding::Utf8Bom,
        (Some(encoding), _) | (None, Some(encoding)) => encoding,
        (None, None) if std::str::from_utf8(bytes).is_ok() => Encoding::Utf8,
        (None, None) => fallback,
    };
    let bom = detected == Some(encoding);
    let bytes = if bom {
        &bytes[encoding.bom().len()..]
    } else {
        bytes
    };
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "invalid {} text. Choose an encoding to reopen the file",
                encoding.label()
            ),
        )
    };
    let text = match encoding {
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
        Encoding::Gbk => encoding_rs::GBK
            .decode_without_bom_handling_and_without_replacement(bytes)
            .ok_or_else(invalid)?,
        Encoding::Latin1 => Cow::Owned(bytes.iter().map(|&byte| char::from(byte)).collect()),
    };
    let encoding = if encoding == Encoding::Utf8Bom && !bom {
        Encoding::Utf8
    } else {
        encoding
    };
    Ok((text, encoding, bom))
}

pub fn encode(text: &str, format: &Format, writer: &mut impl Write) -> io::Result<()> {
    if format.bom {
        writer.write_all(format.encoding.bom())?;
    }
    match format.encoding {
        Encoding::Utf8 | Encoding::Utf8Bom => writer.write_all(text.as_bytes()),
        Encoding::Utf16Le | Encoding::Utf16Be => {
            let mut writer = io::BufWriter::new(writer);
            for unit in text.encode_utf16() {
                let bytes = if format.encoding == Encoding::Utf16Le {
                    unit.to_le_bytes()
                } else {
                    unit.to_be_bytes()
                };
                writer.write_all(&bytes)?;
            }
            writer.flush()
        }
        Encoding::Gbk => {
            let (data, _, unmappable) = encoding_rs::GBK.encode(text);
            if unmappable {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "some text cannot be encoded as GBK",
                ));
            }
            writer.write_all(&data)
        }
        Encoding::Latin1 => {
            let mut writer = io::BufWriter::new(writer);
            for character in text.chars() {
                let byte = u8::try_from(character).map_err(|_| {
                    io::Error::new(
                        io::ErrorKind::InvalidData,
                        "some text cannot be encoded as ISO-8859-1",
                    )
                })?;
                writer.write_all(&[byte])?;
            }
            writer.flush()
        }
    }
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

pub fn read_file(path: &Path) -> io::Result<(Vec<u8>, FileStamp, bool)> {
    read_file_cancellable(path, &AtomicBool::new(false))
}

pub fn read_file_cancellable(
    path: &Path,
    cancel: &AtomicBool,
) -> io::Result<(Vec<u8>, FileStamp, bool)> {
    read_file_up_to(path, cancel, u64::MAX)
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
    let head_len = file.read(&mut head)?;
    let encoding = encoding
        .or_else(|| {
            [Encoding::Utf8Bom, Encoding::Utf16Le, Encoding::Utf16Be]
                .into_iter()
                .find(|encoding| head[..head_len].starts_with(encoding.bom()))
        })
        .unwrap_or_default();
    file.seek(SeekFrom::Start(offset))?;
    check_cancel(cancel)?;
    let mut bytes = Vec::with_capacity(PAGE_BYTES as usize + 4);
    file.take(PAGE_BYTES + 4).read_to_end(&mut bytes)?;
    check_cancel(cancel)?;
    let mut start = 0;
    let mut end = bytes.len().min(PAGE_BYTES as usize);
    if matches!(encoding, Encoding::Utf8 | Encoding::Utf8Bom) {
        let continuation = |b: u8| b & 0xc0 == 0x80;
        while offset > 0 && start < end && continuation(bytes[start]) {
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
        if offset > 0 && (0xdc00..=0xdfff).contains(&unit(0)) {
            start = 2;
        }
        if end + 2 <= bytes.len() && (0xd800..=0xdbff).contains(&unit(end - 2)) {
            end += 2;
        }
    }
    let (text, actual, bom) =
        decode(&bytes[start..end], Some(encoding), encoding).or_else(|error| {
            if encoding == Encoding::Gbk {
                let (text, _, _) = encoding_rs::GBK.decode(&bytes[start..end]);
                Ok((text, encoding, false))
            } else {
                Err(error)
            }
        })?;
    if FileStamp::at(path)?.as_ref() != Some(&stamp) {
        return Err(io::Error::other("file changed while it was being read"));
    }
    let format = Format {
        encoding: if offset == 0 { actual } else { encoding },
        bom,
        ..Format::default()
    };
    Ok((text.into_owned(), format, stamp, offset, len))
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
