use std::{fs, path::Path};

use axmol_app::{
    DistanceMode, DocumentError, ObjectKey, SceneAtomRef,
    commands::{
        AtomInput, Color, Command, CommandError, Outcome, SelectionQuery, Session, StructureEdit,
    },
};

const CRAMBIN: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../axmol-io/tests/fixtures/rcsb/1crn.pdb"
);

fn load<'a>(path: &'a Path, name: &'a str, replace: bool) -> Command<'a> {
    Command::Load {
        path,
        name: Some(name),
        replace,
    }
}

fn select<'a>(name: &'a str, expression: &'a str) -> Command<'a> {
    Command::Select { name, expression }
}

fn members(session: &Session, expression: &str) -> Vec<SceneAtomRef> {
    SelectionQuery(expression)
        .evaluate(session.document(), DistanceMode::Cartesian)
        .unwrap()
        .atom_refs(session.document())
        .unwrap()
}

fn object_key(session: &Session) -> ObjectKey {
    session.document().objects()[0].key()
}

#[test]
fn reinitialize_keeps_unselected_atoms_and_rejects_destructive_targets() {
    use axmol_app::commands::ResetScope;
    let mut session = Session::new();
    session
        .execute(load(Path::new(CRAMBIN), "protein", false))
        .unwrap();
    session.execute(select("trace", "name CA")).unwrap();
    let ca = members(&session, "trace")[0];
    let other = members(&session, "name N")[0];
    let initial = session.atom_color(ca).unwrap().map(f32::to_bits);
    session
        .execute(Command::Color {
            color: Color::parse("cyan").unwrap(),
            selection: None,
        })
        .unwrap();
    let painted = session.atom_color(other).unwrap().map(f32::to_bits);
    assert_ne!(initial, painted);
    let reset = |scope, target| Command::Reinitialize { scope, target };
    session
        .execute(reset(ResetScope::Style, Some("trace")))
        .unwrap();
    assert_eq!(session.atom_color(ca).unwrap().map(f32::to_bits), initial);
    assert_eq!(
        session.atom_color(other).unwrap().map(f32::to_bits),
        painted
    );
    assert!(
        session
            .execute(reset(ResetScope::Everything, Some("trace")))
            .is_err()
    );
    assert_eq!(members(&session, "trace")[0], ca);
    session
        .execute(reset(ResetScope::Everything, None))
        .unwrap();
    assert!(session.document().objects().is_empty());
}

