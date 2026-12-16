#![allow(
    clippy::float_cmp,
    reason = "session recovery must preserve floating-point values exactly"
)]

use std::{fs, sync::Arc};

use axmol_io::ImportFormat;
use serde_json::{Value, json};

use super::*;
use crate::labels::LabelContent;

const SDF: &str = include_str!("../../../../../axmol-io/tests/fixtures/ligands/records.sdf");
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
    serde_json::from_slice(&container::read(path, &Cancellation::default()).unwrap()).unwrap()
}

#[test]
fn label_offsets_follow_surviving_groups_and_restore_persistent_ids() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("label-offsets.axmol");
    let mut viewer = app();
    viewer.load_text(MODELS, ImportFormat::Pdb, "frames.pdb");
    viewer.save_session(&path, false).unwrap();
    viewer.open_session(&path).unwrap();
    viewer.run_command("label name");
    viewer.run_command("label residues");
    viewer.run_command("label move #1 name 5 -4");
    viewer.run_command("label move #1:1:0 residue 103 -80");
    viewer.run_command("label move #1:1:0 chain 7 3");
    viewer.run_command("label move #1:1:0 atom 4 9");
    viewer.run_command("label move #1:1:1 selection-atom 10 15");
    viewer.run_command("label move #1:1:0 atom NaN 5");
    assert_eq!(viewer.saved_selection.label_offsets.len(), 5);
    viewer.run_command("remove name C1");
    assert_eq!(viewer.saved_selection.label_offsets.len(), 4);
    assert_eq!(viewer.mol.as_ref().unwrap().atoms[0].name, "C2");
    viewer.save_session(&path, false).unwrap();
    let saved = payload(&path);
    assert_eq!(saved["schema_minor"], LABEL_OFFSETS_MINOR);
    let offsets = saved["label_offsets"].as_array().unwrap();
    assert!(offsets.iter().any(|row| row["kind"] == "residue"
        && row["member"]["id"] == "residue-1"
        && row["offset"] == json!([103.0, -80.0])));
    assert!(offsets.iter().any(|row| row["kind"] == "selection-atom"
        && row["member"]["id"] == "atom-1"
        && row["offset"] == json!([10.0, 15.0])));

    let mut reopened = app();
    reopened.open_session(&path).unwrap();
    reopened.save_session(&path, false).unwrap();
    assert_eq!(payload(&path)["label_offsets"], saved["label_offsets"]);

    let mut invalid = saved;
    invalid["label_offsets"][1]["member"]["id"] = json!("missing");
    container::write(&path, &invalid).unwrap();
    assert!(
        reopened
            .open_session(&path)
            .unwrap_err()
            .contains("unknown label offset member")
    );
    assert_eq!(reopened.saved_selection.label_offsets.len(), 4);
}

#[test]
fn text_atom_labels_round_trip_with_saved_evaluation_and_legacy_fields() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("text-labels.axmol");
    let mut viewer = app();
    viewer.load_text(MODELS, ImportFormat::Pdb, "frames.pdb");
    viewer.run_command("select name C1");
    viewer.run_command("label element, sele");
    viewer.run_command(r#"label name C2, "%.1f" % b"#);
    viewer.run_command("frame 2");
    viewer.run_command("select name C2");
    viewer.run_command("hide labels, sele");
    viewer.run_command("unselect");
    viewer.save_session(&path, false).unwrap();
    let saved = payload(&path);
    assert_eq!(saved["schema_minor"], LABEL_TEXT_MINOR);
    assert_eq!(
        saved["required_features"],
        json!([OBJECT_TREE, SELECTION_STATE, LABEL_TEXT])
    );
    assert_eq!(saved["atom_labels"][0]["label"]["content"], "element");
    assert_eq!(
        saved["atom_labels"][1]["label"],
        json!({"content":{"text":"10.0"},"hidden":true})
    );

    let mut reopened = app();
    reopened.open_session(&path).unwrap();
    assert_eq!(reopened.selection_count(), 0);
    reopened.save_session(&path, false).unwrap();
    assert_eq!(payload(&path)["atom_labels"], saved["atom_labels"]);

    let mut invalid = saved;
    invalid["atom_labels"][1]["label"]["content"]["text"] = json!("");
    container::write(&path, &invalid).unwrap();
    assert!(
        reopened
            .open_session(&path)
            .unwrap_err()
            .contains("invalid atom label text length")
    );
}

#[test]
fn label_styles_round_trip_with_and_without_scene_measurements() {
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
    for with_measurements in [false, true] {
        if with_measurements {
            viewer
                .measurement_command("measure", &["gap", "distance", "#1:0", "#1:1"])
                .unwrap();
        }
        viewer.save_session(&path, false).unwrap();
        let saved = payload(&path);
        let mut features = vec![OBJECT_TREE, LABEL_STYLE];
        if with_measurements {
            features.push(SCENE_MEASUREMENTS);
        }
        assert_eq!(saved["schema_minor"], LABEL_STYLE_MINOR);
        assert_eq!(saved["required_features"], json!(features));
        let mut reopened = app();
        reopened.open_session(&path).unwrap();
        assert_eq!(reopened.object_tree.node(1).unwrap().label_style, style);
        assert!(reopened.object_tree.node(1).unwrap().label);
        assert_eq!(
            reopened.scene_measurements.contains_key("gap"),
            with_measurements
        );
        reopened.run_command("scene label 2 style reset");
        assert!(
            reopened
                .object_tree
                .node(1)
                .unwrap()
                .label_style
                .is_default()
        );
        reopened.run_command("scene undo");
        assert_eq!(reopened.object_tree.node(1).unwrap().label_style, style);
    }
    viewer.run_command("scene label 2 style reset");
    viewer.save_session(&path, false).unwrap();
    assert_eq!(payload(&path)["schema_minor"], SCENE_MEASUREMENTS_MINOR);
    viewer.open_session(&path).unwrap();
    assert!(viewer.object_tree.node(1).unwrap().label_style.is_default());
}

#[test]
fn label_background_round_trips_and_can_be_cleared() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("labels.axmol");
    let mut viewer = app();
    viewer.run_command("label residues, #1");
    viewer.save_session(&path, false).unwrap();
    assert_eq!(payload(&path)["schema_minor"], LABEL_CONTENT_MINOR);
    viewer.open_session(&path).unwrap();
    assert_eq!(
        viewer.object_tree.node(1).unwrap().label_style.background,
        None
    );

    viewer.run_command("label style background 0.25 0.5 0.75, #1");
    viewer.save_session(&path, false).unwrap();
    let saved = payload(&path);
    assert_eq!(saved["schema_minor"], LABEL_BACKGROUND_MINOR);
    assert_eq!(
        saved["required_features"],
        json!([OBJECT_TREE, LABEL_CONTENT, LABEL_STYLE, LABEL_BACKGROUND])
    );
    assert_eq!(
        saved["tree"][0]["label_style"]["background"],
        json!([0.25, 0.5, 0.75])
    );
    viewer.open_session(&path).unwrap();
    let background = Some([0.25, 0.5, 0.75]);
    assert_eq!(
        viewer.object_tree.node(1).unwrap().label_style.background,
        background
    );
    viewer.run_command("label style background none, #1");
    assert_eq!(
        viewer.object_tree.node(1).unwrap().label_style.background,
        None
    );
    viewer.save_session(&path, false).unwrap();
    assert_eq!(payload(&path)["schema_minor"], LABEL_CONTENT_MINOR);
    viewer.run_command("scene undo");
    assert_eq!(
        viewer.object_tree.node(1).unwrap().label_style.background,
        background
    );

    let mut invalid = saved;
    invalid["required_features"] = json!([OBJECT_TREE, LABEL_CONTENT, LABEL_STYLE]);
    container::write(&path, &invalid).unwrap();
    assert!(
        viewer
            .open_session(&path)
            .unwrap_err()
            .contains("required features")
    );
    assert_eq!(
        viewer.object_tree.node(1).unwrap().label_style.background,
        background
    );
}

#[test]
fn molecular_labels_round_trip_as_scene_state_and_clear_with_undo() {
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
    assert!(viewer.saved_selection.labels.is_empty());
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
fn row_display_controls_save_hidden_labels_and_surface_overrides() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("display.axmol");
    let mut viewer = app();
    viewer.run_command("label residues, #1");
    viewer.run_command("show surface, #1");
    viewer.run_command("hide labels, #1");
    viewer.save_session(&path, false).unwrap();
    let saved = payload(&path);
    assert_eq!(saved["schema_minor"], DISPLAY_CONTROLS_MINOR);
    assert_eq!(
        saved["required_features"],
        json!([OBJECT_TREE, LABEL_CONTENT, DISPLAY_CONTROLS])
    );
    assert_eq!(saved["tree"][0]["labels_hidden"], true);
    assert_eq!(saved["tree"][0]["representations"]["surface"], true);
    viewer.open_session(&path).unwrap();
    assert!(viewer.object_tree.node(1).unwrap().labels_hidden);
    assert!(viewer.style.surface);
    viewer.run_command("show labels, #1");
    let node = viewer.object_tree.node(1).unwrap();
    assert!(!node.labels_hidden);
    assert_eq!(node.label_content, Some(LabelContent::Residues));
}

