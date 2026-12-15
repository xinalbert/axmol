use super::*;
use crate::{
    render_data::{self, Material},
    scene::Molecule,
};
use std::time::Instant;

mod trajectory;

#[test]
#[ignore = "measures first surface construction on a native wgpu adapter"]
fn surface_build_benchmark() {
    use crate::surface::SurfaceKind;

    let (adapter, device, queue) = device();
    eprintln!("{:?}", adapter.get_info());
    let mol = molecule(include_str!("../../assets/1tii.pdb"));
    let mut surface = surface::SurfaceRenderer::new(&device);
    for kind in [SurfaceKind::Ses, SurfaceKind::Sas, SurfaceKind::Gaussian] {
        let mut style = Style {
            sticks: false,
            surface: true,
            surface_kind: kind,
            ..Style::default()
        };
        let mut results = Vec::new();
        for _ in 0..5 {
            let start = Instant::now();
            let prepared = loop {
                match PreparedSurface::build(&mol, &style) {
                    Ok(prepared) => break prepared.unwrap(),
                    Err(SurfaceError::Budget(_)) => {
                        style.surface_spacing =
                            crate::surface::coarser_surface_spacing(style.surface_spacing).unwrap();
                    }
                    Err(error) => panic!("{error}"),
                }
            };
            let cpu_ms = start.elapsed().as_secs_f64() * 1000.0;
            let start = Instant::now();
            surface.prepare(&device, &prepared).unwrap();
            let upload_ms = start.elapsed().as_secs_f64() * 1000.0;
            let start = Instant::now();
            loop {
                let mut encoder =
                    device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
                surface.encode_compute(&mut encoder);
                queue.submit([encoder.finish()]);
                wait(&device);
                if matches!(
                    surface.poll_status(&device, &queue).unwrap().unwrap(),
                    SurfaceProgress::Ready(_)
                ) {
                    break;
                }
            }
            results.push([cpu_ms, upload_ms, start.elapsed().as_secs_f64() * 1000.0]);
            if results.len() == 1 {
                eprintln!(
                    "{kind:?} {} atoms, {} cells, {} points, {:.2} angstrom spacing",
                    prepared.atoms.len(),
                    prepared.cell_count(),
                    prepared.point_count(),
                    prepared.grid.spacing
                );
            }
        }
        let median = |stage| {
            let mut timings: Vec<f64> =
                results.iter().skip(1).map(|result| result[stage]).collect();
            timings.sort_by(f64::total_cmp);
            f64::midpoint(timings[1], timings[2])
        };
        eprintln!(
            "{kind:?} median CPU {:.2}, upload {:.2}, GPU wait {:.2} ms",
            median(0),
            median(1),
            median(2)
        );
    }
}

#[test]
#[ignore = "measures surface camera redraws on a native wgpu adapter"]
fn surface_color_rotation_benchmark() {
    use crate::representation::surface_fields::SpatialField;
    use crate::scene::SurfaceField;

    let (adapter, device, queue) = device();
    eprintln!("{:?}", adapter.get_info());
    let mut renderer = Renderer::new(&adapter, &device).unwrap();
    let mut molecule = molecule(include_str!("../../assets/1tii.pdb"));
    let style = Style {
        sticks: false,
        surface: true,
        ..Style::default()
    };
    let surface = PreparedSurface::build(&molecule, &style).unwrap().unwrap();
    let mut camera = Camera::default();
    camera.fit(molecule.radius);
    let mut targets = Targets::new(&device, [1280, 720]).unwrap();
    renderer.upload_surface(&device, 0, &surface).unwrap();
    let mut draw = |renderer: &mut Renderer, camera: &Camera| {
        let start = Instant::now();
        renderer
            .prepare_frame(&queue, &targets, camera, molecule.center, &style, None)
            .unwrap();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        renderer.encode(&device, &mut encoder, &mut targets, &style, None);
        queue.submit([encoder.finish()]);
        wait(&device);
        start.elapsed().as_secs_f64() * 1_000.0
    };
    renderer
        .upload_object_surface_materials(&device, &queue, 0, 0, &molecule, &style)
        .unwrap();
    loop {
        draw(&mut renderer, &camera);
        if matches!(
            renderer.poll_surface(&device, &queue, 0).unwrap().unwrap(),
            SurfaceProgress::Ready(_)
        ) {
            break;
        }
    }
    for field in [SpatialField::Mlp, SpatialField::AromaticFaceEdge] {
        molecule.surface_fields = vec![SurfaceField {
            source: field
                .prepare(&molecule, &crate::jobs::Cancellation::default())
                .unwrap(),
            mask: vec![true; molecule.atoms.len()],
            values: [-20.0, 0.0, 20.0],
            colors: [[0.02, 0.12, 0.45], [0.9; 3], [0.4, 0.10, 0.02]],
        }];
        let upload_start = Instant::now();
        renderer
            .upload_object_surface_materials(&device, &queue, 0, 0, &molecule, &style)
            .unwrap();
        let upload_ms = upload_start.elapsed().as_secs_f64() * 1000.0;
        let first = draw(&mut renderer, &camera);
        let mut times = Vec::new();
        for angle in 0..24u16 {
            camera.set_angles(f32::from(angle) * 0.031, 0.2);
            let elapsed = draw(&mut renderer, &camera);
            if angle >= 4 {
                times.push(elapsed);
            }
        }
        times.sort_by(f64::total_cmp);
        eprintln!(
            "1TII {field:?} material/index upload {upload_ms:.2} ms, first {first:.2} ms, rotation p50/p95 {:.2}/{:.2} ms",
            times[9], times[18]
        );
    }
}

const JUNCTION: &str = include_str!("../../tests/fixtures/stick_junction.pdb");
const CRAMBIN: &str = include_str!("../../../axmol-io/tests/fixtures/rcsb/1crn.pdb");
const DNA: &str = include_str!("../../tests/fixtures/1bna.pdb");

