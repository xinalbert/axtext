use crate::buffer::{byte_at_col, DocumentVersion, Pt, Region};
use crate::ui::{edit_id, Tab};
use egui::accesskit::{Action, NodeId, Role, TextDirection, TextPosition, TextSelection};
use egui::{Pos2, Rect, Sense, Ui, UiBuilder, Vec2};
use epaint::text::CharIndex;
use unicode_segmentation::UnicodeSegmentation;

const RUN_LENGTH: usize = 255;

#[derive(Default)]
pub struct DocumentText {
    version: Option<DocumentVersion>,
    runs: Vec<TextRun>,
}

struct TextRun {
    id: NodeId,
    line: usize,
    columns: Vec<usize>,
    newline: bool,
}

impl DocumentText {
    /// Text and geometry come from the same viewport as the painted editor.
    /// Keeping the platform tree bounded also covers paged and folded documents.
    pub fn update(&mut self, ui: &mut Ui, tab: &Tab, lines: &[usize], origin: Pos2, advance: f32) {
        self.runs.clear();
        self.version = None;
        let parent = edit_id();
        let ctx = ui.ctx().clone();
        if !ctx.has_accesskit_node(parent) {
            return;
        }
        let version = tab.document_version();
        self.version = Some(version);
        let child = ui.new_child(UiBuilder::new().accessibility_parent(parent));
        let transform = ctx
            .layer_transform_to_global(child.layer_id())
            .unwrap_or_default();
        for &line in lines {
            let Some(galley) = tab.doc.galley(line) else {
                continue;
            };
            let visible = tab.doc.visible_columns(line);
            let text = tab.buf.line_text(line);
            let origin = origin + Vec2::new(visible.start as f32 * advance, tab.doc.y_of(line));
            let mut rendered = 0;
            let mut column = visible.start;
            let start_byte = byte_at_col(text, visible.start);
            let end_byte = start_byte + byte_at_col(&text[start_byte..], visible.len());
            let mut graphemes = text[start_byte..end_byte]
                .graphemes(true)
                .flat_map(|grapheme| {
                    // The platform length array stores bytes per character in u8.
                    // Extremely long clusters are represented by scalar values.
                    let end = grapheme.len();
                    if end <= u8::MAX as usize {
                        Graphemes::Whole(Some(grapheme))
                    } else {
                        Graphemes::Scalars(grapheme)
                    }
                })
                .scan(visible.start, |start, part| {
                    let col = *start;
                    *start += part.chars().count();
                    Some((col, *start, part))
                })
                .peekable();
            for (row_index, row) in galley.rows.iter().enumerate() {
                let end = rendered + row.char_count_excluding_newline().0;
                let line_end = tab.doc.buffer_column(line, end).min(visible.end);
                let mut characters = Vec::new();
                while let Some(&(start, next, _)) = graphemes.peek() {
                    if start >= line_end || next > visible.end {
                        break;
                    }
                    characters.extend(graphemes.next());
                }
                if row_index + 1 == galley.rows.len()
                    && line + 1 < tab.buf.lines().len()
                    && visible.end == tab.buf.line_len(line)
                {
                    characters.push((visible.end, visible.end, "\n"));
                }
                let chunks = characters.len().max(1).div_ceil(RUN_LENGTH);
                for chunk in 0..chunks {
                    let first = chunk * RUN_LENGTH;
                    let slice = &characters[first..(first + RUN_LENGTH).min(characters.len())];
                    let id = parent.with(("text", version, line, row_index, chunk));
                    let offset = |col| {
                        let local = tab.doc.galley_column(line, col).saturating_sub(rendered);
                        row.x_offset(CharIndex(local.min(row.glyphs.len())))
                    };
                    let left = slice.first().map_or(0.0, |&(start, _, _)| offset(start));
                    let right = slice.last().map_or(left, |&(_, end, _)| offset(end));
                    let bounds = Rect::from_min_max(
                        origin + row.pos.to_vec2() + Vec2::new(left, 0.0),
                        origin + row.pos.to_vec2() + Vec2::new(right.max(left + 1.0), row.height()),
                    );
                    child.interact(bounds, id, Sense::empty());
                    let mut value = String::new();
                    let mut lengths = Vec::with_capacity(slice.len());
                    let mut positions = Vec::with_capacity(slice.len());
                    let mut widths = Vec::with_capacity(slice.len());
                    let mut columns = Vec::with_capacity(slice.len() + 1);
                    for &(start, end, text) in slice {
                        value.push_str(text);
                        lengths.push(text.len() as u8);
                        positions.push((offset(start) - left) * transform.scaling);
                        widths.push((offset(end) - offset(start)).max(0.0) * transform.scaling);
                        columns.push(start);
                    }
                    columns.push(slice.last().map_or(column, |&(_, end, _)| end));
                    let word_starts = word_starts(&value, &lengths);
                    let bounds = transform * bounds;
                    ctx.accesskit_node_builder(id, |node| {
                        node.set_role(Role::TextRun);
                        node.set_value(value);
                        node.set_text_direction(TextDirection::LeftToRight);
                        node.set_character_lengths(lengths);
                        node.set_character_positions(positions);
                        node.set_character_widths(widths);
                        node.set_word_starts(word_starts);
                        node.set_bounds(egui::accesskit::Rect::new(
                            bounds.left().into(),
                            bounds.top().into(),
                            bounds.right().into(),
                            bounds.bottom().into(),
                        ));
                    });
                    let newline = slice.last().is_some_and(|&(_, _, text)| text == "\n");
                    self.runs.push(TextRun {
                        id: id.accesskit_id(),
                        line,
                        columns,
                        newline,
                    });
                }
                rendered = end;
                column = line_end;
            }
        }
        let selection = tab.buf.regions().last().and_then(|region| {
            Some(TextSelection {
                anchor: self.position(region.anchor)?,
                focus: self.position(region.head)?,
            })
        });
        ctx.accesskit_node_builder(parent, |node| {
            node.add_action(Action::SetTextSelection);
            let max_scroll = (tab.doc.total_height() - ui.clip_rect().height()).max(0.0);
            if max_scroll > 0.0 {
                node.set_scroll_y(tab.buf.scroll_y.into());
                node.set_scroll_y_min(0.0);
                node.set_scroll_y_max(max_scroll.into());
                node.add_action(Action::ScrollUp);
                node.add_action(Action::ScrollDown);
            }
            if tab.is_read_only() {
                node.set_read_only();
            } else {
                node.add_action(Action::ReplaceSelectedText);
            }
            if let Some(selection) = selection {
                node.set_text_selection(selection);
            }
        });
    }

