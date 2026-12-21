# Local build and temporary paths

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
