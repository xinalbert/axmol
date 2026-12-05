use std::fs;
use std::sync::Arc;

use super::*;
use crate::import_gro_text;
use crate::trajectory::TrajectoryFormat;

const GRO: &str = include_str!("../../../tests/fixtures/water-topology.gro");
const CDF1: &[u8] = include_bytes!("../../../tests/fixtures/water-trajectory-cdf1.nc");
const CDF2: &[u8] = include_bytes!("../../../tests/fixtures/water-trajectory.nc");

#[test]
fn reads_classic_files_in_nonsequential_order_with_optional_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("water.nc");
    for (data, with_metadata) in [(CDF1, false), (CDF2, true)] {
        fs::write(&path, data).unwrap();
        let mut imported = import_gro_text(GRO).unwrap();
        let first = imported.attach_indexed_netcdf(0, &path).unwrap();
        let structure = &imported.structures()[0];
        let source = structure.trajectory_source().unwrap();
        assert_eq!(source.format(), TrajectoryFormat::AmberNetcdf);
        assert_eq!(source.frame_count(), 3);
        assert_eq!(structure.frame_count(), 3);
        assert!(source.steps().is_empty());
        assert!(structure.frames().is_empty());
        for (index, x, time) in [(2, 3.2, 5.0), (0, 1.0, 0.0), (1, 2.0, 2.5)] {
            let frame = structure.load_frame(index).unwrap();
            let (_, actual) = frame.present_positions().nth(1).unwrap();
            assert!((actual[0] - x).abs() < 1e-6);
            assert_eq!(actual[1..], [0.0, 0.0]);
            assert_eq!(frame.time_ps(), with_metadata.then_some(time));
            assert_eq!(frame.unit_cell().is_some(), with_metadata);
        }
        assert!(Arc::ptr_eq(&first, &structure.load_frame(0).unwrap()));
        if with_metadata {
            let frame = structure.load_frame(1).unwrap();
            let cell = frame.unit_cell().unwrap();
            assert!((cell.lengths_angstrom()[1] - 425.0_f64.sqrt()).abs() < 1e-9);
            assert!((cell.angles_degrees()[2] - 20.0_f64.atan2(5.0).to_degrees()).abs() < 1e-9);
            assert!(source.notes().is_empty());
        } else {
            assert_eq!(source.notes(), ["AMBER NetCDF omitted velocities"]);
        }
    }
}

#[test]
fn rejects_incompatible_headers_and_keeps_the_previous_attachment() {
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("water.nc");
    let damaged = dir.path().join("damaged.nc");
    fs::write(&original, CDF2).unwrap();
    let mut imported = import_gro_text(GRO).unwrap();
    let first = imported.attach_indexed_netcdf(0, &original).unwrap();

    let mut bad_atom_count = CDF2.to_vec();
    let atoms = locate(CDF2, b"atom");
    bad_atom_count[atoms + 4..atoms + 8].copy_from_slice(&13_u32.to_be_bytes());
    let mut bad_coordinates = CDF2.to_vec();
    let coordinates = locate(CDF2, b"coordinates\0");
    let dimensions = coordinates + 12 + 4;
    bad_coordinates[dimensions + 4..dimensions + 12].rotate_left(4);

    let mut bad_offset = CDF2.to_vec();
    let header = Classic::read(&mut &CDF2[..], CDF2.len() as u64, 3).unwrap();
    let offset = header.variables["coordinates"].begin.to_be_bytes();
    let offset_position = locate(&CDF2[dimensions..], &offset) + dimensions;
    bad_offset[offset_position + 7] |= 1;

    for (bytes, message) in [
        (replace(CDF2, b"CDF\x02", b"CDF\x05"), "CDF-1 or CDF-2"),
        (replace(CDF2, b"AMBER", b"OTHER"), "convention 1.0"),
        (replace(CDF2, b"1.0\0", b"2.0\0"), "convention 1.0"),
        (replace(CDF2, b"picosecond", b"nanosecond"), "time units"),
        (
            replace(CDF2, b"cell_angles", b"cell_ignore"),
            "both cell_lengths and cell_angles",
        ),
        (bad_atom_count, "dimension atom of length 12"),
        (bad_coordinates, "dimensions for coordinates"),
        (bad_offset, "invalid NetCDF size or offset for coordinates"),
        (CDF2[..CDF2.len() - 1].to_vec(), "truncated NetCDF records"),
    ] {
        fs::write(&damaged, bytes).unwrap();
        let error = imported.attach_indexed_netcdf(0, &damaged).unwrap_err();
        assert!(error.to_string().contains(message), "{error}");
        assert!(Arc::ptr_eq(
            &first,
            &imported.structures()[0].load_frame(0).unwrap()
        ));
    }
}

#[test]
fn reports_a_missing_value_on_access_and_checks_the_file_stamp_on_cache_hits() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("water.nc");
    let classic = Classic::read(&mut &CDF2[..], CDF2.len() as u64, 3).unwrap();
    let records = classic.records(CDF2.len() as u64).unwrap();
    let second = usize::try_from(classic.variables["coordinates"].begin + records.stride).unwrap();
    let mut bytes = CDF2.to_vec();
    bytes[second..second + 4].copy_from_slice(&0x7cf0_0000_u32.to_be_bytes());
    fs::write(&path, bytes).unwrap();
    let mut imported = import_gro_text(GRO).unwrap();
    imported.attach_indexed_netcdf(0, &path).unwrap();
    let structure = &imported.structures()[0];
    let error = structure.load_frame(1).unwrap_err().to_string();
    assert!(
        error.contains("frame 2: missing or non-finite AMBER NetCDF coordinates"),
        "{error}"
    );
    assert_eq!(structure.load_frame(2).unwrap().time_ps(), Some(5.0));
    fs::write(&path, [0; 4]).unwrap();
    let error = structure.load_frame(0).unwrap_err().to_string();
    assert!(error.contains("changed since indexing"), "{error}");
}

fn locate(data: &[u8], value: &[u8]) -> usize {
    data.windows(value.len())
        .position(|bytes| bytes == value)
        .unwrap()
}

fn replace(data: &[u8], old: &[u8], new: &[u8]) -> Vec<u8> {
    let index = locate(data, old);
    let mut bytes = data.to_vec();
    bytes[index..index + old.len()].copy_from_slice(new);
    bytes
}
