use std::fs;
use std::sync::Arc;

use super::*;
use crate::{TrajectoryFormat, import_gro_text};

const GRO: &str = include_str!("../../../tests/fixtures/water-topology.gro");
const MDCRD: &str = include_str!("../../../tests/fixtures/water-trajectory.mdcrd");
const NETCDF: &[u8] = include_bytes!("../../../tests/fixtures/water-trajectory.nc");

#[test]
fn reads_mdtraj_frames_out_of_order_and_keeps_reference_angles_across_attachments() {
    let dir = tempfile::tempdir().unwrap();
    let nc = dir.path().join("water.nc");
    let mdcrd = dir.path().join("water.mdcrd");
    fs::write(&nc, NETCDF).unwrap();
    fs::write(&mdcrd, MDCRD).unwrap();
    let gro = GRO.replace("2.0 2.0 2.0", "2 2 2 0 0 0.5 0 0 0");
    let mut imported = import_gro_text(&gro).unwrap();
    let original_angles = imported.structures()[0].frames()[0]
        .unit_cell()
        .unwrap()
        .angles_degrees();
    assert!(original_angles[2] < 80.0);
    imported.attach_indexed_netcdf(0, &nc).unwrap();
    let first = imported
        .attach_indexed_trajectory(0, &mdcrd, TrajectoryFormat::AmberAscii)
        .unwrap();
    let structure = &imported.structures()[0];
    let source = structure.trajectory_source().unwrap();
    assert_eq!(source.frame_count(), 3);
    assert!(source.steps().is_empty());
    assert!(source.notes().is_empty());
    assert!(structure.frames().is_empty());
    for (index, x, lengths) in [
        (2, 3.2, [30.0; 3]),
        (0, 1.0, [20.0; 3]),
        (1, 2.0, [20.0, 21.0, 22.0]),
    ] {
        let frame = structure.load_frame(index).unwrap();
        assert_components(frame.present_positions().nth(1).unwrap().1, [x, 0.0, 0.0]);
        assert_eq!(frame.time_ps(), None);
        let cell = frame.unit_cell().unwrap();
        assert_components(cell.lengths_angstrom(), lengths);
        assert_components(cell.angles_degrees(), original_angles);
    }
    assert!(Arc::ptr_eq(&first, &structure.load_frame(0).unwrap()));

    let mut imported = import_gro_text(&GRO.replace("2.0 2.0 2.0", "0 0 0")).unwrap();
    let frame = imported
        .attach_indexed_mdcrd(0, &mdcrd, MdcrdBox::Auto)
        .unwrap();
    assert_components(frame.unit_cell().unwrap().angles_degrees(), [90.0; 3]);
    let notes = imported.structures()[0]
        .trajectory_source()
        .unwrap()
        .notes();
    assert_eq!(notes.len(), 1);
    assert!(notes[0].contains("source structure has no cell"));
}

#[test]
fn reads_packed_fields_and_six_value_boxes_with_crlf_or_no_final_newline() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("water.mdcrd");
    let mut lines = MDCRD.lines();
    let title = lines.next().unwrap();
    let rows: Vec<_> = lines.take(4).collect();
    let coordinate_row = format!("1234.567-123.456{}", &rows[0][16..]);
    let triclinic_box = [21.0, 22.0, 23.0, 85.0, 96.0, 73.0]
        .map(|value| format!("{value:8.3}"))
        .concat();
    let coordinates = [title, &coordinate_row, rows[1], rows[2], rows[3]];
    let mut imported = import_gro_text(GRO).unwrap();
    for (box_line, expected_cell) in [
        (
            Some(triclinic_box.as_str()),
            Some(([21.0, 22.0, 23.0], [85.0, 96.0, 73.0])),
        ),
        (None, None),
    ] {
        let text = coordinates
            .into_iter()
            .chain(box_line)
            .collect::<Vec<_>>()
            .join("\r\n");
        fs::write(&path, text).unwrap();
        let frame = imported
            .attach_indexed_mdcrd(0, &path, MdcrdBox::Auto)
            .unwrap();
        assert_components(
            frame.present_positions().next().unwrap().1,
            [1234.567, -123.456, 0.0],
        );
        if let Some((lengths, angles)) = expected_cell {
            let cell = frame.unit_cell().unwrap();
            assert_components(cell.lengths_angstrom(), lengths);
            assert_components(cell.angles_degrees(), angles);
        } else {
            assert!(frame.unit_cell().is_none());
        }
    }
}

