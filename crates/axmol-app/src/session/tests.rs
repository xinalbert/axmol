#![allow(
    clippy::float_cmp,
    reason = "session recovery must preserve floating-point values exactly"
)]

use std::{fs, sync::Arc};

use axmol_io::ImportFormat;
use serde_json::{Value, json};

use super::*;
use crate::labels::LabelContent;

const SDF: &str = include_str!("../../../axmol-io/tests/fixtures/ligands/records.sdf");
const MODELS: &str = concat!(
    "CRYST1   20.000   21.000   22.000  90.00  91.00  92.00 P 1           1\n",
    "MODEL        1\n",
    "ATOM      1  C1  LIG A   1       0.000   0.000   0.000  1.00  5.00           C\n",
    "ATOM      2  C2  LIG A   1       1.420   0.000   0.000  0.75 10.00           C\n",
    "TER\nENDMDL\nMODEL        2\n",
    "ATOM      1  C1  LIG A   1       0.000   0.000   0.000  1.00  5.00           C\n",
    "ATOM      2  C2  LIG A   1       2.840   0.000   0.000  0.50 20.00           C\n",
    "ENDMDL\n",
);

fn app() -> AxmolApp {
    AxmolApp::new(None, Vec::new(), None, Arc::default())
}

fn payload(path: &Path) -> Value {
    serde_json::from_slice(&container::read(path).unwrap()).unwrap()
}

#[test]
fn label_styles_round_trip_through_older_object_tree_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("labels.axmol");
    let mut viewer = app();
    viewer.load_text(
        "2\nlabelled\nC 0 0 0\nO 1.4 0 0\n",
        ImportFormat::Xyz,
        "labels.xyz",
    );
    viewer.run_command("scene group Labels");
    viewer.run_command("scene move 1 2");
    viewer.run_command("scene label 2 show");
    viewer.run_command("scene label 2 style font mono");
    viewer.run_command("scene label 2 style size 17.5");
    viewer.run_command("scene label 2 style color 0.25 0.5 0.75");
    viewer.run_command("scene label 2 style line show");
    viewer.run_command("scene label 2 style line-color 0.5 0.25 0.75");
    viewer.run_command("scene label 2 style line-width 2.5");
    viewer.run_command("scene label 2 style offset 20 -12");
    let style = viewer.object_tree.node(1).unwrap().label_style;
    assert!(style.leader);
    assert!(viewer.object_tree.node(2).unwrap().label_style.is_default());
    assert!(viewer.object_tree.node(1).unwrap().label);
    viewer.save_session(&path, false).unwrap();
    let saved = payload(&path);
    assert_eq!(saved["schema_minor"], LABEL_STYLE_MINOR);
    assert_eq!(
        saved["required_features"],
        json!([OBJECT_TREE, LABEL_STYLE])
    );
    let mut reopened = app();
    reopened.open_session(&path).unwrap();
    assert_eq!(reopened.object_tree.node(1).unwrap().label_style, style);
    assert!(reopened.object_tree.node(1).unwrap().label);

    reopened.run_command("scene label 2 style reset");
    assert!(
        reopened
            .object_tree
            .node(1)
            .unwrap()
            .label_style
            .is_default()
    );
    reopened.save_session(&path, false).unwrap();
    assert_eq!(payload(&path)["schema_minor"], OBJECT_TREE_MINOR);
    reopened.run_command("scene undo");
    assert_eq!(reopened.object_tree.node(1).unwrap().label_style, style);
}

#[test]
fn molecular_labels_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("molecular-labels.axmol");
    let mut viewer = app();
    viewer.run_command("scene label 1 by residues");
    viewer.run_command("scene label 1 style font mono");
    viewer.run_command("sele label by chains");
    viewer.save_session(&path, false).unwrap();
    let saved = payload(&path);
    assert_eq!(saved["schema_minor"], LABEL_CONTENT_MINOR);
    assert_eq!(
        saved["required_features"],
        json!([OBJECT_TREE, LABEL_CONTENT, LABEL_STYLE])
    );
    assert_eq!(saved["tree"][0]["label_content"], "residues");

    viewer.open_session(&path).unwrap();
    assert_eq!(
        viewer.object_tree.node(1).unwrap().label_content,
        Some(LabelContent::Residues)
    );
    assert_eq!(viewer.sele.labels, None);
    viewer.run_command("scene label 1 clear");
    assert_eq!(viewer.object_tree.node(1).unwrap().label_content, None);
    assert_eq!(
        viewer.object_tree.node(1).unwrap().label_style.font,
        crate::object_tree::LabelFont::Monospace
    );
    viewer.run_command("scene undo");
    assert_eq!(
        viewer.object_tree.node(1).unwrap().label_content,
        Some(LabelContent::Residues)
    );
}

