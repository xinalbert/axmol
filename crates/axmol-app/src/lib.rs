#![forbid(unsafe_code)]
#![deny(rust_2018_idioms)]

//! Application-owned molecular scene and scene-dependent selection evaluation.
//!
//! The library owns object and instance identity, frame-aware selections,
//! and named queries. Build with `--no-default-features` for headless use.

use std::{
    collections::{HashMap, HashSet},
    error::Error,
    fmt,
    sync::Arc,
};

use axmol_core::{AtomKey, CoordinateFrame, PositionAngstrom, Topology, UnitCell};
use axmol_select::{
    AtomSet, AtomSetError, SelectionExpr, StaticSelectionError, evaluate_selection,
};

/// Stable runtime identity for a document object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ObjectKey(u32);

impl ObjectKey {
    /// Returns the opaque one-based identity.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

/// Stable runtime identity for a scene instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InstanceKey(u32);

impl InstanceKey {
    /// Returns the opaque one-based identity.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

/// Monotonic document scene revision for invalidating frozen selections.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SceneRevision(u64);

impl SceneRevision {
    /// Returns the opaque revision number.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Translation-only instance transform in angstroms.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InstanceTransform {
    translation_angstrom: [f64; 3],
}

impl InstanceTransform {
    /// Identity transform.
    #[must_use]
    pub const fn identity() -> Self {
        Self {
            translation_angstrom: [0.0; 3],
        }
    }

    /// Creates a finite translation-only transform.
    ///
    /// # Errors
    ///
    /// Returns [`DocumentError::InvalidTransform`] when any component is non-finite.
    pub fn translation(translation_angstrom: [f64; 3]) -> Result<Self, DocumentError> {
        if translation_angstrom.into_iter().all(f64::is_finite) {
            Ok(Self {
                translation_angstrom,
            })
        } else {
            Err(DocumentError::InvalidTransform {
                translation_angstrom,
            })
        }
    }

    /// Returns the translation in angstroms.
    #[must_use]
    pub const fn translation_angstrom(self) -> [f64; 3] {
        self.translation_angstrom
    }

    fn apply(self, position: PositionAngstrom) -> PositionAngstrom {
        [
            position[0] + self.translation_angstrom[0],
            position[1] + self.translation_angstrom[1],
            position[2] + self.translation_angstrom[2],
        ]
    }

    fn is_identity(self) -> bool {
        self.translation_angstrom
            .into_iter()
            .all(|value| matches!(value.to_bits(), 0 | 0x8000_0000_0000_0000))
    }
}

/// One immutable molecular object stored by [`Document`].
#[derive(Debug, Clone)]
pub struct MolecularObject {
    key: ObjectKey,
    name: String,
    topology: Arc<Topology>,
    frame: Arc<CoordinateFrame>,
}

impl MolecularObject {
    /// Returns the runtime object identity.
    #[must_use]
    pub const fn key(&self) -> ObjectKey {
        self.key
    }
    /// Returns the unique document-local object name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Returns immutable topology data.
    #[must_use]
    pub fn topology(&self) -> &Topology {
        &self.topology
    }
    /// Shares the immutable topology with a background reader.
    #[must_use]
    pub fn shared_topology(&self) -> Arc<Topology> {
        Arc::clone(&self.topology)
    }
    /// Returns the displayed coordinate frame.
    #[must_use]
    pub fn frame(&self) -> &CoordinateFrame {
        &self.frame
    }
}

#[derive(Debug, Clone, Copy)]
struct SceneInstance {
    key: InstanceKey,
    object: ObjectKey,
    transform: InstanceTransform,
}

/// One selected stable atom with its object and instance context retained.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SceneAtomRef {
    object: ObjectKey,
    instance: InstanceKey,
    atom: AtomKey,
}

impl SceneAtomRef {
    /// Returns the containing object.
    #[must_use]
    pub const fn object(self) -> ObjectKey {
        self.object
    }
    /// Returns the containing scene instance.
    #[must_use]
    pub const fn instance(self) -> InstanceKey {
        self.instance
    }
    /// Returns the stable topology atom key.
    #[must_use]
    pub const fn atom(self) -> AtomKey {
        self.atom
    }
}

#[derive(Debug, Clone)]
struct ScopedAtomSet {
    instance: InstanceKey,
    atoms: AtomSet,
}

/// A scene-revision-bound selection partitioned by instance.
#[derive(Debug, Clone)]
pub struct SceneAtomSet {
    scene_revision: SceneRevision,
    entries: Vec<ScopedAtomSet>,
}

impl SceneAtomSet {
    /// Returns the scene revision this frozen selection requires.
    #[must_use]
    pub const fn scene_revision(&self) -> SceneRevision {
        self.scene_revision
    }

