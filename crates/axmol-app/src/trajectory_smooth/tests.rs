use std::fmt::Write as _;

use super::*;
use axmol_io::ImportFormat;

fn viewer() -> AxmolApp {
    let mut pdb = String::new();
    for (i, x) in [0., 0., 9., 0., 0.].iter().enumerate() {
        write!(pdb, "MODEL     {:4}\nATOM      1  CA  ALA A   1    {x:8.3}   0.000   0.000  1.00 20.00           C  \nENDMDL\n", i+1).unwrap();
    }
    let mut app = AxmolApp::new(None, Vec::new(), None, Arc::default());
    app.load_text(&pdb, ImportFormat::Pdb, "states");
    app
}

fn x(app: &AxmolApp, state: usize) -> f64 {
    let frame = app.active_structure().unwrap().load_frame(state).unwrap();
    frame.present_positions().next().unwrap().1[0]
}

#[test]
fn smooth_command_updates_coordinates_saved_selections_and_undo_after_frame_change() {
    let mut app = viewer();
    app.run_command("select chosen, all");
    let identity = app.loaded.as_ref().unwrap().identity();
    app.mol.as_mut().unwrap().color[0] = [0., 1., 1.];
    app.run_command("smooth chosen, 1, 3, pbc=0");
    assert_eq!(x(&app, 2), 3., "{:?}", app.log);
    assert_eq!(app.loaded.as_ref().unwrap().identity(), identity);
    app.activate_record(0, 2).unwrap();
    assert_eq!(app.mol.as_ref().unwrap().atoms[0].pos[0], 3.);
    app.run_command("undo");
    assert_eq!(x(&app, 2), 9., "{:?}", app.log);
    assert_eq!(app.mol.as_ref().unwrap().atoms[0].pos[0], 9.);
    app.run_command("redo");
    assert_eq!(x(&app, 2), 3.);
    assert_eq!(app.mol.as_ref().unwrap().color[0], [0., 1., 1.]);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("smoothed.pdb");
    app.run_command(&format!("save \"{}\"", path.display()));
    let saved = axmol_io::import_file(&path).unwrap();
    assert_eq!(
        saved.structures()[0].frames()[0]
            .present_positions()
            .next()
            .unwrap()
            .1[0],
        3.
    );
    let path = dir.path().join("smoothed.axmol");
    app.run_command(&format!("save \"{}\"", path.display()));
    let mut reopened = viewer();
    reopened.run_command(&format!("open_session \"{}\"", path.display()));
    reopened.wait_for_imports();
    assert_eq!(x(&reopened, 2), 3., "{:?}", reopened.log);
}

#[test]
fn smooth_parser_accepts_defaults_skips_and_named_parameters_and_rejects_bad_values() {
    let command = SmoothCommand::parse("all, , 3, ends=1, cutoff=2, pbc=0").unwrap();
    assert_eq!(command.options.passes, 1);
    assert_eq!(command.options.window, 3);
    assert_eq!(command.options.ends, 1);
    assert!(!command.options.pbc);
    SmoothCommand::parse(&command.console_text()[7..]).unwrap();
    for arguments in [
        "window=1",
        "passes=-1",
        "pbc=2",
        "ends=4",
        "cutoff=nan",
        "bogus=2",
        "all, 1, passes=2",
        "window=3, all",
    ] {
        assert!(SmoothCommand::parse(arguments).is_err(), "{arguments}");
    }
    let mut app = viewer();
    app.run_command("smooth all, window=1");
    assert_eq!(x(&app, 2), 9.);
    app.run_command("help smooth");
    assert!(
        app.log
            .iter()
            .any(|line| line.contains("cutoff") && line.contains("pbc"))
    );
}

