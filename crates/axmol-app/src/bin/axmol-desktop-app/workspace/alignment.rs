//! Desktop protein alignment using the coordinates in the displayed frames.

mod sequence;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap};

use axmol_core::{
    CoordinateFrame, Element, PositionAngstrom, Residue, ResidueKey, Topology,
    geometry::{PointPair, refine_superposition},
};

use crate::{
    AxmolApp, LoadedFile,
    atom_move::AtomPosition,
    command::{SceneTarget, split_at_top_level_comma},
    selection::is_protein_residue,
    sequence_panel::{residue_code, sort_residues},
};

const USAGE: &str =
    "align MOBILE, TARGET [, CUTOFF [, CYCLES [, GAP [, EXTEND]]]] [, transform=0|1]";
pub(crate) const HELP: &[&str] = &[
    USAGE,
    "Align one selected protein chain in each of two objects. Use #ID, an object name, a named selection, or an atom selection expression.",
    "BLOSUM62 defaults: gap=-10, extend=-0.5. Atoms are paired by name and element in aligned residues.",
    "cutoff=2.0 Å, cycles=5. Use cycles=0 to fit all matched atoms or transform=0 to report RMSD without editing coordinates.",
    "The transform moves the entire mobile object's displayed inline frame. Use undo to restore it.",
    "Example: align (object mobile and chain A and name CA), (object target and chain B and name CA), cycles=0",
];

#[derive(Clone, Copy)]
pub(crate) struct AlignCommand<'a> {
    mobile: &'a str,
    target: &'a str,
    cutoff: f64,
    cycles: usize,
    gap: f64,
    extend: f64,
    transform: bool,
}

impl<'a> AlignCommand<'a> {
    pub(crate) fn parse(arguments: &'a str) -> Result<Self, String> {
        let mut remaining = Some(arguments);
        let mut fields = std::iter::from_fn(|| {
            let rest = remaining.take()?;
            let (field, tail) = split_at_top_level_comma(rest)
                .map_or((rest, None), |(field, tail)| (field, Some(tail)));
            remaining = tail;
            Some(field.trim())
        });
        let usage = || format!("usage: {USAGE}");
        let mut command = Self {
            mobile: fields
                .next()
                .filter(|value| !value.is_empty())
                .ok_or_else(usage)?,
            target: fields
                .next()
                .filter(|value| !value.is_empty())
                .ok_or_else(usage)?,
            cutoff: 2.0,
            cycles: 5,
            gap: -10.0,
            extend: -0.5,
            transform: true,
        };
        let options = ["cutoff", "cycles", "gap", "extend", "transform"];
        let mut positional = options[..4].iter().copied();
        let mut seen = [false; 5];
        for field in fields {
            let (name, value) = if let Some((name, value)) = field.split_once('=') {
                (name.trim(), value.trim())
            } else {
                (positional.next().ok_or_else(usage)?, field)
            };
            let index = options
                .iter()
                .position(|option| name.eq_ignore_ascii_case(option))
                .ok_or_else(|| format!("unsupported align option {name:?}"))?;
            if std::mem::replace(&mut seen[index], true) {
                return Err(format!("duplicate align option {name:?}"));
            }
            let finite = || {
                value
                    .parse::<f64>()
                    .ok()
                    .filter(|number| number.is_finite())
            };
            match options[index] {
                "cutoff" => {
                    command.cutoff = finite()
                        .filter(|&v| v > 0.0)
                        .ok_or("align cutoff must be positive and finite in Å")?;
                }
                "cycles" => {
                    command.cycles = value
                        .parse()
                        .map_err(|_| "align cycles must be a nonnegative integer")?;
                }
                "gap" | "extend" => {
                    let penalty = finite()
                        .filter(|&v| v <= 0.0)
                        .ok_or_else(|| format!("align {name} must be finite and nonpositive"))?;
                    if options[index] == "gap" {
                        command.gap = penalty;
                    } else {
                        command.extend = penalty;
                    }
                }
                _ => {
                    command.transform = match value {
                        "0" => false,
                        "1" => true,
                        _ => return Err("align transform must be 0 or 1".into()),
                    }
                }
            }
        }
        Ok(command)
    }

