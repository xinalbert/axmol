//! World-space draw data shared by the desktop renderers.

use std::collections::{BTreeMap, HashMap, VecDeque};

use axmol_core::{BondKind, BondOrder};

use crate::{
    representation::{self, Backbone, Ring},
    scene::{
        AromaticStyle, BackboneRadialSegments, BackboneSampling, BondValence, BondView,
        LineValenceMode, Molecule, Representation, Style,
    },
};

pub type Point = [f32; 3];

pub fn mix_color([a, b]: [Point; 2], t: f32) -> Point {
    std::array::from_fn(|axis| a[axis] + (b[axis] - a[axis]) * t)
}

pub fn bond_color(colors: [Point; 2], t: f32) -> Point {
    // Match the wgpu cylinder shading in viewport.wgsl.
    let t = ((t - 0.3) / 0.4).clamp(0.0, 1.0);
    mix_color(colors, t * t * (3.0 - 2.0 * t))
}

#[derive(Clone, Copy)]
pub struct Material {
    pub color: Point,
    pub opacity: f32,
    pub slot: usize,
}

#[derive(Clone, Copy)]
pub struct Line {
    pub ends: [Point; 2],
    pub width: f32,
    pub colors: [Point; 2],
    pub offset_px: f32,
    pub pick_slot: Option<usize>,
}

#[derive(Clone, Copy)]
pub enum Primitive {
    Line(Line),
    Cylinder {
        ends: [Point; 2],
        radius: f32,
        materials: [Material; 2],
    },
    Sphere {
        center: Point,
        radius: f32,
        material: Material,
    },
}

impl Primitive {
    pub fn is_transparent(self) -> bool {
        match self {
            Self::Line(_) => false,
            Self::Sphere { material, .. } => material.opacity < 1.0,
            Self::Cylinder { materials, .. } => {
                materials.iter().any(|material| material.opacity < 1.0)
            }
        }
    }

    pub fn offset_pick_slots(&mut self, offset: usize) {
        match self {
            Self::Line(line) => {
                if let Some(slot) = &mut line.pick_slot {
                    *slot += offset;
                }
            }
            Self::Cylinder { materials, .. } => {
                for material in materials {
                    material.slot += offset;
                }
            }
            Self::Sphere { material, .. } => material.slot += offset,
        }
    }
}

pub struct Overlay {
    pub a: Point,
    pub b: Point,
    pub color: Point,
    pub width: f32,
    pub label: String,
}

pub struct Sweep {
    pub rings: [Ring; 2],
    pub colors: [Point; 2],
    pub opacity: f32,
    pub id: u32,
    pub caps: u32,
    pub fine_profile: bool,
    pub hollow: bool,
}

pub fn surface_materials(molecule: &Molecule) -> Vec<[f32; 4]> {
    molecule
        .chain_colors()
        .into_iter()
        .enumerate()
        .map(|(slot, chain_color)| {
            let [r, g, b] = if molecule.explicit_color[slot] {
                molecule.color[slot]
            } else {
                chain_color
            };
            [r, g, b, 1.0]
        })
        .collect()
}

pub fn object_surface_materials(molecule: &Molecule, style: &Style) -> Vec<[f32; 4]> {
    if molecule.property_colors.is_empty() {
        return style.surface_color.map_or_else(
            || surface_materials(molecule),
            |[r, g, b]| vec![[r, g, b, 1.0]; molecule.atoms.len()],
        );
    }
    let mut materials = surface_materials(molecule);
    for (slot, material) in materials.iter_mut().enumerate() {
        let [r, g, b, _] = *material;
        let color = surface_color(molecule, slot, style, [r, g, b]);
        *material = [color[0], color[1], color[2], 1.0];
    }
    materials
}

fn surface_color(molecule: &Molecule, slot: usize, style: &Style, inherited: Point) -> Point {
    let paint = molecule
        .property_colors
        .get(&slot)
        .copied()
        .unwrap_or_default();
    paint.surface.unwrap_or_else(|| {
        paint.resolve(
            Representation::Surface,
            inherited,
            style.surface_color,
            paint.all,
        )
    })
}

fn atom_color(molecule: &Molecule, slot: usize, style: &Style, kind: Representation) -> Point {
    let paint = molecule
        .property_colors
        .get(&slot)
        .copied()
        .unwrap_or_default();
    paint.resolve(
        kind,
        molecule.color[slot],
        style.representation_color(kind),
        paint.all,
    )
}

fn stick_color(molecule: &Molecule, slot: usize, style: &Style) -> Point {
    molecule
        .stick_colors
        .get(&slot)
        .copied()
        .unwrap_or_else(|| atom_color(molecule, slot, style, Representation::Sticks))
}

/// Append flags in the same atom, residue, and bond order as the pick slots.
pub fn append_selection_slots(slots: &mut Vec<u32>, mol: &Molecule, residue_slots: usize) {
    let start = slots.len();
    let first_residue = start + mol.atoms.len();
    let first_bond = first_residue + residue_slots;
    slots.resize(first_bond + mol.bonds.len(), 0);
    if !mol.highlight_selection {
        return;
    }
    for (slot, atom) in mol.atoms.iter().enumerate() {
        if mol.highlighted(slot) && mol.visible[slot] && atom.present {
            slots[start + slot] = 1;
            if residue_slots != 0 {
                slots[first_residue + representation::index(atom.residue_key)] = 1;
            }
        }
    }
    for (index, bond) in mol.bonds.iter().enumerate() {
        slots[first_bond + index] = slots[start + bond.a] | slots[start + bond.b];
    }
}

