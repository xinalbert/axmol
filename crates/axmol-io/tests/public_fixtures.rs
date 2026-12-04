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
    assert!(result.diagnostics().is_empty());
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
