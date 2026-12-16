use std::sync::atomic::AtomicBool;

use axmol_analysis::interactions::{
    CoordinationGeometry, InteractionError, Kind, Report, SpatialClass, Status, calculate,
    calculate_detailed,
};
use axmol_core::{
    AtomKey, AtomSpec, BondKind, BondOrder, BondSource, BondSpec, ChainSpec, CoordinateFrame,
    Element, FrameProperties, ResidueKey, ResidueSpec, Topology, TopologyBuilder,
};

static RUN: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct Model {
    builder: TopologyBuilder,
    points: Vec<Option<[f64; 3]>>,
}
impl Model {
    fn residue(&mut self, name: &str) -> ResidueKey {
        let chain = self.builder.add_chain(ChainSpec::default()).unwrap();
        self.builder
            .add_residue(ResidueSpec {
                chain,
                name: name.into(),
                auth_sequence: None,
                label_sequence: None,
                insertion_code: None,
            })
            .unwrap()
    }
    fn atom(&mut self, res: ResidueKey, name: &str, element: &str, p: [f64; 3]) -> AtomKey {
        self.atom_spec(
            AtomSpec::new(name, Element::from_symbol(element).unwrap(), res),
            Some(p),
        )
    }
    fn atom_spec(&mut self, spec: AtomSpec, point: Option<[f64; 3]>) -> AtomKey {
        self.points.push(point);
        self.builder.add_atom(spec).unwrap()
    }
    fn bond(&mut self, atom_a: AtomKey, atom_b: AtomKey, order: BondOrder) {
        self.builder
            .add_bond(BondSpec {
                atom_a,
                atom_b,
                kind: BondKind::Covalent,
                order,
                source: BondSource::ExplicitFile,
            })
            .unwrap();
    }
    fn ring(&mut self, res: ResidueKey, center: [f64; 3]) -> Vec<AtomKey> {
        let keys: Vec<_> = (0..6)
            .map(|i| {
                let t = std::f64::consts::PI * f64::from(i) / 3.;
                self.atom(
                    res,
                    &format!("R{i}"),
                    "C",
                    [
                        center[0] + 1.4 * t.cos(),
                        center[1] + 1.4 * t.sin(),
                        center[2],
                    ],
                )
            })
            .collect();
        for i in 0..6 {
            self.bond(keys[i], keys[(i + 1) % 6], BondOrder::Aromatic);
        }
        keys
    }
    fn build(self) -> (Topology, CoordinateFrame) {
        let top = self.builder.build().unwrap();
        let frame =
            CoordinateFrame::from_optional_positions(&top, self.points, FrameProperties::default())
                .unwrap();
        (top, frame)
    }
    fn report(self) -> Report {
        let (top, frame) = self.build();
        calculate(&top, &frame, None, &RUN).unwrap()
    }
}

