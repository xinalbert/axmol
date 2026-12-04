use std::{fs, io::Write};

use axmol_core::{BondOrder, BondSource};
use axmol_io::{
    CoordinateDimension, FileImportError, ImportDiagnosticCode, ImportFormat, import_file,
    import_text,
};
use flate2::{Compression, write::GzEncoder};

const PDB: &str = include_str!("fixtures/rcsb/1crn.pdb");
const CIF: &str = include_str!("fixtures/rcsb/1crn.cif");
const SDF: &str = include_str!("fixtures/ligands/records.sdf");
const MOL2: &str = include_str!("fixtures/ligands/basic.mol2");

fn compress(text: &str) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(text.as_bytes()).unwrap();
    encoder.finish().unwrap()
}

#[test]
fn imported_compressed_structures_equal_plain_input() {
    let directory = tempfile::tempdir().unwrap();
    for (plain, compressed, contents) in [
        ("1crn.ent", "1crn.PDB.GZ", PDB),
        ("1crn.mmCIF", "1crn.CIF.Gz", CIF),
    ] {
        let plain = directory.path().join(plain);
        let compressed = directory.path().join(compressed);
        fs::write(&plain, contents).unwrap();
        fs::write(&compressed, compress(contents)).unwrap();
        let one = import_file(plain).unwrap();
        let two = import_file(compressed).unwrap();
        assert_eq!(one.diagnostics(), two.diagnostics());
        let one = &one.structures()[0];
        let two = &two.structures()[0];
        assert_eq!(one.provenance(), two.provenance());
        let before = one.topology();
        let after = two.topology();
        assert_eq!(before.atom_count(), 327);
        assert_eq!(before.atom_count(), after.atom_count());
        for (a, b) in before.atoms().iter().zip(after.atoms()) {
            assert_eq!(a.name(), b.name());
            assert_eq!(a.source_ids(), b.source_ids());
            assert_eq!(a.element(), b.element());
            assert_eq!(a.formal_charge(), b.formal_charge());
        }
        let endpoints = |topology: &axmol_core::Topology| {
            topology
                .bonds()
                .iter()
                .map(|bond| {
                    (
                        topology.atom_index(bond.atom_a()),
                        topology.atom_index(bond.atom_b()),
                        bond.order(),
                        bond.source(),
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(endpoints(before), endpoints(after));
        let a = &one.frames()[0];
        let b = &two.frames()[0];
        assert_eq!(a.unit_cell(), b.unit_cell());
        assert!(a.present_positions().eq(b.present_positions()));
    }
}

#[test]
fn reports_mismatched_and_damaged_files() {
    let directory = tempfile::tempdir().unwrap();
    let unknown = directory.path().join("molecule.xyz");
    let wrong_type = directory.path().join("structure.pdb");
    let wrong_wrapper = directory.path().join("plain.pdb.gz");
    let damaged = directory.path().join("damaged.pdb.gz");
    fs::write(wrong_type.as_path(), CIF).unwrap();
    fs::write(wrong_wrapper.as_path(), PDB).unwrap();
    let mut compressed = compress(PDB);
    compressed.truncate(compressed.len() - 5);
    fs::write(damaged.as_path(), compressed).unwrap();
    assert!(matches!(
        import_file(unknown),
        Err(FileImportError::UnsupportedExtension)
    ));
    assert!(matches!(
        import_file(wrong_type),
        Err(FileImportError::FormatMismatch { .. })
    ));
    assert!(matches!(
        import_file(wrong_wrapper),
        Err(FileImportError::CompressionMismatch)
    ));
    assert!(matches!(
        import_file(damaged),
        Err(FileImportError::Read(_))
    ));
    let missing = directory.path().join("missing.pdb");
    fs::write(
        &missing,
        "ATOM      1  C   LIG A   1                          1.00  0.00           C\n",
    )
    .unwrap();
    assert!(matches!(
        import_file(missing),
        Err(FileImportError::Parse(_))
    ));
}

#[test]
fn sdf_preserves_independent_records_and_mdl_fields() {
    let result = import_text(ImportFormat::Sdf, SDF).unwrap();
    assert_eq!(result.diagnostics(), []);
    let [one, zero, three] = result.structures() else {
        panic!("expected three records");
    };
    assert_ne!(one.topology().identity(), zero.topology().identity());
    let metadata = one.record().unwrap();
    assert_eq!(metadata.dimension, Some(CoordinateDimension::Two));
    assert_eq!(
        metadata.properties,
        [("LABEL".to_owned(), "first line\nsecond line".to_owned())]
    );
    assert_eq!(one.topology().atoms()[1].formal_charge(), Some(1));
    assert_eq!(metadata.atoms[2].isotope, Some(18));
    assert_eq!(metadata.atoms[0].stereo_code, Some(1));
    assert_eq!(metadata.bonds[0].stereo_code, Some(1));
    let first_bond = &one.topology().bonds()[0];
    assert_eq!(first_bond.atom_a(), one.topology().atoms()[1].key());
    assert_eq!(first_bond.atom_b(), one.topology().atoms()[0].key());
    assert!(zero.has_explicit_bond_table());
    assert_eq!(zero.topology().bonds().len(), 0);
    assert_eq!(
        three.topology().atoms()[0]
            .source_ids()
            .file_atom_id
            .as_deref(),
        Some("9")
    );
    assert_eq!(three.topology().atoms()[0].formal_charge(), Some(1));
    assert_eq!(three.record().unwrap().atoms[0].stereo_code, Some(2));
    assert_eq!(three.record().unwrap().bonds[0].stereo_code, Some(3));
    let mol = SDF.split("M  END").next().unwrap().to_owned() + "M  END\n";
    assert_eq!(
        import_text(ImportFormat::Mol, &mol)
            .unwrap()
            .structures()
            .len(),
        1
    );
    let missing_coordinate = SDF.replace("1.4000", "  ????");
    let error = import_text(ImportFormat::Sdf, &missing_coordinate).unwrap_err();
    assert!(error.to_string().contains("X coordinate"));
}

#[test]
fn mol2_preserves_sparse_source_ids_bond_types_and_partial_charge() {
    let result = import_text(ImportFormat::Mol2, MOL2).unwrap();
    let molecule = &result.structures()[0];
    let topology = molecule.topology();
    let metadata = molecule.record().unwrap();
    assert_eq!(topology.atoms().len(), 4);
    assert_eq!(topology.bonds().len(), 2);
    assert_eq!(topology.residues().len(), 2);
    assert_eq!(topology.bonds()[0].order(), BondOrder::Aromatic);
    assert_eq!(topology.bonds()[1].order(), BondOrder::Single);
    assert_eq!(topology.bonds()[1].source(), BondSource::ExplicitFile);
    assert_eq!(topology.bonds()[1].atom_a(), topology.atoms()[1].key());
    assert_eq!(topology.bonds()[1].atom_b(), topology.atoms()[2].key());
    assert_eq!(metadata.bonds[1].source_type, "am");
    assert_eq!(metadata.atoms[2].source_type.as_deref(), Some("N.am"));
    assert!((metadata.atoms[0].partial_charge.unwrap() + 0.125).abs() < f64::EPSILON);
    assert_eq!(topology.atoms()[0].formal_charge(), None);
    assert_eq!(
        result.diagnostics()[0].code(),
        ImportDiagnosticCode::UnsupportedFeature
    );
    let broken = MOL2.replace("7 42 80 am", "7 42 500 am");
    let error = import_text(ImportFormat::Mol2, &broken).unwrap_err();
    assert!(error.to_string().contains("unknown atom id 500"));
}