#[test]
fn saved_scene_selection_and_labels_restore_across_sources_without_current_selection() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("saved-selection.axmol");
    let structure = "2\nlabelled\nC -1 0 0\nO 1 0 0\n";
    let mut viewer = app();
    viewer.load_text(structure, ImportFormat::Xyz, "left.xyz");
    viewer
        .append_result(
            axmol_io::import_text(ImportFormat::Xyz, structure).unwrap(),
            "right.xyz".into(),
        )
        .unwrap();
    for command in [
        "select sele, elem O",
        "label element, sele",
        "sele save pocket",
        "unselect",
    ] {
        viewer.run_command(command);
    }
    assert_eq!(viewer.selection_count(), 0);
    assert_eq!(viewer.saved_selection.labels.len(), 2);
    viewer.save_session(&path, false).unwrap();
    let saved = payload(&path);
    assert_eq!(saved["schema_minor"], SELECTION_STATE_MINOR);
    assert_eq!(
        saved["required_features"],
        json!([OBJECT_TREE, SELECTION_STATE])
    );
    assert_eq!(
        saved["saved_selections"]["pocket"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(saved["atom_labels"][0]["target"]["atom"], "atom-2");
    viewer.open_session(&path).unwrap();
    assert_eq!(viewer.selection_count(), 0);
    viewer.run_command("select pocket");
    assert_eq!(viewer.selection_count(), 2);
    for atom in viewer.selected_atoms() {
        assert_eq!(
            viewer.saved_selection.label(atom).unwrap().content,
            crate::saved_selection::AtomLabelContent::Field(LabelContent::Element)
        );
    }
    viewer.run_command("label clear, #1");
    assert_eq!(viewer.saved_selection.labels.len(), 1);
    viewer.run_command("scene undo");
    assert_eq!(viewer.saved_selection.labels.len(), 2);
    viewer.run_command("sele delete pocket");
    assert!(viewer.saved_selection.saved.is_empty());
    viewer.run_command("scene undo");
    assert!(viewer.saved_selection.saved.contains_key("pocket"));
    viewer.run_command("scene delete 1");
    assert_eq!(viewer.saved_selection.saved["pocket"].len(), 1);
    assert_eq!(viewer.saved_selection.labels.len(), 1);

    let mut invalid = saved;
    invalid["atom_labels"][0]["target"]["atom"] = json!("missing");
    container::write(&path, &invalid).unwrap();
    assert!(
        viewer
            .open_session(&path)
            .unwrap_err()
            .contains("unknown selection atom")
    );
    assert_eq!(viewer.saved_selection.saved["pocket"].len(), 1);
}

#[test]
fn scene_measurements_round_trip_by_source_record_and_atom() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scene.axmol");
    let right = dir.path().join("models.pdb");
    fs::write(&right, MODELS).unwrap();
    let mut viewer = app();
    viewer.load_text(
        "1\nfirst\nC -3 0 0\n1\nsecond\nC -10 0 0\n",
        ImportFormat::Xyz,
        "left.xyz",
    );
    viewer.append_path(&right).unwrap();
    viewer
        .measurement_command("measure", &["gap", "distance", "#1:0", "#2:1"])
        .unwrap();
    let distance =
        |viewer: &AxmolApp| viewer.scene_measurement_value(viewer.scene_measurements["gap"]);
    assert!((distance(&viewer).unwrap() - 4.42).abs() < 1e-12);
    viewer.activate_record(0, 1).unwrap();
    assert!((distance(&viewer).unwrap() - 5.84).abs() < 1e-12);
    viewer.run_command("scene focus 1");
    viewer.activate_record(1, 0).unwrap();
    assert!(distance(&viewer).unwrap_err().contains("display record 1"));
    viewer.save_session(&path, false).unwrap();
    let saved = payload(&path);
    assert_eq!(saved["schema_minor"], SCENE_MEASUREMENTS_MINOR);
    assert_eq!(
        saved["required_features"],
        json!([OBJECT_TREE, SCENE_MEASUREMENTS])
    );
    assert_eq!(
        saved["scene_measurements"]["gap"],
        json!({
            "kind": "distance",
            "atoms": [
                {"source": 1, "record": "record-1", "atom": "atom-1"},
                {"source": 2, "record": "record-1", "atom": "atom-2"},
            ]
        })
    );
    fs::remove_file(right).unwrap();
    let mut reopened = app();
    reopened.open_session(&path).unwrap();
    assert!(
        distance(&reopened)
            .unwrap_err()
            .contains("display record 1")
    );
    reopened.activate_record(0, 0).unwrap();
    assert!((distance(&reopened).unwrap() - 5.84).abs() < 1e-12);

    for (field, invalid) in [
        ("source", json!(900)),
        ("record", json!("unknown-record")),
        ("atom", json!("unknown-atom")),
    ] {
        let mut tampered = saved.clone();
        tampered["scene_measurements"]["gap"]["atoms"][0][field] = invalid;
        container::write(&path, &tampered).unwrap();
        let error = reopened.open_session(&path).unwrap_err();
        assert!(
            error.contains(&format!("unknown measurement {field}")),
            "{error}"
        );
        assert!((distance(&reopened).unwrap() - 5.84).abs() < 1e-12);
    }
    reopened.run_command("measure delete scene gap");
    reopened.save_session(&path, false).unwrap();
    assert_eq!(payload(&path)["schema_minor"], OBJECT_TREE_MINOR);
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

    viewer.run_command("select all");
    viewer.run_command("color element, sele");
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
fn bond_display_round_trips_per_object_and_legacy_sessions_use_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bonds.axmol");
    let input = dir.path().join("extra.xyz");
    fs::write(&input, "1\noxygen\nO 3 0 0\n").unwrap();
    let mut viewer = app();
    viewer.load_text(MODELS, ImportFormat::Pdb, "models.pdb");
    viewer.save_session(&path, false).unwrap();
    let old = payload(&path);
    assert_eq!(old["schema_minor"], 0);
    assert!(old.get("bond_display").is_none());

    for command in [
        "set bond_valence symmetric",
        "set aromatic_style solid",
        "set bond_spacing 1.5",
        "set bond_spacing 4",
    ] {
        viewer.run_command(command);
    }
    let settings = viewer.style.bond_display;
    assert_eq!(settings.valence, crate::scene::BondValence::Symmetric);
    assert_eq!(settings.aromatic, crate::scene::AromaticStyle::Solid);
    assert_eq!(settings.spacing, 1.5);
    viewer.save_session(&path, false).unwrap();
    let mut encoded = payload(&path);
    assert_eq!(encoded["schema_minor"], BOND_DISPLAY_MINOR);
    assert_eq!(encoded["required_features"], json!([BOND_DISPLAY]));
    viewer.open_session(&path).unwrap();
    assert_eq!(viewer.style.bond_display, settings);
    viewer.append_path(&input).unwrap();
    assert_eq!(viewer.style.bond_display, settings);
    viewer.run_command("unset bond_valence");
    viewer.run_command("unset aromatic_style");
    viewer.run_command("unset bond_spacing");
    assert_eq!(viewer.style.bond_display, BondDisplay::default());
    viewer.save_session(&path, false).unwrap();
    let data = payload(&path);
    assert_eq!(data["schema_minor"], OBJECT_TREE_MINOR);
    let first_object = data["sources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|source| source["id"] == 1)
        .unwrap();
    assert_eq!(first_object["state"]["schema_minor"], BOND_DISPLAY_MINOR);
    viewer.open_session(&path).unwrap();
    assert_eq!(viewer.other_objects[0].style.bond_display, settings);
    assert_eq!(viewer.style.bond_display, BondDisplay::default());

    encoded["bond_display"]["spacing"] = json!(4.0);
    container::write(&path, &encoded).unwrap();
    assert!(
        viewer
            .open_session(&path)
            .unwrap_err()
            .contains("bond display")
    );
    container::write(&path, &old).unwrap();
    viewer.open_session(&path).unwrap();
    assert_eq!(viewer.style.bond_display, BondDisplay::default());
}

#[test]
fn bond_appearance_commands_undo_and_restore_the_target_object() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("appearance.axmol");
    let input = dir.path().join("extra.xyz");
    fs::write(&input, "1\noxygen\nO 3 0 0\n").unwrap();
    let mut viewer = app();
    viewer.load_text(MODELS, ImportFormat::Pdb, "models.pdb");
    viewer.append_path(&input).unwrap();
    for command in [
        "set valence, 0, #1",
        "set valence_mode, 1, #1",
        "set valence_size, 0.1, #1",
        "set stick_valence_scale, 1.25, #1",
        "set line_color, cyan, #1",
    ] {
        viewer.run_command(command);
    }
    let custom = viewer.other_objects[0].style.bond_appearance;
    assert_eq!(
        custom,
        BondAppearance {
            stick_valence_scale: 1.25,
            line_color: Some([0.0, 1.0, 1.0]),
            line_valence_mode: crate::scene::LineValenceMode::Offset,
            line_valence_size: 0.1,
        }
    );
    assert_eq!(
        viewer.other_objects[0].style.bond_display.valence,
        crate::scene::BondValence::Off
    );
    assert_eq!(viewer.style.bond_appearance, BondAppearance::default());
    viewer.run_command("undo");
    assert_eq!(
        viewer.other_objects[0].style.bond_appearance.line_color,
        None
    );
    viewer.run_command("redo");
    assert_eq!(viewer.other_objects[0].style.bond_appearance, custom);
    viewer.save_session(&path, false).unwrap();
    let mut saved = payload(&path);
    assert_eq!(saved["schema_minor"], BOND_APPEARANCE_MINOR);
    viewer.open_session(&path).unwrap();
    assert_eq!(viewer.other_objects[0].style.bond_appearance, custom);
    assert_eq!(viewer.style.bond_appearance, BondAppearance::default());
    let source = saved["sources"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|source| source["id"] == 1)
        .unwrap();
    source["state"]["view"]["style"]["bond_appearance"]["line_valence_size"] = json!(2.0);
    container::write(&path, &saved).unwrap();
    assert!(
        viewer
            .open_session(&path)
            .unwrap_err()
            .contains("bond appearance")
    );
    assert_eq!(viewer.other_objects[0].style.bond_appearance, custom);
}