#[test]
fn water_bridge_needs_two_directed_bonds() {
    let mut m = Model::default();
    let water = m.residue("HOH");
    let oxygen = m.atom(water, "O", "O", [0.; 3]);
    let donors = [-1., 1.].map(|sign| {
        let res = m.residue("LYS");
        let n = m.atom(res, "NZ", "N", [3.5 * sign, 0., 0.]);
        let h = m.atom(res, "H", "H", [2.5 * sign, 0., 0.]);
        m.bond(n, h, BondOrder::Single);
        n
    });
    let mut bent = m.points.clone();
    bent[2] = Some([-3.5, 1., 0.]);
    let (top, frame) = m.build();
    let report = calculate(&top, &frame, None, &RUN).unwrap();
    assert_eq!(report.topology_id, top.identity());
    assert_eq!(
        report
            .interactions
            .iter()
            .filter(|e| e.kind == Kind::HydrogenBond)
            .count(),
        2
    );
    let bridge = report
        .interactions
        .iter()
        .find(|e| e.kind == Kind::WaterBridge)
        .unwrap();
    assert_eq!(bridge.via, Some(oxygen));
    assert_eq!(bridge.participants, donors.map(|key| vec![key]));
    assert_eq!(
        report
            .between(&top, &donors[1..], &donors[..1])
            .unwrap()
            .collect::<Vec<_>>(),
        [bridge]
    );
    assert_eq!(report.between(&top, &donors, &donors).unwrap().count(), 1);
    assert_eq!(report.between(&top, &[], &donors).unwrap().count(), 0);
    for pos in [bent[2], None] {
        bent[2] = pos;
        let changed = CoordinateFrame::from_optional_positions(
            &top,
            bent.clone(),
            FrameProperties::default(),
        )
        .unwrap();
        let other = calculate(&top, &changed, None, &RUN).unwrap();
        let detailed = calculate_detailed(&top, &changed, None, &RUN).unwrap();
        assert_eq!(detailed.report, other);
        assert_eq!(detailed.missing_hydrogens.len(), usize::from(pos.is_none()));
        if let Some(missing) = detailed.missing_hydrogens.first() {
            assert_eq!((missing.donor, missing.acceptor), (donors[0], oxygen));
            assert!(
                detailed
                    .decisions
                    .iter()
                    .any(|e| e.kind == Kind::WaterBridge
                        && e.status == Status::Uncertain
                        && e.via == Some(oxygen))
            );
        }
        assert_eq!(other.interactions.len(), 1);
        assert_eq!(other.interactions[0].kind, Kind::HydrogenBond);
    }
    assert!(matches!(
        calculate(&top, &frame, Some(&[]), &RUN),
        Err(InteractionError::MaskLength { .. })
    ));
    assert_eq!(
        calculate(&top, &frame, None, &AtomicBool::new(true)),
        Err(InteractionError::Cancelled)
    );
    let (foreign, _) = Model::default().build();
    assert!(matches!(
        report.between(&foreign, &[], &[]),
        Err(InteractionError::ReportTopologyMismatch)
    ));
    assert_eq!(
        calculate(&foreign, &frame, None, &RUN),
        Err(InteractionError::FrameTopologyMismatch)
    );
}

#[test]
fn spatial_contacts_include_cutoff_and_separate_metal_sites() {
    let mut model = Model::default();
    let first = model.residue("ALA");
    let second = model.residue("LIG");
    let origin = model.atom(first, "CB", "C", [0.; 3]);
    let keys = [0., 3.4, 8., 8.001].map(|x| model.atom(second, "C", "C", [-x, 0., 0.]));
    let zinc = model.atom(second, "ZN", "Zn", [1., 0., 0.]);
    let (top, frame) = model.build();
    let detailed = calculate_detailed(&top, &frame, None, &RUN).unwrap();
    assert_eq!(detailed.contacts.len(), 4);
    for (key, class) in [
        (keys[0], SpatialClass::Clash),
        (keys[1], SpatialClass::VanDerWaals),
        (keys[2], SpatialClass::Proximal),
        (zinc, SpatialClass::MetalProximal),
    ] {
        assert!(
            detailed
                .contacts
                .iter()
                .any(|contact| contact.atoms == [origin, key] && contact.class == class)
        );
    }
    let mut other = Model::default();
    let residue = other.residue("LIG");
    let external = other.atom(residue, "C", "C", [0.; 3]);
    assert!(
        matches!(detailed.report.between(&top,&[origin],&[external]),Err(InteractionError::UnknownAtom(key)) if key==external)
    );
}

#[test]
fn ring_geometry_and_alkyl_contacts() {
    let mut m = Model::default();
    let first = m.residue("LIG");
    let ring = m.ring(first, [0.; 3]);
    let second = m.residue("LIG");
    m.ring(second, [0., 0., -3.6]);
    let donor = m.residue("MET");
    let carbon = m.atom(donor, "CE", "C", [0., 0., 4.]);
    let hydrogen = m.atom(donor, "HE", "H", [0., 0., 3.]);
    m.bond(carbon, hydrogen, BondOrder::Single);
    let partner = m.residue("ALA");
    let methyl = m.atom(partner, "CB", "C", [4., 0., 4.]);
    let h = m.atom(partner, "HB", "H", [5., 0., 4.]);
    m.bond(methyl, h, BondOrder::Single);
    let report = m.report();
    let events = &report.interactions;
    for kind in [
        Kind::PiStacking,
        Kind::PiSigma,
        Kind::PiAlkyl,
        Kind::AlkylAlkyl,
        Kind::Hydrophobic,
    ] {
        assert!(events.iter().any(|e| e.kind == kind), "{kind:?}");
    }
    let sigma = events.iter().find(|e| e.kind == Kind::PiSigma).unwrap();
    assert_eq!(sigma.participants, [vec![carbon], ring]);
    assert_eq!(sigma.via, Some(hydrogen));
    assert_eq!(
        events.iter().filter(|e| e.kind == Kind::PiStacking).count(),
        1
    );
}

