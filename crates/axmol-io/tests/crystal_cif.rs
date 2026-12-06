use std::{collections::HashSet, io::Write};

use axmol_core::{BondOrder, BondSource};
use axmol_io::{ImportDiagnosticCode, ImportFormat, import_file, import_mmcif_text};

const SKEW: &str = include_str!("fixtures/crystal/skew.cif");
const HALITE: &str = include_str!("fixtures/crystal/9008678.cif");

#[test]
fn skew_cell_preserves_source_sites_and_only_bonds_in_the_displayed_cell() {
    let result = import_mmcif_text(SKEW).unwrap();
    let [record] = result.structures() else {
        panic!("expected one structure block");
    };
    assert_eq!(record.provenance().format(), ImportFormat::CrystalCif);
    assert_eq!(record.record().unwrap().name, "skew");
    let topology = record.topology();
    let frame = &record.frames()[0];
    let atoms = topology.atoms();
    assert_eq!(atoms.len(), 6);
    assert_eq!(
        atoms
            .iter()
            .map(axmol_core::Atom::key)
            .collect::<HashSet<_>>()
            .len(),
        6
    );
    assert_eq!(atoms[0].source_ids().file_atom_id.as_deref(), Some("C1"));
    assert_eq!(atoms[1].source_ids().file_atom_id.as_deref(), Some("C1"));
    assert_eq!(atoms[4].element().symbol(), Some("Zn"));
    assert_eq!(atoms[5].element().symbol(), Some("Zn"));
    let positions: Vec<_> = frame
        .present_positions()
        .map(|(_, position)| position)
        .collect();
    let sqrt_three = 3.0_f64.sqrt();
    for (actual, expected) in positions.into_iter().zip([
        [3.0, 2.0 * sqrt_three, 9.0],
        [17.0, 8.0 * sqrt_three, 21.0],
        [4.0, 2.0 * sqrt_three, 9.0],
        [16.0, 8.0 * sqrt_three, 21.0],
        [0.0; 3],
        [0.0; 3],
    ]) {
        for (actual, expected) in actual.into_iter().zip(expected) {
            assert!(
                (actual - expected).abs() < 1.0e-10,
                "{actual} != {expected}"
            );
        }
    }
    for atom in &atoms[..2] {
        let index = topology.atom_index(atom.key()).unwrap();
        assert_eq!(frame.occupancy(index), Some(0.75));
        let expected = 8.0 * std::f32::consts::PI.powi(2) * 0.02;
        assert!((frame.b_factor(index).unwrap() - expected).abs() < 1.0e-6);
    }
    assert!(frame.unit_cell().is_some());
    assert_eq!(topology.bonds().len(), 2);
    for (bond, [a, b]) in topology.bonds().iter().zip([[0, 2], [1, 3]]) {
        assert_eq!(bond.atom_a(), atoms[a].key());
        assert_eq!(bond.atom_b(), atoms[b].key());
        assert_eq!(bond.order(), BondOrder::Unknown);
        assert_eq!(bond.source(), BondSource::ExplicitFile);
    }
    let [warning] = result.diagnostics() else {
        panic!("expected one cross-cell bond warning");
    };
    assert_eq!(warning.code(), ImportDiagnosticCode::UnresolvedConnection);
}

#[test]
fn cod_halite_expands_to_eight_sites_and_gzip_preserves_both_blocks() {
    let input = format!("{HALITE}\n{SKEW}");
    let file = tempfile::Builder::new()
        .suffix(".cif.gz")
        .tempfile()
        .unwrap();
    let mut encoder = flate2::write::GzEncoder::new(file.as_file(), flate2::Compression::fast());
    encoder.write_all(input.as_bytes()).unwrap();
    encoder.finish().unwrap();
    let result = import_file(file.path()).unwrap();
    let [halite, skew] = result.structures() else {
        panic!("expected separate records for halite and skew");
    };
    let atoms = halite.topology().atoms();
    assert_eq!(atoms.len(), 8);
    assert_eq!(skew.topology().atoms().len(), 6);
    let positions = halite.frames()[0]
        .present_positions()
        .map(|(_, position)| position);
    let mut sites = HashSet::new();
    for (atom, position) in atoms.iter().zip(positions) {
        let grid = position.map(|coordinate| {
            let half_cell = 5.64056 / 2.0;
            let index = i32::from(coordinate > half_cell / 2.0);
            assert!((coordinate - f64::from(index) * half_cell).abs() < 1.0e-10);
            index
        });
        let element = if grid.into_iter().sum::<i32>() % 2 == 0 {
            "Na"
        } else {
            "Cl"
        };
        assert_eq!(atom.element().symbol(), Some(element));
        assert!(sites.insert(grid));
    }
    assert_eq!(sites.len(), 8);
    assert!(halite.topology().bonds().is_empty());
}

#[test]
fn missing_operators_and_invalid_required_crystal_fields_are_diagnosed() {
    let no_operators = SKEW.replace(
        "loop_\n_space_group_symop.id\n_space_group_symop.operation_xyz\n2 '-x, -y, -z'\n7 'x, y, z'",
        "_space_group.IT_number 2",
    );
    let result = import_mmcif_text(&no_operators).unwrap();
    assert_eq!(result.structures()[0].topology().atoms().len(), 4);
    assert!(
        result
            .diagnostics()
            .iter()
            .any(|warning| warning.code() == ImportDiagnosticCode::UnsupportedFeature)
    );
    for (valid, invalid, reason) in [
        ("_cell.angle_gamma 60", "_cell.angle_gamma 0", "cell"),
        ("0.10(1) 0.2 0.3", "? 0.2 0.3", "_atom_site_fract_x"),
        ("-x, -y, -z", "x, x, z", "symmetry operation"),
        (
            "7 'x, y, z'",
            "2 'x, y, z'",
            "duplicate symmetry operation id",
        ),
    ] {
        let error = import_mmcif_text(&SKEW.replace(valid, invalid)).unwrap_err();
        assert!(error.to_string().contains(reason), "{error}");
    }
}
