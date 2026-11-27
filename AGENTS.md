# axtext repository instructions

The Rust Cargo package lives in `app/`. The application guide maps the source
modules and explains the editor's shortcuts. [Application guide](app/README.md)

## Build and test

Run from the repository root with Rust 1.95 or newer.

```sh
cargo build --locked --manifest-path app/Cargo.toml
cargo test --locked --manifest-path app/Cargo.toml
```

Use `--offline` for a warmed Cargo cache. For a targeted buffer check, pass
`buffer::tests` as the test filter.

## Project conventions

- Track `app/Cargo.lock` with dependency changes. Keep Cargo output, local
  preferences, screenshots and Craft session files out of commits.
- When changing a documented default or metric, reconcile both mechanics
  references with the implementation. Identify estimates as such.
  [Mechanics notes](app/MECHANICS.md) · [Mechanics data](app/mechanics.json)
- Make formatting changes local to the edited code so behavior changes are easy
  to review.

## Project skills

| Skill | Use for |
| --- | --- |
| [axtext-editing](.agents/skills/axtext-editing/SKILL.md) | Buffer edits, selections, shortcuts, search, focus and IME |
| [axtext-rendering](.agents/skills/axtext-rendering/SKILL.md) | Editor layout, theme, fonts, wrapping and screenshot checks |