#[test]
fn ions_halogen_and_metal() {
    let mut m = Model::default();
    let ring = m.residue("LIG");
    m.ring(ring, [0.; 3]);
    let lys = m.residue("LYS");
    m.atom(lys, "NZ", "N", [0., 0., 3.]);
    let asp = m.residue("ASP");
    m.atom(asp, "OD1", "O", [0., 0., -2.5]);
    let zn = m.residue("ZN");
    m.atom(zn, "ZN", "Zn", [2., 0., -2.5]);
    let lig = m.residue("LIG");
    let cl = m.atom(lig, "CL", "Cl", [-3., 0., -2.5]);
    let carbon = m.atom(lig, "C1", "C", [-4.7, 0., -2.5]);
    m.bond(carbon, cl, BondOrder::Single);
    let report = m.report();
    for kind in [Kind::AnionPi, Kind::MetalSite, Kind::MetalCoordination] {
        assert!(
            report
                .interactions
                .iter()
                .any(|e| e.kind == kind && e.status == Status::Uncertain)
        );
    }
    for kind in [
        Kind::CationPi,
        Kind::AnionPi,
        Kind::SaltBridge,
        Kind::MetalCoordination,
        Kind::HalogenBond,
    ] {
        assert!(
            report.interactions.iter().any(|e| e.kind == kind),
            "{kind:?}"
        );
    }
}

#[test]
fn halogen_candidates_require_short_directional_contacts() {
    for (angle, distance, covalent, expected) in [
        (151.0_f64, 3.6, true, Some(Status::Accepted)),
        (149.45, 3.125, true, Some(Status::Uncertain)),
        (144.08, 3.238, true, Some(Status::Uncertain)),
        (139.9, 3.1, true, None),
        (145.0, 3.6, true, None),
        (145.0, 3.1, false, None),
        (145.0, 2.4, true, None),
    ] {
        let mut m = Model::default();
        let ligand = m.residue("LIG");
        let carbon = m.atom(ligand, "C1", "C", [-1.9, 0., 0.]);
        let bromine = m.atom(ligand, "BR1", "Br", [0.; 3]);
        if covalent {
            m.bond(carbon, bromine, BondOrder::Single);
        }
        let t = (180. - angle).to_radians();
        let partner = m.residue("ALA");
        let oxygen = m.atom(
            partner,
            "O",
            "O",
            [distance * t.cos(), distance * t.sin(), 0.],
        );
        let report = m.report();
        let mut contacts = report
            .interactions
            .iter()
            .filter(|e| e.kind == Kind::HalogenBond);
        let event = contacts.next();
        assert_eq!(
            event.map(|e| e.status),
            expected,
            "{angle} deg, {distance} A"
        );
        assert!(contacts.next().is_none());
        if let Some(event) = event {
            assert_eq!(event.participants, [vec![bromine], vec![oxygen]]);
            assert_eq!(event.via, Some(carbon));
            assert!((event.angle_degrees.unwrap() - angle).abs() < 1e-10);
        }
    }
}

