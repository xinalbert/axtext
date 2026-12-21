# Maintaining project guidance

## Choose the owner

| Finding | Where to update it |
| --- | --- |
| Stable project-wide rule, such as which module owns a state transition | Root [AGENTS.md](../../AGENTS.md), with a link for details when needed |
| Repeatable workflow or verification step for one task | The matching `SKILL.md`, or the linked project guide when it already owns the workflow |
| A reusable failure case or a longer explanation | A focused reference linked from the owning skill or guide, with a short description of when to open it |
| Implementation history, measurements, or an unresolved issue | The relevant part of the existing [implementation tracker](../../docs/project-implementation-tracker/current.md) |

## Capture a finding during implementation

1. Search the relevant rule, skill, and its references for the symptom or
   owning symbol. Correct, extend, or remove the existing entry when the
   evidence changes. Keep each lesson in one place and link to it from an
   additional entry point only when that helps someone find it.
2. For a reusable mistake, write the trigger and symptom, the confirmed cause
   when known, the action to reuse, and how to verify it. Link the supporting
   source, regression test, or existing implementation record. State whether
   it was reproduced, verified by a test, or observed by inspection. Keep
   tentative causes in the tracker with their verification gap.
3. Save the result with the related change when the lesson is validated.
   Keep transcripts, raw logs, and one-off attempts out of project guidance.

## Keep reads focused

- Keep the root instructions and each skill's main file short enough to use as
  entry points. Describe when a reference applies in the link's surrounding
  text, and keep unrelated cases in separate sections or files.
- Open the matching reference or heading when it can affect the current task.
  Search historical records for specific evidence when needed.
