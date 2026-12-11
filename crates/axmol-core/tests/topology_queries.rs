use axmol_core::{
    AtomSpec, BondGraph, BondKind, BondOrder, BondSource, BondSpec, ChainSpec, CoordinateFrame,
    Element, FrameProperties, ResidueNumber, ResidueSpec, TopologyBuilder,
};

#[test]
fn hierarchy_keeps_insertion_codes_and_conformers_distinct() {
    let mut builder = TopologyBuilder::new();
    let first_chain = builder.add_chain(ChainSpec::default()).unwrap();
    let second_chain = builder.add_chain(ChainSpec::default()).unwrap();
    let mut add_residue = |chain, insertion: Option<&str>| {
        builder
            .add_residue(ResidueSpec {
                chain,
                name: "GLY".into(),
                auth_sequence: Some(ResidueNumber::new("42")),
                label_sequence: None,
                insertion_code: insertion.map(str::to_owned),
            })
            .unwrap()
    };
    let plain = add_residue(first_chain, None);
    let other_chain = add_residue(second_chain, Some("A"));
    let inserted = add_residue(first_chain, Some("A"));
    let carbon = Element::from_symbol("C").unwrap();
    let shared = builder
        .add_atom(AtomSpec::new("C", carbon, inserted))
        .unwrap();
    let other_atom = builder
        .add_atom(AtomSpec::new("CA", carbon, other_chain))
        .unwrap();
    let mut variant = AtomSpec::new("CA", carbon, inserted);
    variant.alternate_location = Some("B".into());
    let alternate_b = builder.add_atom(variant.clone()).unwrap();
    variant.alternate_location = Some("A".into());
    let alternate_a = builder.add_atom(variant).unwrap();
    let topology = builder.build().unwrap();
    assert_eq!(
        topology
            .residues_in_chain(first_chain)
            .unwrap()
            .map(axmol_core::Residue::key)
            .collect::<Vec<_>>(),
        [plain, inserted],
    );
    let exact = topology
        .residues_by_author_id(first_chain, "42", Some("A"))
        .unwrap()
        .map(axmol_core::Residue::key)
        .collect::<Vec<_>>();
    assert_eq!(exact, [inserted]);
    assert_eq!(topology.atoms_in_residue(plain).unwrap().len(), 0);
    assert_eq!(
        topology
            .atoms_in_conformer(inserted, Some("A"))
            .unwrap()
            .map(axmol_core::Atom::key)
            .collect::<Vec<_>>(),
        [shared, alternate_a]
    );
    assert_eq!(
        topology
            .atoms_in_conformer(inserted, None)
            .unwrap()
            .map(axmol_core::Atom::key)
            .collect::<Vec<_>>(),
        [shared]
    );
    let frame = CoordinateFrame::from_optional_positions(
        &topology,
        vec![Some([0.0; 3]), Some([1.0; 3]), None, Some([2.0; 3])],
        FrameProperties::default(),
    )
    .unwrap();
    assert_eq!(
        frame.position_by_key(&topology, alternate_a),
        Some([2.0; 3])
    );
    assert_eq!(frame.position_by_key(&topology, alternate_b), None);
    assert_eq!(frame.position_by_key(&topology, other_atom), Some([1.0; 3]));

    let mut foreign = TopologyBuilder::new();
    let foreign_chain = foreign.add_chain(ChainSpec::default()).unwrap();
    assert!(topology.residues_in_chain(foreign_chain).is_none());
}

#[test]
fn bond_graph_retains_source_and_can_exclude_coordination() {
    let mut builder = TopologyBuilder::new();
    let chain = builder.add_chain(ChainSpec::default()).unwrap();
    let residue = builder
        .add_residue(ResidueSpec {
            chain,
            name: "LIG".into(),
            auth_sequence: None,
            label_sequence: None,
            insertion_code: None,
        })
        .unwrap();
    let [a, b, c, d] = ["A", "B", "C", "D"].map(|name| {
        builder
            .add_atom(AtomSpec::new(name, Element::UNKNOWN, residue))
            .unwrap()
    });
    for (atom_a, atom_b, kind, order, source) in [
        (
            b,
            a,
            BondKind::Covalent,
            BondOrder::Double,
            BondSource::ExplicitFile,
        ),
        (
            b,
            c,
            BondKind::Coordination,
            BondOrder::Unknown,
            BondSource::ComponentDictionary,
        ),
    ] {
        builder
            .add_bond(BondSpec {
                atom_a,
                atom_b,
                kind,
                order,
                source,
            })
            .unwrap();
    }
    let topology = builder.build().unwrap();
    let graph = BondGraph::new(&topology);
    let hits: Vec<_> = graph.neighbors(b).unwrap().collect();
    assert_eq!(hits, [(a, &topology.bonds()[0]), (c, &topology.bonds()[1])]);
    assert_eq!(graph.neighbors(d).unwrap().len(), 0);
    assert_eq!(graph.connected_components(None), [vec![a, b, c], vec![d]]);
    assert_eq!(
        graph.connected_components(Some(BondKind::Covalent)),
        [vec![a, b], vec![c], vec![d]]
    );
}