    fn position(&self, point: Pt) -> Option<TextPosition> {
        self.runs
            .iter()
            .filter(|run| run.line == point.line)
            .find_map(|run| {
                let index = run.columns.partition_point(|&col| col < point.col);
                (run.columns.get(index) == Some(&point.col)).then_some(TextPosition {
                    node: run.id,
                    character_index: index,
                })
            })
    }

    pub fn selection(&self, tab: &Tab, selection: &TextSelection) -> Option<Region> {
        if !self.is_current(tab) {
            return None;
        }
        let point = |position: &TextPosition| {
            let run = self.runs.iter().find(|run| run.id == position.node)?;
            let col = *run.columns.get(position.character_index)?;
            let point = if run.newline && position.character_index + 1 == run.columns.len() {
                Pt::new(run.line + 1, 0)
            } else {
                Pt::new(run.line, col)
            };
            Some(tab.buf.snap_grapheme(point))
        };
        Some(Region::sel(
            point(&selection.anchor)?,
            point(&selection.focus)?,
        ))
    }

    pub fn is_current(&self, tab: &Tab) -> bool {
        self.version == Some(tab.document_version())
    }
}

enum Graphemes<'a> {
    Whole(Option<&'a str>),
    Scalars(&'a str),
}

impl<'a> Iterator for Graphemes<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Whole(grapheme) => grapheme.take(),
            Self::Scalars(text) => {
                let width = text.chars().next()?.len_utf8();
                let (character, rest) = text.split_at(width);
                *text = rest;
                Some(character)
            }
        }
    }
}

fn word_starts(text: &str, lengths: &[u8]) -> Vec<u8> {
    let mut boundaries = text.unicode_word_indices().map(|(byte, _)| byte).peekable();
    let mut byte = 0;
    let mut words = Vec::new();
    for (index, &width) in lengths.iter().enumerate() {
        while boundaries.next_if(|&start| start < byte).is_some() {}
        if boundaries.next_if(|&start| start == byte).is_some() {
            words.push(index as u8);
        }
        byte += width as usize;
    }
    words
}