#[test]
fn surface_color_overrides_survive_session_restore_and_frame_changes() {
    use crate::render_data::surface_materials;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("surface-colors.axmol");
    let mut viewer = app();
    viewer.load_text(MODELS, ImportFormat::Pdb, "models.pdb");
    let materials = |viewer: &AxmolApp| surface_materials(viewer.mol.as_ref().unwrap());
    let defaults = materials(&viewer);
    viewer.save_session(&path, false).unwrap();
    let mut legacy = payload(&path);
    assert_eq!(legacy["schema_minor"], 0);
    legacy["view"]["atoms"][0]["color"] = json!([1.0, 0.0, 0.0]);
    container::write(&path, &legacy).unwrap();
    viewer.open_session(&path).unwrap();
    assert_eq!(materials(&viewer), [[1.0, 0.0, 0.0, 1.0], defaults[1]]);

    viewer.run_command("color by element");
    let elemental = materials(&viewer);
    assert_ne!(elemental, defaults);
    viewer.save_session(&path, false).unwrap();
    let mut data = payload(&path);
    assert_eq!(data["schema_minor"], 5);
    assert_eq!(data["required_features"], json!([SURFACE_COLOR_OVERRIDES]));
    assert_eq!(data["view"]["atoms"][0]["explicit_color"], true);
    viewer.open_session(&path).unwrap();
    viewer.activate_record(0, 1).unwrap();
    assert_eq!(materials(&viewer), elemental);

    data["required_features"] = json!([]);
    container::write(&path, &data).unwrap();
    assert!(
        viewer
            .open_session(&path)
            .unwrap_err()
            .contains("surface color overrides")
    );
    assert_eq!(materials(&viewer), elemental);
}

#[test]
fn opens_frozen_v1_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("session-1.0.axmol");
    fs::write(
        &path,
        include_bytes!("../../tests/fixtures/session-1.0.axmol"),
    )
    .unwrap();
    let mut viewer = app();
    viewer.open_session(&path).unwrap();
    let file = viewer.loaded.as_ref().unwrap();
    assert_eq!(file.active, Some((1, 0)));
    assert_eq!(file.result.structures().len(), 3);
    assert_eq!(
        file.result.structures()[0].record().unwrap().properties[0],
        ("LABEL".into(), "first line\nsecond line".into())
    );
    assert!(viewer.mol.as_ref().unwrap().bonds.is_empty());
    assert_eq!(viewer.cam.projection, ProjectionMode::Perspective);
    assert!(viewer.named_measurements.is_empty());
    viewer.activate_record(0, 0).unwrap();
    assert_eq!(viewer.mol.as_ref().unwrap().atoms[1].pos, [1.4, 0.0, 0.0]);
}

#[test]
fn orthographic_camera_requires_and_restores_schema_1_4() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("orthographic.axmol");
    let mut viewer = app();
    viewer.load_text(MODELS, ImportFormat::Pdb, "models.pdb");
    viewer.run_command("projection orthographic");
    viewer.save_session(&path, false).unwrap();

    let mut data = payload(&path);
    assert_eq!(data["schema_minor"], 4);
    assert_eq!(data["required_features"], json!(["orthographic_camera"]));
    assert_eq!(data["view"]["camera"]["projection"], "orthographic");
    viewer.run_command("projection perspective");
    viewer.open_session(&path).unwrap();
    assert_eq!(viewer.cam.projection, ProjectionMode::Orthographic);

    data["required_features"] = json!([]);
    container::write(&path, &data).unwrap();
    assert!(
        viewer
            .open_session(&path)
            .unwrap_err()
            .contains("camera projection")
    );
    assert_eq!(viewer.cam.projection, ProjectionMode::Orthographic);
}