#[test]
#[ignore = "requires a native wgpu adapter"]
fn ring_valence_sticks_render_inside_both_rings() {
    let data = axmol_io::import_text(
        axmol_io::ImportFormat::Mmcif,
        include_str!("../../tests/fixtures/ring_valence.cif"),
    )
    .unwrap();
    let mut mol = Molecule::from_structure(&data.structures()[0], 0, "ring valence");
    let (adapter, device, queue) = device();
    let mut renderer = Renderer::new(&adapter, &device).unwrap();
    let mut camera = Camera {
        distance: 33.0,
        projection: crate::scene::ProjectionMode::Orthographic,
        ..Camera::default()
    };
    camera.set_angles(0.0, 0.0);
    let size = [960, 540];
    let mut targets = Targets::new(&device, size).unwrap();
    let mut style = Style::default();
    let mut render = |mol: &Molecule, style: &Style| {
        renderer
            .upload(&device, &queue, &render_data::primitives(mol, style, 0))
            .unwrap();
        renderer
            .prepare_frame(&queue, &targets, &camera, mol.center, style, None)
            .unwrap();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        renderer.encode(&device, &mut encoder, &mut targets, style, None);
        queue.submit([encoder.finish()]);
        pixels(&device, &queue, &targets.id, size)
    };
    let ring_ids = render(&mol, &style);
    style.bond_appearance.stick_valence_scale = 1.45;
    let scaled_ids = render(&mol, &style);
    assert!(
        ring_ids
            .iter()
            .zip(&scaled_ids)
            .any(|(old, new)| old != new),
        "scaling multiple bonds must change their projected coverage"
    );
    style.sticks = false;
    style.lines = true;
    style.bond_appearance.line_valence_mode = crate::scene::LineValenceMode::Offset;
    style.bond_appearance.line_valence_size = 0.16;
    let line_ids = render(&mol, &style);
    style.bond_display.valence = crate::scene::BondValence::Off;
    let line_single_ids = render(&mol, &style);
    let mut picked = [false; 2];
    for (pixel, single) in line_ids
        .as_chunks::<4>()
        .0
        .iter()
        .zip(line_single_ids.as_chunks::<4>().0)
    {
        if *pixel == [0; 4] || *single != [0; 4] {
            continue;
        }
        let bond_index = u32::from_le_bytes(*pixel) as usize - mol.atoms.len() - 1;
        let bond = &mol.bonds[bond_index];
        if bond.a < 6 && bond.b < 6 {
            picked[0] = true;
        } else if (6..11).contains(&bond.a) && (6..11).contains(&bond.b) {
            picked[1] = true;
        }
    }
    assert_eq!(picked, [true, true]);
    style = Style::default();
    for bond in &mut mol.bonds {
        if bond.a < 11 && bond.b < 11 {
            bond.order = axmol_core::BondOrder::Single;
        }
    }
    let single_ids = render(&mol, &style);
    let mut inner_pixels = [0, 0];
    for (with_order, single) in ring_ids
        .as_chunks::<4>()
        .0
        .iter()
        .zip(single_ids.as_chunks::<4>().0)
    {
        if *single == [0; 4] {
            match u32::from_le_bytes(*with_order) {
                1..=6 => inner_pixels[0] += 1,
                7..=11 => inner_pixels[1] += 1,
                0 => {}
                id => panic!("unexpected new pick ID: {id}"),
            }
        }
    }
    assert!(
        inner_pixels.into_iter().all(|count| count > 10),
        "{inner_pixels:?}"
    );
}

fn molecule(input: &str) -> Molecule {
    let data = axmol_io::import_text(axmol_io::ImportFormat::Pdb, input).unwrap();
    let structure = &data.structures()[0];
    Molecule::from_structure(structure, 0, "fixture")
}

pub(crate) fn device() -> (wgpu::Adapter, wgpu::Device, wgpu::Queue) {
    offscreen::request_device(wgpu::Features::TIMESTAMP_QUERY).unwrap()
}

pub(crate) fn wait(device: &wgpu::Device) {
    offscreen::wait(device, None).unwrap();
}

fn mapped(device: &wgpu::Device, buffer: &wgpu::Buffer) -> Vec<u8> {
    let (sender, receiver) = std::sync::mpsc::channel();
    buffer.map_async(wgpu::MapMode::Read, .., move |result| {
        sender.send(result).unwrap();
    });
    wait(device);
    receiver.try_recv().unwrap().unwrap();
    let bytes = buffer.get_mapped_range(..).unwrap().to_vec();
    buffer.unmap();
    bytes
}

pub(super) fn pixels(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    size: [u32; 2],
) -> Vec<u8> {
    let bytes_per_pixel = if texture.format() == ID {
        PICK_BYTES_PER_PIXEL
    } else {
        4
    };
    let row = size[0] * bytes_per_pixel;
    let stride = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(stride) * u64::from(size[1]),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(stride),
                rows_per_image: None,
            },
        },
        extent(size),
    );
    queue.submit([encoder.finish()]);
    mapped(device, &buffer)
        .chunks_exact(stride as usize)
        .flat_map(|line| line[..row as usize].chunks_exact(bytes_per_pixel as usize))
        .flat_map(|pixel| pixel[..4].iter().copied())
        .collect()
}

#[test]
#[ignore = "requires a native wgpu adapter"]
fn selection_outline_preserves_materials_occluders_and_pick_ids() {
    let (adapter, device, queue) = device();
    let mut renderer = Renderer::new(&adapter, &device).unwrap();
    let mut camera = Camera {
        distance: 12.0,
        ..Camera::default()
    };
    camera.set_angles(0.0, 0.0);
    let style = Style {
        ambient: 1.0,
        direct: 0.0,
        specular: 0.0,
        selection_color: [1.0, 1.0, 0.0],
        ..Style::default()
    };
    let size = [160, 96];
    let mut targets = Targets::new(&device, size).unwrap();
    let primitives = [
        Primitive::Sphere {
            center: [0.0, 0.0, -1.0],
            radius: 2.0,
            material: Material {
                color: [1.0, 0.0, 1.0],
                opacity: 1.0,
                slot: 0,
            },
        },
        Primitive::Sphere {
            center: [1.0, 0.0, 1.0],
            radius: 1.2,
            material: Material {
                color: [0.0, 1.0, 0.0],
                opacity: 1.0,
                slot: 1,
            },
        },
    ];
    renderer.upload(&device, &queue, &primitives).unwrap();
    let mut draw = |slots: &[u32]| {
        renderer.upload_selection(&device, slots).unwrap();
        renderer
            .prepare_frame(&queue, &targets, &camera, [0.0; 3], &style, None)
            .unwrap();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        renderer.encode(&device, &mut encoder, &mut targets, &style, None);
        queue.submit([encoder.finish()]);
        (
            pixels(&device, &queue, &targets.color, size),
            pixels(&device, &queue, &targets.id, size),
        )
    };
    let (base, ids) = draw(&[]);
    let (marked, marked_ids) = draw(&[1, 0]);
    assert_eq!(marked_ids, ids);
    assert_eq!(draw(&[]), (base.clone(), ids.clone()));

    let mut cpu = raster::Frame::blank(size[0], size[1], [0; 3]);
    cpu.rgba.copy_from_slice(&base);
    for (pick, id) in cpu.pick_id.iter_mut().zip(ids.as_chunks::<4>().0) {
        *pick = i64::from(u32::from_le_bytes(*id)) - 1;
    }
    cpu.outline_selection(&[1, 0], style.selection_color);
    assert_eq!(cpu.rgba, marked);

    let mut background_edge = 0;
    let mut occlusion_edge = 0;
    let mut selected_interior = 0;
    let mut foreground = 0;
    for (index, &pick) in cpu.pick_id.iter().enumerate() {
        let offset = index * 4;
        let pixel = &marked[offset..offset + 4];
        let original = &base[offset..offset + 4];
        if pick == 1 {
            assert_eq!(pixel, original);
            foreground += 1;
        } else if pixel != original {
            assert_eq!(pixel, [255, 255, 0, 255]);
            background_edge += usize::from(pick == -1);
            occlusion_edge += usize::from(pick == 0);
        } else if pick == 0 {
            assert_eq!(pixel, [255, 0, 255, 255]);
            selected_interior += 1;
        }
    }
    assert!(background_edge > 0 && occlusion_edge > 0 && selected_interior > 0 && foreground > 0);
}