pub fn sweeps(backbone: &Backbone, mol: &Molecule, style: &Style) -> Result<Vec<Sweep>, String> {
    if !Representation::ALL
        .into_iter()
        .any(|kind| kind.is_backbone() && mol.has_representation(style, kind))
    {
        return Ok(Vec::new());
    }
    let cartoon_material = style.representation_styles.cartoon_material;
    let visibility = backbone_visibility(backbone.anchors.len(), mol, style);
    let mut sweeps: Vec<Sweep> = Vec::new();
    let mut previous = None;

    let sampling = style.representation_styles.cartoon.sampling;
    let mut dash_run = 0..0;
    for (span_index, span) in backbone.spans.iter().enumerate() {
        let index = representation::index(span.owner);
        let BackboneVisibility {
            cartoon,
            ribbon,
            putty,
        } = visibility[index];
        let dash = cartoon == CartoonDraw::Dashed && !span.nucleic && !putty;
        let kind = if putty && !span.nucleic {
            Representation::Putty
        } else if cartoon != CartoonDraw::Hidden && (!span.trace_only || dash) {
            Representation::Cartoon
        } else if ribbon {
            Representation::Ribbon
        } else {
            continue;
        };
        let clip = if dash {
            if !dash_run.contains(&span_index) {
                dash_run = dash_section(&backbone.spans, span_index);
            }
            let Some(clip) = dash_portion(&dash_run, span_index, sampling.longitudinal) else {
                continue;
            };
            Some(clip)
        } else {
            None
        };
        let first = span.first_ring;
        let dash_owner = dash.then_some(span.owner);
        let hollow = kind == Representation::Cartoon && clip.is_none() && span.helix_tube;
        let contiguous = previous == Some((first, kind, dash_owner, hollow));
        let mut rings = sweep_rings(
            backbone,
            span,
            kind,
            clip,
            style.representation_styles.cartoon.loop_radius,
        );
        if hollow {
            for ring in &mut rings {
                ring.radii = [style.representation_styles.cartoon.helix_cylinder.radius; 2];
            }
        }
        let (color, id) = residue_sweep_material(backbone, mol, style, kind, span.owner)?;
        let mut colors = [color; 2];
        if contiguous && let Some(prior) = sweeps.last_mut() {
            prior.caps &= !2;
            let common = mix_color([prior.colors[1], color], 0.5);
            prior.colors[1] = common;
            colors[0] = common;
        }
        let opacity = if kind == Representation::Cartoon {
            cartoon_material.opacity()
        } else {
            1.0
        };
        sweeps.push(Sweep {
            rings,
            colors,
            opacity,
            id,
            caps: if contiguous { 2 } else { 3 },
            fine_profile: !span.nucleic && sampling.radial == BackboneRadialSegments::Sixteen,
            hollow,
        });
        previous = Some((first + 1, kind, dash_owner, hollow));
    }
    for base in &backbone.bases {
        if visibility[representation::index(base.owner)].cartoon != CartoonDraw::Hidden {
            let (color, id) =
                residue_sweep_material(backbone, mol, style, Representation::Cartoon, base.owner)?;
            for rings in [base.stem, base.plate].into_iter().flatten() {
                sweeps.push(Sweep {
                    rings,
                    colors: [color; 2],
                    opacity: cartoon_material.opacity(),
                    id,
                    caps: 3,
                    fine_profile: false,
                    hollow: false,
                });
            }
        }
    }
    Ok(sweeps)
}

fn residue_sweep_material(
    backbone: &Backbone,
    mol: &Molecule,
    style: &Style,
    kind: Representation,
    owner: axmol_core::ResidueKey,
) -> Result<(Point, u32), &'static str> {
    let anchor = backbone.anchors[representation::index(owner)]
        .ok_or("visible polymer geometry has no anchor")?;
    let id = u32::try_from(mol.atoms.len())
        .ok()
        .and_then(|offset| offset.checked_add(owner.get()))
        .ok_or("residue exceeds the GPU pick ID range")?;
    let paint = mol
        .property_colors
        .get(&anchor)
        .copied()
        .unwrap_or_default();
    Ok((
        paint.resolve(
            kind,
            mol.color[anchor],
            style.representation_color(kind),
            paint.backbone,
        ),
        id,
    ))
}

