//! Polymer backbone controls in angstroms. The viewport extrudes these on the GPU.

pub mod dssp;
mod nucleic;
pub mod property_color;
pub mod surface_fields;

use std::collections::{BTreeMap, HashSet};

use axmol_core::{
    Atom, AtomIndex, BondKind, ChainKey, CoordinateFrame, Residue, ResidueKey, Topology,
};
use axmol_io::{ImportedStructure, SecondaryStructureKind};

use crate::{
    render_data::Point,
    residue_class::is_protein_residue,
    scalar_color::normalized_fraction,
    scene::{BackboneSampling, CartoonStyle, HelixMode, HelixProfile, Molecule, PuttyStyle},
};

const SAMPLES: u16 = BackboneSampling::DEFAULT_LONGITUDINAL;
const MAX_SPANS: usize = 250_000;

#[derive(Clone, Copy, Debug, Default)]
pub struct Ring {
    pub center: Point,
    pub right: Point,
    pub up: Point,
    pub radii: [f32; 2],
    pub putty_radius: f32,
    pub rectangularity: f32,
    // Positive blends toward rounded corners, negative toward raised edges.
    pub helix_profile: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Span {
    pub first_ring: usize,
    pub owner: ResidueKey,
    pub trace_only: bool,
    pub nucleic: bool,
    pub helix_tube: bool,
}

#[derive(Default)]
pub struct Backbone {
    pub rings: Vec<Ring>,
    pub cartoon_rings: Vec<Ring>,
    pub spans: Vec<Span>,
    pub anchors: Vec<Option<usize>>,
    pub bases: Vec<nucleic::Base>,
}

#[derive(Clone, Copy)]
struct Guide<'a> {
    ca: usize,
    n: Option<usize>,
    c: Option<usize>,
    o: Option<usize>,
    alt: Option<&'a str>,
}

