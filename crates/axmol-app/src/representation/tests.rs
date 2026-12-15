use super::*;
use crate::scene::HelixCylinder;
use axmol_io::{ImportFormat, import_text};

const CRAMBIN_PDB: &str = include_str!("../../../axmol-io/tests/fixtures/rcsb/1crn.pdb");
const CRAMBIN_CIF: &str = include_str!("../../../axmol-io/tests/fixtures/rcsb/1crn.cif");
const DNA: &str = include_str!("../../tests/fixtures/1bna.pdb");

#[test]
fn arrow_dimensions_move_the_shoulder_without_moving_the_tip() {
    let strand = Some(Annotation {
        kind: SecondaryStructureKind::Strand,
        segment: 0,
        last: true,
    });
    let mut style = CartoonStyle::default();
    let original = Arrowhead::for_end(strand, false, style).unwrap();
    let measure = |arrow: Arrowhead, t| arrow.width(t, 0.79, 0.24).unwrap();
    assert_eq!(measure(original, -0.375).to_bits(), 1.28_f32.to_bits());
    let tip = measure(original, 0.5);

    style.arrowheads.width = 1.5;
    let wider = Arrowhead::for_end(strand, false, style).unwrap();
    assert!((measure(wider, -0.375) - 1.92).abs() < 1e-6);
    assert!((measure(wider, 0.5) - tip).abs() < 1e-6);

    style.arrowheads.length = 1.5;
    let longer = Arrowhead::for_end(strand, false, style).unwrap();
    assert!(original.width(-0.75, 0.79, 0.24).is_none());
    assert!(measure(longer, -0.75) > 1.7);
    assert!((measure(longer, 0.5) - tip).abs() < 1e-6);
    let (step, peak) = longer.shoulder_sample(1.0, SAMPLES).unwrap();
    assert!((1..SAMPLES / 2).contains(&step));
    assert!((measure(longer, peak - 1.0) - 1.92).abs() < 1e-6);

    let terminal = Arrowhead::for_end(strand, true, style).unwrap();
    assert!((measure(terminal, 0.0) - tip).abs() < 1e-6);
    assert!(terminal.width(-1.0, 0.79, 0.24).is_none());
    let helix = strand.map(|annotation| Annotation {
        kind: SecondaryStructureKind::Helix,
        ..annotation
    });
    assert!(Arrowhead::for_end(helix, false, style).is_none());
    style.arrowheads.helices = true;
    assert!(Arrowhead::for_end(helix, false, style).is_some());
    style.helix_cylinder.mode = HelixMode::Straight;
    assert!(Arrowhead::for_end(helix, false, style).is_none());
}

#[test]
fn dna_cartoon_uses_chain_runs_and_orients_each_base() {
    let (backbone, mol) = trace(DNA);
    let edge = usize::from(SAMPLES);
    assert_eq!(backbone.spans.len(), 22 * edge);
    assert_eq!(backbone.rings.len(), 22 * edge + 2);
    assert_eq!(backbone.bases.len(), 24);
    assert!(backbone.spans.iter().all(|span| span.nucleic));
    assert_ne!(
        backbone.spans[11 * edge - 1].first_ring + 1,
        backbone.spans[11 * edge].first_ring
    );
    for base in &backbone.bases {
        let anchor = backbone.anchors[index(base.owner)].unwrap();
        let [stem_start, stem_end] = base.stem.unwrap();
        let [bottom, top] = base.plate.unwrap();
        assert_eq!(mol.atoms[anchor].name, "C4'");
        let delta = sub(stem_start.center, mol.atoms[anchor].pos);
        assert!(dot(delta, delta) < 1e-10);
        let glycosidic = mol
            .atoms
            .iter()
            .find(|atom| {
                atom.residue_key == base.owner
                    && atom.name
                        == if matches!(atom.residue_name.as_str(), "DA" | "DG") {
                            "N9"
                        } else {
                            "N1"
                        }
            })
            .unwrap();
        let delta = sub(stem_end.center, glycosidic.pos);
        assert!(dot(delta, delta) < 1e-10);
        let normal = unit(sub(top.center, bottom.center)).unwrap();
        let center = scale(add(bottom.center, top.center), 0.5);
        assert!(dot(bottom.right, sub(center, stem_end.center)) > 0.0);
        assert!(dot(normal, cross(bottom.right, bottom.up)) > 0.999);
        for atom in mol.atoms.iter().filter(|atom| {
            atom.residue_key == base.owner
                && matches!(atom.name.as_str(), "N1" | "C4" | "C5" | "C6")
        }) {
            assert!(dot(normal, sub(atom.pos, center)).abs() < 0.3);
        }
    }
}

