# MECHANICS — what the rebuild implements, and where each number came from

Target studied: `/Applications/Sublime Text.app` (build 4152, `sublime_text` Mach-O universal
binary, sha256 `29c0478e…22997`), plus its read-only resource packages.
The reference values below come from files and binary inspection. Entries citing
axtext source describe the current implementation.
See the [machine-readable values](mechanics.json).

Diagnostic logs default to 15 days (`data/Preferences.default.jsonc`). At startup
`src/diagnostics.rs` prunes events older than that many 24-hour periods from
both logs. Rotation at 64 KiB retains one previous file and may shorten history.

## 1. Look — colours

The tables describe the built-in dark and light palettes. Additional presets
(midnight, forest, paper) and individual `ui_colors` overrides are defined in `src/theme/presets.rs`.

**Default scheme = `Mariana`** (`Preferences.sublime-settings:153`, macOS override adds
`magenta` → the binary's `color_scheme_dark`/`color_scheme_light` settings register these
keys). Light appearance switches to `Breakers` (`magenta` is a light scheme; the scheme
declares `"extends": "Mariana"` and re-declares only the background).

| Role | Value | Source |
|---|---|---|
| Editor background | `hsl(210, 15%, 22%)` = `#303841` | `Color Scheme - Default/Mariana.sublime-color-scheme` `blue3` |
| Editor foreground | `hsl(219, 28%, 88%)` = `#d8dee9` | same, `white3` |
| Gutter / line-number background | `hsl(215, 19%, 25%)` = `#343e4c` | same, `blue2` |
| Caret | `hsl(32, 93%, 66%)` = `#f9ae58` | same, `orange` |
| Selection (active) | `hsla(210, 13%, 40%, 70%)` = `#596673` over bg | same, `blue5` |
| Selection (inactive) | `hsla(210, 13%, 40%, 40%)` | same, `blue5_inactive` |
| Selection outline | 1 logical point, corners rounded up to 3 logical points | Estimated from the supplied Sublime Text screenshot. The focused stroke is `#657585` in dark mode and `#92abc4` in light mode. An unfocused pane blends the stroke halfway toward its selection fill. |
| Selection matches | 1 logical point, 2-point corner radius, transparent fill | axtext uses `#8298ad` in dark mode and `#5d768f` in light mode. |
| Highlighted (current) line | `hsl(215, 18%, 26%)` = `#36404e` | same, `current_line` |
| Find match highlight | `hsl(40, 94%, 68%)` = `#fac761` | same, `yellow2` (rule "Uncovered Find Highlight") |
| Staged find match | `hsl(38, 66%, 49%)` | same, `yellow2_stage` |
| Bracket underline | `hsl(35, 88%, 56%)` | same, `yellow` |
| Fold placeholder | `hsla(215, 10%, 50%, 0.3)` | same, `gray` |
| Syntax: comment | `#7b8da3` | scheme rule "Comments" (`gray4`) |
| Syntax: string | `#a8c769` | scheme rule "Strings" (`green`) |
| Syntax: number / constant | `#dfb966` | scheme rules "Numbers", "Constants" (`yellow2`) |
| Syntax: keyword / storage / tag / method | `#cc7373` | scheme rules "Keywords","Storage","Tags","Method Name" (`red`) |
| Syntax: support / variable | `#6699cc` | scheme rules "Support","Variables" (`blue1`) |
| Syntax: entity / invalid | `#5fb3b3` | scheme rules "Entity Name","Invalid" (`cyan`) |
| Word-cycle colour | `#7cafc2` | binary `.rdata` `0x1006631e8` → `f1` (rule in scheme "Word Cycle") |
| Multi-caret colour | `#9a4040` | binary `.rdata` `0x1006631ec` → `f5` (rule "Multi Highlight Caret") |

axtext resolves highlighting scopes from external `.tmLanguage.json` files.

Each text range outlines its adjoining visual rows as one shape. A selected
line ending adds one glyph advance, including on an empty line. Detached
regions have separate outlines. Search highlights use their own fill and also
cover one glyph advance for each matched line ending.
The active theme maps those scopes to the palette above. Automatic syntax
detection is the default. It checks exact filename, filename pattern, longest
matching extension, and first line in that order. Each tab can select a grammar
or Plain Text.

**Chrome (UI) colours** — `Theme - Default/Default.sublime-theme` "variables" block
(`base_hue = hsl(215, 10%, 50%)`; light appearance is `l(+30%)`, dark `l(-28%)`):

