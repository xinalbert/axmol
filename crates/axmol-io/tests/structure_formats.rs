use std::{collections::HashSet, fs, io::Write};

use axmol_core::{BondOrder, BondSource, ResidueKey, Topology};
use axmol_io::{
    BondEdit, CoordinateDimension, ExportFrames, FileImportError, ImportDiagnosticCode,
    ImportFormat, ImportedStructure, RecordEdit, export_sdf_records, export_structure_file,
    export_structure_frames, import_file, import_text,
};
use flate2::{Compression, write::GzEncoder};

const PDB: &str = include_str!("fixtures/rcsb/1crn.pdb");
const CIF: &str = include_str!("fixtures/rcsb/1crn.cif");
const SDF: &str = include_str!("fixtures/ligands/records.sdf");
const MOL2: &str = include_str!("fixtures/ligands/basic.mol2");

#[test]
fn sdf_rejects_batches_larger_than_the_record_budget() {
    let (first, _) = SDF.split_once("$$$$").unwrap();
    let record = format!("{first}$$$$\n");
    let at_limit = record.repeat(10_000);
    assert_eq!(
        import_text(ImportFormat::Sdf, &at_limit)
            .unwrap()
            .structures()
            .len(),
        10_000
    );
    let error = import_text(ImportFormat::Sdf, &(at_limit + &record)).unwrap_err();
    assert!(
        error.to_string().contains("exceeds 10000 records"),
        "{error}"
    );
}

#[test]
fn gro_and_sdf_observe_cancellation_inside_the_adapter() {
    use axmol_io::{ImportError, import_text_cancellable};
    use std::cell::Cell;

    let gro = include_str!("fixtures/snapshot.gro");
    for (format, input) in [(ImportFormat::Gro, gro), (ImportFormat::Sdf, SDF)] {
        let checks = Cell::new(0);
        let result = import_text_cancellable(format, input, &|| {
            checks.set(checks.get() + 1);
            checks.get() == 2
        });
        assert!(matches!(result, Err(ImportError::Cancelled)));
        assert_eq!(checks.get(), 3);
    }
}

#[test]
fn cancellable_text_import_stops_before_parsing_and_during_tokenization() {
    use axmol_io::{ImportError, import_text_cancellable};
    use std::cell::Cell;

    for (format, input) in [(ImportFormat::Pdb, PDB), (ImportFormat::Mmcif, CIF)] {
        assert!(matches!(
            import_text_cancellable(format, input, &|| true),
            Err(ImportError::Cancelled)
        ));
    }
    // Cancellation takes precedence over a malformed field beyond the next
    // checkpoint, demonstrating that the adapter stopped inside its parse.
    let pdb = format!("{}ATOM  \n", "REMARK\n".repeat(8192));
    let cif = format!("data_fixture\n{}'unterminated", "# comment\n".repeat(16384));
    for (format, input) in [(ImportFormat::Pdb, pdb), (ImportFormat::Mmcif, cif)] {
        let checks = Cell::new(0);
        let result = import_text_cancellable(format, &input, &|| {
            checks.set(checks.get() + 1);
            checks.get() >= 3
        });
        assert!(matches!(result, Err(ImportError::Cancelled)));
        assert_eq!(checks.get(), 4);
    }
}

#[test]
fn mol2_bond_edits_preserve_untouched_annotations_on_export() {
    let input = import_text(ImportFormat::Mol2, MOL2).unwrap();
    let structure = &input.structures()[0];
    let edit = |structure: &ImportedStructure, a: usize, b: usize, action| {
        let atoms = structure.topology().atoms();
        structure
            .edited(
                0,
                RecordEdit::Bond {
                    endpoints: [atoms[a].key(), atoms[b].key()],
                    action,
                },
            )
            .unwrap()
            .structure
    };
    let structure = edit(structure, 0, 1, BondEdit::SetOrder(BondOrder::Double));
    let structure = edit(&structure, 0, 2, BondEdit::Add(BondOrder::Triple));
    let structure = edit(&structure, 0, 1, BondEdit::Delete);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("edited.mol2");
    export_structure_file(&structure, 0, None, &path).unwrap();
    let result = import_file(&path).unwrap();
    let restored = &result.structures()[0];
    assert_same_bonds(structure.topology(), restored.topology());
    assert_eq!(restored.record().unwrap().bonds[0].source_type, "am");
    assert_eq!(restored.record().unwrap().bonds[1].source_type, "3");
}

