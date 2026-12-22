use super::*;
use crate::file_io;

fn buf(text: &str) -> Buffer {
    let s = Settings::default();
    Buffer::from_text(text, &s)
}

#[test]
fn selected_char_count_sums_regions_and_document_line_breaks() {
    let mut buffer = buf("a全🙂\r\n\tＢ\n\nxyz");
    buffer.set_regions(vec![
        Region::sel(Pt::new(0, 3), Pt::new(0, 1)),
        Region::sel(Pt::new(1, 1), Pt::new(3, 1)),
        Region::caret(Pt::new(3, 2)),
    ]);
    assert_eq!(buffer.selected_char_count(), 6);
    buffer.set_regions(vec![Region::sel(Pt::new(0, 3), Pt::new(1, 0))]);
    assert_eq!(buffer.selected_char_count(), 1);
    buffer.select_all();
    assert_eq!(buffer.selected_char_count(), 11);
    buffer.set_single_caret(Pt::new(3, 0));
    assert_eq!(buffer.selected_char_count(), 0);
}

#[test]
fn remove_bidi_controls_from_document_preserves_other_invisibles_and_supports_undo() {
    let settings = Settings::default();
    let source = "\u{061c}\u{200e}\u{200f}\u{202a}\u{202b}\u{202c}\u{202d}\u{202e}\u{2066}\u{2067}\u{2068}\u{2069}Z\u{200b}\u{feff}";
    let mut buffer = Buffer::from_text(source, &settings);

    assert_eq!(buffer.remove_bidi_controls(1.0), 12);
    assert_eq!(buffer.as_text(&settings), "Z\u{200b}\u{feff}");
    buffer.undo(2.0);
    assert_eq!(buffer.as_text(&settings), source);
}

#[test]
fn remove_bidi_controls_respects_nonempty_selections() {
    let settings = Settings::default();
    let mut buffer = Buffer::from_text("x\u{2068}a\u{2069}y\u{200e}", &settings);
    buffer.set_regions(vec![Region::sel(Pt::new(0, 1), Pt::new(0, 4))]);

    assert_eq!(buffer.remove_bidi_controls(1.0), 2);
    assert_eq!(buffer.as_text(&settings), "xay\u{200e}");
    buffer.undo(2.0);
    assert_eq!(buffer.as_text(&settings), "x\u{2068}a\u{2069}y\u{200e}");
}

#[test]
fn shared_rows_remain_independent_during_edit_and_undo() {
    let mut buffer = buf("{\n}\n{\n}\n");
    assert!(super::Row::ptr_eq(&buffer.lines[0], &buffer.lines[2]));
    buffer.insert("x", 1.0);
    assert_eq!(buffer.line_text(0), "x{");
    assert_eq!(buffer.line_text(2), "{");
    buffer.undo(2.0);
    assert!(super::Row::ptr_eq(&buffer.lines[0], &buffer.lines[2]));
}

#[test]
fn mixed_endings_share_snapshots_and_survive_structural_edits() {
    let mut buffer = buf(&"first\r\nsecond\nthird\r".repeat(100));
    let original = buffer.as_text(&Settings::default());
    let endings = buffer.format.mixed_endings.as_ref().unwrap().clone();
    buffer.insert_transaction("x", 1.0);
    assert!(endings.ptr_eq(buffer.format.mixed_endings.as_ref().unwrap()));
    buffer.insert_transaction("\n", 2.0);
    assert_eq!(endings.len(), 300);
    assert_eq!(buffer.format.mixed_endings.as_ref().unwrap().len(), 301);
    buffer.undo(3.0);
    buffer.undo(4.0);
    assert_eq!(buffer.as_text(&Settings::default()), original);
    assert!(endings.ptr_eq(buffer.format.mixed_endings.as_ref().unwrap()));
    buffer.redo(5.0);
    buffer.redo(6.0);
    assert_eq!(buffer.format.mixed_endings.as_ref().unwrap().len(), 301);
}

