use std::fs::{self, File};
use std::sync::Arc;

use crate::trajectory::{TrajectoryFormat, decoded_frame_bytes, indexed::IndexedTrajectory};
use crate::{ImportedStructure, import_gro_text};

const GRO: &str = include_str!("../../../tests/fixtures/water-topology.gro");
const DCD: &[u8] = include_bytes!("../../../tests/fixtures/water-trajectory.dcd");

fn assert_position(record: &ImportedStructure, frame: usize, atom: usize, expected: [f64; 3]) {
    let frame = record.load_frame(frame).unwrap();
    let (_, position) = frame.present_positions().nth(atom).unwrap();
    for (actual, expected) in position.into_iter().zip(expected) {
        assert!((actual - expected).abs() < 1e-6, "{actual} != {expected}");
    }
}

#[test]
fn reads_mdtraj_fixture_in_nonsequential_order() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("water.dcd");
    fs::write(&path, DCD).unwrap();
    let mut imported = import_gro_text(GRO).unwrap();
    let first = imported.attach_indexed_dcd(0, &path).unwrap();
    let record = &imported.structures()[0];
    let source = record.trajectory_source().unwrap();
    assert_eq!(source.format(), TrajectoryFormat::Dcd);
    assert_eq!(source.steps(), [0, 1, 2]);
    assert_eq!(record.frame_count(), 3);
    assert_position(record, 2, 1, [3.2, 0.0, 0.0]);
    assert_position(record, 1, 1, [2.0, 0.0, 0.0]);
    let second = record.load_frame(1).unwrap();
    assert!(second.time_ps().is_none());
    let cell = second.unit_cell().unwrap();
    assert!((cell.lengths_angstrom()[1] - 425.0_f64.sqrt()).abs() < 1e-5);
    assert!((cell.angles_degrees()[2] - 20.0_f64.atan2(5.0).to_degrees()).abs() < 1e-5);
    assert!(Arc::ptr_eq(&first, &record.load_frame(0).unwrap()));
}

fn be_record(file: &mut Vec<u8>, payload: &[u8]) {
    let marker = i32::try_from(payload.len()).unwrap().to_be_bytes();
    file.extend(marker);
    file.extend(payload);
    file.extend(marker);
}

fn be_header(version: i32, with_cell: bool, free: &[i32]) -> Vec<u8> {
    let mut control = [0_i32; 20];
    control[0] = 4; // The fixture deliberately has fewer complete frames.
    control[1] = -5;
    control[2] = 4;
    control[8] = if free.is_empty() {
        0
    } else {
        12 - i32::try_from(free.len()).unwrap()
    };
    control[10] = i32::from(with_cell);
    control[19] = version;
    let mut header = b"CORD".to_vec();
    header.extend(control.into_iter().flat_map(i32::to_be_bytes));
    let mut file = Vec::new();
    be_record(&mut file, &header);
    be_record(&mut file, &0_i32.to_be_bytes());
    be_record(&mut file, &12_i32.to_be_bytes());
    if !free.is_empty() {
        let indices: Vec<_> = free.iter().flat_map(|index| index.to_be_bytes()).collect();
        be_record(&mut file, &indices);
    }
    file
}

fn be_frame(file: &mut Vec<u8>, cell: Option<[f64; 6]>, x: &[f32]) {
    if let Some(cell) = cell {
        let bytes: Vec<_> = cell.into_iter().flat_map(f64::to_be_bytes).collect();
        be_record(file, &bytes);
    }
    for values in [x, &vec![2.0; x.len()], &vec![3.0; x.len()]] {
        let bytes: Vec<_> = values
            .iter()
            .flat_map(|value| value.to_be_bytes())
            .collect();
        be_record(file, &bytes);
    }
}

