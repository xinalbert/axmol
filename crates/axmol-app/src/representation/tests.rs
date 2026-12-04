use super::*;
use axmol_io::{ImportFormat, import_text};

const CRAMBIN_PDB: &str = include_str!("../../../axmol-io/tests/fixtures/rcsb/1crn.pdb");
const CRAMBIN_CIF: &str = include_str!("../../../axmol-io/tests/fixtures/rcsb/1crn.cif");

#[test]
fn crambin_uses_file_ranges_and_a_continuous_frame() {
    for (format, input) in [
        (ImportFormat::Pdb, CRAMBIN_PDB),
        (ImportFormat::Mmcif, CRAMBIN_CIF),
    ] {
        let import = import_text(format, input).unwrap();
        let structure = &import.structures()[0];
        let mol = Molecule::from_structure(structure, 0, "1CRN");
        let backbone = Backbone::build(structure, 0, &mol).unwrap();
        assert_eq!(backbone.spans.len(), 45 * usize::from(SAMPLES));
        assert!(backbone.spans.iter().all(|span| !span.trace_only));
        let arrows: Vec<_> = backbone
            .spans
            .iter()
            .filter(|span| backbone.rings[span.first_ring].radii[0] > 1.27)
            .map(|span| span.owner.get())
            .collect();
        assert_eq!(arrows, [4, 35]);
        for ring in &backbone.rings {
            assert!(dot(ring.right, ring.up).abs() < 1e-5);
            assert!((dot(ring.right, ring.right) - 1.0).abs() < 1e-5);
        }
        assert!(
            backbone
                .rings
                .windows(2)
                .all(|pair| dot(pair[0].right, pair[1].right) > 0.0)
        );
    }
}

fn atom(serial: usize, number: i32, insertion: char, name: &str, alt: char, x: f32) -> String {
    let element = name.chars().next().unwrap();
    format!(
        "ATOM  {serial:5} {name:^4}{alt}ALA A{number:4}{insertion}   {x:8.3}{:8.3}{:8.3}{:6.2}{:6.2}           {element}\n",
        0.0,
        0.0,
        if alt == 'A' { 0.9 } else { 0.4 },
        10.0,
    )
}

fn trace(input: &str) -> (Backbone, Molecule) {
    let import = import_text(ImportFormat::Pdb, input).unwrap();
    let structure = &import.structures()[0];
    let mol = Molecule::from_structure(structure, 0, "trace");
    (Backbone::build(structure, 0, &mol).unwrap(), mol)
}

#[test]
fn ca_trace_respects_insertions_sequence_gaps_and_ter() {
    let input = [
        atom(1, 5, ' ', "CA", ' ', 0.0),
        atom(2, 5, 'A', "CA", ' ', 3.8),
        atom(3, 6, ' ', "CA", ' ', 7.6),
        "TER\n".to_owned(),
        atom(4, 7, ' ', "CA", ' ', 11.4),
        atom(5, 9, ' ', "CA", ' ', 15.2),
    ]
    .concat();
    let (backbone, mol) = trace(&input);
    assert_eq!(backbone.spans.len(), 2 * usize::from(SAMPLES));
    assert_eq!(backbone.rings.len(), backbone.spans.len() + 1);
    assert!(
        backbone
            .spans
            .iter()
            .all(|span| span.trace_only && span.owner.get() <= 3)
    );
    let mut style = crate::scene::Style {
        cartoon: true,
        ..Default::default()
    };
    assert!(
        crate::render_data::sweeps(&backbone, &mol, &style)
            .unwrap()
            .is_empty()
    );
    style.ribbon = true;
    let sweeps = crate::render_data::sweeps(&backbone, &mol, &style).unwrap();
    assert_eq!(sweeps.len(), backbone.spans.len());
    assert_eq!(sweeps.first().unwrap().caps, 1);
    assert_eq!(sweeps.last().unwrap().caps, 2);
}

#[test]
fn incomplete_altloc_is_not_mixed_with_an_incompatible_conformer() {
    let mut input = String::new();
    for (i, (number, alt, x)) in [(1, 'B', 0.0), (2, 'B', 3.8), (3, 'A', 7.6), (4, 'A', 11.4)]
        .into_iter()
        .enumerate()
    {
        let serial = 4 * i + 1;
        input.push_str(&atom(serial, number, ' ', "N", ' ', x - 1.2));
        input.push_str(&atom(serial + 1, number, ' ', "CA", alt, x));
        input.push_str(&atom(serial + 2, number, ' ', "C", alt, x + 1.3));
        if alt == 'B' {
            input.push_str(&atom(serial + 3, number, ' ', "CA", 'A', x + 0.5));
        }
    }
    let (backbone, mol) = trace(&input);
    assert_eq!(backbone.anchors[0], Some(1));
    assert_eq!(backbone.anchors[1], Some(5));
    assert_eq!(backbone.spans.len(), 2 * usize::from(SAMPLES));
    assert_eq!(backbone.rings.len(), backbone.spans.len() + 2);
    assert!(backbone.spans.iter().all(|span| !span.trace_only));
    let style = crate::scene::Style {
        cartoon: true,
        ..Default::default()
    };
    let sweeps = crate::render_data::sweeps(&backbone, &mol, &style).unwrap();
    assert_eq!(sweeps[7].caps, 2);
    assert_eq!(sweeps[8].caps, 1);
}

#[test]
fn absent_alpha_carbon_breaks_the_peptide_path() {
    use std::fmt::Write as _;

    let mut input = String::new();
    for number in 1..=5 {
        let x = f32::from(i16::try_from(number).unwrap()) * 3.8;
        let serial = usize::try_from(number).unwrap() * 3;
        write!(input, "{}", atom(serial, number, ' ', "N", ' ', x - 1.2)).unwrap();
        if number != 3 {
            write!(input, "{}", atom(serial + 1, number, ' ', "CA", ' ', x)).unwrap();
        }
        write!(
            input,
            "{}",
            atom(serial + 2, number, ' ', "C", ' ', x + 1.3)
        )
        .unwrap();
    }
    let (backbone, _) = trace(&input);
    assert_eq!(backbone.anchors[2], None);
    assert_eq!(backbone.spans.len(), 2 * usize::from(SAMPLES));
    assert_eq!(backbone.rings.len(), backbone.spans.len() + 2);
    assert!(
        backbone.spans[..usize::from(SAMPLES)]
            .iter()
            .all(|span| span.owner.get() < 3)
    );
    assert!(
        backbone.spans[usize::from(SAMPLES)..]
            .iter()
            .all(|span| span.owner.get() > 3)
    );
}