#[test]
fn xyz_records_restore_independent_topologies_from_the_session() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("two.xyz");
    std::fs::write(&file, "2\nCO\nC 0 0 0\nO 1.2 0 0\n\n1\nHelium\nHe 4 0 0\n").unwrap();
    let path = dir.path().join("xyz.axmol");
    let mut viewer = app();
    viewer
        .execute(crate::command::Command::Load(&file))
        .unwrap();
    assert_eq!(
        viewer.mol.as_ref().unwrap().bonds[0].source,
        axmol_core::BondSource::GeometryInferred
    );
    viewer.activate_record(1, 0).unwrap();
    viewer.save_session(&path, false).unwrap();
    std::fs::remove_file(&file).unwrap();
    let mut data = payload(&path);
    assert_eq!(data["schema_minor"], 4);
    assert_eq!(data["required_features"], json!(["xyz_records"]));
    assert_eq!(data["records"][1]["format"], "xyz");

    let mut restored = app();
    restored.open_session(&path).unwrap();
    assert_eq!(restored.cam.projection, ProjectionMode::Perspective);
    let molecule = restored.mol.as_ref().unwrap();
    assert_eq!(molecule.name, "Helium");
    assert_eq!(
        molecule.atoms[0].pos.map(f32::to_bits),
        [4.0, 0.0, 0.0].map(f32::to_bits)
    );
    let primitives = crate::render_data::primitives(molecule, &restored.style, 0);
    assert!(matches!(
        primitives.as_slice(),
        [crate::render_data::Primitive::Sphere { .. }]
    ));
    data["required_features"] = json!(["orthographic_camera"]);
    data["view"]["camera"]["projection"] = json!("orthographic");
    container::write(&path, &data).unwrap();
    assert!(
        restored
            .open_session(&path)
            .unwrap_err()
            .contains("XYZ records")
    );
    assert_eq!(restored.cam.projection, ProjectionMode::Perspective);
}

#[test]
fn opens_frozen_v1_1_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("session-1.1.axmol");
    fs::write(
        &path,
        include_bytes!("../../tests/fixtures/session-1.1.axmol"),
    )
    .unwrap();
    let mut viewer = app();
    viewer.open_session(&path).unwrap();
    assert_eq!(viewer.loaded.as_ref().unwrap().active, Some((0, 1)));
    for (name, measurement, expected) in [
        ("span", Measurement::Distance([0, 1]), 2.0),
        ("bend", Measurement::Angle([0, 1, 2]), 90.0),
        ("torsion", Measurement::Dihedral([0, 1, 2, 3]), 90.0),
    ] {
        assert_eq!(viewer.named_measurements[name], measurement);
        assert!((viewer.measurement_value(measurement).unwrap() - expected).abs() < 1e-12);
    }
    assert!(viewer.history.is_empty());
}

#[test]
fn saves_all_independent_records_and_ligand_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ligands.axmol");
    let copy = dir.path().join("from session.sdf");
    let source = dir.path().join("records.sdf");
    fs::write(&source, SDF).unwrap();
    let mut viewer = app();
    viewer.load_path(&source).unwrap();
    viewer.activate_record(1, 0).unwrap();
    viewer.save_session(&path, false).unwrap();
    assert_eq!(payload(&path)["schema_minor"], 0);
    fs::rename(source, dir.path().join("moved.sdf")).unwrap();

    let mut reopened = app();
    reopened.load_path(&path).unwrap();
    let file = reopened.loaded.as_ref().unwrap();
    assert_eq!(file.active, Some((1, 0)));
    assert_eq!(file.result.structures().len(), 3);
    let original = viewer.loaded.as_ref().unwrap().result.structures();
    for (expected, restored) in original.iter().zip(file.result.structures()) {
        assert_eq!(expected.record(), restored.record());
    }
    assert!(reopened.mol.as_ref().unwrap().bonds.is_empty());
    axmol_io::export_sdf_records(file.result.structures(), &copy).unwrap();
}

