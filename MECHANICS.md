# MECHANICS — what the rebuild implements, and where each number came from

Target studied: `/Applications/Sublime Text.app` (build 4152, `sublime_text` Mach-O universal
binary, sha256 `29c0478e…22997`), plus its read-only resource packages.
The reference values below come from files and binary inspection. Entries citing
axtext source describe the current implementation.
See the [machine-readable values](mechanics.json).

## 1. Look — colours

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
The active theme maps those scopes to the palette above. Automatic syntax
detection is the default, and each tab can select a grammar or Plain Text.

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
| Tab bar height | 34 px | `Default.sublime-theme:625` `"tab_height": 34` (default `square`/`angled` style, `Default.sublime-theme:43-44`; the `rounded` style is 32) |
| Menu placement | macOS system menu bar, Windows and Linux window top | `src/menu/macos.rs` and `src/view.rs` |
| Interface language | Follow the system preference at startup. English (US) and Simplified Chinese can be selected explicitly. Missing messages use English. | `src/i18n.rs` and `src/prefs.rs` |
| macOS window controls | AppKit buttons centered in the tab bar. The leading inset follows the measured button group width and is removed in fullscreen. | `src/ui.rs` and `src/view.rs` |
| macOS window drag area | At least 64 egui points of blank space before the Sidebar button, with the remaining empty tab-bar space included. Tabs and buttons keep their own pointer handling. | `TITLE_DRAG_WIDTH` in `src/theme.rs` and `src/view.rs` |
| Tab and sidebar appearance | The active tab has rounded top corners and the editor background at its lower edge. In the sidebar tree, open files use a subtle background and the active file uses a stronger one. Keyboard focus uses an accent outline. | `src/view.rs`, `src/view/sidebar.rs` and `axeguiponent::TabBar::connected` |
| Tab left/right inner margin | 12 px | `Default.sublime-theme:578` |
| Tab minimum width | 48 px | binary `register_tabset_control_initializer` `0x1003d0c8c` → defaults `f100=48`, `f104=0` (overlap), `f108=0` (=auto) |
| Tab horizontal padding | 20 px | `edit_window::apply_settings` `0x1003120b4` @ `0x1003134a4`: `mov w8, #20; str w8, [x19, #104]` (the value read from `tab_width`) |
| `tab_overdraw` | true | `Preferences.sublime-settings:175` |
| Sidebar tree rows (axtext) | 24 egui points high with 12 points of indentation per folder level, reduced when the sidebar is narrow. | `src/theme.rs` and `src/view/sidebar.rs` |
| Sidebar width (axtext) | Initial width is 240 egui points. Drag the right edge to resize between 120 and 480 points, capped at 60% of the window width. | Estimated axtext layout values in `src/theme.rs` and `src/view/sidebar.rs` |
| Status bar placement (axtext) | Spans the window below the sidebar and editor. | `src/view.rs` |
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
| Minimap width | 90 logical points when available | `MINIMAP_W` in `src/ui.rs`. The minimap is hidden when the editor area is at most 360 points wide or uses the simplified layout. |
| Editor scrollbar track | 10 logical points | `src/view.rs` editor layout |

## 3. Behaviour

