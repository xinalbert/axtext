---
name: axtext-starlark
description: Write, migrate, or debug axtext Starlark plugins, including console commands, localized help, arguments, text edits, and editor diagnostics.
---

# axtext Starlark plugins

Start with [Writing plugins](../../../docs/editor.md#writing-plugins) for the
supported editor API, runnable snippets, and execution limits. Follow
[local build paths](../../references/local-build.md) before building, testing,
or creating scratch files.

## Write and register a command

- Put a user plugin in a UTF-8 `.star` file in the folder shown by **Plugins →
  Open Plugins Folder**. Start the filename with a lowercase ASCII letter
  and use lowercase ASCII letters, digits, and hyphens. For a repository
  example, use [`examples/plugins/`](../../../examples/plugins/). For a
  bundled command, use the matching script under [`src/ui/console/`](../../../src/ui/console/)
  and register its name, title, and help in `BUNDLED_COMMANDS` in
  [`plugin.rs`](../../../src/ui/console/plugin.rs). Follow the existing Fluent
  entries for bundled titles and descriptions under [`locales/`](../../../locales/).
- Use short, descriptive command names without the `cmd-` prefix. Public
  functions take no parameters and become commands. Prefix helpers with `_`.
  Use the short name when available and `file.command` for collisions with
  another plugin or a built-in command. For example, `fasta.fasta_stats` runs
  the user example alongside the bundled `fasta_stats`.
- Start the command body with a docstring that describes what it reads,
  changes, or reports. Use `Title:` for a readable search title and
  `@locale zh-CN` for a Simplified Chinese title and description. Keep the
  default text first so other interface languages have a fallback. For
  parameterized commands, end the docstring with `Usage:` and runnable
  `Example:` lines containing arguments only. Keep these lines shared across
  locales. Document defaults and validate argument count and values from
  `args()`. A leading `<argument>` opens the console for argument entry from
  plugin search. A leading `[argument]` lets the command run with defaults.
  See `word_freq` in [text-stats.star](../../../examples/plugins/text-stats.star)
  for a complete example.
- Use the Python-like Starlark syntax and the exposed editor functions.
  Keep helpers in the same file. Check the host API before using a Python
  library or assuming a Python string method exists. For long inputs, favor
  host operations such as `translate()` for character maps and bound report
  previews before calling `print()`. Preserve Unicode in displayed previews,
  since `repr()` can escape characters such as `é`.

## Edit and mark the active document

- Define what the command does for zero, one, and multiple selections. For
  a single-selection edit, use `selection(single = True)` and handle the empty
  result. The default `selection()` joins ranges with LF, and
  `replace_selection()` applies the same value to each range. For an example
  that also supports older versions without `single`, see
  [name-tools.star](../../../examples/plugins/name-tools.star), which requires
  nonempty text without a newline for its one-line naming commands.
- Use 1-based `(line, column)` positions. Columns count Unicode code points,
  and ranges use an exclusive end. Compute distinct, non-overlapping edits
  from one snapshot and apply them with `replace_ranges()`. A successful
  command's edits form one undo step. Use `run()` for supported editor
  actions listed in the [editor guide](../../../docs/editor.md#writing-plugins).
- For a format check, start with `clear_diagnostic_marks()` so a clean run
  removes previous diagnostic marks. Use `diagnostic()` with a line and
  optional columns to link the console report and underline the affected
  location. Use `set_highlights()` for temporary background ranges. When a
  command also changes the text, compute and emit marks after the final edit.
  The host shows the localized `clear-marks` hint after a run that adds marks.
  For existing format-specific cases, see [Bundled format plugins](references/bundled-formats.md).

## Verify in axtext

1. Use **Plugins → Reload Plugins**. Open plugin search with **⌘P** or
   **Ctrl+P**, and find the command by name and by its localized description.
2. In the console, try `help <command>` and Tab completion. Run each help
   example and try missing and invalid arguments. For an edit, undo once and
   confirm the original text returns. For a format check, open a linked
   diagnostic, run `clear-marks`, and confirm the report remains available.
   Exercise relevant selection, Unicode, and read-only cases.
3. Run `cargo test --locked example_plugins_` when changing the examples or
   `cargo test --locked bundled_` for bundled commands. For registry or host
   changes, use the relevant tests in
   [component_tests.rs](../../../src/ui/component_tests.rs) as well.

## Change the plugin host

- Read the first string from the function AST so comment markers inside it
  stay in help. Share the compiled metadata and alias registry across console
  execution, help, completion, and plugin search. Keep search results bound
  to qualified `Cmd::RunPlugin` IDs. The tests
  `plugin_aliases_keep_reserved_commands_and_report_ambiguous_names`,
  `plugins_menu_lists_management_actions_and_opens_search`, and
  `plugin_palette_searches_descriptions_and_runs_registered_commands` cover
  those entry points and localization.
- Share frozen bundled commands across windows. Read user plugins on the
  worker and reuse compile results only for the same path and contents. File
  size and modification time can match after an edit. Publish one registry
  after the most recent refresh. The test
  `reopening_console_publishes_the_latest_plugin_registry` covers those cases.
- For native scanners returning diagnostic fields, use nested tuples when
  needed. Starlark 0.14.3 implements `AllocValue` for Rust tuples of up to
  three elements. `viewer.rs` pairs a span with its message argument.
- Apply changes to a buffer draft, reject edits for read-only tabs, and
  publish buffer changes, reports, and marks after a successful run. Apply
  each batch via `Buffer::replace_ranges` in descending order. Keep the
  localized `clear-marks` hint in the host. Use `Doc::range_rects_on_line`
  for selection-independent backgrounds. Validate marks against the final
  draft revision and keep them tied to the committed document version.
  Check that version again when opening a diagnostic location.
  `plugin_highlights_follow_document_versions`,
  `plugin_diagnostic_links_follow_the_original_tab_and_expire_after_edit`,
  and `bundled_reports_work_in_read_only_documents` cover these paths.
