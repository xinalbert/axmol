//! Rebuilds normalized records after explicit edits and maps retained atoms to their new slots.

use std::collections::{HashMap, HashSet};

use axmol_core::{
    AtomKey, AtomSpec, BondKind, BondOrder, BondSource, BondSpec, ChainKey, ChainSpec,
    CoordinateFrame, Element, FrameProperties, PositionAngstrom, ResidueKey, ResidueNumber,
    ResidueSpec, Topology, TopologyBuilder,
};

use crate::{
    BondAnnotation, CifLabels, CoordinateRecord, ImportFormat, ImportProvenance, ImportResult,
    ImportedStructure,
};

/// An atom to add with explicit Cartesian coordinates in Å.
#[derive(Debug, Clone, Copy)]
pub struct NewAtom<'a> {
    pub name: &'a str,
    pub element: Element,
    pub position: PositionAngstrom,
}

/// An explicit operation on one unordered pair of atom endpoints.
#[derive(Debug, Clone, Copy)]
pub enum BondEdit {
    Add(BondOrder),
    SetOrder(BondOrder),
    Delete,
}

/// An edit resolved against one normalized record.
#[derive(Debug, Clone, Copy)]
pub enum RecordEdit<'a> {
    /// New singly bonded atoms in nondecreasing parent slot order.
    AttachAtoms(&'a [(AtomKey, NewAtom<'a>)]),
    AddAtom {
        residue: ResidueKey,
        atom: NewAtom<'a>,
    },
    ChangeAtom {
        atom: AtomKey,
        name: Option<&'a str>,
        element: Option<Element>,
        position: Option<PositionAngstrom>,
    },
    DeleteAtoms(&'a HashSet<AtomKey>),
    AddResidue {
        chain: &'a str,
        number: i32,
        insertion: Option<&'a str>,
        name: &'a str,
        atom: NewAtom<'a>,
    },
    RenameResidue {
        residue: ResidueKey,
        name: &'a str,
    },
    DeleteResidues(&'a HashSet<ResidueKey>),
    Bond {
        endpoints: [AtomKey; 2],
        action: BondEdit,
    },
    SuppressInferredBond([AtomKey; 2]),
}

/// Replacement record and old coordinate slots in new atom order.
pub struct EditedRecord {
    pub structure: ImportedStructure,
    pub previous_slots: Vec<Option<usize>>,
}

impl ImportResult {
    /// Copies the selected atoms of one displayed frame into a standalone record.
    ///
    /// # Errors
    ///
    /// Rejects invalid records, frames, or atom masks, and PDBQT torsion trees.
    pub fn extract_frame(
        &self,
        record: usize,
        frame: usize,
        mask: &[bool],
        name: &str,
    ) -> Result<Self, String> {
        let source = self.structures().get(record).ok_or("unknown record")?;
        if source.provenance().format() == ImportFormat::Pdbqt {
            return Err("creating an object from PDBQT would invalidate its torsion tree".into());
        }
        let atoms = source.topology().atoms();
        if mask.len() != atoms.len() {
            return Err("selection does not match the source topology".into());
        }
        let data = source.load_frame(frame).map_err(error_text)?;
        if !data.present_positions().any(|(slot, _)| mask[slot.get()]) {
            return Err("selection has no coordinates in the displayed frame".into());
        }
        let excluded = atoms
            .iter()
            .zip(mask)
            .filter_map(|(atom, &keep)| (!keep).then_some(atom.key()))
            .collect();
        let mut structure = source
            .rebuild_record(frame, RecordEdit::DeleteAtoms(&excluded), None, Some(&data))?
            .structure;
        if let Some(metadata) = &mut structure.record {
            name.clone_into(&mut metadata.name);
        }
        Ok(Self::new(vec![structure], Vec::new()))
    }
}

impl ImportedStructure {
    /// Applies an explicit edit without mutating the source record.
    ///
    /// # Errors
    ///
    /// Rejects invalid targets, empty structures, and edits that cannot preserve source data.
    pub fn edited(&self, frame: usize, edit: RecordEdit<'_>) -> Result<EditedRecord, String> {
        let added_atom = self.validate_edit(frame, edit)?;
        self.rebuild_record(frame, edit, added_atom, None)
    }

    fn rebuild_record(
        &self,
        frame: usize,
        edit: RecordEdit<'_>,
        added_atom: Option<NewAtom<'_>>,
        snapshot: Option<&CoordinateFrame>,
    ) -> Result<EditedRecord, String> {
        let old = self.topology();
        let mut builder = TopologyBuilder::new();
        let chains = copy_chains(old, &mut builder)?;
        let (residues, target) = rebuild_residues(old, &mut builder, &chains, edit)?;
        let (previous_slots, bond_slots) =
            rebuild_atoms_and_bonds(old, &mut builder, &residues, target.zip(added_atom), edit)?;
        let topology = builder.build().map_err(error_text)?;
        let moved = match edit {
            RecordEdit::ChangeAtom {
                atom,
                position: Some(position),
                ..
            } => old.atom_index(atom).map(|index| (index.get(), position)),
            _ => None,
        };
        let (frames, provenance) = if let Some(data) = snapshot {
            (
                vec![remap_frame(
                    data,
                    &topology,
                    old,
                    &previous_slots,
                    None,
                    None,
                )?],
                ImportProvenance::new(self.provenance.format(), vec![None]),
            )
        } else {
            let frames = self
                .frames
                .iter()
                .enumerate()
                .map(|(index, data)| {
                    remap_positions(
                        data,
                        &topology,
                        old,
                        &previous_slots,
                        added_atom.iter().map(|a| a.position).chain(
                            match edit {
                                RecordEdit::AttachAtoms(batch) => batch,
                                _ => &[],
                            }
                            .iter()
                            .map(|(_, a)| a.position),
                        ),
                        if index == frame { moved } else { None },
                    )
                })
                .collect::<Result<Vec<_>, _>>()?;
            (frames, self.provenance.clone())
        };
        let mut structure = ImportedStructure::new(topology, frames, provenance);
        self.copy_bond_inference(&mut structure, &previous_slots, edit);
        self.copy_residue_annotations(
            &mut structure,
            &residues,
            moved.is_some(),
            snapshot.map(|_| frame),
        );
        self.copy_atom_annotations(&mut structure, &previous_slots, &bond_slots, edit)?;
        if snapshot.is_some() {
            structure.bond_inference_override = Some(self.infers_missing_bonds());
            return Ok(EditedRecord {
                structure,
                previous_slots,
            });
        }
        structure.declared_sequences = self.declared_sequences.clone();
        structure.assemblies = self.assemblies.clone();
        if let Some(source) = &self.trajectory_source {
            structure.trajectory_source = Some(if source.is_indexed() {
                source.project_atoms(self, structure.shared_topology(), &previous_slots)?
            } else {
                source.clone()
            });
        }
        if let Some(store) = &self.coordinate_store {
            structure.coordinate_store = Some(store.project(&previous_slots).map_err(error_text)?);
        }
        Ok(EditedRecord {
            structure,
            previous_slots,
        })
    }

    fn validate_edit<'a>(
        &self,
        frame: usize,
        edit: RecordEdit<'a>,
    ) -> Result<Option<NewAtom<'a>>, String> {
        if matches!(
            edit,
            RecordEdit::DeleteAtoms(_) | RecordEdit::DeleteResidues(_)
        ) && self.trajectory_source().is_some()
        {
            if self.provenance().format() == ImportFormat::Pdbqt {
                return Err(
                    "editing PDBQT would invalidate its torsion tree; export a structure first"
                        .into(),
                );
            }
            if frame >= self.frame_count() {
                return Err("trajectory edit frame is out of range".into());
            }
        } else {
            self.validate_inline_edit(frame)?;
        }
        if matches!(
            edit,
            RecordEdit::Bond { .. } | RecordEdit::SuppressInferredBond(_)
        ) && matches!(
            self.provenance().format(),
            ImportFormat::Tpr
                | ImportFormat::GroTopology
                | ImportFormat::AmberTopology
                | ImportFormat::CharmmTopology
        ) {
            return Err(
                "bond editing requires a structure without a source force-field topology".into(),
            );
        }
        let added_atom = match edit {
            RecordEdit::AddAtom { atom, .. } | RecordEdit::AddResidue { atom, .. } => Some(atom),
            _ => None,
        };
        if let Some(atom) = added_atom {
            field(atom.name)?;
        }
        if added_atom.is_some() || matches!(edit, RecordEdit::AttachAtoms(_)) {
            if self.frames.len() != 1 {
                return Err(
                    "adding an atom requires a single-frame record with explicit coordinates"
                        .into(),
                );
            }
            if matches!(
                self.provenance().format(),
                ImportFormat::Pqr
                    | ImportFormat::Mol2
                    | ImportFormat::Tpr
                    | ImportFormat::GroTopology
                    | ImportFormat::AmberTopology
                    | ImportFormat::CharmmTopology
            ) {
                return Err("adding an atom requires source charge, radius, or atom-type fields in this format".into());
            }
        }
        validate_target(self.topology(), edit)?;
        if let RecordEdit::SuppressInferredBond(endpoints) = edit
            && (!self.infers_missing_bonds()
                || self
                    .suppressed_bonds
                    .contains(&ordered_endpoints(endpoints)))
        {
            return Err("no inferred bond connects the selected atoms".into());
        }
        Ok(added_atom)
    }

    /// Checks whether the given frame can be edited without invalidating source data.
    ///
    /// # Errors
    ///
    /// Rejects invalid frame indices, external trajectories and PDBQT poses.
    pub fn validate_inline_edit(&self, frame: usize) -> Result<(), String> {
        if frame >= self.frames.len() || self.trajectory_source().is_some() {
            return Err("editing requires inline coordinates; an attached trajectory uses the original atom order".into());
        }
        if self.provenance().format() == ImportFormat::Pdbqt {
            return Err(
                "editing PDBQT would invalidate its torsion tree; export a structure first".into(),
            );
        }
        Ok(())
    }

    fn copy_bond_inference(
        &self,
        structure: &mut Self,
        previous_slots: &[Option<usize>],
        edit: RecordEdit<'_>,
    ) {
        structure.bond_inference_override = self.bond_inference_override;
        let exclude = match edit {
            RecordEdit::Bond {
                endpoints,
                action: BondEdit::Delete,
            } if !self.has_explicit_bond_table()
                && self.provenance().format() != ImportFormat::CrystalCif =>
            {
                Some(ordered_endpoints(endpoints))
            }
            RecordEdit::SuppressInferredBond(endpoints) => Some(ordered_endpoints(endpoints)),
            _ => None,
        };
        let reinstate = match edit {
            RecordEdit::Bond {
                endpoints,
                action: BondEdit::Add(_),
            } => Some(ordered_endpoints(endpoints)),
            _ => None,
        };
        if matches!(edit, RecordEdit::Bond { .. } | RecordEdit::AttachAtoms(_))
            && structure.infers_missing_bonds() != self.infers_missing_bonds()
        {
            structure.bond_inference_override = Some(self.infers_missing_bonds());
        }
        if self.suppressed_bonds.is_empty() && exclude.is_none() {
            return;
        }
        let remapped: HashMap<_, _> = previous_slots
            .iter()
            .zip(structure.topology().atoms())
            .filter_map(|(&previous, new)| {
                previous.map(|slot| (self.topology().atoms()[slot].key(), new.key()))
            })
            .collect();
        structure.suppressed_bonds = self
            .suppressed_bonds
            .iter()
            .copied()
            .chain(exclude)
            .filter(|&pair| Some(pair) != reinstate)
            .filter_map(|[a, b]| Some(ordered_endpoints([*remapped.get(&a)?, *remapped.get(&b)?])))
            .collect();
    }

    fn copy_residue_annotations(
        &self,
        structure: &mut ImportedStructure,
        residues: &HashMap<ResidueKey, ResidueKey>,
        moved: bool,
        snapshot_frame: Option<usize>,
    ) {
        let terminations = snapshot_frame.map(|frame| self.chain_terminations(frame).to_vec());
        let terminations = terminations
            .as_ref()
            .map_or(self.chain_terminations.as_slice(), std::slice::from_ref);
        structure.chain_terminations = terminations
            .iter()
            .map(|stops| {
                stops
                    .iter()
                    .filter_map(|key| residues.get(key).copied())
                    .collect()
            })
            .collect();
        if !moved {
            structure.secondary_structure = self
                .secondary_structure
                .iter()
                .filter_map(|segment| {
                    let keys = segment
                        .residues
                        .iter()
                        .map(|key| residues.get(key).copied())
                        .collect::<Option<Vec<_>>>()?;
                    Some(crate::SecondaryStructureSegment {
                        residues: keys,
                        ..segment.clone()
                    })
                })
                .collect();
        }
    }

    fn copy_atom_annotations(
        &self,
        structure: &mut ImportedStructure,
        previous_slots: &[Option<usize>],
        bond_slots: &[Option<usize>],
        edit: RecordEdit<'_>,
    ) -> Result<(), String> {
        let old = self.topology();
        if !self.coordinate_records.is_empty() {
            let new_record = match edit {
                RecordEdit::AddAtom { residue, .. } => old
                    .atoms()
                    .iter()
                    .position(|atom| atom.residue() == residue)
                    .map_or(CoordinateRecord::Hetatm, |i| self.coordinate_records[i]),
                _ => CoordinateRecord::Hetatm,
            };
            let mut inherited = new_record;
            structure.coordinate_records = previous_slots
                .iter()
                .map(|slot| match slot {
                    Some(i) => {
                        inherited = self.coordinate_records[*i];
                        inherited
                    }
                    None if matches!(edit, RecordEdit::AttachAtoms(_)) => inherited,
                    None => new_record,
                })
                .collect();
        }
        if !self.cif_labels.is_empty() {
            structure.cif_labels = structure
                .topology()
                .atoms()
                .iter()
                .zip(previous_slots)
                .map(|(atom, slot)| {
                    let residue = structure
                        .topology()
                        .residue(atom.residue())
                        .ok_or("atom has no residue")?;
                    let mut labels =
                        slot.map_or_else(CifLabels::default, |i| self.cif_labels[i].clone());
                    if slot.is_none_or(|i| old.atoms()[i].name() != atom.name()) {
                        atom.name().clone_into(&mut labels.atom);
                    }
                    if slot
                        .and_then(|i| old.residue(old.atoms()[i].residue()))
                        .is_none_or(|previous| previous.name() != residue.name())
                    {
                        residue.name().clone_into(&mut labels.residue);
                    }
                    Ok(labels)
                })
                .collect::<Result<Vec<_>, &str>>()?;
        }
        structure.record = self.record.clone().map(|mut record| {
            if !record.atoms.is_empty() {
                record.atoms = previous_slots
                    .iter()
                    .map(|slot| slot.map_or_else(Default::default, |i| record.atoms[i].clone()))
                    .collect();
            }
            let format = self.provenance().format();
            // PQR keeps atom annotations but no per-bond annotations.
            if !record.bonds.is_empty()
                || matches!(edit, RecordEdit::Bond { .. } | RecordEdit::AttachAtoms(_))
                    && format != ImportFormat::Pqr
            {
                record.bonds = bond_slots
                    .iter()
                    .zip(structure.topology().bonds())
                    .map(|(&previous, bond)| {
                        if let Some(i) = previous
                            && let Some(annotation) = record.bonds.get(i)
                            && old.bonds()[i].order() == bond.order()
                        {
                            return annotation.clone();
                        }
                        bond_annotation(format, bond.order())
                    })
                    .collect();
            }
            record
        });
        structure.mdl.clone_from(&self.mdl);
        structure
            .mol2_molecule_type
            .clone_from(&self.mol2_molecule_type);
        Ok(())
    }
}

