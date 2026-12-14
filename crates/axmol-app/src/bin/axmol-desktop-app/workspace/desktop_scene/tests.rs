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

#[test]
fn surface_separate_resolves_object_lists_before_editing_and_undoes_together() {
    let mut app = two_objects();
    app.run_command("scene rename 1 \"Protein, left\"");
    app.run_command("scene group Pair");
    app.run_command("scene move 2 3");
    app.append_result(
        import_text(ImportFormat::Pdb, RIGHT).unwrap(),
        "unrelated.pdb".into(),
    )
    .unwrap();
    let shown = |app: &AxmolApp| {
        let mut sources: Vec<_> = app
            .displayed_objects()
            .filter_map(|(file, view)| view.style.surface.then_some(file.node))
            .collect();
        sources.sort_unstable();
        sources
    };
    app.run_command("surface separate, #1, #999");
    assert!(shown(&app).is_empty());
    assert!(app.log.last().unwrap().contains("999"));

    app.run_command("surface separate, \"Protein, left\", Pair, #2");
    assert_eq!(shown(&app), [1, 2]);
    app.run_command("undo");
    assert!(shown(&app).is_empty());
    app.run_command("redo");
    assert_eq!(shown(&app), [1, 2]);
    app.run_command("surface separate");
    assert_eq!(shown(&app), [1, 2, 4]);
}

#[test]
fn selection_surfaces_share_current_coordinates_but_keep_separate_members_and_visibility() {
    use crate::render_data::Geometry;

    let mut app = app();
    app.load_text(
        concat!(
            "MODEL        1\n",
            "HETATM    1  C1  LIG A   1       0.000   0.000   0.000  1.00  0.00           C\n",
            "HETATM    2  C2  LIG B   1       1.400   0.000   0.000  1.00  0.00           C\n",
            "ENDMDL\nMODEL        2\n",
            "HETATM    1  C1  LIG A   1      -1.000   0.000   0.000  1.00  0.00           C\n",
            "HETATM    2  C2  LIG B   1       1.400   0.000   0.000  1.00  0.00           C\n",
            "ENDMDL\nEND\n",
        ),
        ImportFormat::Pdb,
        "source.pdb",
    );
    for command in [
        "select cha, chain A",
        "select chb, chain B",
        "show surface, \"cha\"",
        "show surface, chb",
        "show surface, #1",
        "frame 2",
    ] {
        app.run_command(command);
    }
    let layers = app.visible_selection_surfaces();
    let geometry = Geometry(
        app.visible_objects()
            .map(|(_, view)| view)
            .collect::<Vec<_>>()
            .into_iter(),
    );
    let views: Vec<_> = geometry.surfaces(&layers).collect();
    assert_eq!(views.len(), 3);
    assert!(
        views
            .iter()
            .all(|view| view.pick_base == 0 && view.input.is_enabled())
    );
    let contributors: Vec<_> = views
        .iter()
        .map(|view| {
            let crate::surface::SurfaceGeometry::Mesh(Some(mesh)) =
                crate::surface::SurfaceGeometry::prepare_scoped(
                    view.input,
                    None,
                    &crate::jobs::Cancellation::default(),
                )
                .unwrap()
            else {
                panic!("missing surface mesh input")
            };
            mesh.atoms
                .iter()
                .map(|atom| (atom.atom_slot, atom.center[0].to_bits()))
                .collect::<Vec<_>>()
        })
        .collect();
    let left = (0, (-1.0_f32).to_bits());
    let right = (1, 1.4_f32.to_bits());
    assert_eq!(contributors, [vec![left, right], vec![left], vec![right]]);

    app.run_command("hide surface, cha");
    assert!(app.style.surface);
    assert_eq!(app.visible_selection_surfaces().len(), 1);
    app.run_command("undo");
    assert_eq!(app.visible_selection_surfaces().len(), 2);
    app.run_command("redo");
    assert_eq!(app.visible_selection_surfaces().len(), 1);
    app.run_command("hide surface, all");
    assert!(app.visible_selection_surfaces().is_empty());
    app.run_command("undo");
    app.run_command("delete cha");
    assert!(!app.saved_selection.surfaces.contains_key("cha"));
    app.run_command("undo");

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("selection-surface.axmol");
    app.session_command(crate::session::SessionCommand::Save(&path))
        .unwrap();
    let restored = AxmolApp::prepare_session(&path, &crate::jobs::Cancellation::default()).unwrap();
    app.commit_session(restored);
    assert!(!app.saved_selection.surfaces["cha"].shown);
    assert!(app.saved_selection.surfaces["chb"].shown);
    assert_eq!(app.visible_selection_surfaces().len(), 1);
    assert!(app.style.surface);
    assert_eq!(app.loaded.as_ref().unwrap().active, Some((0, 1)));
}

