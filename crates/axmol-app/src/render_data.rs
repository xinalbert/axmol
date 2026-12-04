//! World-space draw data shared by the desktop renderers.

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
pub enum Primitive {
    Line {
        ends: [Point; 2],
        width: f32,
        color: Point,
    },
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

pub fn sweeps(backbone: &Backbone, mol: &Molecule, style: &Style) -> Result<Vec<Sweep>, String> {
    if !mol.has_representation(style, Representation::Cartoon)
        && !mol.has_representation(style, Representation::Ribbon)
    {
        return Ok(Vec::new());
    }
    let mut visibility = vec![[false; 3]; backbone.anchors.len()];
    for (slot, atom) in mol.atoms.iter().enumerate() {
        if atom.present && mol.visible[slot] {
            let flags = &mut visibility[representation::index(atom.residue_key)];
            flags[0] |= mol.representation_at(style, Representation::Cartoon, slot);
            flags[1] |= mol.representation_at(style, Representation::Ribbon, slot);
            flags[2] |= mol.selected[slot];
        }
    }
    let mut sweeps: Vec<Sweep> = Vec::new();
    let mut previous = None;
    for span in &backbone.spans {
        let index = representation::index(span.owner);
        let [cartoon, ribbon, selected] = visibility[index];
        let cartoon = cartoon && !span.trace_only;
        if !cartoon && !ribbon {
            continue;
        }
        let first = span.first_ring;
        let contiguous = previous == Some((first, cartoon));
        if contiguous && let Some(prior) = sweeps.last_mut() {
            prior.caps &= !2;
        }
        let mut rings = [backbone.rings[first], backbone.rings[first + 1]];
        if !cartoon {
            for ring in &mut rings {
                ring.radii = [0.15, 0.15];
            }
        }
        let anchor = backbone.anchors[index].expect("visible spans have a backbone anchor");
        let id = u32::try_from(mol.atoms.len())
            .ok()
            .and_then(|offset| offset.checked_add(span.owner.get()))
            .ok_or("residue exceeds the GPU pick ID range")?;
        sweeps.push(Sweep {
            rings,
            color: if selected {
                style.selection_color
            } else {
                mol.color[anchor]
            },
            id,
            caps: if contiguous { 2 } else { 3 },
        });
        previous = Some((first + 1, cartoon));
    }
    Ok(sweeps)
}

impl Overlay {
    pub fn line(&self) -> Primitive {
        Primitive::Line {
            ends: [self.a, self.b],
            width: self.width.max(1.0),
            color: self.color,
        }
    }
}

/// Draw order also defines the winner when two surfaces have identical depth.
pub fn primitives(mol: &Molecule, style: &Style) -> Vec<Primitive> {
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
        for bond in visible_bonds(Representation::Lines) {
            let color = if mol.selected[bond.a] && mol.selected[bond.b] {
                style.selection_color
            } else {
                mol.color[bond.a]
            };
            out.push(Primitive::Line {
                ends: [mol.atoms[bond.a].pos, mol.atoms[bond.b].pos],
                width: style.line_width,
                color,
            });
        }
    }
    if mol.has_representation(style, Representation::Sticks) {
        for bond in visible_bonds(Representation::Sticks) {
            let slots = [bond.a, bond.b];
            let selected = mol.selected[bond.a] || mol.selected[bond.b];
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
        } else if mol.selected[slot] {
            style.stick_radius.max(0.25) * 1.2
        } else if mol.explicit_bond_table
            && mol.bonds.is_empty()
            && [Representation::Sticks, Representation::Lines]
                .into_iter()
                .any(|kind| mol.representation_at(style, kind, slot))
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
                    color: if mol.selected[slot] {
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
