---
name: axmol-representations
description: Implement or review AXMol CPU representation generation, ball-and-stick composition, cartoon, molecular surfaces and geometry cache dependencies. Use for scientific geometry, not GPU pass plumbing or generic mesh effects.
---

# AXMol Representations

Read representation/invalidation sections of [architecture.md](../../../docs/benchmark-grounded-method-research/rust-molecular-viewer/architecture.md) and the relevant [literature entry](../../../docs/benchmark-grounded-method-research/rust-molecular-viewer/references.md).

## Boundaries

- CPU geometry starts in `crates/axmol-app/src/representation/`, independent of egui/wgpu. Split a crate only for demonstrated reuse.
- Inputs identify topology, coordinates, target and parameters. Outputs carry geometry and scientific ownership mappings; generation does not mutate molecular data.
- Ball & Stick composes sphere and bond generation. Coexisting styles/visibility should not accidentally duplicate primitives.
- Distinguish surface geometry target from display masking/cropping.

## Algorithm work

For cartoon, split discontinuous chains before smoothing, preserve residue ownership, and test orientation at straight/short segments. File annotations and computed secondary structure retain distinct provenance. CA coordinates alone do not establish helices. Nucleic acids need their own structural rules.

For surfaces, state VdW/SAS/SES, radius source, probe, resolution, cavity and smoothing policy. Marching Cubes extracts an isosurface, not its scientific definition. Library reuse still requires numerical validation; SAS output is not SES.

Before adopting an algorithm, verify its original method or maintained implementation and record reading scope. A literature entry does not establish implementation correctness.

## Validation

- Use bounded, cancellable jobs; app commits only results matching input revisions.
- Cache keys include coordinates, target, relevant parameters and algorithm version. Color-only changes should retain geometry unless it actually depends on color.
- Match tests to the change: gaps/orientation for cartoon; analytic cases, topology and convergence for surfaces; empty/missing data where relevant.
- Area/volume reports need accuracy checks separate from visual mesh quality, especially after smoothing.

Report scientific definition, approximation limits, numerical tests and cache behavior.