    /// Returns the number of selected atoms across all instances.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.iter().map(|entry| entry.atoms.len()).sum()
    }

    /// Returns whether no atoms are selected.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.iter().all(|entry| entry.atoms.is_empty())
    }

    /// Returns contextual atom references after validating the document revision.
    ///
    /// # Errors
    ///
    /// Returns an error if the selection is stale or no longer maps to document state.
    pub fn atom_refs(&self, document: &Document) -> Result<Vec<SceneAtomRef>, DocumentError> {
        document.ensure_selection_revision(self)?;
        let mut refs = Vec::new();
        for entry in &self.entries {
            let instance = document.instance(entry.instance)?;
            let object = document.object(instance.object)?;
            for atom in entry
                .atoms
                .atom_keys(object.topology())
                .map_err(DocumentError::AtomSet)?
            {
                refs.push(SceneAtomRef {
                    object: object.key,
                    instance: entry.instance,
                    atom,
                });
            }
        }
        Ok(refs)
    }
}

#[derive(Debug, Clone)]
enum NamedSelection {
    Frozen(SceneAtomSet),
    Live(SelectionExpr),
}

/// Distance mode selected explicitly by the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DistanceMode {
    /// Euclidean scene-space distance.
    Cartesian,
    /// Minimum-image distance for a compatible, untransformed single instance.
    MinimumImage,
}

/// Application-owned object/instance scene and named selection store.
#[derive(Debug, Clone)]
pub struct Document {
    revision: SceneRevision,
    next_object: u32,
    next_instance: u32,
    objects: Vec<MolecularObject>,
    instances: Vec<SceneInstance>,
    named: HashMap<String, NamedSelection>,
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

impl Document {
    /// Creates an empty scene document.
    #[must_use]
    pub fn new() -> Self {
        Self {
            revision: SceneRevision(1),
            next_object: 1,
            next_instance: 1,
            objects: Vec::new(),
            instances: Vec::new(),
            named: HashMap::new(),
        }
    }

    /// Returns the revision that invalidates frozen scene selections.
    #[must_use]
    pub const fn scene_revision(&self) -> SceneRevision {
        self.revision
    }

    /// Returns stored objects in insertion order.
    #[must_use]
    pub fn objects(&self) -> &[MolecularObject] {
        &self.objects
    }

    /// Returns the instance created with this object.
    #[must_use]
    pub fn identity_instance(&self, object: ObjectKey) -> Option<InstanceKey> {
        self.instances
            .iter()
            .find(|instance| instance.object == object)
            .map(|instance| instance.key)
    }

    /// Resolves a topology atom key in an instance.
    #[must_use]
    pub fn scene_atom(&self, instance: InstanceKey, atom: AtomKey) -> Option<SceneAtomRef> {
        let object = self.instance(instance).ok()?.object;
        self.object(object).ok()?.topology.atom(atom)?;
        Some(SceneAtomRef {
            object,
            instance,
            atom,
        })
    }

    /// Updates the displayed coordinates while retaining object and instance identity.
    ///
    /// # Errors
    ///
    /// Rejects an unknown object, an incompatible frame, or revision exhaustion.
    pub fn set_object_frame(
        &mut self,
        object: ObjectKey,
        frame: Arc<CoordinateFrame>,
    ) -> Result<(), DocumentError> {
        let index = self
            .objects
            .iter()
            .position(|entry| entry.key == object)
            .ok_or(DocumentError::UnknownObject { object })?;
        if !frame.is_compatible_with(&self.objects[index].topology) {
            return Err(DocumentError::FrameTopologyMismatch);
        }
        self.bump_revision()?;
        self.objects[index].frame = frame;
        Ok(())
    }

    /// Adds an object and its identity instance.
    ///
    /// # Errors
    ///
    /// Rejects duplicate names, topology/frame mismatch, or key exhaustion.
    pub fn add_object(
        &mut self,
        name: impl Into<String>,
        topology: Arc<Topology>,
        frame: Arc<CoordinateFrame>,
    ) -> Result<ObjectKey, DocumentError> {
        let name = name.into();
        if self.objects.iter().any(|object| object.name == name) {
            return Err(DocumentError::DuplicateObjectName { name });
        }
        if !frame.is_compatible_with(&topology) {
            return Err(DocumentError::FrameTopologyMismatch);
        }
        let key = self.allocate_object()?;
        self.objects.push(MolecularObject {
            key,
            name,
            topology,
            frame,
        });
        let instance = self.allocate_instance()?;
        self.instances.push(SceneInstance {
            key: instance,
            object: key,
            transform: InstanceTransform::identity(),
        });
        self.bump_revision()?;
        Ok(key)
    }