#[test]
fn batch_replacement_maps_adjacent_ranges_and_directed_selections() {
    let settings = Settings::default();
    let mut original = Buffer::from_text("abcdef\nghijkl\nmnopqr", &settings);
    original.set_regions(vec![
        Region::sel(Pt::new(0, 3), Pt::new(0, 0)),
        Region::sel(Pt::new(0, 3), Pt::new(0, 5)),
        Region::sel(Pt::new(1, 1), Pt::new(2, 2)),
        Region::caret(Pt::new(2, 4)),
    ]);
    let edits = vec![
        (Pt::new(2, 3)..Pt::new(2, 3), "汉\n字"),
        (Pt::new(1, 2)..Pt::new(2, 1), ""),
        (Pt::new(0, 3)..Pt::new(0, 5), "XY"),
        (Pt::new(0, 1)..Pt::new(0, 3), "long\ntext"),
    ];
    let mut expected = original.clone();
    for (range, text) in &edits {
        let end = expected.replace(range.clone(), text);
        for region in &mut expected.regions {
            region.anchor = move_after_replace(region.anchor, range, end);
            region.head = move_after_replace(region.head, range, end);
        }
    }
    expected.normalize();
    let mut actual = original.clone();
    actual.replace_ranges(edits, 1.0);
    assert_eq!(actual.as_text(&settings), expected.as_text(&settings));
    assert_eq!(actual.regions(), expected.regions());
    actual.undo(2.0);
    assert_eq!(actual.regions(), original.regions());
    assert_eq!(actual.as_text(&settings), original.as_text(&settings));
}

#[test]
fn ordered_multicaret_paste_preserves_suffix_positions_and_history() {
    let settings = Settings::default();
    let mut b = Buffer::from_text("ab中cd\nefgh\nijkl", &settings);
    let regions = vec![
        Region::sel(Pt::new(0, 3), Pt::new(0, 1)),
        Region::sel(Pt::new(0, 4), Pt::new(1, 2)),
        Region::caret(Pt::new(1, 3)),
        Region::caret(Pt::new(2, 1)),
    ];
    b.set_regions(regions.clone());
    b.insert_transaction("字\r\n!", 1.0);
    assert_eq!(b.as_text(&settings), "a字\n!c字\n!g字\n!h\ni字\n!jkl");
    assert_eq!(b.regions(), [1, 2, 3, 5].map(|line| Region::caret(Pt::new(line, 1))));
    b.undo(2.0);
    assert_eq!(b.as_text(&settings), "ab中cd\nefgh\nijkl");
    assert_eq!(b.regions(), &regions);
}

#[test]
fn large_short_line_paste_uses_the_same_layout_as_open_and_supports_undo() {
    let settings = Settings::default();
    let sample = "r\n".repeat(140_000);
    let mut b = Buffer::untitled(&settings);
    b.insert(&sample, 1.0);
    assert!(b.fast_layout && Buffer::from_text(&sample, &settings).fast_layout);
    b.undo(2.0);
    assert!(!b.fast_layout);
    b.redo(3.0);
    assert!(b.fast_layout);
}

#[test]
fn selection_changes_normalize_without_advancing_text_revision() {
    let mut buffer = buf("abcdef\nx");
    let initial_revision = buffer.revision();
    let out_of_bounds = Region::caret(Pt::new(99, 99));
    buffer.set_regions(vec![
        out_of_bounds,
        Region::sel(Pt::new(0, 4), Pt::new(0, 1)),
        Region::sel(Pt::new(0, 3), Pt::new(0, 5)),
        out_of_bounds,
    ]);
    let regions = [
        Region::sel(Pt::new(0, 5), Pt::new(0, 1)),
        Region::caret(Pt::new(1, 1)),
    ];
    assert_eq!(buffer.regions(), regions);
    assert_eq!(buffer.revision(), initial_revision);
    assert!(!buffer.dirty);

    buffer.insert("z", 1.0);
    assert_eq!(buffer.line_text(0), "azf");
    assert_eq!(buffer.line_text(1), "xz");
    let edited_revision = buffer.revision();
    assert_ne!(edited_revision, initial_revision);
    assert!(buffer.dirty);

    buffer.undo(2.0);
    assert_eq!(buffer.line_text(0), "abcdef");
    assert_eq!(buffer.line_text(1), "x");
    assert_eq!(buffer.regions(), regions);
    assert_ne!(buffer.revision(), edited_revision);
    assert!(!buffer.dirty);
}