| Role | Light | Dark |
|---|---|---|
| Tab bar background (axtext) | `#bcc3cc` | `#4b5563` |
| Status bar background (axtext) | Same as panel background | Same as panel background |
| Side bar background | `#cfd2d6` | `#3a3e44` |
| Panel background | `#cfd2d6` | `#3a3e44` |
| Overlay (command palette) background | `#e0e3e6` | `#4c5259` |
| Widget (find field) background | `#e9eaec` | `#44484e` |
| Minimap viewport, always shown | `hsla(0,0%,50%,18%)` | same |
| Minimap viewport, shown on hover | `hsla(0,0%,50%,25%)` | same |

## 2. Look — sizes and metrics

| Metric | Value | Source |
|---|---|---|
| Font family (macOS) | `Menlo` | `Preferences (OSX).sublime-settings:4` |
| Font size | 12 pt | `Preferences.sublime-settings:127` |
| Line spacing (`line_spacing`) | 1.0 → `line_height = round(font_height × 1.0)` | `Preferences.sublime-settings:213`; `View::set_line_height` `0x1002d7d14` |
| Tab size | 4 spaces | `Preferences.sublime-settings:109` |
| Translate tabs to spaces | false | `Preferences.sublime-settings:115` |
| Margin columns | 4 | `Preferences.sublime-settings:33` |
| Caret width | 2 px | `View::get_caret_width()` `0x1002eb5b4` returns `2` |
| `caret_extra_width` | 0 | `Preferences.sublime-settings:293` (also a binary setting key `0x1005f9f1d`) |
| `caret_extra_top` / `caret_extra_bottom` | 0 / 0 | `Preferences.sublime-settings:297,300` |
| Caret style | `smooth` | `Preferences.sublime-settings:285` |
| `draw_centered` | false | `Preferences.sublime-settings:36` |
| `show_line_numbers` | true | `Preferences.sublime-settings:24` |
| `hide_minimap` | false | `Preferences.sublime-settings:199` |
| Minimap scale | 1/3 of the text (`SCALE = 3`) | `SkylineMinimap::draw()` `0x10032547c` — the constant `3.0` at `0x1006613a0` (minimap line height = `line_height / 3`, gutter half as wide) |
| Tab label and close symbol font size | UI font size + 4 pt | `src/view/tabs.rs` |
| Tab bar height | 34 px | `Default.sublime-theme:625` `"tab_height": 34` (default `square`/`angled` style, `Default.sublime-theme:43-44`; the `rounded` style is 32) |
| Menu placement | macOS uses the system menu bar. On Windows, the menu and window controls share a title bar above the document tabs. Narrow Windows windows group the menus under Menu. Linux shows a menu row above the tabs. | `src/menu/macos.rs`, `src/view.rs` and `src/view/title_bar.rs` |
| Menu groups and toggles | File, Edit, Search, View, Text, Window, and Help share the same layout across platforms. A checkmark shows the active window's toggle state. | `src/menu.rs` |
| Interface language | Follow the system preference at startup. English (US) and Simplified Chinese can be selected explicitly. Missing messages use English. | `src/i18n.rs` and `src/prefs.rs` |
| macOS window controls | AppKit buttons are centered in the tab bar of the main window and of detached or restored windows. The leading inset follows the measured button group width and is removed in fullscreen. | `src/ui/workspace.rs`, `src/ui/macos_window.rs` and `src/view/tabs.rs` |
| macOS window drag area | A fixed 32 egui points of blank space separates the measured traffic-light area from the first tab. It stays outside the tab scroll/clip region. At least 64 egui points at the far right of the tab bar remain available too, including the remaining empty tab-bar space. Both reserved regions are removed in fullscreen. Tab gestures stay with egui, including when they cross blank space. Drag within the bar to reorder, or outside it to detach. | `TITLE_LEADING_DRAG_WIDTH` and `TITLE_DRAG_WIDTH` in `src/theme.rs`, `src/view/tabs.rs`, `src/view/tab_drag.rs` and `src/ui/macos_window.rs` |
| Tab list scrolling | Hover the tab list and scroll vertically with a mouse wheel or horizontally with a trackpad to reveal overflowing tabs. Scrolling keeps the active tab and tab order unchanged. The direction mapping applies only to the tab list. | `tab_bar` in `src/view/tabs.rs` |
| Tab and sidebar appearance | Tabs fill the 34-point bar height with no top inset. The active tab has rounded top corners and the editor background at its lower edge. In the sidebar tree, open files use a subtle background and the active file uses a stronger one. Keyboard focus uses an accent outline. | `src/view/tabs.rs`, `src/view/sidebar.rs` and `src/view/widgets/tab_bar.rs` |
| Tab left/right inner margin | 12 px | `Default.sublime-theme:578` |
| Tab minimum width | 48 px | binary `register_tabset_control_initializer` `0x1003d0c8c` → defaults `f100=48`, `f104=0` (overlap), `f108=0` (=auto) |
| Tab horizontal padding | 20 px | `edit_window::apply_settings` `0x1003120b4` @ `0x1003134a4`: `mov w8, #20; str w8, [x19, #104]` (the value read from `tab_width`) |
| `tab_overdraw` | true | `Preferences.sublime-settings:175` |
| Sidebar tree rows (axtext) | 24 egui points high with 12 points of indentation per folder level, reduced when the sidebar is narrow. | `src/theme.rs` and `src/view/sidebar.rs` |
| Sidebar toggle | A 24-point icon at the far left of the full-width bottom status bar, before Git and status messages. Active tint reflects sidebar visibility and the tooltip says Show/Hide Sidebar. It reuses the menu command and persists the user preference, including in empty windows. The tab bar contains no sidebar toggle. Settings retains its separate pane layout. | `src/view/status.rs` and `src/view/widgets/status_bar.rs` |
| Sidebar width (axtext) | Initial width is 240 egui points. Drag the right edge to resize between 120 and 480 points, capped at 60% of the window width. | Estimated axtext layout values in `src/theme.rs` and `src/view/sidebar.rs` |
| Status bar placement (axtext) | Spans the window below the sidebar and editor. The sidebar toggle, Git item, status messages, editor indicators and console toggle share a vertically centered row. Status text uses the same 11-point monospace font. | `src/view/status.rs` |
| Git status bar item | Shows the active file's repository branch and an outlined count of changed files when the count is positive. Clicking opens Source Control for that repository. Git diffs show their own repository. | `src/view/status.rs` and `src/ui/source_control.rs` |
| Selection character count | Appears first in the right-hand status group for a nonempty selection. The total across all selections counts Unicode scalar values and one character per document line break. | `src/buffer.rs` and `src/view/status.rs` |
| Status bar content margin | `[8, 0, 8, 0]` | `Default.sublime-theme:2411` |
| Panel row padding | `[16, 2, 4, 2]` | `Default.sublime-theme:226` |
| Overlay / quick-panel row padding | `[6, 4, 6, 4]` | `Default.sublime-theme:1286` |
| Widget content margin | 4 px | `Default.sublime-theme` `text_widget` / `overlay_control:1282` |
| UI font sizes | 11 / 12 / 13 / 24 (sm / base / lg / title) | `Default.sublime-theme:5-8` |
| Minimap text size | 1/3 of the editor font, gutter = 6 px | `SkylineMinimap::draw()` `0x10032547c` |
| Ruler | Visible at column 80, 1 logical point wide, theme color. Enable, columns, width and color are configurable. | [axtext defaults](data/Preferences.default.jsonc), initial column from `Preferences.sublime-settings:46` |
| Scroll speed | 1.0 | `Preferences.sublime-settings:250` |
| `overlay_scroll_bars` (macOS) | `enabled` | `Preferences (OSX).sublime-settings:6` |
| `gpu_window` (macOS) | false | `Preferences (OSX).sublime-settings:5` |
| Window default size | 1100 × 700 logical points | [axtext defaults](data/Preferences.default.jsonc). The initial reference value was estimated. |
| Right navigation | Code outline by default (`code_outline = true`, `hide_minimap = false`). Search names/signatures; click to reveal a block and hover for a preview of at most 24 lines and 160 characters per line. Functions/classes use lexical ranges for Rust, Python, JavaScript/TypeScript, C/C++, R and Shell; this is not a semantic parser. | `src/code/blocks.rs` and `src/view/outline.rs` |
| Outline following and blocks | `outline_follow_editor = true`; changing the editor's active/visible block reveals its directory entry. `outline_show_brackets = false`; enable to include `{}`, `()` and `[]`. The checkboxes save user overrides. | `src/view/outline.rs`, `src/commands.rs` and `data/Preferences.default.jsonc` |
| Outline refresh | Waits 150 ms after the most recent edit before starting a background scan. The previous entries remain visible while new positions are computed. Jump, preview and following resume once the new outline is ready. | `src/code/blocks.rs` and `src/view/outline.rs` |
| Right navigation width | Outline: `outline_width = 240` logical points, clamped to 160–480 and at most 45% of the pane. Minimap: 90 logical points. Hides at 360 points of pane width and appears at 384 points. Simplified layout hides right navigation. Settings preview keeps the minimap. | `src/view/editor.rs`, `src/prefs.rs` and `MINIMAP_W` in `src/ui.rs` |
| Command console | Closed by default. A 24-point toggle at the far right of the bottom status bar shows or hides it independently of right navigation. The default width is 42% of the active editor pane, clamped to 240–420 logical points and then capped at 55% of the pane. The pane must have at least 160 × 72 logical points. Drag the 6-point divider to resize. The console keeps at least 96 points or 40% of a narrow pane, whichever is smaller. The editor text area keeps at least 160 points or 33% of a narrow pane, whichever is smaller. The window retains the chosen width when the console is hidden. | `src/view/status.rs`, `src/view/widgets/status_bar.rs`, `src/view/editor.rs` and `src/view/console.rs` |
| Editor scrollbar track | 10 logical points | `scrollbar` in `src/view/editor.rs` |