#[test]
fn opens_frozen_v1_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("session-1.0.axmol");
    fs::write(
        &path,
        include_bytes!("../../../../tests/fixtures/session-1.0.axmol"),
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
    viewer.wait_for_imports();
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
fn crystal_cif_restores_the_unit_cell_and_explicit_bonds_offline() {
    const CIF: &str = include_str!("../../../../../axmol-io/tests/fixtures/crystal/skew.cif");
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("skew.cif");
    let session = dir.path().join("skew.axmol");
    fs::write(&input, CIF).unwrap();

    let mut viewer = app();
    viewer
        .execute(crate::command::Command::Load(&input))
        .unwrap();
    viewer.wait_for_imports();
    let molecule = viewer.mol.as_ref().unwrap();
    assert!(molecule.draw_unbonded_atoms);
    assert_eq!(molecule.bonds.len(), 2);
    viewer.save_session(&session, false).unwrap();

    let mut data = payload(&session);
    assert_eq!(data["schema_minor"], 11);
    assert_eq!(data["required_features"], json!(["crystal_cif_records"]));
    assert_eq!(data["records"][0]["format"], "crystal_cif");
    fs::remove_file(&input).unwrap();

    let mut restored = app();
    restored.open_session(&session).unwrap();
    let record = &restored.loaded.as_ref().unwrap().result.structures()[0];
    assert_eq!(
        record.provenance().format(),
        axmol_io::ImportFormat::CrystalCif
    );
    assert_eq!(record.record().unwrap().name, "skew");
    assert_eq!(record.topology().atoms().len(), 6);
    let before = &viewer.loaded.as_ref().unwrap().result.structures()[0];
    assert_eq!(
        record.frames()[0].unit_cell(),
        before.frames()[0].unit_cell()
    );
    assert_eq!(restored.mol.as_ref().unwrap().bonds.len(), 2);

    data["required_features"] = json!([]);
    container::write(&session, &data).unwrap();
    assert!(
        restored
            .open_session(&session)
            .unwrap_err()
            .contains("crystal CIF records")
    );
}

#[test]
fn pdb_variants_restore_pose_data_and_pqr_parameters_offline() {
    const PDBQT: &str =
        include_str!("../../../../../axmol-io/tests/fixtures/pdb_variants/poses.pdbqt");
    const PQR: &str = "ATOM 1 C1 LIG A 1 0 0 0 0.15 1.7\nATOM 2 O1 LIG A 1 1.25 0 0 -0.15 1.45\n";
    let dir = tempfile::tempdir().unwrap();
    let poses = dir.path().join("poses.pdbqt");
    let charges = dir.path().join("charges.pqr");
    let single = dir.path().join("poses.axmol");
    let scene = dir.path().join("both.axmol");
    fs::write(&poses, PDBQT).unwrap();
    fs::write(&charges, PQR).unwrap();

    let mut viewer = app();
    viewer
        .execute(crate::command::Command::Load(&poses))
        .unwrap();
    viewer.wait_for_imports();
    let molecule = viewer.mol.as_ref().unwrap();
    assert_eq!(molecule.bonds.len(), 3);
    assert_eq!(
        molecule
            .bonds
            .iter()
            .filter(|bond| bond.source == axmol_core::BondSource::GeometryInferred)
            .count(),
        1
    );
    viewer.activate_record(1, 0).unwrap();
    viewer.save_session(&single, false).unwrap();
    let mut data = payload(&single);
    assert_eq!(data["schema_minor"], 10);
    assert_eq!(data["required_features"], json!(["pdb_variant_records"]));
    assert_eq!(data["active_record"], "record-2");
    assert_eq!(
        data["records"][0]["pdbqt_torsion_trees"][0]["branches"][1]["axis"],
        json!([31, 44])
    );

    viewer
        .execute(crate::command::Command::Append(&charges))
        .unwrap();
    viewer.wait_for_imports();
    viewer.save_session(&scene, false).unwrap();
    assert_eq!(payload(&scene)["schema_minor"], OBJECT_TREE_MINOR);
    fs::remove_file(&poses).unwrap();
    fs::remove_file(&charges).unwrap();

    let mut restored = app();
    restored.open_session(&single).unwrap();
    let records = restored.loaded.as_ref().unwrap().result.structures();
    assert_eq!(
        records[1].record().unwrap().atoms[0].partial_charge,
        Some(-0.475)
    );
    assert_eq!(
        records[0].record().unwrap().atoms[1].source_type.as_deref(),
        Some("CG0")
    );
    assert_eq!(records[0].pdbqt_torsion_trees()[0].branches[1].atoms, [44]);
    assert_eq!(restored.loaded.as_ref().unwrap().active, Some((1, 0)));

    restored.open_session(&scene).unwrap();
    let source = restored.loaded.as_ref().unwrap();
    assert_eq!(source.name, "charges.pqr");
    let atom = &source.result.structures()[0].record().unwrap().atoms[1];
    assert_eq!(atom.partial_charge, Some(-0.15));
    assert_eq!(
        atom.partial_charge_source,
        Some(axmol_io::PartialChargeSource::Pqr)
    );
    assert_eq!(atom.radius_angstrom, Some(1.45));
    restored.run_command("atoms");
    assert!(
        restored
            .log
            .last()
            .unwrap()
            .contains("partial_charge=-0.15 charge_source=PQR radius=1.45 Å")
    );

    data["records"][0]["pdbqt_torsion_trees"][0]["branches"][1]["axis"] = json!([31, 999]);
    container::write(&single, &data).unwrap();
    assert!(
        restored
            .open_session(&single)
            .unwrap_err()
            .contains("invalid PDBQT branch axis")
    );
    assert_eq!(restored.loaded.as_ref().unwrap().name, "charges.pqr");
}

#[test]
fn opens_frozen_v1_1_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("session-1.1.axmol");
    fs::write(
        &path,
        include_bytes!("../../../../tests/fixtures/session-1.1.axmol"),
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
            "/schema_minor",
            json!(SCENE_MEASUREMENTS_MINOR),
            "requires the object_tree feature",
        ),
        (
            "/schema_minor",
            json!(DISPLAY_CONTROLS_MINOR),
            "requires the object_tree feature",
        ),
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
    future["schema_minor"] = json!(SOURCE_SCHEMA_MINOR + 1);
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
fn studio_lights_round_trip_and_reset() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("lights.axmol");
    let mut viewer = app();
    let xyz = "1\nprobe\nC 1 2 3\n";
    viewer.load_text(xyz, ImportFormat::Xyz, "probe.xyz");
    viewer.save_session(&path, false).unwrap();
    let original = payload(&path);
    viewer.run_command("set light_x, -0.8");
    assert_eq!(viewer.style.lights.x, -0.8);
    viewer.run_command("undo");
    assert!(viewer.style.lights.is_default());
    viewer.run_command("redo");
    assert_eq!(viewer.style.lights.x, -0.8);
    viewer.run_command("set light_fill, 0.35");
    viewer.run_command("set light_fill, -1");
    assert_eq!(viewer.style.lights.fill, 0.35);
    viewer.save_session(&path, false).unwrap();
    let mut saved = payload(&path);
    assert_eq!(saved["schema_minor"], 44);
    let mut reopened = app();
    reopened.open_session(&path).unwrap();
    assert_eq!(viewer.style.lights, reopened.style.lights);
    saved["view"]["style"]["lights"]["rim"] = json!(3);
    container::write(&path, &saved).unwrap();
    assert!(reopened.open_session(&path).is_err());
    viewer.run_command("unset light_fill");
    viewer.run_command("unset light_x");
    viewer.save_session(&path, false).unwrap();
    assert_eq!(payload(&path), original);
    viewer.run_command("set light_rim, 0.7");
    viewer
        .append_result(
            axmol_io::import_text(ImportFormat::Xyz, xyz).unwrap(),
            "other.xyz".into(),
        )
        .unwrap();
    viewer.save_session(&path, false).unwrap();
    reopened.open_session(&path).unwrap();
    assert_eq!(
        reopened
            .displayed_objects()
            .filter(|(_, v)| v.style.lights.rim == 0.7)
            .count(),
        2
    );
}

#[test]
fn water_dot_style_round_trips_per_object_and_can_be_reset() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("water.axmol");
    let gro = include_str!("../../../../../axmol-io/tests/fixtures/water-topology.gro");
    let mut viewer = app();
    viewer.load_text(gro, ImportFormat::Gro, "water.gro");
    for command in [
        "set water_dot_radius, 0.35",
        "set water_dot_color, cyan",
        "set water_dot_transparency, 1",
    ] {
        viewer.run_command(command);
    }
    let dots = viewer.style.water_dot_style;
    assert_eq!(dots.radius, 0.35);
    assert_eq!(dots.material.color, crate::named_color("cyan"));
    assert_eq!(dots.material.transparency, 1.0);
    viewer.run_command("undo");
    assert_eq!(viewer.style.water_dot_style.material.transparency, 0.0);
    viewer.run_command("redo");
    assert_eq!(viewer.style.water_dot_style, dots);
    viewer.run_command("set water_dot_radius, -0.2");
    assert_eq!(viewer.style.water_dot_style, dots);

    viewer.save_session(&path, false).unwrap();
    let source = payload(&path);
    assert_eq!(source["schema_minor"], 41);
    assert_eq!(
        source["required_features"],
        json!(["water_dot_style", "gro_records", "water_dots"])
    );

    viewer
        .append_result(
            axmol_io::import_text(ImportFormat::Gro, gro).unwrap(),
            "other.gro".into(),
        )
        .unwrap();
    assert_eq!(viewer.style.water_dot_style, dots);
    for name in [
        "water_dot_radius",
        "water_dot_color",
        "water_dot_transparency",
    ] {
        viewer.run_command(&format!("unset {name}"));
    }
    viewer.save_session(&path, false).unwrap();
    let scene = payload(&path);
    assert_eq!(scene["schema_minor"], 41);
    assert_eq!(
        scene["required_features"],
        json!(["object_tree", "water_dot_style"])
    );
    let mut reopened = app();
    reopened.open_session(&path).unwrap();
    let styles = |app: &AxmolApp| {
        app.displayed_objects()
            .map(|(file, view)| (file.name.clone(), view.style.water_dot_style))
            .collect::<BTreeMap<_, _>>()
    };
    assert_eq!(styles(&reopened), styles(&viewer));
    assert_eq!(styles(&reopened)["water.gro"], dots);
    assert_eq!(styles(&reopened)["other.gro"], WaterDotStyle::default());

    let mut invalid = source;
    invalid["view"]["style"]["water_dot_style"]["radius"] = json!(0.0);
    container::write(&path, &invalid).unwrap();
    assert!(reopened.open_session(&path).is_err());
    assert_eq!(styles(&reopened)["water.gro"], dots);

    for name in [
        "water_dot_radius",
        "water_dot_color",
        "water_dot_transparency",
    ] {
        reopened.run_command(&format!("unset {name}, \"water.gro\""));
    }
    assert_eq!(styles(&reopened)["water.gro"], WaterDotStyle::default());
}

#[test]
fn gro_session_uses_schema_1_2_and_restores_the_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("snapshot.axmol");
    let gro = include_str!("../../../../../axmol-io/tests/fixtures/snapshot.gro");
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

    // Write the legacy snapshot with only the per-view visibility flag.
    viewer.style.water_dots = false;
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

const WATER_GRO: &str = include_str!("../../../../../axmol-io/tests/fixtures/water-topology.gro");
const WATER_TOP: &str = include_str!("../../../../../axmol-io/tests/fixtures/water-topology.top");
const WATER_XTC: &[u8] =
    include_bytes!("../../../../../axmol-io/tests/fixtures/water-trajectory.xtc");