#[derive(Clone, Copy, Default)]
struct BackboneVisibility {
    cartoon: CartoonDraw,
    ribbon: bool,
    putty: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
enum CartoonDraw {
    #[default]
    Hidden,
    Automatic,
    Dashed,
}

fn backbone_visibility(count: usize, mol: &Molecule, style: &Style) -> Vec<BackboneVisibility> {
    let mut visibility = vec![BackboneVisibility::default(); count];
    let cartoon = style.representation_styles.cartoon_material.transparency < 1.0;
    for (slot, atom) in mol.atoms.iter().enumerate() {
        if atom.present && mol.visible[slot] {
            let flags = &mut visibility[representation::index(atom.residue_key)];
            if cartoon && mol.representation_at(style, Representation::Cartoon, slot) {
                let mode = if mol.cartoon_dash.as_ref().is_some_and(|mask| mask[slot]) {
                    CartoonDraw::Dashed
                } else {
                    CartoonDraw::Automatic
                };
                flags.cartoon = flags.cartoon.max(mode);
            }
            flags.ribbon |= mol.representation_at(style, Representation::Ribbon, slot);
            flags.putty |= mol.representation_at(style, Representation::Putty, slot);
        }
    }
    visibility
}

fn sweep_rings(
    backbone: &Backbone,
    span: &representation::Span,
    kind: Representation,
    clip: Option<[f32; 2]>,
    loop_radius: f32,
) -> [Ring; 2] {
    let custom = kind == Representation::Cartoon
        && clip.is_none()
        && !span.nucleic
        && !backbone.cartoon_rings.is_empty();
    let source = if custom {
        &backbone.cartoon_rings
    } else {
        &backbone.rings
    };
    let mut rings = [source[span.first_ring], source[span.first_ring + 1]];
    let [a, b] = rings.map(|ring| ring.center);
    for (i, ring) in rings.iter_mut().enumerate() {
        if let Some(clip) = clip {
            ring.radii = [loop_radius; 2];
            ring.rectangularity = 0.0;
            ring.helix_profile = 0.0;
            if clip[i].to_bits() != [0.0_f32, 1.0][i].to_bits() {
                ring.center =
                    std::array::from_fn(|axis| (b[axis] - a[axis]).mul_add(clip[i], a[axis]));
            }
        } else {
            ring.radii = match kind {
                Representation::Putty => [ring.putty_radius; 2],
                Representation::Ribbon => [0.15; 2],
                _ => ring.radii,
            };
        }
    }
    rings
}

fn dash_section(spans: &[representation::Span], start: usize) -> std::ops::Range<usize> {
    let joined = spans[start..]
        .windows(2)
        .take_while(|pair| {
            pair[0].owner == pair[1].owner && pair[0].first_ring + 1 == pair[1].first_ring
        })
        .count();
    start..start + joined + 1
}

#[expect(
    clippy::cast_precision_loss,
    reason = "sample counts are bounded by the backbone span budget"
)]
fn dash_portion(run: &std::ops::Range<usize>, index: usize, samples: u16) -> Option<[f32; 2]> {
    // Preserve the original gap in Cα interval units as the sample count changes.
    let length = run.len();
    let trim = if length == 1 {
        0.25
    } else {
        0.75 * f32::from(samples) / f32::from(BackboneSampling::DEFAULT_LONGITUDINAL)
    };
    let step = (index - run.start) as f32;
    let start = (trim - step).max(0.0);
    let end = (length as f32 - trim - step).min(1.0);
    (start < end).then_some([start, end])
}

impl Overlay {
    pub fn line(&self) -> Primitive {
        Primitive::Line(Line {
            ends: [self.a, self.b],
            width: self.width.max(1.0),
            colors: [self.color; 2],
            offset_px: 0.0,
            pick_slot: None,
        })
    }
}

/// Draw order also defines the winner when two surfaces have identical depth.
pub fn primitives(mol: &Molecule, style: &Style, residue_slots: usize) -> Vec<Primitive> {
    let mut out = Vec::new();
    let stick_radius = style.stick_radius.max(0.02);
    let stick_material = style.representation_styles.stick_material;
    let stick_opacity = stick_material.opacity();
    let sticks = stick_opacity > 0.0 && mol.has_representation(style, Representation::Sticks);
    let mut joints = vec![false; mol.atoms.len()];
    let mut bonded_residues = Vec::new();
    let lines = mol.has_representation(style, Representation::Lines);
    let spatial_lines = lines && style.bond_appearance.line_valence_mode != LineValenceMode::Screen;
    let adjacency = if (sticks || spatial_lines)
        && style.bond_display.valence != BondValence::Off
        && mol.bonds.iter().any(|bond| {
            bond.kind == BondKind::Covalent
                && !matches!(bond.order, BondOrder::Single | BondOrder::Unknown)
        }) {
        bond_adjacency(mol)
    } else {
        Vec::new()
    };
    if lines {
        append_bond_lines(
            &mut out,
            mol,
            style,
            mol.atoms.len() + residue_slots,
            &adjacency,
        );
    }
    if sticks {
        bonded_residues = bonded_residue_flags(mol);
        for (bond_index, bond) in mol.bonds.iter().enumerate() {
            if !mol.visible[bond.a]
                || !mol.visible[bond.b]
                || !mol.atoms[bond.a].present
                || !mol.atoms[bond.b].present
                || !mol.representation_at(style, Representation::Sticks, bond.a)
                || !mol.representation_at(style, Representation::Sticks, bond.b)
            {
                continue;
            }
            let slots = [bond.a, bond.b];
            let materials = slots.map(|slot| Material {
                color: stick_color(mol, slot, style),
                opacity: stick_opacity,
                slot,
            });
            for slot in slots {
                joints[slot] = true;
            }
            let stick = BondStick {
                ends: slots.map(|slot| mol.atoms[slot].pos),
                radius: stick_radius,
                materials,
            };
            if bond.kind == BondKind::Coordination {
                stick.draw_coordination(&mut out);
            } else {
                append_covalent_stick(&mut out, stick, mol, &adjacency, bond_index, style);
            }
        }
    }
    append_atom_spheres(&mut out, mol, style, &joints, &bonded_residues);
    out
}

