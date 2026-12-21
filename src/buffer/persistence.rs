//! Bridge between buffer state, file formats, and disk I/O.

use super::{Buffer, Lines, Row};
use crate::file_io::{self, Encoding, FileStamp, Format, LineEnding};
use crate::prefs::Settings;
use crate::syntax::Lang;

const BACKGROUND_SAVE_BYTES: usize = 8 << 20;
const BACKGROUND_SAVE_LINES: usize = 100_000;

pub struct SaveResult {
    stamp: FileStamp,
    lines: Option<(Lines, usize)>,
    removed_lines: Vec<usize>,
    format: Format,
    rules: crate::editorconfig::Rules,
    pub encoding_conflict: Option<Encoding>,
}

impl Buffer {
    pub fn from_file(path: &std::path::Path, settings: &Settings) -> std::io::Result<Self> {
        Self::open(path, settings, None)
    }

    pub fn open(
        path: &std::path::Path,
        settings: &Settings,
        requested: Option<Encoding>,
    ) -> std::io::Result<Self> {
        Self::open_inner(path, settings, requested, None)
    }

    pub fn open_cancellable(
        path: &std::path::Path,
        settings: &Settings,
        requested: Option<Encoding>,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> std::io::Result<Self> {
        Self::open_inner(path, settings, requested, Some(cancel))
    }

    fn open_inner(
        path: &std::path::Path,
        settings: &Settings,
        requested: Option<Encoding>,
        cancel: Option<&std::sync::atomic::AtomicBool>,
    ) -> std::io::Result<Self> {
        let rules = crate::editorconfig::Rules::for_path(path);
        let fallback = rules
            .encoding
            .unwrap_or_else(|| Encoding::from_setting(&settings.fallback_encoding));
        let stop = std::sync::atomic::AtomicBool::new(false);
        let stop = cancel.unwrap_or(&stop);
        let streamed = if requested.is_none() {
            let mut rows = super::ParsedRows::default();
            file_io::read_utf8_blocks(path, stop, super::FAST_LAYOUT_BYTES as u64, |text, last| {
                rows.push_block(text, last);
            })?
            .map(|(stamp, read_only, size)| {
                (Self::from_rows(rows, size, settings), Encoding::Utf8, false, stamp, read_only)
            })
        } else {
            None
        };
        let (mut b, encoding, bom, stamp, read_only) = if let Some(result) = streamed {
            result
        } else {
            let (bytes, stamp, read_only) = file_io::read_file_cancellable(path, stop)?;
            let (text, encoding, bom) = file_io::decode(&bytes, requested, fallback)?;
            (Self::from_text(&text, settings), encoding, bom, stamp, read_only)
        };
        if let Some(cancel) = cancel {
            file_io::check_cancel(cancel)?;
        }
        b.format.encoding = encoding;
        b.format.bom = bom;
        b.path = Some(path.to_path_buf());
        b.disk_stamp = Some(stamp);
        b.read_only = read_only;
        b.lang = Lang::from_path(&path.to_string_lossy());
        if settings.detect_indentation {
            b.detect_indent();
        }
        b.apply_file_rules(&rules);
        Ok(b)
    }

    pub fn from_page(
        text: &str,
        path: &std::path::Path,
        format: Format,
        stamp: FileStamp,
        settings: &Settings,
    ) -> Self {
        let mut buffer = Self::from_text(text, settings);
        buffer.path = Some(path.to_owned());
        buffer.disk_stamp = Some(stamp);
        buffer.format.encoding = format.encoding;
        buffer.format.bom = format.bom;
        buffer.read_only = true;
        buffer.fast_layout = true;
        buffer
    }

    pub fn from_draft(draft: crate::session::Draft, settings: &Settings) -> Self {
        let mut buffer = Self::from_text(&draft.text, settings);
        buffer.format = draft.format;
        if buffer
            .format
            .mixed_endings
            .as_ref()
            .is_some_and(|endings| endings.len() != buffer.lines.len().saturating_sub(1))
        {
            buffer.format.mixed_endings = None;
        }
        buffer.path = draft.path;
        buffer.disk_stamp = draft.disk_stamp;
        if let Some(path) = &buffer.path {
            buffer.lang = Lang::from_path(&path.to_string_lossy());
            buffer.read_only =
                std::fs::metadata(path).is_ok_and(|file| file.permissions().readonly());
        }
        buffer.begin_edit(0.0, true);
        buffer.undo.clear();
        buffer
    }

    pub fn name(&self) -> String {
        self.path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "untitled".to_string())
    }

    fn apply_file_rules(&mut self, rules: &crate::editorconfig::Rules) {
        if let Some(spaces) = rules.spaces {
            self.translate_tabs_to_spaces = spaces;
        }
        if let Some(width) = rules.tab_width {
            self.tab_size = width;
        }
        if let Some(indent) = rules.indent.or(rules.tab_width) {
            self.indent_size = indent;
        }
    }

