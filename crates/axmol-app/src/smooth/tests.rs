use std::fmt::Write as _;

use super::*;
use axmol_io::import_pdb_text;

fn structure(values: &[f64]) -> ImportedStructure {
    let mut pdb = String::new();
    for (i, x) in values.iter().enumerate() {
        write!(pdb, "MODEL     {:4}\nATOM      1  CA  ALA A   1    {x:8.3}   0.000   0.000  1.00 20.00           C  \nATOM      2  CB  ALA A   1      30.000   0.000   0.000  1.00 25.00           C  \nENDMDL\n", i+1).unwrap();
    }
    import_pdb_text(&pdb).unwrap().structures()[0].clone()
}

fn indices(structure: &ImportedStructure) -> Vec<AtomIndex> {
    structure
        .topology()
        .atoms()
        .iter()
        .map(|atom| structure.topology().atom_index(atom.key()).unwrap())
        .collect()
}

fn xs(structure: &ImportedStructure) -> Vec<f64> {
    let atom = indices(structure)[0];
    (0..structure.frame_count())
        .map(|i| structure.load_frame(i).unwrap().position(atom).unwrap()[0])
        .collect()
}

fn assert_xs(structure: &ImportedStructure, expected: &[f64]) {
    for (actual, expected) in xs(structure).iter().zip(expected) {
        assert!((actual - expected).abs() < 1e-9, "{actual} != {expected}");
    }
}

#[test]
fn window_average_is_simultaneous_selected_and_preserves_frame_metadata() {
    let original = structure(&[0., 0., 9., 0., 0.]);
    let frames = original
        .frames()
        .iter()
        .zip([0., 2., 4., 6., 8.])
        .map(|(frame, time)| frame.clone().with_time_ps(time).unwrap())
        .collect();
    let original = original.with_coordinate_frames(frames).unwrap();
    let atoms = indices(&original);
    let options = SmoothOptions {
        window: 3,
        pbc: false,
        ..SmoothOptions::default()
    };
    let edited = smooth_structure(&original, &atoms[..1], options)
        .unwrap()
        .unwrap();
    assert_xs(&edited, &[0., 3., 3., 3., 0.]);
    assert_xs(&original, &[0., 0., 9., 0., 0.]);
    assert!(std::sync::Arc::ptr_eq(
        &edited.shared_topology(),
        &original.shared_topology()
    ));
    for (before, after) in original.frames().iter().zip(edited.frames()) {
        assert_eq!(before.position(atoms[1]), after.position(atoms[1]));
        assert_eq!(before.occupancy(atoms[0]), after.occupancy(atoms[0]));
        assert_eq!(before.b_factor(atoms[0]), after.b_factor(atoms[0]));
        assert_eq!(before.present(), after.present());
        assert_eq!(before.time_ps(), after.time_ps());
    }
    let twice = smooth_structure(
        &original,
        &atoms[..1],
        SmoothOptions {
            passes: 2,
            ..options
        },
    )
    .unwrap()
    .unwrap();
    assert_xs(&twice, &[0., 2., 3., 2., 0.]);
}

#[test]
fn endpoints_cyclic_even_windows_and_ranges_follow_pymol() {
    let original = structure(&[0., 0., 9., 0., 0.]);
    let atoms = indices(&original);
    for (ends, expected) in [
        (0, [0., 1.8, 1.8, 1.8, 0.]),
        (1, [1.8; 5]),
        (2, [0., 0., 1.8, 0., 0.]),
        (3, [1.8; 5]),
    ] {
        let result = smooth_structure(
            &original,
            &atoms[..1],
            SmoothOptions {
                window: 4,
                ends,
                pbc: false,
                ..SmoothOptions::default()
            },
        )
        .unwrap()
        .unwrap();
        assert_xs(&result, &expected);
    }
    let result = smooth_structure(
        &original,
        &atoms[..1],
        SmoothOptions {
            window: 3,
            first: 4,
            last: 2,
            pbc: false,
            ..SmoothOptions::default()
        },
    )
    .unwrap()
    .unwrap();
    assert_xs(&result, &[0., 0., 3., 0., 0.]);
}

#[test]
fn cutoff_clamps_discontinuous_jumps_on_both_sides_of_the_center() {
    let original = structure(&[0., 0., 20., 20., 20.]);
    let atoms = indices(&original);
    let options = SmoothOptions {
        window: 3,
        cutoff: 2.,
        pbc: false,
        ..SmoothOptions::default()
    };
    let result = smooth_structure(&original, &atoms[..1], options)
        .unwrap()
        .unwrap();
    assert_xs(&result, &[0., 0., 20., 20., 20.]);
}

