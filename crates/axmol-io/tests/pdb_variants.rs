use std::{fs, io::Write};

use axmol_core::{BondOrder, BondSource};
use axmol_io::{
    FileImportError, ImportFormat, PartialChargeSource, PdbqtExportMode, StructureExportOptions,
    detect_text_format, export_structure_file, export_structure_file_with_options, import_file,
    import_pdbqt_text, import_pqr_text,
};

const PDBQT: &str = include_str!("fixtures/pdb_variants/poses.pdbqt");
const PQR: &str = include_str!("fixtures/pdb_variants/charges.pqr");

#[test]
fn pdbqt_poses_keep_atom_types_charges_and_direct_branch_membership() {
    let result = import_pdbqt_text(PDBQT).unwrap();
    let [first, second] = result.structures() else {
        panic!("expected two poses");
    };
    assert!(result.diagnostics().is_empty());
    assert_eq!(first.provenance().model_numbers(), [Some(1)]);
    assert_eq!(second.provenance().model_numbers(), [Some(4)]);
    assert_eq!(second.topology().atoms()[0].source_ids().serial, Some(44));
    assert_eq!(
        second.record().unwrap().atoms[0].partial_charge,
        Some(-0.475)
    );
    assert_eq!(
        second.frames()[0]
            .present_positions()
            .next()
            .unwrap()
            .1
            .map(f64::to_bits),
        [4.2, 0.0, 0.0].map(f64::to_bits)
    );
    assert!(second.topology().bonds().is_empty());
    assert_eq!(
        first
            .topology()
            .atoms()
            .iter()
            .map(|atom| atom.element().symbol())
            .collect::<Vec<_>>(),
        [Some("C"), Some("C"), Some("N"), Some("O")]
    );
    assert!(
        first
            .topology()
            .atoms()
            .iter()
            .all(|atom| atom.formal_charge().is_none())
    );
    let data = &first.record().unwrap().atoms[2];
    assert_eq!(data.source_type.as_deref(), Some("NA"));
    assert_eq!(data.partial_charge_source, Some(PartialChargeSource::Pdbqt));
    assert_eq!(data.partial_charge, Some(-0.275));
    let [tree] = first.pdbqt_torsion_trees() else {
        panic!("expected one torsion tree");
    };
    assert_eq!(tree.root_atoms, [12345, 11]);
    assert_eq!(tree.torsional_degrees, Some(2));
    assert_eq!(
        tree.branches
            .iter()
            .map(|b| (b.axis, b.atoms.as_slice()))
            .collect::<Vec<_>>(),
        [([12345, 31], &[31][..]), ([31, 44], &[44][..])]
    );
    let topology = first.topology();
    assert_eq!(topology.bonds().len(), 2);
    for (bond, axis) in topology.bonds().iter().zip([[12345, 31], [31, 44]]) {
        assert_eq!(bond.source(), BondSource::ExplicitFile);
        assert_eq!(bond.order(), BondOrder::Unknown);
        let mut serials = [bond.atom_a(), bond.atom_b()]
            .map(|key| topology.atom(key).unwrap().source_ids().serial.unwrap());
        serials.sort_unstable();
        assert_eq!(serials, [axis[0].min(axis[1]), axis[0].max(axis[1])]);
    }
    assert!(!first.has_explicit_bond_table());
}

#[test]
fn vina_export_writes_the_selected_pose_with_its_source_atom_fields() {
    const CELL: &str = "CRYST1   20.000   21.000   22.000  90.00  90.00  90.00 P 1           1";
    // The fixed columns Vina reads for serials, coordinates, charges and atom types.
    fn atom_fields(text: &str) -> impl Iterator<Item = (&str, &str, &str)> {
        text.lines()
            .filter(|line| line.starts_with("HETATM"))
            .map(|line| (&line[6..11], &line[30..54], &line[68..]))
    }
    let (ligand, second_pose) = PDBQT.split_once("ENDMDL\n").unwrap();
    let receptor = second_pose
        .lines()
        .filter(|line| line.starts_with("HETATM"))
        .collect::<Vec<_>>()
        .join("\n");
    let input = import_pdbqt_text(&format!(
        "{CELL}\n{ligand}CONECT12345   11\nENDMDL\nMODEL        4\n{receptor}\nCONECT   44   31\nENDMDL\n"
    ))
    .unwrap();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("pose.pdbqt");
    for (pose_index, mode, source_rows) in [
        (0, PdbqtExportMode::VinaLigand, ligand),
        (1, PdbqtExportMode::VinaRigidReceptor, receptor.as_str()),
    ] {
        let source = &input.structures()[pose_index];
        export_structure_file(source, 0, None, &path).unwrap();
        let standard = fs::read_to_string(&path).unwrap();
        for tag in ["MODEL", "CRYST1", "CONECT", "ENDMDL"] {
            assert!(standard.lines().any(|line| line.starts_with(tag)), "{tag}");
        }
        assert!(standard.ends_with("ENDMDL\nEND\n"));

        let options = StructureExportOptions { pdbqt_mode: mode };
        assert_eq!(
            export_structure_file_with_options(source, 0, None, &path, options).unwrap(),
            4
        );
        let text = fs::read_to_string(&path).unwrap();
        let allowed_lines = standard.lines().filter(|line| {
            !["MODEL", "ENDMDL", "CRYST1", "CONECT"]
                .iter()
                .any(|&tag| line.starts_with(tag))
                && (*line != "END" || mode == PdbqtExportMode::VinaRigidReceptor)
        });
        assert!(text.lines().eq(allowed_lines));
        assert!(atom_fields(&text).eq(atom_fields(source_rows)));

        let reread = import_file(&path).unwrap();
        let [pose] = reread.structures() else {
            panic!("expected one exported pose");
        };
        assert_eq!(pose.provenance().model_numbers(), [None]);
        assert_eq!(pose.pdbqt_torsion_trees(), source.pdbqt_torsion_trees());
    }
}