    pub(crate) fn refresh_preferences(
        &mut self,
        settings: &Settings,
        indentation_changed: bool,
        use_file_indentation: bool,
    ) {
        if !indentation_changed {
            self.typing = super::typing::Options::from(settings);
            return;
        }
        self.apply_settings(settings);
        if let Some(path) = self.path.clone().filter(|_| use_file_indentation) {
            if settings.detect_indentation {
                self.detect_indent();
            }
            self.apply_file_rules(&crate::editorconfig::Rules::for_path(&path));
        }
    }

    pub fn set_encoding(&mut self, encoding: Encoding, now_ms: f64) {
        let bom = encoding.has_default_bom();
        if self.format.encoding != encoding
            || self.format.bom != bom
            || !self.format.encoding_override
        {
            self.begin_edit(now_ms, true);
            self.format.encoding = encoding;
            self.format.bom = bom;
            self.format.encoding_override = true;
        }
    }

    pub fn set_line_ending(&mut self, ending: LineEnding, now_ms: f64) {
        if self.format.ending != ending
            || self.format.mixed_endings.is_some()
            || !self.format.ending_override
        {
            self.begin_edit(now_ms, true);
            self.format.ending = ending;
            self.format.mixed_endings = None;
            self.format.ending_override = true;
        }
    }

    pub fn line_ending_label(&self) -> &'static str {
        if self.format.mixed_endings.is_some() {
            "Mixed"
        } else {
            self.format.ending.label()
        }
    }

    pub fn as_text(&self, settings: &Settings) -> String {
        let options = TextOptions {
            trim: settings.trim_trailing_white_space_on_save,
            final_newline: settings.ensure_newline_at_eof_on_save,
        };
        let parts = text_parts(&self.lines, &self.format, options);
        let mut text = String::with_capacity(parts.clone().map(str::len).sum());
        text.extend(parts);
        text
    }

    pub(crate) fn text_within_limit(&self, max_bytes: usize) -> Option<String> {
        let parts = text_parts(&self.lines, &self.format, TextOptions::default());
        let size = parts.clone().try_fold(0usize, |size, part| {
            let total = size + part.len();
            (total <= max_bytes).then_some(total)
        })?;
        let mut text = String::with_capacity(size);
        text.extend(parts);
        Some(text)
    }

    pub fn draft_text(&self) -> impl serde::Serialize + '_ {
        struct DraftText<'a>(&'a Buffer);

        impl std::fmt::Display for DraftText<'_> {
            fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                let options = TextOptions { trim: false, final_newline: false };
                for part in text_parts(&self.0.lines, &self.0.format, options) {
                    out.write_str(part)?;
                }
                Ok(())
            }
        }

        impl serde::Serialize for DraftText<'_> {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                // JSON escapes each fragment directly into the output buffer.
                serializer.collect_str(self)
            }
        }

        DraftText(self)
    }

    pub fn draft_snapshot(&self) -> Self {
        Self {
            path: self.path.clone(),
            format: self.format.clone(),
            disk_stamp: self.disk_stamp.clone(),
            ..Self::with_lines(self.lines.clone())
        }
    }

    pub fn should_save_in_background(&self) -> bool {
        #[cfg(test)]
        if self.background_save {
            return true;
        }
        self.estimated_bytes >= BACKGROUND_SAVE_BYTES || self.lines.len() > BACKGROUND_SAVE_LINES
    }

    pub fn prepare_save(
        &self,
        path: &std::path::Path,
        settings: &Settings,
        expected: Option<&FileStamp>,
    ) -> std::io::Result<SaveResult> {
        let rules = crate::editorconfig::Rules::for_path(path);
        let options = TextOptions {
            trim: rules
                .trim
                .unwrap_or(settings.trim_trailing_white_space_on_save),
            final_newline: rules
                .final_newline
                .unwrap_or(settings.ensure_newline_at_eof_on_save),
        };
        let mut format = self.format.clone();
        let project_encoding = rules.encoding.filter(|_| !format.encoding_override);
        let encoding_conflict = project_encoding
            .filter(|&encoding| self.path.is_some() && encoding != format.encoding);
        if let Some(encoding) = project_encoding.filter(|_| self.path.is_none()) {
            format.encoding = encoding;
            format.bom = encoding.has_default_bom();
        }
        if let Some(ending) = rules.ending.filter(|_| !format.ending_override) {
            format.ending = ending;
            format.mixed_endings = None;
        }
        let mut changed = None;
        if options.trim {
            for (index, line) in self.lines.iter().enumerate() {
                let trimmed = options.trimmed(line);
                if trimmed.len() != line.len() {
                    changed
                        .get_or_insert_with(|| self.lines.clone())
                        .set(index, Row::from(trimmed));
                }
            }
        }
        if options.append_newline(&self.lines) {
            changed
                .get_or_insert_with(|| self.lines.clone())
                .push_back(Row::from(""));
            if let Some(endings) = &mut format.mixed_endings {
                endings.push_back(format.ending);
            }
        }
        let removed_lines = if options.trim || options.final_newline {
            coalesce_adjacent_cr_lf(&self.lines, &mut changed, &mut format)
        } else {
            Vec::new()
        };
        let stamp = file_io::atomic_write(path, expected, |writer| {
            let parts = text_parts(
                changed.as_ref().unwrap_or(&self.lines),
                &format,
                TextOptions::default(),
            );
            file_io::encode_parts(parts, &format, writer)
        })?;
        let lines = changed.map(|lines| {
            let length = text_parts(&lines, &format, TextOptions::default())
                .map(str::len)
                .sum();
            (lines, length)
        });
        Ok(SaveResult {
            stamp,
            lines,
            removed_lines,
            format,
            rules,
            encoding_conflict,
        })
    }

    pub fn commit_save(&mut self, path: &std::path::Path, result: SaveResult, now_ms: f64) {
        if result.lines.is_some() || result.format != self.format {
            self.begin_edit(now_ms, true);
            if let Some((lines, bytes)) = result.lines {
                for line in result.removed_lines {
                    self.line_anchors.splice(line..line + 1, 0);
                }
                self.lines = lines;
                self.estimated_bytes = bytes;
                self.fast_layout |= self.large_document();
                self.normalize();
            }
            self.format = result.format;
        }
        self.apply_file_rules(&result.rules);
        self.path = Some(path.to_path_buf());
        self.read_only = false;
        self.mark_saved(result.stamp);
        self.lang = Lang::from_path(&path.to_string_lossy());
    }

    pub(crate) fn mark_saved(&mut self, stamp: FileStamp) {
        self.disk_stamp = Some(stamp);
        self.saved_version = self.version;
        self.dirty = false;
    }

    pub(crate) fn retarget(&mut self, path: &std::path::Path) {
        self.path = Some(path.to_path_buf());
        self.lang = Lang::from_path(&path.to_string_lossy());
        self.apply_file_rules(&crate::editorconfig::Rules::for_path(path));
    }

    #[cfg(test)]
    pub fn write_to(
        &mut self,
        path: &std::path::Path,
        settings: &Settings,
        expected: Option<&FileStamp>,
        now_ms: f64,
    ) -> std::io::Result<()> {
        let result = self.prepare_save(path, settings, expected)?;
        self.commit_save(path, result, now_ms);
        Ok(())
    }
}

