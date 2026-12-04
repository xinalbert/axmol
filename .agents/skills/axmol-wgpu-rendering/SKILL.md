---
name: axmol-wgpu-rendering
description: Implement or review AXMol wgpu resources, WGSL, camera, picking, offscreen output and GPU performance. Use for axmol-render and desktop GPU integration, not chemical parsing or CPU surface algorithms.
---

# AXMol WGPU Rendering

Read rendering/picking sections of [architecture.md](../../../docs/benchmark-grounded-method-research/rust-molecular-viewer/architecture.md). Follow [source layout](../../../crates/README.md); WGSL belongs to the renderer crate.

## Integration

- Renderer receives data, Device/Queue and targets. It does not own Document, Window, file parsers or chemistry inference.
- Check locked egui/wgpu APIs. Share the UI device where practical; avoid CPU image round trips for the live GPU viewport.
- Separate molecular depth/MSAA/offscreen passes from egui composition. Validate submission order and texture lifetime; paint within the UI pass is not an unrestricted extra-pass entry point.
- Define physical-pixel/DPI conversions, depth/clipping convention and zero-sized viewport behavior.

## Geometry and picking

- Reuse primitive resources with instances. Add compute culling/LOD/indirect drawing when measurements justify it.
- Define GPU layout/alignment, index bounds and ID mapping; domain structs are not raw shader buffers.
- Picking respects visibility, clipping and transforms. Integer IDs map to object/instance/state/target; do not blend IDs or use ordinary color resolve for them.
- Async readback carries scene/frame/camera/viewport revisions. Discard stale hits; hover must not synchronously wait on every move.
- Surface hits identify position/primitive; atom attribution is a separate defined operation.

## Verification

Inspect actual images and relevant pixel/ID behavior on an available backend. Cover the changed risks: occlusion, resize/DPI, overlays, transparency or clipping. Shader compilation alone is insufficient; report unavailable platform coverage.

For performance claims, use release builds and record hardware/backend, scene size/density, bonds, resolution, quality, warmup and repeated timings. Separate CPU submit time from GPU execution. Draw-call count does not prove million-atom interactivity.

Report visual/ID checks, resource lifecycle and measured performance proportional to the change.
