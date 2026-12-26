# Editor guide

[axtext](../README.md) · [Settings](settings.md) · [Keyboard shortcuts](shortcuts.md)

[Files and recovery](#files-and-recovery) · [Find and replace](#find-and-replace) ·
[Multiple carets](#multiple-carets-and-selections) · [Outline and minimap](#code-outline-and-minimap) ·
[Command console](#command-console) · [Plugins](#plugins) · [Split editing](#split-editing) · [Text tools](#text-tools) ·
[Syntax highlighting](#syntax-highlighting) · [Compare files](#compare-files) ·
[CSV and TSV](#csv-and-tsv-table-preview) · [Git](#git) · [Diagnostics](#about-and-diagnostics)

## Files and recovery

### Open and save

- Use **File → Open Folder…** to add a root to the current window's sidebar.
  Roots appear in the order they were added. Click a root to collapse it, or
  right-click it and choose **Remove Folder from Sidebar**. In the tree, open
  files have a subtle background and the active file has a stronger one.
- Right-click a sidebar item to open it to the side, open it with the system's
  default application, reveal it in the file manager, copy its full or relative
  path, rename it, or move it to Trash. Under **File → File Browser**, the same
  actions apply to the selected sidebar item or the active document.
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

### Tabs, windows and recovery

Scroll over the tab list to reveal more tabs: a normal mouse wheel scrolls
it horizontally, and trackpad horizontal scrolling also works. Drag tabs
within the bar to change their order. Drag blank tab-bar space to move a
macOS window.
Use **Window → Move Tab to New Window**, or drag a tab out of the tab bar and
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

## Find and replace

Find highlights matches as you type. Enter goes to the next match, Shift+Enter goes to the previous one, and Escape returns focus to the document. In Replace, Tab moves from Find to the replacement field. Enter in the replacement field replaces the current match and moves to the next. **Replace All** is one undo step. Enable `.*` for regex and use `$1` or `$name` for capture groups in replacement text.

To restrict Find and Replace to one range, select text before opening the panel and enable **In Selection**. Matches and regex anchors are evaluated within that range. The range adjusts to replacements. After editing the document directly, select text and reopen Find or Replace to set a new range.

Use the search icon or **Search → Find in Files…** to search all sidebar roots in the background. Enter a query, optionally filter filenames with `*.rs` or relative paths with `src/**/*.rs`, and press Enter or **Find**. Click a result under its filename to select the match. The search respects ignore files, skips hidden entries by default, and reads open files from the current window's buffers, including unsaved changes. It can be cancelled and skips symlinked entries and files over 32 MiB. Search results show up to 2,000 matches. Run the search again after changing a document or its file on disk.

For a paged document, use **Search → Find Across File Pages** or the command
palette to search across the file. Enter single-line literal text of up to
4,096 characters. The search reads pages in the background and returns up
to 2,000 matches. Click a result to open its page and select the visible
part of the match. The command supports UTF-8, UTF-16, Windows-1252, and
ISO-8859-1. Results show the page and the line within that page.

## Multiple carets and selections

Copy and Cut include all selected ranges in document order, separated by newlines. With `copy_with_empty_selection` enabled, Copy copies the current line, and Cut removes every caret line once and copies the lines with newline separators. Cut can be undone in one step.

**Alt-click** (Option-click on macOS) adds or removes a caret. Hold **Alt/Option**
and drag to select a rectangle across screen rows; **Alt+Shift-drag** also works.
Type, paste, Backspace or Delete to edit every selection together, and Undo to
restore the whole edit. **Escape** returns to one caret. The status bar displays
the number of selections. Column selection follows the actual glyph positions,
including tabs and Unicode grapheme boundaries; wrapped rows are independent and
folded lines are excluded. Short lines stop at their ends without padding spaces.
Dragging beyond the top or bottom edge scrolls the active pane. Use the gutter control or **Toggle Code Fold** in the command palette to fold a code block.

## Code outline and minimap

The right side shows a searchable **Code Outline** by default. It lists functions
and classes, highlights the block in view, and scrolls the list to follow the editor.
Click an entry to reveal its code, or hover to preview up to 24 lines. Enable
**Include bracket blocks** to browse `{}`, `()` and `[]`. Filtering searches the
entry names and signatures; the document's Find command searches its contents.
The outline uses lexical rules for Rust, Python, JavaScript/TypeScript, C/C++, R
and Shell. It is not a complete semantic parser; embedded languages, macros and
some declarations can be missed. Large-file simplified mode hides right navigation.

Use **View → Panels → Code Outline**, or the outline's **Minimap** button,
to change the right-side view. Right-click the minimap to return to the outline.
**View → Panels → Right Navigation** hides or shows it. In **Settings**, the user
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

## Command console

Click the **>_** icon at the far right of the bottom status bar to show or
hide the command console. The console opens in the active editor's right
pane, even when right navigation is hidden. You can also open it from
**View → Panels → Command Console** or search for **Toggle Command Console**
in the command palette.

Drag the vertical divider between the editor and console to adjust their
widths. The window remembers the width when you hide and reopen the console.

Opening the console or clicking its panel focuses the command input. Use
the usual copy, cut, and paste shortcuts in the input. Drag across the
output and use the copy shortcut to copy the selected text. Pasting while
the output has focus puts the clipboard text in the command input.

Long commands wrap to the pane width. The input grows to five display lines
when space permits and scrolls within the field when more lines are needed.
Press Enter to run the whole command and ↑ or ↓ to recall earlier input. Escape
returns keyboard focus to the editor. The close button restores the right-side
view. In a split window, commands apply to the active document.

The console uses the active theme to highlight command names and numeric
arguments, including in help and Tab completions. Plugin output highlights
diagnostics, line numbers, and numeric values in summaries and tables.
Scroll the output with a wheel, trackpad, or
scrollbar. Page Up and Page Down scroll the output when the console has
focus. The output follows new entries while at the bottom and stays in place
when you scroll up. Use **↓** to return to the latest entry.

Use Vim-style commands directly in the console while the editor keeps its usual
input behavior. Type `:help` to list commands or `:help sort` for a command's
description, usage, and runnable examples. Help accepts aliases such as
`:help write` and full forms such as `:help :2,5sort`.
Press Tab in the console to list matching commands or complete a unique
match. For example, `:st` completes to `:stats`. Tab also completes plugin
names and topics after `:help `.

| Command | Action |
| --- | --- |
| `:12`, `:.`, `:$` | Go to line 12, the start of the current line, or the last text line. |
| `:undo` (or `:u`), `:redo` | Undo or redo an edit. |
| `:sort`, `:%sort` | Sort the whole document, regardless of the current selection. |
| `:2,5sort`, `:2,$sort` | Sort lines 2 through 5 or from line 2 to the last line. |
| `:p`, `:2,5p` (or `:print`) | Show the current line or a range in the console. Long output is shortened. |
| `:d`, `:2,5d` (or `:delete`) | Delete the current line or a range. Use `:u` to undo. |
| `:j`, `:2,5j` (or `:join`) | Join the current line with the next line, or join an explicit range. Subsequent lines lose their indentation. |
| `:s/old/new/`, `:%s/old/new/g` (or `:substitute`) | Replace the first regex match per addressed line, or all matches per line with `g`. Without a range, use the current line. |
| `:w` (or `:write`) | Save the active document with the usual save dialogs. |
| `:q` (or `:quit`) | Close the active tab with the usual confirmation for unsaved changes. |

Line ranges include both endpoints. Use `.` for the current line, `$` for the
last text line, or `%` for the whole document. For example, `:.,$p` prints
from the current line to the end. Tab completes long names after a range.
For example, `:2,5jo` completes to `:2,5join`.

Substitution uses the same regex syntax as the Axtext find panel and inserts
literal replacement text. Use `\/` and `\\` for a slash and backslash in
the replacement. For example, `:2,5s/^TODO: //` removes a prefix, and
`:%s/old/new/g` replaces every match in the document. Use `:help s` to see
the accepted form and further examples.

The console also accepts `stats` and `goto-line 12`. The line tools `sort-lines`,
`unique-lines`, `remove-blank-lines`, and `trim-lines` use the editor's
normal selection and undo rules.
`stats` counts lines and text characters in the active document and reports
the number of selected characters. `clear` clears the output.
Run `clear-marks` to remove plugin highlights and diagnostic underlines in the
active tab. The document and console output are retained. See `help clear-marks`.

## Plugins

Press **⌘P** (**Ctrl+P** on Windows and Linux) or choose **Plugins → Search
Plugins…**. Search built-in and user plugins by command name, title, or
description. Use ↑ and ↓ to select a result and Enter to run it on the active
document. Hover over a truncated result to read the full text. If a command
requires arguments, the console opens with its usage and examples.

The **Plugins** menu contains **Search Plugins…**, **Open Plugins Folder**,
and **Reload Plugins**. You can also run plugins from the command console.
Use Tab to complete a command name or `:help <command>` to see its usage,
examples, and steps.

Plugin search uses the interface language for available titles and descriptions.
The console uses the same descriptions in help.

| Built-in plugin | Console command | Action |
| --- | --- | --- |
| Trim Whitespace and Remove Blank Lines | `:clean` | Trim whitespace at both ends of each line, then remove blank lines. |
| Trim Whitespace and Remove Duplicate Lines | `:dedup` | Trim both ends, then keep the first occurrence of each line. |
| Clean, Sort, and Deduplicate Lines | `:sort-unique` | Trim both ends, remove blank lines and duplicates, then sort the remaining lines. |
| Trim Trailing Whitespace | `:rtrim` | Remove trailing whitespace throughout the document and preserve indentation on lines with text. |
| Collapse Consecutive Blank Lines | `:squeeze` | Keep the first line in each run of blank or whitespace-only lines in the document. |
| Count Repeated Lines | `:line-freq` | Report the ten most frequent repeated nonblank lines in the selection or document. Matching is exact and case-sensitive. |
| Check TSV Column Counts | `:tsv-check` | Use the first nonempty row as the expected width. Report and underline the first 20 mismatched rows. Treat quotes literally, count empty fields, and skip empty lines. |

For example, in a TSV document with three columns in the header, `:tsv-check`
reports a two-column row with its line number. Use `:help tsv-check` for its
usage. The two reporting commands leave the document and selections intact.
The editing commands can each be undone with `:u`. When `:squeeze` removes
lines from a document with mixed line endings, it uses the document's active
line ending throughout the result.

### TSV and Markdown commands

| Command example | Result |
| --- | --- |
| `tsv-cut 1 3` | Keep the first and third columns. Use `tsv-cut 3 1` to change their order. |
| `tsv-sort 3` | Sort rows in ascending order by the third column. A column with numbers and blanks sorts numerically. Blank cells go last. |
| `tsv-freq 2` | Report up to ten distinct values and their counts from the second column, including empty values. Matching is exact and case-sensitive. |
| `md-table` | Convert one selected table or the whole document to a Markdown table, using the first row as the header. Escapes pipes and backslashes in the cells. |

Columns start at 1. These commands expect plain tab-separated rows of equal
width and accept empty fields. Use `tsv-check` to check the width of nonempty
rows. The `tsv-` commands read the whole document. `tsv-sort` and
`tsv-freq` treat the first row as a header by default. Append `--no-header`
to include it. Use `help tsv-cut`, `help tsv-sort`, `help tsv-freq`, or
`help md-table` for usage and runnable examples. The editing commands can
each be undone with `:u`.

### Writing plugins

Choose **Plugins → Open Plugins Folder** and save a UTF-8 Starlark file named
`text-tools.star` there. The folder is `plugins/` beside
[Preferences.json](settings.md#preferences). Open a `.star` file in axtext
to use Starlark highlighting for the script and its editor API calls.

```starlark
def tidy():
    """Clean and sort an inventory list."""
    run("trim-lines")
    run("remove-blank-lines")
    run("unique-lines")
    run("sort-lines")
```

Axtext scans the folder in the background when a window opens. After editing
a plugin file, use **Plugins → Reload Plugins** or reopen the console in that
window to refresh the commands in the background. The current commands stay
available until the refresh finishes. Run **tidy** from plugin search or
enter `:tidy` in the console. The function name works
on its own when it is unique and does not match an editor, Vim-style, or
built-in plugin command. Use `:text-tools.tidy` to specify the file when names
overlap. Existing names such as `:plugin.text-tools.tidy` still work.

Syntax errors appear in the console. Start filenames with a lowercase ASCII
letter and use lowercase ASCII letters, digits, and hyphens. Use ASCII letters,
digits, and underscores in function names, starting with a letter or underscore.

The loader reads `.star` files. To migrate a `.py` plugin written with
`def` and `run(...)`, change its extension to `.star` and reload. Public
functions such as `def tidy():` register commands. Prefix helper function
names with `_`. The first string in a command function becomes its help
description and appears in plugin search. Starlark supports local variables,
`if`, `for`, strings and lists. For example, `items.append(value)` adds an item,
`items.remove(value)` removes its first occurrence, and `value in items` checks
membership.

Use an optional `Title:` line for the title in plugin search. Add a line such
as `@locale zh-CN` followed by the translated title and description to match an
interface language. When a translation is missing, axtext uses the default
text at the start of the docstring. The function name remains the command name.

To accept console arguments, put a shared `Usage:` line and one or more
`Example:` lines at the end of the docstring, after any translations. Write
only the arguments on these lines and keep the function's parameter list empty.

```starlark
def echo_words():
    """Title: Show Command Arguments
    Display the words passed to this command.
    @locale zh-CN
    Title: 显示命令参数
    逐项显示传入的参数。
    Usage: <word> [word ...]
    Example: hello
    Example: hello world
    """
    print(" | ".join(args()))
```

Enter `echo_words hello world` or `help echo_words` in the console. A usage
starting with `<` requires an argument and opens a console prompt when
selected in plugin search. A usage starting with `[` allows running
with no arguments and uses the script's defaults. Help shows
the bare command for optional arguments, followed by the examples in
the order written. Tab completion adds a space after the completed command.
Press Tab again to see the same usage and examples. The script validates
values and the number of arguments.

| Editor function | Action |
| --- | --- |
| `text()` | Read the current document as a string with LF line separators. |
| `selection()` | Read selected text in document order, joining multiple selections with LF. Returns an empty string without a selection. |
| `selection(single = True)` | Read a single contiguous selection or return an empty string without a selection. Raises an error if there are multiple selections. |
| `cursor()` / `carets()` | Return the current caret as `(line, column)`, or all caret heads in document order. |
| `selections()` | Return nonempty selection ranges as `(start, end)` pairs in document order, with the earlier endpoint first. |
| `range_text(start, end)` | Read a range, using LF for line separators. |
| `replace_range(start, end, value)` | Replace a range. Equal endpoints insert text, and an empty value deletes the range. |
| `replace_ranges(edits)` | Apply a list of `(start, end, value)` replacements against the same document snapshot. Ranges can touch and must have distinct starts and no overlap. |
| `file_name()` | Return the current file's basename, or `None` for an untitled document. |
| `syntax()` | Return the selected or detected TextMate scope, such as `source.starlark`, or `None` for plain text. |
| `locale()` | Return the interface locale, for example `en-US` or `zh-CN`. |
| `args()` | Read the command's arguments as strings split on whitespace. Returns an empty list when there are no arguments. |
| `parse_number(value)` | Read a string as a signed 64-bit integer or finite float, ignoring leading and trailing whitespace. Returns `None` for other values. |
| `translate(value, source, target)` | Replace characters using equally long source and target strings. Each source character must be unique. Characters outside the source string keep their values. |
| `print(message)` | Send a string to the command console after the script succeeds. Opens the console when the plugin is run from search. |
| `diagnostic(level, message, line = None, column = None, end_column = None)` | Report a single line with severity `error`, `warning`, or `info`. Include a line to link to that position. Errors and warnings underline the line or the given column. Pass a named `end_column` (exclusive) to underline a range at any severity. |
| `clear_diagnostic_marks()` | Start a fresh set of editor diagnostic marks, including for checks that may find no issues. The console transcript is retained. |
| `replace_text(value)` | Replace the whole document with a string. |
| `replace_selection(value)` | Replace each nonempty selection with the same string. Requires a selection. |
| `set_highlights(ranges)` | Replace the active tab's temporary plugin highlights with the given ranges, using the theme's search-match background. |
| `clear_highlights()` | Clear the active tab's plugin highlights. |
| `run(name)` | Run an editor command from the table below. Later script steps see the resulting text and selection. |

```starlark
def remove_todos():
    """Remove lines that start with TODO: after leading whitespace."""
    kept = []
    for line in text().split("\n"):
        if not line.lstrip().startswith("TODO:"):
            kept.append(line)
    replace_text("\n".join(kept))
```

Each position is `(line, column)`. A highlight or selection is a pair of
positions `((start_line, start_column), (end_line, end_column))`. Lines and
columns start at 1. Each Unicode code point counts as one column. The end is
exclusive and may be one past the last character on a line. Ranges can span
lines. Out-of-bounds positions and reversed ranges raise an error. Highlights
require a nonempty range.

```starlark
def uppercase_selections():
    """Convert each selected range to uppercase."""
    edits = [(start, end, range_text(start, end).upper()) for start, end in selections()]
    replace_ranges(edits)

def check_tabs():
    """Mark the first tab on each of the first 100 lines."""
    clear_diagnostic_marks()
    message = "此行含制表符" if locale() == "zh-CN" else "This line contains a tab"
    for line, value in enumerate(text().split("\n")[:100], 1):
        if "\t" in value:
            column = len(list(value.split("\t", 1)[0].codepoints())) + 1
            diagnostic("warning", message, line, column)
```

Click a diagnostic's underlined location in the console to open its originating
tab and move to the line or column. Diagnostics can be copied with the rest
of the console output. The editor uses theme colors for the severity underlines.
When a built-in or user plugin adds diagnostic underlines or temporary
background highlights, the console shows the shared `clear-marks` command.
Editing or reloading the document expires those marks. When a command edits
and reports on the result, emit the diagnostic after its last edit.

For example, `diagnostic("error", "Invalid X coordinate", 2, 31, end_column = 39)`
marks columns 31 through 38 of line 2.

```starlark
def mark_todos():
    """Highlight TODO at the start of each line."""
    ranges = []
    for index, line in enumerate(text().split("\n")):
        if line.startswith("TODO"):
            number = index + 1
            ranges.append(((number, 1), (number, 5)))
    set_highlights(ranges)
```

Highlights work on read-only tabs and preserve the current selection and
document text. They appear after the script succeeds and expire when the
document is edited or replaced. If a script edits text and sets highlights,
call `set_highlights()` after its last text edit. Pass an empty list to clear
the marks, or call `clear_highlights()`.

All changes from a successful script are grouped into one undo step. An error
leaves the document and selections as they were before the script ran. The
host exposes editor functions for the active document and supports scripts up
to 64 KiB and document text up to 8 MiB. Execution also has time, instruction,
and interpreter heap checks. A command can emit up to 400 lines and 64 KiB of
message text, counting a newline per call. Starlark plugins cannot import Python
modules or load other scripts.

| Command name for `run` | Action |
| --- | --- |
| `uppercase`, `lowercase` | Change the case of selected text, or of the lines under the carets when there is no selection. |
| `remove-bidi-controls` | Remove Unicode bidirectional formatting controls from selected text, or from the whole document when there is no selection. |
| `trim-lines`, `remove-blank-lines`, `unique-lines`, `sort-lines` | Trim leading and trailing whitespace, remove blank lines, remove duplicate lines, or sort lines. |
| `delete-line`, `join-lines` | Run the editor's line deletion or joining operation at the active carets. |
| `select-all` | Select the entire document for a following step, such as `uppercase`. |

Run these same commands directly in the console, for example `:uppercase`.
Existing commands and plugin steps with a `cmd-` prefix still work.

### FASTA and FASTQ commands

Open a FASTA or FASTQ document and enter the command in the console. Use
`help fasta_filter` or `help fastq_stats` for usage and runnable examples.

| Command example | Result |
| --- | --- |
| `fasta_stats` | Report the record count and total, shortest, and longest sequence lengths. |
| `fasta_lengths` | List up to 100 record identifiers and their lengths. |
| `fasta_gc` | Calculate (G+C)/(A+C+G+T+U) across all records. Ambiguity symbols count toward sequence lengths and are excluded from the GC denominator. |
| `fasta_table` | Convert nucleotide FASTA to editable TSV with one row per record and columns for ID, length, and GC percentage. Uses the same denominator as `fasta_gc` and writes `NA` when it is zero. |
| `fasta_count` | Count A, C, G, T, U, N, and other IUPAC ambiguity symbols, ignoring case. |
| `fasta_revcomp rna` | Reverse-complement each record. Pass `dna` or `rna` to set the alphabet. With neither, records containing U use RNA and others use DNA. |
| `fasta_wrap 80` | Wrap the sequences to 80 characters per line. Without a width, the command uses 60. |
| `fasta_filter 100 1000` | Keep records from 100 to 1000 characters inclusive. Use `fasta_filter 100` for a minimum only. |
| `fastq_stats` | Report read count and total, shortest, longest, and mean read length. Accepts wrapped sequence and quality lines, and checks that their lengths match. |

These commands work on the whole document. FASTA sequence lengths ignore
whitespace and apply to nucleotide and protein text. Base counts, GC, TSV
conversion, and reverse complement validate nucleotide characters. Reporting
preserves the document and its selections. TSV conversion, reverse complement,
wrapping, and filtering each apply one undoable edit. These edits preserve
record order and the presence of the final line break. Reverse complement,
wrapping, and filtering preserve the FASTA headers. A rewritten document uses
the active line ending. If the length filter matches no records, the document
stays intact.

### Simulation input checks

Open the file and run a check in the command console. The commands check the
whole document, including unsaved edits, and print line numbers and a count
of errors and warnings in the interface language. Click an underlined location
to jump to the source. Errors and warnings listed for a line are also underlined
in the editor. PDB field checks mark individual fields, including atom serials,
residue names, coordinates, and occupancy. When a check adds marks, the console
shows how to clear them with `clear-marks`. You can find these checks in plugin
search. Use Tab for completion or run `help leap_check`, `help top_check`, or another
`help <command>` topic for usage and examples.

| Command | Checks |
| --- | --- |
| `pdb_check` | Fixed-width fields, MODEL blocks, standard and nonstandard amino acids, peptide termini, and common terminal caps. Reports a missing END as a warning. |
| `mdp_check` | Assignment syntax, duplicate keys, common numeric options, and the number of `tau-t` and `ref-t` values for explicit `tc-grps`. Warns about common misspellings. Accepts semicolon comments, empty defaults, and additional equals signs in free-form values such as `define`. |
| `itp_check` | Local section order, duplicate definitions, consecutive atom numbering per molecule, common interaction indices, and preprocessor syntax. |
| `top_check` | The ITP checks plus required system sections and their order in a standalone GROMACS topology. |
| `leap_check` | Quoted arguments, `{ }` lists, and argument counts for common LEaP commands such as `check unit [parmset]` and `saveamberparm`. |
| `inpcrd_check` | AMBER ASCII coordinate or restart files. Checks atom count, fixed-width coordinates and any velocity and box records. |
| `prmtop_check` | AMBER `%FLAG` and `%FORMAT` records, array counts from `POINTERS`, atom types, residue boundaries, and bond, angle, and dihedral references. |
| `packmol_check` | File types, global directives, `structure` and `atoms` blocks, molecule counts, `pbc` bounds, and common restraints. Warns when an unrecognized directive may depend on the Packmol version. |
| `gro_check` | GROMACS GRO atom counts per frame, fixed-width coordinates and velocities, and 3- or 9-component box vectors. Supports variable precision and concatenated frames. |
| `mdin_check` | AMBER MDIN namelist delimiters and common numerical values. Accepts group masks after the namelists. |
| `lammps_check` | LAMMPS command continuation, quotes, and literal `units`, `dimension`, `timestep`, and `run` arguments. |
| `cp2k_check` | CP2K section nesting, named endings, and local `@IF`, `@ENDIF`, `@INCLUDE`, and `@SET` syntax. |
| `namd_check` | Common literal NAMD timestep, temperature, run, and minimization values. Accepts Tcl expressions and commands for evaluation by NAMD. |
| `qe_check` | Quantum ESPRESSO `pw.x` namelists, literal atom and species counts, cell vectors, k-point grids, and k-point list lengths. |
| `pml_check` | PyMOL `.pml` command quoting, selection delimiters, backslash continuation, embedded blocks, and missing arguments in common file commands. |
| `cxc_check` | ChimeraX `.cxc` command quoting and missing file arguments. Recognizes model selectors and semicolon-separated commands. |

The commands read the active document. For GROMACS, axtext checks literal
rows outside conditional blocks and accepts ITP fragments that rely on their
parent topology. It checks atom bounds when the local molecule's atom count
is known. Run `grompp` to resolve includes, evaluate conditions
and macros, and validate force-field parameters and system-wide indices.
Use the preprocessor's `-pp` option to write the expanded topology.
LEaP `check unit`
tests the loaded unit with the available parameters. Packmol `check` tests its
loaded structures and packing input. The AMBER commands check each text file
individually.

Syntax highlighting follows the extension or a format-specific name. Examples
include `leap.in`, `packmol.inp`, `in.lammps`, `in.lj`, `input.cp2k.inp`,
`namd.conf`, `silicon.pw.in`, `system.gro`, and `mdin`. Use **Set Syntax…**
for shared extensions such as `.in`, `.inp`, and `.conf`.

Open `render.pml` or `scene.cxc` to use the visualization script syntax.
PyMOL highlights embedded Python. ChimeraX highlights model and atom
specifications such as `#1/A:10-25@CA`. Run `pml_check` or `cxc_check` in
the console to locate script issues. The checks read the document as text.
PyMOL and ChimeraX resolve loaded models, script arguments, and custom commands.

Diagnostics suggest local edits and leave the document intact. Run the
simulation tool to evaluate variables and Tcl expressions, expand external
includes, and validate model-dependent settings.

The PDB report locates residues by chain, residue number, insertion code, and
model. The parent shown in a note, such as `MSE` with parent `MET`, comes
from `MODRES` or a short list of known residue names. When retaining a
modification, verify its atom names, bonds, and parameters against the selected
force field. If intentionally restoring a parent residue, build and verify
the parent atoms and connectivity. For a confirmed naming typo, correct
columns 18–20 on every atom in that residue and check the template's atom names.
An unrecognized name is reported as peptide-like when its `ATOM` records
contain `N`, `CA`, and `C` backbone atoms.

The report locates peptide ends from chain IDs, `TER` and model boundaries.
It flags internal `OXT`, `OXT` next to a candidate C-terminal cap, misplaced
cap names, and populated `TER` records that disagree with the terminal residue.
An uncapped end without `OXT` is shown as information. Verify the desired
terminal chemistry against the chosen force field. Treat `ACE`, `NME`, and
`NH2` as candidate caps until their connectivity and template are verified.

### Example plugins

Open **Plugins → Open Plugins Folder**, copy the `.star` files you want from
[examples/plugins](../examples/plugins), then choose **Plugins → Reload Plugins**.
The examples include English and Simplified Chinese titles and descriptions.

| Command | Result |
| --- | --- |
| `:word_count` | Count whitespace-separated words and nonblank lines in the selection or whole document. |
| `word_freq [count]` | Show the most frequent whitespace-separated words, ignoring case and keeping punctuation. The default is 10. Try `word_freq 20`. |
| `todo_list [count]` | List lines containing `TODO:` or `FIXME:` with their document line numbers. The default limit is 20. Try `todo_list 5`. |
| `number_lines [start]` | Prefix every line with a number and a tab, including blank lines. The default start is 1. Try `number_lines 100`. |
| `:join_comma` | Trim nonblank lines and combine them into a single line separated by commas. |
| `:reverse_lines` | Reverse all lines in the document, including blank lines. |
| `uniq_adjacent [ignore-case]` | Collapse consecutive matching lines to their first line. The default compares whitespace and case. Try `uniq_adjacent ignore-case`. |
| `sort_natural [asc\|desc]` | Sort lines with digit runs ordered by numeric value. The default puts `file2` before `file10`. Equal keys keep their original order. Try `sort_natural desc`. |
| `:snake_case` | Convert a name or phrase selected on one line, for example `HTTP Server` to `http_server`. |
| `:kebab_case` | Convert a name or phrase selected on one line, for example `HTTP Server` to `http-server`. |
| `:camel_case` | Convert a name or phrase selected on one line, for example `HTTP Server` to `httpServer`. |

The word and TODO reports appear in the console. The editing commands can each
be undone with `:u`. The line tools are in [line-tools.star](../examples/plugins/line-tools.star)
and the naming tools are in [name-tools.star](../examples/plugins/name-tools.star).

[fasta.star](../examples/plugins/fasta.star) remains an example of a user
plugin. If installed, its commands are available as `fasta.fasta_stats`
and `fasta.fasta_lengths`. The short names run the built-in commands.

## Split editing

Use **Window → Split Right** or **Window → Split Down** to show two documents in
one window. Click a pane or use **Focus Other Pane** to switch. Selecting or
opening a tab updates the focused pane, and you can drag the divider to
resize the panes. **Close Split** returns to one pane and keeps the tabs open.
The top tab bar identifies the focused document in both split directions.
The Settings tab has its own left and right panes in JSON view.

## Text tools

The **Text** menu and command palette offer **Sort Lines**, **Remove Duplicate
Lines**, **Remove Blank Lines**, and **Trim Line Whitespace**. A single caret
with no selection applies the command to the entire document. Otherwise, each
selection covers its touched lines and each standalone caret covers its own
line. A selection ending at column one excludes that final line. Adjacent
line ranges form one group. Sorting uses case-sensitive text order, duplicate
removal keeps the first exact occurrence in each group, and blank lines may
contain whitespace. One Undo restores the edit.

## Syntax highlighting

Open a supported file to use its TextMate grammar. Built-in grammars include
Rust, Python, Go, Java, C#, Swift, SQL, TOML, Dockerfiles and Makefiles.
Click the language in the status bar or run **Set Syntax…** in the command
palette to choose a grammar, **Automatic**, or **Plain Text** for the current
tab. The editor reads `.tmLanguage.json` files at startup. See the
[grammar directory](../grammars/README.md) for how to add files and deploy them
with a standalone executable.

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

Open a `.csv` or `.tsv` file, then choose **View → CSV/TSV Table Preview**
or look up **Toggle CSV/TSV Table Preview** in the command palette. The read-only table shows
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
macOS), or choose **View → Panels → Source Control (Git)**. The activity bar switches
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
