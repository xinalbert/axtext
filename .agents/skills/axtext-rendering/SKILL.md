---
name: axtext-rendering
description: Change or verify axtext visual behavior, including editor and panel layout, palettes, syntax colors, font fallback, soft wrapping, and desktop screenshots.
---

# axtext rendering

## Locate the change

- Use `app/src/view.rs` for panel layout and editor painting, `theme.rs` for
  shared metrics and palette values, and `prefs.rs` for configurable defaults.
  Font setup and the first measurement pass live in `ui.rs`.
- `app/src/paint.rs` owns the per-line galley cache and the mapping between
  buffer positions and visual rows. When a change affects geometry, verify
  cache invalidation, pointer hit testing, and caret and selection placement on
  wrapped lines. Measure fonts inside an active egui pass.

## Verify a desktop frame

Build and test using the commands in the root `AGENTS.md`. Use the binary's
`--screenshot <output.png> [file]` mode in a graphical desktop session when the
change affects rendering. For a reproducible capture, use a temporary working
directory, an explicit sample file, and an output path outside the checkout.

The process exits with an error if the captured frame is missing or looks
blank. Open the resulting PNG and inspect the affected area. Account for the
display scale when comparing egui logical sizes with PNG pixel positions. For
text rendering changes, use sample text that exercises the affected script,
wrapping, and selection behavior.