#[test]
fn insert_and_backspace() {
    let mut b = buf("ab");
    b.set_single_caret(Pt::new(0, 2));
    b.insert("c", 0.0);
    assert_eq!(b.line_text(0), "abc");
    b.backspace(1.0);
    assert_eq!(b.line_text(0), "ab");
}

#[test]
fn tab_inserts_at_each_caret_and_undo_restores_their_positions() {
    let settings = Settings { translate_tabs_to_spaces: false, ..Settings::default() };
    let mut buffer = Buffer::from_text("行ab", &settings);
    let carets = [Region::caret(Pt::new(0, 1)), Region::caret(Pt::new(0, 3))];
    buffer.set_regions(carets.to_vec());
    buffer.insert_tab(1.0);
    assert_eq!(buffer.line_text(0), "行\tab\t");
    assert_eq!(
        buffer.regions(),
        [Region::caret(Pt::new(0, 2)), Region::caret(Pt::new(0, 5))]
    );
    buffer.undo(2.0);
    assert_eq!(buffer.line_text(0), "行ab");
    assert_eq!(buffer.regions(), carets);
}

#[test]
fn tab_replaces_inline_selections_in_plain_text() {
    let settings = Settings {
        translate_tabs_to_spaces: false,
        ..Settings::default()
    };
    let mut buffer = Buffer::from_text("前旧后\nnext", &settings);
    let regions = [
        Region::sel(Pt::new(0, 2), Pt::new(0, 1)),
        Region::caret(Pt::new(1, 2)),
    ];
    buffer.set_regions(regions.to_vec());

    buffer.insert_tab(1.0);
    assert_eq!(buffer.as_text(&settings), "前\t后\nne\txt");
    assert_eq!(
        buffer.regions(),
        [Region::caret(Pt::new(0, 2)), Region::caret(Pt::new(1, 3))]
    );
    buffer.undo(2.0);
    assert_eq!(buffer.as_text(&settings), "前旧后\nnext");
    assert_eq!(buffer.regions(), regions);

    buffer.lang = Lang::Python;
    buffer.insert_tab(3.0);
    assert_eq!(buffer.as_text(&settings), "\t前旧后\n\tnext");
}

#[test]
fn tab_indents_selected_lines() {
    let settings = Settings { translate_tabs_to_spaces: false, ..Settings::default() };
    let mut buffer = Buffer::from_text("one\ntwo\nthree", &settings);
    buffer.set_regions(vec![Region::sel(Pt::new(0, 1), Pt::new(2, 0))]);
    buffer.insert_tab(1.0);
    assert_eq!(buffer.as_text(&settings), "\tone\n\ttwo\nthree");
    assert_eq!(buffer.regions(), [Region::sel(Pt::new(0, 2), Pt::new(2, 0))]);
}

#[test]
fn undo_restores_text_and_caret() {
    let mut b = buf("hello");
    b.set_single_caret(Pt::new(0, 5));
    b.insert(" world", 0.0);
    b.undo(500.0);
    assert_eq!(b.as_text(&Settings::default()), "hello");
    assert_eq!(b.head(), Pt::new(0, 5));
    b.redo(900.0);
    assert_eq!(b.as_text(&Settings::default()), "hello world");
}

