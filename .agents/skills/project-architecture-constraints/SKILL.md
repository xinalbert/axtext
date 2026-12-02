---
name: project-architecture-constraints
description: Review an existing project's code organization, identify files with unrelated responsibilities, and decide which module boundaries, state invariants, and dependency rules need enforceable constraints. Use for architecture reviews or requests to document or implement those constraints.
---

# Project architecture constraints

## Trace the behavior

1. Establish the scope from the request and repository instructions. Read the entry points, module map, manifests, existing checks, and any plan that already covers the affected area. Base findings on the current working tree and note the baseline when local changes affect the evidence.
2. Trace one or more representative operations from their normal entry points to state changes and side effects. Identify who owns each important state transition and all paths that can write or consume it. Where relevant, follow alternate entry points such as shortcuts, background callbacks, retries, or restored state.
3. Look for a concrete failure allowed by the current boundary. Common examples include writes that bypass validation or invalidation, a result applied to the wrong resource or revision, reordered actions, partial commits, or duplicate implementations that disagree. Use a focused check or an isolated reproduction when it would change the decision. Distinguish reproduced behavior, findings from code inspection, and open questions.

## Choose a constraint

For each issue worth addressing, state the evidence and consequence, the invariant and its owner, and the smallest enforcement and verification that fit the project. Prioritize data loss, wrong-resource writes, and unrecoverable failures before consistency issues or organizational cleanup. An existing boundary can be sufficient when it already protects the invariant.

| Observed failure | Candidate enforcement | Verification |
| --- | --- | --- |
| Callers bypass validation, history, or cache invalidation | Put the transition behind an owner-controlled API and restrict direct writes where the language supports it | Exercise the normal entry points and check the shared postconditions |
| A derived result is reused after its source changes | Carry resource identity, revision, and relevant inputs with the result. Validate them where the result is consumed | Switch resources or change the source before consuming the old result |
| Reordering or partial failure leaves inconsistent state | Preserve order where actions affect one another. Commit related fields through one operation after its required side effects succeed | Test interacting actions in one batch, or inject failure at the commit boundary |
| A dependency crosses a boundary and causes concrete coupling | Use the narrowest existing interface. Use a build or import check if the project can enforce a stable dependency direction | Exercise the affected caller and run the boundary check where one exists |

Use the project's established checks first. If formatting or lint checks already fail, report the baseline and keep its cleanup separate from a new gate unless the requested scope includes both.

## Keep responsibilities together

- Before adding behavior to a file, identify which module owns the feature or state it changes. Extend that module if the new code shares its invariants and dependencies. Give a distinct module to behavior with its own state, dependencies, or reason to change when it can be isolated behind a small interface.
- Look for unrelated features that repeatedly change the same file, entry points that accumulate feature-specific branches, or logic that can only be tested by constructing an unrelated subsystem. Treat file length as a signal to inspect cohesion. Apply a numeric limit only when the target project already uses one or explicitly requests one.
- Extract a coherent responsibility with its implementation and focused tests. Keep shared state transitions behind the owner's API and leave dispatch and orchestration at the entry point. Prefer the existing package or a submodule when that gives sufficient separation. Check that the split reduces shared mutable state or improves local testing or navigation through the normal entry points.

## Deliver the requested result

- For a review, report the highest-impact findings with source locations, proposed constraints, and how to verify each one. State which checks ran and which findings remain unverified.
- For documentation, put concise, stable rules in the repository's existing contributor instructions. Put a staged migration or open decisions in its existing plan when applicable.
- For implementation, change the owning API and affected callers together. Verify behavior through normal entry points and cover a focused regression when existing checks miss the failure.

When reusing this skill, derive the rules from the target project. Read the [axtext example](references/axtext.md) for a worked example of tying constraints to evidence and tests.