| Rule | Value / behaviour | Source |
|---|---|---|
| Word wrap | `auto` | `Preferences.sublime-settings:80` |
| `wrap_width` | 0 (= use the margin) | `Preferences.sublime-settings:83` |
| `word_wrap_at_preceding_space` | false | `Preferences.sublime-settings:91` |
| Line endings | LF for new buffers by default. Opened files retain their separators, including mixed endings. Explicit conversion and matching EditorConfig rules can change them. | `src/buffer.rs` and `src/editorconfig.rs` |
| Default encoding | UTF-8. A Unicode BOM takes precedence on open. GBK and BOM-less UTF-16 can be chosen explicitly. | `src/file_io.rs` and `src/prefs.rs` |
| Detect indent | true | `Preferences.sublime-settings:121` |
| Trim trailing whitespace on save | false | `Preferences.sublime-settings:64` |
| Ensure newline at EOF on save | false | `Preferences.sublime-settings:71` |
| Copy and cut selections | All nonempty selections are copied in document order, separated by LF. Cut deletes the same selections as one undo transaction. | `src/buffer.rs` and `src/commands.rs` |
| Copy with empty selection | true (copy whole line) | `Preferences.sublime-settings:208` |
| Highlight line | true | `Preferences.sublime-settings:268` |
| Draw white space | `none` | `Preferences.sublime-settings:277` |
| Mouse click spacing | 20 px | binary `.rdata` `0x1005db1a8` → `f104` in `register_tabset_control_initializer` (used as the click slop) |
| Find: incremental | true; `highlight` true; `preserve_case` false; `reverse` false; `whole_word` false; `wrap` true | keymap `show_panel` args, `Default (OSX).sublime-keymap:254-279` |
| `incremental_find_delay` | 0.2 s | `Preferences.sublime-settings:217` |
| Multi-caret: add next occurrence | `Cmd+D`, word-scoped | keymap `find_under_expand`, `Default (OSX).sublime-keymap:42` |
| `find_selected_text` | true | `Preferences.sublime-settings:244` |
| Save | Atomic replacement. Large documents save in the background. A changed file or existing Save As target requires confirmation. | `src/file_io.rs` and `src/commands.rs` |
| Recovery | Enabled by default. Checkpoint unsaved buffers every 2 seconds. Quit waits for the latest drafts before committing the workspace. New workspaces and drafts store absolute document paths. Launch without file arguments to restore windows, tab order, the active tabs, selections and scroll positions. Closing a tab or window resolves unsaved changes before removing it from the workspace. | `hot_exit` in `src/prefs.rs`, `src/ui/workspace.rs` and `src/session.rs` |
| Text storage | Parsed documents share at most 512 distinct repeated rows of up to 64 UTF-8 bytes. Undo snapshots share text and mixed line-ending metadata. UTF-8 decoding borrows the read buffer. Search results release their text when no matches exist. | `src/buffer.rs`, `src/file_io.rs` and `src/search.rs` |
| Simplified editor layout | Opening or editing enters simplified layout at 8 MiB of estimated text, above 100,000 logical lines, or above 4,096 bytes in a line. Undo and redo restore the layout mode of their document version. | `src/buffer.rs` |
| Large file opening | Multiple file requests run in the background at any size. File loading uses four shared workers, preserves request order in tabs, and applies at most four completed loads per UI update. Single files open in the background from 8 MiB. Read-only paged preview from 1 GiB with 1 MiB pages. | `src/loading.rs` and `src/file_io.rs` |

### 3b. Input method (observed in the executable)

The main binary names the whole macOS text-input client set —
`insertText:replacementRange:`, `setMarkedText:selectedRange:replacementRange:`,
`hasMarkedText`, `markedRange`, `unmarkText`, `discardMarkedText` — so
input-method composition (Pinyin, Kana …) shows as marked text inline at the
caret and commits as one unit. The rebuild matches this: it claims the input
method for the text area (egui `output.ime`, which the integration turns into
`set_ime_allowed(true)`), paints the in-progress text underlined at the caret,
commits it as a single undo group, and appends a system CJK font so Han glyphs
render instead of blank boxes (`src/ui.rs` install_fonts + IME claim,
`src/view.rs` preedit paint).

## 4. Keybindings reproduced (macOS "super" = Cmd, "primary" = Ctrl)

From `Default (OSX).sublime-keymap` (950 lines) — the ones this build implements:

`super+n` new_file · `super+o` open_file · `super+s` async_save · `super+shift+s` prompt_save_as ·
`super+alt+s` save_all · `super+w` close_file · `super+z` undo · `super+shift+z` redo ·
`super+x`/`super+c`/`super+v` cut/copy/paste · `super+a` select_all · `super+shift+l`
split_selection_into_lines · `super+d` find_under_expand · `super+k super+d` find_under_expand_skip ·
`super+/` toggle_comment · `super+shift+d` duplicate_line · `super+shift+k` delete_line ·
`super+shift+u`/`super+ctrl+u` upper/lowercase · `super+shift+j` join_lines · `super+l` select_line ·
`primary+shift+up/down` select_lines · `super+g`/`super+shift+g` find_next/find_prev ·
`super+f` incremental_find panel · `super+alt+f` replace panel · `super+i` incremental find ·
`super+p` goto overlay · `super+t` command palette · `super+shift+p` command palette ·
`super+r` goto symbol · `primary+g` goto line · `super+alt+left/right` prev/next sheet ·
`super+[`/`super+]` indent/outdent · `super+enter` run_tile_command(add_line_below) ·
`super+shift+enter` add_line_above · `primary+super+up/down` swap_line_up/down ·
`f5` toggle_record · `f6` toggle_preserve_case · `f4` next result · `primary+\`` show_panel console ·
`super+shift+up/down` select_line (up/down variants) · `primary+shift+d` duplicate_line (linux-style).

## 5. Current implementation coverage

The command palette and input routing live in `src/cmd.rs` and `src/ui.rs`. Alt-click adds a caret, Alt+Shift-drag selects columns, and Ctrl+Tab switches documents. The editor supports IME preedit and commits, indentation guides, and basic folding for code blocks. The Python plugin host, general macro engine, Find in Files, LSP, VCS integration, vim mode, remote editing, and auto-updating remain outside the current implementation.
