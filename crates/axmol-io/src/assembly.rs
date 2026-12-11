//! Explicit expansion of source-declared biological assemblies.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::Arc,
};

use axmol_core::{
    Atom, AtomKey, AtomSpec, BondSpec, Chain, ChainSpec, CoordinateFrame, FrameProperties, Residue,
    ResidueKey, ResidueSpec, SourceAtomIdentifiers, TopologyBuilder,
};

use crate::export::invalid;
use crate::{
    ChainSequence, ImportFormat, ImportProvenance, ImportedStructure, SecondaryStructureSegment,
    StructureExportError,
};

pub(crate) const INSTANCE_LIMIT: usize = 100_000;
const ATOM_LIMIT: usize = 2_000_000;
pub(crate) type Assemblies = BTreeMap<String, Vec<Rule>>;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Transform(pub(crate) [[f64; 4]; 3]);

impl Transform {
    pub(crate) const IDENTITY: Self = Self([
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
    ]);

    pub(crate) fn apply(self, [x, y, z]: [f64; 3]) -> [f64; 3] {
        self.0
            .map(|[a, b, c, offset]| a * x + b * y + c * z + offset)
    }

    pub(crate) fn compose(self, rhs: Self) -> Self {
        let translation = self.apply(rhs.0.map(|row| row[3]));
        Self(std::array::from_fn(|i| {
            std::array::from_fn(|j| {
                if j == 3 {
                    translation[i]
                } else {
                    (0..3).map(|k| self.0[i][k] * rhs.0[k][j]).sum()
                }
            })
        }))
    }

