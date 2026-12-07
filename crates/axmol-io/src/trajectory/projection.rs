//! Fixed atom-order projection of an immutable, indexed trajectory.

use std::{collections::HashSet, io, sync::Arc};

use axmol_core::{CoordinateFrame, Topology};

use super::{TrajectorySource, indexed::PreparedTrajectory};
use crate::{ImportResult, ImportedStructure, gromacs::invalid, structure_edit::remap_frame};

#[derive(Debug)]
pub(crate) struct AtomProjection {
    seed: Arc<ImportedStructure>,
    topology: Arc<Topology>,
    slots: Vec<Option<usize>>,
}

impl TrajectorySource {
    /// Original binding seed and retained source slots, when atoms have been deleted.
    /// Slots are in the current topology's order and always contain an original index.
    #[must_use]
    pub fn atom_projection(&self) -> Option<(&ImportedStructure, &[Option<usize>])> {
        self.projection
            .as_ref()
            .map(|p| (p.seed.as_ref(), p.slots.as_slice()))
    }

    pub(crate) fn project_atoms(
        &self,
        source: &ImportedStructure,
        topology: Arc<Topology>,
        slots: &[Option<usize>],
    ) -> Result<Self, String> {
        let mut unique_slots = HashSet::new();
        if slots.len() != topology.atom_count()
            || slots.iter().any(|slot| {
                slot.is_none_or(|i| i >= source.topology().atom_count() || !unique_slots.insert(i))
            })
        {
            return Err(
                "trajectory atom projection requires unique retained source indices".into(),
            );
        }
        let (seed, slots) = if let Some(previous) = &self.projection {
            (
                Arc::clone(&previous.seed),
                slots
                    .iter()
                    .map(|slot| previous.slots[slot.expect("validated slot")])
                    .collect(),
            )
        } else {
            let frame = source.load_frame(0).map_err(|error| error.to_string())?;
            let mut seed = source.clone();
            seed.frames = vec![frame.as_ref().clone()];
            seed.trajectory_source = None;
            seed.coordinate_store = None;
            seed.provenance.model_numbers.truncate(1);
            seed.chain_terminations.truncate(1);
            (Arc::new(seed), slots.to_vec())
        };
        let mut result = self.clone();
        result.projection = Some(Arc::new(AtomProjection {
            seed,
            topology,
            slots,
        }));
        Ok(result)
    }

    pub(super) fn read_projected_frame(
        &self,
        index: usize,
        topology: &Topology,
    ) -> io::Result<Arc<CoordinateFrame>> {
        let indexed = self
            .index
            .as_ref()
            .ok_or_else(|| invalid("trajectory is not indexed"))?;
        let Some(projection) = &self.projection else {
            return indexed.load(index, topology);
        };
        if topology.identity() != projection.topology.identity()
            || topology.revision() != projection.topology.revision()
        {
            return Err(invalid("topology changed after trajectory atom projection"));
        }
        let old = projection.seed.topology();
        let frame = indexed.load(index, old)?;
        remap_frame(&frame, topology, old, &projection.slots, None, None)
            .map(Arc::new)
            .map_err(invalid)
    }
}

impl PreparedTrajectory {
    /// Retarget a freshly indexed source to a validated subset topology.
    pub(super) fn project_atoms(
        mut self,
        seed: &ImportedStructure,
        target: &ImportedStructure,
        slots: &[usize],
    ) -> Result<Self, String> {
        if self.topology != (seed.topology().identity(), seed.topology().revision()) {
            return Err("trajectory projection seed differs from the indexed topology".into());
        }
        if slots.len() != target.topology().atom_count()
            || slots.windows(2).any(|pair| pair[0] >= pair[1])
            || target
                .topology()
                .atoms()
                .iter()
                .zip(slots)
                .any(|(atom, &slot)| {
                    let Some(original) = seed.topology().atoms().get(slot) else {
                        return true;
                    };
                    let old_residue = seed.topology().residue(original.residue());
                    let new_residue = target.topology().residue(atom.residue());
                    atom.name() != original.name()
                        || atom.alternate_location() != original.alternate_location()
                        || atom.element() != original.element()
                        || old_residue.zip(new_residue).is_none_or(|(old, new)| {
                            old.name() != new.name()
                                || old.auth_sequence() != new.auth_sequence()
                                || old.label_sequence() != new.label_sequence()
                                || old.insertion_code() != new.insertion_code()
                                || seed
                                    .topology()
                                    .chain(old.chain())
                                    .zip(target.topology().chain(new.chain()))
                                    .is_none_or(|(a, b)| {
                                        a.auth_asym_id() != b.auth_asym_id()
                                            || a.label_asym_id() != b.label_asym_id()
                                    })
                        })
                })
        {
            return Err(
                "trajectory projection does not match the retained atom order and metadata".into(),
            );
        }
        self.source = self.source.project_atoms(
            seed,
            target.shared_topology(),
            &slots.iter().copied().map(Some).collect::<Vec<_>>(),
        )?;
        self.topology = (target.topology().identity(), target.topology().revision());
        self.first = self
            .source
            .read_projected_frame(0, target.topology())
            .map_err(|error| error.to_string())?;
        Ok(self)
    }
}

impl ImportResult {
    /// Install an indexed trajectory using retained original atom slots.
    ///
    /// # Errors
    /// Rejects missing targets, invalid/repeated indices, and incompatible binding seeds.
    pub fn install_projected_trajectory(
        &mut self,
        record: usize,
        prepared: PreparedTrajectory,
        seed: &ImportedStructure,
        slots: &[usize],
    ) -> Result<Arc<CoordinateFrame>, String> {
        let target = self
            .structures()
            .get(record)
            .ok_or("missing trajectory projection target")?;
        let prepared = prepared.project_atoms(seed, target, slots)?;
        self.install_trajectory(record, prepared)
            .map_err(|error| error.to_string())
    }
}