#[test]
fn hydrogen_command_preserves_crambin_and_bonds_each_hydrogen() {
    use axmol_app::commands::{Invocation, parse_line};
    let mut session = Session::new();
    session
        .execute(load(Path::new(CRAMBIN), "sample", false))
        .unwrap();
    let key = object_key(&session);
    let initial = session
        .document()
        .object(key)
        .unwrap()
        .frame()
        .present_positions()
        .map(|(_, p)| p)
        .collect::<Vec<_>>();
    session.execute(select("backbone_ca", "name CA")).unwrap();
    let words = parse_line("h_add sample --selection 'resi 1'").unwrap();
    let Invocation::Command(cmd) = Invocation::parse(&words, "").unwrap() else {
        panic!()
    };
    session.execute(cmd).unwrap();
    assert_eq!(members(&session, "elem H and not resi 1").len(), 0);
    assert_eq!(members(&session, "elem H").len(), 9);
    let words = parse_line("h_add sample").unwrap();
    let Invocation::Command(cmd) = Invocation::parse(&words, "").unwrap() else {
        panic!()
    };
    session.execute(cmd).unwrap();
    assert_eq!(members(&session, "backbone_ca").len(), 46);
    let object = session.document().object(key).unwrap();
    let top = object.topology();
    let frame = object.frame();
    let mut retained = Vec::new();
    let mut hydrogen_count = 0;
    for (slot, p) in frame.present_positions() {
        let atom = top.atom_by_index(slot).unwrap();
        if atom.element().atomic_number() != Some(1) {
            retained.push(p);
            continue;
        }
        hydrogen_count += 1;
        let bonds: Vec<_> = top
            .bonds()
            .iter()
            .filter(|b| b.atom_a() == atom.key() || b.atom_b() == atom.key())
            .collect();
        assert_eq!(bonds.len(), 1);
        let bond = bonds[0];
        let parent = if bond.atom_a() == atom.key() {
            bond.atom_b()
        } else {
            bond.atom_a()
        };
        let heavy = top.atom(parent).unwrap();
        assert_eq!(heavy.residue(), atom.residue());
        assert_ne!(heavy.name(), "SG");
        let length = match heavy.element().atomic_number() {
            Some(6) => 1.09,
            Some(7) => 1.01,
            Some(8) => 0.96,
            _ => panic!(),
        };
        let distance = axmol_core::geometry::cartesian_distance(
            p,
            frame.position(top.atom_index(parent).unwrap()).unwrap(),
        );
        assert!((distance - length).abs() < 1e-8);
    }
    assert_eq!(initial, retained);
    assert_eq!(hydrogen_count, 315);
    let features = axmol_analysis::features::perceive(
        top,
        frame,
        None,
        &std::sync::atomic::AtomicBool::new(false),
    )
    .unwrap();
    assert!(
        features
            .atoms
            .iter()
            .any(|a| a.donor && top.atom(a.atom).unwrap().name() == "N")
    );
    assert!(
        features
            .atoms
            .iter()
            .any(|a| a.acceptor && top.atom(a.atom).unwrap().name() == "O")
    );
    let mut rings: Vec<_> = features
        .aromatic_rings
        .iter()
        .map(|ring| {
            let residue = top.atom(ring[0]).unwrap().residue();
            top.residue(residue)
                .unwrap()
                .auth_sequence()
                .unwrap()
                .numeric()
                .unwrap()
        })
        .collect();
    rings.sort_unstable();
    assert_eq!(rings, [13, 29, 44]);
    let result = session.execute(Command::Edit {
        object_name: "sample",
        edit: StructureEdit::AddHydrogens { selection: "all" },
    });
    assert!(
        result
            .unwrap_err()
            .to_string()
            .contains("no missing hydrogens")
    );
    assert_eq!(members(&session, "elem H").len(), hydrogen_count);
}

#[test]
fn edits_inline_frames_without_losing_retained_selection_members() {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/measurements.pdb"
    ));
    let mut session = Session::new();
    session.execute(load(path, "ensemble", false)).unwrap();
    session.execute(load(path, "other", false)).unwrap();
    session
        .execute(select("endpoints", "name C1 or name C2"))
        .unwrap();
    let object = object_key(&session);
    let edit = |edit| Command::Edit {
        object_name: "ensemble",
        edit,
    };
    assert!(
        session
            .execute(edit(StructureEdit::AddAtom {
                selection: "resi 1",
                atom: AtomInput {
                    name: "O1",
                    element: "O",
                    position: [0.0; 3]
                },
            }))
            .is_err()
    );
    session
        .execute(Command::Frame {
            object_name: "ensemble",
            number: 2,
        })
        .unwrap();
    session
        .execute(edit(StructureEdit::ChangeAtom {
            selection: "name C1",
            name: Some("N1"),
            element: Some("N"),
            position: Some([4.0, 0.0, 0.0]),
        }))
        .unwrap();
    session
        .execute(edit(StructureEdit::DeleteAtoms {
            selection: "name C2",
        }))
        .unwrap();
    assert_eq!(members(&session, "endpoints").len(), 3);
    assert_eq!(members(&session, "endpoints and name N1").len(), 1);
    let check_frame = |session: &Session, x: f64| {
        let edited = session.document().object(object).unwrap();
        let key = members(session, "name N1")[0].atom();
        let slot = edited.topology().atom_index(key).unwrap();
        assert_eq!(
            edited.frame().position(slot).unwrap().map(f64::to_bits),
            [x, 0.0, 0.0].map(f64::to_bits)
        );
        assert_eq!(
            edited.frame().occupancy(slot).map(f32::to_bits),
            Some(1.0_f32.to_bits())
        );
    };
    check_frame(&session, 4.0);
    session
        .execute(Command::Frame {
            object_name: "ensemble",
            number: 1,
        })
        .unwrap();
    check_frame(&session, 1.0);
    assert!(
        session
            .execute(edit(StructureEdit::DeleteResidues { selection: "all" }))
            .is_err()
    );
    assert_eq!(members(&session, "object ensemble").len(), 3);
    session
        .execute(Command::DeleteObject {
            object_name: "other",
        })
        .unwrap();
    assert_eq!(members(&session, "endpoints").len(), 1);
    assert_eq!(session.document().objects().len(), 1);
}