fn append_atom_spheres(
    out: &mut Vec<Primitive>,
    mol: &Molecule,
    style: &Style,
    joints: &[bool],
    bonded_residues: &[bool],
) {
    let stick_radius = style.stick_radius.max(0.02);
    let rep = style.representation_styles;
    let stick_opacity = rep.stick_material.opacity();
    let sphere_opacity = rep.sphere_material.opacity();
    let water = style.water_dot_style;
    let water_opacity = water.material.opacity();
    for (slot, atom) in mol.atoms.iter().enumerate() {
        if !mol.visible[slot] || !atom.present {
            continue;
        }
        let stick_ball_radius = stick_radius
            * if rep.stick_ball {
                rep.stick_ball_ratio
            } else {
                1.0
            };
        let draw_sphere = |radius, color, opacity| Primitive::Sphere {
            center: atom.pos,
            radius,
            material: Material {
                color,
                opacity,
                slot,
            },
        };
        let draw_stick_ball = || {
            draw_sphere(
                stick_ball_radius,
                stick_color(mol, slot, style),
                stick_opacity,
            )
        };
        let sphere = if sphere_opacity > 0.0
            && mol.representation_at(style, Representation::Spheres, slot)
        {
            let radius = atom.vdw * style.sphere_scale.max(0.02);
            Some((
                radius,
                sphere_opacity,
                draw_sphere(
                    radius,
                    atom_color(mol, slot, style, Representation::Spheres),
                    sphere_opacity,
                ),
            ))
        } else if !bonded_residues.is_empty()
            && mol.representation_at(style, Representation::Sticks, slot)
            && (!bonded_residues[representation::index(atom.residue_key)]
                || (mol.draw_unbonded_atoms && !joints[slot]))
        {
            Some((stick_ball_radius, stick_opacity, draw_stick_ball()))
        } else if mol.explicit_bond_table
            && mol.bonds.is_empty()
            && mol.representation_at(style, Representation::Lines, slot)
        {
            let line_color = atom_color(mol, slot, style, Representation::Lines);
            Some((
                stick_radius,
                1.0,
                draw_sphere(stick_radius, line_color, 1.0),
            ))
        } else if water_opacity > 0.0
            && atom.is_water_oxygen()
            && mol.representation_at(style, Representation::WaterDots, slot)
        {
            let color = atom_color(mol, slot, style, Representation::WaterDots);
            Some((
                water.radius,
                water_opacity,
                draw_sphere(water.radius, color, water_opacity),
            ))
        } else {
            None
        };
        if joints[slot]
            && sphere.is_none_or(|(radius, opacity, _)| stick_ball_radius > radius || opacity < 1.0)
        {
            out.push(draw_stick_ball());
        }
        if let Some((_, _, sphere)) = sphere {
            out.push(sphere);
        }
    }
}

fn bonded_residue_flags(mol: &Molecule) -> Vec<bool> {
    // Residue ordinals are dense within this molecule's topology. A flag
    // array avoids hashing every solvent bond and every atom each frame.
    let count = mol
        .atoms
        .iter()
        .map(|atom| atom.residue_key.get() as usize)
        .max()
        .unwrap_or(0);
    let mut flags = vec![false; count];
    // Include hidden/masked bonds so hiding a bond does not turn its residue
    // into an unbonded residue and accidentally reveal isolated atoms.
    for bond in &mol.bonds {
        flags[representation::index(mol.atoms[bond.a].residue_key)] = true;
        flags[representation::index(mol.atoms[bond.b].residue_key)] = true;
    }
    flags
}

// The three dashes in each half stay on their respective atom's side.
const COORDINATION_DASHES: [[f32; 2]; 3] = [[0.08, 0.16], [0.24, 0.32], [0.40, 0.48]];

fn half_range(range: [f32; 2], half: usize) -> [f32; 2] {
    let [start, end] = range;
    if half == 0 {
        range
    } else {
        [1.0 - end, 1.0 - start]
    }
}

#[derive(Clone, Copy)]
struct BondStick {
    ends: [Point; 2],
    radius: f32,
    materials: [Material; 2],
}

impl BondStick {
    fn draw(self, out: &mut Vec<Primitive>, range: [f32; 2], offset: Point) {
        let [start, end] = self.ends;
        let ends = range.map(|t| {
            std::array::from_fn(|axis| start[axis] + (end[axis] - start[axis]) * t + offset[axis])
        });
        let materials = if range[1] <= 0.5 {
            [self.materials[0]; 2]
        } else if range[0] >= 0.5 {
            [self.materials[1]; 2]
        } else {
            self.materials
        };
        out.push(Primitive::Cylinder {
            ends,
            radius: self.radius,
            materials,
        });
    }

    fn draw_coordination(mut self, out: &mut Vec<Primitive>) {
        self.radius *= 0.30;
        for half in 0..2 {
            for range in COORDINATION_DASHES {
                self.draw(out, half_range(range, half), [0.0; 3]);
            }
        }
    }
}