#[test]
fn reconstructs_big_endian_fixed_atoms_and_keeps_the_seed_within_cache_budget() {
    let mut bytes = be_header(24, true, &[9, 2]);
    be_frame(
        &mut bytes,
        Some([20.0, 80.0, 21.0, 90.0, 100.0, 22.0]),
        &[1.0; 12],
    );
    be_frame(&mut bytes, Some([0.0; 6]), &[7.0, 8.0]);
    be_frame(
        &mut bytes,
        Some([25.0, 0.5, 26.0, 0.0, 0.0, 27.0]),
        &[9.0, 10.0],
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fixed.dcd");
    fs::write(&path, bytes).unwrap();
    let imported = import_gro_text(GRO).unwrap();
    let topology = imported.structures()[0].topology();
    let build = |frames| {
        IndexedTrajectory::build(
            File::open(&path).unwrap(),
            topology,
            decoded_frame_bytes(12).unwrap() * frames,
            TrajectoryFormat::Dcd,
            crate::trajectory::MdcrdBox::Auto,
            None,
        )
    };
    assert!(build(1).unwrap_err().1.to_string().contains("seed"));
    let (index, steps, notes) = build(2).unwrap();
    assert_eq!(steps, [-5, -1, 3]);
    assert_eq!(notes[0], "DCD header reports 4 frames; indexed 3");

    let first = index.load(0, topology).unwrap();
    let second = index.load(1, topology).unwrap();
    let last = index.load(2, topology).unwrap();
    assert_eq!(
        first
            .unit_cell()
            .unwrap()
            .angles_degrees()
            .map(f64::to_bits),
        [100.0_f64, 90.0, 80.0].map(f64::to_bits),
    );
    assert!(second.unit_cell().is_none());
    assert!((last.unit_cell().unwrap().angles_degrees()[2] - 60.0).abs() < 1e-12);
    let x: Vec<_> = last
        .present_positions()
        .map(|(_, position)| position[0].to_bits())
        .collect();
    assert_eq!(
        x,
        [
            1.0_f64, 10.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 9.0, 1.0, 1.0, 1.0
        ]
        .map(f64::to_bits)
    );
    assert!(Arc::ptr_eq(&first, &index.load(0, topology).unwrap()));
    assert!(!Arc::ptr_eq(&second, &index.load(1, topology).unwrap()));
}

#[test]
fn accepts_xplor_without_a_cell_and_checks_coordinates_when_accessed() {
    let mut bytes = be_header(0, true, &[]); // Word 10 belongs to the X-PLOR time step.
    be_frame(&mut bytes, None, &[1.0; 12]);
    be_frame(&mut bytes, None, &[f32::NAN; 12]);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("xplor.dcd");
    fs::write(&path, bytes).unwrap();
    let mut imported = import_gro_text(GRO).unwrap();
    let first = imported.attach_indexed_dcd(0, &path).unwrap();
    assert!(first.unit_cell().is_none());
    let error = imported.structures()[0]
        .load_frame(1)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("frame 2") && error.contains("not finite"),
        "{error}"
    );
}

#[test]
fn rejects_bad_layouts_and_preserves_attachment() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("water.dcd");
    fs::write(&path, DCD).unwrap();
    let mut imported = import_gro_text(GRO).unwrap();
    let first = imported.attach_indexed_dcd(0, &path).unwrap();
    let mut bad_marker = DCD.to_vec();
    *bad_marker.last_mut().unwrap() = 1;
    let mut fourth_dimension = DCD.to_vec();
    fourth_dimension[8 + 11 * 4] = 1;
    let mut steps_overflow = DCD.to_vec();
    steps_overflow[12..16].copy_from_slice(&i32::MAX.to_le_bytes());
    for (bytes, expected) in [
        (bad_marker, "Z record marker"),
        (DCD[..DCD.len() - 1].to_vec(), "truncated DCD frame"),
        (fourth_dimension, "unsupported DCD fourth coordinate"),
        (steps_overflow, "DCD step exceeds"),
        (be_header(24, false, &[2, 2]), "duplicate DCD free atom"),
        (
            be_header(24, false, &[0, 2]),
            "DCD free atom index 0 out of range",
        ),
    ] {
        let bad = dir.path().join("bad.dcd");
        fs::write(&bad, bytes).unwrap();
        let error = imported
            .attach_indexed_dcd(0, &bad)
            .unwrap_err()
            .to_string();
        assert!(error.contains(expected), "{error}");
        assert!(Arc::ptr_eq(
            &first,
            &imported.structures()[0].load_frame(0).unwrap()
        ));
    }
}
