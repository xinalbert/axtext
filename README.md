# axtext

axtext is a multi-tab desktop text editor written in Rust with eframe and egui.
It supports multi-caret editing, regex search and replace, code folding, and syntax highlighting.

## Quick start

The egui dependencies require Rust 1.95 or newer. Cargo fetches the tab bar,
command palette and status bar from the `axeguiponent` GitHub repository at the
revision pinned in `Cargo.toml`. Run these commands from the axtext repository
root. [axeguiponent](https://github.com/xinalbert/axeguiponent)

```sh
cargo run --locked
cargo test --locked
```

Add `--offline` when the dependencies are already in the local Cargo cache.

## Run

```sh
cargo run --locked -- path/to/file.rs
cargo run --locked -- --screenshot /tmp/axtext-preview.png
cargo build --release --locked
```

The release executable is `target/release/axtext`. Screenshot mode opens a
window, saves a rendered frame as a PNG and exits.

The editor loads an available system monospace font such as Menlo on macOS.
The layout metrics, colors and keybindings are documented in the
[editor mechanics](MECHANICS.md) and [machine-readable values](mechanics.json).

## Preferences

The [commented defaults](data/Preferences.default.jsonc) list the available
settings. Open **axtext → Settings…** on macOS or **File → Settings…** on
Windows and Linux. The left pane shows the read-only defaults. Edit your
overrides on the right, save, then restart axtext to apply them.

**Import** loads a JSON or JSONC file into the right pane for review. **Export**
writes the current contents of that pane, including any unsaved edits.
The **Minimap** checkbox controls the preview strips for the open settings
view. Use **View → Toggle Minimap** in the document editor to save your
default visibility.

| Platform | User preferences file |
| --- | --- |
| macOS / Linux | `$XDG_CONFIG_HOME/axtext/Preferences.json` or `~/.config/axtext/Preferences.json` |
| Windows | `%APPDATA%\axtext\Preferences.json` |

For example, show two column rulers with a custom stroke.

```json
{
  "show_rulers": true,
  "rulers": [80, 100],
  "ruler_width": 2,
  "ruler_color": "#8B949E80"
}
```

Set `show_rulers` to `false` or use **View → Toggle Column Rulers** to
hide the column rulers. Set a color to `null` to use the theme color.
The same defaults file shows the switches and appearance settings for
indent guides, line highlighting, wrapping, the sidebar, and the minimap.

Existing `data/Preferences.json` files in the launch directory and saved
interface-language preferences still supply fallback values. Keys in the user
file take precedence. Menu changes save individual keys to the user file
and serialize it as formatted JSON.

## Split editing

Use **View → Split Right** or **View → Split Down** to show two documents in
one window. Click a pane or use **Focus Other Pane** to switch. Selecting or
opening a tab updates the focused pane, and you can drag the divider to
resize the panes. **Close Split** returns to one pane and keeps the tabs open.
The top tab bar identifies the focused document in both split directions.
Settings opens the same editor with a left and right pane.

## Files and recovery

- Use **File → Open Folder…** to add a root to the current window's sidebar.
  Roots appear in the order they were added. Click a root to collapse it, or
  right-click it and choose **Remove Folder from Sidebar**. In the tree, open
  files have a subtle background and the active file has a stronger one.
- Use **File → Open** to select one or more files, or pass paths on the command line. Multiple files load in the background and keep their requested tab order. Use **File → File Encoding and Line Endings** or click the encoding or line-ending button in the status bar to reopen or convert a document.
- On macOS, Windows and X11, drop files from the file manager into an editor
  window to open them there. A file already open in that window switches to
  its tab. Dropping a folder opens it in the sidebar. On native Wayland,
  use **File → Open** or **File → Open Folder**.
- The editor detects UTF-8 and Unicode BOMs. Choose GBK or a BOM-less UTF-16 encoding explicitly when necessary. Saving preserves the existing line endings, including mixed endings, unless you select a conversion or a matching `.editorconfig` specifies an ending.
- Saves replace the destination atomically. An existing Save As target or a change on disk requires confirmation.
- Files starting at 8 MiB open and save in the background. Large documents and files with very long lines use a simpler layout. Files starting at 1 GiB open in a read-only preview with 1 MiB pages. Find and Go to Line apply to the current page there.

Use **File → Move Tab to New Window**, or drag a tab out of the tab bar and
release it. The tab keeps its current text, undo history and selection.
**Close File** and **Close Window** let you save, discard or cancel when there
are unsaved changes. With `hot_exit` enabled, **Quit axtext** saves recovery
drafts for unsaved tabs before exiting. Launch without file arguments to
restore the windows, sidebar roots, tab order, active tabs, selections and scroll positions.
On Wayland, window placement is managed by the compositor. If the original
window is closed while other editors are open, its native surface takes over
one remaining editor.

Find highlights matches as you type. Enter goes to the next match, Shift+Enter goes to the previous one, and Escape returns focus to the document. In Replace, Tab moves from Find to the replacement field. Enter in the replacement field replaces the current match and moves to the next. **Replace All** is one undo step. Enable `.*` for regex and use `$1` or `$name` for capture groups in replacement text.

Copy and Cut include all selected ranges in document order, separated by newlines. Cut can be undone in one step.

Alt-click adds or removes a caret. Alt+Shift-drag selects columns across lines. Use the gutter control or **Toggle Code Fold** in the command palette to fold a code block.

## Syntax highlighting

Open an R, Rust, Python, or other supported file to use its TextMate grammar.
Click the language in the status bar or run **Set Syntax…** in the command
palette to choose a grammar, **Automatic**, or **Plain Text** for the current
tab. The editor reads `.tmLanguage.json` files at startup. See the
[grammar directory](grammars/README.md) for how to add files and deploy them
with a standalone executable.

## Interface language

Choose **View → Interface Language…** or open the command palette and search
for **Interface Language**. The choices are **Follow System**, **English (US)**,
and **简体中文**. The interface updates immediately and axtext remembers your
selection across launches. Missing messages fall back to English.

The application's messages live in [en-US.ftl](locales/en-US.ftl) and
[zh-CN.ftl](locales/zh-CN.ftl). Windows, Linux, and macOS use the same message
IDs for axtext's menus. Document encoding, fonts, and input methods continue to
use their own settings.

## Keyboard shortcuts

On macOS, the system menu bar contains File, Edit, and View. The window buttons
sit beside the tabs. On Windows and Linux, the menus sit above the tabs inside
the window.

| Keys | Action |
| --- | --- |
| ⌘N / ⌘O / ⌘S / ⌘W | Create, open, save or close a tab |
| ⌘Z / ⇧⌘Z | Undo or redo |
| ⌘D | Select a word, then add each next occurrence |
| ⌘⇧D / ⌘⇧K / ⌘⇧J | Duplicate, delete or join lines |
| ⌘/ | Toggle comments |
| ⌘F / ⌘⌥F / ⌘I | Find, replace or incremental find |
| ⌘P / ⌘⇧P / Ctrl G / ⌘R | Go to file, open the command palette, go to line or go to symbol |
| ⌘K ⌘B | Toggle the sidebar |
| Ctrl + backtick | Open the command console |
| Ctrl + Tab / Ctrl + Shift + Tab | Switch tabs on macOS, Windows, and Linux |
| Ctrl + H / Ctrl + G / Ctrl + Home or End | Replace, go to line, or jump to the document boundary on Windows and Linux |

The command definitions live in [src/cmd.rs](src/cmd.rs).

## Source map

| File | Role |
| --- | --- |
| `src/main.rs` | CLI parsing, window setup and screenshot mode |
| `src/ui.rs` | Per-window editor state, input and focus |
| [`src/ui/workspace.rs`](src/ui/workspace.rs) | Native windows, tab transfers and workspace lifecycle |
| `src/ui/split.rs` and `src/ui/settings_page.rs` | Split pane state and the settings documents |
| `src/view.rs` | Editor and panel layout |
| `src/menu.rs` and `src/menu/macos.rs` | Menu commands and macOS AppKit integration |
| `src/i18n.rs` and `locales/` | Interface language resolution and Fluent resources |
| `src/buffer.rs` | Text model, multi-caret edits and undo |
| `src/cmd.rs` and `src/commands.rs` | Command and input types, dispatch, navigation, and find/replace |
| `src/ui/directories.rs` | Project folder enumeration for quick open and the sidebar |
| [`src/ui/files.rs`](src/ui/files.rs) | File lifecycle, save and reload confirmation, and background results |
| `src/file_io.rs`, `src/loading.rs` and `src/editorconfig.rs` | File format preservation, atomic writes, background opening and EditorConfig rules |
| `src/search.rs` and `src/code.rs` | Search jobs, folding and bracket handling |
| `src/paint.rs` | Glyph layout, soft wrapping and hit testing |
| `src/grammars.rs` and `src/grammars/highlight.rs` | TextMate file loading, language detection, and incremental highlighting |
| `src/theme.rs` and `src/syntax.rs` | Palette, layout metrics, and lexical checks for code editing |
| `src/prefs.rs` and `src/session.rs` | Settings and session persistence |

Project skills and development checks are listed in [AGENTS.md](AGENTS.md).
