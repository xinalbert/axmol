use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;

use super::*;
use crate::import_gro_text;
use crate::trajectory::xtc::{HEADER_BYTES, PACKED_HEADER_BYTES, XTC_DECODED_BYTE_LIMIT};

const GRO: &str = include_str!("../../../tests/fixtures/water-topology.gro");
const XTC: &[u8] = include_bytes!("../../../tests/fixtures/water-trajectory.xtc");

#[test]
fn indexes_variable_frames_and_evicts_the_least_recently_used_frame() {
    let imported = import_gro_text(GRO).unwrap();
    let topology = imported.structures()[0].topology();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("source.xtc");
    fs::write(&path, XTC).unwrap();
    let frame_bytes = decoded_frame_bytes(topology.atom_count()).unwrap();
    let (index, steps, _) = IndexedTrajectory::build(
        File::open(&path).unwrap(),
        topology,
        frame_bytes * 2,
        TrajectoryFormat::Xtc,
        crate::trajectory::MdcrdBox::Auto,
        None,
    )
    .unwrap();
    assert_eq!(steps, [10, 20, 30]);
    let last = index.load(2, topology).unwrap();
    assert_eq!(last.time_ps(), Some(5.0));
    let first = index.load(0, topology).unwrap();
    assert_eq!(first.time_ps(), Some(0.0));
    assert!(Arc::ptr_eq(&last, &index.load(2, topology).unwrap()));
    let next = index.load(1, topology).unwrap();
    assert_eq!(next.time_ps(), Some(2.5));
    assert!(Arc::ptr_eq(&last, &index.load(2, topology).unwrap()));
    assert!(!Arc::ptr_eq(&first, &index.load(0, topology).unwrap()));
    assert_eq!(index.file.lock().unwrap().frames.len(), 2);
}

#[test]
fn shared_reader_requires_the_original_topology_identity() {
    let mut imported = import_gro_text(GRO).unwrap();
    let unrelated = import_gro_text(GRO).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("source.xtc");
    fs::write(&path, XTC).unwrap();
    let first = imported.attach_indexed_xtc(0, &path).unwrap();
    let structure = &imported.structures()[0];
    let reader = structure.xtc_source().unwrap().clone();
    let compatible = structure.topology().clone();
    drop(imported);
    let retained = reader.load_indexed_frame(0, &compatible).unwrap().unwrap();
    assert!(Arc::ptr_eq(&first, &retained));
    let error = reader
        .load_indexed_frame(0, unrelated.structures()[0].topology())
        .unwrap()
        .unwrap_err();
    assert!(error.to_string().contains("topology differs"));
}

#[test]
fn attaches_a_trajectory_larger_than_the_eager_budget() {
    const ATOMS: usize = 4_096;
    let mut gro = format!("Indexed trajectory\n{ATOMS}\n");
    for i in 1..=ATOMS {
        writeln!(gro, "{i:5}SOL     OW{i:5}   0.000   0.000   0.000").unwrap();
    }
    gro.push_str("0.0 0.0 0.0\n");
    let mut imported = import_gro_text(&gro).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("large.xtc");
    let mut output = File::create(&path).unwrap();
    let frame_count = XTC_DECODED_BYTE_LIMIT / decoded_frame_bytes(ATOMS).unwrap() + 1;
    // Each absolute triplet has radix one. Its encoded value and the run flag are zero.
    let packed = [0; ATOMS / 4];
    for step in 0..i32::try_from(frame_count).unwrap() {
        let atoms = i32::try_from(ATOMS).unwrap();
        for value in [1995, atoms, step, 0] {
            output.write_all(&value.to_be_bytes()).unwrap();
        }
        output.write_all(&[0; 36]).unwrap();
        for value in [
            atoms,
            1000.0_f32.to_bits().cast_signed(),
            step,
            0,
            0,
            step,
            0,
            0,
            9,
            1024,
        ] {
            output.write_all(&value.to_be_bytes()).unwrap();
        }
        output.write_all(&packed).unwrap();
    }
    drop(output);
    imported.attach_indexed_xtc(0, &path).unwrap();
    let structure = &imported.structures()[0];
    assert!(structure.frames().is_empty());
    assert_eq!(structure.frame_count(), frame_count);
    for i in [frame_count - 1, frame_count / 2, 0, frame_count - 1] {
        let frame = structure.load_frame(i).unwrap();
        let x = frame.present_positions().last().unwrap().1[0];
        let expected = f64::from(i32::try_from(i).unwrap()) / 100.0;
        assert!((x - expected).abs() < 1e-12);
    }
}

#[test]
fn reports_corruption_on_access_and_rejects_a_truncated_replacement() {
    let mut imported = import_gro_text(GRO).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("original.xtc");
    let damaged = dir.path().join("damaged.xtc");
    fs::write(&path, XTC).unwrap();
    let structure = &imported.structures()[0];
    let (index, _, _) = IndexedTrajectory::build(
        File::open(&path).unwrap(),
        structure.topology(),
        XTC_DECODED_BYTE_LIMIT,
        TrajectoryFormat::Xtc,
        crate::trajectory::MdcrdBox::Auto,
        None,
    )
    .unwrap();
    let mut bytes = XTC.to_vec();
    let payload =
        usize::try_from(index.offsets.get(1).unwrap().0 + HEADER_BYTES + PACKED_HEADER_BYTES)
            .unwrap();
    let end = usize::try_from(index.offsets.get(2).unwrap().0).unwrap();
    bytes[payload..end].fill(0xff);
    fs::write(&damaged, &bytes).unwrap();
    let first = imported.attach_indexed_xtc(0, &damaged).unwrap();
    let structure = &imported.structures()[0];
    assert!(
        structure
            .load_frame(1)
            .unwrap_err()
            .to_string()
            .contains("frame 2")
    );
    assert_eq!(structure.load_frame(2).unwrap().time_ps(), Some(5.0));

    let truncated = dir.path().join("truncated.xtc");
    fs::write(&truncated, &XTC[..XTC.len() - 1]).unwrap();
    let error = imported.attach_indexed_xtc(0, &truncated).unwrap_err();
    assert!(error.to_string().contains("frame 3"));
    let structure = &imported.structures()[0];
    assert!(Arc::ptr_eq(&first, &structure.load_frame(0).unwrap()));
    fs::write(damaged, [0; 4]).unwrap();
    assert!(
        structure
            .load_frame(0)
            .unwrap_err()
            .to_string()
            .contains("changed since indexing")
    );
}
