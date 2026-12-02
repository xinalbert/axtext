# axtext worked example

This example records an earlier review of a Rust desktop text editor. The symptoms and source locations describe that review snapshot. Check the current implementation when auditing axtext again.

The editor already had separate modules for its buffer, commands, UI events, and layout. The problems appeared where several paths could change the same state or consume a result from a different state. The review proposed tightening those paths within the existing Cargo package.

| Evidence from the review | Constraint | Regression check |
| --- | --- | --- |
| Save As changed the buffer path and syntax before calling the disk write. Undo restored the snapshot's old dirty flag. See `src/commands.rs` and `src/buffer.rs`. | Save and Save As share one commit. Update path, format, and the saved state only after a successful write. Compare the current history state with the saved state to determine whether unsaved edits exist. | Force a failed Save As and check the original path, metadata, and saved state. Save an edit, undo it, then redo it and verify the dirty state at each step. |
| Commands and input routing wrote selections directly. Layout invalidation used the buffer's revision. See `src/ui.rs`, `src/commands.rs`, and `src/paint.rs`. | Give the buffer ownership of text, selection normalization, and history. Expose edit methods and read access so callers use the same rules and text edits advance the layout revision. | Run an edit through its normal entry point and verify text, caret placement, undo, and layout invalidation. Verify that a caret-only move leaves the text revision intact. |
| Text input and commands were collected separately and commands ran first. A test with text followed by New Tab in one frame put the text in the new tab. See `src/ui.rs`. | Apply interacting input actions in arrival order, with all entry points sharing the same command behavior. | Send text followed by the New Tab shortcut in one batch. Verify that the original tab receives the text and the new tab opens empty. |
| Search kept application-wide ranges without document identity or revision. Replace All called a separate edit for each range. See `src/commands.rs` and `src/ui.rs`. | Bind matches to the tab, text revision, and query options. Use a single buffer transaction for the full replacement. | Reject matches from another tab, a prior text revision, or changed query options. Verify that one undo restores all replacements. |

The review proposed addressing file integrity in the file lifecycle milestone, then input ordering and search in the editing milestone. The existing tests passed during the review, and formatter differences and Clippy errors were reported as the tooling baseline. The input ordering reproduction used an isolated copy of the working tree.

## Where to split a growing file

In a later working tree, `src/commands.rs` contained dispatch, file lifecycle, search UI, and sidebar navigation. Saving and closing share document state and a confirmation flow, so they are candidates for one focused submodule with tests for failure and cancellation. Keep command routing in the dispatcher. Continue to use `src/file_io.rs` for encoding and disk writes and `src/search.rs` for matching, with the search UI calling the search module through its existing interface. Review `src/buffer.rs` around edit transactions and undo before proposing a split, since those operations share the same text history and selection invariants.