impl Guide<'_> {
    fn trace_only(self) -> bool {
        self.n.is_none()
    }

    fn orientation(self, mol: &Molecule) -> Option<Point> {
        self.c.and_then(|c| {
            self.o
                .map(|o| sub(mol.atoms[o].pos, mol.atoms[c].pos))
                .or_else(|| {
                    self.n
                        .map(|n| sub(mol.atoms[n].pos, mol.atoms[self.ca].pos))
                })
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Annotation {
    kind: SecondaryStructureKind,
    segment: usize,
    last: bool,
}

impl Backbone {
    #[cfg(test)]
    pub fn build(
        structure: &ImportedStructure,
        frame: usize,
        mol: &Molecule,
    ) -> Result<Self, String> {
        Self::build_frame(structure, frame, &structure.frames()[frame], mol, None)
    }

    pub fn build_frame(
        structure: &ImportedStructure,
        frame_index: usize,
        frame_data: &CoordinateFrame,
        mol: &Molecule,
        dssp: Option<&dssp::Assignment>,
    ) -> Result<Self, String> {
        Self::build_styled_frame(
            structure,
            frame_index,
            frame_data,
            mol,
            dssp,
            CartoonStyle::default(),
        )
    }

    pub fn build_styled_frame(
        structure: &ImportedStructure,
        frame: usize,
        frame_data: &CoordinateFrame,
        mol: &Molecule,
        dssp: Option<&dssp::Assignment>,
        style: CartoonStyle,
    ) -> Result<Self, String> {
        if !style.putty.valid() {
            return Err("invalid Putty radius range or power".into());
        }
        if !BackboneSampling::valid_longitudinal(style.sampling.longitudinal) {
            return Err("protein backbone samples must be an even integer from 4 to 24".into());
        }
        let topology = structure.topology();
        let mut backbone = Self {
            anchors: vec![None; topology.residues().len()],
            ..Default::default()
        };
        let atom_slots = protein_atom_slots(topology);
        let mut shapes = vec![None; topology.residues().len()];
        if let Some(assignment) = dssp {
            assignment.annotate(&mut shapes);
        } else {
            for (segment, annotation) in structure.secondary_structure().iter().enumerate() {
                for &key in &annotation.residues {
                    // First source annotation wins if ranges overlap.
                    shapes[index(key)].get_or_insert(Annotation {
                        kind: annotation.kind,
                        segment,
                        last: annotation.residues.last() == Some(&key),
                    });
                }
            }
        }
        let terminations: HashSet<_> = structure
            .chain_terminations(frame)
            .iter()
            .copied()
            .collect();
        let bonds: HashSet<_> = topology
            .bonds()
            .iter()
            .filter_map(|bond| {
                if !matches!(bond.kind(), BondKind::Covalent) {
                    return None;
                }
                let a = topology.atom_index(bond.atom_a())?.get();
                let b = topology.atom_index(bond.atom_b())?.get();
                Some((a.min(b), a.max(b)))
            })
            .collect();
        let mut guides = vec![None; topology.residues().len()];
        let mut chains = protein_chains(topology);
        for residues in chains.values() {
            for residue in residues {
                let slot = index(residue.key());
                guides[slot] = dssp
                    .and_then(|_| choose_guide(&atom_slots[slot], frame_data, true))
                    .or_else(|| choose_guide(&atom_slots[slot], frame_data, false));
                backbone.anchors[slot] = guides[slot].map(|guide| guide.ca);
            }
        }
        let putty = putty_anchor_radii(&backbone.anchors, structure, frame_data, style.putty);
        let style = CartoonStyle {
            putty: PuttyStyle::default(),
            ..style
        };
        for residues in chains.values_mut() {
            let label = sort_chain(residues);
            let mut run = Vec::new();
            for &residue in residues.iter() {
                let key = residue.key();
                let Some(guide) = guides[index(key)] else {
                    backbone.append_run(&run, mol, &shapes, &putty, style)?;
                    run.clear();
                    continue;
                };
                if let Some(&(previous, first)) = run.last()
                    && (terminations.contains(&previous.key())
                        || !continuous(
                            first,
                            guide,
                            sequence(previous, label),
                            sequence(residue, label),
                            &bonds,
                            mol,
                        ))
                {
                    backbone.append_run(&run, mol, &shapes, &putty, style)?;
                    run.clear();
                }
                run.push((residue, guide));
            }
            backbone.append_run(&run, mol, &shapes, &putty, style)?;
        }
        nucleic::append(
            &mut backbone,
            topology,
            frame_data,
            mol,
            &terminations,
            &bonds,
        )?;
        Ok(backbone)
    }

    fn append_run(
        &mut self,
        run: &[(&Residue, Guide<'_>)],
        mol: &Molecule,
        shapes: &[Option<Annotation>],
        putty: &[f32],
        style: CartoonStyle,
    ) -> Result<(), String> {
        let edges = run.len().saturating_sub(1);
        if edges == 0 {
            return Ok(());
        }
        let samples = style.sampling.longitudinal;
        if edges > (MAX_SPANS - self.spans.len()) / usize::from(samples) {
            return Err(format!(
                "protein backbone exceeds {MAX_SPANS} spans at {samples} samples per Cα interval"
            ));
        }
        let first_span = self.spans.len();
        for i in 0..edges {
            for step in 0..samples {
                let owner = run[i + usize::from(step >= samples / 2)];
                self.spans.push(Span {
                    first_ring: self.rings.len() + i * usize::from(samples) + usize::from(step),
                    owner: owner.0.key(),
                    trace_only: owner.1.trace_only(),
                    nucleic: false,
                    helix_tube: false,
                });
            }
        }
        let baseline = CartoonStyle {
            sampling: style.sampling,
            ..CartoonStyle::default()
        };
        let spans = &mut self.spans[first_span..];
        sample_run(&mut self.rings, spans, run, mol, shapes, putty, baseline);
        if style != baseline {
            sample_run(
                &mut self.cartoon_rings,
                spans,
                run,
                mol,
                shapes,
                putty,
                style,
            );
        }
        Ok(())
    }
}

fn sample_run(
    rings: &mut Vec<Ring>,
    spans: &mut [Span],
    run: &[(&Residue, Guide<'_>)],
    mol: &Molecule,
    shapes: &[Option<Annotation>],
    putty: &[f32],
    style: CartoonStyle,
) {
    let edges = run.len() - 1;
    let samples = style.sampling.longitudinal;
    let anchor = |i: usize| mol.atoms[run[i].1.ca].pos;
    let shape = |i: usize| shapes[index(run[i].0.key())];
    let same_segment = |i, j| {
        shape(i)
            .zip(shape(j))
            .is_some_and(|(a, b)| a.segment == b.segment)
    };
    let mode = style.helix_cylinder.mode;
    let helix_anchors = helix_axes(run.len(), anchor, shape, mode);
    let axis = |i: usize| helix_anchors.get(i).copied().flatten();
    let position = |i: usize| {
        if let Some(anchor) = axis(i) {
            return anchor.center;
        }
        if style.flat_sheets
            && i > 0
            && i < edges
            && shape(i).is_some_and(|a| a.kind == SecondaryStructureKind::Strand)
            && same_segment(i - 1, i)
            && same_segment(i, i + 1)
        {
            return add(
                scale(anchor(i), 0.5),
                scale(add(anchor(i - 1), anchor(i + 1)), 0.25),
            );
        }
        anchor(i)
    };
    let helix_axis = |i| {
        if mode == HelixMode::Ribbon
            && style.round_helices
            && shape(i).is_some_and(|a| a.kind == SecondaryStructureKind::Helix)
        {
            round_helix_axis(i, edges, anchor, same_segment)
        } else {
            None
        }
    };
    let arrow_at = |i| {
        if i > 0 && same_segment(i - 1, i) {
            Arrowhead::for_end(shape(i), i == edges, style)
        } else {
            None
        }
    };
    let section = |i| section_weights(shape(i), style);
    let mut previous_frame = None;
    for (i, interval) in spans.chunks_exact_mut(usize::from(samples)).enumerate() {
        let tube = axis(i).is_some() && axis(i + 1).is_some() && same_segment(i, i + 1);
        for span in interval {
            span.helix_tube = tube;
        }
        let start = position(i);
        let end = position(i + 1);
        let putty_start = putty[index(run[i].0.key())];
        let putty_end = putty[index(run[i + 1].0.key())];
        let previous = (i > 0).then(|| position(i - 1));
        let next = (i + 2 < run.len()).then(|| position(i + 2));
        let tangents = segment_tangents([start, end], [previous, next], [axis(i), axis(i + 1)]);
        let helix_directions = [helix_axis(i), helix_axis(i + 1)];
        let [rect_start, profile_start] = section(i);
        let [rect_end, profile_end] = section(i + 1);
        let arrows = [arrow_at(i), arrow_at(i + 1)];
        let shoulder_sample = arrows
            .into_iter()
            .zip([0.0, 1.0])
            .find_map(|(arrow, offset)| arrow?.shoulder_sample(offset, samples));
        let last_step = if i + 1 == edges { samples } else { samples - 1 };
        for step in 0..=last_step {
            let t = shoulder_sample
                .filter(|&(sample, _)| sample == step)
                .map_or_else(|| sample_parameter(step, samples), |(_, exact)| exact);
            let (center, tangent) = sample([start, end], tangents, t);
            let owner = i + usize::from(step >= samples / 2);
            let hint = run[owner].1.orientation(mol);
            let transported = transported_right(tangent, previous_frame, hint);
            let right = round_helix_right(helix_directions, t, tangent, transported);
            let up = unit(cross(tangent, right)).unwrap_or_else(|| perpendicular(tangent));
            previous_frame = Some((tangent, right));
            // A shared ring at an anchor remains thin for a connecting loop.
            // The tube will use its own fixed radius at every ring.
            let radii = profile([shape(i), shape(i + 1)], arrows, t, style);
            rings.push(Ring {
                center,
                right,
                up,
                radii,
                putty_radius: (putty_end - putty_start).mul_add(t, putty_start),
                rectangularity: (rect_end - rect_start).mul_add(t, rect_start),
                helix_profile: (profile_end - profile_start).mul_add(t, profile_start),
            });
        }
    }
}

/// Interpolated rectangularity and signed weight of the detailed helix template.
fn section_weights(annotation: Option<Annotation>, style: CartoonStyle) -> [f32; 2] {
    match annotation.map(|annotation| annotation.kind) {
        Some(SecondaryStructureKind::Helix) if style.helix_cylinder.mode == HelixMode::Ribbon => {
            match style.helix_profile {
                HelixProfile::Oval => [0.0, 0.0],
                HelixProfile::Rectangle => [1.0, 0.0],
                HelixProfile::Rounded => [0.0, 1.0],
                HelixProfile::Dumbbell => [0.0, -1.0],
            }
        }
        Some(SecondaryStructureKind::Strand) if style.rectangular_sheets => [1.0, 0.0],
        _ => [0.0, 0.0],
    }
}

#[derive(Clone, Copy)]
struct HelixAnchor {
    center: Point,
    direction: Option<Point>,
}

fn segment_tangents(
    [start, end]: [Point; 2],
    [previous, next]: [Option<Point>; 2],
    axes: [Option<HelixAnchor>; 2],
) -> [Point; 2] {
    let mut tangents = [
        spline_tangent(previous, start, end),
        scale(spline_tangent(next, end, start), -1.0),
    ];
    for (tangent, anchor) in tangents.iter_mut().zip(axes) {
        if let Some(direction) = anchor.and_then(|anchor| anchor.direction) {
            let edge = sub(end, start);
            *tangent = scale(direction, dot(edge, edge).sqrt());
        }
    }
    tangents
}

fn helix_axes(
    count: usize,
    anchor: impl Fn(usize) -> Point,
    shape: impl Fn(usize) -> Option<Annotation>,
    mode: HelixMode,
) -> Vec<Option<HelixAnchor>> {
    if mode == HelixMode::Ribbon {
        return Vec::new();
    }
    let mut axes = vec![None; count];
    let mut first = 0;
    while first < count {
        let Some(annotation) = shape(first).filter(|a| a.kind == SecondaryStructureKind::Helix)
        else {
            first += 1;
            continue;
        };
        let end = (first + 1..count)
            .find(|&i| {
                !shape(i)
                    .is_some_and(|a| a.segment == annotation.segment && a.kind == annotation.kind)
            })
            .unwrap_or(count);
        if end - first > 1 {
            fit_helix_axis(&mut axes[first..end], |i| anchor(first + i), mode);
        }
        first = end;
    }
    axes
}

fn fit_helix_axis(
    axes: &mut [Option<HelixAnchor>],
    anchor: impl Fn(usize) -> Point,
    mode: HelixMode,
) {
    let count = axes.len();
    // Weighted four-residue centers suppress the radial oscillation of the Cα trace.
    let center = |i| {
        add(
            scale(add(anchor(i), anchor(i + 3)), 0.213),
            scale(add(anchor(i + 1), anchor(i + 2)), 0.287),
        )
    };
    if count < 5 || mode == HelixMode::Straight {
        let [start, end] = if count < 5 {
            [anchor(0), anchor(count - 1)]
        } else {
            [center(0), center(count - 4)]
        };
        let Some(direction) = unit(sub(end, start)) else {
            return;
        };
        let begin = dot(sub(anchor(0), start), direction);
        let finish = dot(sub(anchor(count - 1), start), direction);
        if finish - begin < 1e-4 {
            return;
        }
        #[expect(
            clippy::cast_precision_loss,
            reason = "span budget bounds the exact residue index"
        )]
        let step = (finish - begin) / (count - 1) as f32;
        let mut distance = begin;
        for point in axes {
            *point = Some(HelixAnchor {
                center: add(start, scale(direction, distance)),
                direction: Some(direction),
            });
            distance += step;
        }
    } else {
        let centers: Vec<_> = (0..=count - 4).map(center).collect();
        for (i, point) in axes.iter_mut().enumerate() {
            // Centers lie at half-residue positions. Extrapolate at the two ends.
            let left = i.saturating_sub(2).min(centers.len() - 2);
            let t = if i < 2 {
                [-1.5, -0.5][i]
            } else {
                const FRACTIONS: [f32; 3] = [0.5, 1.5, 2.5];
                FRACTIONS[i - left - 2]
            };
            *point = Some(HelixAnchor {
                center: add(
                    centers[left],
                    scale(sub(centers[left + 1], centers[left]), t),
                ),
                direction: if i == 0 || i + 1 == count {
                    unit(sub(centers[left + 1], centers[left]))
                } else {
                    None
                },
            });
        }
    }
}

fn round_helix_axis(
    i: usize,
    edges: usize,
    anchor: impl Fn(usize) -> Point,
    same_segment: impl Fn(usize, usize) -> bool,
) -> Option<Point> {
    let window = |intervals: usize| {
        let end = edges.checked_sub(intervals)?;
        (i.saturating_sub(intervals)..=i.min(end))
            .filter(|&j| same_segment(j, i) && same_segment(j + intervals, i))
            .min_by_key(|&j| (j * 2 + intervals).abs_diff(i * 2))
    };
    if let Some(j) = window(4) {
        // Difference between two overlapping four-residue weighted centers.
        let outer = sub(anchor(j + 4), anchor(j));
        let inner = sub(anchor(j + 3), anchor(j + 1));
        return unit(add(scale(outer, 0.213), scale(inner, 0.074)));
    }
    let j = window(3)?;
    unit(sub(anchor(j + 3), anchor(j)))
}

fn round_helix_right(
    directions: [Option<Point>; 2],
    t: f32,
    tangent: Point,
    transported: Point,
) -> Point {
    let (axis, weight) = match directions {
        [Some(a), Some(b)] => (add(scale(a, 1.0 - t), scale(b, t)), 1.0),
        [Some(a), None] => (a, 1.0 - t),
        [None, Some(b)] => (b, t),
        [None, None] => return transported,
    };
    let Some(across) = unit(cross(axis, tangent)) else {
        return transported;
    };
    let aligned = if dot(across, transported) < 0.0 {
        scale(across, -1.0)
    } else {
        across
    };
    unit(add(
        scale(transported, 1.0 - weight),
        scale(aligned, weight),
    ))
    .unwrap_or(transported)
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "validated radii are finite and bounded before conversion to f32"
)]
fn putty_anchor_radii(
    anchors: &[Option<usize>],
    structure: &ImportedStructure,
    frame: &CoordinateFrame,
    style: PuttyStyle,
) -> Vec<f32> {
    let topology = structure.topology();
    let values: Vec<_> = anchors
        .iter()
        .map(|slot| {
            slot.and_then(|slot| topology.atom_index(topology.atoms()[slot].key()))
                .and_then(|atom| style.attribute.value(structure, frame, atom))
        })
        .collect();
    let (min, max) = values
        .iter()
        .flatten()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(min, max), &value| {
            (min.min(value), max.max(value))
        });
    let [radius_min, radius_max] = style.radius_range;
    let linear = style.power.to_bits() == 1.0_f32.to_bits();
    let (start, width) =
        if style.radius_range.map(f32::to_bits) == PuttyStyle::DEFAULT_RANGE.map(f32::to_bits) {
            // Keep the original default calculation's decimal constants.
            (0.2, 0.4)
        } else {
            (
                f64::from(radius_min),
                f64::from(radius_max) - f64::from(radius_min),
            )
        };
    values
        .into_iter()
        .map(|value| match value {
            Some(value) if max > min => {
                let t = normalized_fraction(value, min, max);
                let t = if linear {
                    t
                } else {
                    t.powf(f64::from(style.power))
                };
                (start + width * t) as f32
            }
            _ => f32::midpoint(radius_min, radius_max),
        })
        .collect()
}

pub fn index(key: ResidueKey) -> usize {
    key.get() as usize - 1
}

fn sort_chain(residues: &mut [&Residue]) -> bool {
    let label = residues
        .iter()
        .all(|residue| sequence(residue, true).0.is_some());
    if label
        || residues
            .iter()
            .all(|residue| sequence(residue, false).0.is_some())
    {
        residues.sort_by_key(|residue| sequence(residue, label));
    }
    label
}

fn adjacent(
    a_sequence: (Option<i32>, Option<&str>),
    b_sequence: (Option<i32>, Option<&str>),
) -> bool {
    match (a_sequence, b_sequence) {
        ((Some(a), ins_a), (Some(b), ins_b)) => {
            (a == b && ins_a < ins_b) || a.checked_add(1) == Some(b)
        }
        _ => false,
    }
}

fn sequence(residue: &Residue, label: bool) -> (Option<i32>, Option<&str>) {
    let id = if label {
        residue.label_sequence()
    } else {
        residue.auth_sequence()
    };
    (
        id.and_then(axmol_core::ResidueNumber::numeric),
        residue.insertion_code(),
    )
}

fn protein_chains(topology: &Topology) -> BTreeMap<ChainKey, Vec<&Residue>> {
    let mut chains = BTreeMap::<_, Vec<_>>::new();
    for residue in topology
        .residues()
        .iter()
        .filter(|r| is_protein_residue(r.name()))
    {
        chains.entry(residue.chain()).or_default().push(residue);
    }
    chains
}

type BackboneAtom<'a> = (usize, AtomIndex, &'a Atom);

fn protein_atom_slots(topology: &Topology) -> Vec<Vec<BackboneAtom<'_>>> {
    let mut slots = vec![Vec::new(); topology.residues().len()];
    for atom in topology.atoms() {
        let kind = match (atom.name(), atom.element().atomic_number()) {
            ("N", Some(7)) => 0,
            ("CA", Some(6)) => 1,
            ("C", Some(6)) => 2,
            ("O", Some(8)) => 3,
            _ => continue,
        };
        if let Some(atom_slot) = topology.atom_index(atom.key()) {
            slots[index(atom.residue())].push((kind, atom_slot, atom));
        }
    }
    slots
}

fn choose_guide<'a>(
    slots: &[BackboneAtom<'a>],
    frame: &CoordinateFrame,
    require_complete: bool,
) -> Option<Guide<'a>> {
    let mut variants = BTreeMap::<Option<&str>, [Option<AtomIndex>; 4]>::new();
    let mut has_peptide_atoms = false;
    for &(kind, slot, atom) in slots {
        has_peptide_atoms |= kind == 0 || kind == 2;
        if frame.present().contains(slot) {
            variants.entry(atom.alternate_location()).or_default()[kind].get_or_insert(slot);
        }
    }
    let shared = variants.get(&None).copied().unwrap_or_default();
    let mut best = None;
    let mut best_score = f32::NEG_INFINITY;
    for (&alt, by_kind) in &variants {
        let [n, ca, c, o] = std::array::from_fn(|kind| by_kind[kind].or(shared[kind]));
        let Some(ca) = ca else { continue };
        if ((has_peptide_atoms || require_complete) && (n.is_none() || c.is_none()))
            || (require_complete && o.is_none())
        {
            continue;
        }
        let score = [n, Some(ca), c, require_complete.then_some(o).flatten()]
            .into_iter()
            .flatten()
            .map(|slot| frame.occupancy(slot).unwrap_or(1.0))
            .sum();
        if score > best_score {
            best_score = score;
            best = Some(Guide {
                ca: ca.get(),
                n: n.map(AtomIndex::get),
                c: c.map(AtomIndex::get),
                o: o.map(AtomIndex::get),
                alt,
            });
        }
    }
    best
}

