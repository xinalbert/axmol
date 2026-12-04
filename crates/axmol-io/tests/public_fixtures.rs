use std::collections::HashSet;

use axmol_core::{BondOrder, BondSource, Element};
use axmol_io::{ImportFormat, import_text};

const PDB_1CRN: &str = include_str!("fixtures/rcsb/1crn.pdb");
const MMCIF_1CRN: &str = include_str!("fixtures/rcsb/1crn.cif");

#[test]
fn imports_pinned_rcsb_pdb_fixture() {
    let result = import_text(ImportFormat::Pdb, PDB_1CRN).expect("RCSB PDB fixture should import");
    assert_eq!(
        result
            .diagnostics()
            .iter()
            .map(axmol_io::ImportDiagnostic::code)
            .collect::<Vec<_>>(),
        vec![
            axmol_io::ImportDiagnosticCode::DuplicateConnection,
            axmol_io::ImportDiagnosticCode::DuplicateConnection,
            axmol_io::ImportDiagnosticCode::DuplicateConnection,
        ]
    );
    assert_eq!(result.structures().len(), 1);

    let structure = &result.structures()[0];
    let topology = structure.topology();
    assert_eq!(topology.chains().len(), 1);
    assert_eq!(topology.residues().len(), 46);
    assert_eq!(topology.atoms().len(), 327);
    assert_eq!(topology.bonds().len(), 3);
    assert_eq!(structure.frames().len(), 1);
    assert_eq!(structure.frames()[0].present_positions().count(), 327);
    assert_eq!(structure.provenance().model_numbers(), &[None]);

    assert_eq!(topology.chains()[0].auth_asym_id(), Some("A"));
    assert_eq!(topology.residues()[0].name(), "THR");
    assert_eq!(topology.residues()[0].auth_sequence().unwrap().raw(), "1");
    assert_eq!(topology.atoms()[0].name(), "N");
    assert_eq!(
        topology.atoms()[0].element(),
        Element::from_symbol("N").unwrap()
    );
    assert_eq!(topology.atoms()[0].source_ids().serial, Some(1));
    assert_first_atom_position(structure);

    let lengths = structure.frames()[0]
        .unit_cell()
        .unwrap()
        .lengths_angstrom();
    for (actual, expected) in lengths.into_iter().zip([40.96, 18.65, 22.52]) {
        assert!((actual - expected).abs() < f64::EPSILON);
    }
    assert_disulfide_bonds(topology);
}

#[test]
fn imports_pinned_rcsb_mmcif_fixture() {
    let result =
        import_text(ImportFormat::Mmcif, MMCIF_1CRN).expect("RCSB mmCIF fixture should import");
    assert_eq!(result.diagnostics(), []);
    assert_eq!(result.structures().len(), 1);

    let structure = &result.structures()[0];
    let topology = structure.topology();
    assert_eq!(topology.chains().len(), 1);
    assert_eq!(topology.residues().len(), 46);
    assert_eq!(topology.atoms().len(), 327);
    assert_eq!(topology.bonds().len(), 3);
    assert_eq!(structure.frames().len(), 1);
    assert_eq!(structure.frames()[0].present_positions().count(), 327);
    assert_eq!(structure.provenance().model_numbers(), &[Some(1)]);

    assert_eq!(topology.chains()[0].auth_asym_id(), Some("A"));
    assert_eq!(topology.chains()[0].label_asym_id(), Some("A"));
    assert_eq!(topology.residues()[0].name(), "THR");
    assert_eq!(topology.residues()[0].auth_sequence().unwrap().raw(), "1");
    assert_eq!(topology.residues()[0].label_sequence().unwrap().raw(), "1");
    assert_eq!(topology.atoms()[0].name(), "N");
    assert_eq!(
        topology.atoms()[0].element(),
        Element::from_symbol("N").unwrap()
    );
    assert_eq!(
        topology.atoms()[0].source_ids().file_atom_id.as_deref(),
        Some("1")
    );
    assert_first_atom_position(structure);

    let lengths = structure.frames()[0]
        .unit_cell()
        .unwrap()
        .lengths_angstrom();
    for (actual, expected) in lengths.into_iter().zip([40.96, 18.65, 22.52]) {
        assert!((actual - expected).abs() < f64::EPSILON);
    }
    assert_disulfide_bonds(topology);
}

