---
name: axmol-app-workflow
description: Implement or review AXMol typed commands, document/view state, jobs, undo, sessions and egui workflow integration. Use for application behavior and desktop interaction, not isolated parser or shader changes.
---

# AXMol App Workflow

Read command/state/jobs sections of [architecture.md](../../../docs/benchmark-grounded-method-research/rust-molecular-viewer/architecture.md) and the active milestone in [implementation-plan.md](../../../docs/benchmark-grounded-method-research/rust-molecular-viewer/implementation-plan.md).

## Ownership and commands

- Document owns objects, selections, styles and measurements; ViewState owns camera/frame; UiState owns drafts/layout. Caches are not authoritative document data.
- GUI, console and shortcuts produce the same typed commands. Parse and validate before commit; failures must not leave partial objects or styles.
- Hover/playback ticks do not enter undo history. Coalesce gestures; patches retain relevant changes, not complete coordinate/GPU copies.
- Sequential scripts wait for dependent loads. GUI progress can be asynchronous without weakening command dependency.

## Jobs and persistence

- Workers receive immutable snapshots and return versioned results. The executor owns commits; workers never mutate Document behind the UI.
- Bound queues, frame caches and expensive jobs. Cancel work and reject stale results after deletion, reimport, frame or parameter changes.
- Persist explicit versioned schemas, source identity/import policy and stable references. Do not serialize GPU handles or use vector indices as portable identities.
- Changed source files produce a diagnostic/reimport path, not silently reassigned saved selections.

## Desktop and verification

Build the scientific work surface with viewport, compact object/representation controls, properties and console. Preserve focus so typing or opening menus does not move the camera. Expose relevant empty/loading/error states.

Test affected workflows through domain entry points: GUI-equivalent and console commands agree, undo restores relevant state, and sessions preserve identities/styles. For jobs cover cancellation/stale results; for input routing verify the actual desktop when available.

Follow project tracking for cross-module work. Report runnable behavior, compatibility and missing platform verification.