#[test]
fn cml_sessions_retain_source_ids_and_reject_missing_feature() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("molecules.axmol");
    let cml = include_str!("../../../../../axmol-io/tests/fixtures/cml/arrays.cml");
    let mut viewer = app();
    viewer.load_text(cml, ImportFormat::Cml, "molecules.cml");
    viewer.activate_record(1, 0).unwrap();
    let malformed = dir.path().join("malformed.cml");
    fs::write(&malformed, cml.replace("Ne_b", "C.1")).unwrap();
    viewer.run_command(&format!("open \"{}\"", malformed.display()));
    viewer.wait_for_imports();
    assert_eq!(viewer.loaded.as_ref().unwrap().active, Some((1, 0)));
    assert_eq!(viewer.mol.as_ref().unwrap().atoms.len(), 2);

    viewer.save_session(&path, false).unwrap();
    let data = payload(&path);
    assert_eq!(data["schema_minor"], CML_MINOR);
    assert_eq!(data["required_features"], json!([CML_RECORDS]));
    assert_eq!(data["records"][1]["format"], "cml");
    assert_eq!(data["records"][1]["atoms"][1]["file_atom_id"], "Ne_b");

    let mut reopened = app();
    reopened.open_session(&path).unwrap();
    assert_eq!(reopened.loaded.as_ref().unwrap().active, Some((1, 0)));
    let restored = reopened.active_structure().unwrap();
    assert!(restored.has_explicit_bond_table());
    assert_eq!(restored.provenance().format(), ImportFormat::Cml);

    let mut tampered = data;
    tampered["required_features"] = json!([]);
    container::write(&path, &tampered).unwrap();
    let error = reopened.open_session(&path).unwrap_err();
    assert!(error.contains("CML records"), "{error}");
    assert_eq!(reopened.loaded.as_ref().unwrap().active, Some((1, 0)));
}

#[test]
fn maestro_session_roundtrip_retains_charges_and_failed_import_keeps_scene() {
    let dir = tempfile::tempdir().unwrap();
    let session = dir.path().join("molecule.axmol");
    let mae = include_str!("../../../../../axmol-io/tests/fixtures/maestro/residue-fields.mae");
    let input = serde_json::to_string(&["residue-fields.mae", mae]).unwrap();
    let mut viewer = app();
    viewer.run_command(&format!("import_text mae {input}"));
    viewer.wait_for_imports();
    viewer.run_command("select chain B and name CA");
    assert_eq!(viewer.mol.as_ref().unwrap().atoms.len(), 4);

    let malformed = dir.path().join("broken.mae");
    fs::write(&malformed, mae.replace("m_atom[4]", "m_atom[5]")).unwrap();
    viewer.run_command(&format!("open \"{}\"", malformed.display()));
    viewer.wait_for_imports();
    assert_eq!(viewer.loaded.as_ref().unwrap().name, "residue-fields.mae");
    assert!(viewer.log.iter().any(|line| line.contains("Maestro line")));

    viewer.save_session(&session, false).unwrap();
    let data = payload(&session);
    assert_eq!(data["schema_minor"], MAESTRO_MINOR);
    assert_eq!(
        data["required_features"],
        json!([WATER_DOTS, MAESTRO_RECORDS])
    );
    assert_eq!(data["records"][0]["format"], "maestro");
    assert_eq!(data["records"][0]["atoms"][0]["file_atom_id"], "1");
    assert_eq!(
        data["records"][0]["atoms"][0]["ligand"]["partial_charge_source"],
        "maestro"
    );

    let mut reopened = app();
    reopened.open_session(&session).unwrap();
    let restored = reopened.active_structure().unwrap();
    assert_eq!(restored.provenance().format(), ImportFormat::Maestro);
    assert_eq!(
        restored.record().unwrap().atoms[0].partial_charge,
        Some(-0.2)
    );
    assert_eq!(restored.record().unwrap().atoms[1].partial_charge, None);

    let mut invalid_charge = data.clone();
    invalid_charge["records"][0]["atoms"][0]["ligand"]["partial_charge_source"] = json!("tpr");
    container::write(&session, &invalid_charge).unwrap();
    assert!(
        reopened
            .open_session(&session)
            .unwrap_err()
            .contains("Maestro charge")
    );
    let mut missing_feature = data;
    missing_feature["required_features"] = json!([WATER_DOTS]);
    container::write(&session, &missing_feature).unwrap();
    assert!(
        reopened
            .open_session(&session)
            .unwrap_err()
            .contains("Maestro records")
    );
}

#[test]
fn tpr_session_reopens_the_active_xtc_frame_with_the_original_topology() {
    let dir = tempfile::tempdir().unwrap();
    let topology = dir.path().join("water topology.tpr");
    let trajectory = dir.path().join("water.xtc");
    let session = dir.path().join("water.axmol");
    fs::write(
        &topology,
        include_bytes!("../../../../../axmol-io/tests/fixtures/tpr/tpr-2025.2-mixed.tpr"),
    )
    .unwrap();
    fs::write(&trajectory, WATER_XTC).unwrap();
    let mut viewer = app();
    viewer.run_command(&format!("open \"{}\"", topology.display()));
    viewer.wait_for_imports();
    assert_eq!(viewer.mol.as_ref().unwrap().bonds.len(), 8);
    viewer.attach_trajectory(&trajectory).unwrap();
    viewer.wait_for_imports();
    viewer.activate_record(0, 1).unwrap();
    let position = viewer.mol.as_ref().unwrap().atoms[1].pos;
    viewer.save_session(&session, true).unwrap();
    let mut data = payload(&session);
    assert_eq!(data["schema_minor"], 13);
    assert_eq!(
        data["required_features"],
        json!([EXTERNAL_XTC, WATER_DOTS, TPR_RECORDS])
    );
    assert_eq!(data["records"][0]["format"], "tpr");
    fs::remove_file(&topology).unwrap();
    let mut reopened = app();
    reopened.open_session(&session).unwrap();
    assert_eq!(reopened.loaded.as_ref().unwrap().active, Some((0, 1)));
    assert_eq!(reopened.mol.as_ref().unwrap().atoms[1].pos, position);
    assert_eq!(reopened.mol.as_ref().unwrap().bonds.len(), 8);
    let structure = reopened.active_structure().unwrap();
    assert!(structure.has_explicit_bond_table());
    let atom = &structure.record().unwrap().atoms[0];
    assert_eq!(
        atom.partial_charge_source,
        Some(axmol_io::PartialChargeSource::Tpr)
    );
    assert!((atom.partial_charge.unwrap() + 0.834).abs() < 1e-6);
    data["required_features"] = json!([EXTERNAL_XTC, WATER_DOTS]);
    container::write(&session, &data).unwrap();
    assert!(
        reopened
            .open_session(&session)
            .unwrap_err()
            .contains("TPR records")
    );
    assert_eq!(reopened.mol.as_ref().unwrap().atoms[1].pos, position);
}

#[test]
fn gromacs_topology_session_reopens_the_active_xtc_frame() {
    let dir = tempfile::tempdir().unwrap();
    let topology = dir.path().join("water topology.top");
    let coordinates = dir.path().join("water coordinates.gro");
    let trajectory = dir.path().join("water.xtc");
    let session = dir.path().join("water.axmol");
    fs::write(&topology, WATER_TOP).unwrap();
    fs::write(&coordinates, WATER_GRO).unwrap();
    fs::write(&trajectory, WATER_XTC).unwrap();
    let mut viewer = app();
    viewer.run_command(&format!(
        "open_gromacs \"{}\" \"{}\"",
        topology.display(),
        coordinates.display()
    ));
    viewer.wait_for_imports();
    assert_eq!(viewer.mol.as_ref().unwrap().bonds.len(), 8);
    viewer.attach_trajectory(&trajectory).unwrap();
    viewer.wait_for_imports();
    viewer.activate_record(0, 1).unwrap();
    let position = viewer.mol.as_ref().unwrap().atoms[1].pos;
    let invalid = dir.path().join("wrong.top");
    fs::write(&invalid, WATER_TOP.replace("SOL 4", "SOL 3")).unwrap();
    assert!(
        viewer
            .load_gromacs(&invalid, &coordinates)
            .unwrap_err()
            .contains("atom count mismatch")
    );
    assert_eq!(viewer.loaded.as_ref().unwrap().active, Some((0, 1)));
    assert_eq!(viewer.mol.as_ref().unwrap().atoms[1].pos, position);

    viewer.save_session(&session, true).unwrap();
    let mut data = payload(&session);
    assert_eq!(data["schema_minor"], 8);
    assert_eq!(
        data["required_features"],
        json!([EXTERNAL_XTC, WATER_DOTS, GRO_TOPOLOGY_RECORDS])
    );
    assert_eq!(data["records"][0]["format"], "gro_topology");
    assert_eq!(data["records"][0]["bonds"].as_array().unwrap().len(), 8);
    fs::remove_file(&topology).unwrap();
    fs::remove_file(&coordinates).unwrap();
    let mut reopened = app();
    reopened.open_session(&session).unwrap();
    assert_eq!(reopened.loaded.as_ref().unwrap().active, Some((0, 1)));
    assert_eq!(reopened.mol.as_ref().unwrap().atoms[1].pos, position);
    assert_eq!(reopened.mol.as_ref().unwrap().bonds.len(), 8);
    assert_eq!(
        reopened.active_structure().unwrap().record().unwrap().atoms[0].partial_charge,
        Some(-0.834)
    );
    data["required_features"] = json!([EXTERNAL_XTC, WATER_DOTS]);
    container::write(&session, &data).unwrap();
    assert!(
        reopened
            .open_session(&session)
            .unwrap_err()
            .contains("GROMACS topology records")
    );
}

#[test]
fn explicit_empty_gromacs_bonds_stay_empty_after_reopening() {
    let dir = tempfile::tempdir().unwrap();
    let topology = dir.path().join("empty-bonds.top");
    let coordinates = dir.path().join("water.gro");
    let session = dir.path().join("empty-bonds.axmol");
    fs::write(
        &topology,
        WATER_TOP.replace("[ settles ]\n1 1 0.1 0.1633", ""),
    )
    .unwrap();
    fs::write(&coordinates, WATER_GRO).unwrap();
    let mut viewer = app();
    viewer.load_gromacs(&topology, &coordinates).unwrap();
    assert!(viewer.mol.as_ref().unwrap().bonds.is_empty());
    viewer.style.water_dots = false;
    viewer.save_session(&session, false).unwrap();
    assert_eq!(
        payload(&session)["required_features"],
        json!([GRO_TOPOLOGY_RECORDS])
    );
    let mut reopened = app();
    reopened.open_session(&session).unwrap();
    assert!(reopened.mol.as_ref().unwrap().bonds.is_empty());
}

