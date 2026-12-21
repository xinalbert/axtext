# axtext

<img src="assets/app-icon/axtext.png" alt="axtext application icon" width="128" height="128">

axtext is a multi-tab desktop text editor written in Rust with eframe and egui.
It supports multi-caret editing, regex search and replace, code folding, and syntax highlighting.

## Quick start

The egui dependencies require Rust 1.95 or newer. Run these commands from
the axtext repository root.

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

The release executable is `target/release/axtext`. When copying it out of the
repository, put `grammars/` and `fonts/` beside it. Screenshot mode opens a
window, saves a rendered frame as a PNG and exits.

The editor loads an available system monospace font such as Menlo on macOS.
Extra glyphs can come from the [fallback font directories](fonts/README.md).
The layout metrics, colors and keybindings are documented in the
[editor mechanics](MECHANICS.md) and [machine-readable values](mechanics.json).

## macOS application

Run `sh packaging/macos/build-app.sh` with Rust and Python 3 installed. The
script verifies the version, builds and signs `dist/axtext.app`, and includes the
TextMate grammars and fallback fonts. Move the app to Applications and choose
**Open With → axtext** in Finder. To set the default for a file type, use
**Get Info → Open with → Change All**.

The app registers `.txt`, `.md`, `.markdown`, `.json`, `.jsonc`, `.yaml`,
`.yml`, `.toml`, `.ini`, `.log`, `.csv`, `.tsv` and `.xml`.
Finder can open one or more files in the running editor or launch it with them.
See the [macOS packaging and version guide](packaging/macos/README.md).

## Preferences

Open **axtext → Settings…** on macOS or **File → Settings…** on Windows and
Linux. Settings opens at the end of the document tabs. Switch tabs to resume
editing and return to the same settings draft. Browse the category list (a
dropdown in narrow windows) or search across categories by label or JSON key.
Hover a setting's label to see its JSON key. **Reset** removes a
user override and displays the inherited value. **Compare JSON** shows the
read-only defaults beside the editable user draft. Paste JSON or JSONC into
the user pane or copy it out directly. Both views share the same draft.
Use **Save** or Cmd+S (Ctrl+S on Windows and Linux). Saved changes apply to all
open axtext windows. axtext also picks up valid changes saved to the user
preferences file by another editor. If the file contains invalid JSON or
invalid values, axtext keeps the last valid settings. Window dimensions set
the initial size when no saved geometry exists. Log cleanup runs at startup.
Closing the tab prompts to save or discard unsaved changes. The **Minimap** checkbox
controls both JSON panes. The read-only defaults pane shows the bundled
[preference values](data/Preferences.default.jsonc) with Fluent comments in the
current interface language. The user pane shows the original `Preferences.json`
text. The [form rules](data/Preferences.ui.json) define category order,
preference keys, dropdown values and Fluent message IDs. The form displays and
searches translated category names, field names and descriptions. Searches also
match preference keys. Other controls follow the default JSON value type.
Unlisted keys can be edited in the JSON view.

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

## External commands

Add `external_commands` to the user pane in **Settings → Compare JSON**. Save,
then open the command palette and choose **Run External Command…**.

```json
{
  "external_commands": [
    {
      "name": "Run Python",
      "command": "python3",
      "args": ["-u", "${file}"],
      "cwd": "${file_dir}",
      "extensions": ["py"],
      "shortcut": "Primary+B"
    },
    {
      "name": "Snakemake Dry Run",
      "command": "snakemake",
      "args": ["-n", "-p"],
      "cwd": "${project_dir}"
    }
  ]
}
```

`command` is an executable name on axtext's `PATH` or an absolute path. Each
`args` entry goes to the program as one argument. `${file}` is the active file's
path on disk and `${file_dir}` is its parent folder. Run Save first to include
pending edits. `${project_dir}` is the nearest open folder containing the file,
or the only open folder if there is one. With no `cwd`, axtext uses the file's
folder, then the project folder, then its current directory. A relative `cwd`
uses that same base. An optional `extensions` list filters available commands
by file suffix, ignoring ASCII case.

