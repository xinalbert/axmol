//! Molecular properties used by the desktop three-stop color ramp.

use axmol_core::BondOrder;
use axmol_io::ImportedStructure;

use crate::{jobs::Cancellation, representation::surface_fields, scene::Molecule};

#[cfg(feature = "desktop")]
mod ff14sb;
pub(super) mod sasa;

#[cfg(feature = "desktop")]
pub fn template_charges(structure: &ImportedStructure) -> (Vec<f32>, usize) {
    let assignment = ff14sb::assign(structure.topology());
    (assignment.charges, assignment.assigned)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Property {
    Aromaticity,
    PartialCharge,
    FormalCharge,
    ResidueCharge,
    Hydrophobicity,
    Ionizability,
    Sasa,
    Coulombic,
    Mlp,
    AromaticFaceEdge,
    IonizableSurface,
    SurfaceSasa,
}

impl Property {
    pub const ALL: [Self; 12] = [
        Self::Aromaticity,
        Self::AromaticFaceEdge,
        Self::PartialCharge,
        Self::FormalCharge,
        Self::ResidueCharge,
        Self::Hydrophobicity,
        Self::Mlp,
        Self::Ionizability,
        Self::IonizableSurface,
        Self::Sasa,
        Self::SurfaceSasa,
        Self::Coulombic,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Aromaticity => "aromaticity",
            Self::PartialCharge => "partial_charge",
            Self::FormalCharge => "formal_charge",
            Self::ResidueCharge => "residue_charge",
            Self::Hydrophobicity => "hydrophobicity",
            Self::Ionizability => "ionizability",
            Self::Sasa => "sasa",
            Self::Coulombic => "coulombic",
            Self::Mlp => "mlp",
            Self::AromaticFaceEdge => "aromatic_face_edge",
            Self::IonizableSurface => "ionizable_surface",
            Self::SurfaceSasa => "surface_sasa",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Aromaticity => "Aromatic ring atoms",
            Self::PartialCharge => "Partial charge (e)",
            Self::FormalCharge => "Formal charge (e)",
            Self::ResidueCharge => "Nominal residue charge (e)",
            Self::Hydrophobicity => "Residue hydrophobicity (Kyte–Doolittle)",
            Self::Ionizability => "Protein ionizable sites (acidic / basic)",
            Self::Sasa => "Atomic SASA (Å²)",
            Self::Coulombic => "Coulombic potential (kcal/mol·e)",
            Self::Mlp => "Molecular lipophilicity potential (MLP)",
            Self::AromaticFaceEdge => "Aromatic ring directions (Edge / Face)",
            Self::IonizableSurface => "Ionizability (acidic / basic regions)",
            Self::SurfaceSasa => "SASA (local surface exposure)",
        }
    }

    pub const fn surface_only(self) -> bool {
        matches!(
            self,
            Self::Coulombic
                | Self::Mlp
                | Self::AromaticFaceEdge
                | Self::IonizableSurface
                | Self::SurfaceSasa
        )
    }

    pub fn values(
        self,
        molecule: &Molecule,
        structure: &ImportedStructure,
        selected: &[bool],
        cancel: &Cancellation,
    ) -> Result<Vec<Option<f64>>, String> {
        if self == Self::Sasa {
            return sasa::areas(molecule, selected, cancel);
        }
        let aromatic = if self == Self::Aromaticity {
            let mut aromatic = vec![false; molecule.atoms.len()];
            for bond in &molecule.bonds {
                if bond.order == BondOrder::Aromatic {
                    aromatic[bond.a] = true;
                    aromatic[bond.b] = true;
                }
            }
            aromatic
        } else {
            Vec::new()
        };
        let ionizability = (self == Self::Ionizability).then(|| ionizable_values(molecule));
        let source = structure.record();
        Ok(molecule
            .atoms
            .iter()
            .enumerate()
            .map(|(slot, atom)| {
                if !selected[slot] || !atom.present {
                    return None;
                }
                let residue = atom.residue_name.as_str();
                match self {
                    Self::Aromaticity => Some(f64::from(u8::from(
                        aromatic[slot] || aromatic_sidechain(residue, &atom.name),
                    ))),
                    Self::PartialCharge => source?
                        .atoms
                        .get(slot)?
                        .partial_charge
                        .filter(|value| value.is_finite()),
                    Self::FormalCharge => structure
                        .topology()
                        .atoms()
                        .get(slot)?
                        .formal_charge()
                        .map(f64::from),
                    Self::ResidueCharge => hydropathy(residue).map(|_| match residue {
                        "ASP" | "GLU" => -1.0,
                        "ARG" | "LYS" | "HIP" => 1.0,
                        _ => 0.0,
                    }),
                    Self::Hydrophobicity => hydropathy(residue),
                    Self::Ionizability => ionizability.as_ref()?[slot],
                    Self::Sasa
                    | Self::Coulombic
                    | Self::Mlp
                    | Self::AromaticFaceEdge
                    | Self::IonizableSurface
                    | Self::SurfaceSasa => None,
                }
            })
            .collect())
    }
}

