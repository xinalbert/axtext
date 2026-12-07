//! Display-only expansion of invisible controls. Buffer columns stay unchanged.

use crate::prefs::{ControlStyle, Settings};
use egui::Color32;
use std::borrow::Cow;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Controls {
    pub enabled: bool,
    pub style: ControlStyle,
    pub color: Option<Color32>,
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            enabled: true,
            style: ControlStyle::Name,
            color: None,
        }
    }
}

impl From<&Settings> for Controls {
    fn from(settings: &Settings) -> Self {
        Self {
            enabled: settings.show_control_characters,
            style: settings.control_character_style,
            color: settings
                .control_character_color
                .as_deref()
                .and_then(|value| Color32::from_hex(value).ok()),
        }
    }
}

impl Controls {
    pub fn label(self, ch: char) -> Option<Cow<'static, str>> {
        if !self.enabled {
            return None;
        }
        let name = match ch {
            '\0' => "NUL",
            '\u{1}' => "SOH",
            '\u{2}' => "STX",
            '\u{3}' => "ETX",
            '\u{4}' => "EOT",
            '\u{5}' => "ENQ",
            '\u{6}' => "ACK",
            '\u{7}' => "BEL",
            '\u{8}' => "BS",
            '\u{b}' => "VT",
            '\u{c}' => "FF",
            '\u{e}' => "SO",
            '\u{f}' => "SI",
            '\u{10}' => "DLE",
            '\u{11}' => "DC1",
            '\u{12}' => "DC2",
            '\u{13}' => "DC3",
            '\u{14}' => "DC4",
            '\u{15}' => "NAK",
            '\u{16}' => "SYN",
            '\u{17}' => "ETB",
            '\u{18}' => "CAN",
            '\u{19}' => "EM",
            '\u{1a}' => "SUB",
            '\u{1b}' => "ESC",
            '\u{1c}' => "FS",
            '\u{1d}' => "GS",
            '\u{1e}' => "RS",
            '\u{1f}' => "US",
            '\u{7f}' => "DEL",
            '\u{85}' => "NEL",
            '\u{ad}' => "SHY",
            '\u{61c}' => "ALM",
            '\u{200b}' => "ZWSP",
            '\u{200e}' => "LRM",
            '\u{200f}' => "RLM",
            '\u{2028}' => "LS",
            '\u{2029}' => "PS",
            '\u{202a}' => "LRE",
            '\u{202b}' => "RLE",
            '\u{202c}' => "PDF",
            '\u{202d}' => "LRO",
            '\u{202e}' => "RLO",
            '\u{2060}' => "WJ",
            '\u{2066}' => "LRI",
            '\u{2067}' => "RLI",
            '\u{2068}' => "FSI",
            '\u{2069}' => "PDI",
            '\u{feff}' => "BOM",
            '\u{80}'..='\u{9f}' => "",
            _ => return None,
        };
        // Joiners, variation selectors and combining marks remain untouched.
        Some(Cow::Owned(
            if self.style == ControlStyle::Codepoint || name.is_empty() {
                format!("<U+{:04X}>", ch as u32)
            } else {
                format!("<{name}>")
            },
        ))
    }
}

pub(super) fn columns(text: &str, tab_size: usize, controls: Controls) -> Option<Vec<usize>> {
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
                    controls.label(ch).map_or(1, |label| label.len())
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
        let source = "a\0b\t\u{200b}\u{202e}Z\r\n👨‍👩‍👧‍👦e\u{301}\u{feff}\n";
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
                    .contains("a<NUL>b    <ZWSP><RLO>Z"));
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