    pub(crate) fn console_text(self) -> String {
        format!(
            "align {}, {}, {}, {}, {}, {}, transform={}",
            self.mobile,
            self.target,
            self.cutoff,
            self.cycles,
            self.gap,
            self.extend,
            u8::from(self.transform)
        )
    }
}

impl AxmolApp {
    pub(crate) fn align_structures(&mut self, command: AlignCommand<'_>) -> Result<(), String> {
        let (mobile, mobile_mask) = self.alignment_scope(command.mobile)?;
        let (target, target_mask) = self.alignment_scope(command.target)?;
        if mobile.node == target.node {
            return Err("align requires two distinct molecular objects".into());
        }
        let (record, frame) = mobile.active.ok_or("mobile object has no active frame")?;
        let (object, _) = mobile
            .identity()
            .ok_or("mobile object has no active record")?;
        if command.transform {
            mobile.result.structures()[record].validate_inline_edit(frame)?;
        }
        let mobile_structure = self
            .document
            .object(object)
            .map_err(|error| error.to_string())?;
        let (target_key, _) = target
            .identity()
            .ok_or("target object has no active record")?;
        let target_structure = self
            .document
            .object(target_key)
            .map_err(|error| error.to_string())?;
        let mobile_chain = selected_chain(
            mobile_structure.topology(),
            mobile_structure.frame(),
            &mobile_mask,
        )
        .map_err(|error| format!("mobile selection: {error}"))?;
        let target_chain = selected_chain(
            target_structure.topology(),
            target_structure.frame(),
            &target_mask,
        )
        .map_err(|error| format!("target selection: {error}"))?;
        let residue_pairs =
            sequence::match_residues(&mobile_chain, &target_chain, command.gap, command.extend)?;
        let pairs = residue_pairs
            .iter()
            .flat_map(|&(left, right)| {
                let target_atoms = &target_chain[right].atoms;
                mobile_chain[left]
                    .atoms
                    .iter()
                    .filter_map(move |(identity, &mobile_position)| {
                        let target_position = *target_atoms.get(identity)?;
                        Some(PointPair {
                            mobile: mobile_position,
                            target: target_position,
                        })
                    })
            })
            .collect::<Vec<_>>();
        let aligned = refine_superposition(pairs, command.cutoff, command.cycles)
            .map_err(|error| error.to_string())?;
        if command.transform {
            let previous = mobile_structure
                .frame()
                .present_positions()
                .map(|(index, position)| {
                    (
                        mobile_structure.topology().atoms()[index.get()].key(),
                        position,
                    )
                })
                .collect::<Vec<AtomPosition>>();
            let next = previous
                .iter()
                .map(|&(key, position)| (key, aligned.transform.apply(position)))
                .collect::<Vec<_>>();
            self.commit_positions(mobile.node, object, frame, previous, &next)?;
        }
        self.say(format!(
            "aligned {} residue pairs, RMSD {:.4} Å over {} atom pairs (initial {:.4} Å over {}, {} refinement cycles){}",
            residue_pairs.len(), aligned.rmsd, aligned.pairs, aligned.initial_rmsd, aligned.initial_pairs,
            aligned.cycles, if command.transform { "" } else { " [report only]" }
        ));
        Ok(())
    }

    fn alignment_scope(&self, argument: &str) -> Result<(&LoadedFile, Vec<bool>), String> {
        let find_file = |node| {
            self.displayed_objects()
                .find(|(file, _)| file.node == node)
                .ok_or_else(|| format!("align target #{node} is not a molecular object"))
        };
        let scopes = if crate::selection_ui::is_sele(argument) {
            self.selection_scopes("sel", true)?.into_iter().collect()
        } else if let Some(scopes) = self.named_selection_masks(argument) {
            scopes
        } else {
            let target = SceneTarget::parse(argument)?;
            let exact_name = self
                .object_tree
                .nodes()
                .iter()
                .any(|node| node.name == argument);
            if SceneTarget::is_explicit_object(argument)
                || (exact_name && matches!(target, SceneTarget::Name(_)))
            {
                let node = self
                    .scene_target_node(target)?
                    .ok_or("specify one molecular object")?;
                let (file, view) = find_file(node)?;
                return Ok((file, vec![true; view.molecule.atoms.len()]));
            }
            self.selection_scopes(argument, true)?.into_iter().collect()
        };
        let mut populated = scopes.into_iter().filter(|(_, mask)| mask.contains(&true));
        let (node, mask) = populated
            .next()
            .ok_or_else(|| format!("align selection {argument:?} matches no atoms"))?;
        if populated.next().is_some() {
            return Err(format!(
                "align selection {argument:?} matches more than one object"
            ));
        }
        Ok((find_file(node)?.0, mask))
    }
}

