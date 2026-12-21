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
- Keep document changes in `src/buffer.rs`. Reuse buffer operations so
  editing from a shortcut and editing from a command share the same behavior.
  For IME work, check where composing text is displayed and where committed
  text enters the normal edit path.

## Preserve buffer invariants

- `Pt.col` counts Rust `char` values. Translate to a UTF-8 byte index at the
  string-slicing boundary. `Region` retains anchor/head direction, and
  `Region::range()` returns the ordered bounds.
- Reuse the buffer's normalization and back-to-front edit pattern for multiple
  selections. Check the resulting text and where the carets land, especially
  across line breaks.
- Reuse the buffer's edit transaction methods. `begin_edit` updates the
  revision used by the wrap cache and controls undo grouping.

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