#[test]
fn saved_selection_preserves_members_across_frames_and_append() {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/measurements.pdb"
    ));
    let mut session = Session::new();
    let Outcome::Loaded(report) = session.execute(load(path, "trajectory", false)).unwrap() else {
        panic!("expected successful load");
    };
    assert_eq!(
        (report.atoms, report.frames, report.record_count),
        (4, 2, 1)
    );
    assert!(matches!(
        session.execute(select("near", "all within 1 of name C1")),
        Ok(Outcome::Selected(2))
    ));
    let original = members(&session, "near");
    assert!(matches!(
        session.execute(Command::Frame {
            object_name: "trajectory",
            number: 2
        }),
        Ok(Outcome::Frame(2))
    ));
    let object = session.document().object(report.object).unwrap();
    let slot = object.topology().atom_index(original[0].atom()).unwrap();
    assert_eq!(
        object.frame().position(slot).unwrap()[0].to_bits(),
        2.0_f64.to_bits()
    );
    assert_eq!(members(&session, "all within 1 of name C1").len(), 1);
    session
        .execute(load(Path::new(CRAMBIN), "crambin", false))
        .unwrap();
    assert_eq!(members(&session, "near"), original);
    assert_eq!(members(&session, "near or object crambin").len(), 329);
    assert!(matches!(
        session.execute(Command::Count {
            selection: Some("near")
        }),
        Ok(Outcome::Count(2))
    ));
    assert!(matches!(
        session.execute(Command::Count { selection: None }),
        Ok(Outcome::Count(331))
    ));
}

#[test]
fn failed_commands_preserve_names_frames_selection_and_colors() {
    let path = Path::new(CRAMBIN);
    let dir = tempfile::tempdir().unwrap();
    let bad = dir.path().join("invalid.pdb");
    fs::write(&bad, "ATOM      1  CA  GLY A   1   invalid\n").unwrap();
    let mut session = Session::new();
    session.execute(load(path, "first", false)).unwrap();
    session
        .execute(select("trace", "object first and ca"))
        .unwrap();
    let original = members(&session, "trace");
    let original_key = object_key(&session);
    let original_revision = session.document().scene_revision();
    let color = Color::parse("cyan").unwrap();
    assert!(matches!(
        session.execute(Command::Color {
            color,
            selection: Some("trace")
        }),
        Ok(Outcome::Colored(46))
    ));
    let original_rgb = session.atom_color(original[0]).unwrap().map(f32::to_bits);
    assert!(matches!(
        session.execute(load(&bad, "first", false)),
        Err(CommandError::Scene(
            DocumentError::DuplicateObjectName { .. }
        ))
    ));
    let error = session.execute(load(&bad, "first", true)).unwrap_err();
    assert!(matches!(error, CommandError::Load { .. }));
    assert!(error.to_string().contains(&bad.display().to_string()));
    assert!(matches!(
        session.execute(select("trace", "name CA | |")),
        Err(CommandError::SelectionSyntax { .. })
    ));
    assert!(matches!(
        session.execute(select("trace", "missing")),
        Err(CommandError::SelectionEvaluation { .. })
    ));
    assert!(matches!(
        session.execute(select("all", "name CA")),
        Err(CommandError::InvalidSelectionName { .. })
    ));
    assert!(matches!(
        session.execute(Command::Frame {
            object_name: "first",
            number: 0
        }),
        Err(CommandError::FrameOutOfRange { .. })
    ));
    assert!(matches!(
        session.execute(Command::Color {
            color: Color::Solid([0.0, 2.0, 0.0]),
            selection: None
        }),
        Err(CommandError::Color(_))
    ));
    assert_eq!(object_key(&session), original_key);
    assert_eq!(session.document().scene_revision(), original_revision);
    assert_eq!(members(&session, "trace"), original);
    assert_eq!(
        session.atom_color(original[0]).unwrap().map(f32::to_bits),
        original_rgb
    );
}