fn append_covalent_stick(
    out: &mut Vec<Primitive>,
    mut stick: BondStick,
    mol: &Molecule,
    adjacency: &[Vec<(usize, usize)>],
    bond_index: usize,
    style: &Style,
) {
    let bond = &mol.bonds[bond_index];
    let display = style.bond_display;
    if display.valence == BondValence::Off
        || matches!(bond.order, BondOrder::Single | BondOrder::Unknown)
    {
        stick.draw(out, [0.0, 1.0], [0.0; 3]);
        return;
    }

    stick.radius *= style.bond_appearance.stick_valence_scale;
    let spacing = stick.radius * 1.45 * display.spacing;
    let ring_offset = (display.valence == BondValence::Offset && bond.order != BondOrder::Triple)
        .then(|| shortest_ring_center(mol, adjacency, bond_index))
        .flatten()
        .and_then(|center| ring_inner_offset(stick.ends, center, spacing));
    let Some(offset) = ring_offset.or_else(|| {
        bond_order_direction(mol, adjacency, bond).map(|direction| scale(direction, spacing))
    }) else {
        stick.draw(out, [0.0, 1.0], [0.0; 3]);
        return;
    };

    let symmetric = display.valence == BondValence::Symmetric;
    let main_offset = if symmetric && bond.order != BondOrder::Triple {
        scale(offset, -0.5)
    } else {
        [0.0; 3]
    };
    let lane = BondStick {
        radius: if symmetric {
            stick.radius * 0.55
        } else {
            stick.radius
        },
        ..stick
    };
    lane.draw(out, [0.0, 1.0], main_offset);
    let inner = BondStick {
        radius: if symmetric {
            lane.radius
        } else {
            (stick.radius * 0.16).max(0.015)
        },
        ..stick
    };
    let other_offset = if symmetric && bond.order != BondOrder::Triple {
        scale(offset, 0.5)
    } else {
        offset
    };
    match bond.order {
        BondOrder::Aromatic if display.aromatic == AromaticStyle::Dashed => {
            for range in [[0.25, 0.44], [0.56, 0.75]] {
                inner.draw(out, range, other_offset);
            }
        }
        BondOrder::Aromatic | BondOrder::Double if ring_offset.is_some() => {
            inner.draw(out, [0.18, 0.82], other_offset);
        }
        BondOrder::Triple => {
            inner.draw(out, [0.0, 1.0], scale(other_offset, -1.0));
            inner.draw(out, [0.0, 1.0], other_offset);
        }
        _ => inner.draw(out, [0.0, 1.0], other_offset),
    }
}

fn scale(point: Point, factor: f32) -> Point {
    point.map(|value| value * factor)
}

fn bond_adjacency(mol: &Molecule) -> Vec<Vec<(usize, usize)>> {
    let mut adjacency = vec![Vec::new(); mol.atoms.len()];
    for (bond_index, bond) in mol.bonds.iter().enumerate() {
        if bond.kind != BondKind::Covalent
            || bond.order == BondOrder::Unknown
            || mol.atoms[bond.a].residue_key != mol.atoms[bond.b].residue_key
        {
            continue;
        }
        adjacency[bond.a].push((bond.b, bond_index));
        adjacency[bond.b].push((bond.a, bond_index));
    }
    adjacency
}

fn shortest_ring_center(
    mol: &Molecule,
    adjacency: &[Vec<(usize, usize)>],
    excluded_bond: usize,
) -> Option<Point> {
    let bond = mol.bonds.get(excluded_bond)?;
    let start = bond.a;
    let target = bond.b;
    if mol.atoms[start].residue_key != mol.atoms[target].residue_key {
        return None;
    }

    let mut parent = HashMap::from([(start, start)]);
    let mut queue = VecDeque::from([(start, 0)]);
    while let Some((atom, depth)) = queue.pop_front() {
        if atom == target {
            break;
        }
        if depth == 5 {
            continue;
        }
        for &(neighbor, bond_index) in &adjacency[atom] {
            if bond_index != excluded_bond
                && mol.atoms[neighbor].present
                && let std::collections::hash_map::Entry::Vacant(entry) = parent.entry(neighbor)
            {
                entry.insert(atom);
                queue.push_back((neighbor, depth + 1));
            }
        }
    }

    let mut ring = vec![target];
    let mut atom = target;
    while atom != start {
        atom = *parent.get(&atom)?;
        ring.push(atom);
    }
    if !(5..=6).contains(&ring.len()) {
        return None;
    }

    let mut center = [0.0; 3];
    for &slot in &ring {
        for (axis, coordinate) in center.iter_mut().enumerate() {
            *coordinate += mol.atoms[slot].pos[axis];
        }
    }
    let inverse_count = match ring.len() {
        5 => 0.2,
        6 => 1.0 / 6.0,
        _ => return None,
    };
    for coordinate in &mut center {
        *coordinate *= inverse_count;
    }
    Some(center)
}

fn ring_inner_offset([start, end]: [Point; 2], ring_center: Point, spacing: f32) -> Option<Point> {
    let edge = std::array::from_fn::<_, 3, _>(|axis| end[axis] - start[axis]);
    let midpoint = std::array::from_fn::<_, 3, _>(|axis| (start[axis] + end[axis]) * 0.5);
    let to_center = std::array::from_fn::<_, 3, _>(|axis| ring_center[axis] - midpoint[axis]);
    let edge_length_squared = edge.iter().map(|value| value * value).sum::<f32>();
    if edge_length_squared <= f32::EPSILON {
        return None;
    }
    let along_edge = edge
        .iter()
        .zip(to_center)
        .map(|(edge, toward)| edge * toward)
        .sum::<f32>()
        / edge_length_squared;
    let inward = std::array::from_fn::<_, 3, _>(|axis| to_center[axis] - along_edge * edge[axis]);
    let inward_length = inward.iter().map(|value| value * value).sum::<f32>().sqrt();
    if inward_length <= f32::EPSILON {
        return None;
    }
    Some(scale(
        inward,
        spacing.min(inward_length * 0.42) / inward_length,
    ))
}