#[test]
fn reordered_atom_table_preserves_stable_references_and_exact_coordinates() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("models.axmol");
    let mut viewer = app();
    viewer.load_text(MODELS, ImportFormat::Pdb, "models.pdb");
    viewer.activate_record(0, 1).unwrap();
    let molecule = viewer.mol.as_mut().unwrap();
    molecule.selected[0] = true;
    molecule.visible[1] = false;
    molecule.color[0] = [0.1, 0.2, 0.3];
    molecule.representation_masks[Representation::Sticks as usize] = Some(vec![true, false]);
    viewer.sel_store.define("carbon", vec![true, false]);
    viewer.measure = Measure {
        a: Some(0),
        b: Some(1),
    };
    viewer
        .measurement_command("measure", &["separation", "distance", "0", "1"])
        .unwrap();
    viewer.cam.fit_at([1.0, 2.0, 3.0], 4.0);
    assert!(viewer.cam.orbit([0.0, 0.5], [0.5, 0.1]));
    viewer.cam.zoom = 2.0;
    viewer.cam.pan = [23.4, -17.1];
    viewer.style.lines = true;
    viewer.save_session(&path, false).unwrap();
    let mut data = payload(&path);
    assert_eq!(data["schema_minor"], 1);
    assert_eq!(data["required_features"], json!(["named_measurements"]));
    let structure = &mut data["records"][0];
    structure["atoms"].as_array_mut().unwrap().swap(0, 1);
    let exact = f64::from_bits(2.84f64.to_bits() + 1);
    structure["frames"][1]["positions_angstrom"][1][0] = json!(exact);
    for frame in structure["frames"].as_array_mut().unwrap() {
        for field in ["positions_angstrom", "occupancy", "b_factor"] {
            frame[field].as_array_mut().unwrap().swap(0, 1);
        }
    }
    structure["frames"][0]["positions_angstrom"][0] = Value::Null;
    structure["frames"][1]["id"] = json!("custom-frame");
    structure["id"] = json!("custom-record");
    data["active_frame"] = json!("custom-frame");
    data["active_record"] = json!("custom-record");
    container::write(&path, &data).unwrap();

    let mut reopened = app();
    reopened.open_session(&path).unwrap();
    let mol = reopened.mol.as_ref().unwrap();
    assert_eq!(mol.selected, [false, true]);
    assert_eq!(mol.visible, [false, true]);
    assert_eq!(mol.color[1], [0.1, 0.2, 0.3]);
    assert_eq!(
        mol.representation_masks[0].as_deref(),
        Some(&[false, true][..])
    );
    assert_eq!(reopened.sel_store.get("carbon").unwrap(), &[false, true]);
    assert_eq!([reopened.measure.a, reopened.measure.b], [Some(1), Some(0)]);
    let separation = reopened.named_measurements["separation"];
    assert_eq!(separation, Measurement::Distance([1, 0]));
    assert_eq!(
        reopened.measurement_value(separation).unwrap().to_bits(),
        exact.to_bits()
    );
    assert!(reopened.history.is_empty());
    assert!(reopened.overlay().is_some());
    assert!(reopened.style.lines);
    assert_eq!(reopened.cam.axes, viewer.cam.axes);
    assert_eq!(reopened.cam.target, viewer.cam.target);
    assert_eq!(reopened.cam.zoom, viewer.cam.zoom);
    assert_eq!(reopened.cam.pan, viewer.cam.pan);
    let structure = reopened.active_structure().unwrap();
    let first = structure
        .topology()
        .atom_index(structure.topology().atoms()[0].key())
        .unwrap();
    assert_eq!(structure.provenance().model_numbers(), &[Some(1), Some(2)]);
    assert_eq!(structure.frames()[0].position(first), None);
    assert_eq!(
        structure.frames()[1].position(first).unwrap()[0].to_bits(),
        exact.to_bits()
    );
    assert_eq!(structure.frames()[1].occupancy(first), Some(0.5));
    assert_eq!(structure.frames()[1].b_factor(first), Some(20.0));
    assert_eq!(
        structure.frames()[1].unit_cell().unwrap().angles_degrees(),
        [90.0, 91.0, 92.0]
    );

    reopened.save_session(&path, false).unwrap();
    let data = payload(&path);
    assert_eq!(data["active_record"], "custom-record");
    assert_eq!(data["active_frame"], "custom-frame");
    assert_eq!(data["records"][0]["atoms"][0]["id"], "atom-2");
    reopened.activate_record(0, 0).unwrap();
    assert!(
        reopened
            .measurement_value(separation)
            .unwrap_err()
            .contains("coordinates missing")
    );
    assert_eq!(reopened.named_measurements["separation"], separation);
}

#[test]
fn bad_references_and_versions_do_not_change_the_view() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bad.axmol");
    let mut viewer = app();
    viewer.load_text(MODELS, ImportFormat::Pdb, "saved.pdb");
    viewer.save_session(&path, false).unwrap();
    let good = payload(&path);
    viewer.load_text(SDF, ImportFormat::Sdf, "current.sdf");
    viewer.activate_record(1, 0).unwrap();
    for (pointer, value, message) in [
        ("/schema_major", json!(2), "unsupported session schema"),
        (
            "/required_features",
            json!(["unknown"]),
            "unsupported required session features",
        ),
        ("/active_frame", json!("missing"), "unknown active frame"),
        (
            "/records/0/atoms/1/id",
            json!("atom-1"),
            "duplicate atom ID",
        ),
        ("/view/measure/0", json!("missing"), "unknown view atom ID"),
        (
            "/view/named_selections",
            json!({"bad": ["missing"]}),
            "unknown view atom ID",
        ),
    ] {
        let mut data = good.clone();
        *data.pointer_mut(pointer).unwrap() = value;
        container::write(&path, &data).unwrap();
        assert!(viewer.open_session(&path).unwrap_err().contains(message));
        let file = viewer.loaded.as_ref().unwrap();
        assert_eq!(file.name, "current.sdf");
        assert_eq!(file.active, Some((1, 0)));
    }
    let mut future = good;
    future["schema_minor"] = json!(SCHEMA_MINOR + 1);
    future["notes"] = json!({"nested": ["unknown optional data"]});
    container::write(&path, &future).unwrap();
    let original = fs::read(&path).unwrap();
    assert!(viewer.open_session(&path).unwrap().contains("read-only"));
    viewer.activate_record(0, 1).unwrap();
    let other = dir.path().join("other.axmol");
    for destination in [&path, &other] {
        assert!(
            viewer
                .save_session(destination, false)
                .unwrap_err()
                .contains("read-only")
        );
    }
    assert_eq!(fs::read(path).unwrap(), original);
    assert!(!other.exists());
}

