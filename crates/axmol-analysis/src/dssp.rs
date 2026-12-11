//! Frame-local protein secondary structure using the DSSP backbone rules.

use std::{collections::HashSet, sync::atomic::AtomicBool};

use crate::protein::{choose_guide, protein_atom_slots, protein_chains, sort_chain};
use axmol_core::{
    CoordinateFrame, PositionAngstrom, ResidueKey, Topology, TopologyId, TopologyRevision,
};

mod rules;

/// A DSSP secondary structure code. A blank denotes coil.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Code(u8);

impl Code {
    /// Returns the standard single-character DSSP code.
    #[must_use]
    pub const fn as_char(self) -> char {
        self.0 as char
    }
}

/// Backbone classification of one residue in the reference frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResidueState {
    /// Residue outside the supported protein names.
    NonProtein,
    /// No compatible conformer supplied all four backbone coordinates.
    MissingBackbone,
    /// A DSSP code with the alternate-location label used for scoring.
    Complete {
        /// Explicit conformer label, or shared atoms only.
        alt: Option<String>,
        /// Assigned secondary structure.
        code: Code,
    },
}

/// Frame-local assignment indexed by stable topology residue keys.
#[derive(Debug, Clone)]
pub struct Assignment {
    /// Assignment implementation label used in application reports.
    pub version: &'static str,
    topology_id: TopologyId,
    topology_revision: TopologyRevision,
    keys: Vec<ResidueKey>,
    states: Vec<ResidueState>,
    segments: Vec<Vec<usize>>,
}

impl Assignment {
    /// Checks that the topology has the identity and revision used for this assignment.
    #[must_use]
    pub fn is_compatible_with(&self, topology: &Topology) -> bool {
        self.topology_id == topology.identity() && self.topology_revision == topology.revision()
    }

    /// Number of protein residues with a complete backbone and an assignment.
    #[must_use]
    pub fn assigned_count(&self) -> usize {
        self.states
            .iter()
            .filter(|state| matches!(state, ResidueState::Complete { .. }))
            .count()
    }

    /// Returns the state of a residue, or `None` if the key is foreign.
    #[must_use]
    pub fn state(&self, key: ResidueKey) -> Option<&ResidueState> {
        let slot = index(key);
        (self.keys.get(slot) == Some(&key)).then(|| &self.states[slot])
    }

    /// Iterates residues and their states in topology order.
    pub fn residues(&self) -> impl ExactSizeIterator<Item = (ResidueKey, &ResidueState)> {
        self.keys.iter().copied().zip(&self.states)
    }

    /// Iterates contiguous complete peptide segments in their backbone order.
    pub fn segments(&self) -> impl Iterator<Item = impl Iterator<Item = ResidueKey> + '_> {
        self.segments
            .iter()
            .map(|segment| segment.iter().map(|&slot| self.keys[slot]))
    }

    /// Returns the assignment text used by the desktop.
    #[must_use]
    pub fn describe(&self, key: ResidueKey) -> Option<String> {
        match self.state(key)? {
            ResidueState::NonProtein => None,
            ResidueState::MissingBackbone => Some("missing backbone".into()),
            ResidueState::Complete { alt, code } => {
                let code = match code {
                    Code(b' ') => "coil".into(),
                    Code(code) => char::from(*code).to_string(),
                };
                Some(match alt {
                    Some(alt) => format!("{code} (alt {alt})"),
                    None => code,
                })
            }
        }
    }
}

fn index(key: ResidueKey) -> usize {
    key.get() as usize - 1
}

struct Input {
    states: Vec<ResidueState>,
    segments: Vec<Vec<usize>>,
    backbone: Vec<rules::Backbone>,
}