fn assert_inline_disk_coordinates(viewer: &AxmolApp, path: &Path) {
    viewer.save_session(path, false).unwrap();
    assert!(
        !payload(path)["required_features"]
            .as_array()
            .unwrap()
            .contains(&json!(COORDINATE_STORE))
    );
    let mut reopened = app();
    reopened.open_session(path).unwrap();
    let positions = |viewer: &AxmolApp| {
        viewer
            .active_structure()
            .unwrap()
            .load_frame(1)
            .unwrap()
            .present_positions()
            .map(|(_, p)| p)
            .collect::<Vec<_>>()
    };
    assert_eq!(positions(viewer), positions(&reopened));
}

#[test]
fn disk_smoothed_linked_sessions_preserve_edits_projection_and_validate_sidecars() {
    let dir = tempfile::tempdir().unwrap();
    let directory = dir.path().join("original");
    fs::create_dir(&directory).unwrap();
    let source = directory.join("water.xtc");
    let path = directory.join("edited.axmol");
    fs::write(&source, WATER_XTC).unwrap();
    let mut viewer = app();
    viewer.load_text(WATER_GRO, ImportFormat::Gro, "water.gro");
    viewer.attach_trajectory(&source).unwrap();
    viewer.wait_for_imports();
    let structure = viewer.active_structure().unwrap();
    let atoms = structure
        .topology()
        .atoms()
        .iter()
        .filter_map(|atom| structure.topology().atom_index(atom.key()))
        .collect::<Vec<_>>();
    let edited = axmol_app::smooth::smooth_structure_streaming(
        structure,
        &atoms,
        axmol_app::smooth::SmoothOptions {
            window: 3,
            pbc: false,
            ..Default::default()
        },
        &|| false,
        &|_, _| {},
    )
    .unwrap()
    .unwrap();
    viewer
        .loaded
        .as_mut()
        .unwrap()
        .result
        .replace_record(0, edited)
        .unwrap();
    viewer.activate_record(0, 1).unwrap();
    viewer.run_command("remove resi 1");
    let before = viewer.active_structure().unwrap().load_frame(1).unwrap();
    let positions = |frame: &axmol_core::CoordinateFrame| {
        frame
            .present_positions()
            .map(|(_, p)| p)
            .collect::<Vec<_>>()
    };
    viewer.save_session(&path, true).unwrap();
    let data = payload(&path);
    assert_eq!(data["schema_minor"], 26);
    assert!(
        data["required_features"]
            .as_array()
            .unwrap()
            .contains(&json!(COORDINATE_STORE))
    );
    assert!(
        data["required_features"]
            .as_array()
            .unwrap()
            .contains(&json!(TRAJECTORY_PROJECTION))
    );
    let sidecar = data["external_xtc"][0]["coordinates"]["path"]
        .as_str()
        .unwrap();
    assert!(directory.join(sidecar).exists());
    assert_eq!(fs::read(&source).unwrap(), WATER_XTC);

    let moved = dir.path().join("moved");
    fs::rename(&directory, &moved).unwrap();
    let path = moved.join("edited.axmol");
    let mut reopened = app();
    reopened.open_session(&path).unwrap();
    let structure = reopened.active_structure().unwrap();
    assert_eq!(structure.topology().atom_count(), 9);
    assert_eq!(structure.frame_count(), 3);
    assert_eq!(
        positions(&structure.load_frame(1).unwrap()),
        positions(&before)
    );
    assert_eq!(structure.load_frame(1).unwrap().time_ps(), before.time_ps());

    assert_inline_disk_coordinates(&reopened, &moved.join("inline.axmol"));

    fs::write(moved.join(sidecar), b"broken coordinates").unwrap();
    let revision = reopened.document.scene_revision();
    assert!(
        reopened
            .open_session(&path)
            .unwrap_err()
            .contains("SHA-256 differs")
    );
    assert_eq!(reopened.document.scene_revision(), revision);
    assert_eq!(
        positions(&reopened.active_structure().unwrap().load_frame(1).unwrap()),
        positions(&before)
    );
}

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
    viewer.wait_for_imports();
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
    viewer.wait_for_imports();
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
    viewer.wait_for_imports();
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
        include_bytes!("../../../../../axmol-io/tests/fixtures/water-topology.gro"),
    )
    .unwrap();
    fs::write(
        &source,
        include_bytes!("../../../../../axmol-io/tests/fixtures/water-trajectory.nc"),
    )
    .unwrap();
    let mut viewer = app();
    viewer.load_path(&topology).unwrap();
    viewer.attach_trajectory(&source).unwrap();
    viewer.wait_for_imports();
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
    viewer.wait_for_imports();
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
    restored.wait_for_imports();
    assert_eq!(restored.style.ambient, 0.65);
    assert_eq!(restored.style.specular, 0.0);
    assert_eq!(
        crate::raster::to_u8(restored.style.background),
        [32, 48, 64]
    );
}