#[test]
#[ignore = "requires a native wgpu adapter"]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
#[expect(
    clippy::too_many_lines,
    reason = "full pixel and single-pixel checks share the same cases"
)]
fn molecular_pixels_and_async_pick_match_cpu() {
    let (adapter, device, queue) = device();
    eprintln!("{:?}", adapter.get_info());
    let mut renderer = Renderer::new(&adapter, &device).unwrap();
    let mut mol = molecule(JUNCTION);
    mol.color[0] = [1., 0., 0.];
    mol.color[1] = [0., 0., 1.];
    let mut cam = Camera {
        distance: 12.0,
        ..Camera::default()
    };
    cam.set_angles(0.0, 0.0);
    let mut style = Style {
        ambient: 1.,
        direct: 0.,
        specular: 0.,
        ..Style::default()
    };

    for (case, size) in [[320, 320], [489, 213], [199, 243], [320, 320], [280, 220]]
        .into_iter()
        .enumerate()
    {
        match case {
            1 => {
                cam.set_angles(0.5, std::f32::consts::FRAC_PI_2);
                assert!(cam.orbit([0.0, 0.0], [0.0, 0.3]));
                cam.pan = [24.0, -16.0];
                style.spheres = true;
                style.sphere_scale = 0.55;
                style.ambient = 0.14;
                style.direct = 0.45;
                style.specular = 1.0;
                mol.selected[0] = true;
                mol.visible[4] = false;
            }
            2 => {
                mol.center = [0.; 3];
                mol.atoms[0].pos = [0., 0., -1.];
                mol.atoms[1].pos = [0., 0., 1.];
                mol.bonds.retain(|b| b.a == 0 && b.b == 1);
                cam.set_angles(0.0, 0.0);
                cam.pan = [0.0; 2];
                style.spheres = false;
                mol.selected[0] = false;
            }
            3 => {
                style.sticks = false;
                style.lines = true;
                mol.atoms[1].pos[0] = 1.0;
            }
            4 => {
                cam.projection = crate::scene::ProjectionMode::Orthographic;
                style.sticks = true;
                style.lines = false;
                style.spheres = true;
            }
            _ => {}
        }
        let [w, h] = size;
        let mut targets = Targets::new(&device, size).unwrap();
        let primitives = render_data::primitives(&mol, &style, 0);
        renderer.upload(&device, &queue, &primitives).unwrap();
        renderer
            .prepare_frame(&queue, &targets, &cam, mol.center, &style, None)
            .unwrap();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        renderer.encode(&device, &mut encoder, &mut targets, &style, None);
        queue.submit([encoder.finish()]);
        let color = pixels(&device, &queue, targets.color(), size);
        let id = pixels(&device, &queue, &targets.id, size);
        let cpu = raster::render(&mol, &cam, &style, w, h, &[]);
        let mut mismatches = 0;
        for (i, bytes) in id.as_chunks::<4>().0.iter().enumerate() {
            let actual = i64::from(u32::from_le_bytes(*bytes)) - 1;
            let error = color[i * 4..i * 4 + 4]
                .iter()
                .zip(&cpu.rgba[i * 4..i * 4 + 4])
                .any(|(a, b)| a.abs_diff(*b) > 2);
            mismatches += usize::from(actual != cpu.pick_id[i] || error);
        }
        let covered = cpu.pick_id.iter().filter(|&&slot| slot >= 0).count();
        assert!(covered > if case == 3 { 15 } else { 50 });
        assert!(
            mismatches <= covered / 100 + 2,
            "{mismatches} mismatches among {covered} covered pixels, case {case}"
        );
        eprintln!("case {case}: {mismatches} color/ID mismatches, {covered} covered pixels");
        let mut checks = vec![([0, 0], None)];
        if case == 0 || case == 3 {
            let [start, end] = [0, 1].map(|slot| {
                cam.project(mol.atoms[slot].pos, mol.center, w as f32, h as f32)
                    .unwrap()
            });
            for (t, slot, rgb) in [(0.2, 0, [255, 0, 0]), (0.8, 1, [0, 0, 255])] {
                let pixel = [
                    (start.x + (end.x - start.x) * t).round() as u32,
                    (start.y + (end.y - start.y) * t).round() as u32,
                ];
                let index = (pixel[1] * w + pixel[0]) as usize * 4;
                if case == 0 {
                    assert_eq!(&color[index..index + 3], &rgb);
                } else {
                    let value = &color[index..index + 3];
                    assert!(value[2 * slot] > value[2 * (1 - slot)]);
                }
                checks.push((pixel, Some(if case == 3 { mol.atoms.len() } else { slot })));
            }
            let middle_x = f32::midpoint(start.x, end.x).round() as u32;
            let middle_y = f32::midpoint(start.y, end.y).round() as u32;
            let midpoint = ((middle_y * w + middle_x) * 4) as usize;
            assert!(color[midpoint] > 80 && color[midpoint + 2] > 80);
        }
        if case == 2 {
            checks.push(([w / 2, h / 2], Some(1)));
        }
        let readbacks = checks
            .into_iter()
            .map(|(pixel, expected)| (targets.request_pick(&device, &queue, pixel), expected))
            .collect::<Vec<_>>();
        wait(&device);
        for (pick, expected) in readbacks {
            assert_eq!(pick.try_get().unwrap().unwrap(), expected);
        }
    }
}