#[test]
fn quaternary_ammonium_keeps_inferred_charge_distinct_from_explicit_charge() {
    use axmol_analysis::features::{GroupKind, perceive};

    for (formal, order, source, carbon_count, extra, expected) in [
        (
            None,
            BondOrder::Single,
            BondSource::ComponentDictionary,
            4,
            None,
            Some(Status::Uncertain),
        ),
        (
            Some(1),
            BondOrder::Single,
            BondSource::ExplicitFile,
            4,
            None,
            Some(Status::Accepted),
        ),
        (
            Some(0),
            BondOrder::Single,
            BondSource::ExplicitFile,
            4,
            None,
            None,
        ),
        (
            None,
            BondOrder::Single,
            BondSource::GeometryInferred,
            4,
            None,
            None,
        ),
        (
            None,
            BondOrder::Unknown,
            BondSource::ExplicitFile,
            4,
            None,
            None,
        ),
        (
            None,
            BondOrder::Single,
            BondSource::ExplicitFile,
            3,
            Some("H"),
            None,
        ),
        (
            None,
            BondOrder::Single,
            BondSource::ExplicitFile,
            4,
            Some("H"),
            None,
        ),
    ] {
        let mut m = Model::default();
        let aromatic = m.residue("LIG");
        let ring = m.ring(aromatic, [0.; 3]);
        let ligand = m.residue("AMM");
        let mut spec = AtomSpec::new("N1", Element::from_symbol("N").unwrap(), ligand);
        spec.formal_charge = formal;
        let nitrogen = m.atom_spec(spec, Some([0., 0., 4.]));
        for (i, position) in [
            [0., 0., 5.4],
            [1.3, 0., 3.5],
            [-0.7, 1.1, 3.5],
            [-0.7, -1.1, 3.5],
        ]
        .into_iter()
        .take(carbon_count)
        .enumerate()
        {
            let spec = AtomSpec::new(format!("C{i}"), Element::from_symbol("C").unwrap(), ligand);
            let carbon = m.atom_spec(spec, (i != 3).then_some(position));
            m.builder
                .add_bond(BondSpec {
                    atom_a: nitrogen,
                    atom_b: carbon,
                    kind: BondKind::Covalent,
                    order,
                    source,
                })
                .unwrap();
        }
        if let Some(element) = extra {
            let h = m.atom_spec(
                AtomSpec::new("H", Element::from_symbol(element).unwrap(), ligand),
                None,
            );
            m.bond(nitrogen, h, BondOrder::Single);
        }
        let (top, frame) = m.build();
        let labels = perceive(&top, &frame, None, &RUN).unwrap();
        let feature = labels.atoms.iter().find(|a| a.atom == nitrogen).unwrap();
        assert_eq!(feature.charge_sign, i8::from(expected.is_some()));
        let group = labels.groups.iter().find(|g| g.atoms == [nitrogen]);
        assert_eq!(
            group.map(|g| g.kind.clone()),
            expected.map(|status| GroupKind::Charge {
                sign: 1,
                explicit: status == Status::Accepted,
            })
        );
        let report = calculate(&top, &frame, None, &RUN).unwrap();
        let event = report
            .interactions
            .iter()
            .find(|e| e.kind == Kind::CationPi);
        assert_eq!(event.map(|e| e.status), expected);
        if let Some(event) = event {
            assert_eq!(event.participants, [vec![nitrogen], ring]);
        }
    }
}

#[test]
fn charged_groups_use_centers_and_distinguish_repulsion() {
    let mut m = Model::default();
    let acid = m.residue("ASP");
    let group = [("CG", "C", 0.), ("OD1", "O", -1.), ("OD2", "O", 1.)]
        .map(|(name, element, x)| m.atom(acid, name, element, [x, 0., 0.]));
    for x in [-2., 2.] {
        let r = m.residue("LIG");
        let mut spec = AtomSpec::new("N", Element::from_symbol("N").unwrap(), r);
        spec.formal_charge = Some(1);
        m.builder.add_atom(spec).unwrap();
        m.points.push(Some([x, 4., 0.]));
    }
    let report = m.report();
    let salt: Vec<_> = report
        .interactions
        .iter()
        .filter(|e| e.kind == Kind::SaltBridge)
        .collect();
    assert_eq!(salt.len(), 2);
    for e in salt {
        assert_eq!(e.participants[0], group);
        assert!((e.distance_angstrom - 20f64.sqrt()).abs() < 1e-8);
        assert_eq!(e.status, Status::Uncertain);
    }
    assert_eq!(
        report
            .interactions
            .iter()
            .filter(|e| e.kind == Kind::ElectrostaticRepulsion && e.status == Status::Accepted)
            .count(),
        1
    );
}

