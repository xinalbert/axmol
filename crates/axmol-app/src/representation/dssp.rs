//! Frame-local protein secondary structure and cartoon annotation.

use std::{collections::HashSet, sync::atomic::AtomicBool};

use axmol_core::{CoordinateFrame, PositionAngstrom, ResidueKey, Topology};
use axmol_io::SecondaryStructureKind;

use super::{Annotation, choose_guide, index, protein_atom_slots, protein_chains, sort_chain};

mod rules;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Code(u8);

impl Code {
    fn shape(self) -> Option<SecondaryStructureKind> {
        match self.0 {
            b'H' | b'G' | b'I' | b'P' => Some(SecondaryStructureKind::Helix),
            b'B' | b'E' => Some(SecondaryStructureKind::Strand),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
enum ResidueState {
    NonProtein,
    MissingBackbone,
    Complete { alt: Option<String>, code: Code },
}

#[derive(Clone)]
pub struct Assignment {
    pub version: &'static str,
    states: Vec<ResidueState>,
    segments: Vec<Vec<usize>>,
}

impl Assignment {
    pub fn assigned_count(&self) -> usize {
        self.states
            .iter()
            .filter(|state| matches!(state, ResidueState::Complete { .. }))
            .count()
    }

    pub fn describe(&self, key: ResidueKey) -> Option<String> {
        match &self.states[index(key)] {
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

    pub(super) fn annotate(&self, shapes: &mut [Option<Annotation>]) {
        let mut segment = 0;
        for chain in &self.segments {
            let mut previous: Option<(usize, SecondaryStructureKind)> = None;
            for &slot in chain {
                let shape = match self.states[slot] {
                    ResidueState::Complete { code, .. } => code.shape(),
                    _ => None,
                };
                if let Some(kind) = shape {
                    if let Some((previous_slot, previous_kind)) = previous
                        && previous_kind == kind
                        && let Some(annotation) = &mut shapes[previous_slot]
                    {
                        annotation.last = false;
                    } else {
                        segment += 1;
                    }
                    shapes[slot] = Some(Annotation {
                        kind,
                        segment,
                        last: true,
                    });
                }
                previous = shape.map(|kind| (slot, kind));
            }
        }
    }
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

    fn assignment(mut self, codes: Vec<Code>) -> Assignment {
        for (slot, code) in self.segments.iter().flatten().zip(codes) {
            if let ResidueState::Complete { code: value, .. } = &mut self.states[*slot] {
                *value = code;
            }
        }
        Assignment {
            version: "Rust",
            states: self.states,
            segments: self.segments,
        }
    }
}

pub fn calculate(
    topology: &Topology,
    frame: &CoordinateFrame,
    terminated: &[ResidueKey],
    cancelled: &AtomicBool,
) -> Result<Assignment, String> {
    rules::check_cancelled(cancelled)?;
    let input = Input::new(topology, frame, terminated, cancelled)?;
    let codes = rules::classify(&input.backbone, cancelled)?.codes;
    Ok(input.assignment(codes))
}

/// Calculates a reference-frame assignment using an application job's cancellation token.
///
/// # Errors
/// Reports cancellation or inconsistent topology and frame data.
pub fn calculate_cancellable(
    topology: &Topology,
    frame: &CoordinateFrame,
    terminated: &[ResidueKey],
    cancel: &crate::jobs::Cancellation,
) -> Result<Assignment, String> {
    calculate(topology, frame, terminated, cancel.flag())
}

#[cfg(test)]
mod tests;