#[test]
fn dna_base_plate_does_not_mix_alternate_conformers() {
    let mut input = String::new();
    for line in DNA.lines() {
        let mut row = line.to_owned();
        if row.starts_with("ATOM  ")
            && &row[21..26] == "A   1"
            && matches!(row[12..16].trim(), "N1" | "C2" | "N3" | "C4" | "C5" | "C6")
        {
            let alt = if row[12..16].trim() == "C6" { "B" } else { "A" };
            row.replace_range(16..17, alt);
        }
        input.push_str(&row);
        input.push('\n');
    }
    let (backbone, _) = trace(&input);
    let first = &backbone.bases[0];
    assert_eq!(first.owner.get(), 1);
    assert!(first.stem.is_some());
    assert!(first.plate.is_none());
    assert_eq!(
        backbone
            .bases
            .iter()
            .filter(|base| base.plate.is_some())
            .count(),
        23
    );
}

#[test]
fn sparse_nucleic_cartoon_prefers_sugar_and_does_not_cross_ter_or_numbering_gaps() {
    use std::fmt::Write as _;

    let mut input = String::new();
    for (serial, name, element, residue, x) in [
        (1, "P", "P", 1, -2.0),
        (2, "C4*", "C", 1, 0.0),
        (3, "P", "P", 2, 5.0),
        (4, "C4'", "C", 3, 10.0),
        (5, "C4'", "C", 5, 15.0),
        (6, "C4'", "C", 6, 20.0),
    ] {
        if serial == 4 {
            input.push_str("TER\n");
        }
        writeln!(
            input,
            "ATOM  {serial:5} {name:^4}   A A{residue:4}    {x:8.3}{:8.3}{:8.3}  1.00 10.00          {element:>2}",
            0.0, 0.0
        ).unwrap();
    }
    let (backbone, mol) = trace(&input);
    assert_eq!(backbone.anchors[0], Some(1));
    assert_eq!(backbone.anchors[1], Some(2));
    let edge = usize::from(SAMPLES);
    assert_eq!(backbone.spans.len(), 2 * edge);
    let style = crate::scene::Style {
        cartoon: true,
        ..Default::default()
    };
    let sweeps = crate::render_data::sweeps(&backbone, &mol, &style).unwrap();
    assert_eq!(sweeps[edge - 1].caps, 2);
    assert_eq!(sweeps[edge].caps, 1);
    assert_eq!(sweeps.len(), 2 * edge);
    assert!(backbone.bases.is_empty());
}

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
        assert!(backbone.rings.iter().any(|ring| ring.putty_radius < 0.3));
        assert!(backbone.rings.iter().any(|ring| ring.putty_radius > 0.5));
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