type AtomIdentity<'a> = (&'a str, Element);

struct SelectedResidue<'a> {
    code: u8,
    atoms: BTreeMap<AtomIdentity<'a>, PositionAngstrom>,
}

#[derive(Clone, Copy)]
struct Candidate<'a> {
    identity: AtomIdentity<'a>,
    alternate: Option<&'a str>,
    occupancy: f32,
    position: PositionAngstrom,
}

fn selected_chain<'a>(
    topology: &'a Topology,
    frame: &CoordinateFrame,
    mask: &[bool],
) -> Result<Vec<SelectedResidue<'a>>, String> {
    let mut by_residue = HashMap::<ResidueKey, Vec<Candidate<'a>>>::new();
    for (_, atom) in topology
        .atoms()
        .iter()
        .enumerate()
        .filter(|(slot, _)| mask[*slot])
    {
        let candidates = by_residue.entry(atom.residue()).or_default();
        let index = topology
            .atom_index(atom.key())
            .ok_or("invalid atom identity")?;
        if let Some(position) = frame.position(index) {
            candidates.push(Candidate {
                identity: (atom.name(), atom.element()),
                alternate: atom.alternate_location(),
                occupancy: frame.occupancy(index).unwrap_or(1.0),
                position,
            });
        }
    }
    let mut residues: Vec<&Residue> = topology
        .residues()
        .iter()
        .filter(|residue| {
            by_residue.contains_key(&residue.key()) && is_protein_residue(residue.name())
        })
        .collect();
    let first = residues
        .first()
        .ok_or("select atoms from one protein chain")?;
    if residues
        .iter()
        .any(|residue| residue.chain() != first.chain())
    {
        return Err("select a single protein chain using the chain predicate".into());
    }
    sort_residues(&mut residues);
    Ok(residues
        .into_iter()
        .filter_map(|residue| {
            let code = residue_code(residue.name())?.as_bytes()[0];
            Some(SelectedResidue {
                code,
                atoms: conformer_atoms(&by_residue[&residue.key()]),
            })
        })
        .collect())
}

fn conformer_atoms<'a>(
    candidates: &[Candidate<'a>],
) -> BTreeMap<AtomIdentity<'a>, PositionAngstrom> {
    let mut variants = BTreeMap::<_, BTreeMap<_, Candidate<'a>>>::new();
    for &candidate in candidates {
        variants
            .entry(candidate.alternate)
            .or_default()
            .entry(candidate.identity)
            .and_modify(|previous| {
                if candidate.occupancy > previous.occupancy {
                    *previous = candidate;
                }
            })
            .or_insert(candidate);
    }
    let shared = variants.remove(&None).unwrap_or_default();
    let mut best = shared.clone();
    let score = |atoms: &BTreeMap<_, Candidate<'_>>| {
        atoms
            .values()
            .map(|atom| f64::from(atom.occupancy))
            .sum::<f64>()
    };
    let mut best_score = score(&best);
    for mut variant in variants.into_values() {
        for (&identity, &atom) in &shared {
            variant.entry(identity).or_insert(atom);
        }
        let candidate_score = score(&variant);
        if candidate_score
            .total_cmp(&best_score)
            .then_with(|| variant.len().cmp(&best.len()))
            .is_gt()
        {
            best = variant;
            best_score = candidate_score;
        }
    }
    best.into_iter()
        .map(|(identity, atom)| (identity, atom.position))
        .collect()
}