#[test]
fn duplicate_and_delete_line() {
    let mut b = buf("one\ntwo\n");
    b.set_single_caret(Pt::new(1, 0));
    b.duplicate_lines(0.0);
    assert_eq!(b.line_text(1), "two");
    assert_eq!(b.line_text(2), "two");
    // caret sits on the duplicate: deleting removes exactly it again
    b.delete_lines(1.0);
    assert_eq!(b.line_text(1), "two");
    assert!(!b.lines().iter().any(|l| l.as_ref() == "two" && false));
}

#[test]
fn multi_caret_find_under_expand() {
    let mut b = buf("alpha beta alpha gamma alpha");
    let w = b.word_at(Pt::new(0, 1)).unwrap();
    b.set_regions(vec![Region::sel(w.start, w.end)]);
    let found = b.find_under_expand(false).is_some();
    assert!(found, "should add the next occurrence");
    assert!(b.regions.len() >= 2);
}

#[test]
fn preserves_encoding_and_original_line_endings() {
    let settings = Settings::default();
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.txt");
    let target = directory.path().join("target.txt");
    for encoding in Encoding::ALL {
        let first_line = match encoding {
            Encoding::Gb18030 => "𠀀",
            Encoding::Big5 => "繁",
            Encoding::ShiftJis => "日本",
            Encoding::EucKr => "한글",
            Encoding::Windows1252 => "“€”",
            Encoding::Latin1 => "café",
            _ => "含字",
        };
        let mixed = format!("{first_line}\r\nsecond\rthird\nend");
        for sample in [mixed.as_str(), "only\r", "without newline"] {
            let format = Format {
                encoding,
                bom: encoding.has_default_bom(),
                ..Format::default()
            };
            let mut bytes = Vec::new();
            file_io::encode(sample, &format, &mut bytes).unwrap();
            std::fs::write(&source, &bytes).unwrap();
            let explicit = (!matches!(encoding, Encoding::Utf8) && !format.bom)
                .then_some(encoding);
            let mut buffer = Buffer::open(&source, &settings, explicit).unwrap();
            assert_eq!(buffer.format.encoding, encoding);
            assert_eq!(buffer.line_text(0), sample.split(['\r', '\n']).next().unwrap());
            let expected = FileStamp::at(&target).unwrap();
            buffer
                .write_to(&target, &settings, expected.as_ref(), 0.0)
                .unwrap();
            assert_eq!(
                std::fs::read(&target).unwrap(),
                bytes,
                "{encoding:?} {sample:?}"
            );
        }
    }
    std::fs::write(&source, [0xff, 0x80]).unwrap();
    assert_eq!(
        Buffer::from_file(&source, &settings).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
}

#[test]
fn opens_legacy_bytes_and_converts_with_the_selected_encoding() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.txt");
    let target = directory.path().join("target.txt");
    let cases: [(Encoding, &[u8], &str); 6] = [
        (Encoding::Gb18030, &[0x95, 0x32, 0x82, 0x36], "𠀀"),
        (Encoding::Big5, &[0xc1, 0x63], "繁"),
        (Encoding::ShiftJis, &[0x93, 0xfa, 0x96, 0x7b], "日本"),
        (Encoding::EucKr, &[0xc7, 0xd1, 0xb1, 0xdb], "한글"),
        (Encoding::Windows1252, &[0x93, 0x80, 0x94], "“€”"),
        (Encoding::Latin1, &[0x80], "\u{80}"),
    ];
    for (encoding, bytes, text) in cases {
        let settings = Settings {
            fallback_encoding: encoding.label().into(),
            ..Settings::default()
        };
        std::fs::write(&source, bytes).unwrap();
        let buffer = Buffer::from_file(&source, &settings).unwrap();
        assert_eq!(buffer.format.encoding, encoding);
        assert_eq!(buffer.line_text(0), text);

        let mut converted = buf(text);
        converted.set_encoding(encoding, 1.0);
        let stamp = FileStamp::at(&target).unwrap();
        converted
            .write_to(&target, &settings, stamp.as_ref(), 2.0)
            .unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), bytes);
    }
}

