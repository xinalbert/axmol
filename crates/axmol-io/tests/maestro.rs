use std::{cell::Cell, fs, io::Write};

use axmol_core::{BondKind, BondOrder, BondSource};
use axmol_io::{
    FileImportError, ImportFormat, PartialChargeSource, detect_text_format, import_file,
    import_file_cancellable, import_maestro_text,
};
use flate2::{Compression, write::GzEncoder};

const RDKIT: &str = include_str!("fixtures/maestro/rdkit.mae");
const RESIDUES: &str = include_str!("fixtures/maestro/residue-fields.mae");

#[test]
fn rdkit_records_preserve_coordinates_elements_and_explicit_connectivity() {
    assert_eq!(detect_text_format(RDKIT), Some(ImportFormat::Maestro));
    let imported = import_maestro_text(RDKIT).unwrap();
    let [acetate, ethyne, neon] = imported.structures() else {
        panic!("expected three independent CT records");
    };
    assert_eq!(acetate.record().unwrap().name, "Sodium \"acetate\"");
    assert_eq!(ethyne.record().unwrap().name, "Ethyne");
    assert_eq!(neon.record().unwrap().name, "Neon");
    let atoms = acetate.topology().atoms();
    let charges = atoms
        .iter()
        .map(|atom| atom.formal_charge().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(charges, [0, 0, 0, -1, 1]);
    for (index, atom) in atoms.iter().enumerate() {
        assert_eq!(
            atom.source_ids().file_atom_id,
            Some((index + 1).to_string())
        );
    }
    let positions = acetate.frames()[0]
        .present_positions()
        .map(|(_, point)| point)
        .collect::<Vec<_>>();
    assert_eq!(
        positions,
        [
            [0., 0., 0.25],
            [1.5, 0., 0.25],
            [2.2, 1.05, 0.25],
            [2.2, -1.05, 0.25],
            [-2., -0.5, 0.75]
        ]
    );
    let bonds = acetate.topology().bonds();
    assert_eq!(bonds.len(), 3);
    assert_eq!(bonds[1].atom_a(), atoms[1].key());
    assert_eq!(bonds[1].atom_b(), atoms[2].key());
    assert_eq!(bonds[1].order(), BondOrder::Double);
    assert!(
        bonds
            .iter()
            .all(|bond| bond.source() == BondSource::ExplicitFile)
    );
    assert_eq!(ethyne.topology().bonds()[0].order(), BondOrder::Triple);
    assert_eq!(neon.topology().atoms()[0].element().symbol(), Some("Ne"));
    assert_eq!(
        neon.topology().atoms()[0]
            .source_ids()
            .file_atom_id
            .as_deref(),
        Some("1")
    );
    assert!(neon.topology().bonds().is_empty() && neon.has_explicit_bond_table());
}

#[test]
fn residue_fields_and_optional_charges_preserve_source_identity() {
    assert_eq!(detect_text_format(RESIDUES), Some(ImportFormat::Maestro));
    let imported = import_maestro_text(RESIDUES).unwrap();
    let structure = &imported.structures()[0];
    let topology = structure.topology();
    assert_eq!(topology.chains()[0].auth_asym_id(), Some("B"));
    assert_eq!(topology.chains()[1].auth_asym_id(), Some("W"));
    assert_eq!(topology.residues()[0].name(), "ALA");
    assert_eq!(
        topology.residues()[0].auth_sequence().unwrap().numeric(),
        Some(-2)
    );
    assert_eq!(topology.residues()[0].insertion_code(), Some("A"));
    assert_eq!(topology.residues()[1].name(), "HOH");
    assert_eq!(topology.atoms()[1].name(), "CA");
    assert_eq!(topology.atoms()[3].formal_charge(), Some(-1));
    assert_eq!(topology.bonds().len(), 2);
    assert_eq!(topology.bonds()[0].kind(), BondKind::Covalent);
    assert_eq!(topology.bonds()[1].order(), BondOrder::Double);
    let record = structure.record().unwrap();
    assert_eq!(
        record.properties,
        [(
            "s_ax_note".to_owned(),
            "Embedded punctuation { } and :::".to_owned()
        )]
    );
    assert_eq!(record.atoms[0].partial_charge, Some(-0.2));
    assert_eq!(
        record.atoms[0].partial_charge_source,
        Some(PartialChargeSource::Maestro)
    );
    assert_eq!(record.atoms[0].source_type.as_deref(), Some("22"));
    assert_eq!(record.atoms[1].partial_charge, None);
    assert_eq!(record.atoms[1].partial_charge_source, None);
}

#[test]
fn rdkit_protein_retains_chain_and_residue_names() {
    let imported = import_maestro_text(include_str!("fixtures/maestro/1crn-rdkit.mae")).unwrap();
    let structure = &imported.structures()[0];
    let topology = structure.topology();
    assert_eq!(topology.atoms().len(), 327);
    assert_eq!(topology.bonds().len(), 337);
    assert_eq!(topology.residues().len(), 46);
    assert_eq!(topology.chains()[0].auth_asym_id(), Some("A"));
    assert_eq!(topology.residues()[0].name(), "THR");
    assert_eq!(topology.residues()[45].name(), "ASN");
    assert_eq!(topology.atoms()[0].name(), "N");
    assert_eq!(
        structure.frames()[0]
            .present_positions()
            .next()
            .unwrap()
            .1
            .map(f64::to_bits),
        [17.047_f64, 14.099, 3.625].map(f64::to_bits)
    );
    assert!(
        imported
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.message().contains("stereochemistry"))
    );
}