    /// Adds another scene instance of an existing object.
    ///
    /// # Errors
    ///
    /// Returns an error for an unknown object, invalid transform, or key exhaustion.
    pub fn add_instance(
        &mut self,
        object: ObjectKey,
        transform: InstanceTransform,
    ) -> Result<InstanceKey, DocumentError> {
        self.object(object)?;
        let key = self.allocate_instance()?;
        self.instances.push(SceneInstance {
            key,
            object,
            transform,
        });
        self.bump_revision()?;
        Ok(key)
    }

    /// Stores a named frozen selection at the current scene revision.
    ///
    /// # Errors
    ///
    /// Rejects a selection from another scene revision.
    pub fn define_named_snapshot(
        &mut self,
        name: impl Into<String>,
        selection: SceneAtomSet,
    ) -> Result<(), DocumentError> {
        self.ensure_selection_revision(&selection)?;
        self.named
            .insert(name.into(), NamedSelection::Frozen(selection));
        Ok(())
    }

    /// Stores an explicitly live named query, evaluated against current scene state.
    pub fn define_named_query(&mut self, name: impl Into<String>, expression: SelectionExpr) {
        self.named
            .insert(name.into(), NamedSelection::Live(expression));
    }

    /// Evaluates `expression` in the current scene using the requested distance mode.
    ///
    /// `within` includes subject atoms at exactly the cutoff. `around` evaluates
    /// neighbors of its source but removes the source members themselves.
    ///
    /// # Errors
    ///
    /// Returns errors for unknown/stale named selections, cycles, incompatible
    /// topology selections, or invalid minimum-image PBC operands.
    pub fn evaluate(
        &self,
        expression: &SelectionExpr,
        distance_mode: DistanceMode,
    ) -> Result<SceneAtomSet, DocumentError> {
        self.evaluate_inner(expression, distance_mode, &mut HashSet::new())
    }

    fn evaluate_inner(
        &self,
        expression: &SelectionExpr,
        distance_mode: DistanceMode,
        resolving: &mut HashSet<String>,
    ) -> Result<SceneAtomSet, DocumentError> {
        match expression {
            SelectionExpr::Object(name) => {
                Ok(self.filter_instances(|object, _| object.name == *name))
            }
            SelectionExpr::Instance(raw) => {
                Ok(self.filter_instances(|_, instance| instance.key.get() == *raw))
            }
            SelectionExpr::Named(name) => self.resolve_named(name, distance_mode, resolving),
            SelectionExpr::Within {
                subject,
                distance_angstrom,
                target,
            } => {
                let subject = self.evaluate_inner(subject, distance_mode, resolving)?;
                let target = self.evaluate_inner(target, distance_mode, resolving)?;
                self.within(&subject, &target, *distance_angstrom, distance_mode)
            }
            SelectionExpr::Around {
                source,
                distance_angstrom,
            } => {
                let source = self.evaluate_inner(source, distance_mode, resolving)?;
                let nearby = self.within(
                    &self.all_atoms(),
                    &source,
                    *distance_angstrom,
                    distance_mode,
                )?;
                self.difference(&nearby, &source)
            }
            SelectionExpr::ByResidue(inner) => {
                self.by_residue(&self.evaluate_inner(inner, distance_mode, resolving)?)
            }
            SelectionExpr::Not(inner) => self.difference(
                &self.all_atoms(),
                &self.evaluate_inner(inner, distance_mode, resolving)?,
            ),
            SelectionExpr::And(left, right) => self.intersection(
                &self.evaluate_inner(left, distance_mode, resolving)?,
                &self.evaluate_inner(right, distance_mode, resolving)?,
            ),
            SelectionExpr::Or(left, right) => self.union(
                &self.evaluate_inner(left, distance_mode, resolving)?,
                &self.evaluate_inner(right, distance_mode, resolving)?,
            ),
            _ => self.evaluate_static(expression),
        }
    }

    fn evaluate_static(&self, expression: &SelectionExpr) -> Result<SceneAtomSet, DocumentError> {
        let mut entries = Vec::new();
        for instance in &self.instances {
            let object = self.object(instance.object)?;
            let atoms = evaluate_selection(object.topology(), expression)
                .map_err(DocumentError::StaticSelection)?;
            entries.push(ScopedAtomSet {
                instance: instance.key,
                atoms,
            });
        }
        Ok(SceneAtomSet {
            scene_revision: self.revision,
            entries,
        })
    }

