use super::*;
use crate::{gpu, raster, render_data::Primitive, viewport};
use axmol_io::session::{StructureIds, StructureSnapshot, restore_records};
use axmol_io::{ImportFormat, import_text};
use eframe::wgpu;
use std::sync::{Arc, atomic::AtomicUsize};

const LEFT: &str =
    "HETATM    7  C1  LIG A   1      -3.000   0.000   0.000  1.00  0.00           C\nEND\n";
const RIGHT: &str =
    "HETATM    7  O1  LIG A   1       3.000   0.000   0.000  1.00  0.00           O\nEND\n";
const SIZE: [u32; 2] = [256, 192];
const ALTLOCS: &str = concat!(
    "ATOM      1  CA AALA A   1       0.000   0.000   0.000  0.50  0.00           C\n",
    "ATOM      2  CA BALA A   1       1.400   0.000   0.000  0.50  0.00           C\n",
    "ATOM      3  CB AALA A   1       0.000   1.400   0.000  0.50  0.00           C\n",
    "ATOM      4  CB BALA A   1       1.400   1.400   0.000  0.50  0.00           C\n",
    "ATOM      5  N   ALA A   1       0.700  -1.200   0.000  1.00  0.00           N\n",
);

#[test]
fn desktop_infers_bonds_within_compatible_alternates_and_keeps_explicit_bonds() {
    for connection_record in ["", "CONECT    1    2\n"] {
        let mut app = app();
        let pdb = format!("{ALTLOCS}{connection_record}END\n");
        let result = import_text(ImportFormat::Pdb, &pdb).unwrap();
        let topology = result.structures()[0].shared_topology();
        app.load_result(result, "altlocs.pdb".into()).unwrap();
        assert!(Arc::ptr_eq(
            &topology,
            &app.document.objects()[0].shared_topology()
        ));

        let mut pairs: Vec<_> = app
            .mol
            .as_ref()
            .unwrap()
            .bonds
            .iter()
            .map(|bond| (bond.a.min(bond.b), bond.a.max(bond.b)))
            .collect();
        pairs.sort_unstable();
        let mut expected = vec![(0, 2), (0, 4), (1, 3), (1, 4)];
        if !connection_record.is_empty() {
            expected.insert(0, (0, 1));
        }
        assert_eq!(pairs, expected);
    }
}

fn app() -> AxmolApp {
    AxmolApp::new(None, Vec::new(), None, Arc::new(AtomicUsize::new(0)))
}

fn two_objects() -> AxmolApp {
    let mut app = app();
    app.load_text(LEFT, ImportFormat::Pdb, "fixture.pdb");
    app.style.spheres = true;
    app.append_result(
        import_text(ImportFormat::Pdb, RIGHT).unwrap(),
        "fixture.pdb".into(),
    )
    .unwrap();
    app.style.spheres = true;
    app.cam.set_angles(0.0, 0.0);
    app
}

fn frame<'a>(app: &'a AxmolApp, additional: &'a [RenderObject<'a>]) -> viewport::Frame<'a> {
    viewport::Frame {
        molecule: app.mol.as_ref().unwrap(),
        camera: &app.cam,
        style: &app.style,
        size: SIZE,
        overlay: None,
        backbone: None,
        volume: None,
        additional,
    }
}

#[test]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "known points lie inside the test viewport"
)]
fn wireframe_picks_distinguish_objects_with_matching_atom_serials() {
    let mut app = app();
    let left = concat!(
        "HETATM    7  C1  LIG A   1      -3.000  -1.000   0.000  1.00  0.00           C\n",
        "HETATM    8  O1  LIG A   1      -3.000   1.000   0.000  1.00  0.00           O\n",
        "CONECT    7    8\nEND\n",
    );
    let right = left.replace("-3.000", " 3.000");
    app.load_text(left, ImportFormat::Pdb, "left.pdb");
    app.run_command("hide everything");
    app.run_command("show lines");
    app.append_result(
        import_text(ImportFormat::Pdb, &right).unwrap(),
        "right.pdb".into(),
    )
    .unwrap();
    app.run_command("hide everything");
    app.run_command("show lines");
    app.cam.set_angles(0.0, 0.0);

    for focus in ["2", "1"] {
        app.focus_object(Some(focus)).unwrap();
        let additional = [app.other_objects[0].render_object()];
        let frame = frame(&app, &additional);
        let cpu = raster::render_primitives(
            frame.molecule.center,
            frame.camera,
            frame.style,
            frame.size,
            frame.geometry().unwrap().0,
        );
        let labels = [-3.0, 3.0].map(|x| {
            let point = frame
                .camera
                .project([x, 0.3, 0.0], frame.molecule.center, 256.0, 192.0)
                .unwrap();
            let id = cpu.pick_id[point.y.round() as usize * cpu.width + point.x.round() as usize];
            app.describe_bond_pick(usize::try_from(id).unwrap())
                .unwrap()
        });
        assert!(labels[0].contains("object 1, instance 1"));
        assert!(labels[1].contains("object 2, instance 2"));
        for label in labels {
            assert!(
                label.contains("unknown order, file")
                    && label.contains("C1")
                    && label.contains("O1"),
                "{label}"
            );
        }
    }
}

