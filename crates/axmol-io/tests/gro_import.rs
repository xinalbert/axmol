use std::{fs, io::Write};

use axmol_io::{
    ImportDiagnostic, ImportDiagnosticCode, ImportFormat, detect_text_format, import_file,
    import_text,
};
use flate2::{Compression, write::GzEncoder};

const GRO: &str = include_str!("fixtures/snapshot.gro");

fn assert_close(left: f64, right: f64) {
    assert!((left - right).abs() < 1e-10, "{left} != {right}");
}

#[test]
fn preserves_order_source_numbers_and_triclinic_cell() {
    let result = import_text(ImportFormat::Gro, GRO).unwrap();
    let [structure] = result.structures() else {
        panic!("expected a single structure");
    };
    assert_eq!(structure.provenance().format(), ImportFormat::Gro);
    assert_eq!(
        structure.record().unwrap().name,
        "AXMol test snapshot t= 2.5"
    );
    let topology = structure.topology();
    assert!(topology.bonds().is_empty());
    assert_eq!(topology.chains().len(), 1);
    assert_eq!(topology.residues().len(), 2);
    assert_eq!(
        topology.residues()[0].auth_sequence().unwrap().raw(),
        "99999"
    );
    assert_eq!(topology.residues()[1].auth_sequence().unwrap().raw(), "0");
    let atoms: Vec<_> = topology
        .atoms()
        .iter()
        .map(|atom| {
            (
                atom.name(),
                atom.source_ids().serial,
                atom.element().symbol(),
            )
        })
        .collect();
    assert_eq!(
        atoms,
        [
            ("N", Some(99999), Some("N")),
            ("CA", Some(0), Some("C")),
            ("OW", Some(99999), Some("O")),
        ]
    );
    let frame = &structure.frames()[0];
    assert_close(frame.time_ps().unwrap(), 2.5);
    for ((_, position), expected) in
        frame
            .present_positions()
            .zip([[-1.0, 0.0, 0.0], [0.5, 0.0, 0.0], [0.0, 1.0, 1.25]])
    {
        for (value, expected) in position.into_iter().zip(expected) {
            assert_close(value, expected);
        }
    }
    let cell = frame.unit_cell().unwrap();
    let b = 925.0_f64.sqrt();
    let c = 1681.25_f64.sqrt();
    for (actual, expected) in cell.lengths_angstrom().into_iter().zip([20.0, b, c]) {
        assert_close(actual, expected);
    }
    let expected_angles = [200.0 / (b * c), -5.0 / c, 5.0 / b];
    for (actual, cosine) in cell.angles_degrees().into_iter().zip(expected_angles) {
        assert_close(actual, cosine.acos().to_degrees());
    }
    let [warning] = result.diagnostics() else {
        panic!("expected only one velocity diagnostic");
    };
    assert_eq!(warning.location().line(), 3);
    assert_eq!(warning.code(), ImportDiagnosticCode::UnsupportedFeature);
}

#[test]
fn recognizes_paste_and_gzip_with_a_free_form_title() {
    let text = GRO.replacen("AXMol test snapshot", "data_title", 1);
    assert_eq!(detect_text_format(&text), Some(ImportFormat::Gro));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("snapshot.GRO.GZ");
    let mut gzip = GzEncoder::new(fs::File::create(&path).unwrap(), Compression::default());
    gzip.write_all(text.as_bytes()).unwrap();
    gzip.finish().unwrap();
    let result = import_file(path).unwrap();
    assert_eq!(
        result.structures()[0].provenance().format(),
        ImportFormat::Gro
    );
}

#[test]
fn infers_elements_from_numbered_ligand_atom_names() {
    let input = concat!(
        "numbered ligand atoms\n5\n",
        "    1LIG    C1x    1   0.000   0.000   0.000\n",
        "    1LIG    O2x    2   0.100   0.000   0.000\n",
        "    1LIG   H12x    3   0.000   0.100   0.000\n",
        "    1LIG    Cl1    4   0.000   0.000   0.100\n",
        "    1LIG    CA1    5  -0.100   0.000   0.000\n",
        "2 2 2\n",
    );
    let result = import_text(ImportFormat::Gro, input).unwrap();
    let symbols: Vec<_> = result.structures()[0]
        .topology()
        .atoms()
        .iter()
        .map(|atom| atom.element().symbol())
        .collect();
    assert_eq!(symbols, [Some("C"), Some("O"), Some("H"), Some("Cl"), None]);
}

#[test]
fn reads_five_decimals_and_reports_unknown_elements_and_title_time() {
    let input = concat!(
        "unknown ligand t=nope\n1\n",
        "    1LIG     CA    1-123.45678-124.56789 125.67891\n",
        "0 0 0\n",
    );
    let result = import_text(ImportFormat::Gro, input).unwrap();
    let structure = &result.structures()[0];
    let position = structure.frames()[0].present_positions().next().unwrap().1;
    assert_close(position[0], -1234.5678);
    assert_close(position[1], -1245.6789);
    assert_close(position[2], 1256.7891);
    assert!(structure.frames()[0].unit_cell().is_none());
    assert!(structure.frames()[0].time_ps().is_none());
    assert!(structure.topology().atoms()[0].element().symbol().is_none());
    let codes: Vec<_> = result
        .diagnostics()
        .iter()
        .map(ImportDiagnostic::code)
        .collect();
    assert_eq!(
        codes,
        [
            ImportDiagnosticCode::InvalidOptionalField,
            ImportDiagnosticCode::MissingElement
        ]
    );
}

#[test]
fn rejects_truncated_and_unsupported_snapshots_with_line_numbers() {
    for (input, line, message) in [
        (
            GRO.replacen("\n3\n", "\n4\n", 1),
            6,
            "invalid residue number",
        ),
        (GRO.replacen("  0.0300", "", 1), 3, "velocity triplet"),
        (
            GRO.replacen("0 -0.5", "0.2 -0.5", 1),
            6,
            "vector convention",
        ),
        (
            GRO.replacen("2.0 3.0 4.0 0 0 0.5 0 -0.5 0.75", "2.0 3.0", 1),
            6,
            "box values",
        ),
        (
            GRO.replacen("2.0 3.0 4.0 0 0 0.5 0 -0.5 0.75\n", "", 1),
            6,
            "box values",
        ),
        (GRO.repeat(2), 7, "first snapshot"),
    ] {
        let error = import_text(ImportFormat::Gro, &input)
            .unwrap_err()
            .to_string();
        assert!(error.starts_with(&format!("GRO line {line}:")), "{error}");
        assert!(error.contains(message), "{error}");
    }
}
