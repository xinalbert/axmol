use std::{fmt::Write as _, sync::Arc};

use axmol_io::{ImportFormat, import_text};

use super::*;

fn viewer() -> AxmolApp {
    let mut pdb = String::new();
    for state in 0..3 {
        writeln!(pdb, "MODEL     {:4}", state + 1).unwrap();
        for (i, (name, residue, element)) in
            [("CA", "ALA", "C"), ("H", "ALA", "H"), ("O", "HOH", "O")]
                .into_iter()
                .enumerate()
        {
            writeln!(pdb, "ATOM  {:5} {:^4} {residue} A{:4}    {:8.3}   0.000   0.000  1.00 20.00          {element:>2}  ", i+1, name, if i==2 {2} else {1}, f64::from(u32::try_from(i+state*10).unwrap())).unwrap();
        }
        writeln!(pdb, "ENDMDL").unwrap();
    }
    let mut app = AxmolApp::new_empty(None, Vec::new(), None, Arc::default());
    app.load_text(&pdb, ImportFormat::Pdb, "protein");
    app
}

fn count(app: &AxmolApp) -> usize {
    app.displayed_objects()
        .map(|(_, view)| view.molecule.atoms.len())
        .sum()
}

#[test]
fn atom_removal_preserves_all_states_colors_selection_measurements_and_undo() {
    let mut app = viewer();
    app.run_command("select trace, name CA");
    app.run_command("color cyan, trace");
    app.run_command("measure keep distance 0 1");
    app.run_command("measure gone distance 0 2");
    app.run_command("remove solvent");
    assert_eq!(count(&app), 2, "{:?}", app.log);
    assert!(app.named_measurements.contains_key("keep"));
    assert!(!app.named_measurements.contains_key("gone"));
    assert_eq!(app.saved_selection.saved["trace"].len(), 1);
    for state in 0..3 {
        let frame = app.active_structure().unwrap().load_frame(state).unwrap();
        assert_eq!(
            frame
                .present_positions()
                .map(|(_, p)| p[0])
                .collect::<Vec<_>>(),
            vec![
                f64::from(u32::try_from(state * 10).unwrap()),
                f64::from(u32::try_from(state * 10 + 1).unwrap())
            ]
        );
    }
    app.run_command("undo");
    assert_eq!(count(&app), 3);
    assert!(app.named_measurements.contains_key("gone"));
    app.run_command("redo");
    assert_eq!(count(&app), 2);
    assert_eq!(app.mol.as_ref().unwrap().color[0], [0., 1., 1.]);
    app.run_command("remove hydro");
    assert_eq!(count(&app), 1);
    app.run_command("undo");
    assert_eq!(count(&app), 2);
    app.run_command("undo");
    assert_eq!(count(&app), 3);
}

#[test]
fn definitions_objects_groups_and_everything_have_distinct_undoable_deletion() {
    let mut app = viewer();
    app.run_command("select keep, all");
    app.run_command("select sele, all");
    app.run_command("delete selections");
    assert_eq!(count(&app), 3);
    assert!(app.saved_selection.saved.is_empty());
    assert_eq!(app.selection_count(), 0);
    app.run_command("undo");
    assert_eq!(app.saved_selection.saved["keep"].len(), 3);
    assert_eq!(app.selection_count(), 3);
    app.run_command("delete keep");
    assert_eq!(count(&app), 3);
    app.run_command("undo");
    app.run_command("delete sele");
    assert_eq!(count(&app), 3);
    assert_eq!(app.selection_count(), 0);
    app.run_command("undo");
    assert_eq!(app.selection_count(), 3);
    let result = app.loaded.as_ref().unwrap().result.clone();
    app.append_result(result, "second".into()).unwrap();
    app.run_command("remove solvent, #1");
    assert_eq!(count(&app), 5, "{:?}", app.log);
    assert_eq!(app.loaded.as_ref().unwrap().node, 2);
    app.run_command("scene group pair");
    app.run_command("scene move 1 3");
    app.run_command("scene move 2 3");
    app.run_command("delete #3");
    assert_eq!(count(&app), 0);
    assert!(app.object_tree.nodes().is_empty());
    app.run_command("undo");
    assert_eq!(count(&app), 5, "{:?}", app.log);
    app.run_command("delete everything");
    assert_eq!(count(&app), 0);
    assert!(app.saved_selection.saved.is_empty());
    app.run_command("undo");
    assert_eq!(count(&app), 5);
    app.run_command("redo");
    assert_eq!(count(&app), 0);
}