#[test]
fn cpu_picks_keep_their_object_and_instance_when_focus_changes() {
    let mut app = two_objects();
    let picks = |app: &AxmolApp| {
        let additional = [app.other_objects[0].render_object()];
        let frame = frame(app, &additional);
        let cpu = raster::render_primitives(
            frame.molecule.center,
            frame.camera,
            frame.style,
            frame.size,
            frame.geometry().unwrap().0,
        );
        [80, 176].map(|x| {
            let id = usize::try_from(cpu.pick_id[96 * 256 + x]).unwrap();
            app.resolve_pick(id).unwrap().identity
        })
    };
    let [left, right] = picks(&app);
    assert_eq!(left.atom().get(), right.atom().get());
    assert_ne!(left.atom(), right.atom());
    assert_ne!(left.object(), right.object());
    assert_ne!(left.instance(), right.instance());
    let inactive = viewport::Pick {
        pixel: [80, 96],
        result: Ok(Some(1)),
        surface: None,
    };
    app.on_pick(inactive, 256.0, 192.0);
    assert!(app.measure.a.is_none());
    assert!(app.log.last().unwrap().contains("object 1, instance 1"));
    app.focus_object(Some("1")).unwrap();
    assert_eq!(picks(&app), [left, right]);
    assert!(app.style.spheres);
}

#[test]
fn reordered_model_updates_document_and_keeps_missing_atom_unpickable() {
    let mut app = app();
    let pdb = concat!(
        "MODEL        1\n",
        "ATOM      7  N   ALA A   1      -3.000   0.000   0.000  1.00  0.00           N\n",
        "ATOM      8  CA  ALA A   1       0.000   0.000   0.000  1.00  0.00           C\n",
        "ATOM      9  C   ALA A   1       3.000   0.000   0.000  1.00  0.00           C\n",
        "ENDMDL\n",
        "MODEL        2\n",
        "ATOM      8  CA  ALA A   1       4.000   0.000   0.000  1.00  0.00           C\n",
        "ATOM      7  N   ALA A   1      -4.000   0.000   0.000  1.00  0.00           N\n",
        "ATOM      9  C   ALA A   1       2.000   0.000   0.000  1.00  0.00           C\n",
        "ENDMDL\nEND\n",
    );
    let imported = import_text(ImportFormat::Pdb, pdb).unwrap();
    let structure = &imported.structures()[0];
    assert_eq!(structure.frames().len(), 2);
    let ids = StructureIds::new(0, structure);
    let mut snapshot =
        serde_json::to_value(StructureSnapshot::capture(structure, &ids).unwrap()).unwrap();
    assert_eq!(snapshot["frames"][1]["positions_angstrom"][1][0], 4.0);
    snapshot["frames"][1]["positions_angstrom"][2] = serde_json::Value::Null;
    let (result, _) = restore_records(vec![serde_json::from_value(snapshot).unwrap()]).unwrap();
    app.load_result(result, "models.pdb".into()).unwrap();
    app.style.sticks = false;
    app.style.spheres = true;
    let before = app.resolve_pick(1).unwrap().identity;
    let revision = app.document.scene_revision();
    app.activate_record(0, 1).unwrap();
    assert_ne!(app.document.scene_revision(), revision);
    assert_eq!(app.resolve_pick(1).unwrap().identity, before);
    assert!(app.resolve_pick(2).is_none());
    let object = &app.document.objects()[0];
    let index = object.topology().atom_index(before.atom()).unwrap();
    assert_eq!(object.frame().position(index), Some([4.0, 0.0, 0.0]));
    let spheres = frame(&app, &[]).geometry().unwrap().0;
    assert_eq!(spheres.len(), 2);
    assert!(spheres.iter().any(|primitive| {
        matches!(primitive, Primitive::Sphere { center, material, .. }
            if center[0].to_bits() == 4.0f32.to_bits() && material.slot == 1)
    }));
    app.activate_record(0, 0).unwrap();
    assert_eq!(app.resolve_pick(1).unwrap().identity, before);
    assert!(app.resolve_pick(2).is_some());
}

#[test]
#[ignore = "requires a native wgpu adapter"]
fn metal_pick_readback_resolves_both_objects_with_serial_seven() {
    let app = two_objects();
    let additional = [app.other_objects[0].render_object()];
    let frame = frame(&app, &additional);
    let (primitives, sweeps) = frame.geometry().unwrap();
    let (adapter, device, queue) = gpu::tests::device();
    let mut renderer = gpu::Renderer::new(&adapter, &device).unwrap();
    let mut targets = gpu::Targets::new(&device, SIZE).unwrap();
    renderer.upload(&device, &queue, &primitives).unwrap();
    renderer.upload_sweeps(&device, &queue, &sweeps).unwrap();
    renderer
        .prepare_frame(
            &queue,
            &targets,
            frame.camera,
            frame.molecule.center,
            frame.style,
            None,
        )
        .unwrap();
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    renderer.encode(&device, &mut encoder, &mut targets, frame.style, None);
    queue.submit([encoder.finish()]);
    let picks = [[80, 96], [176, 96]].map(|pixel| targets.request_pick(&device, &queue, pixel));
    gpu::tests::wait(&device);
    let [left, right] = picks.map(|pick| {
        let id = pick.try_get().unwrap().unwrap().unwrap();
        app.resolve_pick(id).unwrap()
    });
    assert!(left.label.contains("C1"));
    assert!(right.label.contains("O1"));
    assert_eq!(left.identity.atom().get(), right.identity.atom().get());
    assert_ne!(left.identity.atom(), right.identity.atom());
    assert_ne!(left.identity.object(), right.identity.object());
    assert_ne!(left.identity.instance(), right.identity.instance());
}