fn continuous(
    a: Guide<'_>,
    b: Guide<'_>,
    a_sequence: (Option<i32>, Option<&str>),
    b_sequence: (Option<i32>, Option<&str>),
    bonds: &HashSet<(usize, usize)>,
    mol: &Molecule,
) -> bool {
    if let (Some(a), Some(b)) = (a.alt, b.alt)
        && a != b
    {
        return false;
    }
    let distance2 = |a: usize, b: usize| {
        let delta = sub(mol.atoms[a].pos, mol.atoms[b].pos);
        dot(delta, delta)
    };
    if !(0.04..=23.04).contains(&distance2(a.ca, b.ca)) {
        return false;
    }
    let adjacent = adjacent(a_sequence, b_sequence);
    match (a.c, b.n) {
        (Some(c), Some(n)) => {
            bonds.contains(&(c.min(n), c.max(n)))
                || (adjacent && (0.81..=3.61).contains(&distance2(c, n)))
        }
        (None, None) => adjacent && (4.0..=20.25).contains(&distance2(a.ca, b.ca)),
        _ => false,
    }
}

#[derive(Clone, Copy)]
struct Arrowhead {
    tip_at: f32,
    taper: f32,
    shoulder_width: f32,
    tip_width: f32,
}

impl Arrowhead {
    fn for_end(
        annotation: Option<Annotation>,
        terminal: bool,
        style: CartoonStyle,
    ) -> Option<Self> {
        let annotation = annotation.filter(|annotation| annotation.last)?;
        let width = match annotation.kind {
            SecondaryStructureKind::Strand if style.fancy_sheets => style.rect_length,
            SecondaryStructureKind::Helix
                if style.arrowheads.helices && style.helix_cylinder.mode == HelixMode::Ribbon =>
            {
                style.oval_length
            }
            _ => return None,
        };
        let scale = width / CartoonStyle::default().rect_length;
        let (tip_at, original_taper) = if terminal { (0.0, 0.375) } else { (0.5, 0.875) };
        Some(Self {
            tip_at,
            taper: original_taper * style.arrowheads.length,
            shoulder_width: 1.28 * scale * style.arrowheads.width,
            tip_width: 0.06 * scale,
        })
    }

