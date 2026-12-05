use super::*;
use axmol_io::{ImportFormat, import_text};

const PDB: &str = include_str!("../../../../axmol-io/tests/fixtures/rcsb/1crn.pdb");
const UBIQUITIN: &str = include_str!("../../../tests/fixtures/dssp/1ubq.pdb");
// PDB-REDO's 1CRN DSSP 4.6.1 table, chain A, author residues 1–46.
// https://pdb-redo.eu/dssp/db/pdb_00001crn/legacy
const REFERENCE: &[u8] = b" EE SSHHHHHHHHHHHTTT  HHHHHHHHS EE SSS   GGG  ";

#[test]
fn missing_mkdssp_error_names_the_configured_path_and_resolution() {
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("mkdssp");
    let error = run_mkdssp(&program, "", &AtomicBool::new(false)).unwrap_err();
    assert!(error.contains(&program.display().to_string()));
    assert!(error.contains("PATH"));
    assert!(error.contains("AXMOL_MKDSSP"));
}

#[test]
fn legacy_rows_keep_raw_codes_and_reject_duplicate_sites() {
    let imported = import_text(ImportFormat::Pdb, PDB).unwrap();
    let structure = &imported.structures()[0];
    let input = || Input::new(structure.topology(), &structure.frames()[0], &[]).unwrap();
    let rows = [
        "==== DSSP version 4.6.1 ====",
        "  #  RESIDUE AA STRUCTURE",
        "    1    1 A T              ",
        "    2    2 A T  B           ",
        "    3    3 A C  P           ",
        "    4        !              ",
    ]
    .join("\n");
    let result = input().read_result(&rows).unwrap();
    assert_eq!(result.version, "4.6.1");
    assert_eq!(result.assigned_count(), 3);
    assert!(matches!(
        result.states[0],
        ResidueState::Complete {
            code: Some(Code(b' ')),
            ..
        }
    ));
    assert!(matches!(
        result.states[1],
        ResidueState::Complete {
            code: Some(Code(b'B')),
            ..
        }
    ));
    assert!(matches!(
        result.states[2],
        ResidueState::Complete {
            code: Some(Code(b'P')),
            ..
        }
    ));
    assert!(matches!(
        result.states[3],
        ResidueState::Complete { code: None, .. }
    ));
    assert!(
        input()
            .read_result(&format!("{rows}\n    5    1 A T  H"))
            .is_err()
    );
}