#[test]
fn create_copies_a_saved_selection_from_the_current_frame_and_restores_its_own_surface() {
    let pdb = concat!(
        "MODEL        1\n",
        "HETATM    1  C1  LIG A   1      -3.000   0.000   0.000  1.00 11.00           C\n",
        "HETATM    2  O2  LIG A   1      -1.600   0.000   0.000  1.00 12.00           O\n",
        "HETATM    3  C3  LIG B   1       3.000   0.000   0.000  1.00 13.00           C\n",
        "ENDMDL\nMODEL        2\n",
        "HETATM    1  C1  LIG A   1      -2.500   0.000   0.000  1.00 21.00           C\n",
        "HETATM    2  O2  LIG A   1      -1.100   0.000   0.000  1.00 22.00           O\n",
        "HETATM    3  C3  LIG B   1       3.000   0.000   0.000  1.00 23.00           C\n",
        "ENDMDL\nCONECT    1    2\nEND\n",
    );
    let mut app = app();
    app.load_text(pdb, ImportFormat::Pdb, "complex");
    app.run_command("frame 2");
    app.run_command("select fragment, chain A");
    app.run_command("show surface, complex");
    app.run_command("create part_a, fragment");
    let part = app.loaded.as_ref().unwrap();
    let identity = part.identity().unwrap();
    assert_eq!(part.name, "part_a");
    assert_eq!(part.active, Some((0, 0)));
    let snapshot = &part.result.structures()[0];
    assert_eq!(snapshot.frame_count(), 1);
    assert_eq!(snapshot.topology().atom_count(), 2);
    assert_eq!(snapshot.topology().bonds().len(), 1);
    let first = snapshot
        .topology()
        .atom_index(snapshot.topology().atoms()[0].key())
        .unwrap();
    assert_eq!(snapshot.frames()[0].position(first), Some([-2.5, 0.0, 0.0]));
    assert_eq!(snapshot.frames()[0].b_factor(first), Some(21.0));
    assert_eq!(app.other_objects[0].file.active, Some((0, 1)));
    assert_eq!(
        app.named_selection_masks("fragment").unwrap(),
        [(1, vec![true, true, false])]
    );
    assert!(app.other_objects[0].style.surface);
    assert!(!app.style.surface);
    app.run_command("undo");
    assert_eq!(app.loaded.as_ref().unwrap().name, "complex");
    assert!(app.other_objects.is_empty());
    app.run_command("redo");
    assert_eq!(app.loaded.as_ref().unwrap().identity(), Some(identity));
    app.run_command("create part_a, fragment");
    assert!(app.log.last().unwrap().contains("already in use"));
    app.run_command("create mixed, all");
    assert!(app.log.last().unwrap().contains("one object"));
    assert_eq!(app.document.objects().len(), 2);

    app.run_command("as surface, part_a");
    app.run_command("set surface_color, red, part_a");
    app.run_command("hide surface, complex");
    assert!(app.style.surface);
    assert!(!app.other_objects[0].style.surface);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("separate.axmol");
    app.session_command(crate::session::SessionCommand::Save(&path))
        .unwrap();
    let restored = AxmolApp::prepare_session(&path, &crate::jobs::Cancellation::default()).unwrap();
    app.commit_session(restored);
    assert_eq!(app.loaded.as_ref().unwrap().name, "part_a");
    assert_eq!(app.active_structure().unwrap().topology().atom_count(), 2);
    assert!(app.style.surface);
    assert_eq!(
        app.style.surface_color.map(|color| color.map(f32::to_bits)),
        Some([1.0_f32.to_bits(), 0, 0])
    );
    assert!(!app.other_objects[0].style.surface);
    assert_eq!(
        app.named_selection_masks("fragment").unwrap(),
        [(1, vec![true, true, false])]
    );
}