#[derive(Clone, Copy, Default)]
struct TextOptions {
    trim: bool,
    final_newline: bool,
}

impl TextOptions {
    fn trimmed(self, line: &str) -> &str {
        if self.trim {
            line.trim_end_matches([' ', '\t'])
        } else {
            line
        }
    }

    fn append_newline(self, lines: &Lines) -> bool {
        self.final_newline
            && (lines.len() == 1
                || lines
                    .back()
                    .is_some_and(|line| if self.trim { !self.trimmed(line).is_empty() } else { !line.is_empty() }))
    }
}

fn text_parts<'a>(
    lines: &'a Lines,
    format: &'a Format,
    options: TextOptions,
) -> impl Iterator<Item = &'a str> + Clone {
    let final_ending = options
        .append_newline(lines)
        .then_some(format.ending.text());
    lines
        .iter()
        .enumerate()
        .flat_map(move |(index, line)| {
            let separator = if index == 0 {
                ""
            } else {
                format
                    .mixed_endings
                    .as_ref()
                    .map_or(format.ending, |endings| endings[index - 1])
                    .text()
            };
            std::iter::once(separator).chain(line.parts(options.trim))
        })
        .chain(final_ending)
}

// A CR followed by an LF through an empty row is one separator on disk.
fn coalesce_adjacent_cr_lf(
    original: &Lines,
    changed: &mut Option<Lines>,
    format: &mut Format,
) -> Vec<usize> {
    let Some(endings) = &mut format.mixed_endings else {
        return Vec::new();
    };
    let lines = changed.as_ref().unwrap_or(original);
    let indices: Vec<_> = endings
        .iter()
        .zip(endings.iter().skip(1))
        .enumerate()
        .filter_map(|(index, (&before, &after))| {
            (before == LineEnding::Cr && after == LineEnding::Lf && lines[index + 1].is_empty())
                .then_some(index + 1)
        })
        .collect();
    for &line in indices.iter().rev() {
        changed
            .get_or_insert_with(|| original.clone())
            .remove(line);
        endings.set(line - 1, LineEnding::CrLf);
        endings.remove(line);
    }
    indices.into_iter().rev().collect()
}
