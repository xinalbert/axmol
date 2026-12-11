use std::{fs, path::PathBuf};

use axmol_core::{
    AtomSpec, BondKind, BondOrder, BondSource, BondSpec, ChainSpec, CoordinateFrame, Element,
    FrameProperties, ResidueNumber, ResidueSpec, TopologyBuilder,
};
use axmol_io::{
    ExportFrames, FastaRecord, GraphFormat, ImportFormat, TrajectoryFormat, export_fasta_file,
    export_graph_file, export_structure_file, export_topology_frames, export_trajectory,
    import_fasta_file, import_file, import_graph_file_cancellable, import_smiles_text, import_text,
    observed_chain_sequences,
};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

#[test]
fn fasta_exports_wrapped_records_and_gzip() {
    let dir = tempfile::tempdir().unwrap();
    let records = [
        FastaRecord::new("example description", "AtG-".repeat(16)).unwrap(),
        FastaRecord::new("second", "M*-").unwrap(),
    ];
    for name in ["records.fasta", "records.fa.gz"] {
        let path = dir.path().join(name);
        assert_eq!(export_fasta_file(&records, &path).unwrap(), 2);
        assert_eq!(import_fasta_file(&path).unwrap(), records);
        let before = fs::read(&path).unwrap();
        assert!(export_fasta_file(&[], &path).is_err());
        assert_eq!(fs::read(path).unwrap(), before);
    }
    let text = fs::read_to_string(dir.path().join("records.fasta")).unwrap();
    assert_eq!(
        text.lines().map(str::len).collect::<Vec<_>>(),
        [20, 60, 4, 7, 3]
    );
    assert!(FastaRecord::new("bad\nheader", "AC").is_err());
}

#[test]
fn declared_sequences_and_assemblies_agree_on_public_structures() {
    for filename in ["rcsb/1crn.pdb", "rcsb/1crn.cif", "rcsb/1crn.bcif.gz"] {
        let result = import_file(fixture(filename)).unwrap();
        let structure = &result.structures()[0];
        let [sequence] = structure.declared_chain_sequences() else {
            panic!("expected one declared chain in {filename}");
        };
        assert_eq!(sequence.author_chain(), Some("A"));
        let letters = sequence.to_fasta("A").unwrap();
        assert_eq!(letters.sequence().len(), 46);
        assert_eq!(
            observed_chain_sequences(structure.topology())[0]
                .to_fasta("A")
                .unwrap(),
            letters,
        );
        assert_eq!(
            structure.assembly_ids().collect::<Vec<_>>(),
            ["1"],
            "{filename}"
        );
        let expanded = structure.expand_assembly("1", 0).unwrap();
        assert_eq!(
            expanded.topology().atom_count(),
            structure.topology().atom_count()
        );
        assert_eq!(
            expanded.frames()[0]
                .present_positions()
                .map(|(_, p)| p)
                .collect::<Vec<_>>(),
            structure.frames()[0]
                .present_positions()
                .map(|(_, p)| p)
                .collect::<Vec<_>>()
        );
        assert!(expanded.frames()[0].unit_cell().is_none());
        assert!(structure.expand_assembly("missing", 0).is_err());
    }
}

#[test]
fn pdb_declares_residues_with_no_coordinates() {
    let text = concat!(
        "SEQRES   1 A    3  ALA GLY SER\n",
        "ATOM      1  CA  ALA A   1       1.000   0.000   0.000  1.00  0.00           C\n",
        "END\n",
    );
    let result = import_text(ImportFormat::Pdb, text).unwrap();
    let structure = &result.structures()[0];
    assert_eq!(
        structure.declared_chain_sequences()[0]
            .to_fasta("A")
            .unwrap()
            .sequence(),
        "AGS"
    );
    assert_eq!(
        observed_chain_sequences(structure.topology())[0]
            .to_fasta("A")
            .unwrap()
            .sequence(),
        "A"
    );
}