    pub(crate) fn is_rigid(self) -> bool {
        self.0.iter().flatten().all(|x| x.is_finite())
            && (0..3).all(|i| {
                (i..3).all(|j| {
                    let dot: f64 = (0..3).map(|k| self.0[i][k] * self.0[j][k]).sum();
                    (dot - f64::from(i == j)).abs() <= 1e-4
                })
            })
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Rule {
    pub(crate) chains: BTreeSet<String>,
    pub(crate) operators: Vec<String>,
    pub(crate) transform: Transform,
}

impl ImportedStructure {
    /// IDs of usable biological assemblies declared in the input block.
    pub fn assembly_ids(&self) -> impl Iterator<Item = &str> {
        self.assemblies.keys().map(String::as_str)
    }

    /// Expands the selected zero-based coordinate frame into the declared
    /// biological assembly. Coordinates and translations use angstroms.
    /// The result uses distinct label chains and carries no periodic cell.
    ///
    /// # Errors
    ///
    /// Returns an error for an unknown assembly, missing source chains,
    /// invalid coordinates or an assembly exceeding the expansion budget.
    pub fn expand_assembly(
        &self,
        id: &str,
        frame_index: usize,
    ) -> Result<Self, StructureExportError> {
        let rules = self
            .assemblies
            .get(id)
            .ok_or_else(|| invalid(format!("unknown assembly {id:?}")))?;
        let frame = self.load_frame(frame_index)?;
        let source = self.topology();
        let use_label = self.provenance().format() == ImportFormat::Mmcif;
        let mut groups = BTreeMap::<_, (BTreeSet<_>, Transform)>::new();
        for rule in rules {
            let (chains, _) = groups
                .entry(&rule.operators)
                .or_insert_with(|| (BTreeSet::new(), rule.transform));
            chains.extend(rule.chains.iter().map(String::as_str));
        }
        let mut residues_by_chain = HashMap::<_, Vec<_>>::new();
        for residue in source.residues() {
            residues_by_chain
                .entry(residue.chain())
                .or_default()
                .push(residue);
        }
        let mut slots_by_residue = HashMap::<_, Vec<_>>::new();
        for (slot, atom) in source.atoms().iter().enumerate() {
            slots_by_residue
                .entry(atom.residue())
                .or_default()
                .push((slot, atom));
        }
        let mut chain_by_name = HashMap::<_, Vec<_>>::new();
        for chain in source.chains() {
            let name = if use_label {
                chain.label_asym_id()
            } else {
                chain.auth_asym_id()
            };
            chain_by_name
                .entry(name.unwrap_or(""))
                .or_default()
                .push(chain);
        }
        let mut expanded = Expanded::default();
        let mut instance_count = 0;
        for (names, transform) in groups.into_values() {
            let mut source_chains = Vec::new();
            for name in names {
                let chains = chain_by_name.get(name).ok_or_else(|| {
                    invalid(format!(
                        "assembly chain {name:?} is absent from this topology"
                    ))
                })?;
                source_chains.extend(chains.iter().copied());
            }
            instance_count += source_chains.len();
            if instance_count > INSTANCE_LIMIT {
                return Err(invalid("assembly exceeds the chain instance limit"));
            }
            let mut copy = AssemblyCopy {
                transform,
                frame: &frame,
                atoms: HashMap::new(),
                residues: HashMap::new(),
            };
            for chain in source_chains {
                let source_residues = residues_by_chain
                    .get(&chain.key())
                    .map_or(&[][..], Vec::as_slice);
                expanded.append_chain(
                    self,
                    chain,
                    source_residues,
                    &slots_by_residue,
                    &mut copy,
                )?;
            }
            expanded.append_annotations(self, frame_index, &copy)?;
        }
        expanded.finish(self, &frame, frame_index)
    }
}

#[derive(Default)]
struct Expanded {
    builder: TopologyBuilder,
    chain_count: usize,
    positions: Vec<Option<[f64; 3]>>,
    occupancy: Vec<Option<f32>>,
    b_factors: Vec<Option<f32>>,
    records: Vec<crate::CoordinateRecord>,
    labels: Vec<crate::CifLabels>,
    segments: Vec<SecondaryStructureSegment>,
    terminations: Vec<axmol_core::ResidueKey>,
    sequences: Vec<ChainSequence>,
    suppressed_bonds: Vec<[AtomKey; 2]>,
}

fn build_error(error: impl std::fmt::Display) -> StructureExportError {
    invalid(error.to_string())
}

struct AssemblyCopy<'a> {
    transform: Transform,
    frame: &'a CoordinateFrame,
    atoms: HashMap<AtomKey, AtomKey>,
    residues: HashMap<ResidueKey, ResidueKey>,
}

impl Expanded {
    fn append_annotations(
        &mut self,
        source: &ImportedStructure,
        frame_index: usize,
        copy: &AssemblyCopy<'_>,
    ) -> Result<(), StructureExportError> {
        for bond in source.topology().bonds() {
            if let (Some(&atom_a), Some(&atom_b)) = (
                copy.atoms.get(&bond.atom_a()),
                copy.atoms.get(&bond.atom_b()),
            ) {
                self.builder
                    .add_bond(BondSpec {
                        atom_a,
                        atom_b,
                        order: bond.order(),
                        kind: bond.kind(),
                        source: bond.source(),
                    })
                    .map_err(build_error)?;
            }
        }
        for segment in &source.secondary_structure {
            if let Some(keys) = segment
                .residues
                .iter()
                .map(|key| copy.residues.get(key).copied())
                .collect::<Option<Vec<_>>>()
            {
                self.segments.push(SecondaryStructureSegment {
                    residues: keys,
                    ..segment.clone()
                });
            }
        }
        self.terminations.extend(
            source
                .chain_terminations(frame_index)
                .iter()
                .filter_map(|key| copy.residues.get(key).copied()),
        );
        self.suppressed_bonds
            .extend(
                source
                    .suppressed_bonds()
                    .iter()
                    .filter_map(|[first, second]| {
                        Some([*copy.atoms.get(first)?, *copy.atoms.get(second)?])
                    }),
            );
        Ok(())
    }

