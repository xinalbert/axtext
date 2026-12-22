# Development guide

[axtext](../README.md) · [Project instructions](../AGENTS.md) · [macOS packaging](../packaging/macos/README.md)

## Build and test

Use Rust 1.95 or newer and run Cargo from the repository root.

```sh
cargo build --locked
cargo test --locked
cargo build --release --locked
```

Add `--offline` when the dependencies are already in the local Cargo cache.
See the [local build paths](../.agents/references/local-build.md) for temporary
outputs and the [CI workflow](../.github/workflows/ci.yml) for Ubuntu build dependencies.

CI and release builds install Ubuntu dependencies with the [shared APT script](../.github/install-ubuntu-dependencies.sh).
The runner's Microsoft repository returned HTTP 403 and stopped `apt-get update`.
The script scopes updates and installs to the runner's `ubuntu.sources`, so APT
uses the configured Ubuntu mirrors and checks their signatures as usual.

## Standalone builds and screenshots

```sh
cargo run --locked -- --screenshot axtext-preview.png
```

The release executable is `target/release/axtext` (`axtext.exe` on Windows).
When copying it out of the repository, put `grammars/` and `fonts/` beside it.
Screenshot mode opens a window, saves a rendered frame as a PNG and exits.

The editor loads an available system monospace font such as Menlo on macOS.
Extra glyphs can come from the [fallback font directories](../fonts/README.md).

See [editor mechanics](../MECHANICS.md) and [mechanics.json](../mechanics.json) for
layout metrics, colors and keybindings.

## Source map

| File | Role |
| --- | --- |
| `src/main.rs` | CLI parsing, window setup and screenshot mode |
| [`src/ui.rs`](../src/ui.rs), [`ui/input.rs`](../src/ui/input.rs), [`ui/keys.rs`](../src/ui/keys.rs) | Window state and frame callbacks, ordered input and focus, keyboard shortcuts |
| [`src/ui/tab.rs`](../src/ui/tab.rs) | Document identity, tab order, layout caches and recovery drafts |
| [`src/ui/workspace.rs`](../src/ui/workspace.rs) | Native windows, tab transfers and workspace lifecycle |
| `src/ui/split.rs` and `src/ui/settings_page.rs` | Split pane state and the settings documents |
| [`src/view.rs`](../src/view.rs), [`src/view/`](../src/view/) | Window layout, editor panes, tab and status bars, panels and dialogs |
| [`src/view/widgets/`](../src/view/widgets/) | Built-in tab bar, command palette and status item rendering with interaction tests |
| `src/menu.rs` and `src/menu/macos.rs` | Menu commands and macOS AppKit integration |
| `src/i18n.rs` and `locales/` | Interface language resolution and Fluent resources |
| [`src/buffer.rs`](../src/buffer.rs), [`buffer/persistence.rs`](../src/buffer/persistence.rs) | Text model, multi-caret edits and undo, document loading and save state |
| [`src/cmd.rs`](../src/cmd.rs), [`src/commands.rs`](../src/commands.rs), [`src/commands/`](../src/commands/) | Command and input types, dispatch, navigation, find/replace and palette actions |
| [`src/ui/console.rs`](../src/ui/console.rs), [`src/ui/console/plugin.rs`](../src/ui/console/plugin.rs), [`src/view/console.rs`](../src/view/console.rs) | Right-side command console, Python-style command definitions and input widget |
| `src/ui/directories.rs` | Project folder enumeration for quick open and the sidebar |
| [`src/ui/files.rs`](../src/ui/files.rs) | File lifecycle, save and reload confirmation, and background results |
| [`src/table.rs`](../src/table.rs), [`src/ui/table_preview.rs`](../src/ui/table_preview.rs), [`src/view/table_preview.rs`](../src/view/table_preview.rs) | CSV/TSV parsing, per-tab preview, and virtualized table rendering |
| [`src/diff.rs`](../src/diff.rs), [`src/ui/files/comparison.rs`](../src/ui/files/comparison.rs), [`src/view/diff.rs`](../src/view/diff.rs) | Local file comparison and the shared Git diff document and renderer |
| `src/file_io.rs`, `src/loading.rs` and `src/editorconfig.rs` | File format preservation, atomic writes, background opening and EditorConfig rules |
| `src/search.rs` and `src/code.rs` | Search jobs, folding and bracket handling |
| `src/paint.rs` | Glyph layout, soft wrapping and hit testing |
| `src/grammars.rs` and `src/grammars/highlight.rs` | TextMate file loading, language detection, and incremental highlighting |
| `src/asset_dirs.rs` and `src/ui/fonts.rs` | Installation asset search paths, font selection and glyph fallback |
| `src/theme.rs` and `src/syntax.rs` | Palette, layout metrics, and lexical checks for code editing |
| `src/prefs.rs` and `src/session.rs` | Settings and session persistence |

## Localization

The application's messages live in [en-US.ftl](../locales/en-US.ftl) and
[zh-CN.ftl](../locales/zh-CN.ftl). Windows, Linux, and macOS use the same message
IDs for axtext's menus. Document encoding, fonts, and input methods continue to
use their own settings.

To add a bundled language, add `locales/<tag>.ftl` and register its preference
tag and display message ID in [`src/i18n.rs`](../src/i18n.rs). Add the display name
to `en-US.ftl` and `zh-CN.ftl`. The settings dropdown, command palette and system
locale matching use the same registry. For new settings fields, use the same
message IDs in the form rules and the Fluent resources, and keep values saved
in `Preferences.json` independent of locale.
In `Preferences.default.jsonc`, mark a translatable comment with
`// @fluent <message-id>` and put its text in the Fluent resources. The parser
uses the JSON values and the read-only pane resolves the comment IDs.

The defaults localizer preserves line endings from the checkout. A CRLF
checkout reproduced the Windows failure when the comment assertion expected
LF. The [localization test](../src/prefs/defaults.rs) checks comment text with
`str::lines()` and passes with either checkout format.