#[test]
fn replacement_invalidates_only_snapshots_with_replaced_members() {
    let mut session = Session::new();
    let path = Path::new(CRAMBIN);
    session.execute(load(path, "original", false)).unwrap();
    session.execute(load(path, "unrelated", false)).unwrap();
    session
        .execute(select("first", "object original and ca"))
        .unwrap();
    session
        .execute(select("second", "object unrelated and ca"))
        .unwrap();
    let original_key = object_key(&session);
    let original = members(&session, "first");
    let unrelated = members(&session, "second");
    session.execute(load(path, "original", true)).unwrap();
    assert_ne!(object_key(&session), original_key);
    assert!(session.atom_color(original[0]).is_none());
    assert!(matches!(
        session.execute(Command::Count {
            selection: Some("first")
        }),
        Err(CommandError::SelectionEvaluation {
            source: DocumentError::StaleSelection { .. },
            ..
        })
    ));
    assert_eq!(members(&session, "second"), unrelated);
    assert!(matches!(
        session.execute(select("first", "object original and ca")),
        Ok(Outcome::Selected(46))
    ));
}

#[test]
fn parses_color_names_and_validates_rgb() {
    assert!(matches!(Color::parse("chain"), Ok(Color::Chain)));
    assert!(matches!(Color::parse("ELEMENT"), Ok(Color::Element)));
    assert!(matches!(Color::parse("cyan"), Ok(Color::Solid(_))));
    let Color::Solid(rgb) = Color::parse("0.25, 0.5, 1").unwrap() else {
        panic!("expected RGB color");
    };
    assert_eq!(
        rgb.map(f32::to_bits),
        [0.25_f32, 0.5, 1.0].map(f32::to_bits)
    );
    for text in ["NaN,0,1", "0,0,1.1", "-0.5,0,1", "0,1", "0,0,1,1", "bogus"] {
        assert!(Color::parse(text).is_err(), "{text}");
    }
}

#[test]
fn srgb_inputs_share_conversion_and_reject_malformed_colors() {
    let Color::Solid(expected) = Color::from_srgb([51, 153, 204]) else {
        unreachable!()
    };
    for value in [
        "#39C",
        "#3399cc",
        "0x3399CC",
        "0X3399cc",
        "rgb(51, 153, 204)",
        "RGB(51 153 204)",
        "rgb 51 153 204",
    ] {
        let Color::Solid(rgb) = Color::parse(value).unwrap() else {
            unreachable!()
        };
        assert_eq!(rgb.map(f32::to_bits), expected.map(f32::to_bits), "{value}");
    }
    let Color::Solid(mid) = Color::parse("#80800A").unwrap() else {
        unreachable!()
    };
    assert!((mid[0] - 0.215_860_5).abs() < 0.000_001);
    assert!((mid[2] - 10.0 / 255.0 / 12.92).abs() < 0.000_001);
    for value in ["0.2 0.7 0.9", "0.2,0.7,0.9", "[0.2,0.7,0.9]"] {
        let Color::Solid(rgb) = Color::parse(value).unwrap() else {
            unreachable!()
        };
        assert_eq!(rgb.map(f32::to_bits), [0.2_f32, 0.7, 0.9].map(f32::to_bits));
    }
    for value in [
        "#",
        "#12",
        "#12345",
        "#12345678",
        "#GG0000",
        "#你好",
        "0x1234567",
        "rgb(256,0,0)",
        "rgb(-1,0,0)",
        "rgb(NaN,0,0)",
        "rgb(1.5,0,0)",
        "rgb(1,2)",
        "rgb(1,2,3,4)",
        "rgb(1,,2,3)",
        "rgb(1,2,3,)",
        "rgb(1,2,3",
        "rgb(1,2,3) extra",
        "[0.2 0.7]",
        "0.2,,0.7,0.9",
        "NaN 0 0",
        "2 0 0",
    ] {
        assert!(Color::parse(value).is_err(), "{value}");
    }
}
