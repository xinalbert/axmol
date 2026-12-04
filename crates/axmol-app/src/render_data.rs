//! World-space draw data shared by the desktop renderers.

use crate::scene::{Molecule, Style};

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
    let visible_bonds = || {
        mol.bonds.iter().filter(|bond| {
            mol.visible.get(bond.a) == Some(&true)
                && mol.visible.get(bond.b) == Some(&true)
                && mol.atoms[bond.a].present
                && mol.atoms[bond.b].present
        })
    };
    if style.lines {
        for bond in visible_bonds() {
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
    if style.sticks {
        for bond in visible_bonds() {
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
        let ball_radius = if style.spheres {
            atom.vdw * style.sphere_scale.max(0.02)
        } else if mol.selected[slot] {
            style.stick_radius.max(0.25) * 1.2
        } else if mol.explicit_bond_table && mol.bonds.is_empty() && (style.sticks || style.lines) {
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