    fn resolve_named(
        &self,
        name: &str,
        distance_mode: DistanceMode,
        resolving: &mut HashSet<String>,
    ) -> Result<SceneAtomSet, DocumentError> {
        let named = self
            .named
            .get(name)
            .ok_or_else(|| DocumentError::UnknownNamedSelection {
                name: name.to_owned(),
            })?;
        match named {
            NamedSelection::Frozen(selection) => {
                self.ensure_selection_revision(selection)?;
                Ok(selection.clone())
            }
            NamedSelection::Live(expression) => {
                if !resolving.insert(name.to_owned()) {
                    return Err(DocumentError::NamedSelectionCycle {
                        name: name.to_owned(),
                    });
                }
                let evaluated = self.evaluate_inner(expression, distance_mode, resolving);
                resolving.remove(name);
                evaluated
            }
        }
    }

    fn all_atoms(&self) -> SceneAtomSet {
        let entries = self
            .instances
            .iter()
            .filter_map(|instance| {
                self.object(instance.object)
                    .ok()
                    .map(|object| ScopedAtomSet {
                        instance: instance.key,
                        atoms: AtomSet::all(object.topology()),
                    })
            })
            .collect();
        SceneAtomSet {
            scene_revision: self.revision,
            entries,
        }
    }

    fn filter_instances(
        &self,
        predicate: impl Fn(&MolecularObject, SceneInstance) -> bool,
    ) -> SceneAtomSet {
        let entries = self
            .instances
            .iter()
            .filter_map(|instance| {
                self.object(instance.object)
                    .ok()
                    .filter(|object| predicate(object, *instance))
                    .map(|object| ScopedAtomSet {
                        instance: instance.key,
                        atoms: AtomSet::all(object.topology()),
                    })
            })
            .collect();
        SceneAtomSet {
            scene_revision: self.revision,
            entries,
        }
    }

    fn union(
        &self,
        left: &SceneAtomSet,
        right: &SceneAtomSet,
    ) -> Result<SceneAtomSet, DocumentError> {
        self.combine(left, right, SetOperation::Union)
    }
    fn intersection(
        &self,
        left: &SceneAtomSet,
        right: &SceneAtomSet,
    ) -> Result<SceneAtomSet, DocumentError> {
        self.combine(left, right, SetOperation::Intersection)
    }
    fn difference(
        &self,
        left: &SceneAtomSet,
        right: &SceneAtomSet,
    ) -> Result<SceneAtomSet, DocumentError> {
        self.combine(left, right, SetOperation::Difference)
    }

    fn combine(
        &self,
        left: &SceneAtomSet,
        right: &SceneAtomSet,
        operation: SetOperation,
    ) -> Result<SceneAtomSet, DocumentError> {
        self.ensure_selection_revision(left)?;
        self.ensure_selection_revision(right)?;
        let mut entries = Vec::new();
        for instance in &self.instances {
            let object = self.object(instance.object)?;
            let left_atoms = left
                .entries
                .iter()
                .find(|entry| entry.instance == instance.key)
                .map(|entry| &entry.atoms)
                .cloned()
                .unwrap_or_else(|| AtomSet::empty(object.topology()));
            let right_atoms = right
                .entries
                .iter()
                .find(|entry| entry.instance == instance.key)
                .map(|entry| &entry.atoms)
                .cloned()
                .unwrap_or_else(|| AtomSet::empty(object.topology()));
            let atoms = match operation {
                SetOperation::Union => left_atoms.union(&right_atoms),
                SetOperation::Intersection => left_atoms.intersection(&right_atoms),
                SetOperation::Difference => left_atoms.difference(&right_atoms),
            }
            .map_err(DocumentError::AtomSet)?;
            entries.push(ScopedAtomSet {
                instance: instance.key,
                atoms,
            });
        }
        Ok(SceneAtomSet {
            scene_revision: self.revision,
            entries,
        })
    }

    fn by_residue(&self, selection: &SceneAtomSet) -> Result<SceneAtomSet, DocumentError> {
        self.ensure_selection_revision(selection)?;
        let mut entries = Vec::new();
        for entry in &selection.entries {
            let instance = self.instance(entry.instance)?;
            let object = self.object(instance.object)?;
            let mut residues = HashSet::new();
            for atom_key in entry
                .atoms
                .atom_keys(object.topology())
                .map_err(DocumentError::AtomSet)?
            {
                if let Some(atom) = object.topology().atom(atom_key) {
                    residues.insert(atom.residue());
                }
            }
            let keys = object
                .topology()
                .atoms()
                .iter()
                .filter(|atom| residues.contains(&atom.residue()))
                .map(axmol_core::Atom::key);
            entries.push(ScopedAtomSet {
                instance: entry.instance,
                atoms: AtomSet::from_atom_keys(object.topology(), keys)
                    .map_err(DocumentError::AtomSet)?,
            });
        }
        Ok(SceneAtomSet {
            scene_revision: self.revision,
            entries,
        })
    }