#[test]
#[ignore = "requires a native wgpu adapter"]
fn connected_backbone_spans_interpolate_colors_and_keep_pick_owners() {
    use crate::representation::{Backbone, Ring, Span};

    let (adapter, device, queue) = device();
    let mut renderer = Renderer::new(&adapter, &device).unwrap();
    let mut mol = molecule(CRAMBIN);
    let first = 0;
    let first_key = mol.atoms[first].residue_key;
    let second = mol
        .atoms
        .iter()
        .position(|atom| atom.residue_key != first_key)
        .unwrap();
    let second_key = mol.atoms[second].residue_key;
    mol.color[first] = [1.0, 0.0, 0.0];
    mol.color[second] = [0.0, 0.0, 1.0];
    let residue_count = mol
        .atoms
        .iter()
        .map(|atom| crate::representation::index(atom.residue_key))
        .max()
        .unwrap()
        + 1;
    let mut anchors = vec![None; residue_count];
    anchors[crate::representation::index(first_key)] = Some(first);
    anchors[crate::representation::index(second_key)] = Some(second);
    let backbone = Backbone {
        rings: [-2.0, 0.0, 2.0]
            .map(|x| Ring {
                center: [x, 0.0, 0.0],
                right: [0.0, 1.0, 0.0],
                up: [0.0, 0.0, 1.0],
                radii: [0.35; 2],
                ..Ring::default()
            })
            .into(),
        spans: [first_key, second_key]
            .into_iter()
            .enumerate()
            .map(|(first_ring, owner)| Span {
                first_ring,
                owner,
                trace_only: false,
                nucleic: false,
                helix_tube: false,
            })
            .collect(),
        anchors,
        ..Backbone::default()
    };
    let style = Style {
        cartoon: true,
        ambient: 1.0,
        direct: 0.0,
        specular: 0.0,
        ..Style::default()
    };
    let sweeps = render_data::sweeps(&backbone, &mol, &style).unwrap();
    assert_eq!(sweeps.len(), 2);
    assert_ne!(sweeps[0].id, sweeps[1].id);
    assert_eq!(
        sweeps[0].colors[1].map(f32::to_bits),
        sweeps[1].colors[0].map(f32::to_bits)
    );
    renderer.upload_sweeps(&device, &queue, &sweeps).unwrap();
    let mut camera = Camera {
        distance: 8.0,
        ..Camera::default()
    };
    camera.set_angles(0.0, 0.0);
    let mut targets = Targets::new(&device, [128, 80]).unwrap();
    renderer
        .prepare_frame(&queue, &targets, &camera, [0.0; 3], &style, None)
        .unwrap();
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    renderer.encode(&device, &mut encoder, &mut targets, &style, None);
    queue.submit([encoder.finish()]);
    let rgba = pixels(&device, &queue, targets.color(), targets.size);
    let ids = pixels(&device, &queue, &targets.id, targets.size);
    for sweep in &sweeps {
        assert!(
            rgba.chunks_exact(4)
                .zip(ids.chunks_exact(4))
                .any(|(color, id)| {
                    u32::from_le_bytes(id.try_into().unwrap()) == sweep.id
                        && color[0] > 70
                        && color[2] > 70
                })
        );
    }
}

#[test]
#[ignore = "requires a native wgpu adapter"]
fn sphere_crossing_the_near_plane_occludes_farther_geometry() {
    let (adapter, device, queue) = device();
    let mut renderer = Renderer::new(&adapter, &device).unwrap();
    // A sphere intersecting the near plane must still draw its back surface,
    // and depth must select the nearer of the two collinear spheres.
    let mut targets = Targets::new(&device, [160, 160]).unwrap();
    let center = [0.; 3];
    let mut cam = Camera {
        distance: 1.0,
        ..Camera::default()
    };
    cam.set_angles(0.0, 0.0);
    let solids = [
        Primitive::Sphere {
            center: [0., 0., 0.],
            radius: 0.2,
            material: Material {
                opacity: 1.0,
                slot: 1,
                color: [0., 0., 1.],
            },
        },
        Primitive::Sphere {
            center: [0., 0., 1.],
            radius: 0.1,
            material: Material {
                opacity: 1.0,
                slot: 0,
                color: [1., 0., 0.],
            },
        },
    ];
    renderer.upload(&device, &queue, &solids).unwrap();
    renderer
        .prepare_frame(&queue, &targets, &cam, center, &Style::default(), None)
        .unwrap();
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    renderer.encode(&device, &mut encoder, &mut targets, &Style::default(), None);
    queue.submit([encoder.finish()]);
    let pick = targets.request_pick(&device, &queue, [80, 80]);
    wait(&device);
    assert_eq!(pick.try_get().unwrap().unwrap(), Some(0));
}

