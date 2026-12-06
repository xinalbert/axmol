use std::{fs::File, io::Write as _};

use axmol_io::{
    FileImportError, import_fasta_file, import_fasta_file_cancellable, import_fasta_text,
    is_fasta_path,
};

#[test]
fn fasta_keeps_definitions_order_case_gaps_and_stops() {
    let records = import_fasta_text("\u{feff}>repeat nucléotide\r\naCGT Ryn\r\n\r\nNN-\r\n>protein\r\nMK xzUo*\r\n>protein\r\nAX\r\n").unwrap();
    let records: Vec<_> = records.iter().map(|r| (r.header(), r.sequence())).collect();
    assert_eq!(
        records,
        [
            ("repeat nucléotide", "aCGTRynNN-"),
            ("protein", "MKxzUo*"),
            ("protein", "AX")
        ]
    );
}

#[test]
fn fasta_reports_source_lines_for_invalid_records() {
    for (source, expected) in [
        ("", 1),
        ("\nacgt", 2),
        (">\nACGT", 1),
        (">one\n>two\nAC", 1),
        (">one\nAC\n>two\n", 3),
        (">one\nA2", 2),
        (">one\nÅ", 2),
    ] {
        assert!(
            matches!(import_fasta_text(source), Err(FileImportError::Fasta { line, .. }) if line == expected)
        );
    }
}

#[test]
fn fasta_gzip_is_routed_and_can_be_cancelled() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("example.FA.GZ");
    let mut writer =
        flate2::write::GzEncoder::new(File::create(&path).unwrap(), flate2::Compression::fast());
    writer.write_all(b">example\nacgt\n").unwrap();
    writer.finish().unwrap();
    assert!(is_fasta_path(&path));
    assert!(!is_fasta_path(&path.with_extension("pdb")));
    let records = import_fasta_file(&path).unwrap();
    assert_eq!(records[0].sequence(), "acgt");
    assert!(matches!(
        import_fasta_file_cancellable(&path, &|| true),
        Err(FileImportError::Cancelled)
    ));
}