    fn within(
        &self,
        subject: &SceneAtomSet,
        target: &SceneAtomSet,
        cutoff: f64,
        mode: DistanceMode,
    ) -> Result<SceneAtomSet, DocumentError> {
        self.ensure_selection_revision(subject)?;
        self.ensure_selection_revision(target)?;
        let targets = self.positions(target)?;
        let mut entries = Vec::new();
        for entry in &subject.entries {
            let instance = self.instance(entry.instance)?;
            let object = self.object(instance.object)?;
            let mut keys = Vec::new();
            for point in self.positions_for_entry(entry)? {
                let mut nearby = false;
                for target_point in &targets {
                    if Self::distance_at_most(point, *target_point, cutoff, mode)? {
                        nearby = true;
                        break;
                    }
                }
                if nearby {
                    keys.push(point.atom);
                }
            }
            entries.push(ScopedAtomSet {
                instance: entry.instance,
                atoms: AtomSet::from_atom_keys(object.topology(), keys)
                    .map_err(DocumentError::AtomSet)?,
            });
        }
        Ok(SceneAtomSet {
            scene_revision: self.revision,
            entries,
        })
    }

    fn positions(&self, selection: &SceneAtomSet) -> Result<Vec<PositionedAtom>, DocumentError> {
        let mut positions = Vec::new();
        for entry in &selection.entries {
            positions.extend(self.positions_for_entry(entry)?);
        }
        Ok(positions)
    }

    fn positions_for_entry(
        &self,
        entry: &ScopedAtomSet,
    ) -> Result<Vec<PositionedAtom>, DocumentError> {
        let instance = self.instance(entry.instance)?;
        let object = self.object(instance.object)?;
        let mut positions = Vec::new();
        for atom in entry
            .atoms
            .atom_keys(object.topology())
            .map_err(DocumentError::AtomSet)?
        {
            let Some(index) = object.topology().atom_index(atom) else {
                continue;
            };
            let Some(local) = object.frame().position(index) else {
                continue;
            };
            positions.push(PositionedAtom {
                atom,
                instance: instance.key,
                transform: instance.transform,
                cell: object.frame().unit_cell(),
                position: instance.transform.apply(local),
            });
        }
        Ok(positions)
    }

    fn distance_at_most(
        first: PositionedAtom,
        second: PositionedAtom,
        cutoff: f64,
        mode: DistanceMode,
    ) -> Result<bool, DocumentError> {
        let delta = match mode {
            DistanceMode::Cartesian => subtract(first.position, second.position),
            DistanceMode::MinimumImage => {
                if first.instance != second.instance {
                    return Err(DocumentError::PbcDifferentInstances {
                        first: first.instance,
                        second: second.instance,
                    });
                }
                if !first.transform.is_identity() || !second.transform.is_identity() {
                    return Err(DocumentError::PbcTransformedInstance {
                        instance: first.instance,
                    });
                }
                let first_cell = first.cell.ok_or(DocumentError::PbcMissingUnitCell {
                    instance: first.instance,
                })?;
                let second_cell = second.cell.ok_or(DocumentError::PbcMissingUnitCell {
                    instance: second.instance,
                })?;
                if first_cell != second_cell {
                    return Err(DocumentError::PbcIncompatibleUnitCell);
                }
                minimum_image(subtract(first.position, second.position), first_cell)
                    .ok_or(DocumentError::PbcIncompatibleUnitCell)?
            }
        };
        Ok(dot(delta, delta) <= cutoff * cutoff)
    }

    fn ensure_selection_revision(&self, selection: &SceneAtomSet) -> Result<(), DocumentError> {
        if selection.scene_revision == self.revision {
            Ok(())
        } else {
            Err(DocumentError::StaleSelection {
                expected: self.revision,
                found: selection.scene_revision,
            })
        }
    }