An optional `shortcut` works with editor focus. `Primary` means Cmd on macOS
and Ctrl elsewhere. `Cmd+` and `Ctrl+` in this setting are aliases for `Primary+`.
Existing editor shortcuts take precedence on the same key. The read-only output
panel shows stdout, stderr and the exit status. Use **Show Output** from the
palette to reopen recent output. Each window runs one command at a time with
standard input closed. Use **Stop External Command** from the palette to stop
the launched process and end its output capture. The program manages any child
processes it starts.

## Code snippets

In a Python document, type `def` and press `Tab` to insert a function template
and select its name. Rust documents have a `fn` template. Use `Tab` and
`Shift+Tab` to move between placeholders, and `Esc` to exit placeholder navigation.
An expansion is one undo step. With no matching snippet, `Tab` uses normal
indentation. Snippet expansion uses a single caret in editable documents and
skips comments, strings, and simplified large-file mode.

Open **Settings → Compare JSON** and add a `snippets` object to customize the
templates by language, then save. A user `snippets` object replaces
the bundled set. Copy the defaults you want to keep from the left pane or use
`"snippets": {}` to disable expansion.

```json
{
  "snippets": {
    "python": {"def": "def ${1:name}(${2:args}):\n\t${3:pass}$0"},
    "rust": {"fn": "fn ${1:name}(${2:args}) {\n\t$0\n}"},
    "markdown": {"todo": "- [ ] ${1:task}$0"}
  }
}
```

Language keys are `plain`, `rust`, `r`, `python`, `javascript`, `c`, `json`,
`html`, `markdown`, `shell`, and `yaml`. Prefixes are case-sensitive and use up
to 64 letters, digits, or underscores. `${1:name}` selects default text, `$2`
marks an empty stop, and `$0` places the final caret (the end of the template by
default). Use each stop number once. Subsequent lines inherit the current line's
indentation, and leading `\t` escapes on those lines use the document's indent
unit. To insert a literal `$` before a number or `{`, write `\\$` in the JSON string.

## Typing assistance

Typing `(`, `[` or `{` in code inserts its closing character and keeps the caret
inside. Typing the existing matching closer moves past it. Backspace inside an
empty pair removes both characters; typing an opener around selected text wraps
it and preserves the inner selection, including reverse and multiple selections.
Enter between an empty bracket pair creates an indented body and a separate
closing line. A closing bracket typed on an indentation-only line aligns to its
opener when it can be found within the preceding 512 lines.

The language mode determines quote and indentation behavior. Python supports
string prefixes and triple quotes, JavaScript supports backticks, and Rust
handles raw string delimiters and conservative character-literal contexts without
pairing lifetime apostrophes. Python/YAML colons, Shell `then`/`do` and opening
brackets increase indentation. Comments, strings and escaped characters are
checked before completion. Select a language with **Set Syntax…** for an unnamed
file. Plain Text and simplified large-file mode use literal typing; newline still
continues existing indentation when enabled. Paste and IME commits insert exactly
their supplied text. Structural edits have separate undo steps.

These defaults can be overridden independently in the user preferences pane:

```json
{
  "auto_close_brackets": true,
  "auto_close_quotes": true,
  "auto_surround": true,
  "auto_delete_pairs": true,
  "auto_indent": true
}
```

Set a key to `false` and save to disable that behavior.
Completion uses lexical context in the supported editing modes; language-server
suggestions, automatic imports and HTML closing-tag completion are not included.

## Split editing

Use **View → Split Right** or **View → Split Down** to show two documents in
one window. Click a pane or use **Focus Other Pane** to switch. Selecting or
opening a tab updates the focused pane, and you can drag the divider to
resize the panes. **Close Split** returns to one pane and keeps the tabs open.
The top tab bar identifies the focused document in both split directions.
The Settings tab has its own left and right panes in JSON view.

## Files and recovery

- Use **File → Open Folder…** to add a root to the current window's sidebar.
  Roots appear in the order they were added. Click a root to collapse it, or
  right-click it and choose **Remove Folder from Sidebar**. In the tree, open
  files have a subtle background and the active file has a stronger one.
- Right-click a sidebar item to open it to the side, open it with the system's
  default application, reveal it in the file manager, copy its full or relative
  path, rename it, or move it to Trash. The same actions appear in **Edit**
  and apply to the selected sidebar item or the active document.
  Renaming a folder updates its open documents in every window. Moving an
  item to Trash requires confirmation and saving or closing its unsaved documents.