#[test]
fn paired_md_session_restores_dcd_frames_and_parameters_without_source_files() {
    let dir = tempfile::tempdir().unwrap();
    let psf = dir.path().join("water system.psf");
    let dcd = dir.path().join("water motion.dcd");
    let path = dir.path().join("water.axmol");
    fs::write(
        &psf,
        include_bytes!("../../../../../axmol-io/tests/fixtures/md_topology/water.psf"),
    )
    .unwrap();
    fs::write(
        &dcd,
        include_bytes!("../../../../../axmol-io/tests/fixtures/md_topology/water.dcd"),
    )
    .unwrap();
    let mut viewer = app();
    viewer.run_command(&format!(
        "open_topology \"{}\" \"{}\"",
        psf.display(),
        dcd.display()
    ));
    viewer.wait_for_imports();
    viewer.run_command("frame 2");
    viewer.wait_for_imports();
    assert_eq!(viewer.loaded.as_ref().unwrap().active, Some((0, 1)));
    assert_eq!(viewer.mol.as_ref().unwrap().bonds.len(), 4);
    viewer.save_session(&path, false).unwrap();
    let saved = payload(&path);
    assert_eq!(saved["schema_minor"], 12);
    assert_eq!(
        saved["required_features"],
        json!(["water_dots", "md_topology_records"])
    );
    assert_eq!(saved["records"][0]["format"], "charmm_topology");
    assert_eq!(
        saved["records"][0]["atoms"][0]["ligand"]["partial_charge_source"],
        "charmm_topology"
    );

    fs::remove_file(psf).unwrap();
    fs::remove_file(dcd).unwrap();
    let mut restored = app();
    restored.open_session(&path).unwrap();
    assert_eq!(restored.loaded.as_ref().unwrap().active, Some((0, 1)));
    let record = restored.active_structure().unwrap();
    assert!(record.has_explicit_bond_table());
    assert_eq!(record.frame_count(), 2);
    assert_eq!(
        record.record().unwrap().atoms[0].partial_charge,
        Some(-0.834)
    );
    assert_eq!(
        restored
            .active_frame()
            .unwrap()
            .present_positions()
            .next()
            .unwrap()
            .1[0],
        2.5
    );
}
#[test]
fn desktop_bond_edits_preserve_inference_and_survive_a_session_round_trip() {
    let mut viewer = app();
    viewer.load_text(
        concat!(
            "MODEL        1\n",
            "HETATM    1  C1  LIG A   1       0.000   0.000   0.000  1.00 20.00           C\n",
            "HETATM    2  C2  LIG A   1       1.500   0.000   0.000  1.00 20.00           C\n",
            "HETATM    3  C3  LIG A   1       8.000   0.000   0.000  1.00 20.00           C\n",
            "HETATM    4  C4  LIG A   1       9.500   0.000   0.000  1.00 20.00           C\n",
            "ENDMDL\nMODEL        2\n",
            "HETATM    1  C1  LIG A   1       0.000   1.000   0.000  1.00 20.00           C\n",
            "HETATM    2  C2  LIG A   1       1.500   1.000   0.000  1.00 20.00           C\n",
            "HETATM    3  C3  LIG A   1       8.000   1.000   0.000  1.00 20.00           C\n",
            "HETATM    4  C4  LIG A   1       9.500   1.000   0.000  1.00 20.00           C\n",
            "ENDMDL\n",
            "END\n",
        ),
        axmol_io::ImportFormat::Pdb,
        "bond-edit.pdb",
    );
    let node = viewer.loaded.as_ref().unwrap().node;
    viewer.run_command(&format!("scene rename {node} sample"));
    assert_eq!(viewer.mol.as_ref().unwrap().bonds.len(), 2);

    viewer.run_command("ax bond set sample --selection 'name C1+C2' --order double");
    viewer.activate_record(0, 1).unwrap();
    let mol = viewer.mol.as_ref().unwrap();
    assert_eq!(mol.bonds.len(), 2);
    assert_eq!(mol.bonds[0].order, axmol_core::BondOrder::Double);
    let dir = tempfile::tempdir().unwrap();
    let cif = dir.path().join("bond-edit.cif");
    viewer.export_structure(cif.to_str().unwrap()).unwrap();
    let mut imported = app();
    imported.load_text(
        &std::fs::read_to_string(cif).unwrap(),
        axmol_io::ImportFormat::Mmcif,
        "bond-edit.cif",
    );
    assert_eq!(
        imported.active_structure().unwrap().topology().bonds()[0].order(),
        axmol_core::BondOrder::Double
    );

    viewer.run_command("ax bond delete sample --selection 'name C1+C2'");
    let mol = viewer.mol.as_ref().unwrap();
    assert_eq!(mol.bonds.len(), 1);
    assert_eq!((mol.bonds[0].a, mol.bonds[0].b), (2, 3));
    viewer.run_command("ax bond delete sample --selection 'name C3+C4'");
    viewer.activate_record(0, 0).unwrap();
    assert!(viewer.mol.as_ref().unwrap().bonds.is_empty());
    viewer.run_command("ax atom set sample --selection 'name C3' --name CX");

    let path = dir.path().join("bond-edit.axmol");
    viewer.save_session(&path, false).unwrap();
    let wire = payload(&path);
    let state = &wire["sources"][0]["state"];
    assert_eq!(state["schema_minor"], BOND_INFERENCE_EDITS_MINOR);
    assert_eq!(
        state["records"][0]["suppressed_bonds"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let mut reopened = app();
    reopened.open_session(&path).unwrap();
    assert!(reopened.mol.as_ref().unwrap().bonds.is_empty());
    reopened.run_command("ax bond add sample --selection 'name CX+C4' --order single");
    let mol = reopened.mol.as_ref().unwrap();
    assert_eq!(mol.bonds.len(), 1);
    assert_eq!((mol.bonds[0].a, mol.bonds[0].b), (2, 3));
}

#[test]
fn append_repeated_pdb_labels_and_save() {
    let mut viewer = app();
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("complex.pdb");
    fs::write(
        &source,
        concat!(
            "HETATM    1  C   MOL C 255       1.000   0.000   0.000  1.00  0.00           C\n",
            "HETATM    1  C   MOL C 255       2.500   0.000   0.000  1.00  0.00           C\n",
            "END\n",
        ),
    )
    .unwrap();
    viewer.run_command(&format!("append \"{}\"", source.display()));
    viewer.wait_for_imports();
    assert!(
        viewer
            .log
            .iter()
            .any(|line| line.contains("Warning: kept 2 atoms with repeated labels"))
    );
    let topology = viewer.active_structure().unwrap().topology();
    assert_eq!(topology.atom_count(), 2);
    let saved = dir.path().join("saved.pdb");
    viewer.save_console(saved.to_str().unwrap()).unwrap();
    let result = axmol_io::import_pdb_text(&fs::read_to_string(saved).unwrap()).unwrap();
    assert_eq!(result.structures()[0].topology().atom_count(), 2);
}

#[test]
fn save_hydrogenated_protein_preserves_coordinates_and_connections() {
    fn pairs(topology: &axmol_core::Topology) -> Vec<[usize; 2]> {
        let mut pairs = topology
            .bonds()
            .iter()
            .map(|bond| {
                let mut pair = [bond.atom_a(), bond.atom_b()]
                    .map(|key| topology.atom_index(key).unwrap().get());
                pair.sort_unstable();
                pair
            })
            .collect::<Vec<_>>();
        pairs.sort_unstable();
        pairs
    }
    let mut viewer = app();
    viewer.load_text(
        include_str!("../../../../../axmol-io/tests/fixtures/rcsb/1crn.pdb"),
        ImportFormat::Pdb,
        "crambin",
    );
    viewer.run_command("ax h_add crambin");
    let dir = tempfile::tempdir().unwrap();
    for (ext, format) in [("pdb", ImportFormat::Pdb), ("cif", ImportFormat::Mmcif)] {
        let path = dir.path().join(format!("hydrogens.{ext}"));
        viewer.save_console(path.to_str().unwrap()).unwrap();
        let expected = viewer.active_structure().unwrap();
        let import =
            axmol_io::import_text(format, &std::fs::read_to_string(path).unwrap()).unwrap();
        let actual = &import.structures()[0];
        assert_eq!(actual.topology().atom_count(), 642);
        assert!(actual.infers_missing_bonds());
        assert_eq!(pairs(actual.topology()), pairs(expected.topology()));
        let before = expected.load_frame(0).unwrap();
        let after = actual.load_frame(0).unwrap();
        for (a, b) in expected
            .topology()
            .atoms()
            .iter()
            .zip(actual.topology().atoms())
        {
            assert_eq!((a.name(), a.element()), (b.name(), b.element()));
            let xyz = before
                .position(expected.topology().atom_index(a.key()).unwrap())
                .unwrap();
            let saved = after
                .position(actual.topology().atom_index(b.key()).unwrap())
                .unwrap();
            assert!(
                xyz.into_iter()
                    .zip(saved)
                    .all(|(x, y)| (x - y).abs() <= 0.00051)
            );
        }
    }
}

#[test]
fn hydrogen_edit_keeps_distance_bonds_across_session_reload() {
    let mut viewer = app();
    viewer.load_text(
        include_str!("../../../../../axmol-io/tests/fixtures/rcsb/1crn.pdb"),
        ImportFormat::Pdb,
        "crambin",
    );
    let before = viewer.mol.as_ref().unwrap().bonds.len();
    assert!(viewer.active_structure().unwrap().infers_missing_bonds());
    viewer.run_command("ax h_add crambin");
    let record = viewer.active_structure().unwrap();
    let count = record.topology().atom_count();
    assert!(count > 627);
    assert!(record.infers_missing_bonds());
    let bonds = viewer.mol.as_ref().unwrap().bonds.len();
    assert!(bonds >= before + count - 327);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("hydrogens.axmol");
    viewer.save_session(&path, false).unwrap();
    let mut reopened = app();
    reopened.open_session(&path).unwrap();
    assert_eq!(
        reopened.active_structure().unwrap().topology().atom_count(),
        count
    );
    assert_eq!(reopened.mol.as_ref().unwrap().bonds.len(), bonds);
}

#[test]
fn desktop_structural_edits_survive_a_session_round_trip() {
    let mut viewer = app();
    viewer.load_text(
        concat!(
            "ATOM      1  CA  GLY A   1       1.000   0.000   0.000  1.00 20.00           C\n",
            "ATOM      2  N   GLY A   1       0.000   0.000   0.000  1.00 20.00           N\n",
            "ATOM      3  CA  ALA A   2       3.500   0.000   0.000  1.00 20.00           C\n",
            "TER       4      ALA A   2\n",
            "CONECT    1    2\n",
            "END\n",
        ),
        axmol_io::ImportFormat::Pdb,
        "edit.pdb",
    );
    let node = viewer.loaded.as_ref().unwrap().node;
    viewer.run_command(&format!("scene rename {node} example"));
    viewer.run_command("select keep, name CA");
    viewer.run_command("select sele, all");
    viewer.run_command("label atom-name, sele");
    viewer.run_command("sele save initial");
    viewer.run_command("select sele, name N");
    viewer.run_command("select nitrogen, name N");
    viewer.run_command("ax atom set example --selection nitrogen --position 0,-1,0");
    viewer.run_command("ax atom delete example --selection nitrogen");
    assert_eq!(
        viewer.named_selection_masks("keep").unwrap()[0].1,
        [true, true]
    );
    assert!(
        viewer
            .active_structure()
            .unwrap()
            .topology()
            .bonds()
            .is_empty()
    );
    viewer.run_command("ax residue rename example --selection 'resi 2' --name SER");
    viewer.run_command("ax residue add example --chain B --number 9 --name HOH --atom-name O --element O --position 9,0,0");
    viewer.run_command("ax atom add example --selection 'chain A and resi 2' --name CB --element C --position 5,0,0");
    let topology = viewer.active_structure().unwrap().topology();
    assert_eq!((topology.atoms().len(), topology.residues().len()), (4, 3));
    let dir = tempfile::tempdir().unwrap();
    let exported_path = dir.path().join("edited.pdb");
    viewer
        .export_structure(exported_path.to_str().unwrap())
        .unwrap();
    let pdb = std::fs::read_to_string(exported_path).unwrap();
    let added = pdb.find("CB  SER A").unwrap();
    let terminator = pdb.find("\nTER ").unwrap();
    let water = pdb.find("HOH B").unwrap();
    assert!(added < terminator && terminator < water);
    let path = dir.path().join("edited.axmol");
    viewer.save_session(&path, false).unwrap();
    let mut reopened = app();
    reopened.open_session(&path).unwrap();
    reopened.run_command("select initial");
    assert_eq!(reopened.selection_count(), 2);
    assert_eq!(reopened.saved_selection.labels[&(node, 0)].len(), 2);
    assert!(
        reopened
            .selected_atoms()
            .into_iter()
            .all(|atom| reopened.saved_selection.label(atom).is_some())
    );
    let topology = reopened.active_structure().unwrap().topology();
    assert_eq!((topology.atoms().len(), topology.residues().len()), (4, 3));
    assert!(
        topology
            .residues()
            .iter()
            .any(|residue| residue.name() == "SER")
    );
    assert!(topology.bonds().is_empty());
    let oxygen = topology
        .atoms()
        .iter()
        .find(|atom| atom.name() == "O")
        .unwrap();
    let slot = topology.atom_index(oxygen.key()).unwrap();
    assert_eq!(
        reopened
            .active_frame()
            .unwrap()
            .position(slot)
            .unwrap()
            .map(f64::to_bits),
        [9.0_f64, 0.0, 0.0].map(f64::to_bits)
    );
    reopened.run_command(&format!("scene delete {node}"));
    assert!(reopened.document.objects().is_empty());
    assert!(reopened.loaded.is_none());
}

#[test]
fn desktop_settings_restore_independent_surface_and_label_styles() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("surface-style.axmol");
    let mut viewer = app();
    viewer.load_text(MODELS, ImportFormat::Pdb, "models.pdb");

    viewer.run_command("color red");
    let atoms = viewer.mol.as_ref().unwrap().color.clone();
    viewer.run_command("set surface_color, #204060, models.pdb");
    viewer.run_command("set transparency, 0.25, #1");
    viewer.run_command("set label_color, cyan, #1");
    viewer.run_command("set label_size, 18, #1");
    assert_eq!(viewer.mol.as_ref().unwrap().color, atoms);
    viewer.save_session(&path, false).unwrap();

    let mut data = payload(&path);
    assert_eq!(data["schema_minor"], 24);
    assert_eq!(
        data["required_features"],
        json!(["object_tree", "label_style", "surface_colors"])
    );
    let saved_rgb: [f32; 3] = serde_json::from_value(data["surface_colors"]["1"].clone()).unwrap();
    assert_eq!(
        crate::color_input::to_color32(saved_rgb).to_array()[..3],
        [32, 64, 96]
    );
    viewer.run_command("unset surface_color, #1");
    viewer.run_command("unset label_size, #1");
    assert_eq!(viewer.style.surface_color, None);
    assert_eq!(viewer.object_tree.node(1).unwrap().label_style.size, None);
    viewer.open_session(&path).unwrap();
    assert_eq!(
        viewer.style.surface_color.map(|rgb| {
            let [r, g, b, _] = crate::color_input::to_color32(rgb).to_array();
            [r, g, b]
        }),
        Some([32, 64, 96])
    );
    assert_eq!(viewer.style.surface_opacity.to_bits(), 0.75_f32.to_bits());
    assert_eq!(
        viewer.object_tree.node(1).unwrap().label_style.size,
        Some(18.0)
    );
    assert_eq!(viewer.mol.as_ref().unwrap().color, atoms);
    viewer.activate_record(0, 1).unwrap();
    assert_eq!(
        viewer.style.surface_color.map(|rgb| {
            let [r, g, b, _] = crate::color_input::to_color32(rgb).to_array();
            [r, g, b]
        }),
        Some([32, 64, 96])
    );

    data["surface_colors"]["2"] = json!([1.0, 1.0, 1.0]);
    container::write(&path, &data).unwrap();
    assert!(
        viewer
            .open_session(&path)
            .unwrap_err()
            .contains("unknown source")
    );
    assert_eq!(
        viewer.style.surface_color.map(|rgb| {
            let [r, g, b, _] = crate::color_input::to_color32(rgb).to_array();
            [r, g, b]
        }),
        Some([32, 64, 96])
    );
}

#[test]
fn linked_atom_projection_validates_mapping_features_and_original_source_before_commit() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("water.xtc");
    let path = dir.path().join("reduced.axmol");
    fs::write(&source, WATER_XTC).unwrap();
    let mut viewer = app();
    viewer.load_text(WATER_GRO, ImportFormat::Gro, "water.gro");
    viewer.attach_trajectory(&source).unwrap();
    viewer.wait_for_imports();
    viewer.run_command("remove resi 1");
    viewer.save_session(&path, true).unwrap();
    let data = payload(&path);
    assert_eq!(data["schema_minor"], 25);
    assert!(
        data["required_features"]
            .as_array()
            .unwrap()
            .contains(&json!(TRAJECTORY_PROJECTION))
    );
    assert_eq!(
        data["external_xtc"][0]["atom_order"]["retained_source_slots_v1"]["slots"],
        json!([3, 4, 5, 6, 7, 8, 9, 10, 11])
    );
    let before = viewer.document.scene_revision();
    let before_topology = viewer.active_structure().unwrap().topology().identity();
    let prefix = "/external_xtc/0/atom_order/retained_source_slots_v1";
    let mut missing_projection = data["required_features"].as_array().unwrap().clone();
    missing_projection.retain(|feature| feature != TRAJECTORY_PROJECTION);
    for (pointer, value, message) in [
        (
            format!("{prefix}/slots/0"),
            json!(99),
            "retained atom order",
        ),
        (format!("{prefix}/slots/1"), json!(3), "retained atom order"),
        (
            format!("{prefix}/slots"),
            json!([3, 4]),
            "retained atom order",
        ),
        (
            format!("{prefix}/seed/atoms/3/name"),
            json!("WRONG"),
            "retained atom order",
        ),
        (
            "/schema_minor".into(),
            json!(19),
            "unsupported required session features",
        ),
        (
            "/required_features".into(),
            json!(missing_projection),
            "projections do not match",
        ),
    ] {
        let mut invalid = data.clone();
        *invalid.pointer_mut(&pointer).unwrap() = value;
        container::write(&path, &invalid).unwrap();
        let error = viewer.open_session(&path).unwrap_err();
        assert!(error.contains(message), "{pointer}: {error}");
        assert_eq!(viewer.document.scene_revision(), before);
        assert_eq!(
            viewer.active_structure().unwrap().topology().identity(),
            before_topology
        );
        assert_eq!(viewer.mol.as_ref().unwrap().atoms.len(), 9);
    }
    container::write(&path, &data).unwrap();
    fs::remove_file(&source).unwrap();
    assert!(
        viewer
            .open_session(&path)
            .unwrap_err()
            .contains("water.xtc")
    );
    assert_eq!(viewer.document.scene_revision(), before);
}

