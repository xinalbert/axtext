# axtext

axtext is a multi-tab desktop text editor written in Rust with eframe and egui.
It supports multi-caret editing, search and replace, and syntax highlighting.

## Quick start

The egui dependencies require Rust 1.95 or newer. From the repository root, run
the editor or its unit tests with the checked-in Cargo lockfile.

```sh
cargo run --locked --manifest-path app/Cargo.toml
cargo test --locked --manifest-path app/Cargo.toml
```

Add `--offline` when the dependencies are already in the local Cargo cache.

- [Application guide](app/README.md) covers shortcuts, screenshots and the source layout.
- [Editor mechanics](app/MECHANICS.md) documents layout metrics and editing behavior.
- [Agent instructions](AGENTS.md) lists the project skills and development checks.