#[test]
fn invalid_named_measurements_leave_the_active_session_intact() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("named.axmol");
    let mut viewer = app();
    viewer.load_text(MODELS, ImportFormat::Pdb, "models.pdb");
    viewer
        .measurement_command("measure", &["gap", "distance", "0", "1"])
        .unwrap();
    viewer.save_session(&path, false).unwrap();
    let original = payload(&path);
    for (pointer, value, message) in [
        ("/required_features", json!([]), "required features"),
        (
            "/schema_minor",
            json!(0),
            "unsupported required session features",
        ),
        (
            "/view/named_measurements/gap/atoms/1",
            json!("missing"),
            "unknown view atom ID",
        ),
        (
            "/view/named_measurements/gap/atoms",
            json!(["atom-1"]),
            "invalid length",
        ),
    ] {
        let mut data = original.clone();
        *data.pointer_mut(pointer).unwrap() = value;
        container::write(&path, &data).unwrap();
        assert!(viewer.open_session(&path).unwrap_err().contains(message));
        assert_eq!(
            viewer.named_measurements["gap"],
            Measurement::Distance([0, 1])
        );
        assert!(!viewer.history.is_empty());
    }
}

#[test]
fn gro_session_uses_schema_1_2_and_restores_the_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("snapshot.axmol");
    let gro = include_str!("../../../axmol-io/tests/fixtures/snapshot.gro");
    let mut viewer = app();
    viewer.load_text(gro, ImportFormat::Gro, "snapshot.gro");
    assert!(viewer.style.water_dots);
    viewer.save_session(&path, false).unwrap();
    let data = payload(&path);
    assert_eq!(data["schema_minor"], 7);
    assert_eq!(
        data["required_features"],
        json!(["gro_records", "water_dots"])
    );
    let mut reopened = app();
    reopened.open_session(&path).unwrap();
    assert!(reopened.style.water_dots);

    viewer.run_command("hide water_dots");
    viewer.save_session(&path, false).unwrap();
    assert_eq!(payload(&path)["schema_minor"], 2);
    assert_eq!(payload(&path)["required_features"], json!(["gro_records"]));
    viewer
        .measurement_command("measure", &["gap", "distance", "0", "1"])
        .unwrap();
    viewer.save_session(&path, false).unwrap();
    let data = payload(&path);
    assert_eq!(
        data["required_features"],
        json!(["named_measurements", "gro_records"])
    );
    assert_eq!(data["records"][0]["format"], "gro");
    let mut reopened = app();
    reopened.open_session(&path).unwrap();
    assert_eq!(
        reopened.named_measurements["gap"],
        Measurement::Distance([0, 1])
    );
    assert_eq!(reopened.mol.as_ref().unwrap().atoms[1].pos, [0.5, 0.0, 0.0]);
    let structure = |app: &AxmolApp| {
        app.loaded.as_ref().unwrap().result.structures()[0].frames()[0].unit_cell()
    };
    assert_eq!(structure(&viewer), structure(&reopened));
    let mut broken = data;
    broken["required_features"] = json!(["named_measurements"]);
    container::write(&path, &broken).unwrap();
    assert!(
        reopened
            .open_session(&path)
            .unwrap_err()
            .contains("GRO records")
    );
    assert_eq!(reopened.mol.as_ref().unwrap().atoms[1].pos, [0.5, 0.0, 0.0]);
}

const WATER_GRO: &str = include_str!("../../../axmol-io/tests/fixtures/water-topology.gro");
const WATER_XTC: &[u8] = include_bytes!("../../../axmol-io/tests/fixtures/water-trajectory.xtc");

