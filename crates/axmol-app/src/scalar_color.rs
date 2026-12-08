//! Maps imported atom properties to the desktop molecule's existing colors.

use axmol_io::ImportedStructure;

use crate::scene::Molecule;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "desktop", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "desktop", serde(rename_all = "snake_case"))]
pub enum ScalarField {
    BFactor,
    Occupancy,
    PartialCharge,
}

pub(crate) fn normalized_fraction(value: f64, min: f64, max: f64) -> f64 {
    let width = max - min;
    let value = value.clamp(min, max);
    if width == 0.0 {
        0.5
    } else if width.is_finite() {
        (value - min) / width
    } else {
        (value * 0.5 - min * 0.5) / (max * 0.5 - min * 0.5)
    }
}

impl ScalarField {
    pub const ALL: [Self; 3] = [Self::BFactor, Self::Occupancy, Self::PartialCharge];

    pub const fn name(self) -> &'static str {
        match self {
            Self::BFactor => "b_factor",
            Self::Occupancy => "occupancy",
            Self::PartialCharge => "partial_charge",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::BFactor => "B-factor (Å²)",
            Self::Occupancy => "Occupancy",
            Self::PartialCharge => "Partial charge (e)",
        }
    }

    pub fn value(
        self,
        structure: &ImportedStructure,
        frame: &axmol_core::CoordinateFrame,
        index: axmol_core::AtomIndex,
    ) -> Option<f64> {
        match self {
            Self::BFactor => frame.b_factor(index).map(f64::from),
            Self::Occupancy => frame.occupancy(index).map(f64::from),
            Self::PartialCharge => structure.record()?.atoms.get(index.get())?.partial_charge,
        }
        .filter(|value| value.is_finite())
    }

    #[cfg(test)]
    pub fn apply(
        self,
        molecule: &mut Molecule,
        structure: &ImportedStructure,
        frame: usize,
        limits: Option<[f64; 2]>,
    ) -> Result<AppliedColor, &'static str> {
        let frame = structure
            .frames()
            .get(frame)
            .ok_or("frame is unavailable")?;
        self.apply_frame(molecule, structure, frame, limits)
    }

    pub fn apply_frame(
        self,
        molecule: &mut Molecule,
        structure: &ImportedStructure,
        frame: &axmol_core::CoordinateFrame,
        limits: Option<[f64; 2]>,
    ) -> Result<AppliedColor, &'static str> {
        if limits.is_some_and(|[min, max]| !min.is_finite() || !max.is_finite() || min >= max) {
            return Err("expected finite minimum < maximum");
        }
        let topology = structure.topology();
        let by_selection = molecule.selected.iter().any(|&selected| selected);
        let atoms = &molecule.atoms;
        let selected = &molecule.selected;
        let values = || {
            topology
                .atoms()
                .iter()
                .zip(atoms)
                .zip(selected)
                .enumerate()
                .filter_map(|(slot, ((atom, view), &selected))| {
                    if !view.present || (by_selection && !selected) {
                        return None;
                    }
                    let index = topology.atom_index(atom.key())?;
                    self.value(structure, frame, index)
                        .map(|value| (slot, value))
                })
        };
        let [min, max] = limits.unwrap_or_else(|| {
            values().fold(
                [f64::INFINITY, f64::NEG_INFINITY],
                |[min, max], (_, value)| [min.min(value), max.max(value)],
            )
        });
        let mut slots = Vec::new();
        for (slot, value) in values() {
            molecule.color[slot] = ramp_color(value, min, max);
            molecule.explicit_color[slot] = true;
            slots.push(slot);
        }
        if slots.is_empty() {
            return Err("no finite values on the target atoms in this frame");
        }
        Ok(AppliedColor {
            count: slots.len(),
            slots,
            min,
            max,
        })
    }
}

pub struct AppliedColor {
    pub count: usize,
    pub slots: Vec<usize>,
    pub min: f64,
    pub max: f64,
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "the normalized palette coordinate is finite and in 0..=1"
)]
fn ramp_color(value: f64, min: f64, max: f64) -> [f32; 3] {
    let t = normalized_fraction(value, min, max) as f32;
    let middle = [0.90_f32; 3];
    let (from, to, fraction) = if t <= 0.5 {
        ([0.15, 0.35, 0.85], middle, t * 2.0)
    } else {
        (middle, [0.82, 0.25, 0.14], t.mul_add(2.0, -1.0))
    };
    std::array::from_fn(|i| (to[i] - from[i]).mul_add(fraction, from[i]))
}
