use crate::{AxmolApp, surface::PreparedSurface};
use axmol_io::ImportFormat;

const PDB: &str = concat!(
    "MODEL        1\n",
    "ATOM      1  CA  ALA A   1       0.000   0.000   0.000  0.70 10.00           C\n",
    "ATOM      2  CA  ALA A   2       3.800   0.000   0.000  0.70 30.00           C\n",
    "ATOM      3  CA  ALA A   3       7.600   0.000   0.000  0.70                 C\n",
    "ATOM      4  CA  ALA B   1      10.000   0.000   0.000  1.00 90.00           C\n",
    "ENDMDL\n",
    "MODEL        2\n",
    "ATOM      1  CA  ALA A   1       0.000   0.000   0.000  0.70 40.00           C\n",
    "ATOM      2  CA  ALA A   2       3.800   0.000   0.000  0.70 20.00           C\n",
    "ATOM      3  CA  ALA A   3       7.600   0.000   0.000  0.70                 C\n",
    "ATOM      4  CA  ALA B   1      10.000   0.000   0.000  1.00 90.00           C\n",
    "ENDMDL\n",
);

const BLUE: [f32; 3] = [0.15, 0.35, 0.85];
const GRAY: [f32; 3] = [0.90; 3];
const RED: [f32; 3] = [0.82, 0.25, 0.14];

fn assert_color(actual: [f32; 3], expected: [f32; 3]) {
    for (a, b) in actual.into_iter().zip(expected) {
        assert!((a - b).abs() < 1e-6, "{actual:?} != {expected:?}");
    }
}

#[test]
fn console_colors_active_frame_selection_and_preserves_missing_values() {
    let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
    app.load_text(PDB, ImportFormat::Pdb, "scalar.pdb");
    app.run_command("show surface");
    app.run_command("select chain A");
    let molecule = app.mol.as_ref().unwrap();
    let original = molecule.color.clone();
    let key = PreparedSurface::cache_key(molecule, &app.style);

    app.run_command("color b_factor");
    let molecule = app.mol.as_ref().unwrap();
    assert_color(molecule.color[0], BLUE);
    assert_color(molecule.color[1], RED);
    assert_color(molecule.color[2], original[2]);
    assert_color(molecule.color[3], original[3]);
    assert_eq!(PreparedSurface::cache_key(molecule, &app.style), key);
    assert!(app.log.last().unwrap().contains("2 atoms by B-factor"));

    app.run_command("color b_factor 40 10");
    assert!(app.log.last().unwrap().contains("minimum < maximum"));
    assert_color(app.mol.as_ref().unwrap().color[0], BLUE);

    app.run_command("frame 2");
    assert_color(app.mol.as_ref().unwrap().color[0], BLUE);
    app.run_command("color b_factor 20 40");
    assert_color(app.mol.as_ref().unwrap().color[0], RED);
    assert_color(app.mol.as_ref().unwrap().color[1], BLUE);

    app.run_command("color occupancy");
    let colors = &app.mol.as_ref().unwrap().color;
    assert_color(colors[0], GRAY);
    assert_color(colors[1], GRAY);
    assert_color(colors[2], GRAY);
    assert_color(colors[3], original[3]);
    app.run_command("color partial_charge");
    assert!(app.log.last().unwrap().contains("no finite values"));
    assert_color(app.mol.as_ref().unwrap().color[0], GRAY);
}

#[test]
fn console_uses_imported_partial_charges_and_clamps_explicit_range() {
    let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
    app.load_text(
        include_str!("../../../../axmol-io/tests/fixtures/ligands/basic.mol2"),
        ImportFormat::Mol2,
        "charged.mol2",
    );
    app.run_command("color partial_charge -0.2 0.2");
    let colors = &app.mol.as_ref().unwrap().color;
    assert_color(colors[1], RED);
    assert_color(colors[2], BLUE);
    assert_color(colors[3], RED);
    assert!(colors[0][2] > colors[0][0]);
    app.run_command("color partial_charge NaN 0.2");
    assert!(app.log.last().unwrap().contains("finite minimum"));
    assert_color(app.mol.as_ref().unwrap().color[1], RED);
}