    /// Place one interior sample at the widest point without moving the ownership boundary.
    fn shoulder_sample(self, offset: f32, samples: u16) -> Option<(u16, f32)> {
        let t = self.tip_at - self.taper + offset;
        let middle = samples / 2;
        let interior = if 0.0 < t && t < 0.5 {
            1..middle
        } else if 0.5 < t && t < 1.0 {
            (middle + 1)..samples
        } else {
            return None;
        };
        let closest = interior.min_by(|&a, &b| {
            (sample_parameter(a, samples) - t)
                .abs()
                .total_cmp(&(sample_parameter(b, samples) - t).abs())
        })?;
        Some((closest, t))
    }

    /// Positions are measured in anchor intervals relative to the final residue.
    fn width(self, t: f32, base: f32, recovered: f32) -> Option<f32> {
        let shoulder = self.tip_at - self.taper;
        let start = shoulder - 0.125;
        let tip = self.tip_at;
        if t < start || t >= tip + 0.25 {
            None
        } else if t < shoulder {
            Some((self.shoulder_width - base).mul_add((t - start) * 8.0, base))
        } else if t <= tip {
            Some(
                (self.tip_width - self.shoulder_width)
                    .mul_add((t - shoulder) / self.taper, self.shoulder_width),
            )
        } else {
            Some((recovered - self.tip_width).mul_add((t - tip) * 4.0, self.tip_width))
        }
    }
}

