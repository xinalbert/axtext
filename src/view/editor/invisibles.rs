//! Whitespace overlays use the original character indices and actual galley rows.

use super::{configured_color, Geo};
use crate::buffer::{byte_at_col, Pt, Region};
use crate::paint;
use crate::prefs::{
    whitespace_kind, Invisible, LineEndingStyle, Settings, WhitespaceKind, WhitespaceMode,
};
use crate::theme::Palette;
use crate::ui::Tab;
use egui::{Align2, Painter, Pos2, Rect, Stroke, Vec2};
use std::ops::Range;

#[derive(Debug)]
struct Marker {
    column: usize,
    kind: WhitespaceKind,
    trailing: bool,
}

fn markers(
    text: &str,
    columns: Range<usize>,
    line: usize,
    regions: &[Region],
    settings: &Settings,
) -> Vec<Marker> {
    let mode = settings.draw_white_space;
    let visibility = &settings.invisible_character_visibility;
    if columns.is_empty() || (mode == WhitespaceMode::None && !visibility.shows_whitespace()) {
        return Vec::new();
    }
    let first_byte = byte_at_col(text, columns.start);
    let end_byte = first_byte + byte_at_col(&text[first_byte..], columns.len());
    // Scan only the clipped slice; test full runs with neighbours across its edges.
    let trailing_byte = text
        .trim_end_matches(|ch| whitespace_kind(ch).is_some())
        .len();
    let mut previous = text[..first_byte].chars().next_back();
    let mut chars = text[first_byte..].char_indices().peekable();
    let mut result = Vec::new();
    let mut column = columns.start;
    while let Some((local, ch)) = chars.next() {
        let byte = first_byte + local;
        if byte >= end_byte {
            break;
        }
        if let Some(kind) = whitespace_kind(ch) {
            let trailing = byte >= trailing_byte;
            let boundary = kind != WhitespaceKind::Space
                || previous.is_none()
                || previous.is_some_and(|ch| whitespace_kind(ch).is_some())
                || chars
                    .peek()
                    .is_none_or(|(_, ch)| whitespace_kind(*ch).is_some());
            let show = match mode {
                WhitespaceMode::None => false,
                WhitespaceMode::All => true,
                WhitespaceMode::Boundary => boundary,
                WhitespaceMode::Trailing => trailing,
                WhitespaceMode::Selection => regions
                    .iter()
                    .any(|region| region.range().contains(&Pt::new(line, column))),
            };
            let enabled = match kind {
                WhitespaceKind::Space => settings.show_spaces,
                WhitespaceKind::Tab => settings.show_tabs,
                WhitespaceKind::Unicode => settings.show_unicode_whitespace,
            };
            if visibility
                .get(Invisible::Character(ch))
                .unwrap_or(show && enabled)
            {
                result.push(Marker {
                    column,
                    kind,
                    trailing,
                });
            }
        }
        column += 1;
        previous = Some(ch);
    }
    result
}

fn cell_rect(tab: &Tab, line: usize, column: usize, row_height: f32) -> Option<Rect> {
    let galley = tab.doc.galley(line)?;
    let start = tab.doc.galley_column(line, column);
    let end = tab.doc.galley_column(line, column + 1);
    let mut cursor = egui::text::CCursor::new(start);
    cursor.prefer_next_row = true;
    let a = galley.pos_from_cursor(cursor);
    let b = galley.pos_from_cursor(egui::text::CCursor::new(end));
    let right = if (a.center().y - b.center().y).abs() < row_height * 0.5 {
        b.left()
    } else {
        galley
            .rows
            .iter()
            .find(|row| row.rect().y_range().contains(a.center().y))
            .map_or(a.right(), |row| row.rect().right())
    };
    Some(Rect::from_min_max(
        a.min,
        Pos2::new(right.max(a.left() + 1.0), a.bottom()),
    ))
}

