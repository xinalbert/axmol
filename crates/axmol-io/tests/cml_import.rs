#![allow(
    clippy::float_cmp,
    reason = "import preserves supplied Cartesian coordinates"
)]

use std::io::Write as _;

use axmol_core::{BondOrder, BondSource};
use axmol_io::{
    CoordinateDimension, FileImportError, ImportFormat, detect_text_format, import_cml_text,
    import_file, import_file_cancellable, import_text,
};

const ACETATE: &str = include_str!("fixtures/cml/sodium-acetate.cml");
const ARRAYS: &str = include_str!("fixtures/cml/arrays.cml");
const OPEN_BABEL: &str = include_str!("fixtures/cml/openbabel-compact.cml");

#[test]
fn rdkit_cml_retains_source_identity_coordinates_and_chemistry() {
    assert_eq!(detect_text_format(ACETATE), Some(ImportFormat::Cml));
    let result = import_text(ImportFormat::Cml, ACETATE).unwrap();
    let [structure] = result.structures() else {
        panic!("expected one acetate record");
    };
    assert!(result.diagnostics().is_empty());
    assert_eq!(structure.provenance().format(), ImportFormat::Cml);
    assert!(structure.has_explicit_bond_table());
    let record = structure.record().unwrap();
    assert_eq!(record.name, "Labeled sodium acetate");
    assert_eq!(record.dimension, Some(CoordinateDimension::Two));
    assert_eq!(record.atoms[0].isotope, Some(13));
    let atoms = structure.topology().atoms();
    assert_eq!(
        atoms
            .iter()
            .map(axmol_core::Atom::formal_charge)
            .collect::<Vec<_>>(),
        [Some(0), Some(0), Some(0), Some(-1), Some(1)]
    );
    assert_eq!(atoms[4].element().symbol(), Some("Na"));
    for (index, atom) in atoms.iter().enumerate() {
        assert_eq!(
            atom.source_ids().file_atom_id.as_deref(),
            Some(format!("a{index}").as_str())
        );
    }
    assert_eq!(
        structure.frames()[0]
            .present_positions()
            .map(|(_, point)| point)
            .collect::<Vec<_>>(),
        [
            [-1.299_038, -0.75, 0.0],
            [0.0; 3],
            [0.0, 1.5, 0.0],
            [1.299_038, -0.75, 0.0],
            [0.0, 2.5, 0.0]
        ]
    );
    for (bond, (first, second, order)) in structure.topology().bonds().iter().zip([
        (0, 1, BondOrder::Single),
        (1, 2, BondOrder::Double),
        (1, 3, BondOrder::Single),
    ]) {
        assert_eq!(bond.atom_a(), atoms[first].key());
        assert_eq!(bond.atom_b(), atoms[second].key());
        assert_eq!(bond.order(), order);
        assert_eq!(bond.source(), BondSource::ExplicitFile);
    }
    assert_eq!(structure.topology().bonds().len(), 3);
}

#[test]
fn compact_prefixed_records_survive_gzip_and_preserve_zero_bond_tables() {
    assert_eq!(detect_text_format(ARRAYS), Some(ImportFormat::Cml));
    let file = tempfile::Builder::new()
        .suffix(".CML.GZ")
        .tempfile()
        .unwrap();
    let mut encoder = flate2::write::GzEncoder::new(file.as_file(), flate2::Compression::fast());
    encoder.write_all(ARRAYS.as_bytes()).unwrap();
    encoder.finish().unwrap();
    let result = import_file(file.path()).unwrap();
    let [benzene, unbonded] = result.structures() else {
        panic!("expected two CML records");
    };
    assert_eq!(benzene.record().unwrap().name, "Benzene & ring coordinates");
    assert_eq!(
        benzene.record().unwrap().dimension,
        Some(CoordinateDimension::Three)
    );
    assert_eq!(
        benzene.frames()[0].present_positions().next().unwrap().1,
        [1.4, 0.0, 2.0]
    );
    assert_eq!(benzene.topology().bonds().len(), 6);
    assert!(
        benzene
            .topology()
            .bonds()
            .iter()
            .all(|bond| bond.order() == BondOrder::Aromatic)
    );
    assert!(unbonded.has_explicit_bond_table());
    assert_eq!(unbonded.topology().atoms().len(), 2);
    assert_eq!(
        unbonded.topology().atoms()[0]
            .source_ids()
            .file_atom_id
            .as_deref(),
        Some("C.1")
    );
    assert!(unbonded.topology().bonds().is_empty());
    assert!(matches!(
        import_file_cancellable(file.path(), &|| true),
        Err(FileImportError::Cancelled)
    ));
    let other = tempfile::Builder::new().suffix(".pdb").tempfile().unwrap();
    std::fs::write(other.path(), ACETATE).unwrap();
    assert!(matches!(
        import_file(other.path()),
        Err(FileImportError::FormatMismatch {
            expected: ImportFormat::Pdb,
            detected: ImportFormat::Cml
        })
    ));
}

