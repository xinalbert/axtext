# axtext

A small multi-tab text editor in Rust, built with `eframe`/`egui`. The editor uses
its own code and assets. The [mechanics notes](MECHANICS.md) and
[machine-readable values](mechanics.json) document the layout, colours and
keybindings measured during the clean-room investigation.

## Build

Run these commands from the `app/` directory.

```sh
cargo build --locked            # debug
cargo build --release --locked  # optimised
cargo test --locked             # buffer behaviour unit tests
```

Add `--offline` once the dependencies are available in the local Cargo cache.

## Run

```sh
./target/release/axtext                  # opens with a sample document
./target/release/axtext path/to/file.rs  # open one or more files
./target/release/axtext --screenshot out.png  # render one frame, save PNG, exit
```

The first run installs the system monospace font (Menlo on macOS) and applies
the measured dark palette (background `#303841`, caret orange, 34 px tab bar,
line-number gutter, side bar, bottom panel and status bar).

## Keys (subset)

| Keys | What happens |
|---|---|
| ⌘N / ⌘O / ⌘S / ⌘W | new / open / save / close tab |
| ⌘Z / ⇧⌘Z | undo / redo |
| ⌘D | select word, then each next occurrence (multi-caret) |
| ⌘⇧D / ⌘⇧K / ⌘⇧J | duplicate / delete / join lines |
| ⌘/ | toggle comment |
| ⌘F / ⌘⌥F / ⌘I | find panel / replace panel / incremental find |
| ⌘P / ⌘⇧P / Ctrl G / ⌘R | goto file / command palette / goto line / goto symbol |
| ⌘K ⌘B | toggle side bar |
| Ctrl ` | command console |

The full list lives in `src/cmd.rs` (the keymap) and in `MECHANICS.md`
section 4 (the measurements it was derived from).

## Source map

| File | Role |
|---|---|
| `src/main.rs` | CLI parsing, window setup, `--screenshot` mode |
| `src/ui.rs` | the `eframe::App`: input collection, panels, focus, caret blink |
| `src/view.rs` | egui layout of tab bar / side bar / text / panel / status bar |
| `src/buffer.rs` | text model: regions (multi-caret), edits, undo stack, all edit commands |
| `src/cmd.rs` | command enum + keymap matching the measured bindings |
| `src/commands.rs` | command dispatch (file ops, find/replace, overlays, sessions) |
| `src/paint.rs` | glyph layout: wrapping cache, gutter, minimap mapping |
| `src/theme.rs` | measured colours, fonts and metrics (34 px tab bar, etc.) |
| `src/syntax.rs` | word-boundary tokenizer per language, scope colours |
| `src/prefs.rs` | JSON settings load/save with the measured defaults |
| `src/session.rs` | reopen the last tabs/files on next start |