#[test]
#[ignore = "release benchmark requiring a native wgpu adapter"]
#[allow(clippy::cast_precision_loss)]
#[expect(
    clippy::too_many_lines,
    reason = "the benchmark keeps setup and timing boundaries together"
)]
fn viewport_benchmark() {
    let (adapter, device, queue) = device();
    eprintln!("{:?}", adapter.get_info());
    let mut renderer = Renderer::new(&adapter, &device).unwrap();
    let style = Style::default();
    let timestamp = device
        .features()
        .contains(wgpu::Features::TIMESTAMP_QUERY)
        .then(|| {
            let queries = device.create_query_set(&wgpu::QuerySetDescriptor {
                label: None,
                ty: wgpu::QueryType::Timestamp,
                count: 2,
            });
            let buffer = |usage| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: None,
                    size: 16,
                    usage,
                    mapped_at_creation: false,
                })
            };
            (
                queries,
                buffer(wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC),
                buffer(wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ),
            )
        });
    for (name, input, size) in [
        ("1crn", CRAMBIN, [1920, 1080]),
        ("1tii", include_str!("../../assets/1tii.pdb"), [1280, 720]),
        ("1tii", include_str!("../../assets/1tii.pdb"), [1920, 1080]),
    ] {
        let mol = molecule(input);
        let mut camera = Camera::default();
        camera.fit(mol.radius);
        let start = Instant::now();
        let primitives = render_data::primitives(&mol, &style, 0);
        let build = start.elapsed().as_secs_f64() * 1000.0;
        let start = Instant::now();
        renderer.upload(&device, &queue, &primitives).unwrap();
        queue.submit([]);
        wait(&device);
        let upload = start.elapsed().as_secs_f64() * 1000.0;
        let mut targets = Targets::new(&device, size).unwrap();
        let mut cpu = Vec::new();
        let mut submit = Vec::new();
        let mut completion = Vec::new();
        let mut pass = Vec::new();
        for i in 0..100 {
            camera.set_angles((i % 20) as f32 * 0.015, 0.2);
            let start = Instant::now();
            std::hint::black_box(raster::render(&mol, &camera, &style, size[0], size[1], &[]));
            let cpu_ms = start.elapsed().as_secs_f64() * 1000.0;

            let start = Instant::now();
            renderer
                .prepare_frame(&queue, &targets, &camera, mol.center, &style, None)
                .unwrap();
            let mut encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            renderer.encode(
                &device,
                &mut encoder,
                &mut targets,
                &style,
                timestamp
                    .as_ref()
                    .map(|(queries, _, _)| wgpu::RenderPassTimestampWrites {
                        query_set: queries,
                        beginning_of_pass_write_index: Some(0),
                        end_of_pass_write_index: Some(1),
                    }),
            );
            queue.submit([encoder.finish()]);
            let submit_ms = start.elapsed().as_secs_f64() * 1000.0;
            wait(&device);
            let completion_ms = start.elapsed().as_secs_f64() * 1000.0;
            let pass_ms = timestamp.as_ref().map(|(queries, resolve, read)| {
                let mut encoder =
                    device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
                encoder.resolve_query_set(queries, 0..2, resolve, 0);
                encoder.copy_buffer_to_buffer(resolve, 0, read, 0, 16);
                queue.submit([encoder.finish()]);
                let data = mapped(&device, read);
                let begin = u64::from_le_bytes(data[..8].try_into().unwrap());
                let end = u64::from_le_bytes(data[8..].try_into().unwrap());
                (end - begin) as f64 * f64::from(queue.get_timestamp_period()) / 1_000_000.0
            });
            if i >= 20 {
                cpu.push(cpu_ms);
                submit.push(submit_ms);
                completion.push(completion_ms);
                pass.extend(pass_ms);
            }
        }
        let coverage = pixels(&device, &queue, &targets.id, size)
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|&&p| p != [0; 4])
            .count() as f64
            / (f64::from(size[0]) * f64::from(size[1]));
        let percentiles = |times: &mut Vec<f64>| {
            times.sort_by(f64::total_cmp);
            let percentile = |percent: usize| {
                times
                    .get((times.len() * percent).div_ceil(100).saturating_sub(1))
                    .copied()
            };
            (percentile(50), percentile(95))
        };
        let attachment_bytes = u64::from(size[0]) * u64::from(size[1]) * 12;
        let instance_bytes = renderer.scene.as_ref().unwrap().size();
        eprintln!(
            "{name} {size:?}: {} atoms, {} bonds, {} instances, {:.2}% coverage at last sample, build {build:.3} ms, upload {upload:.3} ms, {attachment_bytes} attachment bytes, {instance_bytes} vertex bytes\n  CPU raster {:?}, GPU encode+submit {:?}, GPU submit+wait {:?}, GPU pass {:?} ms p50/p95",
            mol.atoms.len(),
            mol.bonds.len(),
            primitives.len(),
            coverage * 100.0,
            percentiles(&mut cpu),
            percentiles(&mut submit),
            percentiles(&mut completion),
            percentiles(&mut pass),
        );
    }
}

#[test]
#[ignore = "requires a native wgpu adapter"]
fn swept_triangles_and_atom_solids_share_depth_and_pick_ids() {
    use crate::representation::Ring;

    let (adapter, device, queue) = device();
    let mut renderer = Renderer::new(&adapter, &device).unwrap();
    let mut targets = Targets::new(&device, [192, 160]).unwrap();
    let mut camera = Camera {
        distance: 10.0,
        ..Camera::default()
    };
    camera.set_angles(0.0, 0.0);
    let style = Style {
        ambient: 1.0,
        direct: 0.0,
        specular: 0.0,
        ..Style::default()
    };
    for (mode, z, id, color) in [
        (
            crate::scene::ProjectionMode::Perspective,
            1.0,
            2,
            [0, 255, 0, 255],
        ),
        (
            crate::scene::ProjectionMode::Perspective,
            -1.0,
            1,
            [255, 0, 0, 255],
        ),
        (
            crate::scene::ProjectionMode::Orthographic,
            1.0,
            2,
            [0, 255, 0, 255],
        ),
        (
            crate::scene::ProjectionMode::Orthographic,
            -1.0,
            1,
            [255, 0, 0, 255],
        ),
    ] {
        camera.projection = mode;
        let ring = |x| Ring {
            center: [x, 0.0, z],
            right: [0.0, 1.0, 0.0],
            up: [0.0, 0.0, 1.0],
            radii: [0.7, 0.2],
            ..Ring::default()
        };
        renderer
            .upload_sweeps(
                &device,
                &queue,
                &[Sweep {
                    rings: [ring(-1.0), ring(1.0)],
                    colors: [[0.0, 1.0, 0.0]; 2],
                    opacity: 1.0,
                    id: 2,
                    caps: 3,
                    fine_profile: false,
                    hollow: false,
                }],
            )
            .unwrap();
        renderer
            .upload(
                &device,
                &queue,
                &[Primitive::Sphere {
                    center: [0.0; 3],
                    radius: 0.45,
                    material: Material {
                        opacity: 1.0,
                        slot: 0,
                        color: [1.0, 0.0, 0.0],
                    },
                }],
            )
            .unwrap();
        renderer
            .prepare_frame(&queue, &targets, &camera, [0.0; 3], &style, None)
            .unwrap();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        renderer.encode(&device, &mut encoder, &mut targets, &style, None);
        queue.submit([encoder.finish()]);
        let pixel = [96, 80];
        let pick = targets.request_pick(&device, &queue, pixel);
        wait(&device);
        assert_eq!(pick.try_get().unwrap().unwrap(), Some(id - 1));
        let image = pixels(&device, &queue, targets.color(), targets.size);
        let offset = 4 * (80 * 192 + 96);
        assert_eq!(image[offset..offset + 4], color);
    }
}

