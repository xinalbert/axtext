# Settings reference

[axtext](../README.md) · [Editor guide](editor.md) · [Keyboard shortcuts](shortcuts.md)

[Preferences](#preferences) · [Theme and colors](#theme-and-colors) ·
[Interface language](#interface-language) · [Invisible characters](#invisible-characters) ·
[Typing assistance](#typing-assistance) · [Code snippets](#code-snippets) ·
[External commands](#external-commands)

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
[preference values](../data/Preferences.default.jsonc) with Fluent comments in the
current interface language. The user pane shows the original `Preferences.json`
text. The [form rules](../data/Preferences.ui.json) define category order,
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

Set `show_rulers` to `false` or use **View → Column Rulers** to
hide the column rulers. Set a color to `null` to use the theme color.
The same defaults file shows the switches and appearance settings for
indent guides, line highlighting, wrapping, the sidebar, and the minimap.

Existing `data/Preferences.json` files in the launch directory and saved
interface-language preferences still supply fallback values. Keys in the user
file take precedence. Menu and form changes update individual keys while
preserving existing JSONC comments and formatting.

## Theme and colors

In **Theme and colors**, choose the original dark (Default or dark) or light theme,
midnight, forest or paper. Click a swatch or enter a hex color. Individual
`ui_colors` entries override the preset across themes. Reset one row or the
whole group to restore inherited colors, then save.

## Interface language

Choose **View → Interface Language…** or open the command palette and search
for **Interface Language**. The choices are **Follow System**, **English (US)**,
and **简体中文**. The interface updates immediately and axtext remembers your
selection across launches. Missing messages fall back to English.

## Invisible characters

**View → Text Markers → White Space Display Mode…** chooses
`none`, `selection`, `boundary`, `trailing` or `all`. Boundary hides single spaces between words and keeps
indentation, repeated spaces and tabs. **White Space** switches between
hidden and all. The mode picker shows the current choice. These commands are
also available in the command palette, and changes save as user overrides.

Spaces use centered dots, tabs use arrows, and non-ASCII spaces such as NBSP,
narrow NBSP and ideographic space use hollow markers. **Line Endings** can be enabled independently. Choose a return-arrow symbol or actual
`LF` / `CRLF` / `CR` labels, including mixed endings. Only real separators get a
marker; soft wraps and the final empty line do not add one.

**Control Characters** is enabled by default. It reveals C0/C1 controls,
zero-width space, embedded BOM, soft hyphen, word joiner and directional formatting
characters as labels such as `<NUL>` and `<ZWSP>`, with a compact `↔` marker for
bidirectional controls. Set `codepoint` to use labels such as `<U+202E>`.
Display expansion keeps a mapping to the original
characters for clicks and selections; copying and saving retain the original
text. ZWJ, ZWNJ, combining marks and variation selectors keep their text shaping.
This does not add bidirectional layout support.

Pasting into a document removes bidirectional controls by default. Set
`remove_bidi_controls_on_paste` to `false` to preserve them. **Text → Remove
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
continues existing indentation when enabled. Paste and IME commits bypass
typing assistance. Paste applies the
[bidirectional-control preference](#invisible-characters). Structural edits
have separate undo steps.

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