#[test]
fn carboxyl_charge_uses_compatible_bonded_hydrogen() {
    use axmol_analysis::features::{GroupKind, perceive};

    // bond, hydrogen coordinates, hydrogen masked, other alternate, formal charge
    let cases = [
        (true, true, false, false, None, [0, 0], true),
        (true, true, false, false, Some(0), [0, 0], true),
        (true, true, false, false, Some(-1), [-1, 0], false),
        (true, false, false, false, None, [0, 0], false),
        (true, true, true, false, None, [0, 0], false),
        (true, true, false, true, None, [-1, -1], false),
        (false, true, false, false, None, [-1, -1], false),
        (false, true, false, false, Some(0), [0, -1], false),
    ];
    for (comp, carbon, ox1, ox2) in [("ASP", "CG", "OD1", "OD2"), ("GLU", "CD", "OE1", "OE2")] {
        for (bonded, present, masked, alternate, formal, signs, donor_expected) in cases {
            let mut m = Model::default();
            let acid = m.residue(comp);
            let c = m.atom(acid, carbon, "C", [-1.25, 0., 0.]);
            let other = m.atom(acid, ox1, "O", [-1.8, 1.1, 0.]);
            let mut spec = AtomSpec::new(ox2, Element::from_symbol("O").unwrap(), acid);
            spec.formal_charge = formal;
            if alternate {
                spec.alternate_location = Some("A".into());
            }
            let donor = m.atom_spec(spec, Some([0.; 3]));
            let mut spec = AtomSpec::new("H", Element::from_symbol("H").unwrap(), acid);
            if alternate {
                spec.alternate_location = Some("B".into());
            }
            let h_slot = m.points.len();
            let h = m.atom_spec(spec, present.then_some([1., 0., 0.]));
            m.bond(c, other, BondOrder::Double);
            m.bond(c, donor, BondOrder::Single);
            if bonded {
                m.bond(donor, h, BondOrder::Single);
            }
            let ligand = m.residue("LIG");
            let acceptor = m.atom(ligand, "O", "O", [2.8, 0., 0.]);
            let lys = m.residue("LYS");
            m.atom(lys, "NZ", "N", [-1.25, 4.7, 0.]);
            let (top, frame) = m.build();
            let mut mask = vec![true; top.atom_count()];
            mask[h_slot] = !masked && !alternate;

            let features = perceive(&top, &frame, Some(&mask), &RUN).unwrap();
            let oxygen = |key| features.atoms.iter().find(|a| a.atom == key).unwrap();
            assert_eq!(
                [oxygen(donor).charge_sign, oxygen(other).charge_sign],
                signs
            );
            assert_eq!(
                oxygen(donor).donor,
                donor_expected,
                "{comp}, charge {formal:?}"
            );
            assert!(oxygen(acceptor).acceptor);
            let charged = signs.contains(&-1);
            let group = features
                .groups
                .iter()
                .find(|g| g.atoms.contains(&donor) && matches!(g.kind, GroupKind::Charge { .. }));
            assert_eq!(
                group.map(|g| &g.kind),
                charged.then_some(&GroupKind::Charge {
                    sign: -1,
                    explicit: formal == Some(-1)
                }),
            );

            let report = calculate(&top, &frame, Some(&mask), &RUN).unwrap();
            let event = report
                .interactions
                .iter()
                .find(|e| e.kind == Kind::HydrogenBond);
            assert_eq!(event.is_some(), donor_expected);
            if let Some(event) = event {
                assert_eq!(event.participants, [vec![donor], vec![acceptor]]);
                assert_eq!(event.via, Some(h));
                assert_eq!(event.status, Status::Accepted);
            }
            assert_eq!(
                report
                    .interactions
                    .iter()
                    .any(|e| e.kind == Kind::SaltBridge),
                charged
            );
        }
    }
}

#[test]
fn alkyl_components_and_shortest_hydrophobic_pair() {
    let mut m = Model::default();
    for y in [0., 3.6] {
        let res = m.residue("LIG");
        let [a, b] = [0., 1.5].map(|x| m.atom(res, "C", "C", [x, y, 0.]));
        m.bond(a, b, BondOrder::Single);
    }
    let (top, frame) = m.build();
    let result = calculate_detailed(&top, &frame, None, &RUN).unwrap();
    assert_eq!(result.contacts.len(), 4);
    let features = axmol_analysis::features::perceive(&top, &frame, None, &RUN).unwrap();
    assert_eq!(features.groups.len(), 2);
    assert!(
        features.groups.iter().all(|group| group.atoms.len() == 2
            && group.kind == axmol_analysis::features::GroupKind::Alkyl)
    );
    let events = &result.report.interactions;
    assert_eq!(
        events
            .iter()
            .filter(|e| e.kind == Kind::Hydrophobic)
            .count(),
        1
    );
    let groups: Vec<_> = events
        .iter()
        .filter(|e| e.kind == Kind::AlkylAlkyl)
        .collect();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].participants.each_ref().map(Vec::len), [2, 2]);
}

