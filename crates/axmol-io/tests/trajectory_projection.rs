use std::{collections::HashSet, fs, path::Path};

use axmol_io::{ImportFormat, RecordEdit, TrajectoryFormat, import_text};

#[test]
fn deletion_projects_every_frame_and_composes_retained_indices_in_all_indexed_formats() {
    for (extension, format) in [
        ("xtc", TrajectoryFormat::Xtc),
        ("trr", TrajectoryFormat::Trr),
        ("dcd", TrajectoryFormat::Dcd),
        ("nc", TrajectoryFormat::AmberNetcdf),
        ("mdcrd", TrajectoryFormat::AmberAscii),
    ] {
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("tests/fixtures/water-trajectory.{extension}"));
        let bytes = fs::read(&source).unwrap();
        let mut result = import_text(
            ImportFormat::Gro,
            include_str!("fixtures/water-topology.gro"),
        )
        .unwrap();
        result
            .attach_indexed_trajectory(0, &source, format)
            .unwrap();
        let old = &result.structures()[0];
        let remove = [1, 4, 7]
            .map(|i| old.topology().atoms()[i].key())
            .into_iter()
            .collect::<HashSet<_>>();
        let edited = old.edited(1, RecordEdit::DeleteAtoms(&remove)).unwrap();
        assert!(edited.structure.frames().is_empty());
        assert_eq!(edited.structure.frame_count(), old.frame_count());
        let remove_again = HashSet::from([edited.structure.topology().atoms()[2].key()]);
        let again = edited
            .structure
            .edited(2, RecordEdit::DeleteAtoms(&remove_again))
            .unwrap();
        let mapping = again
            .structure
            .trajectory_source()
            .unwrap()
            .atom_projection()
            .unwrap()
            .1;
        assert_eq!(mapping.len(), 8);
        for state in 0..old.frame_count() {
            let expected = old.load_frame(state).unwrap();
            let actual = again.structure.load_frame(state).unwrap();
            let original = expected
                .present_positions()
                .map(|(_, p)| p)
                .collect::<Vec<_>>();
            let retained = actual
                .present_positions()
                .map(|(_, p)| p)
                .collect::<Vec<_>>();
            assert_eq!(
                retained,
                mapping
                    .iter()
                    .map(|slot| original[slot.unwrap()])
                    .collect::<Vec<_>>(),
                "{extension} frame {state}"
            );
            assert_eq!(actual.unit_cell(), expected.unit_cell());
            assert_eq!(actual.time_ps(), expected.time_ps());
        }
        assert_eq!(fs::read(source).unwrap(), bytes);
        assert!(
            again
                .structure
                .trajectory_source()
                .unwrap()
                .load_indexed_frame(0, old.topology())
                .unwrap()
                .is_err()
        );
    }
}
