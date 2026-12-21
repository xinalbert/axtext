# Input order when a command changes the target

When commands from a frame ran before pending text, typing followed by New Tab
inserted text in the newly opened tab. In `App::process_input`, finish applying
the current event's commands or editing intents before routing the next raw
event. This matters whenever a command can change the active tab, focused
field, or modal state. [`ui/input.rs`](../../../../src/ui/input.rs)

The component regression checks that the original tab receives the text and the
new tab opens empty. Keep interacting events in the same frame when extending
this test. [`ui/component_tests.rs`](../../../../src/ui/component_tests.rs)

```sh
cargo test --locked text_before_new_tab_in_the_same_frame_stays_in_the_old_tab
```