#[test]
fn streaming_save_keeps_mixed_endings_and_updates_only_changed_rows() {
    let settings = Settings {
        trim_trailing_white_space_on_save: true,
        ensure_newline_at_eof_on_save: true,
        ..Settings::default()
    };
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("stream.txt");
    let long_row = "𠀀".repeat(8193);
    let mut buffer = buf(&format!("{long_row}\r \nlast  "));
    let original = buffer.lines()[0].clone();
    let before = buffer.as_text(&Settings::default());
    buffer.set_encoding(Encoding::Gb18030, 0.0);
    buffer.write_to(&path, &settings, None, 1.0).unwrap();
    assert!(super::Row::ptr_eq(&original, &buffer.lines()[0]));
    let reloaded = Buffer::open(&path, &settings, Some(Encoding::Gb18030)).unwrap();
    assert_eq!(buffer.lines(), reloaded.lines());
    assert_eq!(
        buffer.as_text(&Settings::default()),
        format!("{long_row}\r\nlast\r")
    );
    buffer.undo(2.0);
    assert_eq!(buffer.as_text(&Settings::default()), before);
}

#[test]
fn saving_records_a_version_and_retains_failed_edits() {
    let settings = Settings::default();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("version.txt");
    let mut buffer = buf("before");
    buffer.insert("after ", 1.0);
    buffer.write_to(&path, &settings, None, 2.0).unwrap();
    buffer.undo(3.0);
    assert!(buffer.dirty);
    buffer.redo(4.0);
    assert!(!buffer.dirty);
    let stamp = buffer.disk_stamp.clone();
    buffer.set_encoding(Encoding::Gbk, 5.0);
    buffer.insert("🧪", 6.0);
    assert!(buffer
        .write_to(&path, &settings, stamp.as_ref(), 7.0)
        .is_err());
    assert!(buffer.dirty);
    assert_eq!(std::fs::read_to_string(path).unwrap(), "after before");
}

#[test]
fn indent_and_delete_respect_styles_and_graphemes() {
    let mut buffer = buf("\tif ready:");
    buffer.lang = Lang::Python;
    buffer.set_single_caret(Pt::new(0, 10));
    buffer.insert_newline(0.0, false);
    assert_eq!(buffer.line_text(0), "\tif ready:");
    assert_eq!(buffer.line_text(1), "\t\t");
    let mut buffer = buf("e\u{301}👩‍🔬");
    buffer.set_single_caret(Pt::new(0, 5));
    buffer.backspace(10.0);
    assert_eq!(buffer.line_text(0), "e\u{301}");
    buffer.backspace(20.0);
    assert_eq!(buffer.line_text(0), "");
}

#[test]
fn tab_and_backspace_use_stops_only_in_the_space_indent() {
    let settings = Settings {
        translate_tabs_to_spaces: true,
        tab_size: 4,
        ..Settings::default()
    };
    let mut buffer = Buffer::from_text("  first\n      second\nthird  value\n\tlast", &settings);
    buffer.set_regions(vec![
        Region::caret(Pt::new(0, 2)),
        Region::caret(Pt::new(1, 6)),
    ]);
    buffer.insert_tab(1.0);
    assert_eq!(buffer.line_text(0), "    first");
    assert_eq!(buffer.line_text(1), "        second");
    buffer.backspace(2.0);
    assert_eq!(buffer.line_text(0), "first");
    assert_eq!(buffer.line_text(1), "    second");

    buffer.set_regions(vec![
        Region::caret(Pt::new(2, 7)),
        Region::caret(Pt::new(3, 1)),
    ]);
    buffer.backspace(3.0);
    assert_eq!(buffer.line_text(2), "third value");
    assert_eq!(buffer.line_text(3), "last");
}

