//! Standard DNA and RNA cartoon controls, from the active coordinate frame.

use std::collections::{BTreeMap, HashSet};

use axmol_core::Atom;

use super::{
    Backbone, CoordinateFrame, MAX_SPANS, Molecule, Point, Residue, ResidueKey, Ring, SAMPLES,
    Span, Topology, add, adjacent, cross, dot, index, perpendicular, sample, scale, sequence,
    sort_chain, spline_tangent, sub, transported_right, unit,
};

const PURINE: [&str; 9] = ["N9", "C8", "N7", "C5", "C6", "N1", "C2", "N3", "C4"];
const PYRIMIDINE: [&str; 6] = ["N1", "C2", "N3", "C4", "C5", "C6"];
const ATOM_NAMES: [(&str, u8); 12] = [
    ("C4'", 6),
    ("P", 15),
    ("O3'", 8),
    ("N9", 7),
    ("C8", 6),
    ("N7", 7),
    ("C5", 6),
    ("C6", 6),
    ("N1", 7),
    ("C2", 6),
    ("N3", 7),
    ("C4", 6),
];

pub struct Base {
    pub owner: ResidueKey,
    pub stem: Option<[Ring; 2]>,
    pub plate: Option<[Ring; 2]>,
}

#[derive(Clone, Copy)]
struct Guide<'a> {
    anchor: usize,
    atoms: [Option<usize>; ATOM_NAMES.len()],
    alt: Option<&'a str>,
}

impl Guide<'_> {
    fn position(self, mol: &Molecule) -> Point {
        mol.atoms[self.anchor].pos
    }
}

pub(super) fn append(
    backbone: &mut Backbone,
    topology: &Topology,
    frame: &CoordinateFrame,
    mol: &Molecule,
    terminations: &HashSet<ResidueKey>,
    bonds: &HashSet<(usize, usize)>,
) -> Result<(), String> {
    let mut chains = BTreeMap::<_, Vec<_>>::new();
    let mut bases = vec![None; topology.residues().len()];
    for residue in topology.residues() {
        let name = residue.name().to_ascii_uppercase();
        let names: &[_] = match name.strip_prefix('D').unwrap_or(&name) {
            "A" | "G" | "I" => &PURINE,
            "C" | "T" | "U" => &PYRIMIDINE,
            _ => continue,
        };
        bases[index(residue.key())] = Some(names);
        chains.entry(residue.chain()).or_default().push(residue);
    }
    if chains.is_empty() {
        return Ok(());
    }
    let mut slots = vec![Vec::new(); bases.len()];
    for (slot, atom) in topology.atoms().iter().enumerate() {
        let residue = index(atom.residue());
        if bases[residue].is_some()
            && mol.atoms[slot].present
            && let Some(kind) = ATOM_NAMES.iter().position(|&(name, element)| {
                let atom_name = atom.name();
                let matches_name = atom_name == name
                    || name
                        .strip_suffix('\'')
                        .zip(atom_name.strip_suffix('*'))
                        .is_some_and(|(left, right)| left == right);
                matches_name && atom.element().atomic_number() == Some(element)
            })
        {
            slots[residue].push((kind, slot, atom));
        }
    }
    for residues in chains.values_mut() {
        let label = sort_chain(residues);
        let mut run = Vec::new();
        for &residue in residues.iter() {
            let owner = residue.key();
            let slot = index(owner);
            let Some(guide) = choose_guide(&slots[slot], topology, frame) else {
                append_run(backbone, &run, mol)?;
                run.clear();
                continue;
            };
            if let Some(&(previous, first)) = run.last()
                && (terminations.contains(&previous.key())
                    || !continuous(previous, first, residue, guide, label, bonds, mol))
            {
                append_run(backbone, &run, mol)?;
                run.clear();
            }
            backbone.anchors[slot] = Some(guide.anchor);
            let base = make_base(owner, guide, bases[slot].unwrap_or_default(), mol);
            if base.stem.is_some() || base.plate.is_some() {
                if backbone.bases.len() == MAX_SPANS / 2 {
                    return Err("nucleic cartoon exceeds the base geometry budget".into());
                }
                backbone.bases.push(base);
            }
            run.push((residue, guide));
        }
        append_run(backbone, &run, mol)?;
    }
    Ok(())
}

fn choose_guide<'a>(
    slots: &[(usize, usize, &'a Atom)],
    topology: &Topology,
    frame: &CoordinateFrame,
) -> Option<Guide<'a>> {
    let mut variants = BTreeMap::new();
    for &(kind, slot, atom) in slots {
        let atoms = variants
            .entry(atom.alternate_location())
            .or_insert([None; ATOM_NAMES.len()]);
        atoms[kind].get_or_insert(slot);
    }
    let shared = variants.get(&None).copied().unwrap_or_default();
    let mut best = None;
    let mut best_score = None;
    for (&alt, slots) in &variants {
        let atoms = std::array::from_fn(|kind| slots[kind].or(shared[kind]));
        let Some(anchor) = atoms[0].or(atoms[1]) else {
            continue;
        };
        let occupancy = atoms.iter().flatten().map(|&slot| {
            topology
                .atom_index(topology.atoms()[slot].key())
                .and_then(|i| frame.occupancy(i))
                .unwrap_or(1.0)
        });
        let score = (
            atoms[0].is_some(),
            atoms.iter().flatten().count(),
            occupancy.sum::<f32>(),
        );
        if best_score.is_none_or(|best| score > best) {
            best = Some(Guide { anchor, atoms, alt });
            best_score = Some(score);
        }
    }
    best
}