pub(super) fn show(
    painter: &Painter,
    tab: &Tab,
    line: usize,
    coords: Vec2,
    geo: &Geo,
    settings: &Settings,
    palette: &Palette,
) {
    let columns = tab.doc.visible_columns(line);
    for marker in markers(
        if settings.draw_white_space == WhitespaceMode::None
            && !settings.invisible_character_visibility.shows_whitespace()
        {
            ""
        } else {
            tab.buf.line_text(line)
        },
        columns.clone(),
        line,
        tab.buf.regions_in_lines(line, line),
        settings,
    ) {
        let Some(rect) =
            cell_rect(tab, line, marker.column, geo.row_h).map(|rect| rect.translate(coords))
        else {
            continue;
        };
        if !painter.clip_rect().intersects(rect) {
            continue;
        }
        let color = if marker.trailing {
            configured_color(
                settings.trailing_whitespace_color.as_deref(),
                palette.find_staged,
            )
        } else {
            configured_color(settings.whitespace_color.as_deref(), palette.text_dim)
        };
        match marker.kind {
            WhitespaceKind::Space => {
                painter.circle_filled(rect.center(), (geo.glyph_w * 0.10).clamp(0.7, 1.6), color);
            }
            WhitespaceKind::Tab => {
                let inset = (rect.width() * 0.15).min(4.0);
                let from = Pos2::new(rect.left() + inset, rect.center().y);
                let to = Pos2::new(rect.right() - inset, rect.center().y);
                let stroke = Stroke::new(1.0, color);
                painter.line_segment([from, to], stroke);
                let wing = (rect.height() * 0.18).min(3.5);
                painter.line_segment([to - Vec2::new(wing, wing), to], stroke);
                painter.line_segment([to - Vec2::new(wing, -wing), to], stroke);
            }
            WhitespaceKind::Unicode => {
                let size = Vec2::new(
                    (rect.width() * 0.45).clamp(2.0, 7.0),
                    (rect.height() * 0.45).clamp(2.0, 8.0),
                );
                painter.rect_stroke(
                    Rect::from_center_size(rect.center(), size),
                    0.0,
                    Stroke::new(1.0, color),
                    egui::StrokeKind::Inside,
                );
            }
        }
    }
    if let Some(ending) = line_ending(tab, line, columns.end, settings) {
        let len = columns.end;
        let galley = tab.doc.galley(line).expect("visible line layout");
        let cursor = paint::caret_rect(galley, tab.doc.galley_column(line, len), geo.row_h)
            .translate(coords);
        let color = configured_color(settings.whitespace_color.as_deref(), palette.text_dim);
        if settings.line_ending_style == LineEndingStyle::Name {
            painter.text(
                cursor.left_center() + Vec2::new(3.0, 0.0),
                Align2::LEFT_CENTER,
                ending.label(),
                geo.small.clone(),
                color,
            );
        } else {
            let tip = cursor.left_center() + Vec2::new(3.0, 0.0);
            let corner = tip + Vec2::new(geo.glyph_w, 0.0);
            let stroke = Stroke::new(1.0, color);
            painter.line_segment([corner - Vec2::new(0.0, geo.row_h * 0.25), corner], stroke);
            painter.line_segment([corner, tip], stroke);
            painter.line_segment([tip + Vec2::new(2.5, -2.5), tip], stroke);
            painter.line_segment([tip + Vec2::new(2.5, 2.5), tip], stroke);
        }
    }
}

