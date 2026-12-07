use super::*;
use crate::render_data::{Geometry, RenderObject};
use crate::scene::Representation;
use std::path::Path;

/// Opt-in, sequential frame preparation on a real GRO/XTC pair. The native
/// desktop run measures overlap and event-loop cadence separately.
#[test]
#[ignore = "requires AXMOL_BENCH_TOPOLOGY, AXMOL_BENCH_TRAJECTORY and a native GPU"]
fn trajectory_frame_benchmark() {
    let topology = std::env::var("AXMOL_BENCH_TOPOLOGY").unwrap();
    let trajectory = std::env::var("AXMOL_BENCH_TRAJECTORY").unwrap();
    let mut imported = axmol_io::import_file(Path::new(&topology)).unwrap();
    imported
        .attach_indexed_xtc(0, Path::new(&trajectory))
        .unwrap();
    let mut source = imported.structures()[0].clone();
    if let Ok(path) = std::env::var("AXMOL_BENCH_COORDINATES") {
        let mut file = std::fs::File::open(path).unwrap();
        let store = axmol_io::CoordinateStore::read_from(
            &mut file,
            source.shared_topology(),
            source.frame_count(),
            &|| false,
        )
        .unwrap();
        source = source.with_coordinate_store(store).unwrap();
    }
    let first = source.load_frame(0).unwrap();
    let mut molecule = Molecule::from_frame(&source, Some(&first), "trajectory benchmark");
    let mut style = Style::default();
    // The large solvent fixture has no protein. Match the desktop's default
    // sticks plus water dots, retaining the user's full atom population.
    for kind in Representation::ALL {
        let (enabled, mask) = molecule.default_representation(kind, false);
        style.set_representation(kind, enabled);
        molecule.representation_masks[kind as usize] = mask;
    }
    let (adapter, device, queue) = device();
    eprintln!("adapter: {:?}", adapter.get_info());
    let mut renderer = Renderer::new(&adapter, &device).unwrap();
    let mut camera = Camera::default();
    camera.fit(molecule.radius);
    let mut targets = Targets::new(&device, [1280, 720]).unwrap();
    eprintln!(
        "atoms={}, bonds={}, target=1280x720, camera={camera:?}",
        molecule.atoms.len(),
        molecule.bonds.len()
    );
    let mut samples = Vec::new();
    for index in 1..source.frame_count().min(101) {
        let start = Instant::now();
        let coordinates = source.load_frame(index).unwrap();
        let read = start.elapsed();
        let start = Instant::now();
        molecule.update_frame_positions(&coordinates);
        let apply = start.elapsed();
        let start = Instant::now();
        let (primitives, sweeps) = Geometry(std::iter::once(RenderObject {
            node: 0,
            molecule: &molecule,
            style: &style,
            backbone: None,
        }))
        .geometry()
        .unwrap();
        let build = start.elapsed();
        let start = Instant::now();
        renderer.upload(&device, &queue, &primitives).unwrap();
        renderer.upload_sweeps(&device, &queue, &sweeps).unwrap();
        let upload = start.elapsed();
        let start = Instant::now();
        renderer
            .prepare_frame(&queue, &targets, &camera, molecule.center, &style, None)
            .unwrap();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        renderer.encode(&device, &mut encoder, &mut targets, &style, None);
        queue.submit([encoder.finish()]);
        wait(&device);
        let submit_and_wait = start.elapsed();
        if index > 10 {
            samples.push(
                [read, apply, build, upload, submit_and_wait].map(|d| d.as_secs_f64() * 1000.0),
            );
        }
    }
    assert!(!samples.is_empty(), "benchmark needs at least 12 frames");
    for (column, name) in ["read", "apply", "build", "upload", "submit+wait"]
        .into_iter()
        .enumerate()
    {
        let mut times: Vec<_> = samples.iter().map(|sample| sample[column]).collect();
        times.sort_by(f64::total_cmp);
        eprintln!(
            "{name}: p50={:.3} ms p95={:.3} ms ({} frames)",
            times[times.len() / 2],
            times[(times.len() * 95).div_ceil(100) - 1],
            times.len()
        );
    }
}
