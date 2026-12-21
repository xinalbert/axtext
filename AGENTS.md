# axtext repository instructions

The repository root is the Rust Cargo package. Start from the
[source map](README.md#source-map) when locating an owner. Open only the guides
and sections relevant to the files or behavior you are changing.

## Build and test

Run from the repository root with Rust 1.95 or newer.

```sh
cargo build --locked
cargo test --locked
```

Use `--offline` for a warmed Cargo cache. For a targeted buffer check, pass
`buffer::tests` as the test filter. Before running a local build or test, or
creating temporary files, follow the [local build paths](.agents/references/local-build.md).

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
  Verify the original target and its applicable version before applying asynchronous results.
- Compose panels in `view.rs` and keep individual widgets in `view/`. Use
  `paint::Doc` for text layout and buffer-to-screen coordinate mapping.

## Read by task

| Task | Guide |
| --- | --- |
| Buffer edits, selections, shortcuts, search, focus and IME | [axtext-editing](.agents/skills/axtext-editing/SKILL.md) |
| Editor layout, theme, fonts, wrapping and screenshot checks | [axtext-rendering](.agents/skills/axtext-rendering/SKILL.md) |
| Save, reload, document replacement and asynchronous file results | [File lifecycle](.agents/references/file-lifecycle.md) |
| Module boundaries, state ownership and architecture reviews | [project-architecture-constraints](.agents/skills/project-architecture-constraints/SKILL.md) |
| Packaging, tags, CI matrix and releases | [Release versions](packaging/macos/README.md#release-versions) |

## Maintain project guidance

As part of implementation, record reusable findings, including diagnosed
errors, in the relevant project rule or skill once validated. Update existing
guidance in place. Read [maintaining guidance](.agents/references/maintaining-guidance.md)
when recording a finding or changing these instructions.