fn line_ending(
    tab: &Tab,
    line: usize,
    visible_end: usize,
    settings: &Settings,
) -> Option<crate::file_io::LineEnding> {
    (line + 1 < tab.buf.lines().len() && visible_end == tab.buf.line_len(line))
        .then(|| {
            tab.buf
                .format
                .mixed_endings
                .as_ref()
                .and_then(|endings| endings.get(line))
                .copied()
                .unwrap_or(tab.buf.format.ending)
        })
        .filter(|&ending| {
            settings
                .invisible_character_visibility
                .get(Invisible::Ending(ending))
                .unwrap_or(settings.show_line_endings)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;
    use crate::file_io::LineEnding;

    #[test]
    fn five_modes_use_character_positions_and_boundary_keeps_internal_runs() {
        let text = " 甲 乙  丙\t丁 \u{a0} ";
        let mut settings = Settings::default();
        let columns = |settings: &Settings, regions: &[Region]| {
            markers(text, 0..text.chars().count(), 2, regions, settings)
                .iter()
                .map(|marker| marker.column)
                .collect::<Vec<_>>()
        };
        assert!(columns(&settings, &[]).is_empty());
        settings.draw_white_space = WhitespaceMode::All;
        assert_eq!(columns(&settings, &[]), vec![0, 2, 4, 5, 7, 9, 10, 11]);
        settings.draw_white_space = WhitespaceMode::Boundary;
        assert_eq!(columns(&settings, &[]), vec![0, 4, 5, 7, 9, 10, 11]);
        settings.draw_white_space = WhitespaceMode::Trailing;
        assert_eq!(columns(&settings, &[]), vec![9, 10, 11]);
        settings.draw_white_space = WhitespaceMode::Selection;
        assert_eq!(
            columns(
                &settings,
                &[
                    Region::sel(Pt::new(2, 6), Pt::new(2, 3)),
                    Region::caret(Pt::new(2, 9))
                ]
            ),
            vec![4, 5]
        );
        settings.show_spaces = false;
        settings.draw_white_space = WhitespaceMode::All;
        assert_eq!(columns(&settings, &[]), vec![7, 10]);
        settings.show_unicode_whitespace = false;
        assert_eq!(columns(&settings, &[]), vec![7]);
        settings.show_tabs = false;
        assert!(columns(&settings, &[]).is_empty());
        settings.show_spaces = true;
        settings.draw_white_space = WhitespaceMode::Boundary;
        assert!(markers("a b", 1..2, 0, &[], &settings).is_empty());
        assert_eq!(markers("a  b", 2..3, 0, &[], &settings)[0].column, 2);
    }

    #[test]
    fn real_line_endings_are_independent_of_mode_and_not_duplicated_at_eof_or_clip() {
        let mut settings = Settings::default();
        settings.show_line_endings = true;
        let tab = Tab::new(Buffer::from_text("a\r\nb\rc\n", &settings));
        assert_eq!(line_ending(&tab, 0, 1, &settings), Some(LineEnding::CrLf));
        assert_eq!(line_ending(&tab, 1, 1, &settings), Some(LineEnding::Cr));
        assert_eq!(line_ending(&tab, 2, 1, &settings), Some(LineEnding::Lf));
        assert_eq!(line_ending(&tab, 3, 0, &settings), None);
        assert_eq!(line_ending(&tab, 0, 0, &settings), None);
        settings.show_line_endings = false;
        assert_eq!(line_ending(&tab, 0, 1, &settings), None);

        settings.invisible_character_visibility =
            serde_json::from_str(r#"{"U+0020":true,"U+3000":false,"CRLF":true,"CR":false}"#)
                .unwrap();
        let text = "a b\t\u{3000}c";
        assert_eq!(markers(text, 0..6, 0, &[], &settings)[0].column, 1);
        assert_eq!(markers(text, 0..6, 0, &[], &settings).len(), 1);
        settings.draw_white_space = WhitespaceMode::Selection;
        assert_eq!(markers(text, 0..6, 0, &[], &settings).len(), 1);
        assert_eq!(line_ending(&tab, 0, 1, &settings), Some(LineEnding::CrLf));
        assert_eq!(line_ending(&tab, 2, 1, &settings), None);
        settings.show_line_endings = true;
        assert_eq!(line_ending(&tab, 1, 1, &settings), None);
        settings.draw_white_space = WhitespaceMode::All;
        let positions: Vec<_> = markers(text, 0..6, 0, &[], &settings)
            .into_iter()
            .map(|marker| marker.column)
            .collect();
        assert_eq!(positions, [1, 3]);
    }
}