#[test]
fn named_and_parenthesized_queries_use_scene_coordinates_and_freeze_membership() {
    let left = "ATOM      1  CA  GLY A 142       0.000   0.000   0.000  1.00  0.00           C\n";
    let right = concat!(
        "MODEL        1\n",
        "ATOM      1  CA  HIS A  12       5.000   0.000   0.000  1.00  0.00           C\n",
        "ATOM      2  CB  HIS A  12       6.000   0.000   0.000  1.00  0.00           C\n",
        "ENDMDL\nMODEL        2\n",
        "ATOM      1  CA  HIS A  12       7.000   0.000   0.000  1.00  0.00           C\n",
        "ATOM      2  CB  HIS A  12       8.000   0.000   0.000  1.00  0.00           C\n",
        "ENDMDL\n",
    );
    let mut app = app();
    app.load_text(left, ImportFormat::Pdb, "left.pdb");
    app.append_result(
        import_text(ImportFormat::Pdb, right).unwrap(),
        "right.pdb".into(),
    )
    .unwrap();
    app.run_command("select name CB");
    let selected = app.selected_atoms();
    app.run_command("select chA, chain A");
    assert_eq!(app.saved_selection.saved["cha"].len(), 3);
    assert_eq!(app.selected_atoms(), selected);
    app.run_command("scene rename 1 \"left  unit\"");
    app.run_command("select left_only, object \"left  unit\"");
    assert_eq!(
        app.named_selection_masks("left_only").unwrap(),
        [(1, vec![true])]
    );
    app.run_command("select near142, resi 142 around 5");
    assert_eq!(
        app.named_selection_masks("near142").unwrap(),
        [(2, vec![true, false])]
    );
    app.run_command("select shell, byres (near142)");
    assert_eq!(
        app.named_selection_masks("shell").unwrap(),
        [(2, vec![true, true])]
    );
    app.run_command("select (all within 5 of resi 142)");
    assert_eq!(app.selection_count(), 2);
    assert_eq!(app.other_objects[0].molecule.selected, [true]);
    assert_eq!(app.mol.as_ref().unwrap().selected, [true, false]);
    app.run_command("select (resn HIS)");
    assert_eq!(app.other_objects[0].molecule.selected, [false]);
    assert_eq!(app.mol.as_ref().unwrap().selected, [true, true]);

    app.run_command("frame 2");
    app.run_command("select near142, resi 142 around 5");
    assert!(
        app.log
            .last()
            .unwrap()
            .contains("selection matches no atoms")
    );
    app.run_command("select near142");
    assert_eq!(app.mol.as_ref().unwrap().selected, [true, false]);
    assert_eq!(app.selection_count(), 1);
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

#[test]
fn camera_commands_fit_visible_scene_targets_and_preserve_focus() {
    let mut app = two_objects();
    let active = app.loaded.as_ref().unwrap().node;
    let left = app.other_objects[0].file.node;
    let original_axes = app.cam.axes;
    app.run_command("zoom ALL");
    let all_distance = app.cam.distance;
    let all_x = app.cam.target.unwrap()[0];
    assert!(all_x.abs() < 1.0);
    app.run_command("pan 20 40");
    app.run_command("zoom");
    assert_eq!(app.cam.pan.map(f32::to_bits), [0; 2]);
    assert_eq!(app.cam.distance.to_bits(), all_distance.to_bits());

    app.run_command("zoom active");
    assert_eq!(app.cam.target, Some([3.0, 0.0, 0.0]));
    assert!(app.cam.distance < all_distance);
    app.run_command("zoom fixture.pdb");
    assert!(app.log.last().unwrap().contains("ambiguous scene name"));
    assert_eq!(app.cam.target, Some([3.0, 0.0, 0.0]));

    app.run_command(&format!("zoom #{left}"));
    assert_eq!(app.cam.target, Some([-3.0, 0.0, 0.0]));
    let group = app.object_tree.add("Left side", true).unwrap();
    app.object_tree.move_into(left, Some(group)).unwrap();
    app.run_command("zoom \"Left side\"");
    assert_eq!(app.cam.target, Some([-3.0, 0.0, 0.0]));
    app.run_command(&format!("scene hide {group}"));
    app.run_command("scene fit");
    assert_eq!(app.cam.target, Some([3.0, 0.0, 0.0]));

    app.run_command(&format!("scene show {group}"));
    app.run_command("select sele, elem C");
    app.run_command("zoom (sele)");
    assert_eq!(app.cam.target, Some([-3.0, 0.0, 0.0]));
    app.other_objects[0].molecule.visible[0] = false;
    app.run_command("orient sele");
    assert!(
        app.log
            .last()
            .unwrap()
            .contains("no visible atom coordinates")
    );
    assert_eq!(app.cam.target, Some([-3.0, 0.0, 0.0]));

    app.run_command("zoom 2");
    assert_eq!(app.cam.zoom.to_bits(), 2.0_f32.to_bits());
    assert_eq!(app.cam.axes, original_axes);
    assert_eq!(app.loaded.as_ref().unwrap().node, active);
}

#[test]
fn named_selection_camera_targets_saved_members_and_rejects_hidden_members() {
    let mut app = two_objects();
    app.run_command("select pocket, elem C");
    app.run_command("select (elem O)");
    let selected = app.selected_atoms();
    for command in ["zoom pocket", "orient pocket", "center pocket"] {
        app.run_command(command);
        assert_eq!(app.log.last().unwrap(), &format!("> {command}"));
        assert_eq!(app.cam.target, Some([-3.0, 0.0, 0.0]));
        assert_eq!(app.selected_atoms(), selected);
    }
    app.run_command("select pair, all");
    assert_eq!(
        app.camera_target_atoms(SceneTarget::Name("pair"))
            .unwrap()
            .len(),
        2
    );
    app.run_command("scene hide 1");
    assert_eq!(
        app.camera_target_atoms(SceneTarget::Name("pair"))
            .unwrap()
            .len(),
        1
    );
    assert!(
        app.camera_target_atoms(SceneTarget::Name("pocket"))
            .unwrap()
            .is_empty()
    );
    let target = app.cam.target;
    app.run_command("zoom pocket");
    assert!(
        app.log
            .last()
            .unwrap()
            .contains("no visible atom coordinates")
    );
    assert_eq!(app.cam.target, target);
    assert_eq!(app.selected_atoms(), selected);
}

#[test]
fn center_command_moves_the_camera_target_without_changing_zoom_or_orientation() {
    let mut app = two_objects();
    app.cam.set_angles(0.35, -0.2);
    app.cam.zoom = 1.75;
    app.cam.pan = [32.0, -18.0];
    app.cam.target = Some([3.0, 0.0, 0.0]);
    let left = app.other_objects[0].file.node;
    let axes = app.cam.axes;
    let distance = app.cam.distance;
    let zoom = app.cam.zoom;

    app.run_command(&format!("center #{left}"));

    assert_eq!(app.cam.target, Some([-3.0, 0.0, 0.0]));
    assert_eq!(app.cam.pan.map(f32::to_bits), [0; 2]);
    assert_eq!(app.cam.axes, axes);
    assert_eq!(app.cam.distance.to_bits(), distance.to_bits());
    assert_eq!(app.cam.zoom.to_bits(), zoom.to_bits());
    assert!(
        app.log
            .last()
            .unwrap()
            .contains(&format!("> center #{left}"))
    );

    app.run_command("centre all");
    assert!(app.cam.target.unwrap()[0].abs() < 1.0);
    assert_eq!(app.cam.axes, axes);
    assert_eq!(app.cam.distance.to_bits(), distance.to_bits());
    assert_eq!(app.cam.zoom.to_bits(), zoom.to_bits());
}

fn frame<'a>(app: &'a AxmolApp, additional: &'a [RenderObject<'a>]) -> viewport::Frame<'a> {
    viewport::Frame {
        active_node: app.loaded.as_ref().unwrap().node,
        active_visible: true,
        active_has_multiple_frames: app
            .active_structure()
            .is_some_and(|structure| structure.frame_count() > 1),
        molecule: app.mol.as_ref().unwrap(),
        camera: &app.cam,
        style: &app.style,
        size: SIZE,
        overlay: None,
        backbone: None,
        volume: None,
        additional,
        surface_layers: &app.selection_surfaces,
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
            let (slot, label) = app
                .resolve_bond_pick(
                    usize::try_from(id).unwrap(),
                    [point.x, point.y],
                    [256.0, 192.0],
                )
                .unwrap();
            assert!(app.resolve_pick(slot).unwrap().label.ends_with("O1"));
            label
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
fn sele_picks_and_commands_share_a_scene_selection() {
    let mut app = two_objects();
    let left = concat!(
        "HETATM    7  C1  LIG A   1      -3.000   0.000   0.000  1.00  0.00           C\n",
        "HETATM    8  N1  LIG A   1      -2.000   0.000   0.000  1.00  0.00           N\n",
        "HETATM    9  O2  LIG B   1      -1.000   0.000   0.000  1.00  0.00           O\nEND\n",
    );
    app.load_text(left, ImportFormat::Pdb, "left.pdb");
    app.append_result(
        import_text(ImportFormat::Pdb, RIGHT).unwrap(),
        "right.pdb".into(),
    )
    .unwrap();
    let pick = |app: &mut AxmolApp, result| {
        app.on_pick(
            viewport::Pick {
                pixel: [0, 0],
                result,
                surface: None,
            },
            256.0,
            192.0,
        );
    };
    pick(&mut app, Ok(Some(1)));
    assert_eq!(app.other_objects[0].molecule.selected, [true, true, false]);
    assert_eq!(app.selection_count(), 2);
    let node = app.other_objects[0].file.node;
    let command = format!("> sele toggle {node} 0");
    assert_eq!(app.log.iter().filter(|line| **line == command).count(), 1);
    app.run_command(&command);
    assert_eq!(app.selection_count(), 0);
    app.run_command(&command);
    assert_eq!(app.selection_count(), 2);
    pick(&mut app, Ok(Some(0)));
    assert_eq!(app.selection_count(), 3);
    app.run_command("sele mode atom");
    pick(&mut app, Ok(Some(2)));
    assert_eq!(app.other_objects[0].molecule.selected, [true, false, false]);
    pick(&mut app, Err("test readback error".into()));
    assert_eq!(app.selection_count(), 2);
    pick(&mut app, Ok(None));
    assert_eq!(app.selection_count(), 0);

    app.run_command("select sele, chain A");
    assert_eq!(app.selection_count(), 3);
    app.run_command("select sele, sele and not name N1");
    assert_eq!(app.selection_count(), 2);
    app.run_command("select sele, (");
    assert_eq!(app.selection_count(), 2);
    app.run_command("sele highlight hide");
    assert!(!app.other_objects[0].molecule.highlighted(0));
    assert_eq!(app.selection_count(), 2);
    app.run_command("show lines, sele");
    assert_eq!(
        app.other_objects[0].molecule.representation_masks[crate::Representation::Lines as usize]
            .as_deref(),
        Some(&[true, false, false][..])
    );
    app.run_command("color magenta, sele");
    let magenta = crate::named_color("magenta").unwrap();
    assert_eq!(app.mol.as_ref().unwrap().color, [magenta]);
    assert_eq!(
        app.other_objects[0].molecule.color[0].map(f32::to_bits),
        magenta.map(f32::to_bits)
    );
    assert_ne!(
        app.other_objects[0].molecule.color[1].map(f32::to_bits),
        magenta.map(f32::to_bits)
    );
    app.run_command("scene undo");
    assert_ne!(app.mol.as_ref().unwrap().color, [magenta]);
    app.run_command("scene focus 1");
    assert_eq!(app.mol.as_ref().unwrap().selected, [true, false, false]);

    app.run_command("measure pick picked distance");
    pick(&mut app, Ok(Some(0)));
    pick(&mut app, Ok(Some(1)));
    assert!(app.named_measurements.contains_key("picked"));
    assert_eq!(app.selection_count(), 2);

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("selected.axmol");
    app.run_command(&format!("save_session \"{}\"", path.display()));
    app.run_command("unselect");
    assert_eq!(app.selection_count(), 0);
    app.run_command(&format!("open_session \"{}\"", path.display()));
    app.wait_for_imports();
    assert_eq!(app.selection_count(), 2);
    assert_eq!(app.mol.as_ref().unwrap().selected, [true, false, false]);
    assert_eq!(app.other_objects[0].molecule.selected, [true]);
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
fn selection_surface_render_picks_original_sources_and_exports_without_a_window() {
    use egui::{Pos2, Rect, pos2};

    let mut app = two_objects();
    app.run_command("hide everything, all");
    app.run_command("select left, elem C");
    app.run_command("select right, elem O");
    app.run_command("show surface, \"left\"");
    app.run_command("show surface, right");
    let (mut view, device) = gpu_viewport();
    let layout = viewport::Layout::new(Rect::from_min_max(Pos2::ZERO, pos2(256.0, 192.0)), 1.0);
    view.set_layout(layout);
    let ctx = egui::Context::default();
    for (focus, hide_right) in [("2", false), ("1", false), ("1", true)] {
        app.focus_object(Some(focus)).unwrap();
        if hide_right {
            app.run_command("hide surface, right");
        }
        app.selection_surfaces = app.visible_selection_surfaces();
        let additional = [app.other_objects[0].render_object()];
        let frame = frame(&app, &additional);
        draw_finished_surfaces(&mut view, &ctx, &device, &frame);
        for pixel in [pos2(80.0, 96.0), pos2(176.0, 96.0)] {
            assert!(view.click(layout, pixel).is_none());
        }
        gpu::offscreen::wait(&device, None).unwrap();
        let hits = [(); 2].map(|()| view.poll_pick(&ctx).unwrap());
        let sources = hits.map(|hit| {
            let slot = hit.result.unwrap()?;
            assert!(hit.surface.is_some());
            Some(app.resolve_pick(slot).unwrap().node)
        });
        assert_eq!(sources, [Some(1), (!hide_right).then_some(2)]);
    }

    app.run_command("zoom all");
    let directory = tempfile::tempdir().unwrap();
    let png = directory.path().join("surface.png");
    let session = directory.path().join("surface.axmol");
    let capture_png = |app: &mut AxmolApp| {
        app.run_command(&format!(
            "ax export png \"{}\" --width {} --height {}",
            png.display(),
            SIZE[0],
            SIZE[1]
        ));
        assert!(app.log.last().unwrap().starts_with("wrote "));
        std::fs::read(&png).unwrap()
    };
    let left_only = capture_png(&mut app);
    app.run_command("show surface, right");
    let both = capture_png(&mut app);
    assert_ne!(left_only, both);
    app.session_command(crate::session::SessionCommand::Save(&session))
        .unwrap();
    let restored =
        AxmolApp::prepare_session(&session, &crate::jobs::Cancellation::default()).unwrap();
    app.commit_session(restored);
    assert_eq!(capture_png(&mut app), both);
}

#[test]
#[ignore = "requires a native wgpu adapter"]
fn metal_pick_readback_resolves_both_objects_with_serial_seven() {
    let app = two_objects();
    let additional = [app.other_objects[0].render_object()];
    let frame = frame(&app, &additional);
    let (primitives, sweeps) = frame.geometry().unwrap();
    let (adapter, device, queue) =
        gpu::offscreen::request_device(eframe::wgpu::Features::empty()).unwrap();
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
    gpu::offscreen::wait(&device, None).unwrap();
    let [left, right] = picks.map(|pick| {
        let id = pick.try_get_hit().unwrap().unwrap().unwrap().slot;
        app.resolve_pick(id).unwrap()
    });
    assert!(left.label.contains("C1"));
    assert!(right.label.contains("O1"));
    assert_eq!(left.identity.atom().get(), right.identity.atom().get());
    assert_ne!(left.identity.atom(), right.identity.atom());
    assert_ne!(left.identity.object(), right.identity.object());
    assert_ne!(left.identity.instance(), right.identity.instance());
}

#[test]
#[ignore = "requires a native wgpu adapter with float blending"]
fn surface_picks_follow_the_source_after_focus_and_visibility_changes() {
    use egui::{Pos2, Rect, pos2};

    let mut app = two_objects();
    app.style.spheres = false;
    app.style.sticks = false;
    app.style.surface_opacity = 0.5;
    let left = &mut app.other_objects[0].style;
    left.spheres = false;
    left.sticks = false;
    app.run_command("surface separate, #1, #2");
    let (mut view, device) = gpu_viewport();
    assert_eq!(view.supports_transparency(), Some(true));
    let layout = viewport::Layout::new(Rect::from_min_max(Pos2::ZERO, pos2(256.0, 192.0)), 1.0);
    view.set_layout(layout);
    let ctx = egui::Context::default();
    for (focus, right_visible) in [("2", true), ("1", true), ("2", false)] {
        app.focus_object(Some(focus)).unwrap();
        if !right_visible {
            app.run_command("scene hide 2");
        }
        let additional = [app.other_objects[0].render_object()];
        let mut frame = frame(&app, &additional);
        frame.active_visible = right_visible;
        draw_finished_surfaces(&mut view, &ctx, &device, &frame);
        assert!(view.click(layout, pos2(128.0, 96.0)).is_none());
        gpu::offscreen::wait(&device, None).unwrap();
        assert_eq!(view.poll_pick(&ctx).unwrap().result.unwrap(), None);
        for pixel in [pos2(80.0, 96.0), pos2(176.0, 96.0)] {
            assert!(view.click(layout, pixel).is_none());
        }
        gpu::offscreen::wait(&device, None).unwrap();
        let [left, right] = [(); 2].map(|()| view.poll_pick(&ctx).unwrap());
        assert_eq!(
            app.resolve_pick(left.result.unwrap().unwrap())
                .unwrap()
                .node,
            1
        );
        assert!(matches!(
            left.surface.unwrap().primitive,
            gpu::SurfacePrimitive::Triangle(_)
        ));
        if right_visible {
            assert_eq!(
                app.resolve_pick(right.result.unwrap().unwrap())
                    .unwrap()
                    .node,
                2
            );
            assert!(matches!(
                right.surface.unwrap().primitive,
                gpu::SurfacePrimitive::Triangle(_)
            ));
        } else {
            assert!(right.result.unwrap().is_none());
        }
    }
    app.run_command("scene show 2");
    for (direction, source) in [("right", 2), ("left", 1)] {
        app.run_command(&format!("view {direction}"));
        let additional = [app.other_objects[0].render_object()];
        draw_finished_surfaces(&mut view, &ctx, &device, &frame(&app, &additional));
        assert!(view.click(layout, pos2(128.0, 96.0)).is_none());
        gpu::offscreen::wait(&device, None).unwrap();
        let hit = view.poll_pick(&ctx).unwrap();
        assert_eq!(
            app.resolve_pick(hit.result.unwrap().unwrap()).unwrap().node,
            source
        );
    }
}

#[test]
#[ignore = "requires a native wgpu adapter"]
fn surface_joins_touching_chains_only_within_the_same_object() {
    use egui::{Pos2, Rect, pos2};

    // The rolling probe bridges this gap when both atoms are in the same
    // SES. Individually, the two spheres leave the center ray uncovered.
    let mut app = app();
    app.load_text(
        concat!(
            "HETATM    1  C1  LIG A   1      -1.950   0.000   0.000  1.00  0.00           C\n",
            "HETATM    2  C2  LIG B   1       1.950   0.000   0.000  1.00  0.00           C\nEND\n",
        ),
        ImportFormat::Pdb,
        "complex",
    );
    app.cam.set_angles(0.0, 0.0);
    app.run_command("as surface, complex");
    let (mut view, device) = gpu_viewport();
    let layout = viewport::Layout::new(Rect::from_min_max(Pos2::ZERO, pos2(256.0, 192.0)), 1.0);
    view.set_layout(layout);
    let ctx = egui::Context::default();
    let hit = |view: &mut viewport::Viewport, pixel| {
        assert!(view.click(layout, pixel).is_none());
        gpu::offscreen::wait(&device, None).unwrap();
        view.poll_pick(&ctx).unwrap()
    };
    let crossing = pos2(128.0, 96.0);
    draw_finished_surfaces(&mut view, &ctx, &device, &frame(&app, &[]));
    assert!(hit(&mut view, crossing).surface.is_some());

    app.run_command("hide surface, complex");
    app.run_command("select left_chain, chain A");
    app.run_command("show surface, left_chain");
    app.run_command("select right_layer, chain B");
    app.run_command("show surface, right_layer");
    app.selection_surfaces = app.visible_selection_surfaces();
    let scene = frame(&app, &[]);
    draw_finished_surfaces(&mut view, &ctx, &device, &scene);
    assert!(hit(&mut view, crossing).result.unwrap().is_none());
    for (slot, x) in [(0, -1.95), (1, 1.95)] {
        let point = app
            .cam
            .project([x, 0.0, 0.0], scene.molecule.center, 256.0, 192.0)
            .unwrap();
        let pick = hit(&mut view, pos2(point.x, point.y));
        assert!(pick.surface.is_some());
        assert_eq!(pick.result.unwrap(), Some(slot));
    }

    app.run_command("hide surface, all");
    app.run_command("show surface, complex");
    app.selection_surfaces = app.visible_selection_surfaces();
    app.run_command("select right_chain, chain B");
    app.run_command("create isolated, right_chain");
    app.run_command("hide surface, right_chain");
    app.run_command("as surface, isolated");
    assert!(app.style.surface);
    let additional = [app.other_objects[0].render_object()];
    let scene = frame(&app, &additional);
    draw_finished_surfaces(&mut view, &ctx, &device, &scene);
    assert!(hit(&mut view, crossing).result.unwrap().is_none());
    for (node, x) in [(1, -1.95), (2, 1.95)] {
        let point = app
            .cam
            .project([x, 0.0, 0.0], scene.molecule.center, 256.0, 192.0)
            .unwrap();
        let pick = hit(&mut view, pos2(point.x, point.y));
        assert!(pick.surface.is_some());
        assert_eq!(
            app.resolve_pick(pick.result.unwrap().unwrap())
                .unwrap()
                .node,
            node
        );
    }
}

#[test]
#[ignore = "requires a native wgpu adapter"]
fn surface_remains_drawable_during_rebuild_and_is_removed_when_hidden() {
    use egui::{Pos2, Rect, pos2};

    let mut app = app();
    app.load_text(LEFT, ImportFormat::Pdb, "surface");
    app.run_command("as surface, surface");
    app.cam.set_angles(0.0, 0.0);
    app.cam.fit_at([0.0; 3], 7.0);
    let (mut view, device) = gpu_viewport();
    let layout = viewport::Layout::new(Rect::from_min_max(Pos2::ZERO, pos2(256.0, 192.0)), 1.0);
    view.set_layout(layout);
    let ctx = egui::Context::default();
    let sample = |view: &mut viewport::Viewport, x: f32| {
        let point = app
            .cam
            .project([x, 0.0, 0.0], [0.0; 3], 256.0, 192.0)
            .unwrap();
        assert!(view.click(layout, pos2(point.x, point.y)).is_none());
        gpu::offscreen::wait(&device, None).unwrap();
        view.poll_pick(&ctx).unwrap().surface.is_some()
    };
    draw_finished_surfaces(&mut view, &ctx, &device, &frame(&app, &[]));
    assert!(sample(&mut view, -3.0));
    let mut moved = app.mol.as_ref().unwrap().clone();
    moved.atoms[0].pos = [3.0, 0.0, 0.0];
    let mut changed = frame(&app, &[]);
    changed.molecule = &moved;
    assert_eq!(view.render(&ctx, &changed, true, false, true), None);
    assert!(view.molecular_surface_pending());
    assert!(sample(&mut view, -3.0));
    assert!(!sample(&mut view, 3.0));
    draw_finished_surfaces(&mut view, &ctx, &device, &changed);
    assert!(!sample(&mut view, -3.0));
    assert!(sample(&mut view, 3.0));

    // Cancelling a replacement leaves the last completed surface in the scene.
    let original = frame(&app, &[]);
    assert_eq!(view.render(&ctx, &original, true, false, true), None);
    assert!(view.cancel_surfaces());
    assert_eq!(view.render(&ctx, &original, false, false, true), None);
    assert!(sample(&mut view, 3.0));
    let mut hidden = original;
    hidden.active_visible = false;
    assert_eq!(view.render(&ctx, &hidden, true, false, true), None);
    assert!(!sample(&mut view, 3.0));
}

#[test]
#[ignore = "requires a native wgpu adapter"]
fn protein_surface_preview_uses_the_current_frame_until_the_surface_is_ready() {
    let mut app = app();
    app.load_text(
        concat!(
            "MODEL        1\n",
            "ATOM      1  CA  ALA A   1      -2.000   0.000   0.000  1.00  0.00           C\n",
            "ENDMDL\nMODEL        2\n",
            "ATOM      1  CA  ALA A   1       2.000   0.000   0.000  1.00  0.00           C\n",
            "ENDMDL\nEND\n",
        ),
        ImportFormat::Pdb,
        "protein.pdb",
    );
    app.run_command("hide everything");
    app.style.surface = true;
    app.cam.target = Some([0.0; 3]);
    app.cam.distance = 20.0;
    app.cam.set_angles(0.0, 0.0);
    let (mut view, device) = gpu_viewport();
    let ctx = egui::Context::default();
    let layout = viewport::Layout::new(
        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(256.0, 192.0)),
        1.0,
    );
    view.set_layout(layout);
    let initial = frame(&app, &[]);
    assert_eq!(view.render(&ctx, &initial, true, false, true), None);

    app.run_command("frame 2");
    let frame = frame(&app, &[]);
    let pick = |view: &mut viewport::Viewport, x| {
        let point = frame
            .camera
            .project([x, 0.0, 0.0], frame.molecule.center, 256.0, 192.0)
            .unwrap();
        assert!(view.click(layout, egui::pos2(point.x, point.y)).is_none());
        gpu::offscreen::wait(&device, None).unwrap();
        view.poll_pick(&ctx).unwrap()
    };
    assert_eq!(view.render(&ctx, &frame, true, false, true), None);
    let preview = pick(&mut view, 2.0);
    assert_eq!(preview.result.unwrap(), Some(0));
    assert!(preview.surface.is_none());
    assert_eq!(pick(&mut view, -2.0).result.unwrap(), None);

    draw_finished_surfaces(&mut view, &ctx, &device, &frame);
    let surface = pick(&mut view, 2.0);
    assert_eq!(surface.result.unwrap(), Some(0));
    assert!(surface.surface.is_some());
}

fn gpu_viewport() -> (viewport::Viewport, wgpu::Device) {
    use eframe::egui_wgpu::{RenderState, Renderer, RendererOptions, SurfaceConfig};

    let (adapter, device, queue) = gpu::offscreen::request_device(wgpu::Features::empty()).unwrap();
    let target_format = wgpu::TextureFormat::Rgba8Unorm;
    let view = viewport::Viewport::with_gpu(RenderState {
        available_adapters: vec![adapter.clone()],
        adapter,
        instance: wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle()),
        device: device.clone(),
        queue,
        target_format,
        renderer: Arc::new(egui::mutex::RwLock::new(Renderer::new(
            &device,
            target_format,
            RendererOptions::default(),
        ))),
        surface_config: SurfaceConfig::LOW_LATENCY,
    })
    .unwrap();
    (view, device)
}

