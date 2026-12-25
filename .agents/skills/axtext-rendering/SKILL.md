---
name: axtext-rendering
description: Change or verify axtext visual behavior, including editor and panel layout, palettes, syntax colors, font fallback, soft wrapping, and desktop screenshots.
---

# axtext rendering

## Locate the change

- Use `src/view.rs` for panel composition and `src/view/editor.rs` for editor
  painting. Shared metrics and palette values live in `theme.rs`, and settings
  defaults live in `prefs.rs`. Font setup is in `src/ui/fonts.rs`. The first
  measurement pass starts in `src/ui.rs`.
- `src/paint.rs` owns the per-line galley cache and the mapping between
  buffer positions and visual rows. When a change affects geometry, verify
  cache invalidation, pointer hit testing, and caret and selection placement on
  wrapped lines. Measure fonts inside an active egui pass.
- Reuse row layouts by row identity and layout settings. A change to a
  multiline string or comment can change colors on later rows whose text
  stayed the same. Invalidate their styled layouts while retaining unchanged
  wrap heights. The `file_grammar_colors_the_editor_and_can_be_turned_off_per_tab`
  test checks the color change on the following line.
- Use the sorted selection and search ranges to locate only entries that
  intersect visible lines. Include ranges that start above the viewport.
  Run `interaction_performance_samples` in release mode to measure rendering
  after Find All and to compare wrapped edits and long console output.
- Lay out IME preedit with the styled line in `src/paint/preedit.rs` so it
  reserves space and participates in wrapping. An overlay at the caret covers
  adjacent glyphs. The `ime_preedit_reserves_visual_space_without_editing_the_document`
  component test checks layout, hit mapping, Tab, and the commit undo boundary.
- Place panel toggles in the status bar using the shared widget in
  `src/view/widgets/status_bar.rs`. In the right-to-left status group, add the
  console button first so document indicators stay to its left. Dispatch its
  toggle after drawing the editor so the new console input does not process the
  same pointer release as an outside click. The
  `console_button_runs_commands_in_the_active_pane` component test verifies
  focus on open, closing with the same button, and opening with the minimap hidden.
- Keep the console divider in its own strip between the editor scrollbar
  and the console. The pointer handlers route clicks using the editor and
  console rectangles, so the divider must sit outside both. The
  `console_divider_resizes_both_panes_without_selecting_text` test checks
  that resizing preserves the selection and leaves the other split pane in place.
- In `src/view/console.rs`, clip scrollback to the area between the header and
  input. Set the scroll area's minimum height to zero so small panes retain
  that bound. Keep bottom-following enabled and disable animation for explicit
  page and latest-output jumps. Wheel and trackpad scrolling keep egui's own
  behavior. The console scroll component test checks that arrivals preserve the
  viewing position while reading earlier output.
- Measure the console input's wrapped galley before positioning the scrollback.
  Use the same width and margins to render the input. Keep the single-line
  text widget for clipboard normalization and give its wrapped rows their own
  scroll area. Egui still paints the placeholder on the first paste into an
  empty field, so reveal the last row on the next pass. The
  `console_wraps_long_commands_and_scrolls_to_the_caret` test verifies this and
  checks that recalled commands keep the caret in view.
- Keep console output highlighting in the selectable transcript's LayoutJob.
  Mark commands, localized help spans, and completions when adding them to
  the transcript so rendering does not interpret document text as commands.
  Invalidate the cached highlighting when the transcript, plugin registry,
  or palette changes. Verify theme colors and copying with the console
  component tests.
- Draw editor diagnostic underlines from `Doc::range_rects_on_line` so a
  range follows wrapping without changing glyph colors or caret geometry.
  For an empty range, draw a glyph-width marker at the mapped caret position.
  The `pdb_check_underlines_invalid_fields_and_expires_after_an_edit` test
  checks separated fields, wrapping, and expiry after editing.
- For a bundled standalone TextMate grammar, use `fileTypes` to associate
  extensions. For multiline rules, carry the tokenization state across lines
  in `src/grammars.rs` tests so the closing delimiter and the following line
  are both checked.
- For stacked palette rows, set left alignment on each text atom. Setting
  the container's alignment alone leaves shorter lines centered in their
  cells. Include both lines, their gap, and the row padding in the height
  used for virtual scrolling and keyboard paging. The
  `palette_stacked_details_fit_and_share_the_result_hit_area` test checks
  truncation, shared left edges, and clicks on the description.
- Use `add_input` in `src/view/settings.rs` for settings fields. A numeric
  `DragValue` switches from a button to a text field while editing, so the
  scoped style supplies both widget border strokes and the text focus stroke.
  Verify settings categories in both sidebar and dropdown layouts. Keep the
  selected category in the shared form state so resizing preserves it.
- Center tab-bar icons in their full-height layout slots. A smaller control
  added to the horizontal layout can sit low beside a full-height tab. The
  [new-tab button](../../../src/view/widgets/tab_bar.rs) paints its icon and
  hover treatment inside the slot while keeping the entire slot clickable.
  Check the alignment in a desktop frame and test clicks in the padding and
  keyboard activation in [the widget tests](../../../src/view/widgets/tests.rs).

## Update rendering dependencies

- Keep `eframe`, `egui`, `egui_extras`, and `epaint` on the same minor
  release. Run `cargo tree --locked --target all -i egui` to verify a single
  version. Use `cargo test --locked view::widgets` for the built-in tab bar,
  command palette, and status item interaction tests.
- With default features disabled, enable `std` on the direct `skrifa`
  dependency. A different `skrifa` version in egui's dependency tree cannot
  supply the required `std` or `libm` feature.

## Verify a desktop frame

Build and test using the commands in the root `AGENTS.md`. Use the binary's
`--screenshot <output.png> [file]` mode in a graphical desktop session when the
change affects rendering. For a reproducible capture, use a temporary working
directory, an explicit sample file, and a PNG path under the
[selected temporary directory](../../references/local-build.md).

The process exits with an error if the captured frame is missing or looks
blank. Open the resulting PNG and inspect the affected area. Account for the
display scale when comparing egui logical sizes with PNG pixel positions. For
text rendering changes, use sample text that exercises the affected script,
wrapping, and selection behavior.

To verify release font discovery, launch the packaged executable from a
temporary working directory with an empty user configuration directory. This
exercises the installed resource path listed in the [font guide](../../../fonts/README.md).
Use archaic Roman numerals and both precomposed and combining musical glyphs
when checking symbol fallback. The bundled music face can resolve a missing
clef yet draw it across adjacent rows at full size. Check that the scaled clef
fits the editor row and that the combining note shapes like its precomposed
equivalent in `music_fallback_keeps_clefs_in_the_row_and_shapes_combining_notes`.
Allow enough time for 60 rendered frames. A macOS capture took about 50 seconds
and saved a valid PNG after a frame warning. Check the exit status and open the
PNG before treating the warning as a rendering failure.