- Use **File → Open** to select one or more files, or pass paths on the command line. Multiple files load in the background and keep their requested tab order. Use **File → File Encoding and Line Endings** or click the encoding or line-ending button in the status bar to reopen or convert a document.
- On macOS, Windows and X11, drop files from the file manager into an editor
  window to open them there. A file already open in that window switches to
  its tab. Dropping a folder opens it in the sidebar. On native Wayland,
  use **File → Open** or **File → Open Folder**.
- The editor detects UTF-8 and Unicode BOMs. Choose UTF-16 LE, UTF-16 BE, GBK, GB18030, Big5, Shift_JIS, EUC-KR, Windows-1252 or ISO-8859-1 explicitly, or set the fallback encoding in Settings for regular documents. Saving an opened document keeps its encoding and BOM unless you select a conversion. If a matching `.editorconfig` specifies a different encoding, the save status reports the difference. A new untitled document uses the destination's `charset` on its first save unless you choose an encoding. Saving preserves existing line endings, including mixed endings, unless you select a conversion or a matching `.editorconfig` specifies an ending.
- The first save of an untitled document and **Save As** open the system save
  dialog. On macOS, it appears as a sheet over the current editor window.
  Saves replace the destination atomically. An existing Save As target or a
  change on disk requires confirmation.
- Files starting at 8 MiB open and save in the background. The **Background file load budget (MiB)** setting defaults to 256 MiB of source data across concurrent loads. A file larger than the budget loads on its own. Large documents and files with very long lines use a simpler layout. Files starting at 1 GiB open in a read-only preview with 1 MiB pages. Find and Go to Line apply to the current page there.

Use the sidebar icon at the far left of the bottom status bar to expand or
collapse the sidebar. It stays available when the sidebar is hidden or no files
are open.

Scroll over the tab list to reveal more tabs: a normal mouse wheel scrolls
it horizontally, and trackpad horizontal scrolling also works. Drag tabs
within the bar to change their order. Drag blank tab-bar space to move a
macOS window.
Use **File → Move Tab to New Window**, or drag a tab out of the tab bar and
release it. The tab keeps its current text, undo history and selection.
**File → Close All Files** closes this window's documents (⌥⌘W on macOS,
Ctrl+Alt+W on Windows/Linux). **Close File**, **Close All Files** and **Close
Window** let you save, discard or cancel when there are unsaved changes.
Closing the last file leaves an empty window; it does not create an Untitled
document. The empty state is restored on restart. With `hot_exit` enabled,
axtext checks for unsaved changes every two seconds and writes recovery drafts
in the background. The status bar reports failed writes, which are retried on
the next check. **Quit axtext** waits for the latest drafts. After a crash,
edits made since the last completed write may be missing. Opening files at
launch restores matching drafts in place and adds other drafts as separate
tabs. If the session cannot be read, axtext still checks for drafts and backs
up the unreadable session before replacing it. Launch without file arguments to
restore the windows, sidebar roots, tab order, active tabs, selections and scroll positions.
On Wayland, window placement is managed by the compositor. If the original
window is closed while other editors are open, its native surface takes over
one remaining editor.

Find highlights matches as you type. Enter goes to the next match, Shift+Enter goes to the previous one, and Escape returns focus to the document. In Replace, Tab moves from Find to the replacement field. Enter in the replacement field replaces the current match and moves to the next. **Replace All** is one undo step. Enable `.*` for regex and use `$1` or `$name` for capture groups in replacement text.

To restrict Find and Replace to one range, select text before opening the panel and enable **In Selection**. Matches and regex anchors are evaluated within that range. The range adjusts to replacements. After editing the document directly, select text and reopen Find or Replace to set a new range.

Use the search icon or **Edit → Find in Files…** to search all sidebar roots in the background. Enter a query, optionally filter filenames with `*.rs` or relative paths with `src/**/*.rs`, and press Enter or **Find**. Click a result under its filename to select the match. The search respects ignore files, skips hidden entries by default, and reads open files from the current window's buffers, including unsaved changes. It can be cancelled and skips symlinked entries and files over 32 MiB. Search results show up to 2,000 matches. Run the search again after changing a document or its file on disk.