fn draw_finished_surfaces(
    view: &mut viewport::Viewport,
    ctx: &egui::Context,
    device: &wgpu::Device,
    frame: &viewport::Frame<'_>,
) {
    assert_eq!(view.render(ctx, frame, true, false, true), None);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        gpu::offscreen::wait(device, None).unwrap();
        let (redraw, issues) = view.poll_surface(ctx);
        assert!(issues.is_empty(), "{issues:?}");
        if redraw {
            assert_eq!(view.render(ctx, frame, false, false, true), None);
        } else if !view.surface_status_pending() {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "surface did not finish"
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

#[test]
fn measurement_picks_span_sources_and_replay_the_logged_references() {
    let mut app = two_objects();
    app.run_command("measure pick gap distance");
    for slot in [1, 0] {
        app.on_pick(
            viewport::Pick {
                pixel: [128, 96],
                result: Ok(Some(slot)),
                surface: None,
            },
            256.0,
            192.0,
        );
    }
    assert_eq!(app.loaded.as_ref().unwrap().node, 2);
    assert_eq!(app.selection_count(), 0);
    let gap = app.scene_measurements["gap"];
    assert_eq!(
        gap.slots()
            .iter()
            .map(|point| point.source)
            .collect::<Vec<_>>(),
        [1, 2]
    );
    assert_eq!(
        app.scene_measurement_value(gap).unwrap().to_bits(),
        6.0_f64.to_bits()
    );
    for command in ["measure point #1:0", "measure point #2:0"] {
        assert!(app.log.iter().any(|line| line == &format!("> {command}")));
    }
    app.run_command("scene undo");
    assert!(app.scene_measurements.is_empty());
    app.run_command("scene focus 1");
    app.run_command("measure pick gap distance");
    app.run_command("measure point #1:0");
    app.run_command("measure point #2:0");
    assert_eq!(app.scene_measurements["gap"], gap);
    app.run_command("measure delete scene gap");
    app.run_command("scene undo");
    assert_eq!(app.scene_measurements["gap"], gap);
    app.run_command("scene hide 1");
    assert!(app.scene_measurement_value(gap).is_ok());
    assert!(
        app.scene_measurement_display_position(gap.slots()[0])
            .is_none()
    );
}

#[test]
fn scene_commands_target_inactive_objects_and_keep_child_visibility() {
    let mut app = two_objects();
    for command in [
        "scene group \"My  complex\"",
        "scene group Ligands",
        "scene move 4 3",
        "scene move 1 3",
        "scene move 2 4",
        "color cyan, \"My  complex\"",
        "show lines, \"My  complex\"",
        "scene rename 1 Receptor",
        "scene before 4 1",
    ] {
        app.run_command(command);
    }
    assert_eq!(app.loaded.as_ref().unwrap().node, 2);
    assert_eq!(app.object_tree.node(1).unwrap().name, "Receptor");
    assert_eq!(
        app.object_tree
            .sort_rows()
            .into_iter()
            .map(|(_, node)| node.id)
            .collect::<Vec<_>>(),
        [3, 4, 2, 1]
    );
    assert!(app.style.lines && app.other_objects[0].style.lines);
    let cyan = crate::named_color("cyan").unwrap();
    assert_eq!(app.mol.as_ref().unwrap().color, [cyan]);
    assert_eq!(app.other_objects[0].molecule.color, [cyan]);
    app.run_command("color orange, #1");
    assert_eq!(app.mol.as_ref().unwrap().color, [cyan]);
    assert_ne!(app.other_objects[0].molecule.color, [cyan]);
    app.run_command("scene undo");
    assert_eq!(app.other_objects[0].molecule.color, [cyan]);
    app.run_command("hide lines, active");
    assert!(!app.style.lines && app.other_objects[0].style.lines);
    app.run_command("scene undo");
    app.run_command("select saved, all");
    app.run_command("hide lines, \"saved\"");
    assert!(
        !app.mol
            .as_ref()
            .unwrap()
            .has_representation(&app.style, crate::Representation::Lines)
    );
    let first = &app.other_objects[0];
    assert!(
        !first
            .molecule
            .has_representation(&first.style, crate::Representation::Lines)
    );
    app.run_command("scene undo");
    app.run_command("scene hide 2");
    assert_eq!(app.resolve_pick(0).unwrap().identity.object().get(), 1);
    app.run_command("scene hide 3");
    assert!(app.resolve_pick(0).is_none());
    assert!(
        app.nearest_object_atom([128.0, 96.0], [256.0, 192.0])
            .is_none()
    );
    app.run_command("scene show 3");
    assert!(app.object_tree.visible(1));
    assert!(!app.object_tree.visible(2));
    let before = app.object_tree.clone();
    app.run_command("scene move 3 4");
    assert_eq!(app.object_tree, before);
    assert!(app.log.last().unwrap().contains("cannot contain itself"));
    assert_eq!(app.loaded.as_ref().unwrap().node, 2);
}

#[test]
fn scene_visibility_offsets_match_rendered_primitives_and_pick_ids() {
    let mut app = two_objects();
    let additional = [app.other_objects[0].render_object()];
    let mut render = frame(&app, &additional);
    render.active_visible = false;
    let (primitives, _) = render.geometry().unwrap();
    assert!(!primitives.is_empty());
    let cpu = raster::render_primitives(
        render.molecule.center,
        render.camera,
        render.style,
        render.size,
        primitives,
    );
    assert!(cpu.pick_id.contains(&0));
    assert!(cpu.pick_id.iter().all(|id| *id <= 0));
    app.run_command("scene hide 2");
    assert_eq!(app.resolve_pick(0).unwrap().identity.object().get(), 1);
}

#[test]
fn named_selection_masks_follow_source_records_through_session_restore() {
    let mut app = app();
    let records = import_text(
        ImportFormat::Xyz,
        "2\nfirst\nC 0 0 0\nO 1 0 0\n2\nsecond\nO 0 0 0\nC 1 0 0\n",
    )
    .unwrap();
    app.load_result(records, "records.xyz".into()).unwrap();
    app.append_result(
        import_text(ImportFormat::Pdb, RIGHT).unwrap(),
        "right.pdb".into(),
    )
    .unwrap();
    app.run_command("select oxygens, elem O");
    app.run_command("show surface, oxygens");
    app.run_command("scene focus 1");
    app.activate_record(1, 0).unwrap();
    assert_eq!(
        app.named_selection_masks("oxygens").unwrap(),
        [(2, vec![true])]
    );
    assert_eq!(app.visible_selection_surfaces().len(), 1);
    assert!(app.recall_saved_selection("oxygens"));
    assert_eq!(app.mol.as_ref().unwrap().selected, [false, false]);
    assert_eq!(app.other_objects[0].molecule.selected, [true]);

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("named.axmol");
    app.session_command(crate::session::SessionCommand::Save(&path))
        .unwrap();
    let restored = AxmolApp::prepare_session(&path, &crate::jobs::Cancellation::default()).unwrap();
    app.commit_session(restored);
    assert_eq!(
        app.named_selection_masks("oxygens").unwrap(),
        [(2, vec![true])]
    );
    app.activate_record(0, 0).unwrap();
    let mut masks = app.named_selection_masks("oxygens").unwrap();
    masks.sort_unstable_by_key(|(source, _)| *source);
    assert_eq!(masks, [(1, vec![false, true]), (2, vec![true])]);
    assert_eq!(app.visible_selection_surfaces().len(), 2);
    app.run_command("select sele, oxygens and elem O");
    assert_eq!(app.mol.as_ref().unwrap().selected, [false, true]);
    assert_eq!(app.other_objects[0].molecule.selected, [true]);
}

#[test]
fn scene_colors_are_undone_as_a_batch_and_survive_record_switching() {
    let mut app = app();
    let result = import_text(
        ImportFormat::Xyz,
        "1\ncarbon\nC 0 0 0\n1\noxygen\nO 0 0 0\n",
    )
    .unwrap();
    app.load_result(result, "records.xyz".into()).unwrap();
    app.append_result(
        import_text(ImportFormat::Pdb, RIGHT).unwrap(),
        "right.pdb".into(),
    )
    .unwrap();
    for command in [
        "scene group Complex",
        "scene move 1 3",
        "scene move 2 3",
        "scene color 3 cyan",
        "scene repr 3 show spheres",
        "scene repr 3 hide sticks",
        "scene focus 1",
    ] {
        app.run_command(command);
    }
    let first_key = app.loaded.as_ref().unwrap().identity().unwrap().0;
    app.activate_record(1, 0).unwrap();
    let file = app.loaded.as_ref().unwrap();
    assert_ne!(file.identity().unwrap().0, first_key);
    assert_eq!(file.node, 1);
    assert_eq!(app.object_tree.node(1).unwrap().parent, Some(3));
    let cyan = crate::named_color("cyan").unwrap();
    assert_eq!(app.mol.as_ref().unwrap().color, [cyan]);
    assert!(!app.style.sticks && app.style.spheres);
    app.run_command("scene undo");
    assert!(app.style.sticks && app.other_objects[0].style.sticks);
    app.run_command("scene undo");
    assert!(!app.style.spheres && !app.other_objects[0].style.spheres);
    app.run_command("scene undo");
    assert_ne!(app.mol.as_ref().unwrap().color, [cyan]);
    assert_ne!(app.other_objects[0].molecule.color, [cyan]);
}
