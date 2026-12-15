# axtext repository instructions

The repository root is the Rust Cargo package. The application guide maps the
source modules and explains the editor's shortcuts. [Application guide](README.md)

## Build and test

Run from the repository root with Rust 1.95 or newer.

```sh
cargo build --locked
cargo test --locked
```

Use `--offline` for a warmed Cargo cache. For a targeted buffer check, pass
`buffer::tests` as the test filter.

## Local temporary files and build outputs

- Use `/Volumes/albert_xin/dev-data/` for temporary projects, temporary clones,
  performance tests, and temporary build outputs. Use its `tmp/` subdirectory
  for temporary files.
- If `/Volumes/albert_xin/dev-data/` does not exist, create and use `temp/` at
  the axtext repository root for temporary work. Do not create the preferred
  directory to substitute for an unmounted volume. Keep `temp/` out of commits.
- Always pass an explicit template path in the selected temporary directory to
  `mktemp`. Set `TMPDIR` to that directory for tools that choose their own
  temporary paths. Never put large build outputs in `/tmp`, `/private/tmp`, or
  `/var/tmp`.
- When the preferred directory exists, use the project's own `target/` for
  Cargo projects on the external volume. For projects on the internal disk,
  set `CARGO_TARGET_DIR` to a project-specific path under
  `/Volumes/albert_xin/dev-data/`. When using the repository `temp/` fallback,
  set `CARGO_TARGET_DIR` to a project-specific path under `temp/`.
- After a temporary build, remove reproducible artifacts created for that build.
  Keep shared caches and outputs from other tasks.

## Releases

- Choose the next unused annotated Git tag in `YYYY-MM-DD` or `YYYY-MM-DD-N`
  format. Use a positive integer `N` for later releases on the same date.
  Keep published tags fixed.
- Before tagging, run `python3 scripts/release_version.py sync --tag <tag>` and
  `python3 scripts/release_version.py verify --tag <tag>`. Commit the synchronized
  versions in `Cargo.toml`, `Cargo.lock`, and `packaging/macos/Info.plist` together.
  Tag the commit containing the release workflow, and use the `github` remote
  for the tag push.
- Keep the CI and release matrices aligned across Windows, macOS, and Linux on
  x86_64 and ARM64. Build and test all six targets with `--locked` from the
  verified tagged commit. Package the TextMate grammars with each distribution
  and use the existing macOS app bundle script.
- Publish through the tag-triggered workflow after all six archives are present.
  Include generated release notes and `SHA256SUMS`.
  [Release workflow](.github/workflows/release.yml) · [Release guide](packaging/macos/README.md#release-versions)

## Project conventions

- Pin `axeguiponent` to a Git revision from
  `https://github.com/xinalbert/axeguiponent.git` in `Cargo.toml`. The dependency
  must resolve without a sibling checkout.
- Before changing `axeguiponent`, check whether an editable local Git
  checkout exists. Use it to edit and commit the component changes. If no
  editable checkout is available, clone the GitHub repository into the
  parent directory of axtext and edit and commit there. If the usual clone
  path is occupied, use an available sibling path.
- Track `Cargo.lock` with dependency changes. Keep Cargo output, local
  preferences, screenshots and Craft session files out of commits.
- When changing a documented default or metric, reconcile both mechanics
  references with the implementation. Identify estimates as such.
  [Mechanics notes](MECHANICS.md) · [Mechanics data](mechanics.json)
- Make formatting changes local to the edited code so behavior changes are easy
  to review.

## Source boundaries

- Keep window frame orchestration in `ui.rs`. Apply input events in order through
  `ui/input.rs`, and route shortcuts and menus through `commands.rs`.
- Keep text mutations, selection normalization, revision increments and undo in
  `Buffer`. Use `ui/tab.rs` for tab identity, document replacement and recovery.
- Keep asynchronous file operations and confirmations in `ui/files.rs`.
  Check document versions before applying asynchronous results.
- Compose panels in `view.rs` and keep individual widgets in `view/`. Use
  `paint::Doc` for text layout and buffer-to-screen coordinate mapping.

## Project skills

| Skill | Use for |
| --- | --- |
| [axtext-editing](.agents/skills/axtext-editing/SKILL.md) | Buffer edits, selections, shortcuts, search, focus and IME |
| [axtext-rendering](.agents/skills/axtext-rendering/SKILL.md) | Editor layout, theme, fonts, wrapping and screenshot checks |
| [project-architecture-constraints](.agents/skills/project-architecture-constraints/SKILL.md) | Review code organization and define enforceable module and state constraints |
