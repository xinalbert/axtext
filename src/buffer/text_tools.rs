use super::{Buffer, Pt};
use std::collections::HashSet;
use std::ops::Range;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum LineTool {
    Sort,
    Unique,
    RemoveBlank,
    Trim,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum LineRangeEdit {
    Sort,
    Delete,
    Join,
}

impl LineTool {
    pub(crate) fn message_id(self) -> &'static str {
        match self {
            Self::Sort => "cmd-sort-lines",
            Self::Unique => "cmd-unique-lines",
            Self::RemoveBlank => "cmd-remove-blank-lines",
            Self::Trim => "cmd-trim-lines",
        }
    }
}

impl Buffer {
    pub(crate) fn apply_line_tool(&mut self, tool: LineTool, now_ms: f64) {
        self.apply_line_tool_to_blocks(tool, self.line_tool_blocks(), now_ms);
    }

    pub(crate) fn edit_line_range(
        &mut self,
        edit: LineRangeEdit,
        range: Range<usize>,
        now_ms: f64,
    ) {
        let range = range.start..range.end.min(self.text_line_count());
        if range.is_empty() {
            return;
        }
        match edit {
            LineRangeEdit::Sort => self.apply_line_tool_to_blocks(LineTool::Sort, [range], now_ms),
            LineRangeEdit::Delete => {
                let start = range.start;
                let removed = self.line_deletion_range(range);
                if self.replace_ranges([(removed, "")], now_ms).is_some() {
                    self.set_single_caret(Pt::new(
                        start.min(self.text_line_count().saturating_sub(1)),
                        0,
                    ));
                    self.reveal = Some(self.head());
                }
            }
            LineRangeEdit::Join if range.len() > 1 => {
                let first = range.start;
                let mut joined = self.line_text(first).to_owned();
                for line in first + 1..range.end {
                    let next = self.line_text(line).trim_start_matches([' ', '\t']);
                    if !next.is_empty()
                        && !joined.is_empty()
                        && !joined.ends_with([' ', '\t'])
                        && !next.starts_with(')')
                    {
                        joined.push(' ');
                    }
                    joined.push_str(next);
                }
                let last = range.end - 1;
                let points = Pt::new(first, 0)..Pt::new(last, self.line_len(last));
                self.replace_ranges([(points, joined)], now_ms);
            }
            LineRangeEdit::Join => {}
        }
    }

    pub(crate) fn text_line_count(&self) -> usize {
        // The empty row after a final separator represents EOF, not a text line.
        self.lines.len() - usize::from(self.lines.back().is_some_and(|row| row.is_empty()))
    }

    fn apply_line_tool_to_blocks(
        &mut self,
        tool: LineTool,
        blocks: impl IntoIterator<Item = Range<usize>>,
        now_ms: f64,
    ) {
        let mut replacements = Vec::new();
        let mut deletions: Vec<Range<usize>> = Vec::new();
        for block in blocks {
            let rows = block.clone().map(|line| self.lines[line].as_ref());
            match tool {
                LineTool::Sort => {
                    let mut sorted: Vec<_> = rows.clone().collect();
                    sorted.sort_unstable();
                    if !rows.eq(sorted.iter().copied()) {
                        let last = block.end - 1;
                        replacements.push((
                            Pt::new(block.start, 0)..Pt::new(last, self.line_len(last)),
                            sorted.join("\n"),
                        ));
                    }
                }
                LineTool::Trim => {
                    for (line, text) in block.zip(rows) {
                        let content = text.trim_start();
                        let start = text[..text.len() - content.len()].chars().count();
                        let tail = content.trim_end();
                        if start > 0 {
                            replacements
                                .push((Pt::new(line, 0)..Pt::new(line, start), String::new()));
                        }
                        if tail.len() != content.len() {
                            let from = start + tail.chars().count();
                            replacements.push((
                                Pt::new(line, from)..Pt::new(line, self.line_len(line)),
                                String::new(),
                            ));
                        }
                    }
                }
                LineTool::Unique | LineTool::RemoveBlank => {
                    let mut seen = HashSet::new();
                    for (line, text) in block.zip(rows) {
                        let remove = if tool == LineTool::Unique {
                            !seen.insert(text)
                        } else {
                            text.trim().is_empty()
                        };
                        if remove {
                            if let Some(previous) = deletions.last_mut().filter(|r| r.end == line) {
                                previous.end += 1;
                            } else {
                                deletions.push(line..line + 1);
                            }
                        }
                    }
                }
            }
        }
        for lines in deletions {
            let range = self.line_deletion_range(lines);
            if !range.is_empty() {
                replacements.push((range, String::new()));
            }
        }
        if !replacements.is_empty() {
            let sorted_regions = (tool == LineTool::Sort).then(|| self.regions.clone());
            self.replace_ranges(replacements.into_iter().rev(), now_ms);
            if let Some(regions) = sorted_regions {
                self.set_regions(regions);
                self.reveal = Some(self.head());
            }
        }
    }