#[test]
fn failed_batch_removal_keeps_every_source_and_the_undo_order_intact() {
    let mut app = viewer();
    app.append_result(
        import_text(
            ImportFormat::Pdbqt,
            include_str!("../../../../../../axmol-io/tests/fixtures/pdb_variants/poses.pdbqt"),
        )
        .unwrap(),
        "docked".into(),
    )
    .unwrap();
    let before = app.document.scene_revision();
    let topologies = app
        .displayed_objects()
        .map(|(file, _)| file.result.structures()[0].topology().identity())
        .collect::<Vec<_>>();
    assert!(
        app.execute_delete(DeleteCommand::Atoms {
            expression: "elem C",
            target: SceneTarget::All
        })
        .unwrap_err()
        .contains("torsion tree")
    );
    assert_eq!(app.document.scene_revision(), before);
    assert_eq!(
        app.displayed_objects()
            .map(|(file, _)| file.result.structures()[0].topology().identity())
            .collect::<Vec<_>>(),
        topologies
    );
    assert_eq!(count(&app), 7);
    for command in [
        "remove , #1",
        "remove solvent, #999",
        "remove (",
        "delete \"missing\"",
    ] {
        app.run_command(command);
        assert_eq!(count(&app), 7);
        assert_eq!(app.document.scene_revision(), before);
    }
    app.run_command("remove name CA, #1");
    assert_eq!(count(&app), 6);
    app.run_command("undo");
    assert_eq!(count(&app), 7);
}

#[test]
fn undo_preserves_unaffected_frame_and_never_reuses_object_ids() {
    let mut app = viewer();
    let second = app.loaded.as_ref().unwrap().result.clone();
    app.append_result(second.clone(), "second".into()).unwrap();
    let (unaffected, _) = app.loaded.as_ref().unwrap().identity().unwrap();
    app.run_command("remove solvent, #1");
    app.activate_record(0, 2).unwrap();
    let point = app
        .document
        .object(unaffected)
        .unwrap()
        .frame()
        .present_positions()
        .next()
        .unwrap()
        .1;
    app.run_command("undo");
    assert_eq!(count(&app), 6);
    assert_eq!(
        app.document
            .object(unaffected)
            .unwrap()
            .frame()
            .present_positions()
            .next()
            .unwrap()
            .1,
        point
    );
    app.run_command("delete everything");
    app.run_command("undo");
    app.append_result(second, "third".into()).unwrap();
    assert_eq!(app.loaded.as_ref().unwrap().node, 3);
    assert!(app.loaded.as_ref().unwrap().identity().unwrap().0 > unaffected);
}

#[test]
fn removing_all_atoms_closes_the_source_and_restores_its_original_frames_on_undo() {
    let mut app = viewer();
    app.run_command("select retained, all");
    app.run_command("dssp file");
    app.run_command("remove all");
    assert_eq!(count(&app), 0);
    assert!(app.document.objects().is_empty());
    app.run_command("undo");
    assert_eq!(count(&app), 3);
    assert_eq!(app.active_structure().unwrap().frame_count(), 3);
    app.run_command("remove solvent");
    app.run_command("select retained");
    assert_eq!(app.selection_count(), 2);
    assert_eq!(count(&app), 2);
}

#[test]
fn deletion_history_keeps_sources_appended_after_the_deletion() {
    let mut app = viewer();
    let result = app.loaded.as_ref().unwrap().result.clone();
    app.run_command("delete everything");
    app.append_result(result, "later".into()).unwrap();
    assert_eq!(app.loaded.as_ref().unwrap().node, 2);
    app.run_command("undo");
    assert_eq!(count(&app), 6);
    assert_eq!(app.object_tree.nodes().len(), 2);
    app.run_command("redo");
    assert_eq!(count(&app), 3);
    assert_eq!(app.object_tree.nodes().len(), 1);
    assert_eq!(app.object_tree.nodes()[0].id, 2);
    assert_eq!(app.document.objects().len(), 1);
}