#[test]
fn representation_styles_round_trip_and_keep_legacy_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let legacy = dir.path().join("legacy.axmol");
    let source = dir.path().join("single.axmol");
    let scene = dir.path().join("scene.axmol");
    let mut viewer = app();
    viewer.load_text(MODELS, ImportFormat::Pdb, "models.pdb");
    assert!(viewer.style.representation_styles.cartoon.flat_sheets);
    assert!(
        viewer
            .style
            .representation_styles
            .cartoon
            .rectangular_sheets
    );
    viewer.save_session(&legacy, false).unwrap();
    assert!(payload(&legacy)["view"]["style"]["representation_styles"].is_null());

    for command in [
        "set cartoon_oval_length, 1.25",
        "set cartoon_flat_sheets, off",
        "set cartoon_rectangular_sheets, off",
        "set stick_ball, on",
        "set stick_ball_ratio, 2.5",
        "set stick_color, red",
        "set sphere_color, cyan",
        "set cartoon_transparency, 1",
        "set sphere_transparency, 0",
    ] {
        viewer.run_command(command);
    }
    let settings = viewer.style.representation_styles;
    assert_eq!(settings.cartoon.oval_length.to_bits(), 1.25_f32.to_bits());
    assert!(!settings.cartoon.flat_sheets);
    assert!(!settings.cartoon.rectangular_sheets);
    assert!(settings.stick_ball);
    assert_eq!(settings.stick_ball_ratio.to_bits(), 2.5_f32.to_bits());
    assert_eq!(
        settings.cartoon_material.transparency.to_bits(),
        1_f32.to_bits()
    );
    viewer.run_command("unset cartoon_transparency");
    assert_eq!(
        viewer
            .style
            .representation_styles
            .cartoon_material
            .transparency
            .to_bits(),
        0_f32.to_bits()
    );
    viewer.run_command("undo");
    assert_eq!(viewer.style.representation_styles, settings);

    viewer.save_session(&source, false).unwrap();
    assert_eq!(
        payload(&source)["schema_minor"],
        REPRESENTATION_STYLES_MINOR
    );
    viewer.open_session(&legacy).unwrap();
    assert!(viewer.style.representation_styles.is_default());
    viewer.open_session(&source).unwrap();
    assert_eq!(viewer.style.representation_styles, settings);
    viewer.activate_record(0, 1).unwrap();
    assert_eq!(viewer.style.representation_styles, settings);

    let imported = axmol_io::import_text(ImportFormat::Xyz, "1\nprobe\nC 0 0 0\n").unwrap();
    viewer.append_result(imported, "probe".into()).unwrap();
    assert_eq!(viewer.style.representation_styles, settings);
    viewer.style.representation_styles = Default::default();
    viewer.save_session(&scene, false).unwrap();
    let mut saved = payload(&scene);
    assert_eq!(saved["schema_minor"], REPRESENTATION_STYLES_MINOR);
    viewer.open_session(&scene).unwrap();
    assert_eq!(
        viewer.other_objects[0].style.representation_styles,
        settings
    );
    let styled_source = saved["sources"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|source| source["state"]["schema_minor"] == REPRESENTATION_STYLES_MINOR)
        .unwrap();
    styled_source["state"]["view"]["style"]["representation_styles"]["stick_ball_ratio"] =
        json!(0.0);
    container::write(&scene, &saved).unwrap();
    assert!(
        viewer
            .open_session(&scene)
            .unwrap_err()
            .contains("invalid session representation styles")
    );
}

#[test]
fn session_accepts_sheets_explicitly_enabled_with_an_older_default() {
    let dir = tempfile::tempdir().unwrap();
    for multiple in [false, true] {
        let path = dir.path().join("sheets.axmol");
        let mut viewer = app();
        viewer.load_text(MODELS, ImportFormat::Pdb, "models.pdb");
        if multiple {
            let import = axmol_io::import_text(ImportFormat::Pdb, MODELS).unwrap();
            viewer.append_result(import, "second.pdb".into()).unwrap();
        }
        viewer.run_command("set cartoon_flat_sheets, off");
        viewer.save_session(&path, false).unwrap();
        let mut saved = payload(&path);
        let source = if multiple {
            saved["sources"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|source| source["state"]["schema_minor"] == REPRESENTATION_STYLES_MINOR)
                .unwrap()
                .get_mut("state")
                .unwrap()
        } else {
            &mut saved
        };
        source["view"]["style"]["representation_styles"]["cartoon"]["flat_sheets"] = json!(true);
        container::write(&path, &saved).unwrap();
        viewer.open_session(&path).unwrap();
        assert!(viewer.style.representation_styles.cartoon.flat_sheets);
        assert!(
            viewer
                .style
                .representation_styles
                .cartoon
                .rectangular_sheets
        );
    }
}

#[test]
fn helix_cylinder_commands_round_trip_per_object() {
    use crate::scene::{HelixCylinder, HelixMode};

    let dir = tempfile::tempdir().unwrap();
    let single = dir.path().join("single.axmol");
    let scene = dir.path().join("scene.axmol");
    let mut viewer = app();
    viewer.load_text(MODELS, ImportFormat::Pdb, "models.pdb");
    let cylinder = |style: &Style| style.representation_styles.cartoon.helix_cylinder;
    viewer.run_command("set cartoon_cylindrical_helices, 1");
    viewer.run_command("set cartoon_helix_radius, 1.75");
    viewer.run_command("set cartoon_cylindrical_helices, 2");
    let expected = HelixCylinder {
        mode: HelixMode::Straight,
        radius: 1.75,
    };
    assert_eq!(cylinder(&viewer.style), expected);
    viewer.run_command("undo");
    assert_eq!(cylinder(&viewer.style).mode, HelixMode::Curved);
    viewer.run_command("redo");
    viewer.save_session(&single, false).unwrap();
    assert_eq!(payload(&single)["schema_minor"], HELIX_CYLINDER_MINOR);
    viewer.run_command("unset cartoon_cylindrical_helices");
    viewer.run_command("unset cartoon_helix_radius");
    assert_eq!(cylinder(&viewer.style), HelixCylinder::default());
    viewer.open_session(&single).unwrap();
    assert_eq!(cylinder(&viewer.style), expected);

    let imported = axmol_io::import_text(ImportFormat::Xyz, "1\nprobe\nC 0 0 0\n").unwrap();
    viewer.append_result(imported, "probe".into()).unwrap();
    assert_eq!(cylinder(&viewer.style), expected);
    viewer.run_command("unset cartoon_cylindrical_helices");
    viewer.run_command("unset cartoon_helix_radius");
    assert_eq!(cylinder(&viewer.style), HelixCylinder::default());
    viewer.save_session(&scene, false).unwrap();
    assert_eq!(payload(&scene)["schema_minor"], HELIX_CYLINDER_MINOR);
    viewer.open_session(&scene).unwrap();
    assert_eq!(cylinder(&viewer.other_objects[0].style), expected);
}