fn continuous(
    previous: &Residue,
    a: Guide<'_>,
    next: &Residue,
    b: Guide<'_>,
    label: bool,
    bonds: &HashSet<(usize, usize)>,
    mol: &Molecule,
) -> bool {
    if let (Some(a), Some(b)) = (a.alt, b.alt)
        && a != b
    {
        return false;
    }
    let sequence_a = sequence(previous, label);
    let sequence_b = sequence(next, label);
    if sequence_a.0.is_some() && sequence_b.0.is_some() && !adjacent(sequence_a, sequence_b) {
        return false;
    }
    let edge = sub(a.position(mol), b.position(mol));
    if !(0.25..=81.0).contains(&dot(edge, edge)) {
        return false;
    }
    match (a.atoms[2], b.atoms[1]) {
        (Some(o), Some(p)) => {
            let bond = sub(mol.atoms[o].pos, mol.atoms[p].pos);
            bonds.contains(&(o.min(p), o.max(p)))
                || (adjacent(sequence_a, sequence_b) && (0.81..=4.84).contains(&dot(bond, bond)))
        }
        _ => adjacent(sequence_a, sequence_b) && (4.0..=64.0).contains(&dot(edge, edge)),
    }
}

fn append_run(
    backbone: &mut Backbone,
    run: &[(&Residue, Guide<'_>)],
    mol: &Molecule,
) -> Result<(), String> {
    let edges = run.len().saturating_sub(1);
    if edges > (MAX_SPANS - backbone.spans.len()) / usize::from(SAMPLES) {
        return Err(format!(
            "polymer backbone exceeds {MAX_SPANS} sampled spans"
        ));
    }
    let position = |i: usize| run[i].1.position(mol);
    let mut previous_frame = None;
    for i in 0..edges {
        let start = position(i);
        let end = position(i + 1);
        let tangents = [
            spline_tangent((i > 0).then(|| position(i - 1)), start, end),
            scale(
                spline_tangent((i + 2 < run.len()).then(|| position(i + 2)), end, start),
                -1.0,
            ),
        ];
        let last_step = if i + 1 == edges { SAMPLES } else { SAMPLES - 1 };
        for step in 0..=last_step {
            let t = f32::from(step) / f32::from(SAMPLES);
            let (center, tangent) = sample([start, end], tangents, t);
            let right = transported_right(tangent, previous_frame, None);
            let up = cross(tangent, right);
            previous_frame = Some((tangent, right));
            if step < SAMPLES {
                backbone.spans.push(Span {
                    first_ring: backbone.rings.len(),
                    owner: run[i + usize::from(step >= SAMPLES / 2)].0.key(),
                    trace_only: false,
                    nucleic: true,
                    helix_tube: false,
                });
            }
            backbone.rings.push(Ring {
                center,
                right,
                up,
                radii: [0.28; 2],
                ..Ring::default()
            });
        }
    }
    Ok(())
}

fn make_base(owner: ResidueKey, guide: Guide<'_>, names: &[&str], mol: &Molecule) -> Base {
    let position = |name: &str| {
        let kind = ATOM_NAMES
            .iter()
            .position(|&(candidate, _)| candidate == name)?;
        Some(mol.atoms[guide.atoms[kind]?].pos)
    };
    let stem = names.first().and_then(|&name| {
        let start = guide.position(mol);
        let end = position(name)?;
        let axis = unit(sub(end, start))?;
        let right = perpendicular(axis);
        let up = cross(axis, right);
        Some([start, end].map(|center| Ring {
            center,
            right,
            up,
            radii: [0.18; 2],
            ..Ring::default()
        }))
    });
    let points: Option<Vec<_>> = names.iter().map(|name| position(name)).collect();
    Base {
        owner,
        stem,
        plate: points.as_deref().and_then(plate),
    }
}

fn plate(points: &[Point]) -> Option<[Ring; 2]> {
    let first = *points.first()?;
    let weight = if points.len() == PURINE.len() {
        1.0 / 9.0
    } else {
        1.0 / 6.0
    };
    let center = points
        .iter()
        .copied()
        .fold([0.0; 3], |center, point| add(center, scale(point, weight)));
    let normal = unit(
        points
            .iter()
            .copied()
            .zip(points.iter().copied().cycle().skip(1))
            .fold([0.0; 3], |sum, (a, b)| {
                add(sum, cross(sub(a, center), sub(b, center)))
            }),
    )?;
    let axis = sub(center, first);
    let right = unit(sub(axis, scale(normal, dot(axis, normal))))?;
    let up = cross(normal, right);
    let radii = [right, up].map(|axis| {
        points
            .iter()
            .map(|&point| dot(sub(point, center), axis).abs())
            .fold(0.0, f32::max)
            .max(0.25)
            + 0.12
    });
    Some([-0.16, 0.16].map(|height| Ring {
        center: add(center, scale(normal, height)),
        right,
        up,
        radii,
        ..Ring::default()
    }))
}