    fn finish(
        self,
        source: &ImportedStructure,
        frame: &CoordinateFrame,
        frame_index: usize,
    ) -> Result<ImportedStructure, StructureExportError> {
        if self.positions.is_empty() {
            return Err(invalid("assembly contains no atoms"));
        }
        let topology = self.builder.build().map_err(build_error)?;
        let properties = FrameProperties::empty()
            .with_occupancy(self.occupancy)
            .with_b_factor(self.b_factors);
        let mut output_frame =
            CoordinateFrame::from_optional_positions(&topology, self.positions, properties)
                .map_err(build_error)?;
        if let Some(time) = frame.time_ps() {
            output_frame = output_frame.with_time_ps(time).map_err(build_error)?;
        }
        let mut result = ImportedStructure::new(
            topology,
            vec![output_frame],
            ImportProvenance::new(
                source.provenance().format(),
                vec![
                    source
                        .provenance()
                        .model_numbers()
                        .get(frame_index)
                        .copied()
                        .flatten(),
                ],
            ),
        );
        result.coordinate_records = self.records;
        result.cif_labels = self.labels;
        result.secondary_structure = self.segments;
        result.chain_terminations = vec![self.terminations];
        result.declared_sequences = Arc::from(self.sequences);
        result.bond_inference_override = source.bond_inference_override;
        result.suppressed_bonds = self.suppressed_bonds;
        Ok(result)
    }

    fn append_chain(
        &mut self,
        structure: &ImportedStructure,
        chain: &Chain,
        source_residues: &[&Residue],
        atom_slots: &HashMap<ResidueKey, Vec<(usize, &Atom)>>,
        copy: &mut AssemblyCopy<'_>,
    ) -> Result<(), StructureExportError> {
        self.chain_count += 1;
        let label = format!("AX{}", self.chain_count);
        let chain_key = self
            .builder
            .add_chain(ChainSpec {
                auth_asym_id: chain.auth_asym_id().map(str::to_owned),
                label_asym_id: Some(label.clone()),
            })
            .map_err(build_error)?;
        if let Some(sequence) = structure.declared_sequences.iter().find(|sequence| {
            if structure.provenance().format() == ImportFormat::Mmcif {
                sequence.label_chain() == chain.label_asym_id()
            } else {
                sequence.author_chain() == chain.auth_asym_id()
            }
        }) {
            self.sequences.push(ChainSequence {
                label_chain: Some(label),
                ..sequence.clone()
            });
        }
        for old in source_residues {
            let residue = self
                .builder
                .add_residue(ResidueSpec {
                    chain: chain_key,
                    name: old.name().into(),
                    auth_sequence: old.auth_sequence().cloned(),
                    label_sequence: old.label_sequence().cloned(),
                    insertion_code: old.insertion_code().map(str::to_owned),
                })
                .map_err(build_error)?;
            copy.residues.insert(old.key(), residue);
            for &(slot, atom) in atom_slots.get(&old.key()).into_iter().flatten() {
                if self.positions.len() == ATOM_LIMIT {
                    return Err(invalid("assembly exceeds the atom limit"));
                }
                let key = self
                    .builder
                    .add_atom(AtomSpec {
                        residue,
                        name: atom.name().into(),
                        element: atom.element(),
                        formal_charge: atom.formal_charge(),
                        alternate_location: atom.alternate_location().map(str::to_owned),
                        source_ids: SourceAtomIdentifiers::default(),
                    })
                    .map_err(build_error)?;
                copy.atoms.insert(atom.key(), key);
                let index = structure
                    .topology()
                    .atom_index(atom.key())
                    .ok_or_else(|| invalid("assembly atom has no index"))?;
                self.positions.push(
                    copy.frame
                        .position(index)
                        .map(|position| copy.transform.apply(position)),
                );
                self.occupancy.push(copy.frame.occupancy(index));
                self.b_factors.push(copy.frame.b_factor(index));
                self.records.push(
                    structure
                        .coordinate_records
                        .get(slot)
                        .copied()
                        .ok_or_else(|| invalid("assembly source atom has no coordinate record"))?,
                );
                if structure.provenance().format() == ImportFormat::Mmcif {
                    let labels = structure
                        .cif_labels
                        .get(slot)
                        .ok_or_else(|| invalid("assembly source atom has no CIF labels"))?;
                    self.labels.push(labels.clone());
                }
            }
        }
        Ok(())
    }
}
