use std::{f64::consts::PI, sync::atomic::AtomicBool};

use axmol_analysis::{dssp, sasa};
use axmol_core::{
    AtomSpec, ChainSpec, CoordinateFrame, Element, FrameProperties, ResidueSpec, TopologyBuilder,
};

#[test]
fn dssp_public_result_keeps_residue_identity_and_rejects_foreign_inputs() {
    let text = include_str!("../../axmol-io/tests/fixtures/rcsb/1crn.pdb");
    let imported = axmol_io::import_pdb_text(text).unwrap();
    let record = &imported.structures()[0];
    let foreign = axmol_io::import_pdb_text(text).unwrap();
    let foreign = &foreign.structures()[0];
    let cancel = AtomicBool::new(false);
    let frame = record.load_frame(0).unwrap();
    let assignment = dssp::calculate(
        record.topology(),
        &frame,
        record.chain_terminations(0),
        &cancel,
    )
    .unwrap();
    assert_eq!(assignment.assigned_count(), 46);
    assert!(assignment.is_compatible_with(record.topology()));
    assert!(!assignment.is_compatible_with(foreign.topology()));
    let residues: Vec<_> = assignment.residues().collect();
    let (key, state) = residues[6];
    assert_eq!(key, record.topology().residues()[6].key());
    assert!(
        matches!(state, dssp::ResidueState::Complete { code, alt: None } if code.as_char() == 'H')
    );
    assert!(
        assignment
            .state(foreign.topology().residues()[6].key())
            .is_none()
    );
    assert!(dssp::calculate(foreign.topology(), &frame, &[], &cancel).is_err());
    assert!(
        dssp::calculate(
            record.topology(),
            &frame,
            &[foreign.topology().residues()[6].key()],
            &cancel
        )
        .is_err()
    );
}

#[test]
fn sasa_aggregates_by_identity_and_requires_an_explicit_conformer() {
    let mut builder = TopologyBuilder::new();
    let chain_a = builder.add_chain(ChainSpec::default()).unwrap();
    let chain_b = builder.add_chain(ChainSpec::default()).unwrap();
    let mut add_residue = |chain| {
        builder
            .add_residue(ResidueSpec {
                chain,
                name: "GLY".into(),
                auth_sequence: None,
                label_sequence: None,
                insertion_code: None,
            })
            .unwrap()
    };
    let residue_a = add_residue(chain_a);
    let residue_b = add_residue(chain_b);
    let carbon = Element::from_symbol("C").unwrap();
    let mut add_atom = |residue, alternate: Option<&str>| {
        let mut atom = AtomSpec::new("C", carbon, residue);
        atom.alternate_location = alternate.map(str::to_owned);
        builder.add_atom(atom).unwrap()
    };
    let a = add_atom(residue_a, Some("A"));
    add_atom(residue_a, Some("B"));
    let b = add_atom(residue_b, None);
    add_atom(residue_b, None);
    let topology = builder.build().unwrap();
    let frame = CoordinateFrame::from_optional_positions(
        &topology,
        vec![
            Some([0.0; 3]),
            Some([0.2, 0.0, 0.0]),
            Some([10.0, 0.0, 0.0]),
            None,
        ],
        FrameProperties::default(),
    )
    .unwrap();
    let cancel = AtomicBool::new(false);
    let options = sasa::SasaOptions::default();
    assert!(matches!(
        sasa::calculate(&topology, &frame, None, options, &cancel),
        Err(sasa::SasaError::AmbiguousConformer(key)) if key == residue_a
    ));
    let mask = [true, false, true, true];
    let areas = sasa::calculate(&topology, &frame, Some(&mask), options, &cancel).unwrap();
    let area = 4.0 * PI * (f64::from(1.7_f32) + options.probe_radius_angstrom).powi(2);
    assert_eq!(
        areas.atoms().map(|(key, _)| key).collect::<Vec<_>>(),
        [a, b]
    );
    assert_eq!(
        areas.residues().map(|(key, _)| key).collect::<Vec<_>>(),
        [residue_a, residue_b]
    );
    assert_eq!(
        areas.chains().map(|(key, _)| key).collect::<Vec<_>>(),
        [chain_a, chain_b]
    );
    assert!(areas.atoms().all(|(_, value)| (value - area).abs() < 1e-12));
    assert!((areas.total() - 2.0 * area).abs() < 1e-12);
    assert!((areas.residues().map(|(_, area)| area).sum::<f64>() - areas.total()).abs() < 1e-12);
    assert!((areas.chains().map(|(_, area)| area).sum::<f64>() - areas.total()).abs() < 1e-12);
}

#[test]
fn sasa_distinguishes_reporting_from_occlusion_for_custom_spheres() {
    let spheres = [
        Some(sasa::AtomSphere {
            center_angstrom: [0.0; 3],
            radius_angstrom: 1.0,
        }),
        Some(sasa::AtomSphere {
            center_angstrom: [0.0; 3],
            radius_angstrom: 2.0,
        }),
    ];
    let cancel = AtomicBool::new(false);
    let options = sasa::SasaOptions::default();
    assert_eq!(
        sasa::calculate_spheres(&spheres, Some(&[true, false]), options, &cancel).unwrap(),
        [Some(0.0), None]
    );
    assert!(matches!(
        sasa::calculate_spheres(&spheres, Some(&[true]), options, &cancel),
        Err(sasa::SasaError::MaskLengthMismatch)
    ));
    assert!(matches!(
        sasa::calculate_spheres(&spheres, None, options, &AtomicBool::new(true)),
        Err(sasa::SasaError::Cancelled)
    ));
    assert!(matches!(
        sasa::calculate_spheres(
            &spheres,
            None,
            sasa::SasaOptions {
                samples: 0,
                ..options
            },
            &cancel
        ),
        Err(sasa::SasaError::InvalidSampleCount)
    ));
}
