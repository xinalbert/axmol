use std::{fs, io::Write, path::PathBuf};

use axmol_core::{BondOrder, BondSource};
use axmol_io::{ImportFormat, PartialChargeSource, import_md_topology};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/md_topology")
        .join(name)
}

fn fixture_with_extension(name: &str, content: &str) -> tempfile::NamedTempFile {
    let file = tempfile::Builder::new().suffix(name).tempfile().unwrap();
    fs::write(file.path(), content).unwrap();
    file
}

#[test]
fn amber_prmtop_and_restart_preserve_explicit_connectivity_and_cell() {
    let result = import_md_topology(fixture("water.parm7"), fixture("water.rst7")).unwrap();
    let record = &result.structures()[0];
    assert_eq!(record.provenance().format(), ImportFormat::AmberTopology);
    assert!(record.has_explicit_bond_table());
    let topology = record.topology();
    assert_eq!(topology.residues().len(), 2);
    assert_eq!(topology.atom_count(), 6);
    assert_eq!(topology.atoms()[0].name(), "O");
    assert_eq!(topology.atoms()[0].element().symbol(), Some("O"));
    assert_eq!(topology.atoms()[2].name(), "H2");
    assert_eq!(topology.bonds().len(), 4);
    assert!(topology.bonds().iter().all(|bond| {
        bond.order() == BondOrder::Unknown && bond.source() == BondSource::ExplicitFile
    }));
    let row = &record.record().unwrap().atoms[0];
    assert_eq!(
        row.partial_charge_source,
        Some(PartialChargeSource::AmberTopology)
    );
    assert!((row.partial_charge.unwrap() + 0.834).abs() < 1e-6);
    let frame = &record.frames()[0];
    assert_eq!(frame.time_ps(), Some(1.25));
    assert_close(frame.present_positions().nth(3).unwrap().1, [6.8, 7.2, 8.2]);
    assert_close(
        frame.unit_cell().unwrap().angles_degrees(),
        [81.638_531_3, 87.301_049_1, 83.990_994],
    );
    assert!(
        result
            .diagnostics()
            .iter()
            .any(|note| note.message().contains("velocities"))
    );

    let topology = fs::read_to_string(fixture("water.parm7")).unwrap();
    let periodic =
        "       0       0       0       0       0       0       0       3       3       0";
    assert!(topology.contains(periodic));
    let without_box = topology.replacen(
        periodic,
        "       0       0       0       0       0       0       0       0       3       0",
        1,
    );
    let topology = fixture_with_extension(".prmtop", &without_box);
    let restart = fs::read_to_string(fixture("water.rst7")).unwrap();
    let coordinates = restart.lines().take(5).collect::<Vec<_>>().join("\n");
    let coordinates = fixture_with_extension(".inpcrd", &coordinates);
    let no_box = import_md_topology(topology.path(), coordinates.path()).unwrap();
    assert!(no_box.structures()[0].frames()[0].unit_cell().is_none());
}

#[test]
fn psf_uses_the_segment_and_keeps_its_atom_ids_with_pdb_or_dcd() {
    let psf = fixture("water.psf");
    let pdb = import_md_topology(&psf, fixture("water.pdb")).unwrap();
    let pdb = &pdb.structures()[0];
    assert_eq!(pdb.provenance().format(), ImportFormat::CharmmTopology);
    assert!(pdb.has_explicit_bond_table());
    assert_eq!(pdb.topology().chains()[1].auth_asym_id(), Some("WATB"));
    assert_eq!(pdb.topology().atoms()[3].source_ids().serial, Some(4));
    assert_eq!(pdb.topology().bonds().len(), 4);
    let params = &pdb.record().unwrap().atoms[0];
    assert_eq!(params.source_type.as_deref(), Some("O1"));
    assert_eq!(params.partial_charge, Some(-0.834));
    assert_eq!(
        params.partial_charge_source,
        Some(PartialChargeSource::CharmmTopology)
    );

    let dcd = import_md_topology(&psf, fixture("water.dcd")).unwrap();
    let dcd = &dcd.structures()[0];
    assert_eq!(dcd.frame_count(), 2);
    let second = dcd.load_frame(1).unwrap();
    let first = dcd.load_frame(0).unwrap();
    for ((_, expected), (_, actual)) in pdb.frames()[0]
        .present_positions()
        .zip(first.present_positions())
    {
        assert_close(actual, expected);
    }
    assert!((second.present_positions().next().unwrap().1[0] - 2.5).abs() < 1e-6);
    assert!(first.unit_cell().is_some());
}

fn assert_close(actual: [f64; 3], expected: [f64; 3]) {
    for (actual, expected) in actual.into_iter().zip(expected) {
        assert!((actual - expected).abs() < 1e-6, "{actual} != {expected}");
    }
}

#[test]
fn gzip_text_and_mismatched_pairs_are_handled() {
    let top = tempfile::Builder::new()
        .suffix(".PRMTOP.gz")
        .tempfile()
        .unwrap();
    let mut writer = flate2::write::GzEncoder::new(top.as_file(), flate2::Compression::fast());
    writer
        .write_all(&fs::read(fixture("water.parm7")).unwrap())
        .unwrap();
    writer.finish().unwrap();
    import_md_topology(top.path(), fixture("water.rst7")).unwrap();

    let restart = fs::read_to_string(fixture("water.rst7")).unwrap();
    let wrong_count = fixture_with_extension(".inpcrd", &restart.replacen("    6", "    4", 1));
    let error = import_md_topology(top.path(), wrong_count.path()).unwrap_err();
    assert!(error.to_string().contains("atom count mismatch"));
    let malformed = fixture_with_extension(".inpcrd", &restart[..restart.rfind("  18.").unwrap()]);
    let error = import_md_topology(top.path(), malformed.path()).unwrap_err();
    assert!(error.to_string().contains("restart layout"));

    let pdb = fs::read_to_string(fixture("water.pdb")).unwrap();
    let wrong_order = fixture_with_extension(".pdb", &pdb.replacen(" H1 ", " H3 ", 1));
    let error = import_md_topology(fixture("water.psf"), wrong_order.path()).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("PSF/PDB atom order or residue mismatch")
    );

    let atoms = pdb
        .lines()
        .filter(|line| line.starts_with("HETATM"))
        .collect::<Vec<_>>()
        .join("\n");
    let wrong_model = atoms.replacen(" H1 ", " H3 ", 1);
    let models =
        format!("MODEL        1\n{atoms}\nENDMDL\nMODEL        2\n{wrong_model}\nENDMDL\nEND\n");
    let models = fixture_with_extension(".pdb", &models);
    let error = import_md_topology(fixture("water.psf"), models.path()).unwrap_err();
    assert!(error.to_string().contains("one shared topology"), "{error}");

    let psf = fs::read_to_string(fixture("water.psf")).unwrap();
    let bad_bond = fixture_with_extension(
        ".psf",
        &psf.replacen("         5         4", "        99         4", 1),
    );
    let error = import_md_topology(bad_bond.path(), fixture("water.pdb")).unwrap_err();
    assert!(error.to_string().contains("unknown atom ID"));
    let error =
        axmol_io::import_md_topology_cancellable(top.path(), fixture("water.rst7"), &|| true)
            .unwrap_err();
    assert!(error.to_string().contains("cancelled"));
}
