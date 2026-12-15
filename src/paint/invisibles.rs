//! Display-only expansion of invisible controls. Buffer columns stay unchanged.

use crate::prefs::{
    control_name, is_bidi_control, ControlStyle, Invisible, InvisibleVisibility, Settings,
};
use egui::Color32;
use std::borrow::Cow;

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Controls {
    pub enabled: bool,
    pub style: ControlStyle,
    pub color: Option<Color32>,
    visibility: InvisibleVisibility,
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            enabled: true,
            style: ControlStyle::Name,
            color: None,
            visibility: Default::default(),
        }
    }
}

impl From<&Settings> for Controls {
    fn from(settings: &Settings) -> Self {
        Self {
            enabled: settings.show_control_characters,
            style: settings.control_character_style,
            visibility: settings.invisible_character_visibility.clone(),
            color: settings
                .control_character_color
                .as_deref()
                .and_then(|value| Color32::from_hex(value).ok()),
        }
    }
}

impl Controls {
    pub fn label(&self, ch: char) -> Option<Cow<'static, str>> {
        let name = control_name(ch)?;
        if !self
            .visibility
            .get(Invisible::Character(ch))
            .unwrap_or(self.enabled)
        {
            return None;
        }
        if self.style != ControlStyle::Codepoint && is_bidi_control(ch) {
            return Some(Cow::Borrowed("↔"));
        }
        Some(Cow::Owned(
            if self.style == ControlStyle::Codepoint || name.is_empty() {
                format!("<U+{:04X}>", ch as u32)
            } else {
                format!("<{name}>")
            },
        ))
    }
}