fn bond_order_direction(
    mol: &Molecule,
    adjacency: &[Vec<(usize, usize)>],
    bond: &BondView,
) -> Option<Point> {
    let [start, end] = [mol.atoms[bond.a].pos, mol.atoms[bond.b].pos];
    let edge = std::array::from_fn::<_, 3, _>(|axis| end[axis] - start[axis]);
    let length = edge.iter().map(|value| value * value).sum::<f32>().sqrt();
    if length <= f32::EPSILON {
        return None;
    }
    let axis = edge.map(|value| value / length);
    for (slot, other) in [(bond.a, bond.b), (bond.b, bond.a)] {
        for &(neighbor, _) in &adjacency[slot] {
            if neighbor == other || !mol.atoms[neighbor].present {
                continue;
            }
            let position = mol.atoms[slot].pos;
            let toward_neighbor = std::array::from_fn::<_, 3, _>(|dimension| {
                mol.atoms[neighbor].pos[dimension] - position[dimension]
            });
            let along_bond = toward_neighbor
                .iter()
                .zip(axis)
                .map(|(component, direction)| component * direction)
                .sum::<f32>();
            let perpendicular = std::array::from_fn::<_, 3, _>(|dimension| {
                toward_neighbor[dimension] - along_bond * axis[dimension]
            });
            let magnitude = perpendicular
                .iter()
                .map(|value| value * value)
                .sum::<f32>()
                .sqrt();
            if magnitude > f32::EPSILON {
                return Some(perpendicular.map(|value| -value / magnitude));
            }
        }
    }
    // Without a noncollinear neighbor, project the least-aligned world axis.
    let dimension = (0..3).min_by(|&a, &b| axis[a].abs().total_cmp(&axis[b].abs()))?;
    let perpendicular =
        std::array::from_fn(|i| f32::from(i == dimension) - axis[dimension] * axis[i]);
    let magnitude = perpendicular
        .iter()
        .map(|value| value * value)
        .sum::<f32>()
        .sqrt();
    Some(scale(perpendicular, magnitude.recip()))
}

fn append_bond_lines(
    out: &mut Vec<Primitive>,
    mol: &Molecule,
    style: &Style,
    first_slot: usize,
    adjacency: &[Vec<(usize, usize)>],
) {
    // Offsets are in physical pixels so the strokes remain distinct at every zoom.
    let spacing = (style.line_width.max(1.0).floor() + 2.0) * style.bond_display.spacing;
    for (index, bond) in mol.bonds.iter().enumerate() {
        let slots = [bond.a, bond.b];
        if slots.iter().any(|&slot| !mol.atoms[slot].present) {
            continue;
        }
        let [a, b] = slots.map(|slot| mol.atoms[slot].pos);
        let point =
            |t: f32| -> Point { std::array::from_fn(|axis| a[axis] + (b[axis] - a[axis]) * t) };
        let coordination = bond.kind == BondKind::Coordination;
        let order = if coordination || style.bond_display.valence == BondValence::Off {
            BondOrder::Single
        } else {
            bond.order
        };
        let mode = style.bond_appearance.line_valence_mode;
        let (world_offset, inward) = if mode != LineValenceMode::Screen
            && !matches!(order, BondOrder::Single | BondOrder::Unknown)
        {
            spatial_line_offset(mol, adjacency, index, style)
        } else {
            ([0.0; 3], false)
        };
        let offsets: &[f32] = match (order, inward) {
            (BondOrder::Double | BondOrder::Aromatic, true) => &[0.0, 1.0],
            (BondOrder::Double | BondOrder::Aromatic, false) => &[-0.5, 0.5],
            (BondOrder::Triple, _) => &[-1.0, 0.0, 1.0],
            _ => &[0.0],
        };
        let visible = slots.map(|slot| {
            mol.visible[slot] && mol.representation_at(style, Representation::Lines, slot)
        });
        let colors = slots.map(|slot| atom_color(mol, slot, style, Representation::Lines));
        for half in 0..2 {
            if !visible[half] {
                continue;
            }
            let color_at = |t| {
                if visible[1 - half] {
                    bond_color(colors, t)
                } else {
                    colors[half]
                }
            };
            let [start, end] = if half == 0 { [0.0, 0.5] } else { [0.5, 1.0] };
            for &offset in offsets {
                let mut draw = |range: [f32; 2]| {
                    out.push(Primitive::Line(Line {
                        ends: range.map(|t| {
                            let position = point(t);
                            std::array::from_fn(|axis| position[axis] + offset * world_offset[axis])
                        }),
                        width: style.line_width,
                        colors: range.map(color_at),
                        offset_px: if mode == LineValenceMode::Screen {
                            offset * spacing
                        } else {
                            0.0
                        },
                        pick_slot: Some(first_slot + index),
                    }));
                };
                if coordination {
                    for range in COORDINATION_DASHES {
                        draw(half_range(range, half));
                    }
                } else if order == BondOrder::Aromatic
                    && style.bond_display.aromatic == AromaticStyle::Dashed
                    && offset > 0.0
                {
                    if mode == LineValenceMode::Screen {
                        let length = end - start;
                        draw([start + 0.10 * length, start + 0.34 * length]);
                        draw([start + 0.60 * length, start + 0.84 * length]);
                    } else {
                        draw(half_range([0.14, 0.40], half));
                    }
                } else if inward && offset > 0.0 && order == BondOrder::Double {
                    draw(if half == 0 {
                        [style.bond_appearance.line_valence_size.min(0.18), end]
                    } else {
                        [
                            start,
                            1.0 - style.bond_appearance.line_valence_size.min(0.18),
                        ]
                    });
                } else {
                    draw([start, end]);
                }
            }
        }
    }
}