    fn line_deletion_range(&self, lines: Range<usize>) -> Range<Pt> {
        if lines.end < self.lines.len() {
            Pt::new(lines.start, 0)..Pt::new(lines.end, 0)
        } else {
            let start = lines
                .start
                .checked_sub(1)
                .map_or(Pt::default(), |line| Pt::new(line, self.line_len(line)));
            let last = lines.end - 1;
            start..Pt::new(last, self.line_len(last))
        }
    }

    fn line_tool_blocks(&self) -> Vec<Range<usize>> {
        let end = self.text_line_count();
        if self.regions.len() == 1 && self.regions[0].is_empty() {
            return (end > 0).then_some(0..end).into_iter().collect();
        }
        let mut blocks: Vec<Range<usize>> = Vec::new();
        for region in &self.regions {
            let range = region.range();
            let start = range.start.line;
            let ends_at_next_line = range.end.line > start && range.end.col == 0;
            let end = end.min(range.end.line + usize::from(!ends_at_next_line));
            if start >= end {
                continue;
            }
            if let Some(previous) = blocks.last_mut().filter(|b| b.end >= start) {
                previous.end = previous.end.max(end);
            } else {
                blocks.push(start..end);
            }
        }
        blocks
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Region;
    use crate::prefs::Settings;

    #[test]
    fn sorting_merges_adjacent_line_ranges_and_preserves_separators() {
        let text = "乙\r\na\rb\n尾\r\n";
        let mut buffer = Buffer::from_text(text, &Settings::default());
        let selections = vec![
            Region::sel(Pt::new(0, 0), Pt::new(1, 0)),
            Region::sel(Pt::new(2, 1), Pt::new(1, 1)),
        ];
        buffer.set_regions(selections.clone());
        let endings = buffer.format.mixed_endings.clone();

        buffer.apply_line_tool(LineTool::Sort, 1.0);
        assert_eq!(buffer.as_text(&Settings::default()), "a\r\nb\r乙\n尾\r\n");
        assert_eq!(buffer.format.mixed_endings, endings);
        assert_eq!(buffer.regions(), selections);
        buffer.undo(2.0);
        assert_eq!(buffer.as_text(&Settings::default()), text);
        assert_eq!(buffer.regions(), selections);
        buffer.redo(3.0);
        assert_eq!(buffer.as_text(&Settings::default()), "a\r\nb\r乙\n尾\r\n");
    }

    #[test]
    fn deduplication_keeps_first_occurrences_and_the_final_separator() {
        let mut buffer = Buffer::from_text("a\r\nz\na\rb\na\r\n", &Settings::default());
        buffer.apply_line_tool(LineTool::Unique, 1.0);
        assert_eq!(buffer.as_text(&Settings::default()), "a\r\nz\nb\n");
        let revision = buffer.revision();
        buffer.apply_line_tool(LineTool::Unique, 2.0);
        assert_eq!(buffer.revision(), revision);
        buffer.undo(2.0);
        assert_eq!(buffer.as_text(&Settings::default()), "a\r\nz\na\rb\na\r\n");
    }

    #[test]
    fn trim_maps_carets_and_blank_line_removal_handles_eof_without_a_separator() {
        let mut buffer = Buffer::from_text("  中文  \r\n\t\r\n  ", &Settings::default());
        buffer.set_single_caret(Pt::new(0, 3));
        buffer.apply_line_tool(LineTool::Trim, 1.0);
        assert_eq!(buffer.as_text(&Settings::default()), "中文\r\n\r\n");
        assert_eq!(buffer.head(), Pt::new(0, 1));
        buffer.undo(2.0);
        buffer.apply_line_tool(LineTool::RemoveBlank, 2.0);
        assert_eq!(buffer.as_text(&Settings::default()), "  中文  ");
    }
}