#[test]
fn cif_sequence_alternatives_and_assembly_operator_products() {
    let input = r"data_simple
_struct_asym.id L
_struct_asym.entity_id 1
loop_
_entity_poly_seq.entity_id
_entity_poly_seq.num
_entity_poly_seq.mon_id
1 1 ALA
1 2 GLY
1 2 SER
1 3 THR
loop_
_atom_site.group_PDB
_atom_site.id
_atom_site.type_symbol
_atom_site.label_atom_id
_atom_site.label_comp_id
_atom_site.label_asym_id
_atom_site.label_seq_id
_atom_site.auth_asym_id
_atom_site.Cartn_x
_atom_site.Cartn_y
_atom_site.Cartn_z
ATOM 1 C CA ALA L 1 A 1 0 0
loop_
_pdbx_struct_oper_list.id
_pdbx_struct_oper_list.matrix[1][1]
_pdbx_struct_oper_list.matrix[1][2]
_pdbx_struct_oper_list.matrix[1][3]
_pdbx_struct_oper_list.vector[1]
_pdbx_struct_oper_list.matrix[2][1]
_pdbx_struct_oper_list.matrix[2][2]
_pdbx_struct_oper_list.matrix[2][3]
_pdbx_struct_oper_list.vector[2]
_pdbx_struct_oper_list.matrix[3][1]
_pdbx_struct_oper_list.matrix[3][2]
_pdbx_struct_oper_list.matrix[3][3]
_pdbx_struct_oper_list.vector[3]
1 0 -1 0 0 1 0 0 0 0 0 1 0
2 1 0 0 5 0 1 0 0 0 0 1 0
3 1 0 0 0 0 1 0 0 0 0 1 9
loop_
_pdbx_struct_assembly_gen.assembly_id
_pdbx_struct_assembly_gen.oper_expression
_pdbx_struct_assembly_gen.asym_id_list
first '(1,3)(2)' L
second 2 Q
invalid 999 L
";
    let result = import_text(ImportFormat::Mmcif, input).unwrap();
    let structure = &result.structures()[0];
    let sequence = &structure.declared_chain_sequences()[0];
    assert_eq!(sequence.author_chain(), Some("A"));
    assert_eq!(sequence.label_chain(), Some("L"));
    assert_eq!(sequence.monomers()[1], ["GLY", "SER"]);
    assert_eq!(sequence.to_fasta("A").unwrap().sequence(), "AXT");
    assert_eq!(
        structure.assembly_ids().collect::<Vec<_>>(),
        ["first", "second"]
    );
    assert!(structure.expand_assembly("second", 0).is_err());
    let expanded = structure.expand_assembly("first", 0).unwrap();
    assert_eq!(expanded.topology().chains().len(), 2);
    assert_eq!(expanded.declared_chain_sequences().len(), 2);
    assert_eq!(
        expanded.frames()[0]
            .present_positions()
            .map(|(_, p)| p)
            .collect::<Vec<_>>(),
        [[0.0, 6.0, 0.0], [6.0, 0.0, 9.0]],
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("assembly.cif");
    export_structure_file(&expanded, 0, None, &path).unwrap();
    assert_eq!(
        import_file(&path).unwrap().structures()[0]
            .topology()
            .chains()
            .len(),
        2
    );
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

#[test]
fn native_trajectory_writers_round_trip_indexed_frames() {
    let dir = tempfile::tempdir().unwrap();
    let topology_path = fixture("water-topology.gro");
    let mut input = import_file(&topology_path).unwrap();
    let source_path = fixture("water-trajectory.trr");
    input
        .attach_indexed_trajectory(0, &source_path, TrajectoryFormat::Trr)
        .unwrap();
    let expected = &input.structures()[0];
    for (extension, format) in [
        ("trr", TrajectoryFormat::Trr),
        ("dcd", TrajectoryFormat::Dcd),
    ] {
        let path = dir.path().join(format!("water.{extension}"));
        assert_eq!(
            export_trajectory(expected, ExportFrames::All, &path).unwrap(),
            expected.frame_count()
        );
        let mut output = import_file(&topology_path).unwrap();
        output.attach_indexed_trajectory(0, &path, format).unwrap();
        let actual = &output.structures()[0];
        assert_eq!(actual.frame_count(), expected.frame_count());
        assert_eq!(
            actual.trajectory_source().unwrap().steps(),
            expected.trajectory_source().unwrap().steps()
        );
        for index in 0..actual.frame_count() {
            let before = expected.load_frame(index).unwrap();
            let after = actual.load_frame(index).unwrap();
            for ((_, left), (_, right)) in before.present_positions().zip(after.present_positions())
            {
                assert!(left.iter().zip(right).all(|(l, r)| (l - r).abs() < 1e-5));
            }
            match (before.unit_cell(), after.unit_cell()) {
                (Some(left), Some(right)) => {
                    assert!(
                        left.lengths_angstrom()
                            .iter()
                            .zip(right.lengths_angstrom())
                            .all(|(l, r)| (l - r).abs() < 1e-5)
                    );
                    assert!(
                        left.angles_degrees()
                            .iter()
                            .zip(right.angles_degrees())
                            .all(|(l, r)| (l - r).abs() < 1e-5)
                    );
                }
                (None, None) => {}
                _ => panic!("unit-cell presence changed"),
            }
            if format == TrajectoryFormat::Trr {
                assert_eq!(before.time_ps(), after.time_ps());
            }
        }
    }
}