#[test]
fn missing_oxygen_breaks_a_segment_and_ca_only_needs_no_executable() {
    let imported = import_text(ImportFormat::Pdb, PDB).unwrap();
    let structure = &imported.structures()[0];
    let topology = structure.topology();
    let original = &structure.frames()[0];
    let frame = |keep: &dyn Fn(&axmol_core::Atom) -> bool| {
        CoordinateFrame::from_optional_positions(
            topology,
            topology
                .atoms()
                .iter()
                .map(|atom| {
                    keep(atom)
                        .then(|| original.position(topology.atom_index(atom.key()).unwrap()))
                        .flatten()
                })
                .collect(),
            axmol_core::FrameProperties::default(),
        )
        .unwrap()
    };
    let missing = frame(&|atom| index(atom.residue()) != 4 || atom.name() != "O");
    let input = Input::new(topology, &missing, &[]).unwrap();
    assert!(matches!(input.states[4], ResidueState::MissingBackbone));
    assert_eq!(input.segments[0], vec![0, 1, 2, 3]);
    assert_eq!(input.segments[1][0], 5);
    assert!(
        input
            .pdb
            .contains("\nTER      17      CYS A   4\nATOM     18")
    );
    let ca_only = frame(&|atom| atom.name() == "CA");
    let result = calculate(
        Path::new("unavailable-mkdssp"),
        topology,
        &ca_only,
        &[],
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(result.assigned_count(), 0);
    assert!(
        result
            .states
            .iter()
            .all(|state| matches!(state, ResidueState::MissingBackbone))
    );
}

#[test]
#[ignore = "requires mkdssp 4.6.1 via AXMOL_MKDSSP or PATH"]
fn mkdssp_matches_all_reference_residues_and_shapes() {
    let program = reference_program();
    let imported = import_text(ImportFormat::Pdb, PDB).unwrap();
    let structure = &imported.structures()[0];
    let frame = &structure.frames()[0];
    let assignment = calculate(
        &program,
        structure.topology(),
        frame,
        structure.chain_terminations(0),
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(assignment.version, "4.6.1");
    assert_eq!(assignment.assigned_count(), 46);
    let actual: Vec<_> = assignment
        .states
        .iter()
        .map(|state| match state {
            ResidueState::Complete {
                code: Some(Code(code)),
                ..
            } => *code,
            other => panic!("unexpected residue state {other:?}"),
        })
        .collect();
    assert_eq!(
        String::from_utf8_lossy(&actual),
        String::from_utf8_lossy(REFERENCE)
    );
    let mut shapes = vec![None; 46];
    assignment.annotate(&mut shapes);
    assert!(
        shapes[33].is_some_and(|value| value.kind == SecondaryStructureKind::Strand && value.last)
    );
    assert!(shapes[41].is_some_and(|value| value.kind == SecondaryStructureKind::Helix));
    assert!(shapes[0].is_none());
}

#[test]
#[ignore = "requires mkdssp 4.6.1 via AXMOL_MKDSSP or PATH"]
fn mkdssp_matches_public_helix_turns_and_beta_bridge_partners() {
    for (name, pdb, reference) in [
        (
            "1UBQ",
            UBIQUITIN,
            include_str!("../../../tests/fixtures/dssp/1ubq.tsv"),
        ),
        (
            "1TTA",
            include_str!("../../../tests/fixtures/dssp/1tta.pdb"),
            include_str!("../../../tests/fixtures/dssp/1tta.tsv"),
        ),
        (
            "1FHA",
            include_str!("../../../tests/fixtures/dssp/1fha.pdb"),
            include_str!("../../../tests/fixtures/dssp/1fha.tsv"),
        ),
    ] {
        let imported = import_text(ImportFormat::Pdb, pdb).unwrap();
        let structure = &imported.structures()[0];
        let topology = structure.topology();
        let input = Input::new(
            topology,
            &structure.frames()[0],
            structure.chain_terminations(0),
        )
        .unwrap();
        let output = run_mkdssp(&reference_program(), &input.pdb, &AtomicBool::new(false))
            .unwrap_or_else(|error| panic!("{name}: {error}"));

        let sites = author_sites(topology);
        let mut rows = BTreeMap::new();
        for row in residue_rows(&output) {
            let number: usize = row[..5].trim().parse().unwrap();
            let sequence = row[5..10].trim().parse().unwrap();
            let slot = input.residues[&(row.as_bytes()[11], sequence)];
            assert!(rows.insert(number, (slot, row)).is_none());
        }

        let assignment = input.read_result(&output).unwrap();
        assert_eq!(assignment.version, "4.6.1", "{name}");
        let mut shapes = vec![None; sites.len()];
        assignment.annotate(&mut shapes);
        let mut remaining: BTreeMap<_, _> = reference
            .lines()
            .filter(|line| !line.starts_with('#'))
            .map(|line| line.split_once('\t').unwrap())
            .collect();
        for &(slot, row) in rows.values() {
            let site = &sites[slot];
            let expected = remaining
                .remove(site.as_str())
                .unwrap_or_else(|| panic!("{name} unexpected residue {site}"));
            let code = match assignment.states[slot] {
                ResidueState::Complete {
                    code: Some(Code(b' ')),
                    ..
                } => '.',
                ResidueState::Complete {
                    code: Some(Code(code)),
                    ..
                } => char::from(code),
                ref other => panic!("{name} {site}: {other:?}"),
            };
            let turns = row[18..21].replace(' ', ".");
            let partners = reference_bridge_partners(row, &rows, &sites);
            assert_eq!(
                format!("{code}\t{turns}\t{partners}"),
                expected,
                "{name} {site}"
            );
            let expected_shape = match expected.as_bytes()[0] {
                b'H' | b'G' | b'I' | b'P' => Some(SecondaryStructureKind::Helix),
                b'E' | b'B' => Some(SecondaryStructureKind::Strand),
                _ => None,
            };
            assert_eq!(
                shapes[slot].map(|shape| shape.kind),
                expected_shape,
                "{name} {site}"
            );

            if name == "1UBQ" && site == "A:37" {
                // Pro37 accepts a hydrogen bond for the isolated 4-turn and cannot donate one.
                assert_eq!(&row[13..14], "P");
                assert_eq!(row[39..50].trim(), "0, 0.0");
                assert_eq!(row[61..72].trim(), "0, 0.0");
                assert_eq!(row[72..83].trim(), "4,-0.6");
            }
        }
        assert!(
            remaining.is_empty(),
            "{name} missing residues: {remaining:?}"
        );
    }
}

#[test]
#[ignore = "requires mkdssp 4.6.1 via AXMOL_MKDSSP or PATH"]
fn mkdssp_does_not_extend_alpha_helix_across_a_ter_record() {
    let mut with_break = String::new();
    for line in UBIQUITIN.lines() {
        writeln!(with_break, "{line}").unwrap();
        if line.starts_with("ATOM  ") && &line[12..26] == " O   ASN A  25" {
            let serial = line[6..11].trim().parse::<usize>().unwrap() + 1;
            let residue_columns = &line[17..26];
            writeln!(with_break, "TER   {serial:5}      {residue_columns}").unwrap();
        }
    }
    let classify = |pdb| {
        let imported = import_text(ImportFormat::Pdb, pdb).unwrap();
        let structure = &imported.structures()[0];
        let topology = structure.topology();
        let assignment = calculate(
            &reference_program(),
            topology,
            &structure.frames()[0],
            structure.chain_terminations(0),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(assignment.version, "4.6.1");
        assert_eq!(assignment.assigned_count(), 76);
        author_sites(topology)
            .into_iter()
            .zip(
                topology
                    .residues()
                    .iter()
                    .map(|residue| assignment.describe(residue.key()).unwrap()),
            )
            .collect::<BTreeMap<_, _>>()
    };
    let original = classify(UBIQUITIN);
    let broken = classify(&with_break);
    for site in ["A:23", "A:24", "A:25"] {
        assert_eq!(original[site], "H", "{site}");
        assert_ne!(broken[site], "H", "{site}");
    }
    assert_eq!(broken["A:29"], "H");
}

fn reference_program() -> std::path::PathBuf {
    std::env::var_os("AXMOL_MKDSSP")
        .unwrap_or_else(|| "mkdssp".into())
        .into()
}

fn author_sites(topology: &Topology) -> Vec<String> {
    topology
        .residues()
        .iter()
        .map(|residue| {
            let chain = topology
                .chain(residue.chain())
                .unwrap()
                .auth_asym_id()
                .unwrap();
            let number = residue.auth_sequence().unwrap().raw();
            let insertion = residue.insertion_code().unwrap_or_default();
            format!("{chain}:{number}{insertion}")
        })
        .collect()
}

fn residue_rows(output: &str) -> impl Iterator<Item = &str> {
    output
        .lines()
        .skip_while(|line| !line.trim_start().starts_with("#  RESIDUE AA STRUCTURE"))
        .skip(1)
        .filter(|line| !line.trim().is_empty() && line.as_bytes()[13] != b'!')
}

fn reference_bridge_partners(
    row: &str,
    rows: &BTreeMap<usize, (usize, &str)>,
    sites: &[String],
) -> String {
    let mut partners = Vec::new();
    for (label, number) in row[23..25].bytes().zip([&row[25..29], &row[29..33]]) {
        let number = number.trim().parse::<usize>().unwrap();
        if number != 0 {
            let direction = match label {
                b'a'..=b'z' => "parallel",
                b'A'..=b'Z' => "antiparallel",
                _ => panic!("invalid bridge label in {row}"),
            };
            partners.push(format!("{}/{direction}", sites[rows[&number].0]));
        }
    }
    partners.sort_unstable();
    if partners.is_empty() {
        "-".into()
    } else {
        partners.join(",")
    }
}
