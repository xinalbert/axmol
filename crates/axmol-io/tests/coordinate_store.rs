use std::{
    collections::HashSet,
    io::{Seek, SeekFrom, Write},
};

use axmol_core::{CoordinateFrame, FrameProperties, UnitCell};
use axmol_io::{
    CoordinateStore, CoordinateStoreWriter, ImportFormat, RecordEdit, TrajectoryFormat,
};

#[test]
fn indexed_payload_preserves_missing_values_scalar_properties_and_exact_coordinates() {
    let source = axmol_io::import_text(
        ImportFormat::Gro,
        include_str!("fixtures/water-topology.gro"),
    )
    .unwrap();
    let structure = &source.structures()[0];
    let count = structure.topology().atom_count();
    let positions = (0..count)
        .map(|i| {
            (i != 1).then_some([
                -0.0,
                f64::from(u32::try_from(i).unwrap()) + 0.123_456_789_123,
                -2.125,
            ])
        })
        .collect();
    let properties = FrameProperties::empty()
        .with_occupancy((0..count).map(|i| (i != 2).then_some(0.625)).collect())
        .with_b_factor((0..count).map(|i| (i != 3).then_some(12.125)).collect());
    let expected =
        CoordinateFrame::from_optional_positions(structure.topology(), positions, properties)
            .unwrap()
            .with_unit_cell(UnitCell::new([30.0, 31.0, 32.0], [80.0, 90.0, 100.0]).unwrap())
            .with_time_ps(1.125)
            .unwrap();
    let mut writer = CoordinateStoreWriter::new(structure.shared_topology(), 1).unwrap();
    writer.push(&expected).unwrap();
    let edited = structure
        .with_coordinate_store(writer.finish().unwrap())
        .unwrap();
    let actual = edited.load_frame(0).unwrap();
    assert_eq!(*actual, expected);
    for atom in structure.topology().atoms() {
        let index = structure.topology().atom_index(atom.key()).unwrap();
        assert_eq!(
            actual.position(index).map(|p| p.map(f64::to_bits)),
            expected.position(index).map(|p| p.map(f64::to_bits)),
        );
    }
    let mut portable = tempfile::tempfile().unwrap();
    edited
        .coordinate_store()
        .unwrap()
        .write_to(&edited, &mut portable)
        .unwrap();
    // Valid dimensions and offsets must not hide a malformed MessagePack payload.
    portable.seek(SeekFrom::Start(24 + 2 * 8)).unwrap();
    portable.write_all(&[0xc1]).unwrap();
    portable.rewind().unwrap();
    let corrupted =
        CoordinateStore::read_from(&mut portable, structure.shared_topology(), 1, &|| false)
            .unwrap();
    let corrupted = structure.with_coordinate_store(corrupted).unwrap();
    assert!(corrupted.load_frame(0).is_err());
    assert_eq!(*edited.load_frame(0).unwrap(), expected);
}

#[test]
fn scratch_frames_preserve_identity_metadata_random_access_deletion_and_portable_copy() {
    let mut result = axmol_io::import_text(
        ImportFormat::Gro,
        include_str!("fixtures/water-topology.gro"),
    )
    .unwrap();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/water-trajectory.xtc");
    result
        .attach_indexed_trajectory(0, &path, TrajectoryFormat::Xtc)
        .unwrap();
    let original = &result.structures()[0];
    let mut writer =
        CoordinateStoreWriter::new(original.shared_topology(), original.frame_count()).unwrap();
    for i in 0..original.frame_count() {
        writer.push(&original.load_frame(i).unwrap()).unwrap();
    }
    let edited = original
        .with_coordinate_store(writer.finish().unwrap())
        .unwrap();
    assert!(edited.frames().is_empty());
    assert!(!edited.same_coordinate_revision(original));
    assert!(edited.same_coordinate_revision(&edited.clone()));
    let removed = HashSet::from([
        edited.topology().atoms()[1].key(),
        edited.topology().atoms()[8].key(),
    ]);
    let projected = edited.edited(0, RecordEdit::DeleteAtoms(&removed)).unwrap();
    let mut portable = tempfile::tempfile().unwrap();
    projected
        .structure
        .coordinate_store()
        .unwrap()
        .write_to(&projected.structure, &mut portable)
        .unwrap();
    portable.rewind().unwrap();
    let store = CoordinateStore::read_from(
        &mut portable,
        projected.structure.shared_topology(),
        projected.structure.frame_count(),
        &|| false,
    )
    .unwrap();
    let restored = projected.structure.with_coordinate_store(store).unwrap();
    for i in [2, 0, 1, 2] {
        let old = original.load_frame(i).unwrap();
        let full = edited.load_frame(i).unwrap();
        assert_eq!(*old, *full);
        let frame = restored.load_frame(i).unwrap();
        for (new, old_slot) in projected.previous_slots.iter().enumerate() {
            let new_index = restored
                .topology()
                .atom_index(restored.topology().atoms()[new].key())
                .unwrap();
            let old_index = original
                .topology()
                .atom_index(original.topology().atoms()[old_slot.unwrap()].key())
                .unwrap();
            assert_eq!(frame.position(new_index), old.position(old_index));
        }
        assert_eq!(frame.unit_cell(), old.unit_cell());
        assert_eq!(frame.time_ps(), old.time_ps());
    }
    portable.rewind().unwrap();
    assert!(
        CoordinateStore::read_from(
            &mut portable,
            restored.shared_topology(),
            restored.frame_count(),
            &|| true
        )
        .unwrap_err()
        .to_string()
        .contains("cancelled")
    );
    portable.seek(SeekFrom::Start(24)).unwrap();
    portable.write_all(&0_u64.to_le_bytes()).unwrap();
    portable.rewind().unwrap();
    assert!(
        CoordinateStore::read_from(
            &mut portable,
            restored.shared_topology(),
            restored.frame_count(),
            &|| false
        )
        .is_err()
    );
}

#[test]
fn incomplete_or_incompatible_coordinate_stores_cannot_be_installed() {
    let source = axmol_io::import_text(
        ImportFormat::Gro,
        include_str!("fixtures/water-topology.gro"),
    )
    .unwrap();
    let structure = &source.structures()[0];
    let writer = CoordinateStoreWriter::new(structure.shared_topology(), 2).unwrap();
    assert!(writer.finish().is_err());
    let mut writer = CoordinateStoreWriter::new(structure.shared_topology(), 2).unwrap();
    let frame = structure.load_frame(0).unwrap();
    writer.push(&frame).unwrap();
    writer.push(&frame).unwrap();
    assert!(writer.push(&frame).is_err());
    assert!(
        structure
            .with_coordinate_store(writer.finish().unwrap())
            .is_err()
    );
    let mut broken = tempfile::tempfile().unwrap();
    broken.write_all(b"AXCOORD0").unwrap();
    broken.rewind().unwrap();
    assert!(
        CoordinateStore::read_from(&mut broken, structure.shared_topology(), 1, &|| false).is_err()
    );
}