fn bond_annotation(format: ImportFormat, order: BondOrder) -> BondAnnotation {
    let source_type = match (format, order) {
        (_, BondOrder::Single) => "1",
        (_, BondOrder::Double) => "2",
        (_, BondOrder::Triple) => "3",
        (ImportFormat::Mol2, BondOrder::Aromatic) => "ar",
        (ImportFormat::Cml, BondOrder::Aromatic) => "A",
        (_, BondOrder::Aromatic) => "4",
        (_, BondOrder::Unknown) => "unknown",
    };
    BondAnnotation {
        source_type: source_type.to_owned(),
        stereo_code: None,
    }
}

fn copy_chains(
    old: &Topology,
    builder: &mut TopologyBuilder,
) -> Result<HashMap<ChainKey, ChainKey>, String> {
    let mut chains = HashMap::new();
    for chain in old.chains() {
        let key = builder
            .add_chain(ChainSpec {
                auth_asym_id: chain.auth_asym_id().map(str::to_owned),
                label_asym_id: chain.label_asym_id().map(str::to_owned),
            })
            .map_err(error_text)?;
        chains.insert(chain.key(), key);
    }
    Ok(chains)
}

fn rebuild_residues(
    old: &Topology,
    builder: &mut TopologyBuilder,
    chains: &HashMap<ChainKey, ChainKey>,
    edit: RecordEdit<'_>,
) -> Result<(HashMap<ResidueKey, ResidueKey>, Option<ResidueKey>), String> {
    let emptied_residues = match edit {
        RecordEdit::DeleteAtoms(keys) => {
            let retained: HashSet<_> = old
                .atoms()
                .iter()
                .filter(|atom| !keys.contains(&atom.key()))
                .map(axmol_core::Atom::residue)
                .collect();
            old.atoms()
                .iter()
                .filter(|atom| keys.contains(&atom.key()) && !retained.contains(&atom.residue()))
                .map(axmol_core::Atom::residue)
                .collect()
        }
        _ => HashSet::new(),
    };
    let mut residues = HashMap::new();
    for residue in old.residues() {
        if emptied_residues.contains(&residue.key())
            || matches!(edit, RecordEdit::DeleteResidues(keys) if keys.contains(&residue.key()))
        {
            continue;
        }
        let name = match edit {
            RecordEdit::RenameResidue { residue: key, name } if key == residue.key() => name,
            _ => residue.name(),
        };
        let key = builder
            .add_residue(ResidueSpec {
                chain: *chains.get(&residue.chain()).ok_or("residue has no chain")?,
                name: name.to_owned(),
                auth_sequence: residue.auth_sequence().cloned(),
                label_sequence: residue.label_sequence().cloned(),
                insertion_code: residue.insertion_code().map(str::to_owned),
            })
            .map_err(error_text)?;
        residues.insert(residue.key(), key);
    }
    let target = match edit {
        RecordEdit::AddAtom { residue, .. } => {
            Some(*residues.get(&residue).ok_or("unknown residue")?)
        }
        RecordEdit::AddResidue {
            chain,
            number,
            insertion,
            name,
            ..
        } => Some(add_residue(
            old, builder, chains, chain, number, insertion, name,
        )?),
        _ => None,
    };
    Ok((residues, target))
}