#[test]
fn fused_cycles_share_one_ring_system_and_one_pi_contact() {
    let mut m = Model::default();
    let res = m.residue("LIG");
    let ring = m.ring(res, [0.; 3]);
    let center = [2.1, 0.7 * 3f64.sqrt(), 0.];
    let mut previous = ring[0];
    for step in [5, 0, 1, 2] {
        let t = std::f64::consts::PI * f64::from(step) / 3.;
        let next = m.atom(
            res,
            "C",
            "C",
            [center[0] + 1.4 * t.cos(), center[1] + 1.4 * t.sin(), 0.],
        );
        m.bond(previous, next, BondOrder::Aromatic);
        previous = next;
    }
    m.bond(previous, ring[1], BondOrder::Aromatic);
    let other = m.residue("LYS");
    m.atom(other, "NZ", "N", [center[0] / 2., center[1] / 2., 3.5]);
    let (top, frame) = m.build();
    let features = axmol_analysis::features::perceive(&top, &frame, None, &RUN).unwrap();
    assert_eq!(features.aromatic_rings.len(), 1);
    assert_eq!(features.aromatic_rings[0].len(), 10);
    let report = calculate(&top, &frame, None, &RUN).unwrap();
    assert_eq!(
        report
            .interactions
            .iter()
            .filter(|e| e.kind == Kind::CationPi)
            .count(),
        1
    );
}

#[test]
fn stacked_bases_have_a_distinct_label() {
    let mut m = Model::default();
    for (name, z) in [("DC", 0.), ("DT", 3.4)] {
        let r = m.residue(name);
        m.ring(r, [0., 0., z]);
    }
    let report = m.report();
    assert_eq!(
        report
            .interactions
            .iter()
            .filter(|e| e.kind == Kind::BaseStacking)
            .count(),
        1
    );
    assert!(
        !report
            .interactions
            .iter()
            .any(|e| matches!(e.kind, Kind::PiStacking | Kind::Hydrophobic))
    );
}

#[test]
fn weak_stacking_preserves_status_and_base_identity() {
    for (names, kind) in [
        (["LIG", "LIG"], Kind::PiStacking),
        (["DC", "DT"], Kind::BaseStacking),
    ] {
        for (offset, height, status) in [
            (0.0, 3.4, Some(Status::Accepted)),
            (3.0, 3.4, Some(Status::Uncertain)),
            (4.0, 3.4, None),
            (3.0, 4.6, None),
            (3.0, 2.4, None),
        ] {
            let mut m = Model::default();
            let a = m.residue(names[0]);
            let b = m.residue(names[1]);
            let atoms = [m.ring(a, [0.; 3]), m.ring(b, [offset, 0., height])];
            let (top, frame) = m.build();
            let report = calculate(&top, &frame, None, &RUN).unwrap();
            let detailed = calculate_detailed(&top, &frame, None, &RUN).unwrap();
            assert_eq!(detailed.report, report);
            let mut events = report
                .between(&top, &atoms[0], &atoms[1])
                .unwrap()
                .filter(|e| matches!(e.kind, Kind::PiStacking | Kind::BaseStacking));
            let event = events.next();
            assert_eq!(event.map(|e| (e.kind, e.status)), status.map(|s| (kind, s)));
            assert!(events.next().is_none());
        }
    }
}