#[test]
fn linked_xtc_keeps_frame_identity_and_view_when_moved() {
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("original");
    fs::create_dir_all(original.join("sessions")).unwrap();
    let source = original.join("water trajectory.xtc");
    let session = original.join("sessions/water linked.axmol");
    fs::write(&source, WATER_XTC).unwrap();
    let mut viewer = app();
    viewer.load_text(WATER_GRO, ImportFormat::Gro, "water.gro");
    viewer.attach_trajectory(&source).unwrap();
    viewer.activate_record(0, 1).unwrap();
    viewer
        .sel_store
        .define("oxygen", (0..12).map(|i| i == 0).collect());
    viewer
        .measurement_command("measure", &["gap", "distance", "0", "1"])
        .unwrap();
    viewer.run_command(&format!(
        "save_session --external-xtc \"{}\"",
        session.display()
    ));

    let data = payload(&session);
    assert_eq!(data["schema_minor"], 7);
    assert_eq!(
        data["required_features"],
        json!([
            "named_measurements",
            "gro_records",
            "external_xtc",
            "water_dots"
        ])
    );
    assert_eq!(data["active_frame"], "frame-2");
    assert_eq!(data["records"][0]["frames"].as_array().unwrap().len(), 1);
    assert_eq!(
        data["external_xtc"],
        json!([{
            "record": "record-1",
            "path": "../water trajectory.xtc",
            "sha256": "8b6137720ae2e9c4cd895703b6ef4d65183f5640da6cf63f90d54d487196b261",
            "frame_count": 3,
            "atom_order": "source_atom_order_v1"
        }])
    );

    let moved = dir.path().join("moved");
    fs::rename(&original, &moved).unwrap();
    let mut viewer = app();
    let moved_session = moved.join("sessions/water linked.axmol");
    viewer.open_session(&moved_session).unwrap();
    let file = viewer.loaded.as_ref().unwrap();
    assert_eq!(file.active, Some((0, 1)));
    let structure = &file.result.structures()[0];
    assert!(structure.frames().is_empty());
    assert_eq!(structure.xtc_source().unwrap().steps(), &[10, 20, 30]);
    assert_eq!(structure.load_frame(1).unwrap().time_ps(), Some(2.5));
    let gap = viewer.named_measurements["gap"];
    assert_eq!(viewer.measurement_value(gap), Ok(2.0));
    assert!(viewer.sel_store.get("oxygen").unwrap()[0]);
    assert_eq!(
        viewer
            .sel_store
            .get("oxygen")
            .unwrap()
            .iter()
            .filter(|&&set| set)
            .count(),
        1
    );

    viewer.activate_record(0, 2).unwrap();
    let copy = moved.join("copy.axmol");
    viewer.save_session(&copy, true).unwrap();
    assert_eq!(payload(&copy)["active_frame"], "frame-3");
    assert_eq!(
        payload(&copy)["external_xtc"][0]["path"],
        "water trajectory.xtc"
    );
    viewer.save_session(&copy, false).unwrap();
    assert_eq!(
        payload(&copy)["required_features"],
        json!(["named_measurements", "gro_records", "water_dots"])
    );
    fs::remove_file(moved.join("water trajectory.xtc")).unwrap();
    viewer.open_session(&copy).unwrap();
    assert_eq!(viewer.loaded.as_ref().unwrap().active, Some((0, 2)));
}

