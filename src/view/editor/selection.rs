//! Selection fill and occurrence outlines across the visible rows of a document.

use super::Geo;
use crate::buffer::{byte_at_col, Buffer};
use crate::paint;
use crate::theme::{self, Palette};
use crate::ui::Tab;
use egui::epaint::Mesh;
use egui::{pos2, Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};
use std::ops::Range;

pub(super) struct Occurrences<'a> {
    text: &'a str,
    line: usize,
    selected: Range<usize>,
    length: usize,
}

impl<'a> Occurrences<'a> {
    pub(super) fn new(buffer: &'a Buffer) -> Option<Self> {
        let [region] = buffer.regions() else {
            return None;
        };
        let range = region.range();
        if range.is_empty() || range.start.line != range.end.line {
            return None;
        }
        let line = range.start.line;
        let source = buffer.line_text(line);
        let length = range.end.col - range.start.col;
        let start = byte_at_col(source, range.start.col);
        let end = start + byte_at_col(&source[start..], length);
        let text = &source[start..end];
        (!text.trim().is_empty()).then_some(Self {
            text,
            line,
            selected: start..end,
            length,
        })
    }

    pub(super) fn columns<'line>(
        &'line self,
        source: &'line str,
        line: usize,
        visible: Range<usize>,
        first_column: usize,
    ) -> impl Iterator<Item = Range<usize>> + 'line {
        // Keep enough context to find matches crossing a clipped galley's edge.
        let padding = self.text.len() - 1;
        let start = source.floor_char_boundary(visible.start.saturating_sub(padding));
        let end = source.ceil_char_boundary(visible.end.saturating_add(padding));
        let split = if line == self.line {
            self.selected.start.clamp(start, end)..self.selected.end.clamp(start, end)
        } else {
            end..end
        };
        let mut previous = start;
        let mut column = first_column - source[start..visible.start].chars().count();
        // Searching on either side of the selection keeps a partial overlap
        // from swallowing a separate match adjacent to the selected text.
        [start..split.start, split.end..end]
            .into_iter()
            .flat_map(move |range| {
                source[range.clone()]
                    .match_indices(self.text)
                    .map(move |(byte, _)| range.start + byte)
            })
            .filter(move |&byte| byte < visible.end && visible.start < byte + self.text.len())
            .map(move |byte| {
                column += source[previous..byte].chars().count();
                previous = byte;
                column..column + self.length
            })
    }
}

pub(super) fn show(
    painter: &Painter,
    tab: &Tab,
    geo: &Geo,
    lines: &[usize],
    left: f32,
    top_for: impl Fn(usize) -> f32,
    palette: &Palette,
) {
    let fill = if geo.focused {
        palette.selection
    } else {
        palette.selection_inactive
    };
    let border = if geo.focused {
        palette.selection_border
    } else {
        theme::blend(palette.selection_border, 0.5, fill)
    };
    let stroke = Stroke::new(theme::SELECTION_BORDER_WIDTH, border);
    let mut rows: Vec<Rect> = Vec::new();
    let draw_and_clear = |rows: &mut Vec<Rect>| {
        if !rows.is_empty() {
            draw_run(painter, rows, fill, stroke);
            rows.clear();
        }
    };
    for region in geo.regions.iter().filter(|region| !region.is_empty()) {
        let range = region.range();
        let start = lines.partition_point(|&line| line < range.start.line);
        let end = lines.partition_point(|&line| line <= range.end.line);
        for &line in &lines[start..end] {
            let Some(galley) = tab.doc.galley(line) else {
                draw_and_clear(&mut rows);
                continue;
            };
            let columns = tab.doc.visible_columns(line);
            let bound = |column| tab.doc.galley_column(line, column);
            let first = if line == range.start.line {
                range.start.col
            } else {
                columns.start
            };
            let last = if line == range.end.line {
                range.end.col
            } else {
                columns.end
            };
            let mut rects = paint::range_rects(galley, bound(first), bound(last));
            if line < range.end.line && tab.doc.reaches_line_end(line) {
                let end = paint::caret_rect(galley, bound(columns.end), 0.0);
                let right = end.left() + geo.glyph_w;
                if let Some(rect) = rects.last_mut() {
                    rect.set_right(rect.right().max(right));
                } else {
                    rects.push(Rect::from_min_max(end.min, pos2(right, end.bottom())));
                }
            }
            let offset = Vec2::new(left + columns.start as f32 * geo.glyph_w, top_for(line));
            if rects.is_empty() {
                draw_and_clear(&mut rows);
            }
            for rect in rects {
                let row = rect.translate(offset);
                if rows.last().is_some_and(|&upper| !connected(upper, row)) {
                    draw_and_clear(&mut rows);
                }
                rows.push(row);
            }
        }
        draw_and_clear(&mut rows);
    }
}

fn connected(upper: Rect, lower: Rect) -> bool {
    lower.top() > upper.top() && upper.left().max(lower.left()) < upper.right().min(lower.right())
}

fn draw_run(painter: &Painter, rows: &[Rect], fill: Color32, stroke: Stroke) {
    if let [row] = rows {
        let radius = theme::SELECTION_RADIUS.min(row.width() * 0.5);
        painter.rect(*row, radius, fill, stroke, StrokeKind::Middle);
        return;
    }
    let left = rounded_side(rows, Rect::left);
    let right = rounded_side(rows, Rect::right);
    painter.add(Shape::mesh(fill_between(&left, &right, fill)));
    let mut outline = left;
    // The two sides share their first and last points, at the center of each cap.
    outline.extend(right[1..right.len() - 1].iter().rev().copied());
    painter.add(Shape::closed_line(outline, stroke));
}

