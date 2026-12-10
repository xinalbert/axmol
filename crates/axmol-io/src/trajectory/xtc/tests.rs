use std::fs;

use super::*;
use crate::{import_gro_text, import_pdb_text};

const GRO: &str = include_str!("../../../tests/fixtures/water-topology.gro");
// Produced by MDTraj 1.11.1.post1's XTCTrajectoryFile writer.
const PACKED: &[u8] = include_bytes!("../../../tests/fixtures/water-trajectory.xtc");

fn close(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-5, "{actual} != {expected}");
}

#[test]
fn reads_mdtraj_packed_coordinates_in_source_order() {
    let mut imported = import_gro_text(GRO).unwrap();
    let reference = imported.structures()[0].frames()[0].clone();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("packed trajectory.xtc");
    fs::write(&path, PACKED).unwrap();
    assert_eq!(imported.attach_xtc(0, &path).unwrap(), 3);
    let structure = &imported.structures()[0];
    assert!(reference.is_compatible_with(structure.topology()));
    assert_eq!(structure.xtc_source().unwrap().path(), path);
    assert_eq!(structure.xtc_source().unwrap().steps(), [10, 20, 30]);
    assert_eq!(structure.provenance().model_numbers(), [None; 3]);
    for (frame_index, (frame, time)) in structure.frames().iter().zip([0.0, 2.5, 5.0]).enumerate() {
        close(frame.time_ps().unwrap(), time);
        for (atom, (index, original)) in reference.present_positions().enumerate() {
            let mut expected = original;
            if (frame_index, atom) == (1, 1) {
                expected[0] = 2.0;
            }
            if (frame_index, atom) == (2, 11) {
                expected[0] = 250_000.0;
            }
            for (actual, expected) in frame.position(index).unwrap().into_iter().zip(expected) {
                close(actual, expected);
            }
        }
    }
    let [first, second, third] = structure.frames() else {
        panic!("expected three frames")
    };
    for length in first.unit_cell().unwrap().lengths_angstrom() {
        close(length, 20.0);
    }
    let cell = second.unit_cell().unwrap();
    let b = 406.25_f64.sqrt();
    let c = 489.0_f64.sqrt();
    for (actual, expected) in cell.lengths_angstrom().into_iter().zip([25.0, b, c]) {
        close(actual, expected);
    }
    let [a, b_angle, gamma] = cell.angles_degrees();
    close(a, (-37.5 / (b * c)).acos().to_degrees());
    close(b_angle, (1.0 / c).acos().to_degrees());
    close(gamma, (2.5 / b).acos().to_degrees());
    assert!(third.unit_cell().is_none());
}