    /// Returns the object identified by a document-local key.
    ///
    /// # Errors
    /// Returns an error if the object is unavailable.
    pub fn object(&self, key: ObjectKey) -> Result<&MolecularObject, DocumentError> {
        self.objects
            .iter()
            .find(|object| object.key == key)
            .ok_or(DocumentError::UnknownObject { object: key })
    }
    fn instance(&self, key: InstanceKey) -> Result<SceneInstance, DocumentError> {
        self.instances
            .iter()
            .find(|instance| instance.key == key)
            .copied()
            .ok_or(DocumentError::UnknownInstance { instance: key })
    }
    fn allocate_object(&mut self) -> Result<ObjectKey, DocumentError> {
        let key = ObjectKey(self.next_object);
        self.next_object = self
            .next_object
            .checked_add(1)
            .ok_or(DocumentError::KeyExhausted)?;
        Ok(key)
    }
    fn allocate_instance(&mut self) -> Result<InstanceKey, DocumentError> {
        let key = InstanceKey(self.next_instance);
        self.next_instance = self
            .next_instance
            .checked_add(1)
            .ok_or(DocumentError::KeyExhausted)?;
        Ok(key)
    }
    fn bump_revision(&mut self) -> Result<(), DocumentError> {
        self.revision = SceneRevision(
            self.revision
                .0
                .checked_add(1)
                .ok_or(DocumentError::RevisionExhausted)?,
        );
        Ok(())
    }
}

#[derive(Debug, Clone, Copy)]
enum SetOperation {
    Union,
    Intersection,
    Difference,
}

#[derive(Debug, Clone, Copy)]
struct PositionedAtom {
    atom: AtomKey,
    instance: InstanceKey,
    transform: InstanceTransform,
    cell: Option<UnitCell>,
    position: PositionAngstrom,
}

fn subtract(left: PositionAngstrom, right: PositionAngstrom) -> PositionAngstrom {
    [left[0] - right[0], left[1] - right[1], left[2] - right[2]]
}
fn dot(left: PositionAngstrom, right: PositionAngstrom) -> f64 {
    left[0] * right[0] + left[1] * right[1] + left[2] * right[2]
}

fn minimum_image(delta: PositionAngstrom, cell: UnitCell) -> Option<PositionAngstrom> {
    let matrix = lattice_matrix(cell);
    let fractional = multiply_matrix_vector(inverse_matrix(matrix)?, delta);
    let wrapped = [
        fractional[0] - fractional[0].round(),
        fractional[1] - fractional[1].round(),
        fractional[2] - fractional[2].round(),
    ];
    Some(multiply_matrix_vector(matrix, wrapped))
}

fn lattice_matrix(cell: UnitCell) -> [[f64; 3]; 3] {
    let [a, b, c] = cell.lengths_angstrom();
    let [alpha, beta, gamma] = cell.angles_degrees().map(f64::to_radians);
    let cos_alpha = alpha.cos();
    let cos_beta = beta.cos();
    let cos_gamma = gamma.cos();
    let sin_gamma = gamma.sin();
    let cx = c * cos_beta;
    let cy = c * (cos_alpha - cos_beta * cos_gamma) / sin_gamma;
    let cz = (c * c - cx * cx - cy * cy).max(0.0).sqrt();
    [
        [a, b * cos_gamma, cx],
        [0.0, b * sin_gamma, cy],
        [0.0, 0.0, cz],
    ]
}

fn inverse_matrix(matrix: [[f64; 3]; 3]) -> Option<[[f64; 3]; 3]> {
    let determinant = matrix[0][0] * (matrix[1][1] * matrix[2][2] - matrix[1][2] * matrix[2][1])
        - matrix[0][1] * (matrix[1][0] * matrix[2][2] - matrix[1][2] * matrix[2][0])
        + matrix[0][2] * (matrix[1][0] * matrix[2][1] - matrix[1][1] * matrix[2][0]);
    (determinant.abs() > f64::EPSILON).then(|| {
        let reciprocal = 1.0 / determinant;
        [
            [
                (matrix[1][1] * matrix[2][2] - matrix[1][2] * matrix[2][1]) * reciprocal,
                (matrix[0][2] * matrix[2][1] - matrix[0][1] * matrix[2][2]) * reciprocal,
                (matrix[0][1] * matrix[1][2] - matrix[0][2] * matrix[1][1]) * reciprocal,
            ],
            [
                (matrix[1][2] * matrix[2][0] - matrix[1][0] * matrix[2][2]) * reciprocal,
                (matrix[0][0] * matrix[2][2] - matrix[0][2] * matrix[2][0]) * reciprocal,
                (matrix[0][2] * matrix[1][0] - matrix[0][0] * matrix[1][2]) * reciprocal,
            ],
            [
                (matrix[1][0] * matrix[2][1] - matrix[1][1] * matrix[2][0]) * reciprocal,
                (matrix[0][1] * matrix[2][0] - matrix[0][0] * matrix[2][1]) * reciprocal,
                (matrix[0][0] * matrix[1][1] - matrix[0][1] * matrix[1][0]) * reciprocal,
            ],
        ]
    })
}

fn multiply_matrix_vector(matrix: [[f64; 3]; 3], vector: PositionAngstrom) -> PositionAngstrom {
    [
        dot(matrix[0], vector),
        dot(matrix[1], vector),
        dot(matrix[2], vector),
    ]
}

/// Failure while modifying or evaluating a [`Document`].
#[derive(Debug)]
pub enum DocumentError {
    DuplicateObjectName {
        name: String,
    },
    FrameTopologyMismatch,
    InvalidTransform {
        translation_angstrom: [f64; 3],
    },
    UnknownObject {
        object: ObjectKey,
    },
    UnknownInstance {
        instance: InstanceKey,
    },
    UnknownNamedSelection {
        name: String,
    },
    NamedSelectionCycle {
        name: String,
    },
    StaleSelection {
        expected: SceneRevision,
        found: SceneRevision,
    },
    PbcDifferentInstances {
        first: InstanceKey,
        second: InstanceKey,
    },
    PbcTransformedInstance {
        instance: InstanceKey,
    },
    PbcMissingUnitCell {
        instance: InstanceKey,
    },
    PbcIncompatibleUnitCell,
    AtomSet(AtomSetError),
    StaticSelection(StaticSelectionError),
    KeyExhausted,
    RevisionExhausted,
}

impl fmt::Display for DocumentError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateObjectName { name } => {
                write!(formatter, "object name {name:?} already exists")
            }
            Self::FrameTopologyMismatch => {
                formatter.write_str("coordinate frame is incompatible with topology")
            }
            Self::InvalidTransform { .. } => {
                formatter.write_str("instance transform contains a non-finite translation")
            }
            Self::UnknownObject { object } => write!(formatter, "unknown object {}", object.get()),
            Self::UnknownInstance { instance } => {
                write!(formatter, "unknown instance {}", instance.get())
            }
            Self::UnknownNamedSelection { name } => {
                write!(formatter, "unknown named selection {name:?}")
            }
            Self::NamedSelectionCycle { name } => {
                write!(formatter, "named selection cycle includes {name:?}")
            }
            Self::StaleSelection { expected, found } => write!(
                formatter,
                "selection revision {} is stale; scene is revision {}",
                found.get(),
                expected.get()
            ),
            Self::PbcDifferentInstances { .. } => {
                formatter.write_str("minimum-image PBC requires atoms from one instance")
            }
            Self::PbcTransformedInstance { .. } => {
                formatter.write_str("minimum-image PBC requires an untransformed instance")
            }
            Self::PbcMissingUnitCell { .. } => {
                formatter.write_str("minimum-image PBC requires a unit cell")
            }
            Self::PbcIncompatibleUnitCell => {
                formatter.write_str("minimum-image PBC requires compatible unit cells")
            }
            Self::AtomSet(error) => error.fmt(formatter),
            Self::StaticSelection(error) => error.fmt(formatter),
            Self::KeyExhausted => formatter.write_str("document key space is exhausted"),
            Self::RevisionExhausted => formatter.write_str("scene revision is exhausted"),
        }
    }
}
impl Error for DocumentError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::AtomSet(error) => Some(error),
            Self::StaticSelection(error) => Some(error),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axmol_core::{
        AtomSpec, ChainSpec, FrameProperties, ResidueNumber, ResidueSpec, TopologyBuilder, UnitCell,
    };
    use axmol_select::parse_selection;

    fn structure(
        positions: Vec<Option<[f64; 3]>>,
        cell: bool,
    ) -> (Arc<Topology>, Arc<CoordinateFrame>) {
        let mut builder = TopologyBuilder::new();
        let chain = builder
            .add_chain(ChainSpec {
                auth_asym_id: Some("A".to_owned()),
                label_asym_id: Some("LA".to_owned()),
            })
            .unwrap();
        let first = builder
            .add_residue(ResidueSpec {
                chain,
                name: "GLY".to_owned(),
                auth_sequence: Some(ResidueNumber::new("1")),
                label_sequence: Some(ResidueNumber::new("1")),
                insertion_code: None,
            })
            .unwrap();
        let second = builder
            .add_residue(ResidueSpec {
                chain,
                name: "LIG".to_owned(),
                auth_sequence: Some(ResidueNumber::new("2")),
                label_sequence: Some(ResidueNumber::new("2")),
                insertion_code: None,
            })
            .unwrap();
        builder
            .add_atom(AtomSpec::new(
                "CA",
                axmol_core::Element::from_symbol("C").unwrap(),
                first,
            ))
            .unwrap();
        builder
            .add_atom(AtomSpec::new(
                "CB",
                axmol_core::Element::from_symbol("C").unwrap(),
                first,
            ))
            .unwrap();
        builder
            .add_atom(AtomSpec::new(
                "O",
                axmol_core::Element::from_symbol("O").unwrap(),
                second,
            ))
            .unwrap();
        let topology = Arc::new(builder.build().unwrap());
        let frame = CoordinateFrame::from_optional_positions(
            &topology,
            positions,
            FrameProperties::empty(),
        )
        .unwrap();
        let frame = if cell {
            Arc::new(frame.with_unit_cell(UnitCell::new([10.0; 3], [90.0; 3]).unwrap()))
        } else {
            Arc::new(frame)
        };
        (topology, frame)
    }

    #[test]
    fn spatial_selection_preserves_object_and_instance_membership() {
        let (topology, frame) = structure(
            vec![
                Some([0.0, 0.0, 0.0]),
                Some([0.5, 0.0, 0.0]),
                Some([5.0, 0.0, 0.0]),
            ],
            false,
        );
        let mut document = Document::new();
        document
            .add_object("protein", topology.clone(), frame.clone())
            .unwrap();
        let object = document.add_object("ligand", topology, frame).unwrap();
        let shifted = document
            .add_instance(
                object,
                InstanceTransform::translation([20.0, 0.0, 0.0]).unwrap(),
            )
            .unwrap();
        let selection = document
            .evaluate(
                &parse_selection("object protein within 1 of object ligand").unwrap(),
                DistanceMode::Cartesian,
            )
            .unwrap();
        assert_eq!(selection.len(), 3);
        assert!(
            selection
                .atom_refs(&document)
                .unwrap()
                .iter()
                .all(|atom| atom.object() != object || atom.instance() != shifted)
        );
    }

    #[test]
    fn around_excludes_source_and_byres_expands_within_instance() {
        let (topology, frame) = structure(
            vec![
                Some([0.0, 0.0, 0.0]),
                Some([0.5, 0.0, 0.0]),
                Some([4.0, 0.0, 0.0]),
            ],
            false,
        );
        let mut document = Document::new();
        document.add_object("molecule", topology, frame).unwrap();
        let around = document
            .evaluate(
                &parse_selection("name CA around 1").unwrap(),
                DistanceMode::Cartesian,
            )
            .unwrap();
        assert_eq!(around.len(), 1);
        let residues = document
            .evaluate(
                &parse_selection("byres (name CA)").unwrap(),
                DistanceMode::Cartesian,
            )
            .unwrap();
        assert_eq!(residues.len(), 2);
    }

    #[test]
    fn minimum_image_is_explicit_and_requires_one_untransformed_instance() {
        let (topology, frame) = structure(
            vec![
                Some([0.1, 0.0, 0.0]),
                Some([9.9, 0.0, 0.0]),
                Some([5.0, 0.0, 0.0]),
            ],
            true,
        );
        let mut document = Document::new();
        document.add_object("cell", topology, frame).unwrap();
        let expression = parse_selection("name CA within 0.5 of name CB").unwrap();
        assert_eq!(
            document
                .evaluate(&expression, DistanceMode::Cartesian)
                .unwrap()
                .len(),
            0
        );
        assert_eq!(
            document
                .evaluate(&expression, DistanceMode::MinimumImage)
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn frozen_and_live_named_selections_reject_stale_and_cycles() {
        let (topology, frame) = structure(
            vec![
                Some([0.0, 0.0, 0.0]),
                Some([1.0, 0.0, 0.0]),
                Some([2.0, 0.0, 0.0]),
            ],
            false,
        );
        let mut document = Document::new();
        document
            .add_object("molecule", topology.clone(), frame.clone())
            .unwrap();
        let snapshot = document
            .evaluate(
                &parse_selection("name CA").unwrap(),
                DistanceMode::Cartesian,
            )
            .unwrap();
        document.define_named_snapshot("frozen", snapshot).unwrap();
        document.add_object("second", topology, frame).unwrap();
        assert!(matches!(
            document.evaluate(&parse_selection("frozen").unwrap(), DistanceMode::Cartesian),
            Err(DocumentError::StaleSelection { .. })
        ));
        document.define_named_query("a", parse_selection("b").unwrap());
        document.define_named_query("b", parse_selection("a").unwrap());
        assert!(matches!(
            document.evaluate(&parse_selection("a").unwrap(), DistanceMode::Cartesian),
            Err(DocumentError::NamedSelectionCycle { .. })
        ));
    }
}
