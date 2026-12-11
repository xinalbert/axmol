use std::{fs, path::PathBuf};

use axmol_core::{
    AtomSpec, BondKind, BondOrder, BondSource, BondSpec, ChainSpec, CoordinateFrame, Element,
    FrameProperties, ResidueNumber, ResidueSpec, TopologyBuilder,
};
use axmol_io::{
    GraphFormat, export_graph_file, export_structure_file, export_topology_frames, import_file,
    import_graph_file_cancellable, import_smiles_text,
};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn caller_topology(order: BondOrder) -> axmol_core::Topology {
    let mut builder = TopologyBuilder::new();
    let chain = builder
        .add_chain(ChainSpec {
            auth_asym_id: Some("A".into()),
            label_asym_id: Some("label_A".into()),
        })
        .unwrap();
    let residue = builder
        .add_residue(ResidueSpec {
            chain,
            name: "ALA".into(),
            auth_sequence: Some(ResidueNumber::new("44")),
            label_sequence: Some(ResidueNumber::new("17")),
            insertion_code: Some("B".into()),
        })
        .unwrap();
    let atom_a = builder
        .add_atom(AtomSpec::new(
            "CA",
            Element::from_symbol("C").unwrap(),
            residue,
        ))
        .unwrap();
    let atom_b = builder
        .add_atom(AtomSpec::new(
            "O",
            Element::from_symbol("O").unwrap(),
            residue,
        ))
        .unwrap();
    builder
        .add_bond(BondSpec {
            atom_a,
            atom_b,
            order,
            kind: BondKind::Covalent,
            source: BondSource::ExplicitFile,
        })
        .unwrap();
    builder.build().unwrap()
}

#[test]
fn caller_built_topology_exports_through_public_writers() {
    let dir = tempfile::tempdir().unwrap();
    let topology = caller_topology(BondOrder::Double);
    let frame = CoordinateFrame::from_optional_positions(
        &topology,
        vec![Some([0.0, 0.0, 0.0]), Some([1.25, 0.0, 0.0])],
        FrameProperties::empty(),
    )
    .unwrap();
    for name in ["model.cif", "model.mol", "model.sdf.gz", "model.xyz"] {
        let path = dir.path().join(name);
        assert_eq!(
            export_topology_frames(
                &topology,
                std::slice::from_ref(&frame),
                Some(&[true, true]),
                &path
            )
            .unwrap(),
            2
        );
        let result = import_file(&path).unwrap();
        let imported = &result.structures()[0];
        assert_eq!(
            imported.frames()[0]
                .present_positions()
                .map(|(_, p)| p)
                .collect::<Vec<_>>(),
            [[0.0, 0.0, 0.0], [1.25, 0.0, 0.0]]
        );
        if name == "model.cif" {
            let res = &imported.topology().residues()[0];
            assert_eq!(res.auth_sequence().unwrap().raw(), "44");
            assert_eq!(res.label_sequence().unwrap().raw(), "17");
            assert_eq!(res.insertion_code(), Some("B"));
        }
        if matches!(name, "model.mol" | "model.sdf.gz") {
            assert_eq!(imported.topology().bonds()[0].order(), BondOrder::Double);
        }
    }
    let pdb_topology = caller_topology(BondOrder::Unknown);
    let pdb_frame = CoordinateFrame::from_optional_positions(
        &pdb_topology,
        vec![Some([0.0, 0.0, 0.0]), Some([1.25, 0.0, 0.0])],
        FrameProperties::empty(),
    )
    .unwrap();
    let path = dir.path().join("model.pdb");
    export_topology_frames(
        &pdb_topology,
        std::slice::from_ref(&pdb_frame),
        Some(&[true, true]),
        &path,
    )
    .unwrap();
    assert!(fs::read_to_string(&path).unwrap().contains("\nATOM  "));
    let pdb = import_file(&path).unwrap();
    assert_eq!(
        pdb.structures()[0].topology().bonds()[0].order(),
        BondOrder::Unknown
    );
    assert!(export_topology_frames(&topology, &[frame], Some(&[true, true]), path).is_err());
}

#[test]
fn molecular_identifiers_and_mdl_depiction_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let graph = import_smiles_text("CCO ethanol\n").unwrap();
    let path = dir.path().join("ethanol.inchi.gz");
    assert_eq!(
        export_graph_file(&graph, GraphFormat::Inchi, &path).unwrap(),
        1
    );
    let cancelled = || false;
    let decoded = import_graph_file_cancellable(&path, GraphFormat::Inchi, &cancelled).unwrap();
    assert_eq!(decoded[0].name.as_deref(), Some("ethanol"));
    assert!(decoded[0].source.starts_with("InChI=1S/"));
    let smiles = dir.path().join("ethanol.smi");
    export_graph_file(&decoded, GraphFormat::Smiles, &smiles).unwrap();
    let decoded = import_graph_file_cancellable(&smiles, GraphFormat::Smiles, &cancelled).unwrap();
    assert_eq!(decoded[0].atoms.len(), 3);
    assert_eq!(decoded[0].bonds.len(), 2);
    let sdf = dir.path().join("ethanol.sdf");
    graph[0].export_mdl_depiction(&sdf).unwrap();
    let imported = import_file(&sdf).unwrap();
    assert_eq!(imported.structures()[0].topology().bonds().len(), 2);
    assert!(
        imported.structures()[0].frames()[0]
            .present_positions()
            .all(|(_, p)| p[2].abs() < f64::EPSILON)
    );
    let original = fs::read(&sdf).unwrap();
    let stereo = import_smiles_text("F[C@](Cl)(Br)I\n").unwrap();
    assert!(stereo[0].export_mdl_depiction(&sdf).is_err());
    assert_eq!(fs::read(sdf).unwrap(), original);
}

#[test]
fn pdbqt_and_pqr_exports_keep_atom_annotations() {
    let dir = tempfile::tempdir().unwrap();
    for filename in ["poses.pdbqt", "charges.pqr"] {
        let result = import_file(fixture(&format!("pdb_variants/{filename}"))).unwrap();
        let expected = &result.structures()[0];
        let path = dir.path().join(format!("{filename}.gz"));
        export_structure_file(expected, 0, None, &path).unwrap();
        let reread = import_file(&path).unwrap();
        assert!(
            reread.diagnostics().is_empty(),
            "{:?}",
            reread.diagnostics()
        );
        let structure = &reread.structures()[0];
        assert_eq!(
            structure.provenance().model_numbers(),
            expected.provenance().model_numbers()
        );
        assert_eq!(
            structure.record().unwrap().atoms,
            expected.record().unwrap().atoms
        );
        assert_eq!(
            structure.pdbqt_torsion_trees(),
            expected.pdbqt_torsion_trees()
        );
        assert_eq!(
            structure.topology().bonds().len(),
            expected.topology().bonds().len()
        );
    }
}
