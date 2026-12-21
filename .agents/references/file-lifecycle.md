# File lifecycle

- Use [`ui/files.rs`](../../src/ui/files.rs) for open, save, reload, and close
  coordination. Make document replacements through `Tab::replace_buffer` in
  [`ui/tab.rs`](../../src/ui/tab.rs) so they advance the document generation
  and reset tab-owned caches.
- Keep the originating document and any relevant backing-file identity with
  deferred work. `Tab::document_version` combines tab ID, document generation,
  and text revision. A Save As dialog or reload may outlive the document state
  that started it. Validate that state when consuming the result.
- Keep path, file format, and saved-state updates behind `Buffer::commit_save`
  in [`buffer/persistence.rs`](../../src/buffer/persistence.rs). Apply them after
  the write succeeds. A successful Save As can change the backing file without
  editing the text, so `commit_saved_tab` also cancels pending loads for that tab.
- Reload saved user preferences once per workspace. Compare them with the last
  valid disk settings so unrelated window state survives. Refresh a clean settings
  tab when the file changes, and keep a dirty draft's original file stamp for
  conflict detection. See the [workspace tests](../../src/ui/workspace/tests.rs).
- Refresh translated default preference comments in the read-only Settings
  buffer. For single-key writes to the user file, use the settings form's JSONC
  editor so that existing comments, formatting and unknown keys survive.

## A pending reload can undo a Save As

A background reload of the original file used to replace the tab after Save As
had moved it to the new path. Check document version and path when applying a
reload, and cancel the pending reload when a save commits. When a native save
dialog returns, validate the document version captured when the dialog opened.
These cases are covered by `save_as_outlives_background_reload` and
`save_dialog_ignores_a_path_for_a_replaced_document` in
[`ui/files.rs`](../../src/ui/files.rs). The original reproduction is recorded in
the [December 2026 implementation log](../../docs/project-implementation-tracker/changes/2026/12.md#2026-12-02-收紧文档状态边界).

```sh
cargo test --locked ui::files::tests
```
