use std::collections::{BTreeMap, HashSet};

use axmol_core::Topology;

use super::{CommandError, SelectionQuery};
use crate::{
    DistanceMode, Document, ObjectKey,
    residue_class::{is_polymer_residue, is_water_residue},
};

/// Molecular representations supported by shared scripting commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptRepresentation {
    Sticks,
    Spheres,
    Cartoon,
}

impl ScriptRepresentation {
    pub const ALL: [Self; 3] = [Self::Sticks, Self::Spheres, Self::Cartoon];

    /// Returns the shared render representation.
    #[must_use]
    pub const fn render_kind(self) -> crate::scene::Representation {
        use crate::scene::Representation;
        match self {
            Self::Sticks => Representation::Sticks,
            Self::Spheres => Representation::Spheres,
            Self::Cartoon => Representation::Cartoon,
        }
    }

    /// Returns the script name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Sticks => "sticks",
            Self::Spheres => "spheres",
            Self::Cartoon => "cartoon",
        }
    }

    /// Parses a supported representation name.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|rep| name.eq_ignore_ascii_case(rep.name()))
    }
}

/// Builds the initial per-atom representation masks in topology order.
#[must_use]
pub fn default_representation_masks(
    topology: &Topology,
) -> [Vec<bool>; ScriptRepresentation::ALL.len()] {
    ScriptRepresentation::ALL.map(|rep| {
        topology
            .atoms()
            .iter()
            .map(|atom| {
                let name = topology
                    .residue(atom.residue())
                    .map_or("", axmol_core::Residue::name);
                match rep {
                    ScriptRepresentation::Sticks => {
                        !is_polymer_residue(name) && !is_water_residue(name)
                    }
                    ScriptRepresentation::Spheres => false,
                    ScriptRepresentation::Cartoon => is_polymer_residue(name),
                }
            })
            .collect()
    })
}

/// Collects selected atom slots per object, expanding cartoons to complete residues.
///
/// # Errors
///
/// Returns a scene or selection error if the expression cannot be resolved.
pub fn representation_slots(
    document: &Document,
    representation: ScriptRepresentation,
    selection: Option<&str>,
) -> Result<BTreeMap<ObjectKey, Vec<usize>>, CommandError> {
    let mut scopes = selection_slots(document, selection)?;
    if representation == ScriptRepresentation::Cartoon {
        for (object, slots) in &mut scopes {
            let topology = document.object(*object)?.topology();
            let residues: HashSet<_> = slots
                .iter()
                .map(|&slot| topology.atoms()[slot].residue())
                .collect();
            *slots = topology
                .atoms()
                .iter()
                .enumerate()
                .filter_map(|(slot, atom)| residues.contains(&atom.residue()).then_some(slot))
                .collect();
        }
    }
    Ok(scopes)
}

/// Collects unique atom slots per object before the caller changes view state.
///
/// # Errors
///
/// Returns a scene or selection error if the expression cannot be resolved.
pub fn selection_slots(
    document: &Document,
    selection: Option<&str>,
) -> Result<BTreeMap<ObjectKey, Vec<usize>>, CommandError> {
    let selection =
        SelectionQuery(selection.unwrap_or("all")).evaluate(document, DistanceMode::Cartesian)?;
    let mut scopes: BTreeMap<ObjectKey, Vec<usize>> = BTreeMap::new();
    for entry in selection.entries {
        let object = document.instance(entry.instance)?.object;
        let topology = document.object(object)?.topology();
        let slots = entry
            .atoms
            .atom_slots(topology)
            .map_err(crate::DocumentError::AtomSet)?;
        if !entry.atoms.is_empty() {
            scopes.entry(object).or_default().extend(slots);
        }
    }
    for slots in scopes.values_mut() {
        slots.sort_unstable();
        slots.dedup();
    }
    Ok(scopes)
}
