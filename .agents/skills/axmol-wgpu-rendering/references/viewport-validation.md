# AXMol viewport validation

## Visual and picking checks

### Offscreen rendering

Run from the workspace root with a native wgpu adapter. Use offscreen tests to check molecular pixels, depth, transparency, picking, and PNG export. This is the default path when the screen is locked or the desktop is unavailable. It renders into GPU textures and reads them back without opening a window. Select the relevant test by name for a narrow change.

```sh
cargo test --locked -p axmol-app --lib -- --ignored --skip benchmark --skip export_qa_inputs --test-threads=1
```

On macOS, exercise the CLI PNG workflow with the `offscreen` feature and without the desktop feature.

```sh
cargo test --locked -p axmol-app --no-default-features --features offscreen --test script_commands exports_fitted_cartoon_and_cyan_spheres_with_metal -- --ignored
```

- Compare integer IDs at known interior pixels exactly. For whole-image comparisons, record color tolerance and the mismatch count relative to coverage. CPU and GPU line edge sampling can differ. [Adapter tests](../../../../crates/axmol-app/src/gpu/tests.rs)
- Report the actual backend, viewport size, and tests run. Record an unavailable GPU adapter as unverified GPU coverage. [Migration evidence](../../../../docs/project-implementation-tracker/current.md)

### Window integration

Run the relevant native-window tests for window compositing, native controls, or window input and layout. When the desktop is unavailable, record the outstanding window check and continue with the applicable offscreen checks.

```sh
cargo test --locked -p axmol-app --test viewport_export -- --ignored --test-threads=1
```

Check the backend used by the window test. For composition changes, composite the transparent PNG over the preview background and compare it with the corresponding window pixels. [Window regression](../../../../crates/axmol-app/tests/viewport_export.rs) · [Layout and stale picks](../../../../crates/axmol-app/src/bin/axmol-desktop-app/view/viewport.rs)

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