fn sample_parameter(step: u16, samples: u16) -> f32 {
    f32::from(step) / f32::from(samples)
}

fn profile(
    [a, b]: [Option<Annotation>; 2],
    [arrow_a, arrow_b]: [Option<Arrowhead>; 2],
    t: f32,
    style: CartoonStyle,
) -> [f32; 2] {
    let size = |shape: Option<Annotation>| -> [f32; 2] {
        match shape.map(|value| value.kind) {
            Some(SecondaryStructureKind::Helix)
                if style.helix_cylinder.mode == HelixMode::Ribbon =>
            {
                [style.oval_length, style.oval_width]
            }
            Some(SecondaryStructureKind::Strand) => [style.rect_length, style.rect_width],
            _ => [style.loop_radius; 2],
        }
    };
    let [wa, ha] = size(a);
    let [wb, hb] = size(b);
    let base = |t| (wb - wa).mul_add(t, wa);
    let width = base(t);
    let width = arrow_a
        .and_then(|arrow| arrow.width(t, width, base(0.75)))
        .or_else(|| arrow_b.and_then(|arrow| arrow.width(t - 1.0, width, base(0.75))))
        .unwrap_or(width);
    [width, (hb - ha).mul_add(t, ha)]
}

fn spline_tangent(previous: Option<Point>, start: Point, end: Point) -> Point {
    let edge = sub(end, start);
    let Some(previous) = previous else {
        return edge;
    };
    let prior = sub(start, previous);
    let h0 = dot(prior, prior).sqrt().sqrt();
    let h1 = dot(edge, edge).sqrt().sqrt();
    if h0 < 1e-4 || h1 < 1e-4 {
        return edge;
    }
    add(
        scale(prior, h1 * h1 / (h0 * (h0 + h1))),
        scale(edge, h0 / (h0 + h1)),
    )
}