For a paged document, use **Edit → Find Across File Pages** or the command
palette to search across the file. Enter single-line literal text of up to
4,096 characters. The search reads pages in the background and returns up
to 2,000 matches. Click a result to open its page and select the visible
part of the match. The command supports UTF-8, UTF-16, Windows-1252, and
ISO-8859-1. Results show the page and the line within that page.

Copy and Cut include all selected ranges in document order, separated by newlines. With `copy_with_empty_selection` enabled, Copy copies the current line, and Cut removes every caret line once and copies the lines with newline separators. Cut can be undone in one step.

The right side shows a searchable **Code Outline** by default. It lists functions
and classes, highlights the block in view, and scrolls the list to follow the editor.
Click an entry to reveal its code, or hover to preview up to 24 lines. Enable
**Include bracket blocks** to browse `{}`, `()` and `[]`. Filtering searches the
entry names and signatures; the document's Find command searches its contents.
The outline uses lexical rules for Rust, Python, JavaScript/TypeScript, C/C++, R
and Shell. It is not a complete semantic parser; embedded languages, macros and
some declarations can be missed. Large-file simplified mode hides right navigation.

Use **View → Switch Code Outline / Minimap**, or the outline's **Minimap** button,
to change the right-side view. Right-click the minimap to return to the outline.
**View → Toggle Right Navigation** hides or shows it. In **Settings**, the user
configuration can override these defaults:

```json
{
  "hide_minimap": false,
  "code_outline": true,
  "outline_follow_editor": true,
  "outline_show_brackets": false,
  "outline_width": 240.0
}
```

The outline's follow and bracket checkboxes save the corresponding preferences.
Width is in logical pixels, clamped to 160–480 and at most 45% of the editor pane.
Right navigation hides at 360 logical points of pane width and appears at 384.

**Alt-click** (Option-click on macOS) adds or removes a caret. Hold **Alt/Option**
and drag to select a rectangle across screen rows; **Alt+Shift-drag** also works.
Type, paste, Backspace or Delete to edit every selection together, and Undo to
restore the whole edit. **Escape** returns to one caret. The status bar displays
the number of selections. Column selection follows the actual glyph positions,
including tabs and Unicode grapheme boundaries; wrapped rows are independent and
folded lines are excluded. Short lines stop at their ends without padding spaces.
Dragging beyond the top or bottom edge scrolls the active pane. Use the gutter control or **Toggle Code Fold** in the command palette to fold a code block.

## Text tools

The **Text** menu and command palette offer **Sort Lines**, **Remove Duplicate
Lines**, **Remove Blank Lines**, and **Trim Line Whitespace**. A single caret
with no selection applies the command to the entire document. Otherwise, each
selection covers its touched lines and each standalone caret covers its own
line. A selection ending at column one excludes that final line. Adjacent
line ranges form one group. Sorting uses case-sensitive text order, duplicate
removal keeps the first exact occurrence in each group, and blank lines may
contain whitespace. One Undo restores the edit.

## Invisible characters

**View → White Space Display Mode…** chooses `none`, `selection`, `boundary`,
`trailing` or `all`. Boundary hides single spaces between words and keeps
indentation, repeated spaces and tabs. **Toggle White Space** switches between
hidden and all; the mode picker shows the current choice. These commands are
also available in the command palette, and changes save as user overrides.

Spaces use centered dots, tabs use arrows, and non-ASCII spaces such as NBSP,
narrow NBSP and ideographic space use hollow markers. **Show / Hide Line Endings**
is independent of the whitespace mode: choose a return-arrow symbol or actual
`LF` / `CRLF` / `CR` labels, including mixed endings. Only real separators get a
marker; soft wraps and the final empty line do not add one.

**Show / Hide Control Characters** defaults to enabled. It reveals C0/C1 controls,
zero-width space, embedded BOM, soft hyphen, word joiner and directional formatting
characters as labels such as `<NUL>` and `<ZWSP>`, with a compact `↔` marker for
bidirectional controls. Set `codepoint` to use labels such as `<U+202E>`.
Display expansion keeps a mapping to the original
characters for clicks and selections; copying and saving retain the original
text. ZWJ, ZWNJ, combining marks and variation selectors keep their text shaping.
This does not add bidirectional layout support.

