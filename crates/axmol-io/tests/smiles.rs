use std::{cell::Cell, io::Write as _, path::Path};

use axmol_io::{
    FileImportError, SmilesBondOrder as Order, import_smiles_file_cancellable, import_smiles_text,
    import_smiles_text_cancellable, is_smiles_path,
};

#[test]
fn smiles_graph_matches_rdkit_reference_properties() {
    // RDKit 2026.09.3, Chem.MolFromSmiles with removeHs=False.
    let records = import_smiles_text(
        "\u{feff}# a comment\r\nc1cc[nH]c1\tPyrrole\r\n\
         [13CH3:7][C@H](O)C(=O)[O-].[Na+]  Sodium lactate\r\n",
    )
    .unwrap();
    let [ring, salt] = records.as_slice() else {
        panic!("expected two records");
    };
    assert_eq!(ring.name.as_deref(), Some("Pyrrole"));
    assert_eq!(salt.name.as_deref(), Some("Sodium lactate"));
    assert_eq!(
        ring.atoms
            .iter()
            .map(|atom| atom.atomic_number)
            .collect::<Vec<_>>(),
        [6, 6, 6, 7, 6]
    );
    assert!(ring.atoms.iter().all(|atom| atom.aromatic));
    assert_eq!(ring.atoms[3].hydrogen_count, Some(1));
    assert!(ring.bonds.iter().all(|bond| bond.order == Order::Aromatic));
    let edges = |record: &axmol_io::SmilesRecord| {
        let mut edges = record
            .bonds
            .iter()
            .map(|bond| {
                let mut ends = bond.atoms;
                ends.sort_unstable();
                (ends, bond.order)
            })
            .collect::<Vec<_>>();
        edges.sort_unstable_by_key(|edge| edge.0);
        edges
    };
    assert_eq!(
        edges(ring),
        [
            ([0, 1], Order::Aromatic),
            ([0, 4], Order::Aromatic),
            ([1, 2], Order::Aromatic),
            ([2, 3], Order::Aromatic),
            ([3, 4], Order::Aromatic),
        ]
    );
    assert_eq!(
        edges(salt),
        [
            ([0, 1], Order::Single),
            ([1, 2], Order::Single),
            ([1, 3], Order::Single),
            ([3, 4], Order::Double),
            ([3, 5], Order::Single),
        ]
    );
    assert_eq!(
        salt.atoms
            .iter()
            .map(|atom| atom.atomic_number)
            .collect::<Vec<_>>(),
        [6, 6, 8, 6, 8, 8, 11]
    );
    assert_eq!(salt.atoms[0].isotope, Some(13));
    assert_eq!(salt.atoms[0].atom_map, Some(7));
    assert_eq!(salt.atoms[0].hydrogen_count, Some(3));
    assert_eq!(salt.atoms[1].chirality.as_deref(), Some("@"));
    assert_eq!(salt.atoms[5].formal_charge, -1);
    assert_eq!(salt.atoms[6].formal_charge, 1);
    assert_eq!(salt.drawing_positions.len(), salt.atoms.len());
    let [x, y] = salt.drawing_positions[5];
    let [sodium_x, sodium_y] = salt.drawing_positions[6];
    assert!((sodium_x - x).hypot(sodium_y - y) > 1.0);
}

#[test]
fn smiles_retains_alkene_direction_and_draws_e_and_z_on_opposite_sides() {
    let records = import_smiles_text(
        r"C/C=C\C Z
C/C=C/C E
CC#CC triple",
    )
    .unwrap();
    let [cis, trans, triple] = records.as_slice() else {
        panic!("expected three records");
    };
    assert_eq!(cis.bonds[0].direction, Some(('/', 0)));
    assert_eq!(cis.bonds[2].direction, Some(('\\', 2)));
    assert_eq!(trans.bonds[2].direction, Some(('/', 2)));
    assert_eq!(cis.bonds[1].order, Order::Double);
    assert_eq!(triple.bonds[1].order, Order::Triple);
    let same_side = |record: &axmol_io::SmilesRecord| {
        let [left, a, b, right] = record.drawing_positions.as_slice() else {
            panic!("expected four positions");
        };
        let side = |pt: &[f64; 2]| (b[0] - a[0]) * (pt[1] - a[1]) - (b[1] - a[1]) * (pt[0] - a[0]);
        assert!(side(left).abs() > 1.0 && side(right).abs() > 1.0);
        side(left).is_sign_positive() == side(right).is_sign_positive()
    };
    assert!(same_side(cis));
    assert!(!same_side(trans));
}

#[test]
fn smiles_file_handles_gzip_limits_errors_and_cancellation() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("Graph.SMILES.GZ");
    let file = std::fs::File::create(&path).unwrap();
    let mut gzip = flate2::write::GzEncoder::new(file, flate2::Compression::fast());
    gzip.write_all(b"CCO Ethanol\r\nCC(=O)O Acetic acid\r\n")
        .unwrap();
    gzip.finish().unwrap();
    assert!(is_smiles_path(&path));
    assert!(!is_smiles_path(Path::new("structure.pdb.gz")));
    let records = import_smiles_file_cancellable(&path, &|| false).unwrap();
    assert_eq!(records[0].name.as_deref(), Some("Ethanol"));
    assert_eq!(records[1].name.as_deref(), Some("Acetic acid"));
    for malformed in ["CC(\n", "C1CC\n", "CCO>>CC=O\n", "CCO |$foo$|\n", "CCO?\n"] {
        let input = format!("CCO Valid\n# skipped\n{malformed}");
        assert!(
            matches!(
                import_smiles_text(&input),
                Err(FileImportError::Smiles { line: 3, .. })
            ),
            "{malformed}"
        );
    }
    assert!(matches!(
        import_smiles_text(&"C".repeat(513)),
        Err(FileImportError::Smiles { line: 1, .. })
    ));
    assert!(matches!(
        import_smiles_text("# no records"),
        Err(FileImportError::Smiles { line: 1, .. })
    ));
    let calls = Cell::new(0);
    let cancel = || {
        calls.set(calls.get() + 1);
        calls.get() >= 4
    };
    assert!(matches!(
        import_smiles_text_cancellable("CCO\nCCN", &cancel),
        Err(FileImportError::Cancelled)
    ));
}
