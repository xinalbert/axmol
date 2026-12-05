//! World-space draw data shared by the desktop renderers.

use axmol_core::BondOrder;

use crate::{
    representation::{self, Backbone, Ring},
    scene::{Molecule, Representation, Style},
};

pub type Point = [f32; 3];

#[derive(Clone, Copy)]
pub struct Material {
    pub color: Point,
    pub slot: usize,
}

#[derive(Clone, Copy)]
pub struct Line {
    pub ends: [Point; 2],
    pub width: f32,
    pub color: Point,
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
    pub color: Point,
    pub id: u32,
    pub caps: u32,
}

pub fn surface_materials(molecule: &Molecule, style: &Style) -> Vec<[f32; 4]> {
    molecule
        .chain_colors()
        .into_iter()
        .enumerate()
        .map(|(slot, chain_color)| {
            let [r, g, b] = if molecule.highlighted(slot) {
                style.selection_color
            } else if molecule.explicit_color[slot] {
                molecule.color[slot]
            } else {
                chain_color
            };
            [r, g, b, 1.0]
        })
        .collect()
}

pub fn sweeps(backbone: &Backbone, mol: &Molecule, style: &Style) -> Result<Vec<Sweep>, String> {
    if !Representation::ALL
        .into_iter()
        .any(|kind| kind.is_backbone() && mol.has_representation(style, kind))
    {
        return Ok(Vec::new());
    }
    let mut visibility = vec![[false; 4]; backbone.anchors.len()];
    for (slot, atom) in mol.atoms.iter().enumerate() {
        if atom.present && mol.visible[slot] {
            let flags = &mut visibility[representation::index(atom.residue_key)];
            flags[0] |= mol.representation_at(style, Representation::Cartoon, slot);
            flags[1] |= mol.representation_at(style, Representation::Ribbon, slot);
            flags[2] |= mol.representation_at(style, Representation::Putty, slot);
            flags[3] |= mol.highlighted(slot);
        }
    }
    let mut sweeps: Vec<Sweep> = Vec::new();
    let residue_material = |owner: axmol_core::ResidueKey| {
        let index = representation::index(owner);
        let anchor = backbone.anchors[index].expect("visible polymer geometry has an anchor");
        let id = u32::try_from(mol.atoms.len())
            .ok()
            .and_then(|offset| offset.checked_add(owner.get()))
            .ok_or("residue exceeds the GPU pick ID range")?;
        let color = if visibility[index][3] {
            style.selection_color
        } else {
            mol.color[anchor]
        };
        Ok::<_, &str>((color, id))
    };
    let mut previous = None;
    for span in &backbone.spans {
        let index = representation::index(span.owner);
        let [cartoon, ribbon, putty, _] = visibility[index];
        let kind = if putty && !span.nucleic {
            Representation::Putty
        } else if cartoon && !span.trace_only {
            Representation::Cartoon
        } else if ribbon {
            Representation::Ribbon
        } else {
            continue;
        };
        let first = span.first_ring;
        let contiguous = previous == Some((first, kind));
        if contiguous && let Some(prior) = sweeps.last_mut() {
            prior.caps &= !2;
        }
        let mut rings = [backbone.rings[first], backbone.rings[first + 1]];
        for ring in &mut rings {
            ring.radii = match kind {
                Representation::Putty => [ring.putty_radius; 2],
                Representation::Ribbon => [0.15; 2],
                _ => ring.radii,
            };
        }
        let (color, id) = residue_material(span.owner)?;
        sweeps.push(Sweep {
            rings,
            color,
            id,
            caps: if contiguous { 2 } else { 3 },
        });
        previous = Some((first + 1, kind));
    }
    for base in &backbone.bases {
        if visibility[representation::index(base.owner)][0] {
            let (color, id) = residue_material(base.owner)?;
            for rings in [base.stem, base.plate].into_iter().flatten() {
                sweeps.push(Sweep {
                    rings,
                    color,
                    id,
                    caps: 3,
                });
            }
        }
    }
    Ok(sweeps)
}

impl Overlay {
    pub fn line(&self) -> Primitive {
        Primitive::Line(Line {
            ends: [self.a, self.b],
            width: self.width.max(1.0),
            color: self.color,
            offset_px: 0.0,
            pick_slot: None,
        })
    }
}

