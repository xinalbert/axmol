use axmol_core::{
    AtomSpec, ChainSpec, CoordinateFrame, Element, FrameProperties, ResidueSpec, TopologyBuilder,
    UnitCell,
    geometry::{
        FitError, MeasurementError, PointPair, RigidTransform, angle_degrees, cartesian_distance,
        dihedral_degrees, refine_superposition, superpose,
    },
};

#[test]
fn public_measurements_keep_the_signed_dihedral_and_reject_invalid_geometry() {
    let origin = [0.0; 3];
    let x = [1.0, 0.0, 0.0];
    let y = [0.0, 1.0, 0.0];
    assert!((cartesian_distance(origin, [3.0, 4.0, 0.0]) - 5.0).abs() < 1e-12);
    assert!((angle_degrees([y, origin, x]).unwrap() - 90.0).abs() < 1e-12);
    for sign in [-1.0, 1.0] {
        let angle = dihedral_degrees([y, origin, x, [1.0, 0.0, sign]]).unwrap();
        assert!((angle - sign * 90.0).abs() < 1e-12);
    }
    assert_eq!(
        angle_degrees([origin; 3]),
        Err(MeasurementError::InvalidDisplacement)
    );
    assert_eq!(
        angle_degrees([[f64::NAN, 1.0, 2.0], origin, x]),
        Err(MeasurementError::InvalidDisplacement)
    );
    assert_eq!(
        dihedral_degrees([y, origin, x, [2.0, 0.0, 0.0]]),
        Err(MeasurementError::Collinear)
    );
}

#[test]
fn transform_preserves_missing_atoms_and_frame_metadata() {
    let right_angle = [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
    let shift = [9.0, -2.0, 4.0];
    let transform = RigidTransform::new(right_angle, shift).unwrap();
    let mut builder = TopologyBuilder::new();
    let chain = builder.add_chain(ChainSpec::default()).unwrap();
    let residue = builder
        .add_residue(ResidueSpec {
            chain,
            name: "GLY".into(),
            auth_sequence: None,
            label_sequence: None,
            insertion_code: None,
        })
        .unwrap();
    let [present, absent] = ["CA", "N"].map(|name| {
        builder
            .add_atom(AtomSpec::new(name, Element::UNKNOWN, residue))
            .unwrap()
    });
    let topology = builder.build().unwrap();
    let cell = UnitCell::new([20.0, 21.0, 22.0], [90.0; 3]).unwrap();
    let frame = CoordinateFrame::from_optional_positions(
        &topology,
        vec![Some([4.0, 7.0, 3.0]), None],
        FrameProperties::default().with_occupancy(vec![Some(0.5), None]),
    )
    .unwrap()
    .with_unit_cell(cell)
    .with_time_ps(12.0)
    .unwrap();
    let moved = transform.apply_to_frame(&frame).unwrap();
    assert_eq!(
        moved.position_by_key(&topology, present),
        Some([2.0, 2.0, 7.0])
    );
    assert_eq!(
        frame.position_by_key(&topology, present),
        Some([4.0, 7.0, 3.0])
    );
    assert_eq!(moved.position_by_key(&topology, absent), None);
    assert_eq!(moved.unit_cell(), frame.unit_cell());
    assert_eq!(moved.time_ps(), Some(12.0));
    assert_eq!(
        moved.occupancy(topology.atom_index(present).unwrap()),
        Some(0.5)
    );
    assert_eq!(transform.rotation(), right_angle);
    assert_eq!(transform.translation(), shift);

    let mirror = [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    assert_eq!(
        RigidTransform::new(mirror, shift),
        Err(FitError::InvalidRotation)
    );
}

#[test]
fn three_noncollinear_pairs_are_sufficient_for_a_proper_fit() {
    let points = [[0., 0., 0.], [3., 0., 0.], [0., 4., 0.]];
    let pairs = points.map(|[x, y, z]| PointPair {
        mobile: [x, y, z],
        target: [9. - y, x - 2., z + 4.],
    });
    let fit = superpose(&pairs).unwrap();
    assert!(fit.rmsd < 1e-12);
    assert!(cartesian_distance(fit.transform.translation(), [9., -2., 4.]) < 1e-12);
    assert!(cartesian_distance(fit.transform.apply([3., 4., 5.]), [5., 1., 9.]) < 1e-12);
    assert_eq!(superpose(&pairs[..2]), Err(FitError::InsufficientPairs));
    let mut nonfinite = pairs;
    nonfinite[1].mobile[0] = f64::NAN;
    assert_eq!(superpose(&nonfinite), Err(FitError::NonFinitePair(1)));
    assert_eq!(
        refine_superposition(pairs.to_vec(), f64::INFINITY, 5),
        Err(FitError::InvalidCutoff)
    );
}
