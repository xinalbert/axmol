---
name: axmol-wgpu-rendering
description: Implement or review AXMol desktop wgpu rendering, shader and camera behavior, asynchronous picking, eframe composition, PNG fidelity, and CPU/GPU viewport benchmarks.
---

# AXMol WGPU Rendering

Work from the current [rendering architecture](../../../docs/benchmark-grounded-method-research/rust-molecular-viewer/architecture.md#10-渲染与交互边界). The desktop host and molecular pass share eframe's device and queue. Ship new molecular representations, viewport effects and molecular image exports through the default GPU path. CPU rasterization is the fallback when that path is unavailable. Use `--cpu-viewport` to exercise the fallback explicitly.

## Locate the change

- For pass ordering, GPU resources, camera math, picking or pixel mapping, read the [viewport integration reference](references/viewport-integration.md). Start with [gpu.rs](../../../crates/axmol-app/src/gpu.rs) for GPU work or [viewport.rs](../../../crates/axmol-app/src/bin/axmol-desktop-app/view/viewport.rs) for desktop transport and lifecycle.
- For image regressions, adapter coverage or performance claims, use the [viewport validation reference](references/viewport-validation.md). Select the checks that exercise the changed behavior.
- For visibility, representation geometry or scientific ownership, use [axmol-representations](../axmol-representations/SKILL.md) and follow the shared [draw data](../../../crates/axmol-app/src/render_data.rs) into both backends.

## Migrate or extend a render path

1. Check the APIs of the locked eframe, egui-wgpu and wgpu versions. Pass model-space primitives, materials and ownership to the GPU renderer. Reuse that data for supported CPU fallback drawing. Keep chemistry and Document access in the application and representation layers.
2. Verify the offscreen pass on an actual adapter with a small asymmetric fixture. Check occlusion, near-plane intersections and ownership where the change affects them. Verify the feature through the default desktop GPU path. Use CPU fallback for diagnostic comparisons where it supports the same representation.
3. Submit the molecular pass before egui composes its native color texture on the same device. Keep viewport sizing, picking and export consistent in physical pixels. Compose viewport PNGs with the scene labels on a transparent target.
4. Tie async pick requests to the frame and layout they sampled. Exercise resize or redraw while a readback is pending when the change affects either. Measure a release build when the work changes performance or makes a speed claim.