/// Draw order also defines the winner when two surfaces have identical depth.
pub fn primitives(mol: &Molecule, style: &Style, residue_slots: usize) -> Vec<Primitive> {
    let mut out = Vec::new();
    let stick_radius = style.stick_radius.max(0.02);
    let mut joints = vec![None; mol.atoms.len()];
    let visible_bonds = |kind| {
        mol.bonds.iter().filter(move |bond| {
            mol.visible[bond.a]
                && mol.visible[bond.b]
                && mol.atoms[bond.a].present
                && mol.atoms[bond.b].present
                && mol.representation_at(style, kind, bond.a)
                && mol.representation_at(style, kind, bond.b)
        })
    };
    if mol.has_representation(style, Representation::Lines) {
        append_bond_lines(&mut out, mol, style, mol.atoms.len() + residue_slots);
    }
    if mol.has_representation(style, Representation::Sticks) {
        for bond in visible_bonds(Representation::Sticks) {
            let slots = [bond.a, bond.b];
            let selected = mol.highlighted(bond.a) || mol.highlighted(bond.b);
            let materials = slots.map(|slot| Material {
                color: if selected {
                    style.selection_color
                } else {
                    mol.color[slot]
                },
                slot,
            });
            for material in materials {
                let joint = &mut joints[material.slot];
                if selected || joint.is_none() {
                    *joint = Some(material);
                }
            }
            out.push(Primitive::Cylinder {
                ends: slots.map(|slot| mol.atoms[slot].pos),
                radius: stick_radius,
                materials,
            });
        }
    }
    for (slot, atom) in mol.atoms.iter().enumerate() {
        if !mol.visible[slot] || !atom.present {
            continue;
        }
        let ball_radius = if mol.representation_at(style, Representation::Spheres, slot) {
            atom.vdw * style.sphere_scale.max(0.02)
        } else if mol.highlighted(slot) {
            style.stick_radius.max(0.25) * 1.2
        } else if (mol.draw_unbonded_xyz_atoms
            && joints[slot].is_none()
            && mol.representation_at(style, Representation::Sticks, slot))
            || (mol.explicit_bond_table
                && mol.bonds.is_empty()
                && [Representation::Sticks, Representation::Lines]
                    .into_iter()
                    .any(|kind| mol.representation_at(style, kind, slot)))
        {
            stick_radius
        } else {
            0.0
        };
        if let Some(material) = joints[slot]
            && stick_radius > ball_radius
        {
            out.push(Primitive::Sphere {
                center: atom.pos,
                radius: stick_radius,
                material,
            });
        }
        if ball_radius > 0.0 {
            out.push(Primitive::Sphere {
                center: atom.pos,
                radius: ball_radius,
                material: Material {
                    color: if mol.highlighted(slot) {
                        style.selection_color
                    } else {
                        mol.color[slot]
                    },
                    slot,
                },
            });
        }
    }
    out
}

fn append_bond_lines(out: &mut Vec<Primitive>, mol: &Molecule, style: &Style, first_slot: usize) {
    // Offsets are in physical pixels so the strokes remain distinct at every zoom.
    let spacing = style.line_width.max(1.0).floor() + 2.0;
    for (index, bond) in mol.bonds.iter().enumerate() {
        let slots = [bond.a, bond.b];
        if slots.iter().any(|&slot| !mol.atoms[slot].present) {
            continue;
        }
        let [a, b] = slots.map(|slot| mol.atoms[slot].pos);
        let point = |t: f32| std::array::from_fn(|axis| a[axis] + (b[axis] - a[axis]) * t);
        let offsets: &[f32] = match bond.order {
            BondOrder::Unknown | BondOrder::Single => &[0.0],
            BondOrder::Double | BondOrder::Aromatic => &[-0.5, 0.5],
            BondOrder::Triple => &[-1.0, 0.0, 1.0],
        };
        for (half, slot) in slots.into_iter().enumerate() {
            if !mol.visible[slot] || !mol.representation_at(style, Representation::Lines, slot) {
                continue;
            }
            let color = if mol.highlighted(slot) {
                style.selection_color
            } else {
                mol.color[slot]
            };
            let [start, end] = if half == 0 { [0.0, 0.5] } else { [0.5, 1.0] };
            for &offset in offsets {
                let mut draw = |range: [f32; 2]| {
                    out.push(Primitive::Line(Line {
                        ends: range.map(point),
                        width: style.line_width,
                        color,
                        offset_px: offset * spacing,
                        pick_slot: Some(first_slot + index),
                    }));
                };
                if bond.order == BondOrder::Aromatic && offset > 0.0 {
                    let length = end - start;
                    draw([start + 0.10 * length, start + 0.34 * length]);
                    draw([start + 0.60 * length, start + 0.84 * length]);
                } else {
                    draw([start, end]);
                }
            }
        }
    }
}