#[test]
fn protein_sampling_changes_span_density_and_keeps_residue_boundaries() {
    let text = [
        atom(1, 1, ' ', "CA", ' ', 0.0),
        atom(2, 2, ' ', "CA", ' ', 3.8),
        "TER\n".into(),
        atom(3, 3, ' ', "CA", ' ', 7.6),
        atom(4, 4, ' ', "CA", ' ', 11.4),
    ]
    .concat();
    let imported = import_text(ImportFormat::Pdb, &text).unwrap();
    let structure = &imported.structures()[0];
    let mol = Molecule::from_structure(structure, 0, "two runs");
    for longitudinal in [4, 8, 14, 24] {
        let mut style = CartoonStyle::default();
        style.sampling.longitudinal = longitudinal;
        let backbone =
            Backbone::build_styled_frame(structure, 0, &structure.frames()[0], &mol, None, style)
                .unwrap();
        let samples = usize::from(longitudinal);
        assert_eq!(backbone.spans.len(), 2 * samples);
        assert_eq!(backbone.rings.len(), 2 * (samples + 1));
        for (owner, spans) in (1..=4).zip(backbone.spans.chunks_exact(samples / 2)) {
            assert!(spans.iter().all(|span| span.owner.get() == owner));
        }
        assert_eq!(backbone.spans[samples].first_ring, samples + 1);
        assert!((backbone.rings[samples / 2].center[0] - 1.9).abs() < 1e-6);
        assert!(backbone.cartoon_rings.is_empty());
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

#[test]
fn putty_radii_use_active_frame_and_respect_missing_values_and_chain_breaks() {
    use crate::{render_data::sweeps, scene::Style};

    let models = [
        [Some("  0.00"), None, Some(" 80.00"), Some(" 40.00")],
        [Some(" 80.00"), None, Some("  0.00"), Some(" 40.00")],
        [Some(" 10.00"); 4],
        [None; 4],
    ];
    let mut input = String::new();
    for (model, values) in (1..).zip(models) {
        use std::fmt::Write as _;
        writeln!(input, "MODEL     {model:4}").unwrap();
        for (i, (number, x, value)) in (1..)
            .zip([0.0, 3.8, 7.6, 11.4])
            .zip(values)
            .map(|((number, x), value)| (number, x, value))
            .enumerate()
        {
            if number == 3 {
                input.push_str("TER\n");
            }
            let mut row = atom(i + 1, number, ' ', "CA", ' ', x);
            row.replace_range(60..66, value.unwrap_or("      "));
            input.push_str(&row);
        }
        input.push_str("ENDMDL\n");
    }
    let import = import_text(ImportFormat::Pdb, &input).unwrap();
    let structure = &import.structures()[0];
    for (frame, expected) in [
        [0.2, 0.4, 0.6, 0.4],
        [0.6, 0.4, 0.2, 0.4],
        [0.4; 4],
        [0.4; 4],
    ]
    .into_iter()
    .enumerate()
    {
        let mol = Molecule::from_structure(structure, frame, "putty trace");
        let backbone = Backbone::build(structure, frame, &mol).unwrap();
        let style = Style {
            cartoon: true,
            ribbon: true,
            putty: true,
            ..Style::default()
        };
        let spans = sweeps(&backbone, &mol, &style).unwrap();
        let edge = usize::from(SAMPLES);
        assert_eq!(spans.len(), 2 * edge);
        assert_eq!(spans[edge - 1].caps, 2);
        assert_eq!(spans[edge].caps, 1);
        for (ring, expected) in [
            spans[0].rings[0],
            spans[edge - 1].rings[1],
            spans[edge].rings[0],
            spans[2 * edge - 1].rings[1],
        ]
        .into_iter()
        .zip(expected)
        {
            assert!(ring.radii.iter().all(|r| (r - expected).abs() < 1e-6));
        }
        let middle = spans[edge / 2].rings[0].radii[0];
        assert!((middle - f32::midpoint(expected[0], expected[1])).abs() < 1e-6);
        assert_eq!([spans[0].id, spans[edge].id], [5, 7]);
    }
}

#[test]
fn putty_mapping_uses_occupancy_and_signed_charge_with_an_explicit_range() {
    use crate::scalar_color::ScalarField;

    let mut input = String::new();
    let occupancies = ["  0.00", "  0.50", "  1.00", "      "];
    for (i, (x, occupancy)) in [0.0, 3.8, 7.6, 11.4]
        .into_iter()
        .zip(occupancies)
        .enumerate()
    {
        let mut row = atom(i + 1, i32::try_from(i + 1).unwrap(), ' ', "CA", ' ', x);
        row.replace_range(54..60, occupancy);
        input.push_str(&row);
    }
    let mut style = PuttyStyle {
        attribute: ScalarField::Occupancy,
        radius_range: [0.25, 1.25],
        power: 2.0,
    };
    let occupancy = import_text(ImportFormat::Pdb, &input).unwrap();
    let structure = &occupancy.structures()[0];
    let mol = Molecule::from_structure(structure, 0, "occupancy");
    let backbone = Backbone::build_styled_frame(
        structure,
        0,
        &structure.frames()[0],
        &mol,
        None,
        CartoonStyle {
            putty: style,
            ..CartoonStyle::default()
        },
    )
    .unwrap();
    let radii = backbone
        .rings
        .iter()
        .step_by(usize::from(SAMPLES))
        .map(|ring| ring.putty_radius);
    for (radius, expected) in radii.zip([0.25, 0.50, 1.25, 0.75]) {
        assert!((radius - expected).abs() < 1e-6);
    }
    assert!(backbone.cartoon_rings.is_empty());

    let charge = import_text(
        ImportFormat::Pqr,
        concat!(
            "ATOM 1 CA ALA A 1 0.0 0.0 0.0 -0.75 1.7\n",
            "ATOM 2 CA ALA A 2 3.8 0.0 0.0 0.00 1.7\n",
            "ATOM 3 CA ALA A 3 7.6 0.0 0.0 0.75 1.7\n"
        ),
    )
    .unwrap();
    let structure = &charge.structures()[0];
    style.attribute = ScalarField::PartialCharge;
    let radii = putty_anchor_radii(
        &[Some(0), Some(1), Some(2)],
        structure,
        &structure.frames()[0],
        style,
    );
    assert_eq!(radii.len(), 3);
    for (radius, expected) in radii.into_iter().zip([0.25, 0.50, 1.25]) {
        assert!((radius - expected).abs() < 1e-6);
    }
}

#[test]
fn cartoon_style_changes_protein_profiles_without_moving_ribbon_and_putty() {
    let import = import_text(ImportFormat::Pdb, CRAMBIN_PDB).unwrap();
    let structure = &import.structures()[0];
    let molecule = Molecule::from_structure(structure, 0, "1CRN");
    let baseline = Backbone::build(structure, 0, &molecule).unwrap();
    let style = CartoonStyle {
        oval_length: 1.2,
        oval_width: 0.4,
        rect_length: 1.0,
        rect_width: 0.2,
        loop_radius: 0.12,
        fancy_sheets: false,
        ..CartoonStyle::default()
    };
    let custom =
        Backbone::build_styled_frame(structure, 0, &structure.frames()[0], &molecule, None, style)
            .unwrap();
    assert_eq!(custom.cartoon_rings.len(), baseline.rings.len());
    for (old, ring) in baseline.rings.iter().zip(&custom.rings) {
        assert_eq!(ring.center.map(f32::to_bits), old.center.map(f32::to_bits));
        assert_eq!(ring.putty_radius.to_bits(), old.putty_radius.to_bits());
        assert_eq!(ring.radii.map(f32::to_bits), old.radii.map(f32::to_bits));
    }
    let custom_rings = &custom.cartoon_rings;
    let has_profile = |radii: [f32; 2], rectangularity: f32| {
        custom_rings.iter().any(|r| {
            r.radii.map(f32::to_bits) == radii.map(f32::to_bits)
                && r.rectangularity.to_bits() == rectangularity.to_bits()
        })
    };
    assert!(has_profile([1.2, 0.4], 0.0));
    assert!(has_profile([0.12, 0.12], 0.0));
    assert!(has_profile([1.0, 0.2], 1.0));
    assert!(custom_rings.iter().all(|ring| ring.radii[0] <= 1.2));
    assert!(custom_rings.iter().zip(&baseline.rings).any(|(r, old)| {
        r.rectangularity > 0.9 && dot(sub(r.center, old.center), sub(r.center, old.center)) > 0.01
    }));
    let rounded_style = CartoonStyle {
        rectangular_sheets: false,
        ..style
    };
    let rounded = Backbone::build_styled_frame(
        structure,
        0,
        &structure.frames()[0],
        &molecule,
        None,
        rounded_style,
    )
    .unwrap();
    for (rounded, rectangular) in rounded.cartoon_rings.iter().zip(custom_rings) {
        assert_eq!(rounded.rectangularity.to_bits(), 0.0_f32.to_bits());
        assert_eq!(
            rounded.center.map(f32::to_bits),
            rectangular.center.map(f32::to_bits)
        );
    }
    assert!(
        custom_rings
            .iter()
            .zip(&baseline.rings)
            .any(|(r, old)| { r.radii[0] > 1.1 && dot(r.right, old.right) < 0.99 })
    );
}

#[test]
fn round_helix_ribbon_tracks_the_axis_without_replacing_shared_backbone_rings() {
    let import = import_text(ImportFormat::Pdb, CRAMBIN_PDB).unwrap();
    let structure = &import.structures()[0];
    let mol = Molecule::from_structure(structure, 0, "1CRN");
    let backbone = Backbone::build(structure, 0, &mol).unwrap();
    let anchor = |i: usize| mol.atoms[backbone.anchors[i].unwrap()].pos;
    // Compare the middle of the first annotated helix, residues 7–19.
    let samples = usize::from(SAMPLES);
    let helix = 6..=18;
    let ring = 12 * samples + samples / 2;
    let round = backbone.cartoon_rings[ring];
    let shared = backbone.rings[ring];
    let same_helix = |i, j| helix.contains(&i) && helix.contains(&j);
    let edges = backbone.anchors.len() - 1;
    let a = round_helix_axis(12, edges, anchor, same_helix).unwrap();
    let b = round_helix_axis(13, edges, anchor, same_helix).unwrap();
    let axis = unit(add(a, b)).unwrap();
    assert!(dot(axis, round.up).abs() < 1e-5);
    assert!(dot(axis, round.right).abs() > 0.1);
    let offset = sub(round.center, shared.center);
    assert!(dot(offset, offset) > 0.01);
    assert!(
        backbone.cartoon_rings[6 * samples..18 * samples]
            .windows(2)
            .all(|pair| dot(pair[0].right, pair[1].right) > 0.0)
    );
    for i in helix {
        assert_eq!(
            backbone.cartoon_rings[i * samples].center.map(f32::to_bits),
            anchor(i).map(f32::to_bits)
        );
    }
}

#[test]
fn helix_cylinders_use_the_helix_axis_and_keep_residue_spans() {
    let import = import_text(ImportFormat::Pdb, CRAMBIN_PDB).unwrap();
    let structure = &import.structures()[0];
    let molecule = Molecule::from_structure(structure, 0, "1CRN");
    let baseline = Backbone::build(structure, 0, &molecule).unwrap();
    let build = |mode| {
        let mut style = CartoonStyle::default();
        style.helix_cylinder.mode = mode;
        style.helix_cylinder.radius = 1.6;
        Backbone::build_styled_frame(structure, 0, &structure.frames()[0], &molecule, None, style)
            .unwrap()
    };
    let curved = build(HelixMode::Curved);
    let straight = build(HelixMode::Straight);
    // In 1CRN, the annotated first helix spans residues 7–19.
    let samples = usize::from(SAMPLES);
    let helix = 6 * samples..=18 * samples;
    let start = straight.cartoon_rings[*helix.start()].center;
    let end = straight.cartoon_rings[*helix.end()].center;
    let direction = unit(sub(end, start)).unwrap();
    let distance_to_axis = |ring: &Ring| {
        let perpendicular = cross(sub(ring.center, start), direction);
        dot(perpendicular, perpendicular)
    };
    assert!(
        straight.cartoon_rings[helix.clone()].iter().all(|ring| {
            distance_to_axis(ring) < 1e-9 && dot(direction, ring.right).abs() < 1e-5
        })
    );
    let first = *helix.start();
    let end = *helix.end();
    for (mode, backbone) in [
        (HelixMode::Curved, &curved),
        (HelixMode::Straight, &straight),
    ] {
        let mut style = crate::scene::Style {
            cartoon: true,
            ..Default::default()
        };
        let cartoon = &mut style.representation_styles.cartoon;
        cartoon.helix_cylinder = HelixCylinder { mode, radius: 1.6 };
        let loop_radius = cartoon.loop_radius;
        let sweeps = crate::render_data::sweeps(backbone, &molecule, &style).unwrap();
        let tube = &sweeps[first..end];
        assert!(tube.iter().all(|sweep| {
            sweep.hollow
                && sweep
                    .rings
                    .iter()
                    .all(|ring| ring.radii.map(f32::to_bits) == [1.6_f32.to_bits(); 2])
        }));
        assert_eq!(tube.first().unwrap().caps, 1);
        assert_eq!(tube.last().unwrap().caps, 2);
        assert!(tube[1..tube.len() - 1].iter().all(|sweep| sweep.caps == 0));
        for (sweep, ring) in [(&sweeps[first - 1], 1), (&sweeps[end], 0)] {
            assert!(!sweep.hollow);
            assert_eq!(
                sweep.rings[ring].radii.map(f32::to_bits),
                [loop_radius.to_bits(); 2]
            );
        }
    }
    assert!(
        curved.cartoon_rings[helix.clone()]
            .iter()
            .any(|ring| distance_to_axis(ring) > 0.02)
    );
    assert!(
        baseline.rings[helix]
            .iter()
            .any(|ring| distance_to_axis(ring) > 1.0)
    );
    assert_eq!(straight.spans.len(), baseline.spans.len());
    assert!(
        straight
            .spans
            .iter()
            .zip(&baseline.spans)
            .all(|(custom, original)| {
                custom.owner == original.owner && custom.first_ring == original.first_ring
            })
    );
    assert_eq!(
        straight.cartoon_rings[0].center.map(f32::to_bits),
        baseline.rings[0].center.map(f32::to_bits)
    );
}