#[test]
fn off_axis_cation_pi_requires_a_nearby_ring() {
    for (charge, position, status) in [
        (1, [0., 0., 4.], Some(Status::Accepted)),
        (1, [3., 0., 4.], Some(Status::Uncertain)),
        (1, [3.5, 0., 4.9], Some(Status::Uncertain)),
        (1, [4., 0., 5.7], None),
        (1, [4., 0., 2.8], None),
        (-1, [3., 0., 4.], None),
    ] {
        let mut m = Model::default();
        let a = m.residue("LIG");
        let ring = m.ring(a, [0.; 3]);
        let b = m.residue("ION");
        let mut ion = AtomSpec::new("N1", Element::from_symbol("N").unwrap(), b);
        ion.formal_charge = Some(charge);
        let key = m.atom_spec(ion, Some(position));
        let report = m.report();
        let mut events = report
            .interactions
            .iter()
            .filter(|e| matches!(e.kind, Kind::CationPi | Kind::AnionPi));
        let event = events.next();
        assert_eq!(
            event.map(|e| (e.kind, e.status)),
            status.map(|s| (Kind::CationPi, s)),
            "charge {charge}, position {position:?}"
        );
        assert!(events.next().is_none());
        if let Some(e) = event {
            assert_eq!(e.participants, [vec![key], ring]);
        }
    }
}

#[test]
fn metal_site_fits_are_permutation_invariant_and_reject_distortion() {
    use CoordinationGeometry::{
        Octahedral, SquarePlanar, SquarePyramidal, Tetrahedral, TrigonalBipyramidal,
    };
    let axes = [
        [2., 0., 0.],
        [0., 2., 0.],
        [-2., 0., 0.],
        [0., -2., 0.],
        [0., 0., 2.],
        [0., 0., -2.],
    ];
    let tetra = [[1., 1., 1.], [1., -1., -1.], [-1., 1., -1.], [-1., -1., 1.]];
    let tri = [
        [2., 0., 0.],
        [0., 0., 2.],
        [-1., 3f64.sqrt(), 0.],
        [0., 0., -2.],
        [-1., -3f64.sqrt(), 0.],
    ];
    for (element, coords, shape) in [
        ("Zn", &tetra[..], Tetrahedral),
        ("Cu", &axes[..4], SquarePlanar),
        ("Zn", &tri, TrigonalBipyramidal),
        ("Zn", &axes[..5], SquarePyramidal),
        ("Mg", &axes, Octahedral),
    ] {
        for reverse in [true, false] {
            let mut m = Model::default();
            let metal = m.residue("ION");
            m.atom(metal, element, element, [0.; 3]);
            let mut points = coords.to_vec();
            if reverse {
                points.reverse();
            }
            for p in points {
                let r = m.residue("HOH");
                m.atom(r, "O", "O", p);
            }
            let report = m.report();
            let site = report
                .interactions
                .iter()
                .find(|e| e.kind == Kind::MetalSite)
                .unwrap();
            assert_eq!(site.status, Status::Accepted);
            let fit = site.site_fit.unwrap();
            assert_eq!(fit.geometry, Some(shape));
            assert_eq!(fit.coordination_number, coords.len());
            assert!(fit.angle_rms_degrees.unwrap() < 1e-5);
            assert_eq!(
                report
                    .interactions
                    .iter()
                    .filter(|e| e.kind == Kind::MetalCoordination && e.site_fit == Some(fit))
                    .count(),
                coords.len()
            );
        }
    }
    let mut m = Model::default();
    let zinc = m.residue("ZN");
    m.atom(zinc, "ZN", "Zn", [0.; 3]);
    for p in &axes[..4] {
        let r = m.residue("HOH");
        m.atom(r, "O", "O", *p);
    }
    let (top, frame) = m.build();
    let result = calculate_detailed(&top, &frame, None, &RUN).unwrap();
    assert_eq!(
        result
            .decisions
            .iter()
            .filter(|e| e.status == Status::Rejected && e.site_fit.is_some())
            .count(),
        5
    );
    assert!(
        !result
            .report
            .interactions
            .iter()
            .any(|e| e.site_fit.is_some())
    );
}

#[test]
fn disulfide_boundaries_and_clash_suppression() {
    for (d, status) in [
        (1.83, Status::Rejected),
        (1.8342, Status::Accepted),
        (2.2418, Status::Accepted),
        (2.5, Status::Uncertain),
    ] {
        let mut m = Model::default();
        for x in [0., d] {
            let r = m.residue("CYS");
            m.atom(r, "SG", "S", [x, 0., 0.]);
        }
        let (top, frame) = m.build();
        let result = calculate_detailed(&top, &frame, None, &RUN).unwrap();
        assert!(
            result
                .report
                .interactions
                .iter()
                .chain(&result.decisions)
                .any(|e| e.kind == Kind::Disulfide && e.status == status)
        );
        assert_eq!(result.contacts.is_empty(), status == Status::Accepted);
    }
}