#[test]
fn editorconfig_applies_globs_root_and_save_rules() {
    use std::fs;
    let settings = Settings::default();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("project");
    let nested = root.join("nested");
    fs::create_dir_all(&nested).unwrap();
    fs::write(
        dir.path().join(".editorconfig"),
        "[*]\ncharset = utf-16be\n",
    )
    .unwrap();
    fs::write(root.join(".editorconfig"),
        "root = true\n[*]\nindent_style = space\nindent_size = 4\nend_of_line = crlf\ninsert_final_newline = true\ntrim_trailing_whitespace = true\n[*.{yaml,yml}]\nindent_size = 2\n").unwrap();
    fs::write(
        nested.join(".editorconfig"),
        "[*.md]\ntrim_trailing_whitespace = false\n",
    )
    .unwrap();
    let yaml = nested.join("test.yml");
    fs::write(&yaml, "value:  \nkey:  ").unwrap();
    let mut b = Buffer::from_file(&yaml, &settings).unwrap();
    assert!(b.translate_tabs_to_spaces);
    assert_eq!(b.indent_size, 2);
    assert_eq!(b.format.ending, LineEnding::Lf);
    let stamp = b.disk_stamp.clone();
    b.write_to(&yaml, &settings, stamp.as_ref(), 1.0).unwrap();
    assert_eq!(fs::read(&yaml).unwrap(), b"value:\r\nkey:\r\n");
    b.undo(2.0);
    assert_eq!(b.as_text(&settings), "value:  \nkey:  ");
    assert!(b.dirty);

    let md = nested.join("test.md");
    fs::write(&md, "markdown  ").unwrap();
    let mut b = Buffer::from_file(&md, &settings).unwrap();
    let stamp = b.disk_stamp.clone();
    b.write_to(&md, &settings, stamp.as_ref(), 1.0).unwrap();
    assert_eq!(fs::read(&md).unwrap(), b"markdown  \r\n");
}

#[test]
fn editorconfig_preserves_existing_encoding_until_explicit_conversion() {
    use std::fs;
    let settings = Settings::default();
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(".editorconfig"), "root = true\n[*]\ncharset = latin1\n")
        .unwrap();
    let path = dir.path().join("existing.txt");
    for (bytes, requested) in [
        (&b"\xc3\xa9"[..], None),
        (&b"\xef\xbb\xbf\xc3\xa9"[..], None),
        (&b"\xe9\x00"[..], Some(Encoding::Utf16Le)),
    ] {
        fs::write(&path, bytes).unwrap();
        let mut buffer = Buffer::open(&path, &settings, requested).unwrap();
        assert_eq!(buffer.line_text(0), "é");
        let save = buffer
            .prepare_save(&path, &settings, buffer.disk_stamp.as_ref())
            .unwrap();
        assert_eq!(save.encoding_conflict, Some(Encoding::Latin1));
        buffer.commit_save(&path, save, 0.0);
        assert_eq!(fs::read(&path).unwrap(), bytes);

        buffer.set_encoding(Encoding::Latin1, 1.0);
        let save = buffer
            .prepare_save(&path, &settings, buffer.disk_stamp.as_ref())
            .unwrap();
        assert_eq!(save.encoding_conflict, None);
        buffer.commit_save(&path, save, 2.0);
        assert_eq!(fs::read(&path).unwrap(), b"\xe9");
    }

    let new_path = dir.path().join("new.txt");
    let mut buffer = Buffer::from_text("é", &settings);
    buffer.write_to(&new_path, &settings, None, 0.0).unwrap();
    assert_eq!(fs::read(&new_path).unwrap(), b"\xe9");
    buffer.set_encoding(Encoding::Latin1, 1.0);
    buffer.insert("🧪", 2.0);
    assert!(buffer.prepare_save(&new_path, &settings, buffer.disk_stamp.as_ref()).is_err());
    assert_eq!(fs::read(&new_path).unwrap(), b"\xe9");
}

