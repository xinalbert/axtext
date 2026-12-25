# Keyboard shortcuts

[axtext](../README.md) · [Editor guide](editor.md) · [Settings](settings.md)

## Menus and default shortcuts

The menus are **File**, **Edit**, **Search**, **View**, **Text**, **Plugins**, **Window**, and
**Help**. **View** puts **Word Wrap** and **Column Rulers** at the top level and
groups related controls under **Panels**, **Text Markers**, and **Font Size**.
A checkmark shows when a toggle is on.

On macOS, axtext uses the system menu bar and the window buttons sit beside
the tabs. On Windows, the menus share the title bar with the window buttons and
fold into **Menu** in narrow windows. On Linux, the menus sit above the tabs.

| Keys | Action |
| --- | --- |
| ⌘N / ⌘O / ⌘S / ⌘W | Create, open, save or close a tab |
| ⌘Z / ⇧⌘Z | Undo or redo |
| ⌘D | Select a word, then add each next occurrence |
| ⌘⇧D / ⌘⇧K / ⌘⇧J | Duplicate, delete or join lines |
| ⌘/ | Toggle comments |
| ⌘F / ⌘⌥F / ⌘I | Find, replace or incremental find |
| ⌥⇧⌘F (Ctrl+Alt+Shift+F on Windows/Linux) | Find in Files |
| ⌘P (Ctrl+P on Windows/Linux) | Search plugins by name or description |
| ⌘T / ⌘⇧P / Ctrl G | Go to file, open the command palette or go to line |
| ⌘K ⌘B | Toggle the sidebar |
| Tab | Insert a tab or spaces at the caret. Advance to the next stop within leading spaces in space indentation mode. Indent lines when text is selected. |
| Shift + Tab | Outdent the current or selected lines |
| Backspace | Delete the previous character or the selection. Return to the previous stop within leading spaces in space indentation mode. |
| Ctrl + Tab / Ctrl + Shift + Tab | Switch tabs on macOS, Windows, and Linux |
| ⌘PageUp / ⌘PageDown (Ctrl on Windows/Linux) | Previous or next document tab |
| ⌘1 through ⌘8 / ⌘9 (Ctrl on Windows/Linux) | Select a document tab by position or jump to the last tab |
| ⌘+ or ⌘= / ⌘- / ⌘0 (Ctrl on Windows/Linux) | Increase, decrease or reset the editor font size |
| Ctrl + H / Ctrl + G / Ctrl + Home or End | Replace, go to line, or jump to the document boundary on Windows and Linux |

## Custom editor shortcuts

Open **Settings → Shortcuts**. Select **Change shortcut** next to a command or
choose a command and select **Add shortcut**. Press the key combination directly
in the recording dialog, or press Esc to cancel. Save to apply
the changes. Use **Reset** to restore a default and **Remove** to delete an added
shortcut.

| Editor command | Default |
| --- | --- |
| Select line | Primary+L |
| Split selection into lines | Primary+Shift+L |
| Add next occurrence | Primary+D |
| Duplicate line | Primary+Shift+D |
| Delete line | Primary+Shift+K |
| Join lines | Primary+Shift+J |
| Uppercase | Primary+Shift+U |
| Sort lines | Primary+Shift+B |
| Trim line whitespace | F7 |

The settings form writes overrides to `key_bindings` in the user settings JSON.
You can edit the same object in **Compare JSON**. This example moves Sort Lines to F8.

```json
{
  "key_bindings": {
    "F8": "cmd-sort-lines"
  }
}
```

Use command IDs from [the command list](../src/cmd.rs). `Primary` means Cmd on
macOS and Ctrl on Windows and Linux. Bind letters and digits with `Primary`,
or use F1–F12. Add `Shift` if needed. An override replaces the listed default
for its command or key while the document has focus. The recorder checks for
conflicts with shortcuts shown in the form, and settings validation rejects
reserved combinations and unknown command IDs.

## Document navigation and editing

| Action | macOS | Windows and Linux |
| --- | --- | --- |
| Start or end of line | ⌘← / ⌘→ or Ctrl+A / Ctrl+E | Home / End |
| Previous or next word | Option+← / → | Ctrl+← / → |
| Paragraph navigation | Option+↑ / ↓ | Ctrl+↑ / ↓ |
| Start or end of document | ⌘↑ / ⌘↓ | Ctrl+Home / Ctrl+End |
| Page up or down | Page Up / Page Down scroll the view | Page Up / Page Down move the caret |
| Delete a word backward or forward | Option+Delete / Option+Forward Delete | Ctrl+Backspace / Ctrl+Delete |
| Swap the current line with its neighbor | Ctrl+⌘↑ / ↓ | Alt+Shift+↑ / ↓ |
| Copy, cut, or paste | ⌘C / ⌘X / ⌘V | Ctrl+C / Ctrl+X / Ctrl+V, or Ctrl+Insert / Shift+Delete / Shift+Insert |

Hold Shift with the navigation arrows or Windows/Linux Home and End to extend
a selection. Shift+Page Up and Shift+Page Down extend selection by a page on all three platforms. On
macOS, unmodified Home and End scroll to the document edges. On Windows and
Linux, Ctrl+Shift+V pastes plain text.

macOS also supports Ctrl+B/F for character movement, Ctrl+P/N for moving between
lines, and Ctrl+H/D for deleting a character. Ctrl+K cuts the selection or the
rest of the line to an axtext-only clipboard, and Ctrl+Y pastes it. Ctrl+O
inserts a newline and leaves the caret before it. Ctrl+T swaps adjacent
characters, Ctrl+L centers the view on the caret, and ⌘Delete deletes to the
start of the line.

The command definitions live in [src/cmd.rs](../src/cmd.rs).
