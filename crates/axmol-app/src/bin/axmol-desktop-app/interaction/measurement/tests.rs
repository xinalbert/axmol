use std::sync::Arc;

use axmol_io::ImportFormat;

use super::*;
use crate::{scene::Representation, viewport::Pick};

fn app() -> AxmolApp {
    let mut app = AxmolApp::new(None, Vec::new(), None, Arc::default());
    app.load_text(
        include_str!("../../../../../tests/fixtures/measurements.pdb"),
        ImportFormat::Pdb,
        "measurements.pdb",
    );
    app
}

#[test]
fn evaluates_ordered_geometry_on_the_active_frame() {
    let mut app = app();
    for (measurement, expected) in [
        (Measurement::Distance([0, 1]), 1.0),
        (Measurement::Angle([0, 1, 2]), 90.0),
        (Measurement::Dihedral([0, 1, 2, 3]), -90.0),
        (Measurement::Dihedral([3, 2, 1, 0]), -90.0),
    ] {
        assert!((app.measurement_value(measurement).unwrap() - expected).abs() < 1e-12);
    }
    for measurement in [
        Measurement::Distance([0, 99]),
        Measurement::Angle([0, 0, 1]),
        Measurement::Dihedral([0, 1, 2, 1]),
    ] {
        assert!(app.measurement_value(measurement).is_err());
    }
    app.measurement_command("measure", &["torsion", "dihedral", "0", "1", "2", "3"])
        .unwrap();
    app.activate_record(0, 1).unwrap();
    assert!(
        (app.measurement_value(app.named_measurements["torsion"])
            .unwrap()
            - 90.0)
            .abs()
            < 1e-12
    );
    assert!(
        (app.measurement_value(Measurement::Distance([0, 1]))
            .unwrap()
            - 2.0)
            .abs()
            < 1e-12
    );
    app.measurement_command("undo", &[]).unwrap();
    assert!(app.named_measurements.is_empty());
}

#[test]
fn keeps_the_displayed_xtc_frame_when_the_file_changes() {
    let mut app = app();
    app.load_text(
        include_str!("../../../../../../axmol-io/tests/fixtures/water-topology.gro"),
        ImportFormat::Gro,
        "water.gro",
    );
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.xtc");
    std::fs::write(
        &source,
        include_bytes!("../../../../../../axmol-io/tests/fixtures/water-trajectory.xtc"),
    )
    .unwrap();
    app.attach_trajectory(&source).unwrap();
    app.wait_for_imports();
    app.activate_record(0, 1).unwrap();
    let distance = Measurement::Distance([0, 1]);
    let session = dir.path().join("saved.axmol");
    let save = crate::session::SessionCommand::Save(&session);
    app.session_command(save).unwrap();
    let before = app.measurement_value(distance).unwrap();
    std::fs::write(&source, [0; 4]).unwrap();
    let error = app.activate_record(0, 0).unwrap_err();
    assert!(error.contains("XTC changed since indexing"), "{error}");
    assert_eq!(app.loaded.as_ref().unwrap().active, Some((0, 1)));
    assert!((app.measurement_value(distance).unwrap() - before).abs() < 1e-12);
    let saved = std::fs::read(&session).unwrap();
    assert!(
        app.session_command(crate::session::SessionCommand::Save(&session))
            .is_err()
    );
    assert_eq!(std::fs::read(&session).unwrap(), saved);

    drop(app);
    std::fs::remove_file(source).unwrap();
    let mut reopened = AxmolApp::new(None, Vec::new(), None, Arc::default());
    reopened
        .session_command(crate::session::SessionCommand::Open(&session))
        .unwrap();
    reopened.wait_for_imports();
    assert_eq!(reopened.loaded.as_ref().unwrap().active, Some((0, 1)));
    assert!((reopened.measurement_value(distance).unwrap() - before).abs() < 1e-12);
}

#[test]
fn pick_completion_and_undo_preserve_edit_order() {
    let mut app = app();
    app.style = crate::Style::default();
    app.measure_pick = Some(PickDraft {
        kind: Kind::Angle,
        name: "bend".into(),
        endpoints: Vec::new(),
    });
    for slot in [2, 1, 0] {
        app.on_pick(
            Pick {
                pixel: [10, 10],
                result: Ok(Some(slot)),
                surface: None,
            },
            100.0,
            100.0,
        );
    }
    assert!(app.measure_pick.is_none());
    let picked = Measurement::Angle([2, 1, 0]);
    assert_eq!(app.named_measurements["bend"], picked);
    assert!(app.measure.a.is_none());
    app.run_command("show spheres, name C1");
    let kind = Representation::Spheres;
    let mask =
        |app: &AxmolApp| app.mol.as_ref().unwrap().representation_masks[kind as usize].clone();
    assert_eq!(mask(&app), Some(vec![true, false, false, false]));
    app.run_command("hide everything");
    assert!(mask(&app).is_none());
    assert!(!app.style.sticks);
    app.run_command("undo");
    assert!(app.style.sticks);
    assert_eq!(mask(&app), Some(vec![true, false, false, false]));
    app.run_command("undo");
    assert!(mask(&app).is_none());
    app.measurement_command("measure", &["bend", "distance", "0", "1"])
        .unwrap();
    app.measurement_command("measure", &["delete", "bend"])
        .unwrap();
    app.measurement_command("undo", &[]).unwrap();
    assert_eq!(
        app.named_measurements["bend"],
        Measurement::Distance([0, 1])
    );
    app.measurement_command("undo", &[]).unwrap();
    assert_eq!(app.named_measurements["bend"], picked);
    app.measurement_command("undo", &[]).unwrap();
    assert!(app.named_measurements.is_empty());
    assert!(app.measurement_command("undo", &[]).is_err());
}
