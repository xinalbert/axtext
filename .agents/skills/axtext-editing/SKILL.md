---
name: axtext-editing
description: Implement or debug axtext editing behavior, including multi-caret edits, selections, undo, find and replace, shortcuts, focus, and IME input.
---

# axtext editing

## Trace the input path

- Start in `src/ui/input.rs` for event order and focus, `src/ui/keys.rs` for
  shortcuts, and `src/ui/selection.rs` for pointer gestures.
  Follow `Cmd` or `Intent` in `src/cmd.rs` to the dispatch in
  `src/commands.rs`. Keep find, replace, palette and prompt fields able to
  consume their own text and navigation input.
- For changes that can switch tabs or focus within one frame, see the
  [input order regression](references/input-order.md).
- Set the text mouse pointer from each editor pane's hover response and
  limit it to the painted text body. Keep the inactive pane hover-only so
  selecting a pane continues to follow the existing input order. Use the
  default pointer over the native window-drag zones in `src/view/tabs.rs`.
  The `pointer_style_follows_the_editor_region_and_clears_on_exit` test checks
  the text body, gutter, splitter, title, and window exit and re-entry.
- Keep document changes in `src/buffer.rs`. Reuse buffer operations so
  editing from a shortcut and editing from a command share the same behavior.
  For IME work, check where composing text is displayed and where committed
  text enters the normal edit path.