Pasting into a document removes bidirectional controls by default. Set
`remove_bidi_controls_on_paste` to `false` to preserve them. **Edit → Remove
Bidirectional Text Controls** cleans the selected ranges, or the whole document
when there is no selection. Undo restores the removed characters.

Open **Settings** to edit these independent user overrides. Unspecified values
inherit the commented defaults on the left. For example:

```json
{
  "draw_white_space": "boundary",
  "show_spaces": true,
  "show_tabs": true,
  "show_unicode_whitespace": true,
  "show_line_endings": true,
  "line_ending_style": "name",
  "show_control_characters": true,
  "control_character_style": "name",
  "whitespace_color": null,
  "trailing_whitespace_color": null,
  "control_character_color": null
}
```

Ordinary whitespace defaults to `none`, line-ending markers to `false`, and the
space/tab/Unicode type switches to `true`. The old `tracking` mode is accepted as
`selection`. Colors accept `#RRGGBB` or `#RRGGBBAA`; `null` uses the active theme.

## Compare files

Choose **File → Compare Files…** or search for **Compare Files** in the command
palette. Select the left file and then the right file. The read-only tab compares
the saved files, shows changed lines with synchronized vertical scrolling, and
can switch to a unified view. Narrow windows use the unified view automatically.

Use **Refresh** to reread both files, **Swap Sides** to reverse the comparison,
or **Ignore Whitespace** to skip differences in whitespace within a line.
Line ending styles are treated equally. A missing final newline is still shown
as a difference. Each file can be up to 4 MiB and 100,000 lines, and the diff
calculation has a two-second deadline. The tab closes with Escape or the
close-tab shortcut and is temporary.

## CSV and TSV table preview

Open a `.csv` or `.tsv` file, then choose **View → Toggle CSV/TSV Table Preview**
or look up the same command in the command palette. The read-only table shows
the current document, including unsaved edits. The first record is used as a
fixed header by default. Clear **First Record as Header** to treat it as data.

Click a column header to cycle through ascending, descending, and file order.
Columns containing only numbers and blank cells sort numerically. Drag the
column dividers to resize them. The filter matches text in any cell on a row
without regard to case. Cell text is centered on a single line. Hover over
abbreviated cells or headers to view wrapped text with its original line breaks.
The tooltip shows up to 4 KiB and 16 display lines per field. **Edit Text**
or Escape returns to the editor, where the full value is available.

Preview supports up to 4 MiB of decoded text, 100,000 records including the
header, and 256 columns. Files open in large-file paging mode stay in the
text viewer for full-file navigation and search.

## Git

Click the branch icon in the left activity bar, press **Ctrl+Shift+G** (also on
macOS), or choose **View → Source Control (Git)**. The activity bar switches
between files, project search and Git. Clicking the active icon collapses its
sidebar, and the bottom gear opens settings. Git's badge counts
changed files. Git runs in background processes without opening a terminal.

Open a project folder or choose one in the repository selector. A folder without
a repository can be initialized after confirmation. Staged and working changes
appear in collapsible groups with file icons, names, relative directories and
colored status letters. Hover over a file for **Open**, **+** (stage) or **−**
(unstage); group headers apply stage/unstage to all files. Click a file to open a
read-only diff tab in the editor. It shows aligned old/new line numbers, red/green
changes and synchronized vertical scrolling. Switch to **Unified** for an inline
patch; narrow panes use that view automatically. Close the diff with its tab
close button, Escape or the usual close-tab shortcut. Normal document tabs keep
their edits and undo history while comparing.

The file explorer also shows Git status letters (`M`, `A`, `U`, `R`, `D`, `!`)
and colors. Parent folders show a dot, with the changed-file count in the tooltip.
These decorations reflect `git status`, including staged changes; unsaved editor
text keeps its normal dirty-tab indicator until it is saved. Each opened project
folder is tracked, including multiple repositories, without first opening Git.

Enter a commit message, then choose **Commit Staged** or press **Cmd+Enter**
(**Ctrl+Enter** on Windows/Linux). The commit includes the index, preserving later
unstaged edits. Unsaved editor content is not included until you save and stage
it. The author fields use Git's configured identity by default; edits there
apply to the commit without changing your global Git configuration.