## 3. Behaviour

| Rule | Value / behaviour | Source |
|---|---|---|
| Word wrap | `auto` | `Preferences.sublime-settings:80` |
| `wrap_width` | 0 (= use the margin) | `Preferences.sublime-settings:83` |
| `word_wrap_at_preceding_space` | false | `Preferences.sublime-settings:91` |
| Line endings | LF for new buffers by default. Opened files retain their separators, including mixed endings. Explicit conversion and matching EditorConfig rules can change them. | `src/buffer.rs` and `src/editorconfig.rs` |
| Default encoding | UTF-8. Automatic open checks for a Unicode BOM, then valid UTF-8 before using the fallback for regular documents. GBK, GB18030, Big5, Shift_JIS, EUC-KR, Windows-1252, ISO-8859-1 and BOM-less UTF-16 can be chosen explicitly. Saving an opened file preserves its encoding and BOM until explicit conversion. The destination's EditorConfig charset supplies the first-save default for new untitled files. | `src/file_io.rs`, `src/buffer/persistence.rs` and `src/prefs.rs` |
| Column selection | Alt/Option-click toggles a caret. Alt/Option-drag (also Alt+Shift-drag) creates one region per visual row using actual glyph positions, expanded tabs and grapheme-safe endpoints. A 3-point movement starts the rectangle. Short rows clamp to their ends without virtual spaces; folded lines are excluded. Dragging past the vertical pane edges scrolls it. Escape collapses multiple regions to the primary caret and restores keyboard focus; status shows the region count. Explicit selection changes separate subsequent edits from earlier typing in undo history. | `src/ui/selection.rs`, `src/paint/selection.rs`, `src/buffer.rs` and `src/view/editor/selection.rs` |
| Detect indent | true | `Preferences.sublime-settings:121` |
| Typing assistance | `auto_close_brackets`, `auto_close_quotes`, `auto_surround`, `auto_delete_pairs` and `auto_indent` default to true, with independent user overrides. Code typing completes `()`, `[]`, `{}` and language-appropriate quotes; matching closers skip without changing the document. Selections retain their direction inside wrapping pairs. Backspace deletes empty pairs, including Python triple quotes and Rust raw-string delimiters. Empty bracket pairs expand on Enter, with indentation on the body and closer lines. Python/YAML colons, Shell `then`/`do` and open brackets increase indentation after ignoring comments/literals. A closing bracket on a whitespace-only prefix aligns to an opener within the preceding 512 lines. Plain Text and simplified large-file mode use literal typing; base indentation can still continue. IME commits remain literal. Paste removes bidirectional controls by default. Pair/surround/newline operations create separate undo boundaries. | `src/buffer/typing.rs`, `src/code.rs`, `src/syntax.rs`, `src/commands.rs` and `data/Preferences.default.jsonc` |
| Invisible characters | Ordinary whitespace defaults to `draw_white_space = "none"`; modes are `none`, `selection` (legacy `tracking` alias), `boundary`, `trailing` and `all`. Boundary excludes single spaces between words. `show_spaces`, `show_tabs` and `show_unicode_whitespace` default true and are filtered by the mode. Spaces are dots, tabs are spanning arrows, Unicode spaces are hollow markers. `show_line_endings = false` is independent; `line_ending_style = "symbol"` can be `name` for actual LF/CRLF/CR per separator. No marker is added for soft wraps or after EOF. `show_control_characters = true`, `control_character_style = "name"` (`codepoint` optional) display C0/C1, ZWSP, embedded BOM, SHY and WJ as labels and bidirectional controls as `↔`. Codepoint mode displays U+ labels. Both modes map display columns back to buffer columns. Joiners/variation selectors remain unchanged. Color overrides default null: `whitespace_color`, `trailing_whitespace_color`, `control_character_color`. Menu mode selection and toggles persist single user keys. Display changes preserve original buffer, clipboard and file bytes. | `src/prefs/invisibles.rs`, `src/paint/invisibles.rs`, `src/view/editor/invisibles.rs` and `data/Preferences.default.jsonc` |
| Bidirectional control removal | `remove_bidi_controls_on_paste = true` filters bidirectional controls when pasting into a document. The Edit menu and command palette can clean the selected ranges or the whole document when there is no selection. Manual removal supports undo. | `src/commands.rs`, `src/buffer.rs`, `src/prefs/invisibles.rs` and `data/Preferences.default.jsonc` |
| Trim trailing whitespace on save | false | `Preferences.sublime-settings:64` |
| Ensure newline at EOF on save | false | `Preferences.sublime-settings:71` |
| Copy and cut selections | All nonempty selections are copied in document order, separated by LF. Cut deletes the same selections as one undo transaction. With no selection, `copy_with_empty_selection` enables copying the current line or cutting all caret lines with one LF per line in the clipboard. | `src/buffer.rs` and `src/commands.rs` |
| Selection matches | A single selection containing non-whitespace text on one logical line outlines other exact, case-sensitive occurrences in the active editor pane. Visible text follows the renderer's wrapping and clipping. An open Find or Replace panel with a query takes priority. | `src/view/editor.rs` and `src/view/editor/selection.rs` |
| Default invisible characters | Each checkbox in Settings records an explicit show or hide value for its character or line ending. An explicit show value displays the marker throughout the document. Entries without overrides follow the whitespace mode and the category switches. The override map defaults to empty. | `data/Preferences.ui.json`, `src/prefs/invisibles.rs`, `src/paint/invisibles.rs` and `src/view/editor/invisibles.rs` |
| Copy with empty selection | true (copy whole line) | `Preferences.sublime-settings:208` |
| Highlight line | true | `Preferences.sublime-settings:268` |
| Draw white space | `none` | `Preferences.sublime-settings:277` |
| Mouse click spacing | 20 px | binary `.rdata` `0x1005db1a8` → `f104` in `register_tabset_control_initializer` (used as the click slop) |
| Find: incremental | true; `highlight` true; `preserve_case` false; `reverse` false; `whole_word` false; `wrap` true | keymap `show_panel` args, `Default (OSX).sublime-keymap:254-279` |
| `incremental_find_delay` | 0.2 s | `Preferences.sublime-settings:217` |
| Multi-caret: add next occurrence | `Cmd+D`, word-scoped | keymap `find_under_expand`, `Default (OSX).sublime-keymap:42` |
| `find_selected_text` | true | `Preferences.sublime-settings:244` |
| Find in selection | A toggle in Find and Replace limits queries and replacements to one selected range. Search operates on the selected text and the range follows replacements. A different document revision invalidates the stored range. | `src/commands/find.rs`, `src/search.rs` and `src/view/panels.rs` |
| Save | The first save of an untitled file and Save As open the system save dialog. Writes use atomic replacement. Saving existing files preserves extended attributes on macOS and Linux. Large documents save in the background. A changed file or existing Save As target requires confirmation. | `src/ui/files.rs` and `src/file_io.rs` |
| Close files | Close File and Close All Files resolve unsaved documents through save, discard or cancel. Closing or detaching the last tab leaves an empty window without an automatic Untitled tab. Empty windows can create/open files or edit settings, and persist through Workspace restoration. Close All Files uses Option+Cmd+W on macOS and Ctrl+Alt+W on Windows/Linux. | `src/ui/files.rs`, `src/cmd.rs`, `src/ui/tab.rs` and `src/ui/workspace/persistence.rs` |
| Git | Native sidebar and read-only diff tabs backed by system Git 2.23+. Enabled by default (`git_enabled = true`, `git_executable = "git"`). Select/init repositories, stage/unstage, commit the index, browse 30 recent commits, create/switch branches, add remotes, fetch, fast-forward pull and push. Each command has a 45-second timeout and a 4 MiB output limit. Writes are serialized. Switch/pull require clean disk state and no unsaved repository documents across axtext windows. Existing credentials/SSH agent are used without terminal prompts. | `src/git.rs`, `src/ui/source_control.rs` and `src/view/git.rs` |
| Activity bar and Git display | A 44-point native icon rail provides files, Find in Files, Git (when enabled) and settings. Clicking an active sidebar icon collapses the sidebar. Git shows a changed-file badge, compact staged/working groups, file icons/status and hover actions. Ctrl+Shift+G opens Git on all platforms. Read-only diff tabs default to aligned columns with shared vertical scrolling; panes below 620 points use the unified view. Rows are 20 points. The user can select unified view at any width. Escape or the close-tab shortcut closes only the diff; temporary comparisons are not restored in Workspace. | `src/view/activity.rs`, `src/view/icons.rs`, `src/view/git/diff.rs`, `src/view/diff.rs` and `src/diff.rs` |
| Local file comparison | File → Compare Files opens one temporary read-only comparison per window. Reads both saved files on a worker and checks file stamps. Each file may have up to 4 MiB and 100,000 lines. The diff calculation has a 2-second deadline and shows 3 lines of context. Line endings are normalized while missing final newlines remain significant. Ignores whitespace within lines only when selected. Uses the same aligned and unified rendering as Git. | `src/diff/compare.rs`, `src/ui/files/comparison.rs` and `src/view/diff.rs` |
| CSV/TSV preview | View → Toggle CSV/TSV Table Preview opens a read-only view of the current buffer. Background parsing uses the filename extension and rejects paged buffers, decoded text over 4 MiB, more than 100,000 records including the header, or more than 256 columns. Fixed 26-point header content and virtualized 22-point row content. Header and cell content are centered. Hovering truncated text shows a wrapped preview of up to 4 KiB and 16 display lines with an omission hint when needed. First record is the header by default. Sort and filter affect display order. Edit Text or Escape restores the text editor. | `src/table.rs`, `src/ui/table_preview.rs` and `src/view/table_preview.rs` |
| Text line tools | Sort, exact deduplication, blank-line removal and trimming use whole logical lines. With one empty selection the scope is the document. Adjacent selection ranges form one group. Each edit is one undo step. | `src/buffer/text_tools.rs` |
| Custom editor shortcuts | The `key_bindings` object stores user overrides for the default [editor shortcuts](docs/shortcuts.md#custom-editor-shortcuts). The settings form records single key combinations and writes to the shared JSON draft. Configured keys use stable command IDs and are dispatched while the document has focus. | `src/prefs/key_bindings.rs`, `src/ui/keys.rs` and `src/ui/settings_page/shortcuts.rs` |
| External commands | `external_commands` defaults to an empty list. User commands run from the palette or an editor shortcut, with path substitution in individual arguments and working directory. Each window runs one program at a time and displays stdout, stderr and exit status in the read-only output panel. Output lines are capped at 4096 input bytes and the panel holds 400 lines. | `src/prefs/external_commands.rs`, `src/ui/external_commands.rs` and `src/ui.rs` |
| Command console history | The window keeps 100 command entries and 400 output entries. Output scrolls independently of the editor and follows new entries at the bottom. Command input is capped at 1,024 characters and wraps to the pane width. It grows to five display lines where the pane has space and scrolls within the field beyond that. Each window loads Starlark `.star` plugins up to 64 KiB each from `plugins/` beside the user's preferences. Window startup, opening the console, and choosing Plugins → Reload Plugins refresh the list in the background. The process shares compiled built-in modules and refreshes reuse compiled code for files with identical contents. Plugins process up to 8 MiB of document text. The interpreter checks a one-second execution deadline, 200,000 ticks, and 64 MiB of interpreter heap. Each successful plugin can print up to 400 lines and 64 KiB including newlines. | `src/ui/console.rs` and `src/view/console.rs` |
| Code snippets | Python `def` and Rust `fn` expand with Tab. The `snippets` preference replaces the default templates by language and prefix. Expansion uses a single caret, inherits indentation and creates one undo step. Tab and Shift+Tab navigate numbered stops. | `data/Preferences.default.jsonc`, `src/prefs/snippets.rs` and `src/buffer/snippets.rs` |
| Find Across File Pages | Searches the preview file with a literal query of up to 4,096 characters and returns up to 2,000 results. A result opens its starting page. The search and jump check the file stamp. | `src/project_search/preview.rs` and `src/ui/project_search.rs` |
| Find in Files | Searches all sidebar roots in the background. Single-file search options and shortcuts are separate. The file size limit is 32 MiB and the result limit is 2,000 matches. The current window's loaded buffers take precedence over disk reads. | `src/project_search.rs`, `src/ui/project_search.rs` and `src/view/project_search.rs` |
| Quick Open | Enumerates project files and prepares their search text in the background. Shows up to 400 candidates for an empty query or the 400 highest-ranked matches for a typed query. The query searches all enumerated files. | `src/ui/directories.rs`, `src/cmd.rs` and `src/view/palette.rs` |
| Plugin execution | One Starlark command can run per window at a time. The worker uses a text snapshot without copying undo history. Edits apply as one undo step to the original tab after a document and selection check. Commands that finish after their source changes report a discarded result. | `src/ui/console.rs` and `src/buffer.rs` |
| Git refresh and explorer decorations | Native filesystem events invalidate paths; `git status --porcelain=v1 -z` determines the actual state. Automatic checks are spaced at least 250 ms apart; batches above 256 paths use a full status check. File changes reuse branch/history/config metadata; index changes refresh status, and refs/config changes request a complete repository snapshot. Object/log/lock events are ignored and optional Git locks are disabled. Unchanged snapshots/diffs keep their shared objects. Only affected file/ancestor decorations and the affected open diff update. Repository ownership for open files and project folders is rechecked in the background every 30 seconds or when the watcher detects a Git directory change. Native watcher failure falls back to 3-second checks. Manual Refresh performs a full check. Git colors and letters (`M/A/U/R/D/!`) reflect saved/index state; folders show an aggregate dot and tooltip count. Unsaved memory edits retain the separate tab dirty marker. | `src/git/refresh.rs`, `src/ui/source_control.rs`, `src/ui/source_control/decorations.rs` and `src/view/sidebar.rs` |
| Startup | Launching without files or a saved workspace opens a blank untitled document. Windows starts in the GUI subsystem. Help, version and screenshot commands can attach to the calling console when stdout is unavailable. Screenshot mode can open the rendering sample. | `src/main.rs`, `src/ui.rs` and `src/ui/screenshot.rs` |
| Recovery | Enabled by default. Every 2 seconds, queue unsaved revisions on one background writer per workspace. Report failures and retry on the next check. Quit waits for the latest drafts before committing the workspace. New workspaces and drafts store absolute document paths. Restore available drafts even with file arguments or an unreadable session. Launch without file arguments to restore windows, tab order, active tabs, selections and scroll positions. Closing a tab or window resolves unsaved changes before removing it from the workspace. | `hot_exit` in `src/prefs.rs`, `src/ui/workspace.rs` and `src/session.rs` |
| Settings editor | Appends a single Settings tab after the document tabs and opens the searchable form. Interface and theme settings appear first. The category list becomes a dropdown in narrow windows. Fluent supplies labels and descriptions. Global search matches that text and preference keys, which appear on hover. Switching tabs preserves the settings draft and document split. The JSON view shows read-only defaults with localized comments beside the original user draft. Both views share the draft and save validation. Saving valid user preferences from axtext or another editor updates all open windows and preserves unsaved settings drafts. Closing a settings tab prompts for unsaved changes. Save errors appear in a modal dialog. Reset removes the user key and shows the inherited value. | `data/Preferences.ui.json`, `src/view/settings.rs`, `src/ui/settings_page.rs`, `src/prefs/form.rs`, `src/prefs/defaults.rs` and `locales/*.ftl` |
| Text storage | Parsed documents intern up to 512 distinct short rows (at most 64 UTF-8 bytes), share empty rows and consecutive identical rows, and pack ordinary rows into shared blocks of up to 64 KiB. Automatic decoding tries 1 MiB blocks for files from 8 MiB, falling back to whole-file decoding for BOMs or invalid UTF-8. Rows of 64 KiB or more use persistent Ropey chunks. Edited chunked rows below 32 KiB return to contiguous storage. Full-row consumers can materialize a contiguous copy on demand. Undo snapshots share text and mixed line-ending metadata. UTF-8 decoding borrows the read buffer. Document searches that cannot cross a line ending prefilter adjacent packed rows together and look up positions within matching rows, with temporary scratch space for chunked rows. Nonempty patterns that can consume a bounded number of line endings use overlapping text blocks, up to eight context rows per block. Patterns with document-wide anchors, zero-width cross-line alternatives or longer spans search temporary whole-document text. Replacement recreates the necessary search text when expanding regex captures or preserving literal match case. File saves stream encoded rows into a temporary file. | `src/buffer.rs`, `src/buffer/persistence.rs`, `src/file_io.rs` and `src/search.rs` |
| Simplified editor layout | Opening or editing enters simplified layout at 8 MiB of estimated text, above 100,000 logical lines, or above 4,096 bytes in a line. Undo and redo restore the layout mode of their document version. | `src/buffer.rs` |
| Large file opening | Multiple file requests run in the background at any size. File loading uses four shared workers, preserves request order in tabs, and applies at most four completed loads per UI update. Concurrent loads use a configurable source-byte budget of 256 MiB by default. A file above the budget loads on its own. Single files open in the background from 8 MiB. Read-only paged preview starts at 1 GiB and counts up to 1 MiB per load against the budget. Preview uses the explicit encoding or BOM when available, and otherwise tries UTF-8 before the configured fallback. A CRLF at a page boundary stays on the page containing CR. | `src/loading.rs` and `src/file_io.rs` |

### 3b. Input method (observed in the executable)

The main binary names the whole macOS text-input client set —
`insertText:replacementRange:`, `setMarkedText:selectedRange:replacementRange:`,
`hasMarkedText`, `markedRange`, `unmarkText`, `discardMarkedText` — so
input-method composition (Pinyin, Kana …) shows as marked text inline at the
caret and commits as one unit. The rebuild matches this: it claims the input
method for the text area (egui `output.ime`, which the integration turns into
`set_ime_allowed(true)`). Underlined preedit occupies space in the displayed
line, including soft wraps and replacement of a same-line selection. The
document receives the committed text in a single undo group. Tab stays with
the input method during composition (`src/ui/input.rs`, `src/ui/keys.rs`, and
`src/paint/preedit.rs`). For glyphs missing from the active font
family, egui queries the native system font provider, then the fallback font
directories. The release ships Symbols Nerd Font Mono, Noto Sans Symbols 2,
Noto Sans Symbols, and Noto Music in `fonts/`. The [font guide](fonts/README.md)
lists the search order.

## 4. Keybindings reproduced (macOS "super" = Cmd, "primary" = Ctrl)

From `Default (OSX).sublime-keymap` (950 lines) — the ones this build implements:

`super+n` new_file · `super+o` open_file · `super+s` save · `super+shift+s` save_as ·
`super+alt+s` save_all · `super+w` close_file · `super+z` undo · `super+shift+z` redo ·
`super+x`/`super+c`/`super+v` cut/copy/paste · `super+a` select_all · `super+shift+l`
split_selection_into_lines · `super+d` find_under_expand · `super+k super+d` find_under_expand_skip ·
`super+/` toggle_comment · `super+shift+d` duplicate_line · `super+shift+k` delete_line ·
`super+shift+u`/`super+ctrl+u` upper/lowercase · `super+shift+j` join_lines · `super+l` select_line ·
`primary+shift+up/down` select_lines · `super+g`/`super+shift+g` find_next/find_prev ·
`super+f` incremental_find panel · `super+alt+f` replace panel · `super+i` incremental find ·
`super+p` plugin search · `super+t` goto file · `super+shift+p` command palette ·
`primary+g` goto line · `super+alt+left/right` prev/next sheet ·
`super+[`/`super+]` indent/outdent · `super+enter` run_tile_command(add_line_below) ·
`super+shift+enter` add_line_above · `primary+super+up/down` swap_line_up/down ·
`f5` toggle_record · `f6` toggle_preserve_case · `f4` next result ·
`super+shift+up/down` select_line (up/down variants) · `primary+shift+d` duplicate_line (linux-style).

The [platform shortcut table](docs/shortcuts.md#document-navigation-and-editing) lists
the document editor bindings. The Plugins menu lists Search Plugins, Open
Plugins Folder, and Reload Plugins. Plugin search matches command names, titles,
and descriptions and opens the console prompt for required arguments. The result
list shows up to eight rows at a time, with the description below each command
and a tooltip when text is truncated.

Tab inserts a tab or the configured indentation
spaces at each caret. In space indentation mode, Tab and Backspace move to the
next or previous indentation stop by adding or deleting leading spaces.
In Plain Text, Tab replaces a selection within one line. A selection spanning
multiple lines or a selection in a code editing mode indents the affected lines.
Shift+Tab outdents the current or selected lines. Both keys keep focus in the
editor and move between the two input fields in the Replace panel.
macOS Control+K cuts the selection or the rest of
the logical line. At the end of a line it cuts the newline. Control+Y pastes the
most recent such cut from an application-local clipboard. Control+O inserts a
newline with the caret before it. Control+T transposes adjacent graphemes and
Control+L centers the caret vertically. Command+Delete deletes to the start of
the line. Home and End scroll the viewport to the document boundaries.

Each logical line acts as a paragraph for keyboard navigation. macOS Option+Up
and Option+Down reach the start or end of the current line, then progress to a
neighboring line. Windows Ctrl+Down reaches the next line start. Linux Ctrl+Down
reaches the current or next line end. Windows Ctrl+Right reaches the next word
start. Windows and Linux Page Up and Page Down move the caret with the viewport.
macOS switches to caret movement when Shift is held to extend the selection.

## 5. Current implementation coverage

The command palette and input routing live in `src/commands/prompts.rs`, `src/ui/input.rs` and `src/ui/keys.rs`. Alt-click adds or removes a caret; Alt/Option-drag and Alt+Shift-drag select columns, and Ctrl+Tab switches documents. The editor supports IME preedit and commits, indentation guides, basic folding, a code outline, Find in Files and native Git controls. The Python plugin host, general macro engine, LSP, vim mode, remote editing, cloning, a dedicated merge-conflict resolver and auto-updating remain outside the current implementation.