#[test]
fn attaches_uncompressed_frames_to_pdb_in_row_order() {
    let pdb = concat!(
        "ATOM      9  CA  GLY A   1       0.000   0.000   0.000  1.00 10.00           C  \n",
        "ATOM      2  N   GLY A   1       1.000   0.000   0.000  1.00 10.00           N  \n",
        "TER\nEND\n",
    );
    let mut imported = import_pdb_text(pdb).unwrap();
    let mut bytes = Vec::new();
    for (step, time, x) in [(-1_i32, 0.5_f32, -0.25_f32), (4, 1.0, 0.0)] {
        for value in [1995_i32, 2, step] {
            bytes.extend(value.to_be_bytes());
        }
        bytes.extend(time.to_be_bytes());
        bytes.extend([0; 36]);
        bytes.extend(2_i32.to_be_bytes());
        for value in [x, 1.25, 0.5, 1.0, 0.0, 0.0] {
            bytes.extend(value.to_be_bytes());
        }
    }
    let before = &imported.structures()[0];
    let keys = before
        .topology()
        .atoms()
        .iter()
        .map(axmol_core::Atom::key)
        .collect::<Vec<_>>();
    let terminations = before.chain_terminations(0).to_vec();
    assert_eq!(terminations.len(), 1);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("raw.xtc");
    fs::write(&path, bytes).unwrap();
    assert_eq!(imported.attach_xtc(0, &path).unwrap(), 2);
    let structure = &imported.structures()[0];
    let atom_order = structure
        .topology()
        .atoms()
        .iter()
        .map(|atom| (atom.key(), atom.source_ids().serial))
        .collect::<Vec<_>>();
    assert_eq!(atom_order, [(keys[0], Some(9)), (keys[1], Some(2))]);
    assert_eq!(structure.chain_terminations(1), terminations);
    assert_eq!(structure.xtc_source().unwrap().steps(), [-1, 4]);
    assert_eq!(structure.frames()[0].time_ps(), Some(0.5));
    let positions: Vec<_> = structure.frames()[0]
        .present_positions()
        .map(|(_, position)| position)
        .collect();
    assert_eq!(positions.len(), 2);
    for (actual, expected) in positions
        .into_iter()
        .zip([[-2.5, 12.5, 5.0], [10.0, 0.0, 0.0]])
    {
        for (actual, expected) in actual.into_iter().zip(expected) {
            close(actual, expected);
        }
    }
    close(
        structure.frames()[1].present_positions().next().unwrap().1[0],
        0.0,
    );

    imported.attach_indexed_xtc(0, &path).unwrap();
    let structure = &imported.structures()[0];
    let selected = dir.path().join("second.pdb");
    assert_eq!(
        crate::export_structure_file(structure, 1, None, &selected).unwrap(),
        2
    );
    let exported = crate::import_file(&selected).unwrap();
    let second = &exported.structures()[0].frames()[0];
    close(second.present_positions().next().unwrap().1[0], 0.0);
    let ensemble = dir.path().join("all.cif");
    crate::export_structure_frames(structure, crate::ExportFrames::All, None, &ensemble).unwrap();
    let exported = crate::import_file(&ensemble).unwrap();
    let frames = exported.structures()[0].frames();
    assert_eq!(frames.len(), 2);
    close(frames[0].present_positions().next().unwrap().1[0], -2.5);
    close(frames[1].present_positions().next().unwrap().1[0], 0.0);
}

#[test]
fn enforces_budget_and_rejects_bad_frames_without_replacing_coordinates() {
    let mut imported = import_gro_text(GRO).unwrap();
    let topology = imported.structures()[0].topology();
    let one_frame_budget = 12 * size_of::<PositionAngstrom>()
        + size_of::<u64>()
        + size_of::<CoordinateFrame>()
        + size_of::<i32>()
        + size_of::<Option<i32>>();
    let (frame, error) = decode(PACKED, topology, one_frame_budget).unwrap_err();
    assert_eq!(frame, Some(2));
    assert!(error.to_string().contains("exceeds"));

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("content.xtc");
    fs::write(&path, PACKED).unwrap();
    imported.attach_xtc(0, &path).unwrap();
    for (offset, value, message) in [
        (0, 2023_i32, "unsupported XTC magic"),
        (4, 3, "topology has 12"),
        (16, f32::NAN.to_bits().cast_signed(), "finite box"),
        (52, 3, "disagrees with header"),
        (56, 0, "positive finite"),
        (84, 0, "invalid XTC delta index"),
        (88, i32::MAX, "oversized packed XTC frame"),
    ] {
        let mut malformed = PACKED.to_vec();
        malformed[offset..offset + 4].copy_from_slice(&value.to_be_bytes());
        fs::write(&path, malformed).unwrap();
        let error = imported.attach_xtc(0, &path).unwrap_err().to_string();
        assert!(
            error.contains("frame 1") && error.contains(message),
            "{error}"
        );
    }
    fs::write(&path, &PACKED[..PACKED.len() - 1]).unwrap();
    let error = imported.attach_xtc(0, &path).unwrap_err().to_string();
    assert!(error.contains("frame 3"), "{error}");
    let retained = &imported.structures()[0];
    assert_eq!(retained.frames().len(), 3);
    assert_eq!(retained.frames()[2].time_ps(), Some(5.0));
    assert_eq!(retained.xtc_source().unwrap().steps(), [10, 20, 30]);
}