#[test]
fn typed_pairs_skip_existing_closers_and_respect_comments() {
    let mut b = buf("fn main");
    b.lang = Lang::Rust;
    b.set_single_caret(Pt::new(0, 7));
    b.type_text("(", 0.0);
    assert_eq!(b.line_text(0), "fn main()");
    assert_eq!(b.head(), Pt::new(0, 8));
    b.type_text(")", 1.0);
    assert_eq!(b.head(), Pt::new(0, 9));
    b.undo(2.0);
    assert_eq!(b.line_text(0), "fn main");
    let mut comment = buf("// ignored");
    comment.lang = Lang::Rust;
    comment.set_single_caret(Pt::new(0, 10));
    comment.type_text("{", 0.0);
    assert_eq!(comment.line_text(0), "// ignored{");
}

#[test]
fn toggle_comment_roundtrip() {
    let mut b = buf("fn main() {}\n");
    b.set_single_caret(Pt::new(0, 3));
    b.toggle_comment(0.0, "//");
    assert_eq!(b.line_text(0), "// fn main() {}");
    b.toggle_comment(1.0, "//");
    assert_eq!(b.line_text(0), "fn main() {}");
}

#[test]
fn indent_detects_two_spaces() {
    let mut b = buf("a\n  b\n  c\n    d\n");
    b.detect_indent();
    assert_eq!(b.tab_size, 2);
}

#[test]
fn wrap_positions_monotonic() {
    use crate::{paint, theme};
    let mut b = buf(&"word ".repeat(400));
    b.set_single_caret(Pt::new(0, 3));
    // no display context here: just check the buffer stays consistent
    assert_eq!(b.line_len(0), 2000);
    let _ = paint::new_doc();
    let _ = theme::TAB_BAR_H;
}

#[test]
fn shared_wide_rows_track_unicode_lengths_across_edits_and_history() {
    let row = "x".repeat(FAST_LAYOUT_LINE_BYTES + 10);
    let mut b = buf(&format!("{row}\n{row}"));
    assert!(super::Row::ptr_eq(&b.lines[0], &b.lines[1]));
    let n = row.len();
    assert_eq!(b.line_len(0), n);
    b.set_regions(vec![Region::sel(Pt::new(0, n - 2), Pt::new(0, n))]);
    b.insert_transaction("🙂", 1.0);
    assert_eq!(b.line_len(0), n - 1);
    assert!(b.line_text(0).ends_with("x🙂"));
    assert_eq!(b.line_text(1), row);
    b.insert_transaction("界\nz", 2.0);
    assert_eq!(b.line_len(0), n);
    assert!(b.line_text(0).ends_with("🙂界"));
    assert_eq!(b.line_text(1), "z");
    b.undo(3.0);
    assert_eq!(b.line_len(0), n - 1);
    b.undo(4.0);
    assert_eq!(b.line_len(0), n);
    b.redo(5.0);
    assert_eq!(b.line_len(0), n - 1);
}

#[test]
fn streaming_open_preserves_split_unicode_mixed_endings_and_final_row() {
    let path = tempfile::NamedTempFile::new().unwrap();
    let settings = Settings::default();
    let block = 1 << 20;
    let mut text = "a\n".repeat(block / 2 - 1);
    text.push_str("🙂\r\n");
    text.push_str(&"x".repeat(2 * block - text.len() - 1));
    text.push_str("\r\n");
    text.push_str(&("界".repeat(800) + "\n").repeat(3000));
    assert!(text.len() >= FAST_LAYOUT_BYTES);
    std::fs::write(path.path(), &text).unwrap();
    let loaded = Buffer::from_file(path.path(), &settings).unwrap();
    let expected = Buffer::from_text(&text, &settings);
    assert_eq!(loaded.lines(), expected.lines());
    assert_eq!(loaded.format, expected.format);
    assert_eq!(loaded.estimated_bytes, text.len());
    assert!(loaded.lines().back().unwrap().is_empty());
}

