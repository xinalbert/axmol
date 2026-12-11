use axmol_core::{
    AtomSpec, ChainSpec, CoordinateFrame, Element, FrameProperties, ResidueSpec, Topology,
    TopologyBuilder,
};
use axmol_select::{AtomSet, NeighborSearch, SpatialQueryError};

fn structure() -> (Topology, CoordinateFrame) {
    let mut builder = TopologyBuilder::new();
    let chain = builder.add_chain(ChainSpec::default()).unwrap();
    let residues = ["LIG", "GLY"].map(|name| {
        builder
            .add_residue(ResidueSpec {
                chain,
                name: name.into(),
                auth_sequence: None,
                label_sequence: None,
                insertion_code: None,
            })
            .unwrap()
    });
    for (name, residue, alternate) in [
        ("C1", residues[0], Some("A")),
        ("C1", residues[0], Some("B")),
        ("C2", residues[0], None),
        ("CA", residues[1], None),
        ("O", residues[1], None),
        ("N", residues[1], None),
    ] {
        let mut atom = AtomSpec::new(name, Element::UNKNOWN, residue);
        atom.alternate_location = alternate.map(str::to_owned);
        builder.add_atom(atom).unwrap();
    }
    let topology = builder.build().unwrap();
    let frame = CoordinateFrame::from_optional_positions(
        &topology,
        vec![
            Some([0.0; 3]),
            Some([0.0; 3]),
            Some([0.0, 4.0, 0.0]),
            Some([3.0, 4.0, 0.0]),
            Some([11.0, 0.0, 0.0]),
            None,
        ],
        FrameProperties::default(),
    )
    .unwrap();
    (topology, frame)
}

#[test]
fn search_includes_cutoff_and_only_present_atoms() {
    let (topology, frame) = structure();
    let search = NeighborSearch::new(&topology, &frame).unwrap();
    let keys: Vec<_> = topology.atoms().iter().map(axmol_core::Atom::key).collect();
    assert_eq!(
        search
            .search([0.0; 3], 5.0)
            .unwrap()
            .into_iter()
            .map(|hit| hit.atom)
            .collect::<Vec<_>>(),
        keys[..4],
    );
    assert_eq!(search.search([0.0; 3], 0.0).unwrap().len(), 2);
    assert!(search.search([50.0; 3], 0.0).unwrap().is_empty());
    assert_eq!(
        search.search([0.0; 3], -0.1),
        Err(SpatialQueryError::InvalidRadius)
    );
    assert_eq!(
        search.search([f64::NAN; 3], 1.0),
        Err(SpatialQueryError::InvalidCenter)
    );
    let (foreign, _) = structure();
    assert!(matches!(
        NeighborSearch::new(&foreign, &frame),
        Err(SpatialQueryError::FrameTopologyMismatch)
    ));
}

#[test]
fn contacts_keep_selection_roles_and_deduplicate_overlaps() {
    let (topology, frame) = structure();
    let search = NeighborSearch::new(&topology, &frame).unwrap();
    let [a, b, shared, alpha, _, missing] = topology
        .atoms()
        .iter()
        .map(axmol_core::Atom::key)
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    let choose = |keys| AtomSet::from_atom_keys(&topology, keys).unwrap();
    let from = choose([shared, alpha, missing]);
    let to = choose([a, shared, alpha]);
    let pairs: Vec<_> = search
        .contacts_between(&from, &to, 5.0)
        .unwrap()
        .into_iter()
        .map(|hit| (hit.first, hit.second))
        .collect();
    assert_eq!(pairs, [(shared, a), (shared, alpha), (alpha, a)]);
    let all = AtomSet::all(&topology);
    let pairs: Vec<_> = search
        .contacts_between(&all, &all, 5.0)
        .unwrap()
        .into_iter()
        .map(|hit| (hit.first, hit.second))
        .collect();
    assert_eq!(
        pairs,
        [
            (a, shared),
            (a, alpha),
            (b, shared),
            (b, alpha),
            (shared, alpha)
        ]
    );
    let residues = search.residue_contacts_between(&all, &all, 5.0).unwrap();
    assert_eq!(
        residues,
        [axmol_select::ResidueContact {
            first: topology.residues()[0].key(),
            second: topology.residues()[1].key(),
            distance_angstrom: 3.0,
        }]
    );
    let (foreign, _) = structure();
    let foreign_atoms = AtomSet::all(&foreign);
    assert!(matches!(
        search.contacts_between(&all, &foreign_atoms, 5.0),
        Err(SpatialQueryError::Selection(_))
    ));
    assert!(all.to_mask(&foreign).is_err());
    assert_eq!(
        from.to_mask(&topology).unwrap(),
        [false, false, true, true, false, true]
    );
}