#[test]
fn repeated_indexed_deletion_survives_linked_and_embedded_sessions_and_export() {
    let mut app = AxmolApp::new(None, Vec::new(), None, Arc::default());
    app.load_text(
        include_str!("../../../../../../axmol-io/tests/fixtures/water-topology.pdb"),
        ImportFormat::Pdb,
        "water",
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("source.xtc");
    let bytes = include_bytes!("../../../../../../axmol-io/tests/fixtures/water-trajectory.xtc");
    std::fs::write(&path, bytes).unwrap();
    app.attach_trajectory(&path).unwrap();
    app.wait_for_imports();
    let original = app.active_structure().unwrap().clone();
    app.run_command("remove resi 1");
    app.run_command("remove resi 3");
    assert_eq!(count(&app), 6, "{:?}", app.log);
    assert!(app.active_structure().unwrap().frames().is_empty());
    app.activate_record(0, 2).unwrap();
    for linked in [true, false] {
        let session = dir.path().join(format!("reduced-{linked}.axmol"));
        app.session_command(if linked {
            crate::session::SessionCommand::SaveLinked(&session)
        } else {
            crate::session::SessionCommand::Save(&session)
        })
        .unwrap();
        let mut reopened = viewer();
        reopened
            .session_command(crate::session::SessionCommand::Open(&session))
            .unwrap();
        reopened.wait_for_imports();
        assert_eq!(count(&reopened), 6);
        assert_eq!(reopened.active_structure().unwrap().frame_count(), 3);
        for state in 0..3 {
            assert_eq!(
                reopened
                    .active_structure()
                    .unwrap()
                    .load_frame(state)
                    .unwrap()
                    .present_positions()
                    .map(|(_, p)| p)
                    .collect::<Vec<_>>(),
                app.active_structure()
                    .unwrap()
                    .load_frame(state)
                    .unwrap()
                    .present_positions()
                    .map(|(_, p)| p)
                    .collect::<Vec<_>>()
            );
        }
        let exported = dir.path().join(format!("reduced-{linked}.cif"));
        reopened.run_command(&format!("export_structure \"{}\"", exported.display()));
        let imported = axmol_io::import_file(&exported).unwrap();
        assert_eq!(imported.structures()[0].topology().atom_count(), 6);
        assert_eq!(imported.structures()[0].frame_count(), 1);
    }
    app.run_command("undo");
    assert_eq!(count(&app), 9);
    app.run_command("undo");
    assert_eq!(count(&app), 12);
    assert_eq!(
        app.active_structure().unwrap().topology().identity(),
        original.topology().identity()
    );
    assert_eq!(std::fs::read(path).unwrap(), bytes);
}

#[test]
fn removing_every_atom_of_one_record_keeps_other_records_and_stable_identity() {
    let mut app = viewer();
    let result = import_text(ImportFormat::Sdf, "one\n\n\n  1  0  0  0  0  0            999 V2000\n    0.0000    0.0000    0.0000 C   0  0  0  0  0  0  0  0  0  0  0  0\nM  END\n$$$$\ntwo\n\n\n  1  0  0  0  0  0            999 V2000\n    1.0000    0.0000    0.0000 O   0  0  0  0  0  0  0  0  0  0  0  0\nM  END\n$$$$\n").unwrap();
    app.append_result(result, "records".into()).unwrap();
    let remaining = app.loaded.as_ref().unwrap().identities[1];
    app.run_command("remove all, active");
    assert_eq!(
        app.loaded.as_ref().unwrap().result.structures().len(),
        1,
        "{:?}",
        app.log
    );
    assert_eq!(app.loaded.as_ref().unwrap().identity(), remaining);
    assert_eq!(app.mol.as_ref().unwrap().atoms[0].z, 8);
    app.run_command("undo");
    assert_eq!(app.loaded.as_ref().unwrap().result.structures().len(), 2);
    assert_eq!(app.mol.as_ref().unwrap().atoms[0].z, 6);
}