type PreviousSlots = (Vec<Option<usize>>, Vec<Option<usize>>);

fn rebuild_atoms_and_bonds(
    old: &Topology,
    builder: &mut TopologyBuilder,
    residues: &HashMap<ResidueKey, ResidueKey>,
    added: Option<(ResidueKey, NewAtom<'_>)>,
    edit: RecordEdit<'_>,
) -> Result<PreviousSlots, String> {
    let mut atoms = HashMap::new();
    let mut previous_slots = Vec::new();
    let mut added = added;
    let mut pending = match edit {
        RecordEdit::AttachAtoms(batch) => batch,
        _ => &[],
    }
    .iter()
    .peekable();
    let mut attached = Vec::new();
    let after_slot = match edit {
        RecordEdit::AddAtom { residue, .. } => old
            .atoms()
            .iter()
            .rposition(|atom| atom.residue() == residue),
        _ => None,
    };
    for (slot, atom) in old.atoms().iter().enumerate() {
        let Some(&residue) = residues.get(&atom.residue()) else {
            continue;
        };
        if matches!(edit, RecordEdit::DeleteAtoms(keys) if keys.contains(&atom.key())) {
            continue;
        }
        let (name, element) = match edit {
            RecordEdit::ChangeAtom {
                atom: key,
                name,
                element,
                ..
            } if key == atom.key() => (
                name.unwrap_or(atom.name()),
                element.unwrap_or_else(|| atom.element()),
            ),
            _ => (atom.name(), atom.element()),
        };
        let key = builder
            .add_atom(AtomSpec {
                residue,
                name: name.to_owned(),
                element,
                alternate_location: atom.alternate_location().map(str::to_owned),
                formal_charge: atom.formal_charge(),
                source_ids: atom.source_ids().clone(),
            })
            .map_err(error_text)?;
        atoms.insert(atom.key(), key);
        previous_slots.push(Some(slot));
        while pending
            .peek()
            .is_some_and(|(parent, _)| *parent == atom.key())
        {
            let Some((_, child)) = pending.next() else {
                break;
            };
            let mut spec = AtomSpec::new(child.name, child.element, residue);
            spec.alternate_location = atom.alternate_location().map(str::to_owned);
            let child_key = builder.add_atom(spec).map_err(error_text)?;
            attached.push((key, child_key));
            previous_slots.push(None);
        }
        if after_slot == Some(slot)
            && let Some((residue, atom)) = added.take()
        {
            builder
                .add_atom(AtomSpec::new(atom.name, atom.element, residue))
                .map_err(error_text)?;
            previous_slots.push(None);
        }
    }
    if let Some((residue, atom)) = added {
        builder
            .add_atom(AtomSpec::new(atom.name, atom.element, residue))
            .map_err(error_text)?;
        previous_slots.push(None);
    }
    if previous_slots.is_empty() {
        return Err("edit would remove every atom; delete the object instead".into());
    }
    let mut bonds = rebuild_bonds(old, builder, &atoms, edit)?;
    for (atom_a, atom_b) in attached {
        builder
            .add_bond(BondSpec {
                atom_a,
                atom_b,
                order: BondOrder::Single,
                kind: BondKind::Covalent,
                source: BondSource::GeometryInferred,
            })
            .map_err(error_text)?;
        bonds.push(None);
    }
    Ok((previous_slots, bonds))
}

fn rebuild_bonds(
    old: &Topology,
    builder: &mut TopologyBuilder,
    atoms: &HashMap<AtomKey, AtomKey>,
    edit: RecordEdit<'_>,
) -> Result<Vec<Option<usize>>, String> {
    let mut bond_slots = Vec::new();
    for (slot, bond) in old.bonds().iter().enumerate() {
        let mut order = bond.order();
        let mut source = bond.source();
        if let RecordEdit::Bond { endpoints, action } = edit
            && same_endpoints(bond, endpoints)
        {
            if matches!(action, BondEdit::Delete) {
                continue;
            }
            if let BondEdit::SetOrder(new_order) = action
                && new_order != order
            {
                order = new_order;
                source = BondSource::ExplicitFile;
            }
        }
        if let (Some(&a), Some(&b)) = (atoms.get(&bond.atom_a()), atoms.get(&bond.atom_b())) {
            builder
                .add_bond(BondSpec {
                    atom_a: a,
                    atom_b: b,
                    order,
                    kind: bond.kind(),
                    source,
                })
                .map_err(error_text)?;
            bond_slots.push(Some(slot));
        }
    }
    if let RecordEdit::Bond {
        endpoints: [a, b],
        action: BondEdit::Add(order),
    } = edit
    {
        builder
            .add_bond(BondSpec {
                atom_a: atoms[&a],
                atom_b: atoms[&b],
                order,
                kind: BondKind::Covalent,
                source: BondSource::ExplicitFile,
            })
            .map_err(error_text)?;
        bond_slots.push(None);
    }
    Ok(bond_slots)
}

fn same_endpoints(bond: &axmol_core::Bond, [a, b]: [AtomKey; 2]) -> bool {
    (bond.atom_a() == a && bond.atom_b() == b) || (bond.atom_a() == b && bond.atom_b() == a)
}

pub(crate) fn ordered_endpoints(mut pair: [AtomKey; 2]) -> [AtomKey; 2] {
    pair.sort_unstable();
    pair
}

fn error_text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn field(value: &str) -> Result<(), String> {
    if value.is_empty()
        || value
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err(format!("expected a nonempty identifier, got {value:?}"));
    }
    Ok(())
}