#[test]
fn open_babel_compact_records_retain_charge_isotope_and_bonds() {
    let result = import_cml_text(OPEN_BABEL).unwrap();
    let [first, second] = result.structures() else {
        panic!("expected two Open Babel records");
    };
    let atoms = &first.record().unwrap().atoms;
    assert_eq!(atoms[0].isotope, None);
    assert_eq!(atoms[2].isotope, Some(18));
    assert_eq!(first.topology().atoms()[1].formal_charge(), Some(1));
    assert_eq!(first.topology().bonds().len(), 2);
    assert_eq!(first.topology().bonds()[1].order(), BondOrder::Double);
    assert_eq!(
        first.frames()[0].present_positions().nth(2).unwrap().1,
        [-0.4, 1.2, 0.0]
    );
    assert!(second.has_explicit_bond_table());
    assert!(second.topology().bonds().is_empty());
    assert_eq!(result.diagnostics().len(), 1);
    assert!(result.diagnostics()[0].message().contains("bondStereo"));
}

#[test]
fn rejects_malformed_records_with_source_diagnostics() {
    for (input, diagnostic) in [
        (
            ACETATE.replace("a1 a3", "a1 unknown"),
            "CML line 15: bond references unknown atom id",
        ),
        (
            ACETATE.replace("id=\"a4\"", "id=\"a0\""),
            "CML line 10: duplicate atom id",
        ),
        (
            ACETATE.replace("a1 a3", "a1 a0"),
            "duplicate bond endpoints",
        ),
        (
            ACETATE.replace("x2=\"0.000000\" y2=\"2.500000\"", "x2=\"0.000000\""),
            "incomplete CML Cartesian",
        ),
        (
            ACETATE.replace("x2=\"-1.299038\"", "x2=\"NaN\""),
            "coordinates must be finite",
        ),
        (
            ARRAYS.replace("A A A A A A", "A A"),
            "mismatched compact order column length",
        ),
        (
            ARRAYS.replace("C.2 C.3 C.4 C.5 C.6 C.1", "C.1 C.3 C.4 C.5 C.6 C.1"),
            "self-bond",
        ),
        (
            ACETATE.replace("</molecule>", "</molecle>"),
            "expected 'molecule'",
        ),
        (
            ACETATE.replace(
                "<cml xmlns=",
                "<!DOCTYPE cml [<!ENTITY bad SYSTEM 'file:///nonexistent'>]><cml xmlns=",
            ),
            "DTD",
        ),
        (
            ACETATE.replace("id=\"m-1\"", "ref=\"m-1\""),
            "molecule references are unsupported",
        ),
        (
            OPEN_BABEL.replace(
                "<bondArray atomRef1=\" a2 a1\" atomRef2=\" a1 a3\" order=\" 1 2\"/>",
                "<bondArray><stringArray builtin=\"atomRef\">a2 a1</stringArray></bondArray>",
            ),
            "legacy CML builtin arrays are unsupported",
        ),
    ] {
        let error = import_cml_text(&input).unwrap_err().to_string();
        assert!(
            error.contains(diagnostic),
            "expected {diagnostic:?} in {error:?}"
        );
    }
}