#[test]
#[ignore = "requires a native wgpu adapter"]
fn crambin_cartoon_ids_cover_helix_strand_and_loop() {
    use crate::{
        representation::Backbone,
        scene::{
            BackboneRadialSegments, BackboneSampling,
            HelixMode::{Curved, Ribbon, Straight},
            HelixProfile::{Dumbbell, Oval, Rectangle, Rounded},
        },
    };

    let (adapter, device, queue) = device();
    let mut renderer = Renderer::new(&adapter, &device).unwrap();
    let mut targets = Targets::new(&device, [640, 480]).unwrap();
    let import = axmol_io::import_text(axmol_io::ImportFormat::Pdb, CRAMBIN).unwrap();
    let structure = &import.structures()[0];
    let mol = Molecule::from_structure(structure, 0, "1CRN");
    let mut style = Style {
        sticks: false,
        cartoon: true,
        ..Style::default()
    };
    let mut cam = Camera::default();
    cam.fit(mol.radius);
    let mut previous_ids = Vec::new();
    for (mode, profile, helix_arrow, width, length, samples, fine) in [
        (Ribbon, Oval, false, 1.0, 1.0, 8, false),
        (Ribbon, Rectangle, false, 1.0, 1.0, 8, false),
        (Ribbon, Rounded, false, 1.0, 1.0, 8, false),
        (Ribbon, Dumbbell, false, 1.0, 1.0, 8, false),
        (Curved, Dumbbell, true, 1.0, 1.0, 8, false),
        (Straight, Dumbbell, true, 1.0, 1.0, 8, false),
        (Ribbon, Dumbbell, true, 1.0, 1.0, 8, false),
        (Ribbon, Dumbbell, true, 1.6, 1.0, 8, false),
        (Ribbon, Dumbbell, true, 1.6, 1.5, 8, false),
        (Ribbon, Oval, false, 1.0, 1.0, 8, true),
        (Ribbon, Oval, false, 1.0, 1.0, 20, false),
    ] {
        let cartoon = &mut style.representation_styles.cartoon;
        cartoon.helix_cylinder.mode = mode;
        cartoon.helix_cylinder.radius = 1.45;
        cartoon.helix_profile = profile;
        cartoon.arrowheads = crate::scene::CartoonArrows {
            helices: helix_arrow,
            width,
            length,
        };
        cartoon.sampling = BackboneSampling {
            longitudinal: samples,
            radial: if fine {
                BackboneRadialSegments::Sixteen
            } else {
                BackboneRadialSegments::Eight
            },
        };
        let backbone = Backbone::build_styled_frame(
            structure,
            0,
            &structure.frames()[0],
            &mol,
            None,
            *cartoon,
        )
        .unwrap();
        let sweeps = render_data::sweeps(&backbone, &mol, &style).unwrap();
        renderer.upload_sweeps(&device, &queue, &sweeps).unwrap();
        renderer
            .prepare_frame(&queue, &targets, &cam, mol.center, &style, None)
            .unwrap();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        renderer.encode(&device, &mut encoder, &mut targets, &style, None);
        queue.submit([encoder.finish()]);
        let ids = pixels(&device, &queue, &targets.id, targets.size);
        assert!(
            !previous_ids.contains(&ids),
            "{mode:?} {profile:?} {samples} {fine}"
        );
        for residue in [3, 10, 20, 25, 34] {
            let id = u32::try_from(mol.atoms.len()).unwrap() + residue;
            let offset = ids
                .as_chunks::<4>()
                .0
                .iter()
                .position(|&bytes| bytes == id.to_le_bytes())
                .unwrap_or_else(|| panic!("residue {residue} is absent in {mode:?} mode"));
            let pixel = [
                u32::try_from(offset % 640).unwrap(),
                u32::try_from(offset / 640).unwrap(),
            ];
            let pick = targets.request_pick(&device, &queue, pixel);
            wait(&device);
            assert_eq!(pick.try_get().unwrap().unwrap(), Some(id as usize - 1));
            assert_eq!(
                mol.atoms[backbone.anchors[residue as usize - 1].unwrap()].name,
                "CA"
            );
        }
        previous_ids.push(ids);
    }
}

#[test]
#[ignore = "requires a native wgpu adapter"]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the checked screen coordinates are floored to their pixel"
)]
fn cartoon_dashes_draw_and_pick_separately() {
    use crate::{
        representation::{Backbone, Ring, Span},
        scene::ProjectionMode,
    };
    let (adapter, device, queue) = device();
    let mut renderer = Renderer::new(&adapter, &device).unwrap();
    let mut targets = Targets::new(&device, [256, 256]).unwrap();
    let mut camera = Camera {
        projection: ProjectionMode::Orthographic,
        distance: 18.0,
        ..Camera::default()
    };
    camera.set_angles(0.0, 0.0);
    let import = axmol_io::import_text(axmol_io::ImportFormat::Pdb, CRAMBIN).unwrap();
    let structure = &import.structures()[0];
    let mut mol = Molecule::from_structure(structure, 0, "1CRN");
    let mut backbone = Backbone::build(structure, 0, &mol).unwrap();
    let [first, second] = &structure.topology().residues()[..2] else {
        unreachable!()
    };
    let owners = [first.key(), second.key()];
    backbone.cartoon_rings.clear();
    backbone.rings = (0..=8u16)
        .map(|step| Ring {
            center: [0.5 * f32::from(step) - 2.0, 0.0, 0.0],
            right: [0.0, 1.0, 0.0],
            up: [0.0, 0.0, 1.0],
            radii: [0.3; 2],
            ..Ring::default()
        })
        .collect();
    backbone.spans = (0..8)
        .map(|i| Span {
            first_ring: i,
            owner: owners[i / 4],
            trace_only: false,
            nucleic: false,
            helix_tube: false,
        })
        .collect();
    let style = Style {
        sticks: false,
        cartoon: true,
        ..Style::default()
    };
    let first_pick = mol.atoms.len();
    for dashed in [owners.as_slice(), &owners[1..]] {
        mol.cartoon_dash = Some(
            mol.atoms
                .iter()
                .map(|atom| dashed.contains(&atom.residue_key))
                .collect(),
        );
        let mut sweeps = render_data::sweeps(&backbone, &mol, &style).unwrap();
        if dashed.len() == 1 {
            for sweep in &mut sweeps {
                sweep.fine_profile = sweep.id as usize == first_pick + 1;
            }
        }
        renderer.upload_sweeps(&device, &queue, &sweeps).unwrap();
        renderer
            .prepare_frame(&queue, &targets, &camera, [0.0; 3], &style, None)
            .unwrap();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        renderer.encode(&device, &mut encoder, &mut targets, &style, None);
        queue.submit([encoder.finish()]);
        let pick_at = |x| {
            let point = camera
                .project([x, 0.0, 0.0], [0.0; 3], 256.0, 256.0)
                .unwrap();
            assert!(
                [point.x, point.y]
                    .into_iter()
                    .all(|n| (0.0..256.0).contains(&n))
            );
            let pick = targets.request_pick(&device, &queue, [point.x as u32, point.y as u32]);
            wait(&device);
            pick.try_get().unwrap().unwrap()
        };
        assert_eq!(pick_at(-1.0), Some(first_pick));
        assert_eq!(pick_at(1.0), Some(first_pick + 1));
        assert_eq!(pick_at(-0.2), (dashed.len() == 1).then_some(first_pick));
        assert_eq!(pick_at(0.2), None);
    }
}