#[test]
fn helix_profiles_round_trip_with_legacy_and_cylindrical_objects() {
    use crate::scene::{HelixMode, HelixProfile};

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("profiles.axmol");
    let mut viewer = app();
    viewer.load_text(MODELS, ImportFormat::Pdb, "models.pdb");
    let profile = |style: &Style| style.representation_styles.cartoon.helix_profile;
    viewer.run_command("set cartoon_helix_profile, rounded");
    viewer.run_command("set cartoon_helix_profile, dumbbell");
    viewer.run_command("undo");
    assert_eq!(profile(&viewer.style), HelixProfile::Rounded);
    viewer.run_command("redo");
    viewer.run_command("set cartoon_helix_profile, unknown");
    viewer.run_command("set cartoon_cylindrical_helices, 2");
    viewer.save_session(&path, false).unwrap();
    let mut single = payload(&path);
    assert_eq!(single["schema_minor"], HELIX_PROFILE_MINOR);
    viewer.open_session(&path).unwrap();
    assert_eq!(profile(&viewer.style), HelixProfile::Dumbbell);
    assert_eq!(
        viewer
            .style
            .representation_styles
            .cartoon
            .helix_cylinder
            .mode,
        HelixMode::Straight
    );
    single["schema_minor"] = json!(HELIX_CYLINDER_MINOR);
    container::write(&path, &single).unwrap();
    assert!(viewer.open_session(&path).is_err());

    let imported = axmol_io::import_text(ImportFormat::Xyz, "1\nprobe\nC 0 0 0\n").unwrap();
    viewer.append_result(imported, "probe".into()).unwrap();
    assert_eq!(profile(&viewer.style), HelixProfile::Dumbbell);
    viewer.run_command("unset cartoon_helix_profile");
    viewer.run_command("unset cartoon_cylindrical_helices");
    viewer.save_session(&path, false).unwrap();
    assert_eq!(payload(&path)["schema_minor"], HELIX_PROFILE_MINOR);
    viewer.open_session(&path).unwrap();
    assert_eq!(profile(&viewer.style), HelixProfile::Oval);
    assert_eq!(
        profile(&viewer.other_objects[0].style),
        HelixProfile::Dumbbell
    );
}

#[test]
fn cartoon_arrow_settings_round_trip_without_changing_legacy_objects() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("arrows.axmol");
    let mut viewer = app();
    viewer.load_text(MODELS, ImportFormat::Pdb, "models.pdb");
    let arrows = |style: &Style| style.representation_styles.cartoon.arrowheads;
    viewer.run_command("set cartoon_helix_arrows, on");
    viewer.run_command("set cartoon_arrow_width, 1.5");
    viewer.run_command("set cartoon_arrow_length, 1.25");
    viewer.run_command("set cartoon_arrow_length, 2");
    let expected = CartoonArrows {
        helices: true,
        width: 1.5,
        length: 1.25,
    };
    assert_eq!(arrows(&viewer.style), expected);
    viewer.run_command("undo");
    assert_eq!(arrows(&viewer.style).length.to_bits(), 1.0_f32.to_bits());
    viewer.run_command("redo");
    viewer.save_session(&path, false).unwrap();
    let mut source = payload(&path);
    assert_eq!(source["schema_minor"], CARTOON_ARROWS_MINOR);
    viewer.run_command("unset cartoon_helix_arrows");
    viewer.open_session(&path).unwrap();
    assert_eq!(arrows(&viewer.style), expected);
    source["view"]["style"]["representation_styles"]["cartoon"]["arrowheads"]["length"] =
        json!(0.0);
    container::write(&path, &source).unwrap();
    assert!(viewer.open_session(&path).is_err());

    let imported = axmol_io::import_text(ImportFormat::Xyz, "1\nprobe\nC 0 0 0\n").unwrap();
    viewer.append_result(imported, "probe".into()).unwrap();
    assert_eq!(arrows(&viewer.style), expected);
    viewer.run_command("unset cartoon_helix_arrows");
    viewer.run_command("unset cartoon_arrow_width");
    viewer.run_command("unset cartoon_arrow_length");
    viewer.run_command("set cartoon_helix_profile, rectangle");
    viewer.save_session(&path, false).unwrap();
    assert_eq!(payload(&path)["schema_minor"], CARTOON_ARROWS_MINOR);
    viewer.open_session(&path).unwrap();
    assert_eq!(arrows(&viewer.style), CartoonArrows::default());
    assert_eq!(arrows(&viewer.other_objects[0].style), expected);
}

#[test]
fn dashed_cartoon_is_residue_scoped_undoable_and_persistent() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("dashed.axmol");
    let mut viewer = app();
    viewer.load_text(
        include_str!("../../../../../axmol-io/tests/fixtures/rcsb/1crn.pdb"),
        ImportFormat::Pdb,
        "crambin",
    );
    viewer.run_command("show cartoon");
    viewer.run_command("select region, name CA and resi 7-8");
    viewer.run_command("cartoon dash, region");
    let molecule = viewer.mol.as_ref().unwrap();
    let mask = molecule.cartoon_dash.clone().unwrap();
    for (atom, &dashed) in molecule.atoms.iter().zip(&mask) {
        assert_eq!(dashed, matches!(atom.residue_key.get(), 7 | 8));
    }
    viewer.run_command("cartoon automatic, resi 7");
    let molecule = viewer.mol.as_ref().unwrap();
    assert!(
        molecule
            .atoms
            .iter()
            .zip(molecule.cartoon_dash.as_ref().unwrap())
            .all(|(atom, &dashed)| dashed == (atom.residue_key.get() == 8))
    );
    viewer.run_command("undo");
    assert_eq!(
        viewer.mol.as_ref().unwrap().cartoon_dash.as_ref(),
        Some(&mask)
    );
    assert!(viewer.style.cartoon);
    viewer.save_session(&path, false).unwrap();
    let mut saved = payload(&path);
    assert_eq!(saved["schema_minor"], CARTOON_DASH_MINOR);
    viewer.run_command("cartoon automatic");
    assert!(viewer.mol.as_ref().unwrap().cartoon_dash.is_none());
    viewer.open_session(&path).unwrap();
    assert_eq!(
        viewer.mol.as_ref().unwrap().cartoon_dash.as_ref(),
        Some(&mask)
    );
    saved["sources"][0]["state"]["view"]["cartoon_dash"][0] = json!("missing-atom");
    container::write(&path, &saved).unwrap();
    assert!(viewer.open_session(&path).is_err());
    assert_eq!(
        viewer.mol.as_ref().unwrap().cartoon_dash.as_ref(),
        Some(&mask)
    );
}

#[test]
fn putty_mapping_settings_restore_atomically_without_changing_other_objects() {
    use crate::{scalar_color::ScalarField, scene::PuttyStyle};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("putty.axmol");
    let mut viewer = app();
    viewer.load_text(MODELS, ImportFormat::Pdb, "models.pdb");
    let putty = |style: &Style| style.representation_styles.cartoon.putty;
    viewer.run_command("set cartoon_putty_attribute, occupancy");
    viewer.run_command("set cartoon_putty_radius_range, 0.8:1.2");
    viewer.run_command("set cartoon_putty_radius_range, 1.2:0.8");
    viewer.run_command("set cartoon_putty_power, 2");
    let expected = PuttyStyle {
        attribute: ScalarField::Occupancy,
        radius_range: [0.8, 1.2],
        power: 2.0,
    };
    assert_eq!(putty(&viewer.style), expected);
    viewer.run_command("undo");
    viewer.run_command("undo");
    assert_eq!(
        putty(&viewer.style).radius_range.map(f32::to_bits),
        PuttyStyle::DEFAULT_RANGE.map(f32::to_bits)
    );
    viewer.run_command("redo");
    viewer.run_command("redo");
    viewer.save_session(&path, false).unwrap();
    let saved = payload(&path);
    assert_eq!(saved["schema_minor"], PUTTY_MAPPING_MINOR);
    viewer.run_command("unset cartoon_putty_radius_range");
    viewer.open_session(&path).unwrap();
    assert_eq!(putty(&viewer.style), expected);
    let probe = axmol_io::import_text(ImportFormat::Xyz, "1\nprobe\nC 0 0 0\n").unwrap();
    viewer.append_result(probe, "probe.xyz".into()).unwrap();
    assert_eq!(putty(&viewer.style), expected);
    viewer.run_command("unset cartoon_putty_attribute");
    viewer.run_command("unset cartoon_putty_radius_range");
    viewer.run_command("unset cartoon_putty_power");
    viewer.save_session(&path, false).unwrap();
    viewer.open_session(&path).unwrap();
    assert_eq!(putty(&viewer.style), PuttyStyle::default());
    assert_eq!(putty(&viewer.other_objects[0].style), expected);
}

#[test]
fn backbone_sampling_rejects_invalid_values_and_restores_each_axis() {
    use crate::scene::BackboneRadialSegments;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("quality.axmol");
    let mut viewer = app();
    viewer.load_text(MODELS, ImportFormat::Pdb, "models.pdb");
    viewer.run_command("set cartoon_sampling, 14");
    viewer.run_command("set cartoon_sampling, 13");
    viewer.run_command("set cartoon_radial_segments, 16");
    viewer.run_command("set cartoon_radial_segments, 12");
    let expected = BackboneSampling {
        longitudinal: 14,
        radial: BackboneRadialSegments::Sixteen,
    };
    assert_eq!(
        viewer.style.representation_styles.cartoon.sampling,
        expected
    );
    viewer.run_command("undo");
    assert_eq!(
        viewer.style.representation_styles.cartoon.sampling.radial,
        BackboneRadialSegments::Eight
    );
    viewer.run_command("redo");
    viewer.save_session(&path, false).unwrap();
    let mut saved = payload(&path);
    assert_eq!(saved["schema_minor"], BACKBONE_SAMPLING_MINOR);
    viewer.run_command("unset cartoon_sampling");
    viewer.open_session(&path).unwrap();
    assert_eq!(
        viewer.style.representation_styles.cartoon.sampling,
        expected
    );
    saved["view"]["style"]["representation_styles"]["cartoon"]["sampling"]["longitudinal"] =
        json!(13);
    container::write(&path, &saved).unwrap();
    assert!(viewer.open_session(&path).is_err());
    assert_eq!(
        viewer.style.representation_styles.cartoon.sampling,
        expected
    );
}
