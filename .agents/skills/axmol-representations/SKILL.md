---
name: axmol-representations
description: Implement or review AXMol CPU representation generation, ball-and-stick composition, cartoon, molecular surfaces and geometry cache dependencies. Use for scientific geometry, not GPU pass plumbing or generic mesh effects.
---

# AXMol Representations

Read representation/invalidation sections of [architecture.md](../../../docs/benchmark-grounded-method-research/rust-molecular-viewer/architecture.md) and the relevant [literature entry](../../../docs/benchmark-grounded-method-research/rust-molecular-viewer/references.md).

## Boundaries

- Keep representation generation independent of egui and wgpu. Desktop ball-and-stick data lives in `render_data.rs`. Start new CPU geometry in the `axmol-app` representation module. Split a crate only for demonstrated reuse.
- Inputs identify topology, coordinates, target and parameters. Outputs carry geometry and scientific ownership mappings; generation does not mutate molecular data.
- Distinguish surface geometry target from display masking/cropping.
- CPU geometry preparation can feed the default GPU renderer. Route drawing for new representations through wgpu and verify their GPU output. [AXMol WGPU rendering](../axmol-wgpu-rendering/SKILL.md)

## Desktop ball-and-stick

- Change primitive generation once in the shared [draw data](../../../crates/axmol-app/src/render_data.rs). The GPU renderer and CPU fallback consume the same world-space radii, visibility, colors and atom ownership. Preserve separate meanings for domain identity and the atom slot used by the current viewport.
- For a visible bond, supply two endpoint materials. Sticks use a finite cylinder and one shared spherical joint per participating atom. When an atom sphere already encloses its joint, skip the redundant joint. Keep source order when a change can affect equal-depth color or ownership.
- Check connected joints, end-on sticks, both bond halves and hidden atoms when changing ball-and-stick semantics. For the display or upload side of those checks, use [axmol-wgpu-rendering](../axmol-wgpu-rendering/SKILL.md).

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