Use the branch selector to create or switch local branches. Switching requires a
clean working tree and no unsaved repository documents in any axtext window.
The **…** menu contains remote operations and **Remotes**, where you can add a
remote URL or local path. **Fetch**, **Pull** and
**Push** use existing Git credentials or an SSH agent. Pull accepts only a fast
forward and protects ignored local files; a first push sets the upstream to
`origin`, or to the only configured remote. Authentication errors and diverged
histories appear in the interface. Interactive login, cloning and a dedicated
merge-conflict resolver are not included yet; conflicted files can be opened and
edited normally before staging their resolution.

Git 2.23 or newer must be installed. These settings control the integration:

```json
{
  "git_enabled": true,
  "git_executable": "git"
}
```

Use an absolute path for `git_executable` if Git is unavailable in the application's
PATH. Native filesystem notifications are batched, with automatic Git checks spaced
at least 250 ms apart, to check the affected paths. Editing a file does not reload branches or history;
index changes refresh status, and ref/config changes refresh repository metadata.
Unchanged results retain the current list and comparison data. Only an affected
open diff is reloaded, preserving its tab, selection and scroll position.
**Refresh** requests a full check. If native watching is unavailable, checks fall
back to every 3 seconds; folders without a repository are retried after 30 seconds.
Diff previews are limited to 4 MiB. A Git command times
out after 45 seconds. Git writes are serialized across axtext windows.

## Syntax highlighting

Open a supported file to use its TextMate grammar. Built-in grammars include
Rust, Python, Go, Java, C#, Swift, SQL, TOML, Dockerfiles and Makefiles.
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

To add a bundled language, add `locales/<tag>.ftl` and register its preference
tag and display message ID in [`src/i18n.rs`](src/i18n.rs). Add the display name
to `en-US.ftl` and `zh-CN.ftl`. The settings dropdown, command palette and system
locale matching use the same registry. For new settings fields, use the same
message IDs in the form rules and the Fluent resources, and keep values saved
in `Preferences.json` independent of locale.
In `Preferences.default.jsonc`, mark a translatable comment with
`// @fluent <message-id>` and put its text in the Fluent resources. The parser
uses the JSON values and the read-only pane resolves the comment IDs.

In **Theme and colors**, choose the original dark (Default or dark) or light theme,
midnight, forest or paper. Click a swatch or enter a hex color. Individual
`ui_colors` entries override the preset across themes. Reset one row or the
whole group to restore inherited colors, then save.

## About and diagnostics

Open **Help → About axtext**, the **About axtext** button in Settings, or
**axtext → About axtext** on macOS. The dialog links to the project on GitHub
and opens a new issue. **Copy diagnostics** copies the version, OS, architecture
and build profile. **Open log folder** shows the local event log beside the
session directory, under `logs/`. The log records timestamps and event types
without document text, paths or output panel content. It rotates at 64 KiB and keeps
one previous file. Set **Log retention (days)** in Settings (`log_retention_days`,
default 15, positive integers only). At startup axtext removes older events from
both files. Rotation can remove events sooner. About shows the active limit.

**Preview logs for issue** displays up to 12 recent events with the build
summary. **Continue to GitHub** sends that preview in the browser URL, which
may remain in browser history. Review and publish the issue on GitHub.

## Keyboard shortcuts

The menus are **File**, **Edit**, **Search**, **View**, **Text**, **Window**, and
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
| ⌘P / ⌘⇧P / Ctrl G | Go to file, open the command palette or go to line |
| ⌘K ⌘B | Toggle the sidebar |
| Tab | Insert a tab or spaces at the caret. Advance to the next stop within leading spaces in space indentation mode. Indent lines when text is selected. |
| Shift + Tab | Outdent the current or selected lines |
| Backspace | Delete the previous character or the selection. Return to the previous stop within leading spaces in space indentation mode. |
| Ctrl + Tab / Ctrl + Shift + Tab | Switch tabs on macOS, Windows, and Linux |
| ⌘PageUp / ⌘PageDown (Ctrl on Windows/Linux) | Previous or next document tab |
| ⌘1 through ⌘8 / ⌘9 (Ctrl on Windows/Linux) | Select a document tab by position or jump to the last tab |
| ⌘+ or ⌘= / ⌘- / ⌘0 (Ctrl on Windows/Linux) | Increase, decrease or reset the editor font size |
| Ctrl + H / Ctrl + G / Ctrl + Home or End | Replace, go to line, or jump to the document boundary on Windows and Linux |