fn rounded_side(rows: &[Rect], edge: fn(&Rect) -> f32) -> Vec<Pos2> {
    let first = &rows[0];
    let last = &rows[rows.len() - 1];
    let mut corners = vec![first.center_top(), pos2(edge(first), first.top())];
    for pair in rows.windows(2) {
        let before = edge(&pair[0]);
        let after = edge(&pair[1]);
        if before != after {
            let join = pair[1].top();
            corners.extend([pos2(before, join), pos2(after, join)]);
        }
    }
    corners.extend([pos2(edge(last), last.bottom()), last.center_bottom()]);

    let mut rounded = vec![corners[0]];
    for triple in corners.windows(3) {
        let corner = triple[1];
        let incoming = triple[0] - corner;
        let outgoing = triple[2] - corner;
        let radius = theme::SELECTION_RADIUS
            .min(incoming.length() * 0.5)
            .min(outgoing.length() * 0.5);
        let start = incoming.normalized() * radius;
        let end = outgoing.normalized() * radius;
        for sample in 0..=4 {
            let t = sample as f32 / 4.0;
            rounded.push(corner + start * (1.0 - t).powi(2) + end * t.powi(2));
        }
    }
    rounded.push(last.center_bottom());
    rounded.dedup();
    rounded
}

// Each side runs from top to bottom, so the fill is one span at each height.
// Sweep both sides together to tessellate the concave stepped outline in order.
fn fill_between(left: &[Pos2], right: &[Pos2], color: Color32) -> Mesh {
    let mut mesh = Mesh::default();
    let mut left = left;
    let mut right = right;
    let mut top = left[0].y;
    loop {
        while left.get(1).is_some_and(|point| point.y <= top) {
            left = &left[1..];
        }
        while right.get(1).is_some_and(|point| point.y <= top) {
            right = &right[1..];
        }
        let ([left_start, left_end, ..], [right_start, right_end, ..]) = (left, right) else {
            return mesh;
        };
        let bottom = left_end.y.min(right_end.y);
        let x_at = |a: Pos2, b: Pos2, y: f32| a.x + (b.x - a.x) * ((y - a.y) / (b.y - a.y));
        let index = mesh.vertices.len() as u32;
        for (a, b, y) in [
            (*left_start, *left_end, top),
            (*right_start, *right_end, top),
            (*right_start, *right_end, bottom),
            (*left_start, *left_end, bottom),
        ] {
            mesh.colored_vertex(pos2(x_at(a, b, y), y), color);
        }
        mesh.add_triangle(index, index + 1, index + 2);
        mesh.add_triangle(index, index + 2, index + 3);
        top = bottom;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(left: f32, right: f32, top: f32) -> Rect {
        Rect::from_min_max(pos2(left, top), pos2(right, top + 16.0))
    }

    #[test]
    fn occurrences_use_character_columns_at_clipped_edges() {
        use crate::buffer::{Pt, Region};

        let mut buffer = Buffer::from_text("中.A", &crate::prefs::Settings::default());
        buffer.set_regions(vec![Region::sel(Pt::new(0, 3), Pt::default())]);
        let occurrences = Occurrences::new(&buffer).unwrap();
        let line = "中.A 中.a 中.A";
        let start = byte_at_col(line, 1);
        let end = byte_at_col(line, 10);
        assert_eq!(
            occurrences.columns(line, 1, start..end, 1).collect::<Vec<_>>(),
            [0..3, 8..11]
        );
    }

    #[test]
    fn occurrences_skip_the_selection_and_keep_adjacent_matches() {
        use crate::buffer::{Pt, Region};

        let mut buffer = Buffer::from_text("aaaaa", &crate::prefs::Settings::default());
        buffer.set_regions(vec![Region::sel(Pt::new(0, 1), Pt::new(0, 3))]);
        let occurrences = Occurrences::new(&buffer).unwrap();
        assert_eq!(
            occurrences.columns("aaaaa", 0, 0..5, 0).collect::<Vec<_>>(),
            [3..5]
        );
    }

    #[test]
    fn stepped_rows_form_a_rounded_fill_across_line_spacing() {
        let rows = [
            row(12.0, 65.0, 0.0),
            row(0.0, 95.0, 17.0),
            row(0.0, 30.0, 37.0),
        ];
        assert!(rows.windows(2).all(|pair| connected(pair[0], pair[1])));
        let left = rounded_side(&rows, Rect::left);
        let right = rounded_side(&rows, Rect::right);
        let mesh = fill_between(&left, &right, Color32::WHITE);
        assert!(mesh.is_valid());
        assert!(mesh.vertices.chunks_exact(4).all(|band| {
            band[0].pos.x <= band[1].pos.x
                && band[3].pos.x <= band[2].pos.x
                && band[0].pos.y < band[3].pos.y
        }));
        assert!(mesh
            .vertices
            .chunks_exact(4)
            .any(|band| { band[0].pos.y < 17.0 && band[3].pos.y >= 17.0 }));
        assert!(right
            .iter()
            .any(|point| { point.x > 30.0 && point.x < 33.0 && point.y > 37.0 && point.y < 40.0 }));
    }

    #[test]
    fn rows_without_horizontal_overlap_stay_separate() {
        let upper = row(20.0, 60.0, 0.0);
        assert!(!connected(upper, row(0.0, 20.0, 17.0)));
    }
}