#[test]
fn absent_coordinates_are_skipped_without_creating_atoms() {
    let original = structure(&[0., 3., 9., 0., 0.]);
    let atoms = indices(&original);
    let mut frames = original.frames().to_vec();
    frames[1] = CoordinateFrame::from_optional_positions(
        original.topology(),
        vec![None, Some([30., 0., 0.])],
        axmol_core::FrameProperties::empty(),
    )
    .unwrap();
    let original = original.with_coordinate_frames(frames).unwrap();
    let result = smooth_structure(
        &original,
        &atoms[..1],
        SmoothOptions {
            window: 3,
            pbc: false,
            ..SmoothOptions::default()
        },
    )
    .unwrap()
    .unwrap();
    assert_eq!(result.frames()[1].position(atoms[0]), None);
    assert_eq!(result.frames()[2].position(atoms[0]), Some([4.5, 0., 0.]));
}

#[test]
fn pbc_unwraps_then_wraps_molecule_centers_in_orthogonal_and_triclinic_cells() {
    for angles in [[90.; 3], [80., 75., 65.]] {
        let cell = UnitCell::new([10.; 3], angles).unwrap();
        let original = structure(&[0.; 5]);
        let atoms = indices(&original);
        let frames = [0.9, 0.95, 0.02, 0.05, 0.1]
            .iter()
            .zip(original.frames())
            .map(|(&x, frame)| {
                frame
                    .with_updated_positions(&[
                        (atoms[0], cell.fractional_to_cartesian([x, 0.2, 0.3])),
                        (atoms[1], cell.fractional_to_cartesian([x + 0.01, 0.2, 0.3])),
                    ])
                    .unwrap()
                    .with_unit_cell(cell)
            })
            .collect();
        let original = original.with_coordinate_frames(frames).unwrap();
        let result = smooth_structure(
            &original,
            &atoms[..1],
            SmoothOptions {
                window: 3,
                ..SmoothOptions::default()
            },
        )
        .unwrap()
        .unwrap();
        let middle = fractional(cell, result.frames()[2].position(atoms[0]).unwrap());
        assert!((middle[0] - (0.95 + 1.02 + 1.05) / 3.).abs() < 1e-9);
        assert!((middle[1] - 0.2).abs() < 1e-9);
        assert_eq!(result.frames()[2].unit_cell(), Some(cell));
    }
}

#[test]
fn oversized_window_zero_passes_and_invalid_inputs_do_not_mutate_source() {
    let original = structure(&[0., 1., 2.]);
    let atoms = indices(&original);
    assert!(
        smooth_structure(&original, &atoms, SmoothOptions::default())
            .unwrap()
            .is_none()
    );
    assert!(
        smooth_structure(
            &original,
            &atoms,
            SmoothOptions {
                passes: 0,
                window: 3,
                ..SmoothOptions::default()
            }
        )
        .unwrap()
        .is_none()
    );
    for options in [
        SmoothOptions {
            window: 1,
            ..SmoothOptions::default()
        },
        SmoothOptions {
            ends: 4,
            ..SmoothOptions::default()
        },
        SmoothOptions {
            cutoff: f64::NAN,
            ..SmoothOptions::default()
        },
        SmoothOptions {
            first: 20,
            last: 21,
            ..SmoothOptions::default()
        },
        SmoothOptions {
            passes: usize::MAX,
            ..SmoothOptions::default()
        },
    ] {
        assert!(smooth_structure(&original, &atoms, options).is_err());
    }
    assert_xs(&original, &[0., 1., 2.]);
}

#[test]
fn numerical_results_match_51_cases_executed_in_pymol_3_1() {
    let original = structure(&[0., 1., 12., 2., 9., 3., 20.]);
    let atoms = indices(&original);
    let golden = include_str!("../../tests/fixtures/smooth/pymol-3.1-golden.txt");
    for row in golden.lines().filter(|line| !line.starts_with('#')) {
        let fields = row.split_whitespace().collect::<Vec<_>>();
        let options = SmoothOptions {
            passes: fields[0].parse().unwrap(),
            window: fields[1].parse().unwrap(),
            first: fields[2].parse().unwrap(),
            last: fields[3].parse().unwrap(),
            ends: fields[4].parse().unwrap(),
            cutoff: fields[5].parse().unwrap(),
            pbc: false,
        };
        let result = smooth_structure(&original, &atoms[..1], options)
            .unwrap()
            .unwrap();
        let streamed =
            smooth_structure_streaming(&original, &atoms[..1], options, &|| false, &|_, _| {})
                .unwrap()
                .unwrap();
        assert!(streamed.frames().is_empty());
        for state in 0..original.frame_count() {
            assert_eq!(
                *streamed.load_frame(state).unwrap(),
                *result.load_frame(state).unwrap(),
                "{options:?} state={state}"
            );
        }
        let expected = fields[6..]
            .iter()
            .map(|value| value.parse::<f64>().unwrap())
            .collect::<Vec<_>>();
        for (actual, expected) in xs(&result).iter().zip(expected) {
            assert!(
                (actual - expected).abs() < 1e-5,
                "{options:?}: {actual} != {expected}"
            );
        }
    }
}

