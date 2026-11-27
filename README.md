# axtext

axtext is a multi-tab desktop text editor written in Rust with eframe and egui.
It supports multi-caret editing, search and replace, and syntax highlighting.

## Quick start

The egui dependencies require Rust 1.95 or newer. From the repository root, run
the editor or its unit tests with the checked-in Cargo lockfile.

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

## Keyboard shortcuts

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

The command definitions live in [src/cmd.rs](src/cmd.rs).

## Source map

| File | Role |
| --- | --- |
| `src/main.rs` | CLI parsing, window setup and screenshot mode |
| `src/ui.rs` | Application state, input and focus |
| `src/view.rs` | Editor and panel layout |
| `src/buffer.rs` | Text model, multi-caret edits and undo |
| `src/cmd.rs` and `src/commands.rs` | Command and input types, dispatch, file operations and find/replace |
| `src/paint.rs` | Glyph layout, soft wrapping and hit testing |
| `src/theme.rs` and `src/syntax.rs` | Palette, layout metrics and syntax highlighting |
| `src/prefs.rs` and `src/session.rs` | Settings and session persistence |

Project skills and development checks are listed in [AGENTS.md](AGENTS.md).