#[test]
fn mmcif_export_preserves_a_bond_deleted_from_one_component_instance() {
    let input = import_text(ImportFormat::Mmcif, CIF).unwrap();
    let structure = &input.structures()[0];
    let topology = structure.topology();
    let bond = topology
        .bonds()
        .iter()
        .find(|bond| {
            let a = topology.atom(bond.atom_a()).unwrap();
            let b = topology.atom(bond.atom_b()).unwrap();
            bond.source() == BondSource::ComponentDictionary
                && a.residue() == topology.residues()[0].key()
                && [a.name(), b.name()].contains(&"CA")
                && [a.name(), b.name()].contains(&"N")
        })
        .unwrap();
    let edited = structure
        .edited(
            0,
            RecordEdit::Bond {
                endpoints: [bond.atom_a(), bond.atom_b()],
                action: BondEdit::Delete,
            },
        )
        .unwrap();
    assert_eq!(
        edited.structure.topology().bonds().len() + 1,
        topology.bonds().len()
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("edited.cif");
    export_structure_file(&edited.structure, 0, None, &path).unwrap();
    let result = import_file(&path).unwrap();
    assert_same_bonds(
        edited.structure.topology(),
        result.structures()[0].topology(),
    );
}

fn assert_same_bonds(first: &Topology, second: &Topology) {
    let bond_fields = |topology: &Topology| {
        topology
            .bonds()
            .iter()
            .map(|bond| {
                let first = topology.atom_index(bond.atom_a()).unwrap();
                let second = topology.atom_index(bond.atom_b()).unwrap();
                let (first, second) = if first <= second {
                    (first, second)
                } else {
                    (second, first)
                };
                (first, second, bond.order(), bond.kind())
            })
            .collect::<HashSet<_>>()
    };
    assert_eq!(bond_fields(first), bond_fields(second));
}

fn termination_ordinals(structure: &ImportedStructure, frame: usize) -> Vec<u32> {
    structure
        .chain_terminations(frame)
        .iter()
        .copied()
        .map(ResidueKey::get)
        .collect()
}

#[test]
fn pdb_export_writes_reordered_models_with_one_shared_topology() {
    let input = import_text(
        ImportFormat::Pdb,
        concat!(
            "MODEL        6\n",
            "ATOM      7  N   ALA A   1      11.125   2.000   3.000  0.50 10.00           N\n",
            "ATOM     42  CA  ALA A   1      12.125   2.000   3.000  1.00 20.00           C\n",
            "TER      43      ALA A   1\n",
            "ENDMDL\n",
            "MODEL        9\n",
            "ATOM     42  CA  ALA A   1      22.125   2.000   3.000  0.75 25.00           C\n",
            "ATOM      7  N   ALA A   1      21.125   2.000   3.000  0.25 15.00           N\n",
            "TER      43      ALA A   1\n",
            "ENDMDL\n",
            "CONECT    7   42\n",
            "END\n",
        ),
    )
    .unwrap();
    let source = &input.structures()[0];
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("models.pdb");
    assert_eq!(
        export_structure_frames(source, ExportFrames::All, None, &path).unwrap(),
        2
    );
    let written = fs::read_to_string(&path).unwrap();
    assert_eq!(written.matches("ENDMDL").count(), 2);
    assert!(written.contains("MODEL        1\n") && written.contains("MODEL        2\n"));
    assert!(written.contains("TER       3") && written.contains("TER       6"));
    assert!(written.contains("CONECT    1    2"));
    let result = import_file(path).unwrap();
    assert_eq!(result.structures().len(), 1);
    let roundtrip = &result.structures()[0];
    assert_eq!(roundtrip.frames().len(), 2);
    for (written, original) in roundtrip.frames().iter().zip(source.frames()) {
        assert!(written.present_positions().eq(original.present_positions()));
        for (index, _) in original.present_positions() {
            assert_eq!(written.occupancy(index), original.occupancy(index));
            assert_eq!(written.b_factor(index), original.b_factor(index));
        }
    }
    assert_eq!(
        termination_ordinals(roundtrip, 1),
        termination_ordinals(source, 1)
    );
    assert_same_bonds(roundtrip.topology(), source.topology());
}

#[test]
fn mmcif_export_roundtrips_crambin_from_pdb_and_mmcif() {
    let directory = tempfile::tempdir().unwrap();
    for (format, input) in [(ImportFormat::Pdb, PDB), (ImportFormat::Mmcif, CIF)] {
        let result = import_text(format, input).unwrap();
        let original = &result.structures()[0];
        let path = directory.path().join("crambin.cif");
        assert_eq!(
            export_structure_file(original, 0, None, &path).unwrap(),
            327
        );
        let result = import_file(path).unwrap();
        assert_eq!(result.diagnostics(), []);
        let roundtrip = &result.structures()[0];
        assert_same_bonds(roundtrip.topology(), original.topology());
        assert_eq!(roundtrip.topology().residues().len(), 46);
        assert_eq!(
            roundtrip.frames()[0].unit_cell(),
            original.frames()[0].unit_cell()
        );
        assert!(
            roundtrip.frames()[0]
                .present_positions()
                .eq(original.frames()[0].present_positions())
        );
    }
}

#[test]
fn pdb_export_preserves_one_frame_and_remaps_selected_connections() {
    let directory = tempfile::tempdir().unwrap();
    let input = import_text(ImportFormat::Pdb, PDB).unwrap();
    let source = &input.structures()[0];
    let path = directory.path().join("crambin.PDB.GZ");
    assert_eq!(export_structure_file(source, 0, None, &path).unwrap(), 327);
    let result = import_file(&path).unwrap();
    let roundtrip = &result.structures()[0];
    let original = source.topology();
    let exported = roundtrip.topology();
    assert_eq!(exported.residues().len(), 46);
    assert_eq!(exported.bonds().len(), 3);
    assert_eq!(
        termination_ordinals(source, 0),
        termination_ordinals(roundtrip, 0)
    );
    for (before, after) in original.atoms().iter().zip(exported.atoms()) {
        assert_eq!(before.name(), after.name());
        assert_eq!(before.element(), after.element());
        let first = original.residue(before.residue()).unwrap();
        let second = exported.residue(after.residue()).unwrap();
        assert_eq!(first.name(), second.name());
        assert_eq!(first.auth_sequence(), second.auth_sequence());
        let index = original.atom_index(before.key()).unwrap();
        assert_eq!(
            source.frames()[0].occupancy(index),
            roundtrip.frames()[0].occupancy(index)
        );
        assert_eq!(
            source.frames()[0].b_factor(index),
            roundtrip.frames()[0].b_factor(index)
        );
    }
    assert_eq!(
        source.frames()[0].unit_cell(),
        roundtrip.frames()[0].unit_cell()
    );
    assert!(
        source.frames()[0]
            .present_positions()
            .eq(roundtrip.frames()[0].present_positions())
    );

    let path = directory.path().join("selected.ent");
    let mask: Vec<_> = original
        .atoms()
        .iter()
        .map(|atom| matches!(atom.source_ids().serial, Some(20 | 26 | 282)))
        .collect();
    assert_eq!(
        export_structure_file(source, 0, Some(&mask), &path).unwrap(),
        3
    );
    let result = import_file(path).unwrap();
    let exported = result.structures()[0].topology();
    assert_eq!(exported.bonds().len(), 1);
    let bond = &exported.bonds()[0];
    assert_eq!(
        exported.atom(bond.atom_a()).unwrap().source_ids().serial,
        Some(1)
    );
    assert_eq!(
        exported.atom(bond.atom_b()).unwrap().source_ids().serial,
        Some(3)
    );
}

#[test]
fn pdb_export_preserves_hetero_records_and_rejects_unrepresentable_fields() {
    let atom = format!(
        "HETATM   18 ZN  A ZN A  -3B   {:8.3}{:8.3}{:8.3}{:6.2}{:16}ZN2+",
        -12.125, 0.0, 5.0, 0.4, ""
    );
    let input = import_text(ImportFormat::Pdb, &atom).unwrap();
    let source = &input.structures()[0];
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("zinc.pdb");
    export_structure_file(source, 0, None, &path).unwrap();
    let exported = fs::read_to_string(&path).unwrap();
    let line = exported.lines().next().unwrap();
    assert_eq!(&line[..6], "HETATM");
    assert_eq!(&line[16..17], "A");
    assert_eq!(&line[21..27], "A  -3B");
    assert_eq!(&line[60..66], "      ");
    assert_eq!(&line[76..80], "ZN2+");
    let result = import_file(&path).unwrap();
    assert_eq!(
        result.structures()[0].topology().atoms()[0].formal_charge(),
        Some(2)
    );

    let error = export_structure_file(source, 1, None, &path).unwrap_err();
    assert!(error.to_string().contains("frame must be"));
    let error = export_structure_file(source, 0, Some(&[false]), &path).unwrap_err();
    assert!(error.to_string().contains("no atoms selected"));
    for (before, after, expected) in [
        (" 17.047 ", " 9999.9996 ", "x coordinate 9999.9996"),
        (
            " 1  THR A N   1 ",
            " 1  THR AB N   1 ",
            "chain ID outside PDB columns",
        ),
        (
            " 2.004 ? ?",
            " 2.004 sing ?",
            "PDB CONECT cannot preserve Single",
        ),
    ] {
        let cif = CIF.replacen(before, after, 1);
        let result = import_text(ImportFormat::Mmcif, &cif).unwrap();
        let error = export_structure_file(&result.structures()[0], 0, None, &path).unwrap_err();
        assert!(error.to_string().contains(expected), "{error}");
    }
    assert_eq!(fs::read_to_string(&path).unwrap(), exported);
}

#[test]
fn mol2_export_preserves_source_types_and_missing_charges() {
    const NO_CHARGES: &str = "@<TRIPOS>MOLECULE\nWater\n1 0 0 0 0\nSMALL\nNO_CHARGES\n@<TRIPOS>ATOM\n5 O 1.125 2 3 O.3\n";
    let directory = tempfile::tempdir().unwrap();
    let input = import_text(ImportFormat::Mol2, MOL2).unwrap();
    let source = &input.structures()[0];
    let path = directory.path().join("ligand.mol2");
    export_structure_file(source, 0, None, &path).unwrap();
    let result = import_file(&path).unwrap();
    let roundtrip = &result.structures()[0];
    assert_eq!(source.record(), roundtrip.record());
    assert!(
        source.frames()[0]
            .present_positions()
            .eq(roundtrip.frames()[0].present_positions())
    );
    for (before, after) in source
        .topology()
        .residues()
        .iter()
        .zip(roundtrip.topology().residues())
    {
        assert_eq!(before.auth_sequence(), after.auth_sequence());
        assert_eq!(before.name(), after.name());
    }

    let input = import_text(ImportFormat::Mol2, NO_CHARGES).unwrap();
    export_structure_file(&input.structures()[0], 0, None, &path).unwrap();
    let result = import_file(&path).unwrap();
    let roundtrip = &result.structures()[0];
    assert_eq!(roundtrip.record().unwrap().atoms[0].partial_charge, None);
    assert!(roundtrip.topology().bonds().is_empty());
}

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
    let unknown = directory.path().join("molecule.unsupported");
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
fn sdf_export_roundtrips_both_ctab_versions_and_ordered_data_fields() {
    let input = SDF
        .replace("  3  2  0  0  0  0", "  3  2  0  0  1  0")
        .replace("COUNTS 2 1 0 0 0", "COUNTS 2 1 0 0 1")
        .replace(
            "second line\n\n$$$$",
            "second line\n\n> <LABEL>\nduplicate\n\n> <EMPTY>\n\n$$$$",
        )
        .replace("CHG=1 -", "CHG=-1 MASS=15 -");
    let source = import_text(ImportFormat::Sdf, &input).unwrap();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("all.SDF.GZ");
    assert_eq!(export_sdf_records(source.structures(), &path).unwrap(), 3);
    let output = import_file(path).unwrap();
    assert_eq!(output.diagnostics(), []);
    assert_eq!(output.structures().len(), 3);
    for (source, output) in source.structures().iter().zip(output.structures()) {
        assert_eq!(output.record(), source.record());
        assert_same_bonds(output.topology(), source.topology());
        assert!(output.has_explicit_bond_table());
        assert!(
            output.frames()[0]
                .present_positions()
                .eq(source.frames()[0].present_positions())
        );
        for (original, written) in source
            .topology()
            .atoms()
            .iter()
            .zip(output.topology().atoms())
        {
            assert_eq!(written.formal_charge(), original.formal_charge());
            assert_eq!(written.element(), original.element());
            assert_eq!(written.source_ids(), original.source_ids());
        }
    }

    let mol = directory.path().join("single.mol");
    let [first, _, third] = source.structures() else {
        panic!("expected three records");
    };
    export_structure_file(first, 0, None, &mol).unwrap();
    let written = fs::read_to_string(&mol).unwrap();
    assert!(written.contains("  3  2  0  0  1  0            999 V2000"));
    assert!(!written.contains("LABEL") && !written.contains("$$$$"));
    let result = import_file(&mol).unwrap();
    assert_eq!(result.structures().len(), 1);
    assert_same_bonds(result.structures()[0].topology(), first.topology());
    export_structure_file(third, 0, None, &mol).unwrap();
    assert!(
        fs::read_to_string(&mol)
            .unwrap()
            .contains("M  V30 COUNTS 2 1 0 0 1")
    );
    assert_eq!(import_file(&mol).unwrap().structures().len(), 1);
}

#[test]
fn mdl_export_remaps_safe_subsets_and_diagnoses_unsupported_records() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("selected.sdf");
    let input = import_text(ImportFormat::Sdf, SDF).unwrap();
    let [stereo, zero_bonds, _] = input.structures() else {
        panic!("expected three records");
    };
    assert_eq!(
        export_structure_file(zero_bonds, 0, Some(&[false, true]), &path).unwrap(),
        1
    );
    let output = import_file(&path).unwrap();
    let molecule = &output.structures()[0];
    assert!(molecule.topology().bonds().is_empty());
    assert!(molecule.has_explicit_bond_table());
    assert_eq!(
        molecule.topology().atoms()[0]
            .source_ids()
            .file_atom_id
            .as_deref(),
        Some("50")
    );
    let before = fs::read(&path).unwrap();
    let error = export_structure_file(stereo, 0, Some(&[true, true, false]), &path).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("explicitly marked MDL stereocenter")
    );
    let ligands = import_text(ImportFormat::Mol2, MOL2).unwrap();
    let error =
        export_sdf_records(&[stereo.clone(), ligands.structures()[0].clone()], &path).unwrap_err();
    assert!(error.to_string().contains("record 2: MDL export requires"));
    let enhanced = SDF.replace(
        "M  V30 END BOND\n",
        "M  V30 END BOND\nM  V30 BEGIN COLLECTION\nM  V30 MDLV30/STEABS ATOMS=(1 9)\nM  V30 END COLLECTION\n",
    );
    let enhanced = import_text(ImportFormat::Sdf, &enhanced).unwrap();
    assert_eq!(enhanced.diagnostics().len(), 1);
    let line = enhanced.diagnostics()[0].location().line();
    let error = export_sdf_records(enhanced.structures(), &path).unwrap_err();
    assert!(error.to_string().contains(&format!(
        "record 3: unsupported MDL feature at source line {line}"
    )));
    let overflow = SDF.replacen("    1.4000", "     1e+99", 1);
    let overflow = import_text(ImportFormat::Sdf, &overflow).unwrap();
    let error = export_structure_file(&overflow.structures()[0], 0, None, &path).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("coordinate outside V2000 columns")
    );
    assert_eq!(fs::read(path).unwrap(), before);
}

#[test]
fn v3000_export_continues_long_atom_lines_without_changing_coordinates() {
    let input = SDF.replace(
        "9 N 0 0 0 0 CHG=1 -",
        "4294967295 N -1.123456789012345e120 -2.123456789012345e-75 -3.123456789012345e-99 0 CHG=1 MASS=15 -",
    ).replace("6 1 9 4 CFG=3", "6 1 4294967295 4 CFG=3");
    let input = import_text(ImportFormat::Sdf, &input).unwrap();
    let source = &input.structures()[2];
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("long.mol");
    export_structure_file(source, 0, None, &path).unwrap();
    let written = fs::read_to_string(&path).unwrap();
    assert!(written.lines().any(|line| line.ends_with(" -")));
    assert!(written.lines().all(|line| line.len() <= 80));
    let output = import_file(path).unwrap();
    let molecule = &output.structures()[0];
    assert_eq!(molecule.record(), source.record());
    assert!(
        molecule.frames()[0]
            .present_positions()
            .eq(source.frames()[0].present_positions())
    );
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