fn sample([a, b]: [Point; 2], [m0, m1]: [Point; 2], t: f32) -> (Point, Point) {
    let t2 = t * t;
    let edge = sub(b, a);
    let center = add(
        a,
        add(
            scale(edge, t2 * (3.0 - 2.0 * t)),
            add(
                scale(m0, t * (t - 1.0) * (t - 1.0)),
                scale(m1, t2 * (t - 1.0)),
            ),
        ),
    );
    let derivative = add(
        scale(edge, 6.0 * t * (1.0 - t)),
        add(
            scale(m0, 3.0 * t2 - 4.0 * t + 1.0),
            scale(m1, 3.0 * t2 - 2.0 * t),
        ),
    );
    let tangent = unit(derivative)
        .or_else(|| unit(edge))
        .unwrap_or([0.0, 0.0, 1.0]);
    (center, tangent)
}

fn transported_right(tangent: Point, frame: Option<(Point, Point)>, hint: Option<Point>) -> Point {
    let project = |v| unit(sub(v, scale(tangent, dot(v, tangent))));
    let hint = hint.and_then(project);
    let Some((prior, right)) = frame else {
        return hint.unwrap_or_else(|| perpendicular(tangent));
    };
    // Minimal rotation between tangents, with a separate antiparallel limit.
    let axis = cross(prior, tangent);
    let denom = 1.0 + dot(prior, tangent);
    let right = if denom > 1e-4 {
        let rotated = cross(axis, right);
        add(
            right,
            add(rotated, scale(cross(axis, rotated), 1.0 / denom)),
        )
    } else {
        right
    };
    let right = project(right).unwrap_or_else(|| perpendicular(tangent));
    if let Some(hint) = hint {
        let alignment = dot(right, hint);
        // Keep the sign of the transported frame through peptide-plane changes.
        let hint = scale(hint, alignment.signum());
        return unit(add(right, scale(hint, 0.2 * alignment.abs()))).unwrap_or(right);
    }
    right
}

fn perpendicular(v: Point) -> Point {
    let axis = if v[0].abs() < 0.8 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    unit(cross(v, axis)).unwrap_or([0.0, 0.0, 1.0])
}

fn add(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] + b[i])
}

fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}

fn scale(a: Point, factor: f32) -> Point {
    a.map(|value| value * factor)
}

fn dot(a: Point, b: Point) -> f32 {
    a[0].mul_add(b[0], a[1].mul_add(b[1], a[2] * b[2]))
}

fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(a: Point) -> Option<Point> {
    let length2 = dot(a, a);
    (length2.is_finite() && length2 > 1e-10).then(|| scale(a, length2.sqrt().recip()))
}

#[cfg(test)]
mod tests;