#[test]
fn vina_export_rejects_incompatible_roles_and_paths_without_replacing_files() {
    let input = import_pdbqt_text(PDBQT).unwrap();
    let (ligand, _) = PDBQT.split_once("TORSDOF 2").unwrap();
    let missing_torsdof = import_pdbqt_text(&format!("{ligand}ENDMDL\n")).unwrap();
    let directory = tempfile::tempdir().unwrap();
    for (source, mode, name, expected) in [
        (
            &input.structures()[0],
            PdbqtExportMode::VinaRigidReceptor,
            "rigid.pdbqt",
            "cannot contain torsion records",
        ),
        (
            &missing_torsdof.structures()[0],
            PdbqtExportMode::VinaLigand,
            "ligand.pdbqt",
            "requires a single ROOT tree and TORSDOF",
        ),
        (
            &input.structures()[0],
            PdbqtExportMode::VinaLigand,
            "ligand.pdbqt.gz",
            "requires an uncompressed .pdbqt destination",
        ),
    ] {
        let path = directory.path().join(name);
        fs::write(&path, "previous output").unwrap();
        let options = StructureExportOptions { pdbqt_mode: mode };
        let error =
            export_structure_file_with_options(source, 0, None, &path, options).unwrap_err();
        assert!(error.to_string().contains(expected), "{error}");
        assert_eq!(fs::read_to_string(&path).unwrap(), "previous output");
    }
}

#[test]
fn pqr_charge_radius_and_chainless_rows_use_source_values() {
    let result = import_pqr_text(PQR).unwrap();
    let structure = &result.structures()[0];
    let topology = structure.topology();
    assert!(result.diagnostics().is_empty());
    assert_eq!(
        topology
            .chains()
            .iter()
            .map(|chain| chain.auth_asym_id())
            .collect::<Vec<_>>(),
        [Some("AA"), Some("")]
    );
    assert_eq!(
        topology.residues()[0].auth_sequence().unwrap().numeric(),
        Some(-2)
    );
    assert_eq!(topology.residues()[0].insertion_code(), Some("B"));
    assert_eq!(topology.atoms()[0].element().symbol(), Some("C"));
    assert_eq!(
        structure.frames()[0]
            .present_positions()
            .next()
            .unwrap()
            .1
            .map(f64::to_bits),
        [-10015.25, 1.0, 2.0].map(f64::to_bits)
    );
    let index = topology.atom_index(topology.atoms()[0].key()).unwrap();
    assert_eq!(structure.frames()[0].b_factor(index), None);
    assert_eq!(structure.frames()[0].occupancy(index), None);
    let data = &structure.record().unwrap().atoms;
    assert_eq!(data[0].partial_charge, Some(0.1234));
    assert_eq!(
        data[0].partial_charge_source,
        Some(PartialChargeSource::Pqr)
    );
    assert_eq!(data[0].radius_angstrom, Some(1.7));
    assert_eq!(data[3].radius_angstrom, Some(0.0));
}

#[test]
fn malformed_rows_and_branch_axes_are_diagnosed() {
    for (from, to, message) in [
        ("ENDBRANCH 31 44", "ENDBRANCH 31 43", "line 10: ENDBRANCH"),
        (
            "HETATM   44",
            "HETATM   31",
            "line 9: duplicate atom serial",
        ),
        ("-0.525", "   NaN", "invalid partial charge"),
        (
            "ENDMDL\nMODEL        4",
            "MODEL        4",
            "MODEL must begin",
        ),
    ] {
        let error = import_pdbqt_text(&PDBQT.replacen(from, to, 1))
            .unwrap_err()
            .to_string();
        assert!(error.contains(message), "{error}");
    }
    for (value, message) in [
        ("-1.7", "nonnegative"),
        ("NaN", "invalid radius"),
        ("", "fields"),
    ] {
        let error = import_pqr_text(&format!("ATOM 1 C LIG 1 0 0 0 -0.123 {value}"))
            .unwrap_err()
            .to_string();
        assert!(error.contains(message), "{error}");
    }
}

#[test]
fn file_dispatch_accepts_gzip_and_preserves_fixed_column_pdb() {
    const PDB: &str = "ATOM      1  CA  ALA A   1       0.000   0.000   0.000  1.00  5.00\n";
    assert_eq!(detect_text_format(PDB), Some(ImportFormat::Pdb));
    let dir = tempfile::tempdir().unwrap();
    for (name, input, format) in [
        ("POSES.PDBQT.gz", PDBQT, ImportFormat::Pdbqt),
        ("charges.pqr.gz", PQR, ImportFormat::Pqr),
    ] {
        assert_eq!(detect_text_format(input), Some(format));
        let path = dir.path().join(name);
        let file = std::fs::File::create(&path).unwrap();
        let mut encoder = flate2::write::GzEncoder::new(file, flate2::Compression::fast());
        encoder.write_all(input.as_bytes()).unwrap();
        encoder.finish().unwrap();
        assert_eq!(
            import_file(&path).unwrap().structures()[0]
                .provenance()
                .format(),
            format
        );
    }
    let path = dir.path().join("poses.pqr");
    std::fs::write(&path, PDBQT).unwrap();
    assert!(matches!(
        import_file(&path),
        Err(FileImportError::FormatMismatch {
            expected: ImportFormat::Pqr,
            detected: ImportFormat::Pdbqt
        })
    ));
}