fn validate_attachments(
    topology: &Topology,
    batch: &[(AtomKey, NewAtom<'_>)],
) -> Result<(), String> {
    if batch.is_empty() {
        return Err("empty atom batch".into());
    }
    let mut names: HashSet<_> = topology
        .atoms()
        .iter()
        .map(|a| (a.residue(), a.name().to_ascii_uppercase()))
        .collect();
    let mut prior = None;
    for &(parent, child) in batch {
        let atom = topology.atom(parent).ok_or("unknown attachment parent")?;
        let slot = topology.atom_index(parent);
        if slot < prior {
            return Err("attachment parents must be in topology order".into());
        }
        prior = slot;
        field(child.name)?;
        if !names.insert((atom.residue(), child.name.to_ascii_uppercase())) {
            return Err(format!(
                "duplicate atom name {} in residue {}",
                child.name,
                atom.residue()
            ));
        }
    }
    Ok(())
}

fn validate_target(topology: &Topology, edit: RecordEdit<'_>) -> Result<(), String> {
    match edit {
        RecordEdit::AttachAtoms(batch) => validate_attachments(topology, batch)?,
        RecordEdit::AddAtom { residue, atom } => {
            if topology.residue(residue).is_none() {
                return Err("unknown residue".into());
            }
            if topology
                .atoms()
                .iter()
                .any(|old| old.residue() == residue && old.name().eq_ignore_ascii_case(atom.name))
            {
                return Err(format!("residue already has an atom named {}", atom.name));
            }
        }
        RecordEdit::ChangeAtom {
            atom,
            name,
            element,
            position,
        } => {
            let atom = topology.atom(atom).ok_or("unknown atom")?;
            if name.is_none() && element.is_none() && position.is_none() {
                return Err("specify at least one atom field to change".into());
            }
            if let Some(name) = name {
                field(name)?;
                if topology.atoms().iter().any(|other| {
                    other.key() != atom.key()
                        && other.residue() == atom.residue()
                        && other.alternate_location() == atom.alternate_location()
                        && other.name().eq_ignore_ascii_case(name)
                }) {
                    return Err(format!(
                        "residue already has an atom named {name} at this alternate location"
                    ));
                }
            }
        }
        RecordEdit::DeleteAtoms(keys)
            if keys.is_empty() || keys.iter().any(|&key| topology.atom(key).is_none()) =>
        {
            return Err("atom deletion requires a nonempty set from this topology".into());
        }
        RecordEdit::DeleteResidues(keys)
            if keys.is_empty() || keys.iter().any(|&key| topology.residue(key).is_none()) =>
        {
            return Err("residue deletion requires a nonempty set from this topology".into());
        }
        RecordEdit::RenameResidue { residue, name } => {
            field(name)?;
            if topology.residue(residue).is_none() {
                return Err("unknown residue".into());
            }
        }
        RecordEdit::Bond {
            endpoints: [a, b],
            action,
        } => {
            if a == b || topology.atom(a).is_none() || topology.atom(b).is_none() {
                return Err("bond editing requires two distinct atoms from this topology".into());
            }
            let existing = topology.bond_between(a, b);
            match (action, existing) {
                (BondEdit::Add(_), Some(_)) => {
                    return Err("a bond already connects the selected atoms".into());
                }
                (BondEdit::SetOrder(_) | BondEdit::Delete, None) => {
                    return Err("no bond connects the selected atoms".into());
                }
                (BondEdit::SetOrder(_), Some(bond)) if bond.kind() != BondKind::Covalent => {
                    return Err("setting bond order requires a covalent bond".into());
                }
                _ => {}
            }
        }
        RecordEdit::SuppressInferredBond([a, b]) => {
            if a == b || topology.atom(a).is_none() || topology.atom(b).is_none() {
                return Err("bond editing requires two distinct atoms from this topology".into());
            }
            if topology.bond_between(a, b).is_some() {
                return Err("delete the topology bond before suppressing distance bonding".into());
            }
        }
        _ => {}
    }
    Ok(())
}

fn add_residue(
    old: &Topology,
    builder: &mut TopologyBuilder,
    chains: &HashMap<ChainKey, ChainKey>,
    chain: &str,
    number: i32,
    insertion: Option<&str>,
    name: &str,
) -> Result<ResidueKey, String> {
    field(chain)?;
    field(name)?;
    if insertion.is_some_and(|code| code.len() != 1 || !code.as_bytes()[0].is_ascii_alphanumeric())
    {
        return Err("insertion code must be one ASCII letter or digit".into());
    }
    let mut matching = old
        .chains()
        .iter()
        .filter(|entry| entry.auth_asym_id().or(entry.label_asym_id()) == Some(chain));
    let target = matching.next();
    if matching.next().is_some() {
        return Err(format!("chain {chain:?} matches multiple chains"));
    }
    if target.is_some_and(|chain| {
        old.residues().iter().any(|residue| {
            residue.chain() == chain.key()
                && residue.insertion_code() == insertion
                && residue
                    .auth_sequence()
                    .or(residue.label_sequence())
                    .and_then(ResidueNumber::numeric)
                    == Some(number)
        })
    }) {
        return Err(format!(
            "residue {number}{} already exists in chain {chain}",
            insertion.unwrap_or_default()
        ));
    }
    let chain = if let Some(target) = target {
        *chains.get(&target.key()).ok_or("unknown chain")?
    } else {
        builder
            .add_chain(ChainSpec {
                auth_asym_id: Some(chain.to_owned()),
                label_asym_id: Some(chain.to_owned()),
            })
            .map_err(error_text)?
    };
    builder
        .add_residue(ResidueSpec {
            chain,
            name: name.to_owned(),
            auth_sequence: Some(ResidueNumber::new(number.to_string())),
            label_sequence: None,
            insertion_code: insertion.map(str::to_owned),
        })
        .map_err(error_text)
}

pub(crate) fn remap_frame(
    frame: &CoordinateFrame,
    topology: &Topology,
    old: &Topology,
    slots: &[Option<usize>],
    added: Option<NewAtom<'_>>,
    moved: Option<(usize, PositionAngstrom)>,
) -> Result<CoordinateFrame, String> {
    remap_positions(
        frame,
        topology,
        old,
        slots,
        added.into_iter().map(|a| a.position),
        moved,
    )
}

fn remap_positions(
    frame: &CoordinateFrame,
    topology: &Topology,
    old: &Topology,
    slots: &[Option<usize>],
    mut added: impl Iterator<Item = PositionAngstrom>,
    moved: Option<(usize, PositionAngstrom)>,
) -> Result<CoordinateFrame, String> {
    let index_at = |slot: usize| old.atom_index(old.atoms()[slot].key()).expect("owned atom");
    let positions = slots
        .iter()
        .map(|slot| match slot {
            Some(i) => moved
                .filter(|(index, _)| index == i)
                .map(|(_, position)| position)
                .or_else(|| frame.position(index_at(*i))),
            None => added.next(),
        })
        .collect();
    let properties = FrameProperties::empty()
        .with_occupancy(
            slots
                .iter()
                .map(|slot| frame.occupancy(index_at((*slot)?)))
                .collect(),
        )
        .with_b_factor(
            slots
                .iter()
                .map(|slot| frame.b_factor(index_at((*slot)?)))
                .collect(),
        );
    let mut result = CoordinateFrame::from_optional_positions(topology, positions, properties)
        .map_err(error_text)?;
    if let Some(cell) = frame.unit_cell() {
        result = result.with_unit_cell(cell);
    }
    if let Some(time) = frame.time_ps() {
        result = result.with_time_ps(time).map_err(error_text)?;
    }
    Ok(result)
}