### Custom editor shortcuts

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

Use command IDs from [the command list](src/cmd.rs). `Primary` means Cmd on
macOS and Ctrl on Windows and Linux. Bind letters and digits with `Primary`,
or use F1–F12. Add `Shift` if needed. An override replaces the listed default
for its command or key while the document has focus. The recorder checks for
conflicts with shortcuts shown in the form, and settings validation rejects
reserved combinations and unknown command IDs.

### Document navigation and editing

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

The command definitions live in [src/cmd.rs](src/cmd.rs).

## Source map

| File | Role |
| --- | --- |
| `src/main.rs` | CLI parsing, window setup and screenshot mode |
| [`src/ui.rs`](src/ui.rs), [`ui/input.rs`](src/ui/input.rs), [`ui/keys.rs`](src/ui/keys.rs) | Window state and frame callbacks, ordered input and focus, keyboard shortcuts |
| [`src/ui/tab.rs`](src/ui/tab.rs) | Document identity, tab order, layout caches and recovery drafts |
| [`src/ui/workspace.rs`](src/ui/workspace.rs) | Native windows, tab transfers and workspace lifecycle |
| `src/ui/split.rs` and `src/ui/settings_page.rs` | Split pane state and the settings documents |
| [`src/view.rs`](src/view.rs), [`src/view/`](src/view/) | Window layout, editor panes, tab and status bars, panels and dialogs |
| [`src/view/widgets/`](src/view/widgets/) | Built-in tab bar, command palette and status item rendering with interaction tests |
| `src/menu.rs` and `src/menu/macos.rs` | Menu commands and macOS AppKit integration |
| `src/i18n.rs` and `locales/` | Interface language resolution and Fluent resources |
| [`src/buffer.rs`](src/buffer.rs), [`buffer/persistence.rs`](src/buffer/persistence.rs) | Text model, multi-caret edits and undo, document loading and save state |
| [`src/cmd.rs`](src/cmd.rs), [`src/commands.rs`](src/commands.rs), [`src/commands/`](src/commands/) | Command and input types, dispatch, navigation, find/replace and palette actions |
| `src/ui/directories.rs` | Project folder enumeration for quick open and the sidebar |
| [`src/ui/files.rs`](src/ui/files.rs) | File lifecycle, save and reload confirmation, and background results |
| [`src/table.rs`](src/table.rs), [`src/ui/table_preview.rs`](src/ui/table_preview.rs), [`src/view/table_preview.rs`](src/view/table_preview.rs) | CSV/TSV parsing, per-tab preview, and virtualized table rendering |
| [`src/diff.rs`](src/diff.rs), [`src/ui/files/comparison.rs`](src/ui/files/comparison.rs), [`src/view/diff.rs`](src/view/diff.rs) | Local file comparison and the shared Git diff document and renderer |
| `src/file_io.rs`, `src/loading.rs` and `src/editorconfig.rs` | File format preservation, atomic writes, background opening and EditorConfig rules |
| `src/search.rs` and `src/code.rs` | Search jobs, folding and bracket handling |
| `src/paint.rs` | Glyph layout, soft wrapping and hit testing |
| `src/grammars.rs` and `src/grammars/highlight.rs` | TextMate file loading, language detection, and incremental highlighting |
| `src/asset_dirs.rs` and `src/ui/fonts.rs` | Installation asset search paths, font selection and glyph fallback |
| `src/theme.rs` and `src/syntax.rs` | Palette, layout metrics, and lexical checks for code editing |
| `src/prefs.rs` and `src/session.rs` | Settings and session persistence |

Project skills and development checks are listed in [AGENTS.md](AGENTS.md).

## License

axtext is licensed under the [MIT License](LICENSE). The bundled
[TextMate grammars](grammars/README.md#sources-and-licenses),
[file icons](assets/file-icons/LICENSE), and [fallback fonts](fonts/README.md#sources-and-licenses)
carry their own license notices.
