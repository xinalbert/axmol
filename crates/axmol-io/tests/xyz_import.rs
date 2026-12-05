use std::io::Write;

use axmol_io::{ImportFormat, detect_text_format, import_file, import_xyz_text};

const XYZ: &str =
    "\u{feff}2\r\n Carbon monoxide \r\nC -0.2 0 0\r\nO 1.0 0 0\r\n\r\n1\r\n\r\nHe 3e-1 -2 4\r\n";

#[test]
fn plain_xyz_preserves_record_boundary_title_element_order_and_angstroms() {
    assert_eq!(detect_text_format(XYZ), Some(ImportFormat::Xyz));
    let result = import_xyz_text(XYZ).unwrap();
    let [first, second] = result.structures() else {
        panic!("expected two independent XYZ records");
    };
    assert_eq!(first.record().unwrap().name, " Carbon monoxide ");
    assert!(second.record().unwrap().name.is_empty());
    assert_eq!(first.provenance().format(), ImportFormat::Xyz);
    assert!(!first.has_explicit_bond_table());
    assert!(first.topology().bonds().is_empty());
    assert_eq!(
        first
            .topology()
            .atoms()
            .iter()
            .map(|atom| atom.element().symbol())
            .collect::<Vec<_>>(),
        [Some("C"), Some("O")]
    );
    assert_eq!(
        first.frames()[0]
            .present_positions()
            .map(|(_, position)| position)
            .collect::<Vec<_>>(),
        [[-0.2, 0.0, 0.0], [1.0, 0.0, 0.0]]
    );
    assert_eq!(
        second.frames()[0]
            .present_positions()
            .next()
            .unwrap()
            .1
            .map(f64::to_bits),
        [0.3, -2.0, 4.0].map(f64::to_bits)
    );
}

#[test]
fn xyz_gzip_dispatch_and_line_diagnostics() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("molecules.XYZ.gz");
    let file = std::fs::File::create(&path).unwrap();
    let mut encoder = flate2::write::GzEncoder::new(file, flate2::Compression::fast());
    encoder.write_all(XYZ.as_bytes()).unwrap();
    encoder.finish().unwrap();
    assert_eq!(import_file(&path).unwrap().structures().len(), 2);

    for (text, error) in [
        ("2\nshort\nO 0 0 0\n", "line 4: missing atom 2 of 2"),
        ("1\nbad\nC NaN 0 0\n", "line 3: coordinates must be finite"),
        (
            "1\nProperties=species:S:1:pos:R:3\nC 0 0 0\n",
            "line 2: extended XYZ",
        ),
        ("1\nbad\n12 0 0 0\n", "line 3: expected an element symbol"),
        ("1\nbad\nC 0 0 0 1\n", "line 3: expected an element symbol"),
    ] {
        assert!(
            import_xyz_text(text)
                .unwrap_err()
                .to_string()
                .contains(error)
        );
    }
}