fn spatial_line_offset(
    mol: &Molecule,
    adjacency: &[Vec<(usize, usize)>],
    bond_index: usize,
    style: &Style,
) -> (Point, bool) {
    let bond = &mol.bonds[bond_index];
    let size = style.bond_appearance.line_valence_size * style.bond_display.spacing;
    let ends = [bond.a, bond.b].map(|slot| mol.atoms[slot].pos);
    let prefer_inward = bond.order == BondOrder::Aromatic
        || (bond.order == BondOrder::Double
            && style.bond_appearance.line_valence_mode == LineValenceMode::Offset);
    if prefer_inward
        && let Some(offset) = shortest_ring_center(mol, adjacency, bond_index)
            .and_then(|center| ring_inner_offset(ends, center, 2.0 * size))
    {
        return (offset, true);
    }
    let direction = bond_order_direction(mol, adjacency, bond).unwrap_or([0.0; 3]);
    if bond.order == BondOrder::Aromatic {
        (scale(direction, -2.0 * size), true)
    } else {
        (scale(direction, 2.0 * size), false)
    }
}

pub const VOLUME_PICK_SLOT: usize = u32::MAX as usize - 1;

#[derive(Clone, Copy)]
pub struct RenderObject<'a> {
    pub node: u32,
    pub molecule: &'a Molecule,
    pub style: &'a Style,
    pub backbone: Option<&'a Backbone>,
}

impl RenderObject<'_> {
    pub fn residue_slots(self) -> usize {
        self.backbone.map_or(0, |backbone| backbone.anchors.len())
    }

    pub fn first_bond_slot(self) -> usize {
        self.molecule.atoms.len() + self.residue_slots()
    }

    pub fn pick_slots(self) -> usize {
        self.first_bond_slot() + self.molecule.bonds.len()
    }

    /// Keep a trajectory's protein visible at current atom positions while its selected
    /// backbone or surface geometry is unavailable. The active object has pick offset zero.
    #[cfg(feature = "desktop")]
    pub fn append_protein_preview(
        self,
        primitives: &mut Vec<Primitive>,
        sweeps: &[Sweep],
        show_surface_preview: bool,
    ) {
        let mol = self.molecule;
        let style = self.style;
        let cartoon = style.representation_styles.cartoon_material;
        let backbone_enabled = [Representation::Ribbon, Representation::Putty]
            .into_iter()
            .any(|kind| mol.has_representation(style, kind))
            || (cartoon.opacity() > 0.0 && mol.has_representation(style, Representation::Cartoon));
        if !backbone_enabled && !show_surface_preview {
            return;
        }

        let mut residues_drawn = vec![false; self.residue_slots()];
        for sweep in sweeps {
            let slot = (sweep.id as usize).saturating_sub(1);
            if let Some(residue) = slot
                .checked_sub(mol.atoms.len())
                .and_then(|index| residues_drawn.get_mut(index))
            {
                *residue = true;
            }
        }

        for (slot, atom) in mol.atoms.iter().enumerate() {
            if !atom.present || !mol.visible[slot] {
                continue;
            }
            let shows = |kind| mol.representation_at(style, kind, slot);
            let surface = style.surface_opacity > 0.0 && shows(Representation::Surface);
            if residues_drawn
                .get(representation::index(atom.residue_key))
                .copied()
                .unwrap_or(false)
                || (surface && !show_surface_preview)
                || (shows(Representation::Sticks)
                    && style.representation_styles.stick_material.opacity() > 0.0)
                || (shows(Representation::Spheres)
                    && style.representation_styles.sphere_material.opacity() > 0.0)
                || shows(Representation::Lines)
                || !crate::residue_class::is_protein_residue(&atom.residue_name)
            {
                continue;
            }
            let (color, opacity) = if shows(Representation::Ribbon) || shows(Representation::Putty)
            {
                (atom_color(mol, slot, style, Representation::Ribbon), 1.0)
            } else if shows(Representation::Cartoon) && cartoon.opacity() > 0.0 {
                (
                    atom_color(mol, slot, style, Representation::Cartoon),
                    cartoon.opacity(),
                )
            } else if surface {
                (
                    surface_color(mol, slot, style, mol.color[slot]),
                    style.surface_opacity,
                )
            } else {
                continue;
            };
            primitives.push(Primitive::Sphere {
                center: atom.pos,
                radius: style.stick_radius.max(0.02),
                material: Material {
                    color,
                    opacity,
                    slot,
                },
            });
        }
    }
}

/// An ordered set of draw objects with scene-wide pick slot offsets.
pub struct Geometry<I>(pub I);