#[test]
fn coplanar_bases_require_distinct_hydrogen_bonds() {
    let mut m = Model::default();
    let a = m.residue("DA");
    let b = m.residue("DT");
    m.ring(a, [-3., 0., 0.]);
    m.ring(b, [3., 0., 0.]);
    for (res, name, other, acceptor, sign) in [(a, "N6", b, "O4", 1.), (b, "N3", a, "N1", -1.)] {
        let nitrogen = m.atom(res, name, "N", [-1.5 * sign, sign, 0.]);
        let hydrogen = m.atom(res, "H", "H", [-0.5 * sign, sign, 0.]);
        m.bond(nitrogen, hydrogen, BondOrder::Single);
        m.atom(other, acceptor, &acceptor[..1], [1.5 * sign, sign, 0.]);
    }
    let (top, frame) = m.build();
    let mut mask = vec![true; top.atom_count()];
    for expected in [1, 0] {
        let report = calculate(&top, &frame, Some(&mask), &RUN).unwrap();
        assert_eq!(
            report
                .interactions
                .iter()
                .filter(|e| e.kind == Kind::BasePair)
                .count(),
            expected
        );
        mask[16] = false;
    }
    mask[13] = false;
    let detailed = calculate_detailed(&top, &frame, Some(&mask), &RUN).unwrap();
    assert_eq!(detailed.missing_hydrogens.len(), 2);
    let candidate = detailed
        .decisions
        .iter()
        .find(|event| event.kind == Kind::BasePair)
        .unwrap();
    assert_eq!(candidate.status, Status::Uncertain);
    assert_eq!(candidate.participants.each_ref().map(Vec::len), [6, 6]);
    mask[15] = false;
    let detailed = calculate_detailed(&top, &frame, Some(&mask), &RUN).unwrap();
    assert!(
        detailed
            .decisions
            .iter()
            .all(|event| event.kind != Kind::BasePair)
    );
}

#[test]
fn alternate_mask_and_covalent_exclusions() {
    let mut m = Model::default();
    let res = m.residue("ALA");
    let [first, _] = ["A", "B"].map(|alt| {
        let mut atom = AtomSpec::new("CB", Element::from_symbol("C").unwrap(), res);
        atom.alternate_location = Some(alt.into());
        m.points.push(Some([0.; 3]));
        m.builder.add_atom(atom).unwrap()
    });
    let other = m.residue("ALA");
    let last = m.atom(other, "CB", "C", [3.8, 0., 0.]);
    m.bond(first, last, BondOrder::Single);
    let (top, frame) = m.build();
    assert_eq!(
        calculate(&top, &frame, None, &RUN),
        Err(InteractionError::AmbiguousConformer(res))
    );
    let run = |mask: &[bool]| calculate(&top, &frame, Some(mask), &RUN).unwrap();
    assert_eq!(run(&[true, false, true]).interactions, []);
    let second = run(&[false, true, true]);
    assert!(second.is_compatible_with(&top));
    assert_eq!(second.interactions.len(), 2);
}

#[test]
fn crambin_matches_pdb_ssbond_pairs() {
    let imported =
        axmol_io::import_pdb_text(include_str!("../../axmol-io/tests/fixtures/rcsb/1crn.pdb"))
            .unwrap();
    let record = &imported.structures()[0];
    let top = record.topology();
    let report = calculate(top, &record.load_frame(0).unwrap(), None, &RUN).unwrap();
    let mut pairs: Vec<_> = report
        .interactions
        .iter()
        .filter(|e| e.kind == Kind::Disulfide)
        .map(|e| {
            e.participants.each_ref().map(|side| {
                let atom = top.atom(side[0]).unwrap();
                assert_eq!(atom.name().trim(), "SG");
                top.residue(atom.residue())
                    .unwrap()
                    .auth_sequence()
                    .unwrap()
                    .numeric()
                    .unwrap()
            })
        })
        .collect();
    pairs.sort_unstable();
    assert_eq!(pairs, [[3, 40], [4, 32], [16, 26]]);
}