#[test]
fn cross_object_smoothing_is_one_undoable_edit_and_failure_is_atomic() {
    let mut app = viewer();
    let result = app.loaded.as_ref().unwrap().result.clone();
    app.append_result(result, "second".into()).unwrap();
    app.run_command("select both, all");
    let identities = app
        .displayed_objects()
        .map(|(file, _)| file.identity())
        .collect::<Vec<_>>();
    app.run_command("smooth both, window=3, pbc=0");
    for (file, _) in app.displayed_objects() {
        let data = file.result.structures()[0].load_frame(2).unwrap();
        assert_eq!(data.present_positions().next().unwrap().1[0], 3.);
    }
    app.run_command("undo");
    for (file, _) in app.displayed_objects() {
        let data = file.result.structures()[0].load_frame(2).unwrap();
        assert_eq!(data.present_positions().next().unwrap().1[0], 9.);
    }
    app.run_command("redo");
    assert_eq!(
        app.displayed_objects()
            .map(|(file, _)| file.identity())
            .collect::<Vec<_>>(),
        identities
    );
    assert_eq!(x(&app, 2), 3.);

    let mut app = viewer();
    let multi = app.loaded.as_ref().unwrap().result.clone();
    app.load_text(
        "ATOM      1  CA  ALA A   1       7.000   0.000   0.000  1.00 20.00           C  \n",
        ImportFormat::Pdb,
        "single",
    );
    app.append_result(multi, "multi".into()).unwrap();
    app.run_command("smooth all, 1, 3, 2, 4, pbc=0");
    assert_eq!(x(&app, 2), 9.);
    assert!(app.log.last().unwrap().contains("outside"), "{:?}", app.log);
    assert!(app.scene_history.is_empty());
}

fn use_disk_coordinates(app: &mut AxmolApp) {
    let structure = app.active_structure().unwrap();
    let mut writer =
        axmol_io::CoordinateStoreWriter::new(structure.shared_topology(), structure.frame_count())
            .unwrap();
    for state in 0..structure.frame_count() {
        writer.push(&structure.load_frame(state).unwrap()).unwrap();
    }
    let edited = structure
        .with_coordinate_store(writer.finish().unwrap())
        .unwrap();
    app.loaded
        .as_mut()
        .unwrap()
        .result
        .replace_record(0, edited)
        .unwrap();
}

#[test]
fn disk_smoothing_finishes_atomically_and_supports_frame_changes_undo_and_cancel() {
    let mut app = viewer();
    use_disk_coordinates(&mut app);
    app.run_command("smooth all, window=3, pbc=0");
    assert!(app.smooth_job.is_some());
    assert_eq!(x(&app, 2), 9.);
    app.activate_record(0, 2).unwrap();
    app.wait_for_imports();
    assert_eq!(x(&app, 2), 3., "{:?}", app.log);
    app.run_command("undo");
    assert_eq!(x(&app, 2), 9.);
    app.run_command("redo");
    assert_eq!(x(&app, 2), 3.);
    assert_disk_exports(&mut app);
    app.run_command("smooth all, window=3, pbc=0");
    app.run_command("jobs cancel");
    app.update_smoothing();
    assert!(app.smooth_job.is_none());
    assert_eq!(x(&app, 2), 3.);
}

fn assert_disk_exports(app: &mut AxmolApp) {
    let directory = tempfile::tempdir().unwrap();
    for extension in ["pdb", "cif"] {
        let path = directory.path().join(format!("smoothed.{extension}"));
        app.run_command(&format!("save \"{}\"", path.display()));
        let saved = axmol_io::import_file(&path).unwrap();
        assert_eq!(
            saved.structures()[0].frames()[0]
                .present_positions()
                .next()
                .unwrap()
                .1[0],
            3.,
            "{extension}: {:?}",
            app.log
        );
    }
}

#[test]
fn stale_smoothing_never_replaces_a_new_coordinate_generation() {
    let mut app = viewer();
    use_disk_coordinates(&mut app);
    app.run_command("smooth all, window=3, pbc=0");
    use_disk_coordinates(&mut app);
    app.wait_for_imports();
    assert_eq!(x(&app, 2), 9.);
    assert!(app.scene_history.is_empty());
    assert!(
        app.log
            .iter()
            .any(|line| line.contains("original coordinates retained"))
    );
}