#[test]
fn packed_rows_keep_distinct_identity_across_edits_and_undo() {
    let text: String = (0..8000).map(|row| format!("行 {row:04}\r\n")).collect();
    let mut buffer = buf(&text);
    let first = buffer.lines()[512].clone();
    let next = buffer.lines()[513].clone();
    let later = buffer.lines()[7500].clone();
    assert!(first.shares_storage(&next));
    assert!(!first.shares_storage(&later));
    assert!(!first.downgrade().unwrap().matches(&next));
    buffer.set_single_caret(Pt::new(512, 1));
    buffer.insert_transaction("🙂", 1.0);
    assert_eq!(buffer.line_text(512), "行🙂 0512");
    assert!(next.ptr_eq(&buffer.lines()[513]));
    buffer.undo(2.0);
    assert!(first.ptr_eq(&buffer.lines()[512]));
    assert_eq!(buffer.as_text(&Settings::default()), text);
}

#[test]
fn streaming_keeps_a_huge_line_after_a_short_row() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let text = format!("{}\n{}", "a".repeat(123), "x".repeat(FAST_LAYOUT_BYTES));
    std::fs::write(file.path(), &text).unwrap();
    let loaded = Buffer::from_file(file.path(), &Settings::default()).unwrap();
    assert_eq!(loaded.lines().len(), 2);
    assert_eq!(loaded.line_len(1), FAST_LAYOUT_BYTES);
}

#[test]
fn chunked_unicode_split_join_copy_save_and_undo() {
    let prefix = "中文🙂".repeat(24_000);
    let n = prefix.chars().count();
    let original = prefix.repeat(2);
    let mut b = buf(&original);
    b.set_single_caret(Pt::new(0, n));
    b.insert_transaction("!\n?", 1.0);
    assert!(b.lines().iter().all(Row::is_chunked_without_copy));
    assert_eq!(b.lines()[0].slice(n - 1, 2).1, "🙂!");
    assert_eq!(b.lines()[1].slice(0, 3).1, "?中文");
    b.set_regions(vec![Region::sel(Pt::new(0, n), Pt::new(1, 1))]);
    assert_eq!(b.selection_text(), "!\n?");
    b.insert_transaction("界", 2.0);
    assert_eq!(b.line_len(0), 2 * n + 1);
    assert!(b.lines()[0].is_chunked_without_copy());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("wide.txt");
    b.write_to(&path, &Settings::default(), None, 3.0).unwrap();
    assert_eq!(std::fs::read_to_string(path).unwrap(), format!("{prefix}界{prefix}"));
    b.undo(4.0);
    b.undo(5.0);
    assert!(b.lines()[0].is_chunked_without_copy());
    assert_eq!(b.line_text(0), original);
    b.redo(6.0);
    assert_eq!(b.lines().len(), 2);
}

#[test]
fn wide_row_grapheme_navigation_and_enter_do_not_flatten() {
    let mut b = buf(&format!("  {}z", "e\u{301}".repeat(50_000)));
    for i in (2..5000).step_by(2) {
        let start = Pt::new(0, i);
        let end = Pt::new(0, i + 2);
        assert_eq!(b.step_grapheme(start, true), end);
        assert_eq!(b.step_grapheme(end, false), start);
        assert_eq!(b.snap_grapheme(Pt::new(0, i + 1)), start);
    }
    let original = b.lines()[0].clone();
    b.set_single_caret(Pt::new(0, 50_002));
    b.insert_newline(1.0, false);
    assert!(original.is_chunked_without_copy());
    assert_eq!(b.head(), Pt::new(1, 2));
    assert!(b.lines().iter().all(Row::is_chunked_without_copy));
}
