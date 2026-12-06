use std::{fs, path::PathBuf};

use axmol_core::{BondOrder, BondSource};
use axmol_io::{ImportFormat, PartialChargeSource, import_file, import_file_cancellable};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/tpr")
        .join(name)
}

#[test]
fn gromacs_molecule_blocks_keep_order_and_only_connecting_bonds() {
    let imported = import_file(fixture("tpr-2025.2-connectivity.tpr")).unwrap();
    let structure = &imported.structures()[0];
    let topology = structure.topology();
    let names: Vec<_> = topology
        .atoms()
        .iter()
        .map(axmol_core::Atom::name)
        .collect();
    assert_eq!(names, ["C1", "C2", "C3", "C4", "C1", "C2", "C3"]);
    assert_eq!(topology.chains().len(), 3);
    let bonds: Vec<_> = topology
        .bonds()
        .iter()
        .map(|bond| {
            let serial = |key| topology.atom(key).unwrap().source_ids().serial.unwrap();
            (serial(bond.atom_a()), serial(bond.atom_b()))
        })
        .collect();
    assert_eq!(bonds, [(1, 2), (2, 3), (5, 6), (6, 7)]);
    let frame = &structure.frames()[0];
    let cell = frame.unit_cell().unwrap();
    for (fractional, expected) in [
        ([1.0, 0.0, 0.0], [26.0, 0.0, 0.0]),
        ([0.0, 1.0, 0.0], [4.0, 27.0, 0.0]),
        ([0.0, 0.0, 1.0], [2.0, 3.0, 28.0]),
    ] {
        for (actual, expected) in cell
            .fractional_to_cartesian(fractional)
            .into_iter()
            .zip(expected)
        {
            assert!((actual - expected).abs() < 1e-6);
        }
    }
}

#[test]
fn gromacs_2025_2_mixed_and_double_precision_agree_with_gmx_dump() {
    let expected_positions = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [-0.3, 0.9, 0.0],
        [4.0, 1.0, 0.0],
        [5.0, 1.0, 0.0],
        [3.7, 1.9, 0.0],
        [8.0, 0.0, 1.0],
        [9.0, 0.0, 1.0],
        [7.7, 0.9, 1.0],
        [12.0, 1.0, 0.0],
        [13.0, 1.0, 0.0],
        [11.7, 1.9, 0.0],
    ];
    for (precision, tolerance) in [("mixed", 1e-6), ("double", 1e-12)] {
        let imported = import_file(fixture(&format!("tpr-2025.2-{precision}.tpr"))).unwrap();
        assert!(imported.diagnostics().is_empty());
        let [structure] = imported.structures() else {
            panic!("expected one record")
        };
        assert_eq!(structure.provenance().format(), ImportFormat::Tpr);
        assert!(structure.has_explicit_bond_table());
        let topology = structure.topology();
        assert_eq!(topology.chains().len(), 4);
        assert_eq!(topology.residues().len(), 4);
        assert_eq!(topology.atoms().len(), 12);
        for (i, atom) in topology.atoms().iter().enumerate() {
            let (name, element, charge) = [
                ("OW", "O", -0.834),
                ("HW1", "H", 0.417),
                ("HW2", "H", 0.417),
            ][i % 3];
            assert_eq!(atom.name(), name);
            assert_eq!(atom.element().symbol(), Some(element));
            assert_eq!(
                atom.source_ids().serial,
                Some(i32::try_from(i + 1).unwrap())
            );
            let annotation = &structure.record().unwrap().atoms[i];
            assert_eq!(
                annotation.partial_charge_source,
                Some(PartialChargeSource::Tpr)
            );
            assert_eq!(
                annotation.source_type.as_deref(),
                Some(if i % 3 == 0 { "OW" } else { "HW" })
            );
            assert!((annotation.partial_charge.unwrap() - charge).abs() < tolerance);
        }
        let bonds: Vec<_> = topology
            .bonds()
            .iter()
            .map(|bond| {
                assert_eq!(bond.source(), BondSource::ExplicitFile);
                assert_eq!(bond.order(), BondOrder::Unknown);
                let serial = |key| topology.atom(key).unwrap().source_ids().serial.unwrap();
                (serial(bond.atom_a()), serial(bond.atom_b()))
            })
            .collect();
        assert_eq!(
            bonds,
            [
                (1, 2),
                (1, 3),
                (4, 5),
                (4, 6),
                (7, 8),
                (7, 9),
                (10, 11),
                (10, 12)
            ]
        );
        let frame = &structure.frames()[0];
        for ((_, position), expected) in frame.present_positions().zip(expected_positions) {
            for (actual, expected) in position.into_iter().zip(expected) {
                assert!(
                    (actual - expected).abs() < tolerance,
                    "{precision} {actual} != {expected}"
                );
            }
        }
        assert_eq!(
            frame
                .unit_cell()
                .unwrap()
                .lengths_angstrom()
                .map(f64::to_bits),
            [20.0_f64.to_bits(); 3]
        );
    }
}

#[test]
fn rejects_wrong_version_and_truncated_body_and_can_cancel() {
    let path = fixture("tpr-2025.2-mixed.tpr");
    assert!(
        import_file_cancellable(&path, &|| true)
            .unwrap_err()
            .to_string()
            .contains("cancelled")
    );
    let file = tempfile::Builder::new().suffix(".tpr").tempfile().unwrap();
    let mut bytes = fs::read(&path).unwrap();
    bytes[31] = 136;
    fs::write(file.path(), &bytes).unwrap();
    assert!(
        import_file(file.path())
            .unwrap_err()
            .to_string()
            .contains("unsupported TPX version")
    );
    bytes[31] = 137;
    bytes.truncate(bytes.len() - 4);
    fs::write(file.path(), &bytes).unwrap();
    assert!(
        import_file(file.path())
            .unwrap_err()
            .to_string()
            .contains("declared body size")
    );
}