/// An independently drawn surface using atoms and materials from its source object.
pub struct SurfaceLayer {
    id: u64,
    source: u32,
    mask: Vec<bool>,
}

impl SurfaceLayer {
    pub fn new(source: u32, selection: u32, mask: Vec<bool>) -> Self {
        debug_assert_ne!(selection, 0);
        Self {
            id: (u64::from(selection) << 32) | u64::from(source),
            source,
            mask,
        }
    }

    pub fn source_from_id(id: u64) -> u64 {
        id & u64::from(u32::MAX)
    }
}

#[derive(Clone, Copy)]
pub struct SurfaceView<'a> {
    pub id: u64,
    pub pick_base: usize,
    pub input: crate::surface::SurfaceInput<'a>,
}

#[derive(Default)]
pub struct DrawLighting {
    pub lights: crate::scene::LightRig,
    pub overrides: BTreeMap<usize, [f32; 5]>,
    pub viewport: [f32; 5],
}

impl DrawLighting {
    pub fn for_slot(&self, slot: usize) -> [f32; 5] {
        self.overrides.get(&slot).copied().unwrap_or(self.viewport)
    }
}

impl<'a, I> Geometry<I>
where
    I: Clone + Iterator<Item = RenderObject<'a>>,
{
    pub fn surfaces<'b>(
        &self,
        layers: &'b [SurfaceLayer],
    ) -> impl Iterator<Item = SurfaceView<'b>> + use<'b, 'a, I>
    where
        'a: 'b,
    {
        self.0
            .clone()
            .scan(0, |offset, view| {
                let surface = SurfaceView {
                    id: u64::from(view.node),
                    pick_base: *offset,
                    input: crate::surface::SurfaceInput {
                        molecule: view.molecule,
                        style: view.style,
                        mask: None,
                    },
                };
                *offset += view.pick_slots();
                Some(surface)
            })
            .flat_map(move |surface| {
                std::iter::once(surface).chain(
                    layers
                        .iter()
                        .filter(move |layer| u64::from(layer.source) == surface.id)
                        .map(move |layer| SurfaceView {
                            id: layer.id,
                            input: crate::surface::SurfaceInput {
                                mask: Some(&layer.mask),
                                ..surface.input
                            },
                            ..surface
                        }),
                )
            })
    }

    pub fn lighting(&self, style: &Style) -> DrawLighting {
        let viewport = style.lighting();
        let mut overrides = BTreeMap::new();
        let mut offset = 0;
        let resolve = |values: &[Option<f32>; 5]| {
            std::array::from_fn(|field| values[field].unwrap_or(viewport[field]))
        };
        for view in self.0.clone() {
            let molecule = view.molecule;
            let mut residues = BTreeMap::<usize, [Option<(f64, u32)>; 5]>::new();
            for (&slot, values) in &molecule.lighting {
                overrides.insert(offset + slot, resolve(values));
                let residue = representation::index(molecule.atoms[slot].residue_key);
                if residue < view.residue_slots() {
                    let fields = residues.entry(residue).or_default();
                    for (value, field) in values.iter().zip(fields) {
                        if let Some(value) = value {
                            let (sum, count) = field.get_or_insert((0.0, 0));
                            *sum += f64::from(*value);
                            *count += 1;
                        }
                    }
                }
            }
            for (residue, fields) in residues {
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "an average of finite f32 settings stays in range"
                )]
                let values =
                    fields.map(|field| field.map(|(sum, count)| (sum / f64::from(count)) as f32));
                overrides.insert(offset + molecule.atoms.len() + residue, resolve(&values));
            }
            offset += view.pick_slots();
        }
        DrawLighting {
            lights: style.lights,
            overrides,
            viewport,
        }
    }

    pub fn selection_slots(&self) -> Vec<u32> {
        if !self
            .0
            .clone()
            .any(|view| view.molecule.highlight_selection && view.molecule.selected.contains(&true))
        {
            return Vec::new();
        }
        let mut slots = Vec::new();
        for view in self.0.clone() {
            append_selection_slots(&mut slots, view.molecule, view.residue_slots());
        }
        slots
    }

    pub fn primitives(&self) -> Vec<Primitive> {
        let mut primitives = Vec::new();
        let mut offset = 0;
        for view in self.0.clone() {
            let mut object = self::primitives(view.molecule, view.style, view.residue_slots());
            if offset != 0 {
                for primitive in &mut object {
                    primitive.offset_pick_slots(offset);
                }
            }
            if primitives.is_empty() {
                primitives = object;
            } else {
                primitives.extend(object);
            }
            offset += view.pick_slots();
        }
        primitives
    }

    pub fn geometry(&self) -> Result<(Vec<Primitive>, Vec<Sweep>), String> {
        let mut sweeps = Vec::new();
        let mut offset = 0;
        for view in self.0.clone() {
            let base = u32::try_from(offset).map_err(|_| "scene exceeds GPU pick capacity")?;
            offset += view.pick_slots();
            if offset > VOLUME_PICK_SLOT {
                return Err("scene exceeds GPU pick capacity".into());
            }
            if let Some(backbone) = view.backbone {
                let start = sweeps.len();
                sweeps.extend(self::sweeps(backbone, view.molecule, view.style)?);
                for sweep in &mut sweeps[start..] {
                    sweep.id += base;
                }
            }
        }
        Ok((self.primitives(), sweeps))
    }
}