impl Input {
    fn new(
        topology: &Topology,
        frame: &CoordinateFrame,
        terminated: &[ResidueKey],
        cancelled: &AtomicBool,
    ) -> Result<Self, String> {
        let mut input = Self {
            states: topology
                .residues()
                .iter()
                .map(|_| ResidueState::NonProtein)
                .collect(),
            segments: Vec::new(),
            backbone: Vec::new(),
        };
        let atoms = protein_atom_slots(topology);
        let terminated: HashSet<_> = terminated.iter().copied().collect();
        let position = |slot: usize| {
            topology
                .atom_index(topology.atoms()[slot].key())
                .and_then(|i| frame.position(i))
        };
        for residues in protein_chains(topology).values_mut() {
            sort_chain(residues);
            let mut previous = None;
            let mut segment = Vec::new();
            for residue in residues {
                rules::check_cancelled(cancelled)?;
                let slot = index(residue.key());
                let complete = choose_guide(&atoms[slot], frame, true).and_then(|guide| {
                    Some((
                        [
                            position(guide.n?)?,
                            position(guide.ca)?,
                            position(guide.c?)?,
                            position(guide.o?)?,
                        ],
                        guide.alt,
                    ))
                });
                let Some(([nitrogen, alpha, carbon, oxygen], alt)) = complete else {
                    input.states[slot] = ResidueState::MissingBackbone;
                    previous = None;
                    continue;
                };
                let continuous = previous.is_some_and(
                    |(carbon, previous_alt): (PositionAngstrom, Option<&str>)| {
                        !matches!((previous_alt, alt), (Some(a), Some(b)) if a != b)
                            && (0.81..=3.61).contains(&rules::distance_squared(carbon, nitrogen))
                    },
                );
                if !continuous && !segment.is_empty() {
                    input.segments.push(std::mem::take(&mut segment));
                }
                input.backbone.push(rules::Backbone {
                    n: nitrogen,
                    ca: alpha,
                    c: carbon,
                    o: oxygen,
                    segment: input.segments.len(),
                    proline: residue.name().eq_ignore_ascii_case("PRO"),
                });
                input.states[slot] = ResidueState::Complete {
                    alt: alt.map(str::to_owned),
                    code: Code(b' '),
                };
                segment.push(slot);
                previous = (!terminated.contains(&residue.key())).then_some((carbon, alt));
            }
            if !segment.is_empty() {
                input.segments.push(segment);
            }
        }
        Ok(input)
    }

    fn assignment(mut self, topology: &Topology, codes: Vec<Code>) -> Assignment {
        for (slot, code) in self.segments.iter().flatten().zip(codes) {
            if let ResidueState::Complete { code: value, .. } = &mut self.states[*slot] {
                *value = code;
            }
        }
        Assignment {
            version: "Rust",
            topology_id: topology.identity(),
            topology_revision: topology.revision(),
            keys: topology
                .residues()
                .iter()
                .map(axmol_core::Residue::key)
                .collect(),
            states: self.states,
            segments: self.segments,
        }
    }
}

/// Computes DSSP assignments for one compatible topology and coordinate frame.
///
/// `terminated` contains residues followed by a source chain break, such as a
/// PDB TER record. Coordinates are Cartesian in Å. The most occupied complete
/// backbone is selected per residue using only shared atoms and a single altloc.
///
/// # Errors
///
/// Reports cancellation, an incompatible frame, or an unknown chain-break key.
pub fn calculate(
    topology: &Topology,
    frame: &CoordinateFrame,
    terminated: &[ResidueKey],
    cancelled: &AtomicBool,
) -> Result<Assignment, String> {
    rules::check_cancelled(cancelled)?;
    if !frame.is_compatible_with(topology) {
        return Err("DSSP frame does not match topology".into());
    }
    if let Some(key) = terminated
        .iter()
        .find(|&&key| topology.residue(key).is_none())
    {
        return Err(format!(
            "DSSP chain-break residue {key} does not belong to topology"
        ));
    }
    let input = Input::new(topology, frame, terminated, cancelled)?;
    let codes = rules::classify(&input.backbone, cancelled)?.codes;
    Ok(input.assignment(topology, codes))
}

#[cfg(test)]
mod tests;
