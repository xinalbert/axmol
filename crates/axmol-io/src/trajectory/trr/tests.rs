use std::fs;
use std::sync::Arc;

use crate::{TrajectoryFormat, import_gro_text};

use super::TRR_MAGIC;

const GRO: &str = include_str!("../../../tests/fixtures/water-topology.gro");
const TRR: &[u8] = include_bytes!("../../../tests/fixtures/water-trajectory.trr");
const ATOMS: i32 = 12;

#[test]
fn reads_mdtraj_fixture_in_nonsequential_order() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("water.trr");
    fs::write(&path, TRR).unwrap();
    let mut imported = import_gro_text(GRO).unwrap();
    let first = imported.attach_indexed_trr(0, &path).unwrap();
    let record = &imported.structures()[0];
    let source = record.trajectory_source().unwrap();
    assert_eq!(source.format(), TrajectoryFormat::Trr);
    assert!(source.path().is_absolute());
    assert_eq!(source.steps(), [10, 20, 30]);
    assert!(source.notes().is_empty());
    assert!(record.xtc_source().is_none());
    assert_eq!(record.frame_count(), 3);
    assert_eq!(
        first
            .unit_cell()
            .unwrap()
            .lengths_angstrom()
            .map(f64::to_bits),
        [20.0_f64.to_bits(); 3]
    );
    let last = record.load_frame(2).unwrap();
    assert_eq!(last.time_ps(), Some(5.0));
    assert!(last.unit_cell().is_none());
    let second = record.load_frame(1).unwrap();
    assert_eq!(second.time_ps(), Some(2.5));
    assert!((second.present_positions().nth(1).unwrap().1[0] - 2.0).abs() < 1e-6);
    let cell = second.unit_cell().unwrap();
    let lengths = cell.lengths_angstrom();
    assert!((lengths[1] - 5.0_f64.hypot(20.0)).abs() < 1e-12);
    assert!(Arc::ptr_eq(&first, &record.load_frame(0).unwrap()));
}

// Encode independent TRR blocks so tests can mix file precision and omit coordinates.
fn frame(width: i32, step: i32, time: f64, positions: Option<f64>) -> Vec<u8> {
    let vectors = 3 * ATOMS;
    let has_positions = i32::from(positions.is_some());
    let sizes = [
        0,
        0,
        0,
        9 * width,
        9 * width,
        0,
        0,
        has_positions * vectors * width,
        vectors * width,
        vectors * width,
    ];
    let mut bytes = Vec::new();
    for word in [TRR_MAGIC, 13, 12] {
        bytes.extend(word.to_be_bytes());
    }
    bytes.extend(b"GMX_trn_file");
    for word in sizes.into_iter().chain([ATOMS, step, 0]) {
        bytes.extend(word.to_be_bytes());
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "write the selected wire precision"
    )]
    let mut write = |value: f64| {
        if width == 4 {
            bytes.extend((value as f32).to_be_bytes());
        } else {
            bytes.extend(value.to_be_bytes());
        }
    };
    write(time);
    write(0.75);
    for _ in 0..18 {
        write(-123.0);
    }
    if let Some(x) = positions {
        for _ in 0..ATOMS {
            for value in [x, 0.0, 0.0] {
                write(value);
            }
        }
    }
    for _ in 0..2 * vectors {
        write(-456.0);
    }
    bytes
}

#[test]
fn decodes_per_frame_precision_and_skips_coordinate_free_frames() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mixed.trr");
    let time = 1.0 + f64::EPSILON;
    let x = 0.125 + f64::EPSILON;
    let mut bytes = frame(4, -3, 0.0, None);
    bytes.extend(frame(8, 2, time, Some(x)));
    bytes.extend(frame(4, 4, 2.0, Some(0.25)));
    bytes.extend(frame(8, 6, 3.0, Some(f64::NAN)));
    fs::write(&path, bytes).unwrap();
    let mut imported = import_gro_text(GRO).unwrap();
    let first = imported.attach_indexed_trr(0, &path).unwrap();
    assert_eq!(first.time_ps(), Some(time));
    assert_eq!(
        first
            .present_positions()
            .next()
            .unwrap()
            .1
            .map(f64::to_bits),
        [x * 10.0, 0.0, 0.0].map(f64::to_bits)
    );
    assert!(first.unit_cell().is_none());
    let record = &imported.structures()[0];
    let source = record.trajectory_source().unwrap();
    assert_eq!(source.steps(), [2, 4, 6]);
    assert_eq!(
        source.notes(),
        [
            "TRR skipped 1 frame(s) without coordinates",
            "TRR omitted virial, pressure, velocities, forces",
        ]
    );
    assert_eq!(record.load_frame(1).unwrap().time_ps(), Some(2.0));
    let error = record.load_frame(2).unwrap_err().to_string();
    assert!(error.contains("frame 4"), "{error}");
}

#[test]
fn failed_attachment_preserves_the_previous_source() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("valid.trr");
    let invalid = dir.path().join("invalid.trr");
    fs::write(&path, TRR).unwrap();
    let mut imported = import_gro_text(GRO).unwrap();
    let first = imported.attach_indexed_trr(0, &path).unwrap();
    for (at, value, message) in [
        (0, 1995_i32, "unsupported TRR magic"),
        (4, 12, "unsupported TRR version length"),
        (12, 0, "unsupported TRR version string"),
        (24, 8, "unsupported legacy blocks"),
        (60, -4, "negative TRR block size"),
        (60, 44, "inconsistent TRR forces block size"),
        (64, ATOMS - 1, "topology has 12"),
    ] {
        let mut bytes = frame(4, 1, 0.0, Some(0.0));
        bytes[at..at + 4].copy_from_slice(&value.to_be_bytes());
        fs::write(&invalid, bytes).unwrap();
        let error = imported
            .attach_indexed_trr(0, &invalid)
            .unwrap_err()
            .to_string();
        assert!(error.contains(message), "{error}");
    }
    for (bytes, message) in [
        (
            &TRR[..TRR.len() - 1],
            "frame 3: truncated TRR frame payload",
        ),
        (&frame(8, 1, 0.0, None), "TRR contains no coordinate frames"),
        (
            &frame(8, 1, f64::NAN, Some(0.0)),
            "expected finite TRR frame time",
        ),
    ] {
        fs::write(&invalid, bytes).unwrap();
        let error = imported
            .attach_indexed_trr(0, &invalid)
            .unwrap_err()
            .to_string();
        assert!(error.contains(message), "{error}");
    }
    let record = &imported.structures()[0];
    assert!(Arc::ptr_eq(&first, &record.load_frame(0).unwrap()));
    assert_eq!(record.trajectory_source().unwrap().path(), path);
}
