use std::{collections::BTreeMap, fmt::Write as _};

use super::*;
use axmol_io::{ImportFormat, import_text};

const PDB: &str = include_str!("../../../../axmol-io/tests/fixtures/rcsb/1crn.pdb");
const UBIQUITIN: &str = include_str!("../../../tests/fixtures/dssp/1ubq.pdb");
// PDB-REDO's 1CRN DSSP 4.6.1 table, chain A, author residues 1–46.
// https://pdb-redo.eu/dssp/db/pdb_00001crn/legacy
const REFERENCE: &[u8] = b" EE SSHHHHHHHHHHHTTT  HHHHHHHHS EE SSS   GGG  ";

#[test]
#[ignore = "measures DSSP compute time; run with --release --nocapture"]
fn benchmark_unannotated_proteins() {
    for (name, pdb) in [
        ("1CRN", PDB),
        ("1TII", include_str!("../../../assets/1tii.pdb")),
    ] {
        let text = pdb
            .lines()
            .filter(|line| !line.starts_with("HELIX ") && !line.starts_with("SHEET "))
            .collect::<Vec<_>>()
            .join("\n");
        let imported = import_text(ImportFormat::Pdb, &text).unwrap();
        let structure = &imported.structures()[0];
        assert!(structure.secondary_structure().is_empty());
        let cancel = AtomicBool::new(false);
        let run = || {
            calculate(
                structure.topology(),
                &structure.frames()[0],
                structure.chain_terminations(0),
                &cancel,
            )
            .unwrap()
        };
        for _ in 0..3 {
            std::hint::black_box(run());
        }
        let mut samples = Vec::new();
        for _ in 0..21 {
            let start = std::time::Instant::now();
            let assignment = std::hint::black_box(run());
            samples.push(start.elapsed());
            assert!(assignment.assigned_count() >= 46);
        }
        samples.sort_unstable();
        println!(
            "{name}: atoms={} assigned={} median_ms={:.3} min_ms={:.3} max_ms={:.3} n=21",
            structure.topology().atom_count(),
            run().assigned_count(),
            samples[10].as_secs_f64() * 1000.0,
            samples[0].as_secs_f64() * 1000.0,
            samples[20].as_secs_f64() * 1000.0
        );
    }
}

#[test]
fn missing_oxygen_breaks_a_segment_and_ca_only_is_unassigned() {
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
    let input = Input::new(topology, &missing, &[], &AtomicBool::new(false)).unwrap();
    assert!(matches!(input.states[4], ResidueState::MissingBackbone));
    assert_eq!(input.segments[0], vec![0, 1, 2, 3]);
    assert_eq!(input.segments[1][0], 5);
    let ca_only = frame(&|atom| atom.name() == "CA");
    let result = calculate(topology, &ca_only, &[], &AtomicBool::new(false)).unwrap();
    assert_eq!(result.assigned_count(), 0);
    assert!(
        result
            .states
            .iter()
            .all(|state| matches!(state, ResidueState::MissingBackbone))
    );
}

#[test]
fn rust_dssp_matches_all_reference_residues_and_shapes() {
    let imported = import_text(ImportFormat::Pdb, PDB).unwrap();
    let structure = &imported.structures()[0];
    let frame = &structure.frames()[0];
    let assignment = calculate(
        structure.topology(),
        frame,
        structure.chain_terminations(0),
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(assignment.version, "Rust");
    assert_eq!(assignment.assigned_count(), 46);
    let actual: Vec<_> = assignment
        .states
        .iter()
        .map(|state| match state {
            ResidueState::Complete {
                code: Code(code), ..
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
fn rust_dssp_matches_public_helix_turns_and_beta_bridge_partners() {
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
        let cancelled = AtomicBool::new(false);
        let input = Input::new(
            topology,
            &structure.frames()[0],
            structure.chain_terminations(0),
            &cancelled,
        )
        .unwrap();
        let sites = author_sites(topology);
        let slots: Vec<_> = input.segments.iter().flatten().copied().collect();
        let classification = rules::classify(&input.backbone, &cancelled).unwrap();
        let assignment = input.assignment(classification.codes);
        let mut shapes = vec![None; sites.len()];
        assignment.annotate(&mut shapes);
        let mut remaining: BTreeMap<_, _> = reference
            .lines()
            .filter(|line| !line.starts_with('#'))
            .map(|line| line.split_once('\t').unwrap())
            .collect();
        for (i, &slot) in slots.iter().enumerate() {
            let site = &sites[slot];
            let expected = remaining
                .remove(site.as_str())
                .unwrap_or_else(|| panic!("{name} unexpected residue {site}"));
            let code = match assignment.states[slot] {
                ResidueState::Complete {
                    code: Code(b' '), ..
                } => '.',
                ResidueState::Complete {
                    code: Code(code), ..
                } => char::from(code),
                ref other => panic!("{name} {site}: {other:?}"),
            };
            let turns = std::str::from_utf8(&classification.turns[i]).unwrap();
            let mut partners: Vec<_> = classification.partners[i]
                .iter()
                .flatten()
                .map(|&(j, direction)| {
                    let direction = match direction {
                        rules::Direction::Parallel => "parallel",
                        rules::Direction::Antiparallel => "antiparallel",
                    };
                    format!("{}/{direction}", sites[slots[j]])
                })
                .collect();
            partners.sort_unstable();
            let partners = if partners.is_empty() {
                "-".to_owned()
            } else {
                partners.join(",")
            };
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
        }
        assert!(
            remaining.is_empty(),
            "{name} missing residues: {remaining:?}"
        );
    }
}

#[test]
fn rust_dssp_does_not_extend_alpha_helix_across_a_ter_record() {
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
            topology,
            &structure.frames()[0],
            structure.chain_terminations(0),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(assignment.version, "Rust");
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

#[test]
fn cancelled_assignment_returns_an_error() {
    let imported = import_text(ImportFormat::Pdb, PDB).unwrap();
    let structure = &imported.structures()[0];
    let result = calculate(
        structure.topology(),
        &structure.frames()[0],
        &[],
        &AtomicBool::new(true),
    );
    assert!(matches!(result, Err(error) if error == "DSSP cancelled"));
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