#[test]
fn invalid_linked_sources_do_not_replace_the_current_workspace_or_session() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("water.xtc");
    let session = dir.path().join("linked.axmol");
    fs::write(&source, WATER_XTC).unwrap();
    let mut viewer = app();
    viewer.load_text(WATER_GRO, ImportFormat::Gro, "water.gro");
    viewer.attach_trajectory(&source).unwrap();
    viewer.activate_record(0, 1).unwrap();
    viewer.save_session(&session, true).unwrap();
    let original = fs::read(&session).unwrap();
    fs::rename(&source, dir.path().join("old.xtc")).unwrap();
    assert!(
        viewer
            .open_session(&session)
            .unwrap_err()
            .contains("water.xtc")
    );
    let mut changed = WATER_XTC.to_vec();
    // Change an unused XDR padding byte so frame headers and decoded coordinates still match.
    *changed.last_mut().unwrap() ^= 1;
    fs::write(&source, changed).unwrap();
    assert!(
        viewer
            .open_session(&session)
            .unwrap_err()
            .contains("SHA-256 differs")
    );
    assert!(
        viewer
            .save_session(&session, true)
            .unwrap_err()
            .contains("path was replaced")
    );
    assert_eq!(fs::read(&session).unwrap(), original);

    let data = payload(&session);
    for (pointer, value, message) in [
        (
            "/schema_minor",
            json!(2),
            "unsupported required session features",
        ),
        (
            "/external_xtc/0/path",
            json!("/tmp/water.xtc"),
            "invalid relative XTC path",
        ),
        (
            "/external_xtc/0/path",
            json!("C:\\water.xtc"),
            "invalid relative XTC path",
        ),
        (
            "/external_xtc/0/frame_count",
            json!(4),
            "frame count differs",
        ),
    ] {
        let mut broken = data.clone();
        *broken.pointer_mut(pointer).unwrap() = value;
        container::write(&session, &broken).unwrap();
        assert!(viewer.open_session(&session).unwrap_err().contains(message));
    }
    fs::write(&source, WATER_XTC).unwrap();
    let mut broken = data;
    broken["active_frame"] = json!("frame-4");
    container::write(&session, &broken).unwrap();
    assert!(
        viewer
            .open_session(&session)
            .unwrap_err()
            .contains("unknown active frame")
    );
    assert_eq!(viewer.loaded.as_ref().unwrap().active, Some((0, 1)));
    assert_eq!(viewer.mol.as_ref().unwrap().atoms[1].pos[0], 2.0);
}

#[test]
fn links_a_trajectory_larger_than_the_inline_session_budget() {
    use std::fmt::Write as _;
    use std::io::{BufWriter, Write as _};

    const ATOMS: i32 = 4096;
    const FRAMES: i32 = 2049;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("large.xtc");
    let mut gro = format!("Indexed trajectory\n{ATOMS}\n");
    for i in 1..=ATOMS {
        writeln!(gro, "{i:5}SOL     OW{i:5}   0.000   0.000   0.000").unwrap();
    }
    gro.push_str("0.0 0.0 0.0\n");
    let mut output = BufWriter::new(fs::File::create(&path).unwrap());
    for step in 0..FRAMES {
        for word in [1995, ATOMS, step, 0] {
            output.write_all(&word.to_be_bytes()).unwrap();
        }
        output.write_all(&[0; 36]).unwrap();
        // All absolute coordinate triplets have a radix of one and no delta runs.
        for word in [
            ATOMS,
            1000.0_f32.to_bits().cast_signed(),
            step,
            0,
            0,
            step,
            0,
            0,
            9,
            1024,
        ] {
            output.write_all(&word.to_be_bytes()).unwrap();
        }
        output.write_all(&[0; 1024]).unwrap();
    }
    output.flush().unwrap();
    let mut viewer = app();
    viewer.load_text(&gro, ImportFormat::Gro, "large.gro");
    viewer.attach_trajectory(&path).unwrap();
    let last = usize::try_from(FRAMES - 1).unwrap();
    viewer.activate_record(0, last).unwrap();
    let session = dir.path().join("large.axmol");
    assert!(
        viewer
            .save_session(&session, false)
            .unwrap_err()
            .contains("128 MiB")
    );
    viewer.save_session(&session, true).unwrap();
    assert!(fs::metadata(&session).unwrap().len() < 1024 * 1024);
    let mut viewer = app();
    viewer.open_session(&session).unwrap();
    assert_eq!(viewer.loaded.as_ref().unwrap().active, Some((0, last)));
    assert_eq!(viewer.mol.as_ref().unwrap().atoms[0].pos, [20.48, 0.0, 0.0]);
}

#[test]
fn restores_amber_netcdf_time_and_cell_without_the_original_files() {
    let dir = tempfile::tempdir().unwrap();
    let topology = dir.path().join("water.gro");
    let source = dir.path().join("water.NC");
    let session = dir.path().join("water.axmol");
    fs::write(
        &topology,
        include_bytes!("../../../axmol-io/tests/fixtures/water-topology.gro"),
    )
    .unwrap();
    fs::write(
        &source,
        include_bytes!("../../../axmol-io/tests/fixtures/water-trajectory.nc"),
    )
    .unwrap();
    let mut viewer = app();
    viewer.load_path(&topology).unwrap();
    viewer.attach_trajectory(&source).unwrap();
    viewer.activate_record(0, 1).unwrap();
    let before = viewer.active_frame().unwrap();
    let expected_cell = before.unit_cell();
    assert!(expected_cell.is_some());
    assert_eq!(before.time_ps(), Some(2.5));
    viewer.save_session(&session, false).unwrap();
    drop(viewer);
    fs::remove_file(topology).unwrap();
    fs::remove_file(source).unwrap();

    let mut restored = app();
    restored.open_session(&session).unwrap();
    assert_eq!(restored.loaded.as_ref().unwrap().active, Some((0, 1)));
    let frame = restored.active_frame().unwrap();
    assert_eq!(frame.time_ps(), Some(2.5));
    assert_eq!(frame.unit_cell(), expected_cell);
    restored.activate_record(0, 2).unwrap();
    assert_eq!(restored.active_frame().unwrap().time_ps(), Some(5.0));
}