pub(super) fn ionizable_values(molecule: &Molecule) -> Vec<Option<f64>> {
    let mut occupied = vec![false; molecule.atoms.len()];
    for bond in &molecule.bonds {
        if bond.kind == axmol_core::BondKind::Covalent
            && [bond.a, bond.b].into_iter().all(|slot| {
                let atom = &molecule.atoms[slot];
                atom.name == "SG" && matches!(atom.residue_name.as_str(), "CYS" | "CYX")
            })
        {
            occupied[bond.a] = true;
            occupied[bond.b] = true;
        }
    }
    molecule
        .atoms
        .iter()
        .zip(occupied)
        .map(|(atom, disulfide)| {
            hydropathy(&atom.residue_name)
                .map(|_| ionizable_sidechain(&atom.residue_name, &atom.name, disulfide))
        })
        .collect()
}

fn aromatic_sidechain(residue: &str, atom: &str) -> bool {
    surface_fields::protein_rings(residue)
        .iter()
        .any(|ring| ring.contains(&atom))
}

fn ionizable_sidechain(residue: &str, atom: &str, in_disulfide: bool) -> f64 {
    match (residue, atom) {
        ("ASP", "OD1" | "OD2") | ("GLU", "OE1" | "OE2") | ("TYR", "OH") => -1.0,
        ("CYS", "SG") if !in_disulfide => -1.0,
        ("ARG", "NE" | "NH1" | "NH2")
        | ("LYS", "NZ")
        | ("HIS" | "HID" | "HIE" | "HIP", "ND1" | "NE2") => 1.0,
        _ => 0.0,
    }
}

fn hydropathy(residue: &str) -> Option<f64> {
    Some(match residue {
        "ILE" => 4.5,
        "VAL" => 4.2,
        "LEU" => 3.8,
        "PHE" => 2.8,
        "CYS" | "CYX" => 2.5,
        "MET" => 1.9,
        "ALA" => 1.8,
        "GLY" => -0.4,
        "THR" => -0.7,
        "SER" => -0.8,
        "TRP" => -0.9,
        "TYR" => -1.3,
        "PRO" => -1.6,
        "HIS" | "HID" | "HIE" | "HIP" => -3.2,
        "GLU" | "GLN" | "ASP" | "ASN" => -3.5,
        "LYS" => -3.9,
        "ARG" => -4.5,
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug)]
pub struct Ramp {
    pub values: [f64; 3],
    pub colors: [[f32; 3]; 3],
}

impl Ramp {
    pub fn validate(self) -> Result<(), String> {
        let [low, center, high] = self.values;
        if !(self.values.into_iter().all(f64::is_finite) && low < center && center < high) {
            return Err("enter three finite thresholds in increasing order".into());
        }
        if !self
            .colors
            .into_iter()
            .flatten()
            .all(|v| (0.0..=1.0).contains(&v))
        {
            return Err("invalid ramp color".into());
        }
        Ok(())
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "the interpolant is in 0..=1"
    )]
    pub fn color(self, value: f64) -> [f32; 3] {
        let [low, middle, high] = self.values;
        if value <= low {
            return self.colors[0];
        }
        if value >= high {
            return self.colors[2];
        }
        if value.partial_cmp(&middle) == Some(std::cmp::Ordering::Equal) {
            return self.colors[1];
        }
        let interval = usize::from(value > middle);
        let fraction = crate::scalar_color::normalized_fraction(
            value,
            self.values[interval],
            self.values[interval + 1],
        ) as f32;
        let from = self.colors[interval];
        let to = self.colors[interval + 1];
        std::array::from_fn(|i| (to[i] - from[i]).mul_add(fraction, from[i]))
    }
}