#[test]
fn file_dispatch_checks_maegz_gzip_signatures_and_integrity() {
    let dir = tempfile::tempdir().unwrap();
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(RDKIT.as_bytes()).unwrap();
    let gzip = encoder.finish().unwrap();
    for name in ["sample.MAEGZ", "sample.mae.gz"] {
        let path = dir.path().join(name);
        fs::write(&path, &gzip).unwrap();
        assert_eq!(import_file(&path).unwrap().structures().len(), 3);
        fs::write(&path, &gzip[..gzip.len() - 1]).unwrap();
        assert!(matches!(import_file(&path), Err(FileImportError::Read(_))));
        fs::write(&path, RDKIT).unwrap();
        assert!(matches!(
            import_file(&path),
            Err(FileImportError::CompressionMismatch)
        ));
    }
    let path = dir.path().join("sample.mae");
    fs::write(&path, RDKIT).unwrap();
    let callbacks = Cell::new(0);
    assert!(matches!(
        import_file_cancellable(&path, &|| {
            callbacks.set(callbacks.get() + 1);
            callbacks.get() >= 32
        }),
        Err(FileImportError::Cancelled)
    ));
    fs::write(&path, gzip).unwrap();
    assert!(matches!(
        import_file(&path),
        Err(FileImportError::CompressionMismatch)
    ));
}

#[test]
fn bad_record_fails_with_a_maestro_line_diagnostic() {
    for (source, message) in [
        (
            RESIDUES.replace("2 1 1 2", "2 3 1 2"),
            "conflicting entries",
        ),
        (
            RESIDUES.replace("3 2 3 2", "3 2 5 2"),
            "unknown atom index 5",
        ),
        (
            RESIDUES.replace("6 0 2.01", "6 0 NaN"),
            "coordinates must be finite",
        ),
        (
            RESIDUES.replace("m_atom[4]", "m_atom[5]"),
            "missing property value",
        ),
        (RESIDUES.replace("m_bond[3]", "m_bond[2]"), "expected :::"),
        (RDKIT.replacen("f_m_ct", "p_m_ct", 1), "partial CT"),
        (format!("{RDKIT} p_m_ct {{ ::: }}"), "partial CT"),
    ] {
        let error = import_maestro_text(&source).unwrap_err().to_string();
        assert!(
            error.starts_with("Maestro line ") && error.contains(message),
            "{error}"
        );
    }
}
