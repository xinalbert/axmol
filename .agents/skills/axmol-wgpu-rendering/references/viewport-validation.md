# AXMol viewport validation

## Visual and picking checks

Run from the workspace root with a native adapter when the change touches shader output, depth, picking or layout. The desktop binary tests include offscreen GPU/CPU comparisons and stale-readback checks. The native-window regression opens both backends in sequence and checks the export path.

```sh
cargo test --locked -p axmol-app --bin axmol-desktop-app -- --include-ignored --skip viewport_benchmark
cargo test --locked -p axmol-app --test viewport_export -- --ignored --test-threads=1
```

- Exercise the risk with a fixture that makes failure visible. The existing cases distinguish bond halves by color and ID, inspect a shared joint and an end-on stick, hide atoms, cross the near plane and change the physical viewport mapping with a pick in flight. Compare integer IDs at known interior pixels exactly. For whole-image comparison, record color tolerance and the mismatch count relative to coverage. CPU and GPU line edge sampling can differ. [Adapter tests](../../../../crates/axmol-app/src/gpu/tests.rs) · [Layout and stale picks](../../../../crates/axmol-app/src/viewport.rs)
- Check that the native run used the requested backend. Composite the transparent PNG over the preview background and compare to the corresponding viewport in the window image. Preserve scripted save order, selection and camera changes, and measurement labels. Use the native window test for composition and layout changes. An offscreen adapter run exercises the molecular pass. [PNG regression](../../../../crates/axmol-app/tests/viewport_export.rs)
- Report actual backend, viewport sizes and tests run. Use adapter execution to verify visual behavior and readback. The recorded migration verified Apple M4 Metal. Record platform coverage separately for each subsequent run. [Migration evidence](../../../../docs/project-implementation-tracker/current.md)

## Rendering benchmarks

Use the existing release benchmark for CPU/GPU viewport comparisons. It covers 1CRN and 1TII with matched camera states and physical resolutions. Adapt inputs to the workload when testing scaling or unusually high coverage.

```sh
cargo test --release --locked -p axmol-app --bin axmol-desktop-app viewport_benchmark -- --ignored --nocapture
```

- Record fixture version or hash, atom/bond/instance counts, actual pixel extent, fragment coverage, camera sequence and quality settings. Include GPU model, backend, OS/driver, toolchain, dependency versions, warm-up and measured frame counts. Use the same inputs and quality in both paths.
- Time draw-data construction and upload separately from camera-motion frames with cached geometry. Report repeated p50/p95 for CPU raster, GPU host encoding and submission, and completion. Use timestamp queries for the GPU pass when supported. Collect query readback outside the measured pass. State whether completion waits serialize frames.
- Label the timed layer. Include egui composition, presentation and input when measuring desktop interactive latency.
- Separate attachment/instance allocation estimates, process RSS and actual driver memory. Estimate the current three single-sample attachments at 12 B per pixel before driver allocation overhead. A process running both paths reports combined memory.
- Use the published run for comparison conditions and historical results. Record new timings with their own conditions and retain limits on backend and dataset coverage. [Benchmark procedure and measured results](../../../../docs/benchmark-grounded-method-research/rust-molecular-viewer/implementation-plan.md#macos-metal-视口基准)