- Use `edit_command_name` in `src/ui/console.rs` for editor command names in
  console help and completion. Add supported recipe steps to `PLUGIN_COMMANDS`
  so console input and recipes use the same names, including the old `cmd-`
  spelling. Keep undo and redo available from the console itself.
  Shortcut settings still use the `Cmd::describe()` IDs. Starlark plugins
  use `.star` and share the command registry between plugin search and the console.
  Run editor operations on a buffer draft, reject writes for read-only tabs,
  and commit through Buffer only after the entire script succeeds. Resolve
  aliases through the same registry in execution, help, and completion.
  Expose reports through `print(message)` and publish buffered output only
  after a successful run. Bound report rows and preview lengths before
  printing. Starlark `repr()` can escape non-ASCII characters such as `é`.
  Keep report previews in the original Unicode for display, as checked by
  `bundled_reports_work_in_read_only_documents`.
  Commit plugin highlights only after a successful script. Validate their
  positions against the draft revision and keep the committed ranges with the
  tab's document version. Use `Doc::range_rects_on_line` for selection-independent
  backgrounds. `plugin_highlights_follow_document_versions` checks the console
  entry point, rendered ranges, and expiry after an edit or replacement.
  The console adds one localized `clear-marks` hint after a successful plugin
  run that adds editor marks. Keep the hint in the host so each plugin can use
  the same command. The highlight test also verifies that clearing removes
  both types of marks from the active tab while preserving the report.
  Validate Starlark positions against the draft using 1-based Unicode code point
  columns. Apply each batch through `Buffer::replace_ranges` in descending order.
  Link diagnostics from the final draft revision to the committed tab's document
  version. Check the version again before jumping. The
  `plugin_diagnostic_links_follow_the_original_tab_and_expire_after_edit` test
  exercises clicks from a different tab and stale locations.
  Run `cargo test --locked example_plugins_` when changing the
  [example plugins](../../../docs/editor.md#example-plugins). For a plugin that
  must support versions with `selection()` but without the `single` argument,
  require a nonempty selection without a newline before replacing a name on
  one line. The default selection reader inserts a newline between ranges.
  The naming plugin test checks that both multiple ranges and multiline text
  leave the document intact.
- Keep plain TSV and Markdown table plugins in `src/ui/console/table.star`.
  Report mismatched TSV rows with a located `diagnostic` so the console
  links, editor underlines, and `clear-marks` work together.
  Before replacing a selection with the result of a table transform, read it
  with `selection(single = True)`. The default reader joins separate ranges
  and `replace_selection` sends the same replacement to each range. The
  `bundled_markdown_table_replaces_only_one_selection` test checks the guard
  and verifies single-selection replacement and undo.
- Keep bundled FASTA and FASTQ logic in `src/ui/console/sequence.star`.
  Use `translate` for per-character maps over long sequences. An interpreted
  loop reached the execution limit on a 300,000-character sequence. The
  `bundled_fasta_edits_keep_whole_records_and_undo_once` test covers that
  input as well as the argument prompt, line endings, and undo. In FASTQ, consume
  quality by sequence length so a quality line beginning with `@` or `+`
  stays in the current record. Run `cargo test --locked bundled_` when
  changing the bundled sequence commands.
- Keep the read-only simulation checks in
  [simulation.star](../../../src/ui/console/simulation.star). GROMACS can
  emit MDP assignments with empty values and accept embedded equals signs in
  values such as preprocessor definitions. Check both cases alongside
  malformed input in `bundled_simulation_checks_report_line_numbers_and_preserve_documents`.
  This test verifies marks and their removal for all eight check commands.
  A Packmol structure with an omitted `number` can have zero errors and still
  get a warning underline at the structure declaration.
  Split AMBER ASCII coordinate and velocity records into 12-character
  fields. Full-width negative fields can touch, and odd atom counts leave
  three values on the last row of each block. Preserve the blank title and
  optional replica temperature when checking restart headers. For GROMACS
  topology input, accept include-only ITPs and keep missing local TOP system
  sections advisory when an include can supply them. The same simulation test
  checks contiguous negative fields and preprocessor blocks.
  For PDB residue checks, retain the insertion code in `MODRES` matching and
  split peptide segments at `TER` even when the chain ID repeats. Keep terminal
  template guidance informational when the coordinate file lacks chemistry or
  force-field context. The `bundled_pdb_check_reports_residue_templates_and_chain_termini`
  test covers these boundaries and water after the polymer. Packmol can write
  small molecules as `ATOM` records. Require `N`, `CA`, and `C` before
  reporting an unrecognized `ATOM` name as peptide-like.
- Parse Vim-style line commands in `src/ui/console/ex.rs` and share the command
  names and range prefix with help and completion. Convert inclusive line
  addresses to buffer bounds once, excluding the empty row after a final
  separator. Route edits through `Cmd` and check undo and mixed line endings
  in `console_line_commands_share_ranges_help_and_completion`. Keep save and
  close on the existing file paths. Give each console command a `:help` topic with
  usage and a runnable example. Plugin help derives its command and ordered
  steps from the compiled definition. Read the description from the AST's
  first string statement so comment markers inside it stay in the help text.
  End parameterized plugin docstrings with `Usage:` and one or more
  `Example:` lines that omit the command name. Help displays examples in
  source order and first shows the bare command when arguments are optional.
  The compiled metadata drives help, Tab completion, plugin search and argument
  prompts for bundled and user plugins. Resolve `@locale` titles and
  descriptions against the current interface language, with the opening
  docstring text as the fallback. Keep the usage and examples shared across
  languages at the end of the docstring. Keep search results bound to the
  qualified `Cmd::RunPlugin` ID and use short names for console input. The
  shared menu in `src/menu.rs` exposes search, the plugin folder, and reload.
  The `plugins_menu_lists_management_actions_and_opens_search` test checks
  these entries and runs a result. The
  `plugin_palette_searches_descriptions_and_runs_registered_commands` test
  checks English and Chinese search, fallback, localized help, and the
  argument prompt. Keep public functions
  parameterless and validate the whitespace-separated values from `args()` in
  the script.
- Route plain Tab in the console to completion and cancel egui focus
  traversal in the key handler, including before the field's focus filter
  takes effect. In component tests, send both press and release with
  `tap_tab` so egui treats the next press as a new keystroke.
- The console's input and read-only output both own keyboard focus through
  egui. Route the pane press before clipboard events so a paste in the same
  frame reaches the command field. Restore input focus after a plain click
  and preserve output focus while a text selection can be copied.

## Preserve buffer invariants

- `Pt.col` counts Rust `char` values. Translate to a UTF-8 byte index at the
  string-slicing boundary. `Region` retains anchor/head direction, and
  `Region::range()` returns the ordered bounds.
- Reuse the buffer's normalization and back-to-front edit pattern for multiple
  selections. Check the resulting text and where the carets land, especially
  across line breaks.
- Reuse the buffer's edit transaction methods. `begin_edit` updates the
  revision used by the wrap cache and controls undo grouping.
- In Plain Text, Tab replaces selections within a line at the selection's
  start. Cross-line selections and selections in code editing modes use line
  indentation. Cover both paths in `tab_replaces_inline_selections_in_plain_text`
  and `tab_indents_selected_lines`.

## Verify

```sh
cargo test --locked buffer::tests
```

For changes to event routing, verify typing in the editor and the affected
field in a desktop session. For IME changes, exercise composition, commit and
undo with the relevant input method.

For palette navigation, narrow the results and clear the query before checking
the arrow keys. The floating area can retain the height of the short list and
clip the selected row. Keep the scroll area's minimum scrolled height aligned
with the height used for keyboard navigation, and verify that the highlight is
within the clip rectangle in the [component test](../../../src/ui/component_tests.rs).

For menu toggles, keep labels and state shared in `src/menu.rs`. The AppKit
checkmark uses `NSMenuItem::setState`, which needs the `objc2-app-kit` `NSCell`
feature. Verify that the native menu reads the focused editor's state and that
clicking the in-window item updates its checkmark.