#[test]
fn bonded_molecule_pbc_matches_16_pymol_cases_including_partial_selection() {
    for (pdb, golden) in [
        (
            include_str!("../../tests/fixtures/smooth/pbc-orthogonal.pdb"),
            include_str!("../../tests/fixtures/smooth/pbc-orthogonal-golden.txt"),
        ),
        (
            include_str!("../../tests/fixtures/smooth/pbc-triclinic.pdb"),
            include_str!("../../tests/fixtures/smooth/pbc-triclinic-golden.txt"),
        ),
    ] {
        let original = import_pdb_text(pdb).unwrap().structures()[0].clone();
        let atoms = indices(&original);
        for row in golden.lines().filter(|line| !line.starts_with('#')) {
            let mut fields = row.split_whitespace();
            let selected = fields.next().unwrap().parse::<usize>().unwrap();
            let ends = fields.next().unwrap().parse::<u8>().unwrap();
            let result = smooth_structure(
                &original,
                &atoms[..selected],
                SmoothOptions {
                    window: 3,
                    ends,
                    ..SmoothOptions::default()
                },
            )
            .unwrap()
            .unwrap();
            let streamed = smooth_structure_streaming(
                &original,
                &atoms[..selected],
                SmoothOptions {
                    window: 3,
                    ends,
                    ..SmoothOptions::default()
                },
                &|| false,
                &|_, _| {},
            )
            .unwrap()
            .unwrap();
            for state in 0..original.frame_count() {
                assert_eq!(
                    *streamed.load_frame(state).unwrap(),
                    *result.load_frame(state).unwrap(),
                    "selected={selected}, ends={ends} state={state}"
                );
            }

            let expected = fields.map(|value| value.parse::<f64>().unwrap());
            let actual = result
                .frames()
                .iter()
                .flat_map(|frame| atoms.iter().flat_map(|&atom| frame.position(atom).unwrap()));
            for (actual, expected) in actual.zip(expected) {
                assert!(
                    (actual - expected).abs() < 2e-5,
                    "selected={selected}, ends={ends}: {actual} != {expected}"
                );
            }
        }
    }
}

#[test]
fn streaming_preserves_missing_coordinates_ranges_properties_and_cancels_before_publish() {
    use std::cell::Cell;
    let original = structure(&[0., 3., 9., 2., 0., 7., 1.]);
    let atoms = indices(&original);
    let mut frames = original.frames().to_vec();
    frames[2] = CoordinateFrame::from_optional_positions(
        original.topology(),
        vec![None, Some([30., 0., 0.])],
        axmol_core::FrameProperties::empty(),
    )
    .unwrap();
    let original = original.with_coordinate_frames(frames).unwrap();
    let options = SmoothOptions {
        window: 4,
        first: 2,
        last: 6,
        passes: 2,
        ends: 1,
        pbc: false,
        ..SmoothOptions::default()
    };
    let expected = smooth_structure(&original, &atoms[..1], options)
        .unwrap()
        .unwrap();
    let actual = smooth_structure_streaming(&original, &atoms[..1], options, &|| false, &|_, _| {})
        .unwrap()
        .unwrap();
    for i in 0..original.frame_count() {
        let actual = actual.load_frame(i).unwrap();
        let expected = expected.load_frame(i).unwrap();
        for &atom in &atoms {
            assert_eq!(actual.position(atom), expected.position(atom));
            assert_eq!(actual.occupancy(atom), expected.occupancy(atom));
            assert_eq!(actual.b_factor(atom), expected.b_factor(atom));
        }
    }
    let cancelled = Cell::new(false);
    let error =
        smooth_structure_streaming(&original, &atoms, options, &|| cancelled.get(), &|_, _| {
            cancelled.set(true);
        })
        .unwrap_err();
    assert!(error.contains("cancelled"));
    assert_eq!(original.load_frame(2).unwrap().position(atoms[0]), None);
    assert!(
        SmoothOptions::default().frame_range(1001, 326_525).is_ok(),
        "large trajectories are no longer rejected by sample count"
    );
}
