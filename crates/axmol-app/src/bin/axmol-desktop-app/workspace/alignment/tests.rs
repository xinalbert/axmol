use super::*;
use axmol_core::FrameProperties;
use axmol_io::{ImportFormat, import_text};

#[test]
fn console_alignment_moves_the_mobile_frame_and_supports_undo_and_report_only() {
    let pdb = include_str!("../../../../../../axmol-io/tests/fixtures/rcsb/1crn.pdb");
    let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
    app.load_text(pdb, ImportFormat::Pdb, "target");
    let mut imported = import_text(ImportFormat::Pdb, pdb).unwrap();
    let source = &imported.structures()[0].frames()[0];
    let updates = source
        .present_positions()
        .map(|(index, [x, y, z])| (index, [100.0 - y, x + 35.0, z - 5.0]))
        .collect::<Vec<_>>();
    let mobile_frame = source.with_updated_positions(&updates).unwrap();
    imported.replace_inline_frame(0, 0, mobile_frame).unwrap();
    app.append_result(imported, "mobile".into()).unwrap();
    let coordinates = |app: &AxmolApp, name| {
        let (file, _) = app.alignment_scope(name).unwrap();
        let (key, _) = file.identity().unwrap();
        app.document
            .object(key)
            .unwrap()
            .frame()
            .present_positions()
            .collect::<Vec<_>>()
    };
    let target = coordinates(&app, "target");
    let original = coordinates(&app, "mobile");
    app.run_command("select trace, object mobile and name CA");
    app.run_command("align trace, (object target and name CA), transform=0");
    assert_eq!(coordinates(&app, "mobile"), original);
    assert!(
        app.log
            .last()
            .unwrap()
            .contains("0.0000 Å over 46 atom pairs")
    );
    app.run_command("align trace, (object target and name CA), 2.0, 0");
    assert!(
        app.log
            .last()
            .unwrap()
            .contains("0.0000 Å over 46 atom pairs")
    );
    assert_eq!(coordinates(&app, "target"), target);
    for ((index, actual), (expected_index, expected)) in
        coordinates(&app, "mobile").into_iter().zip(target)
    {
        assert_eq!(index, expected_index);
        assert!(
            actual
                .into_iter()
                .zip(expected)
                .all(|(a, b)| (a - b).abs() < 1e-10)
        );
    }
    app.run_command("undo");
    assert_eq!(coordinates(&app, "mobile"), original);
    app.run_command("redo");
    assert_ne!(coordinates(&app, "mobile"), original);
}

#[test]
fn a_fit_uses_one_conformer_and_keeps_residues_with_missing_coordinates() {
    let pdb = "ATOM      1  CA AALA A   1       1.000   2.000   3.000  0.80 20.00           C
ATOM      2  CA BALA A   1       4.000   5.000   6.000  0.20 20.00           C
ATOM      3  CB AALA A   1       2.000   3.000   4.000  0.40 20.00           C
ATOM      4  CB BALA A   1       5.000   6.000   7.000  0.50 20.00           C
ATOM      5  CA  GLY A   2       7.000   8.000   9.000  1.00 20.00           C
END
";
    let imported = import_text(ImportFormat::Pdb, pdb).unwrap();
    let structure = &imported.structures()[0];
    let original = &structure.frames()[0];
    let positions = original
        .present_positions()
        .map(|(index, position)| (index.get() < 4).then_some(position));
    let occupancies = original
        .present_positions()
        .map(|(index, _)| original.occupancy(index))
        .collect();
    let frame = CoordinateFrame::from_optional_positions(
        structure.topology(),
        positions.collect(),
        FrameProperties::default().with_occupancy(occupancies),
    )
    .unwrap();
    let chain = selected_chain(structure.topology(), &frame, &[true; 5]).unwrap();
    assert_eq!(
        chain.iter().map(|residue| residue.code).collect::<Vec<_>>(),
        b"AG"
    );
    assert_eq!(
        chain[0].atoms.values().copied().collect::<Vec<_>>(),
        [[1., 2., 3.], [2., 3., 4.]]
    );
    assert!(chain[1].atoms.is_empty());
}