pub(super) fn columns(text: &str, tab_size: usize, controls: &Controls) -> Option<Vec<usize>> {
    if !text
        .chars()
        .any(|ch| ch == '\t' || controls.label(ch).is_some())
    {
        return None;
    }
    let mut offset = 0;
    Some(
        std::iter::once(0)
            .chain(text.chars().map(|ch| {
                offset += if ch == '\t' {
                    tab_size.clamp(1, 64)
                } else {
                    controls.label(ch).map_or(1, |label| label.chars().count())
                };
                offset
            }))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::{Buffer, Pt, Region};
    use crate::paint::{self, ColumnPoint};
    use crate::theme::{Palette, Scheme};
    use egui::{Context, FontId, RawInput, Vec2};

    #[test]
    fn controls_expand_only_in_layout_and_roundtrip_through_original_columns_and_bytes() {
        let source = "a\0b\t\u{200b}\u{202e}Z\u{2068}x\u{2069}\r\n👨‍👩‍👧‍👦e\u{301}\u{feff}\n";
        let mut settings = Settings::default();
        let mut buffer = Buffer::from_text(source, &settings);
        let context = Context::default();
        let font = FontId::monospace(14.0);
        let palette = Palette::new(Scheme::Dark);
        let mut doc = paint::new_doc();
        let sync = |doc: &mut paint::Doc, settings: &Settings, buffer: &Buffer| {
            doc.configure_invisibles(settings);
            doc.sync(
                buffer,
                None,
                &context,
                &palette,
                &font,
                8.0,
                18.0,
                true,
                180.0,
                false,
                Vec2::ZERO,
                500.0,
            );
        };
        context
            .run_ui(RawInput::default(), |_| {
                sync(&mut doc, &settings, &buffer);
                assert!(doc
                    .galley(0)
                    .unwrap()
                    .job
                    .text
                    .contains("a<NUL>b    <ZWSP>↔Z↔x↔"));
                assert!(doc.galley(1).unwrap().job.text.contains("👨‍👩‍👧‍👦e\u{301}<BOM>"));
                for line in 0..2 {
                    for column in 0..=buffer.line_len(line) {
                        let rendered = doc.galley_column(line, column);
                        assert_eq!(doc.buffer_column(line, rendered), column);
                    }
                }
                let start = doc.galley_column(0, 1);
                assert_eq!(doc.buffer_column(0, start + 1), 1);
                assert_eq!(doc.buffer_column(0, start + 4), 2);
                let version = buffer.revision();
                settings.control_character_style = ControlStyle::Codepoint;
                settings.control_character_color = Some("#FF5500".into());
                sync(&mut doc, &settings, &buffer);
                assert!(doc.galley(0).unwrap().job.text.contains("<U+0000>"));
                assert!(doc.galley(0).unwrap().job.text.contains("<U+2068>"));
                assert!(doc
                    .galley(0)
                    .unwrap()
                    .job
                    .sections
                    .iter()
                    .any(|section| section.format.color == Color32::from_rgb(255, 85, 0)));
                settings.show_control_characters = false;
                sync(&mut doc, &settings, &buffer);
                assert!(!doc.galley(0).unwrap().job.text.contains("<U+0000>"));
                settings.invisible_character_visibility =
                    serde_json::from_str(r#"{"U+0000":true,"U+200B":false}"#).unwrap();
                sync(&mut doc, &settings, &buffer);
                let text = &doc.galley(0).unwrap().job.text;
                assert!(text.contains("<U+0000>"));
                assert!(!text.contains("<U+200B>"));
                settings.show_control_characters = true;
                sync(&mut doc, &settings, &buffer);
                assert!(doc.galley(0).unwrap().job.text.contains("<U+202E>"));
                assert!(!doc.galley(0).unwrap().job.text.contains("<U+200B>"));
                for column in 0..=buffer.line_len(0) {
                    assert_eq!(doc.buffer_column(0, doc.galley_column(0, column)), column);
                }
                assert_eq!(buffer.revision(), version);
            })
            .drop_without_applying_deltas();
        buffer.set_regions(vec![Region::sel(Pt::new(0, 1), Pt::new(0, 2))]);
        assert_eq!(buffer.selection_text(), "\0");
        buffer.delete_forward(0.0);
        buffer.undo(1.0);
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("controls.txt");
        buffer.write_to(&path, &settings, None, 2.0).unwrap();
        assert_eq!(std::fs::read(path).unwrap(), source.as_bytes());
    }

    #[test]
    fn bidi_controls_use_compact_markers_except_in_codepoint_mode() {
        let mut controls = Controls::default();

        assert_eq!(controls.label('\u{2068}').as_deref(), Some("↔"));
        assert_eq!(controls.label('\u{2069}').as_deref(), Some("↔"));

        controls.style = ControlStyle::Codepoint;
        assert_eq!(controls.label('\u{2068}').as_deref(), Some("<U+2068>"));
        assert_eq!(controls.label('\u{2069}').as_deref(), Some("<U+2069>"));
    }

    #[test]
    fn column_selection_and_long_line_slices_share_control_mapping() {
        let settings = Settings::default();
        let source = format!("a\0b\na\0b\n{}\0tail", "x".repeat(6000));
        let buffer = Buffer::from_text(&source, &settings);
        let context = Context::default();
        let font = FontId::monospace(14.0);
        let palette = Palette::new(Scheme::Dark);
        let mut doc = paint::new_doc();
        context
            .run_ui(RawInput::default(), |_| {
                doc.sync(
                    &buffer,
                    None,
                    &context,
                    &palette,
                    &font,
                    8.0,
                    18.0,
                    false,
                    600.0,
                    true,
                    Vec2::ZERO,
                    500.0,
                );
                let galley = doc.galley(0).unwrap();
                let x =
                    |column| paint::caret_rect(galley, doc.galley_column(0, column), 0.0).left();
                let regions = doc.column_regions(
                    &buffer,
                    &context,
                    &palette,
                    &font,
                    ColumnPoint {
                        line: 0,
                        row: 0,
                        x: x(1),
                    },
                    ColumnPoint {
                        line: 1,
                        row: 0,
                        x: x(2),
                    },
                );
                assert_eq!(
                    regions,
                    vec![
                        Region::sel(Pt::new(0, 1), Pt::new(0, 2)),
                        Region::sel(Pt::new(1, 1), Pt::new(1, 2))
                    ]
                );
                doc.sync(
                    &buffer,
                    None,
                    &context,
                    &palette,
                    &font,
                    8.0,
                    18.0,
                    false,
                    600.0,
                    true,
                    Vec2::new(5990.0 * 8.0, 0.0),
                    500.0,
                );
                assert!(doc.column_offset(2) > 0);
                assert_eq!(doc.buffer_column(2, doc.galley_column(2, 6001)), 6001);
                assert!(doc.galley(2).unwrap().job.text.contains("<NUL>tail"));
            })
            .drop_without_applying_deltas();
    }
}