#[test]
#[ignore = "requires a native wgpu adapter"]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the checked screen coordinates are floored to their pixel"
)]
fn dumbbell_end_cap_keeps_the_waist_clear() {
    use crate::{representation::Ring, scene::ProjectionMode};

    let (adapter, device, queue) = device();
    let mut renderer = Renderer::new(&adapter, &device).unwrap();
    let mut targets = Targets::new(&device, [256, 256]).unwrap();
    let mut camera = Camera {
        projection: ProjectionMode::Orthographic,
        distance: 15.0,
        ..Camera::default()
    };
    camera.set_angles(0.0, 0.0);
    let style = Style::default();
    let ring = |z| Ring {
        center: [0.0, 0.0, z],
        right: [1.0, 0.0, 0.0],
        up: [0.0, 1.0, 0.0],
        radii: [1.0, 1.0],
        helix_profile: -1.0,
        ..Ring::default()
    };
    renderer
        .upload_sweeps(
            &device,
            &queue,
            &[Sweep {
                rings: [ring(-1.0), ring(1.0)],
                colors: [[0.8, 0.3, 0.2]; 2],
                opacity: 1.0,
                id: 7,
                caps: 2,
                fine_profile: false,
                hollow: false,
            }],
        )
        .unwrap();
    renderer
        .prepare_frame(&queue, &targets, &camera, [0.0; 3], &style, None)
        .unwrap();
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    renderer.encode(&device, &mut encoder, &mut targets, &style, None);
    queue.submit([encoder.finish()]);
    let id_at = |x, y| {
        let point = camera.project([x, y, 1.0], [0.0; 3], 256.0, 256.0).unwrap();
        assert!(
            [point.x, point.y]
                .into_iter()
                .all(|n| (0.0..256.0).contains(&n))
        );
        let pick = targets.request_pick(&device, &queue, [point.x as u32, point.y as u32]);
        wait(&device);
        pick.try_get().unwrap().unwrap()
    };
    for (x, y) in [(0.0, 0.2), (-0.8, 0.75), (0.8, 0.75)] {
        assert_eq!(id_at(x, y), Some(6));
    }
    assert_eq!(id_at(0.0, 0.6), None);
}

#[test]
#[ignore = "requires a native wgpu adapter"]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "projected test points are inside the target"
)]
fn hollow_helix_end_caps_cover_both_ends_and_are_pickable() {
    use crate::{representation::Ring, scene::ProjectionMode};

    let (adapter, device, queue) = device();
    eprintln!("{:?}", adapter.get_info());
    let mut renderer = Renderer::new(&adapter, &device).unwrap();
    let mut targets = Targets::new(&device, [256, 256]).unwrap();
    let mut camera = Camera {
        projection: ProjectionMode::Orthographic,
        distance: 15.0,
        ..Camera::default()
    };
    let style = Style::default();
    let ring = |z| Ring {
        center: [0.0, 0.0, z],
        right: [1.0, 0.0, 0.0],
        up: [0.0, 1.0, 0.0],
        radii: [1.5; 2],
        ..Ring::default()
    };
    for (fine_profile, opacity) in [(false, 1.0), (true, 1.0), (true, 0.5)] {
        let sweeps = [(-2.0, 0.0, 7, 1), (0.0, 2.0, 8, 2)].map(|(a, b, id, caps)| Sweep {
            rings: [ring(a), ring(b)],
            colors: [[0.8, 0.3, 0.2]; 2],
            opacity,
            id,
            caps,
            fine_profile,
            hollow: true,
        });
        renderer.upload_sweeps(&device, &queue, &sweeps).unwrap();
        for (angle, z, expected_slot) in [
            (0.0, 2.0, 7),
            (std::f32::consts::PI, -2.0, 6),
            (0.45, 2.0, 7),
        ] {
            camera.set_angles(angle, 0.0);
            renderer
                .prepare_frame(&queue, &targets, &camera, [0.0; 3], &style, None)
                .unwrap();
            let mut encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            renderer.encode_transparent(&device, &mut encoder, &mut targets);
            queue.submit([encoder.finish()]);
            let image = pixels(&device, &queue, targets.color(), targets.size);
            let sample_at = |x, y| {
                let point = camera.project([x, y, z], [0.0; 3], 256.0, 256.0).unwrap();
                assert!(
                    [point.x, point.y]
                        .into_iter()
                        .all(|n| (0.0..256.0).contains(&n))
                );
                let [px, py] = [point.x as u32, point.y as u32];
                let alpha = image[(4 * (py * 256 + px) + 3) as usize];
                let pick = targets.request_pick(&device, &queue, [px, py]);
                wait(&device);
                (alpha, pick.try_get().unwrap().unwrap())
            };
            for (x, y) in [(0.0, 0.0), (0.13, 0.2), (0.0, 1.35)] {
                let (alpha, slot) = sample_at(x, y);
                assert_eq!(
                    slot,
                    Some(expected_slot),
                    "point ({x}, {y}), radial detail {fine_profile}, opacity {opacity}, angle {angle}"
                );
                assert!(alpha >= 126, "cap alpha {alpha}");
                assert_eq!(alpha == 255, opacity >= 1.0, "cap alpha {alpha}");
            }
            assert_eq!(sample_at(0.0, 1.7), (0, None));
        }
    }
}

#[test]
#[ignore = "requires a native wgpu adapter"]
fn putty_taper_changes_pixel_width_and_preserves_residue_picks() {
    use crate::{representation::Backbone, scalar_color::ScalarField};

    let input = concat!(
        "ATOM      1  CA  ALA A   1      -1.900   0.000   0.000  0.90 10.00           C\n",
        "ATOM      2  CA  ALA A   2       1.900   0.000   0.000  0.10 50.00           C\n",
        "END\n",
    );
    let imported = axmol_io::import_text(axmol_io::ImportFormat::Pdb, input).unwrap();
    let structure = &imported.structures()[0];
    let mol = Molecule::from_structure(structure, 0, "putty");
    let mut style = Style {
        sticks: false,
        putty: true,
        ..Style::default()
    };

    let (adapter, device, queue) = device();
    let mut renderer = Renderer::new(&adapter, &device).unwrap();
    let mut targets = Targets::new(&device, [256, 192]).unwrap();
    let mut camera = Camera {
        distance: 8.0,
        ..Camera::default()
    };
    camera.set_angles(0.0, 0.0);
    for attribute in [ScalarField::BFactor, ScalarField::Occupancy] {
        let cartoon = &mut style.representation_styles.cartoon;
        cartoon.putty.attribute = attribute;
        let backbone = Backbone::build_styled_frame(
            structure,
            0,
            &structure.frames()[0],
            &mol,
            None,
            *cartoon,
        )
        .unwrap();
        renderer
            .upload_sweeps(
                &device,
                &queue,
                &render_data::sweeps(&backbone, &mol, &style).unwrap(),
            )
            .unwrap();
        renderer
            .prepare_frame(&queue, &targets, &camera, mol.center, &style, None)
            .unwrap();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        renderer.encode(&device, &mut encoder, &mut targets, &style, None);
        queue.submit([encoder.finish()]);

        let ids = pixels(&device, &queue, &targets.id, targets.size);
        let widths = [3_u32, 4_u32].map(|id| {
            let mut rows = [false; 192];
            for (i, pixel) in ids.as_chunks::<4>().0.iter().enumerate() {
                if *pixel == id.to_le_bytes() {
                    rows[i / 256] = true;
                }
            }
            rows.into_iter().filter(|&covered| covered).count()
        });
        assert!(widths.into_iter().all(|width| width > 0));
        if attribute == ScalarField::BFactor {
            assert!(widths[1] > widths[0], "{widths:?}");
        } else {
            assert!(widths[0] > widths[1], "{widths:?}");
        }
        for expected in [3_u32, 4_u32] {
            let pixel = ids
                .as_chunks::<4>()
                .0
                .iter()
                .position(|&p| p == expected.to_le_bytes())
                .unwrap();
            let pixel = [
                u32::try_from(pixel % 256).unwrap(),
                u32::try_from(pixel / 256).unwrap(),
            ];
            let pick = targets.request_pick(&device, &queue, pixel);
            wait(&device);
            assert_eq!(
                pick.try_get().unwrap().unwrap(),
                Some(expected as usize - 1)
            );
        }
    }
}