fn assert_disulfide_bonds(topology: &axmol_core::Topology) {
    let serial_pairs: HashSet<_> = topology
        .bonds()
        .iter()
        .map(|bond| {
            let first = topology
                .atom(bond.atom_a())
                .unwrap()
                .source_ids()
                .serial
                .unwrap();
            let second = topology
                .atom(bond.atom_b())
                .unwrap()
                .source_ids()
                .serial
                .unwrap();
            if first < second {
                (first, second)
            } else {
                (second, first)
            }
        })
        .collect();
    assert_eq!(
        serial_pairs,
        HashSet::from([(20, 282), (26, 229), (116, 188)])
    );
    assert!(topology.bonds().iter().all(
        |bond| bond.order() == BondOrder::Unknown && bond.source() == BondSource::ExplicitFile
    ));
}

fn assert_first_atom_position(structure: &axmol_io::ImportedStructure) {
    let topology = structure.topology();
    let position = structure.frames()[0]
        .position(topology.atom_index(topology.atoms()[0].key()).unwrap())
        .unwrap();
    for (actual, expected) in position.into_iter().zip([17.047, 14.099, 3.625]) {
        assert!((actual - expected).abs() < f64::EPSILON);
    }
}

#[test]
fn imports_the_four_crambin_secondary_structure_ranges() {
    use axmol_io::SecondaryStructureKind::{Helix, Strand};
    let expected = [
        (Helix, 7, 19),
        (Helix, 23, 30),
        (Strand, 1, 4),
        (Strand, 32, 35),
    ];
    for (format, text) in [
        (ImportFormat::Pdb, PDB_1CRN),
        (ImportFormat::Mmcif, MMCIF_1CRN),
    ] {
        let result = import_text(format, text).unwrap();
        let structure = &result.structures()[0];
        assert_eq!(structure.secondary_structure().len(), expected.len());
        for (segment, (kind, start, end)) in structure.secondary_structure().iter().zip(expected) {
            assert_eq!(segment.kind, kind);
            let numbers: Vec<_> = segment
                .residues
                .iter()
                .map(|&key| {
                    let residue = structure.topology().residue(key).unwrap();
                    assert_eq!(
                        structure
                            .topology()
                            .chain(residue.chain())
                            .unwrap()
                            .auth_asym_id(),
                        Some("A")
                    );
                    residue.auth_sequence().unwrap().numeric().unwrap()
                })
                .collect();
            assert_eq!(numbers, (start..=end).collect::<Vec<_>>());
            assert!(segment.location.line() > 0);
        }
        if format == ImportFormat::Pdb {
            assert_eq!(
                structure.chain_terminations(0),
                &[structure.topology().residues()[45].key()]
            );
        }
    }
}

#[test]
fn unusable_pdb_annotation_keeps_the_atoms() {
    let result = import_text(ImportFormat::Pdb, &format!("HELIX\n{PDB_1CRN}")).unwrap();
    assert_eq!(result.structures()[0].topology().atoms().len(), 327);
    assert_eq!(result.structures()[0].secondary_structure().len(), 4);
    assert!(result.diagnostics().iter().any(|diagnostic| {
        diagnostic.code() == axmol_io::ImportDiagnosticCode::UnresolvedSecondaryStructure
            && diagnostic.location().line() == 1
    }));
}

#[test]
fn mmcif_singleton_strand_falls_back_to_author_insertion_codes() {
    let source = r"data_insertions
_struct_sheet_range.id 1
_struct_sheet_range.beg_auth_asym_id Long
_struct_sheet_range.beg_auth_seq_id 10
_struct_sheet_range.pdbx_beg_PDB_ins_code A
_struct_sheet_range.end_auth_asym_id Long
_struct_sheet_range.end_auth_seq_id 11
loop_
_atom_site.group_PDB
_atom_site.id
_atom_site.type_symbol
_atom_site.label_atom_id
_atom_site.label_comp_id
_atom_site.label_asym_id
_atom_site.label_seq_id
_atom_site.auth_asym_id
_atom_site.auth_seq_id
_atom_site.pdbx_PDB_ins_code
_atom_site.Cartn_x
_atom_site.Cartn_y
_atom_site.Cartn_z
ATOM 1 C CA ALA A 1 Long 10 ? 0.0 0.0 0.0
ATOM 2 C CA ALA A 2 Long 10 A 3.8 0.0 0.0
ATOM 3 C CA ALA A 3 Long 11 ? 7.6 0.0 0.0
";
    let result = import_text(ImportFormat::Mmcif, source).unwrap();
    assert_eq!(result.diagnostics(), []);
    let structure = &result.structures()[0];
    let [segment] = structure.secondary_structure() else {
        panic!("expected exactly one strand");
    };
    assert_eq!(segment.kind, axmol_io::SecondaryStructureKind::Strand);
    assert_eq!(
        segment.residues,
        structure.topology().residues()[1..]
            .iter()
            .map(axmol_core::Residue::key)
            .collect::<Vec<_>>()
    );
}