#[test]
fn object_tree_session_restores_ids_visibility_colors_and_inactive_styles() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scene.axmol");
    let input = dir.path().join("extra.xyz");
    fs::write(&input, "1\noxygen\nO 3 0 0\n").unwrap();
    let mut viewer = app();
    viewer.load_text(MODELS, ImportFormat::Pdb, "models.pdb");
    viewer.append_path(&input).unwrap();
    for command in [
        "scene group Complex",
        "scene move 1 3",
        "scene move 2 3",
        "scene before 2 1",
        "scene rename 1 Receptor",
        "scene hide 1",
        "scene color 1 cyan",
        "scene repr 1 show lines",
    ] {
        viewer.run_command(command);
    }
    viewer.save_session(&path, false).unwrap();
    let scene = payload(&path);
    assert_eq!(scene["schema_minor"], 6);
    assert_eq!(scene["required_features"], json!(["object_tree"]));
    assert_eq!(scene["active_source"], 2);
    fs::remove_file(input).unwrap();

    let mut restored = app();
    restored.open_session(&path).unwrap();
    let left = &restored.other_objects[0];
    assert_eq!(left.file.node, 1);
    assert!(left.style.lines);
    assert_eq!(left.molecule.color[0], crate::named_color("cyan").unwrap());
    assert_eq!(restored.loaded.as_ref().unwrap().node, 2);
    assert!(!restored.object_tree.visible(1));
    assert!(restored.object_tree.visible(2));
    assert_eq!(
        restored
            .object_tree
            .sort_rows()
            .into_iter()
            .map(|(_, node)| node.id)
            .collect::<Vec<_>>(),
        [3, 2, 1]
    );
    assert_eq!(restored.object_tree.node(1).unwrap().name, "Receptor");

    let mut corrupt = scene;
    let group = corrupt["tree"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|node| node["id"] == 3)
        .unwrap();
    group["parent"] = json!(3);
    container::write(&path, &corrupt).unwrap();
    assert!(
        restored
            .open_session(&path)
            .unwrap_err()
            .contains("parent group")
    );
    assert_eq!(restored.loaded.as_ref().unwrap().node, 2);
    assert_eq!(restored.object_tree.node(1).unwrap().name, "Receptor");
}

#[test]
fn viewport_appearance_survives_append_focus_and_session_restore() {
    let mut viewer = app();
    assert_eq!(viewer.style.specular, 0.0);
    viewer.load_text(MODELS, ImportFormat::Pdb, "models.pdb");
    let folder = tempfile::tempdir().unwrap();
    let source = folder.path().join("second.xyz");
    fs::write(&source, "1\nsecond\nC 0 0 0\n").unwrap();
    viewer.run_command("lighting classic");
    assert_eq!(viewer.style.specular, 1.0);
    viewer.run_command("lighting soft");
    viewer.run_command("set ambient 0.65");
    viewer.run_command("background #203040");
    viewer.run_command("background NaN 0 0");
    assert_eq!(crate::raster::to_u8(viewer.style.background), [32, 48, 64]);
    viewer.run_command(&format!("append \"{}\"", source.display()));
    assert_eq!(viewer.loaded.as_ref().unwrap().node, 2);
    assert_eq!(viewer.style.ambient, 0.65);
    assert_eq!(viewer.style.specular, 0.0);
    assert_eq!(crate::raster::to_u8(viewer.style.background), [32, 48, 64]);
    viewer.run_command("scene focus 1");
    assert_eq!(viewer.loaded.as_ref().unwrap().node, 1);
    assert_eq!(crate::raster::to_u8(viewer.style.background), [32, 48, 64]);
    assert_eq!(viewer.style.ambient, 0.65);
    let path = folder.path().join("appearance.axmol");
    viewer.session_command(SessionCommand::Save(&path)).unwrap();
    let mut restored = app();
    restored
        .session_command(SessionCommand::Open(&path))
        .unwrap();
    assert_eq!(restored.style.ambient, 0.65);
    assert_eq!(restored.style.specular, 0.0);
    assert_eq!(
        crate::raster::to_u8(restored.style.background),
        [32, 48, 64]
    );
}