#[test]
#[ignore = "requires a native wgpu adapter"]
fn dna_cartoon_base_plates_pick_only_the_displayed_chain() {
    use crate::{representation::Backbone, scene::Representation};

    let imported = axmol_io::import_text(axmol_io::ImportFormat::Pdb, DNA).unwrap();
    let structure = &imported.structures()[0];
    let mut mol = Molecule::from_structure(structure, 0, "1BNA");
    mol.representation_masks[Representation::Cartoon as usize] =
        Some(mol.atoms.iter().map(|atom| atom.chain_id == "A").collect());
    let backbone = Backbone::build(structure, 0, &mol).unwrap();
    let style = Style {
        sticks: false,
        ..Style::default()
    };
    let (adapter, device, queue) = device();
    let mut renderer = Renderer::new(&adapter, &device).unwrap();
    let mut targets = Targets::new(&device, [640, 480]).unwrap();
    let mut camera = Camera::default();
    camera.fit(mol.radius);
    let sweeps = render_data::sweeps(&backbone, &mol, &style).unwrap();
    assert_eq!(sweeps.len(), 11 * 8 + 12 * 2);
    let plates: Vec<_> = sweeps
        .into_iter()
        .filter(|sweep| sweep.rings[0].radii[0] > 0.5)
        .collect();
    assert_eq!(plates.len(), 12);
    renderer.upload_sweeps(&device, &queue, &plates).unwrap();
    renderer
        .prepare_frame(&queue, &targets, &camera, mol.center, &style, None)
        .unwrap();
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    renderer.encode(&device, &mut encoder, &mut targets, &style, None);
    queue.submit([encoder.finish()]);
    let ids = pixels(&device, &queue, &targets.id, targets.size);
    let mut visible = std::collections::BTreeSet::new();
    let mut sample = None;
    for (pixel, &bytes) in ids.as_chunks::<4>().0.iter().enumerate() {
        let id = u32::from_le_bytes(bytes) as usize;
        if id == 0 {
            continue;
        }
        let residue = id - mol.atoms.len() - 1;
        let slot = backbone.anchors[residue].unwrap();
        assert_eq!(mol.atoms[slot].chain_id, "A");
        visible.insert(residue);
        sample.get_or_insert((pixel, id - 1));
    }
    assert!(visible.len() >= 8, "{visible:?}");
    let (pixel, id) = sample.unwrap();
    let pick = targets.request_pick(
        &device,
        &queue,
        [
            u32::try_from(pixel % 640).unwrap(),
            u32::try_from(pixel / 640).unwrap(),
        ],
    );
    wait(&device);
    assert_eq!(pick.try_get().unwrap().unwrap(), Some(id));
}

#[test]
#[ignore = "requires a native wgpu adapter with float blending"]
fn transparent_molecular_geometry_exports_alpha_and_preserves_pick_ids() {
    use crate::representation::Ring;

    let (adapter, device, queue) = device();
    let mut renderer = Renderer::new(&adapter, &device).unwrap();
    assert!(renderer.supports_transparency());
    let mut targets = Targets::new(&device, [192, 160]).unwrap();
    let mut camera = Camera {
        distance: 10.0,
        projection: crate::scene::ProjectionMode::Orthographic,
        ..Camera::default()
    };
    camera.set_angles(0.0, 0.0);
    let style = Style {
        ambient: 1.0,
        direct: 0.0,
        specular: 0.0,
        ..Style::default()
    };
    let ring = |x| Ring {
        center: [x, 0.0, 0.0],
        right: [0.0, 1.0, 0.0],
        up: [0.0, 0.0, 1.0],
        radii: [0.7, 0.2],
        rectangularity: 1.0,
        ..Ring::default()
    };
    let size = targets.size;
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    for (slot, rgba) in [
        (0, [127, 0, 0, 127]),
        (1, [0, 127, 0, 127]),
        (2, [0, 0, 127, 127]),
    ] {
        let material = Material {
            color: std::array::from_fn(|axis| f32::from(u8::from(axis == slot))),
            opacity: 0.5,
            slot,
        };
        let primitives: Vec<_> = match slot {
            0 => vec![Primitive::Sphere {
                center: [0.0; 3],
                radius: 0.6,
                material,
            }],
            1 => vec![Primitive::Cylinder {
                ends: [[-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
                radius: 0.6,
                materials: [material; 2],
            }],
            _ => Vec::new(),
        };
        let sweep = Sweep {
            rings: [ring(-1.0), ring(1.0)],
            colors: [material.color; 2],
            opacity: material.opacity,
            id: 3,
            caps: 3,
            fine_profile: false,
            hollow: false,
        };
        renderer.upload(&device, &queue, &primitives).unwrap();
        let sweeps = if slot == 2 {
            std::slice::from_ref(&sweep)
        } else {
            &[]
        };
        renderer.upload_sweeps(&device, &queue, sweeps).unwrap();
        renderer
            .prepare_frame(&queue, &targets, &camera, [0.0; 3], &style, None)
            .unwrap();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        renderer.encode_transparent(&device, &mut encoder, &mut targets);
        queue.submit([encoder.finish()]);
        let pick = targets.request_pick(&device, &queue, [96, 80]);
        wait(&device);
        assert_eq!(pick.try_get().unwrap().unwrap(), Some(slot));
        let image = pixels(&device, &queue, targets.color(), size);
        let offset = 4 * (80 * 192 + 96);
        assert!(
            image[offset..offset + 4]
                .iter()
                .zip(rgba)
                .all(|(&value, expected)| value.abs_diff(expected) <= 2),
            "slot {slot}, pixel {:?}",
            &image[offset..offset + 4]
        );
    }
    assert!(pollster::block_on(scope.pop()).is_none());
}