#[test]
fn requires_an_explicit_box_layout_for_ambiguous_small_trajectories() {
    let mut gro = GRO.lines();
    let title = gro.next().unwrap();
    gro.next();
    let atom = gro.next().unwrap();
    let mut imported = import_gro_text(&format!("{title}\n1\n{atom}\n2 2 2\n")).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("one.mdcrd");
    fs::write(
        &path,
        "one atom\n   1.000   2.000   3.000\n  11.000  12.000  13.000\n",
    )
    .unwrap();
    let error = imported
        .attach_indexed_mdcrd(0, &path, MdcrdBox::Auto)
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("ambiguous AMBER ASCII box layout"),
        "{error}"
    );
    imported
        .attach_indexed_mdcrd(0, &path, MdcrdBox::None)
        .unwrap();
    let structure = &imported.structures()[0];
    assert_eq!(structure.frame_count(), 2);
    assert_components(
        structure
            .load_frame(1)
            .unwrap()
            .present_positions()
            .next()
            .unwrap()
            .1,
        [11.0, 12.0, 13.0],
    );
    let first = imported
        .attach_indexed_mdcrd(0, &path, MdcrdBox::Lengths)
        .unwrap();
    assert_eq!(imported.structures()[0].frame_count(), 1);
    assert_components(
        first.unit_cell().unwrap().lengths_angstrom(),
        [11.0, 12.0, 13.0],
    );

    let incompatible = dir.path().join("twelve.mdcrd");
    fs::write(&incompatible, MDCRD).unwrap();
    let error = imported
        .attach_indexed_mdcrd(0, &incompatible, MdcrdBox::Auto)
        .unwrap_err();
    assert!(
        error.to_string().contains("coordinate rows for 1 atom"),
        "{error}"
    );
    assert!(Arc::ptr_eq(
        &first,
        &imported.structures()[0].load_frame(0).unwrap()
    ));
}

#[test]
fn rejects_truncation_and_bad_cells_and_reports_late_coordinate_errors_by_frame() {
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("water.mdcrd");
    let damaged = dir.path().join("damaged.mdcrd");
    fs::write(&original, MDCRD).unwrap();
    let mut imported = import_gro_text(GRO).unwrap();
    let first = imported
        .attach_indexed_mdcrd(0, &original, MdcrdBox::Auto)
        .unwrap();
    let mut lines: Vec<_> = MDCRD.lines().collect();
    lines.pop();
    fs::write(&damaged, lines.join("\n")).unwrap();
    let error = imported
        .attach_indexed_mdcrd(0, &damaged, MdcrdBox::Auto)
        .unwrap_err();
    assert!(
        error.to_string().contains("truncated final frame"),
        "{error}"
    );

    let mut lines: Vec<_> = MDCRD.lines().collect();
    lines[5] = "   0.000  20.000  20.000";
    fs::write(&damaged, lines.join("\n")).unwrap();
    let error = imported
        .attach_indexed_mdcrd(0, &damaged, MdcrdBox::Auto)
        .unwrap_err();
    assert!(
        error.to_string().contains("invalid AMBER ASCII cell"),
        "{error}"
    );
    assert!(Arc::ptr_eq(
        &first,
        &imported.structures()[0].load_frame(0).unwrap()
    ));

    let mut lines: Vec<_> = MDCRD.lines().map(str::to_owned).collect();
    lines[6].replace_range(..8, "********");
    fs::write(&damaged, lines.join("\n")).unwrap();
    imported
        .attach_indexed_mdcrd(0, &damaged, MdcrdBox::Auto)
        .unwrap();
    let structure = &imported.structures()[0];
    let error = structure.load_frame(1).unwrap_err().to_string();
    assert!(error.contains("frame 2"), "{error}");
    assert!(error.contains("invalid AMBER ASCII coordinate"), "{error}");
    assert!(structure.load_frame(2).is_ok());
}

fn assert_components(actual: [f64; 3], expected: [f64; 3]) {
    for (actual_value, expected_value) in actual.into_iter().zip(expected) {
        assert!(
            (actual_value - expected_value).abs() < 1e-10,
            "{actual:?} != {expected:?}"
        );
    }
}
