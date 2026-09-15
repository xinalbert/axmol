---
name: axmol-molecular-data
description: Implement or review AXMol molecular identity, topology, frames, file import and selection semantics in axmol-core, axmol-io and axmol-select. Use for scientific data and parser/query regressions, not isolated GPU or UI styling.
---

# AXMol Molecular Data

Read relevant data/import/selection sections of [architecture.md](../../../docs/benchmark-grounded-method-research/rust-molecular-viewer/architecture.md). Follow [AGENTS.md](../../../AGENTS.md) for layout and common workflow.

## Contracts

- Separate source identifiers, stable identities, compact indices and frames. Selection bitmaps carry topology identity/revision.
- Preserve auth/label numbering, insertion codes, altloc, missing values and diagnostics. Third-party parser types stop at the adapter boundary.
- Match models by identity, not row order. Missing coordinates use presence masks and do not enter bounds, distances or rendering. Occupancy/B-factor may vary by frame.
- Conformer selection must not combine incompatible alternatives. Preserve explicit/template/inferred bond provenance and unknown order; HETATM is not a ligand classification.
- Name units and state numbering. Define scene transform and periodic distance behavior at query boundaries.

## Workflow

1. Identify the affected contract and minimal fixture. For a parser, verify retention of required semantics before adopting its data model.
2. Separate raw parsing from normalization. For selections, distinguish syntax, binding and evaluation changes.
3. Test identities and memberships, not only counts. Cover relevant model reordering, numbering, altloc or distance boundaries, without imposing the full catalog on an unrelated small change.
4. Explain compatibility and invalidation effects. Coordinate queries depend on frame/transform revisions; static selections should not recompute on camera motion.

For within/around/byres or named query changes, specify set membership, cutoff equality, precedence and snapshot/live behavior. Reject reference cycles and unsupported syntax instead of silently changing meaning.

Use P1/P2/P5/P6/P7 from [source-tracking.md](../../../docs/benchmark-grounded-method-research/rust-molecular-viewer/source-tracking.md) as appropriate. Project fixtures must run without the machine-specific PyMOL checkout.

Report changed contracts, verification and remaining format/compatibility limits.
