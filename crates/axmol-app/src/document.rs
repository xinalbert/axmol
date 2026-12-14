//! Document objects, instances and frame-aware scene selections.

use std::{
    collections::{HashMap, HashSet},
    error::Error,
    fmt,
    sync::Arc,
};

use axmol_core::{AtomKey, CoordinateFrame, PositionAngstrom, Topology, UnitCell};

use crate::select::{
    self, AtomSet, AtomSetError, CartesianPositionIndex, SelectionExpr, StaticSelectionError,
    evaluate_selection,
};

mod periodic;

use periodic::OrthogonalPositionIndex;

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
    /// Shares the displayed coordinate frame with a background reader.
    #[must_use]
    pub fn shared_frame(&self) -> Arc<CoordinateFrame> {
        Arc::clone(&self.frame)
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct SceneInstance {
    key: InstanceKey,
    pub(crate) object: ObjectKey,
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
pub(crate) struct ScopedAtomSet {
    pub(crate) instance: InstanceKey,
    pub(crate) atoms: AtomSet,
}

/// A scene-revision-bound selection partitioned by instance.
#[derive(Debug, Clone)]
pub struct SceneAtomSet {
    scene_revision: SceneRevision,
    pub(crate) entries: Vec<ScopedAtomSet>,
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
    // Sorted by key for lookup and canonical scene selection order.
    instances: Vec<SceneInstance>,
    named: HashMap<String, NamedSelection>,
    case_insensitive_selection_names: bool,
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
            case_insensitive_selection_names: false,
        }
    }

    /// Returns the revision that invalidates evaluated scene selections.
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

    /// Removes one object, its instances, and their members in named snapshots.
    ///
    /// # Errors
    ///
    /// Reports an unknown object or revision exhaustion.
    pub fn remove_object(&mut self, object: ObjectKey) -> Result<(), DocumentError> {
        self.object(object)?;
        self.bump_revision()?;
        let removed: HashSet<_> = self
            .instances
            .iter()
            .filter(|instance| instance.object == object)
            .map(|instance| instance.key)
            .collect();
        self.objects.retain(|entry| entry.key != object);
        self.instances.retain(|instance| instance.object != object);
        for selection in self.named.values_mut() {
            if let NamedSelection::Frozen(selection) = selection {
                selection
                    .entries
                    .retain(|entry| !removed.contains(&entry.instance));
            }
        }
        Ok(())
    }

    /// Restore selected object identities and named selections from an undo snapshot.
    /// Unrelated objects keep their current coordinates; allocation counters never rewind.
    ///
    /// # Errors
    /// Reports scene revision exhaustion before changing state.
    pub fn restore_object_subset(
        &mut self,
        snapshot: &Self,
        objects: &[ObjectKey],
    ) -> Result<(), DocumentError> {
        self.bump_revision()?;
        self.objects.retain(|object| !objects.contains(&object.key));
        self.objects.extend(
            snapshot
                .objects
                .iter()
                .filter(|object| objects.contains(&object.key))
                .cloned(),
        );
        self.objects.sort_by_key(|object| object.key);
        self.instances
            .retain(|instance| !objects.contains(&instance.object));
        self.instances.extend(
            snapshot
                .instances
                .iter()
                .filter(|instance| objects.contains(&instance.object))
                .copied(),
        );
        self.instances.sort_by_key(|instance| instance.key);
        self.next_object = self.next_object.max(snapshot.next_object);
        self.next_instance = self.next_instance.max(snapshot.next_instance);
        self.named.clone_from(&snapshot.named);
        Ok(())
    }

    /// Delete named selection definitions without removing atoms.
    pub fn delete_named_selections(&mut self, name: Option<&str>) {
        if let Some(name) = name {
            self.named.remove(name);
        } else {
            self.named.clear();
        }
    }

    /// Retain only the requested object data in a snapshot, preserving selection definitions.
    #[must_use]
    pub fn snapshot_object_subset(&self, objects: &[ObjectKey]) -> Self {
        Self {
            objects: self
                .objects
                .iter()
                .filter(|object| objects.contains(&object.key))
                .cloned()
                .collect(),
            instances: self
                .instances
                .iter()
                .filter(|instance| objects.contains(&instance.object))
                .copied()
                .collect(),
            named: self.named.clone(),
            case_insensitive_selection_names: self.case_insensitive_selection_names,
            revision: self.revision,
            next_object: self.next_object,
            next_instance: self.next_instance,
        }
    }

    /// Estimate retained heap storage for named definitions in undo snapshots.
    #[must_use]
    pub fn named_selection_bytes(&self) -> usize {
        self.named
            .iter()
            .map(|(name, selection)| {
                name.len()
                    + match selection {
                        NamedSelection::Frozen(set) => set
                            .entries
                            .iter()
                            .map(|entry| {
                                std::mem::size_of::<ScopedAtomSet>() + entry.atoms.storage_bytes()
                            })
                            .sum::<usize>(),
                        NamedSelection::Live(expr) => format!("{expr:?}").len().saturating_mul(2),
                    }
            })
            .sum()
    }

    /// Installs an edited record while retaining the scene object and its instances.
    ///
    /// # Errors
    ///
    /// Reports an unknown object, incompatible frame, invalid slot mapping or revision exhaustion.
    pub fn install_edited_record(
        &mut self,
        object: ObjectKey,
        edited: &axmol_io::EditedRecord,
        frame: Arc<CoordinateFrame>,
    ) -> Result<(), DocumentError> {
        let index = self
            .objects
            .iter()
            .position(|entry| entry.key == object)
            .ok_or(DocumentError::UnknownObject { object })?;
        let old = self.objects[index].topology.as_ref();
        let topology = edited.structure.shared_topology();
        if !frame.is_compatible_with(&topology)
            || edited.previous_slots.len() != topology.atom_count()
        {
            return Err(DocumentError::FrameTopologyMismatch);
        }
        let mut remapped = HashMap::new();
        for (atom, slot) in topology.atoms().iter().zip(&edited.previous_slots) {
            if let Some(slot) = slot {
                let prior = old
                    .atoms()
                    .get(*slot)
                    .ok_or(DocumentError::FrameTopologyMismatch)?;
                if remapped.insert(prior.key(), atom.key()).is_some() {
                    return Err(DocumentError::FrameTopologyMismatch);
                }
            }
        }
        let mut named = self.named.clone();
        for selection in named.values_mut() {
            if let NamedSelection::Frozen(selection) = selection {
                for entry in &mut selection.entries {
                    if self
                        .instances
                        .iter()
                        .any(|instance| instance.key == entry.instance && instance.object == object)
                    {
                        let keys = entry.atoms.atom_keys(old).map_err(DocumentError::AtomSet)?;
                        let atoms = AtomSet::from_atom_keys(
                            &topology,
                            keys.filter_map(|key| remapped.get(&key).copied()),
                        )
                        .map_err(DocumentError::AtomSet)?;
                        entry.atoms = atoms;
                    }
                }
            }
        }
        self.bump_revision()?;
        self.objects[index].topology = topology;
        self.objects[index].frame = frame;
        self.named = named;
        Ok(())
    }

    /// Creates a one-instance selection from atom slots of its current topology.
    ///
    /// # Errors
    /// Rejects unknown instances and slots outside the topology.
    pub fn selection_at_slots(
        &self,
        instance: InstanceKey,
        slots: impl IntoIterator<Item = usize>,
    ) -> Result<SceneAtomSet, DocumentError> {
        let topology = self.object(self.instance(instance)?.object)?.topology();
        let keys = slots
            .into_iter()
            .map(|slot| {
                topology
                    .atoms()
                    .get(slot)
                    .map(axmol_core::Atom::key)
                    .ok_or(DocumentError::FrameTopologyMismatch)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let atoms = AtomSet::from_atom_keys(topology, keys).map_err(DocumentError::AtomSet)?;
        Ok(SceneAtomSet {
            scene_revision: self.revision,
            entries: vec![ScopedAtomSet { instance, atoms }],
        })
    }

    /// Binds stable atom keys grouped by instance to the current scene.
    ///
    /// # Errors
    /// Rejects unknown instances or atoms outside their topology.
    #[doc(hidden)]
    pub fn selection_at_atoms(
        &self,
        groups: std::collections::BTreeMap<InstanceKey, Vec<AtomKey>>,
    ) -> Result<SceneAtomSet, DocumentError> {
        let mut entries = Vec::with_capacity(groups.len());
        for (instance, keys) in groups {
            let topology = self.object(self.instance(instance)?.object)?.topology();
            let atoms = AtomSet::from_atom_keys(topology, keys).map_err(DocumentError::AtomSet)?;
            entries.push(ScopedAtomSet { instance, atoms });
        }
        Ok(SceneAtomSet {
            scene_revision: self.revision,
            entries,
        })
    }

    /// Returns whether a selection name is already defined.
    #[must_use]
    pub fn has_named_selection(&self, name: &str) -> bool {
        self.named.contains_key(self.selection_name(name).as_ref())
    }

    /// Applies desktop name matching to an evaluation copy of the document.
    #[doc(hidden)]
    pub fn use_case_insensitive_selection_names(&mut self) {
        self.case_insensitive_selection_names = true;
    }

    fn selection_name<'a>(&self, name: &'a str) -> std::borrow::Cow<'a, str> {
        if self.case_insensitive_selection_names
            && name.bytes().any(|byte| byte.is_ascii_uppercase())
        {
            std::borrow::Cow::Owned(name.to_ascii_lowercase())
        } else {
            std::borrow::Cow::Borrowed(name)
        }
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
        self.insert_object(name.into(), topology, frame, false)
    }

    pub(crate) fn insert_object(
        &mut self,
        name: String,
        topology: Arc<Topology>,
        frame: Arc<CoordinateFrame>,
        replace: bool,
    ) -> Result<ObjectKey, DocumentError> {
        let existing = self.objects.iter().position(|object| object.name == name);
        if existing.is_some() && !replace {
            return Err(DocumentError::DuplicateObjectName { name });
        }
        if !frame.is_compatible_with(&topology) {
            return Err(DocumentError::FrameTopologyMismatch);
        }
        let key = ObjectKey(self.next_object);
        let instance = InstanceKey(self.next_instance);
        let next_object = key.0.checked_add(1).ok_or(DocumentError::KeyExhausted)?;
        let next_instance = instance
            .0
            .checked_add(1)
            .ok_or(DocumentError::KeyExhausted)?;
        self.bump_revision()?;
        self.next_object = next_object;
        self.next_instance = next_instance;

        let object = MolecularObject {
            key,
            name,
            topology,
            frame,
        };
        if let Some(index) = existing {
            let previous = std::mem::replace(&mut self.objects[index], object);
            self.instances
                .retain(|instance| instance.object != previous.key);
        } else {
            self.objects.push(object);
        }
        self.instances.push(SceneInstance {
            key: instance,
            object: key,
            transform: InstanceTransform::identity(),
        });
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

    /// Stores named members by instance and immutable topology identity.
    ///
    /// # Errors
    ///
    /// Rejects a selection from another scene revision.
    pub fn define_named_snapshot(
        &mut self,
        name: impl Into<String>,
        mut selection: SceneAtomSet,
    ) -> Result<(), DocumentError> {
        self.ensure_selection_revision(&selection)?;
        selection.entries.retain(|entry| !entry.atoms.is_empty());
        self.validate_snapshot(&selection)?;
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
        self.evaluate_operations(
            expression,
            distance_mode,
            &|| self.all_atoms(),
            &mut |leaf| match leaf {
                SelectionExpr::Object(name) => {
                    Ok(self.filter_instances(|object, _| object.name == *name))
                }
                SelectionExpr::Instance(raw) => {
                    Ok(self.filter_instances(|_, instance| instance.key.get() == *raw))
                }
                SelectionExpr::Named(name)
                    if name.eq_ignore_ascii_case("ca") && !self.has_named_selection(name) =>
                {
                    self.evaluate_static(leaf)
                }
                SelectionExpr::Named(name) => self.resolve_named(name, distance_mode, resolving),
                _ => self.evaluate_static(leaf),
            },
        )
    }

    /// Evaluates a desktop selection over specified instances using their displayed frames.
    ///
    /// The caller resolves leaf predicates to masks in topology order. Boolean and
    /// spatial operations use the specified instances as their universe, including
    /// neighbors in other instances at or below the Cartesian cutoff in angstroms.
    ///
    /// # Errors
    ///
    /// Rejects unknown instances and masks incompatible with their topology.
    #[doc(hidden)]
    pub fn evaluate_in_instances(
        &self,
        expression: &SelectionExpr,
        instances: &[InstanceKey],
        mut leaf_mask: impl FnMut(InstanceKey, &SelectionExpr) -> Option<Vec<bool>>,
    ) -> Result<SceneAtomSet, DocumentError> {
        let scope = instances
            .iter()
            .map(|&key| {
                let object = self.object(self.instance(key)?.object)?;
                Ok((key, object.topology()))
            })
            .collect::<Result<Vec<_>, DocumentError>>()?;
        let universe = || SceneAtomSet {
            scene_revision: self.revision,
            entries: scope
                .iter()
                .map(|&(instance, topology)| ScopedAtomSet {
                    instance,
                    atoms: AtomSet::all(topology),
                })
                .collect(),
        };
        self.evaluate_operations(
            expression,
            DistanceMode::Cartesian,
            &universe,
            &mut |leaf| {
                let mut entries = Vec::with_capacity(scope.len());
                for &(instance, topology) in &scope {
                    let atoms = if let Some(mask) = leaf_mask(instance, leaf) {
                        if mask.len() != topology.atom_count() {
                            return Err(DocumentError::FrameTopologyMismatch);
                        }
                        AtomSet::evaluate_predicate(topology, |_, slot| mask[slot])
                    } else {
                        select::evaluate_with_names(topology, leaf, str::eq_ignore_ascii_case)
                            .map_err(DocumentError::StaticSelection)?
                    };
                    entries.push(ScopedAtomSet { instance, atoms });
                }
                Ok(SceneAtomSet {
                    scene_revision: self.revision,
                    entries,
                })
            },
        )
    }

    fn evaluate_operations(
        &self,
        expression: &SelectionExpr,
        distance_mode: DistanceMode,
        universe: &impl Fn() -> SceneAtomSet,
        resolve: &mut impl FnMut(&SelectionExpr) -> Result<SceneAtomSet, DocumentError>,
    ) -> Result<SceneAtomSet, DocumentError> {
        let mut operand =
            |expr: &SelectionExpr| self.evaluate_operations(expr, distance_mode, universe, resolve);
        match expression {
            SelectionExpr::Within {
                subject,
                distance_angstrom,
                target,
            } => {
                let subject = operand(subject)?;
                let target = operand(target)?;
                self.within(&subject, &target, *distance_angstrom, distance_mode)
            }
            SelectionExpr::Around {
                source,
                distance_angstrom,
            } => {
                let source = operand(source)?;
                let nearby =
                    self.within(&universe(), &source, *distance_angstrom, distance_mode)?;
                self.difference(&nearby, &source)
            }
            SelectionExpr::ByResidue(inner) => self.by_residue(&operand(inner)?),
            SelectionExpr::Not(inner) => self.difference(&universe(), &operand(inner)?),
            SelectionExpr::And(left, right) => self.intersection(&operand(left)?, &operand(right)?),
            SelectionExpr::Or(left, right) => self.union(&operand(left)?, &operand(right)?),
            _ => resolve(expression),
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
            .get(self.selection_name(name).as_ref())
            .ok_or_else(|| DocumentError::UnknownNamedSelection {
                name: name.to_owned(),
            })?;
        match named {
            NamedSelection::Frozen(selection) => {
                if selection.scene_revision != self.revision {
                    self.validate_snapshot(selection)?;
                }
                Ok(SceneAtomSet {
                    scene_revision: self.revision,
                    entries: selection.entries.clone(),
                })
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

    fn validate_snapshot(&self, selection: &SceneAtomSet) -> Result<(), DocumentError> {
        for entry in &selection.entries {
            let topology = self
                .instance(entry.instance)
                .and_then(|instance| self.object(instance.object));
            if !topology.is_ok_and(|object| {
                object.topology.identity() == entry.atoms.topology_identity()
                    && object.topology.revision() == entry.atoms.topology_revision()
            }) {
                return Err(DocumentError::StaleSelection {
                    expected: self.revision,
                    found: selection.scene_revision,
                });
            }
        }
        Ok(())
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
        fn by_instance(selection: &SceneAtomSet) -> HashMap<InstanceKey, &AtomSet> {
            let mut indexed = HashMap::with_capacity(selection.entries.len());
            for entry in &selection.entries {
                indexed.entry(entry.instance).or_insert(&entry.atoms);
            }
            indexed
        }

        self.ensure_selection_revision(left)?;
        self.ensure_selection_revision(right)?;
        let left_by_instance = by_instance(left);
        let right_by_instance = by_instance(right);
        let mut entries = Vec::new();
        for instance in &self.instances {
            let left_atoms = left_by_instance.get(&instance.key).copied();
            let right_atoms = right_by_instance.get(&instance.key).copied();
            let empty;
            let (left_atoms, right_atoms) = match (left_atoms, right_atoms) {
                (Some(left), Some(right)) => (left, right),
                (None, None) => continue,
                (left, right) => {
                    empty = AtomSet::empty(self.object(instance.object)?.topology());
                    (left.unwrap_or(&empty), right.unwrap_or(&empty))
                }
            };
            let atoms = match operation {
                SetOperation::Union => left_atoms.union(right_atoms),
                SetOperation::Intersection => left_atoms.intersection(right_atoms),
                SetOperation::Difference => left_atoms.difference(right_atoms),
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
            entries.push(ScopedAtomSet {
                instance: entry.instance,
                atoms: entry
                    .atoms
                    .expand_residues(object.topology())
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
        // Small selections cost less to scan than to build and traverse a tree.
        const MIN_INDEXED_ATOMS: usize = 16;

        self.ensure_selection_revision(subject)?;
        self.ensure_selection_revision(target)?;
        let targets = self.positions(target)?;
        let use_index = targets.len() >= MIN_INDEXED_ATOMS && subject.len() >= MIN_INDEXED_ATOMS;
        let cutoff_squared = cutoff * cutoff;
        let target_index = (use_index
            && mode == DistanceMode::Cartesian
            && cutoff_squared.is_finite())
        .then(|| CartesianPositionIndex::new(targets.iter().map(|point| point.position).collect()));
        let periodic_index = if use_index && mode == DistanceMode::MinimumImage {
            let instance = self.instance(targets[0].instance)?;
            let cell = self.object(instance.object)?.frame().unit_cell();
            cell.filter(|_| instance.transform.is_identity())
                .and_then(|cell| OrthogonalPositionIndex::new(&targets, cell, cutoff))
        } else {
            None
        };
        let mut entries = Vec::new();
        for entry in &subject.entries {
            let instance = self.instance(entry.instance)?;
            let object = self.object(instance.object)?;
            let cell = object.frame().unit_cell();
            let periodic_index = periodic_index
                .as_ref()
                .filter(|index| index.instance == entry.instance);
            let mut keys = Vec::new();
            for point in self.positions_for_entry(entry)? {
                if let Some(index) = &target_index {
                    if index.has_neighbor(point.position, cutoff_squared) {
                        keys.push(point.atom);
                    }
                    continue;
                }
                if let Some(nearby) =
                    periodic_index.and_then(|index| index.has_neighbor(point.position))
                {
                    if nearby {
                        keys.push(point.atom);
                    }
                    continue;
                }
                let mut nearby = false;
                for target_point in &targets {
                    if Self::distance_at_most(
                        point,
                        *target_point,
                        cutoff,
                        mode,
                        instance.transform,
                        cell.as_ref(),
                    )? {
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

    pub(crate) fn positions(
        &self,
        selection: &SceneAtomSet,
    ) -> Result<Vec<PositionedAtom>, DocumentError> {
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
        transform: InstanceTransform,
        cell: Option<&UnitCell>,
    ) -> Result<bool, DocumentError> {
        let delta = subtract(first.position, second.position);
        match mode {
            DistanceMode::Cartesian => Ok(dot(delta, delta) <= cutoff * cutoff),
            DistanceMode::MinimumImage => {
                if first.instance != second.instance {
                    return Err(DocumentError::PbcDifferentInstances {
                        first: first.instance,
                        second: second.instance,
                    });
                }
                if !transform.is_identity() {
                    return Err(DocumentError::PbcTransformedInstance {
                        instance: first.instance,
                    });
                }
                let cell = cell.ok_or(DocumentError::PbcMissingUnitCell {
                    instance: first.instance,
                })?;
                let distance = cell
                    .minimum_image_distance(delta)
                    .ok_or(DocumentError::PbcIncompatibleUnitCell)?;
                Ok(distance <= cutoff)
            }
        }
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
    pub(crate) fn instance(&self, key: InstanceKey) -> Result<SceneInstance, DocumentError> {
        let index = self
            .instances
            .partition_point(|instance| instance.key < key);
        self.instances
            .get(index)
            .filter(|instance| instance.key == key)
            .copied()
            .ok_or(DocumentError::UnknownInstance { instance: key })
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
pub(crate) struct PositionedAtom {
    pub(crate) atom: AtomKey,
    pub(crate) instance: InstanceKey,
    pub(crate) position: PositionAngstrom,
}

fn subtract(left: PositionAngstrom, right: PositionAngstrom) -> PositionAngstrom {
    [left[0] - right[0], left[1] - right[1], left[2] - right[2]]
}

fn dot(left: PositionAngstrom, right: PositionAngstrom) -> f64 {
    left[0] * right[0] + left[1] * right[1] + left[2] * right[2]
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
            Self::PbcIncompatibleUnitCell => formatter
                .write_str("minimum-image PBC could not resolve the distance for this unit cell"),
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
pub(crate) mod tests {
    use super::*;
    use crate::select::parse_selection;
    use axmol_core::{
        AtomSpec, ChainSpec, FrameProperties, ResidueNumber, ResidueSpec, TopologyBuilder, UnitCell,
    };

    pub(crate) fn structure(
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
    fn indexed_spatial_selection_matches_pairwise_across_instances_and_frames() {
        let (topology, frame) = structure(vec![Some([0.0; 3]), Some([3.0, 4.0, 0.0]), None], false);
        let mode = DistanceMode::Cartesian;
        let mut document = Document::new();
        let molecule = document
            .add_object("molecule", topology.clone(), frame)
            .unwrap();
        for copy in 1..18 {
            document
                .add_instance(
                    molecule,
                    InstanceTransform::translation([20.0 * f64::from(copy), 0.0, 0.0]).unwrap(),
                )
                .unwrap();
        }
        let probe_frame = |position| {
            Arc::new(
                CoordinateFrame::from_optional_positions(
                    &topology,
                    vec![None, Some(position), None],
                    FrameProperties::empty(),
                )
                .unwrap(),
            )
        };
        let probe = document
            .add_object("probe", topology.clone(), probe_frame([20.0, 0.0, 0.0]))
            .unwrap();

        let check = |document: &Document| {
            let all = document.all_atoms();
            let source = document
                .evaluate(&parse_selection("name CA").unwrap(), mode)
                .unwrap();
            let targets = document.positions(&source).unwrap();
            assert_eq!(targets.len(), 18);
            let candidates = document.positions(&all).unwrap();
            let source_members = source.atom_refs(document).unwrap();
            for cutoff in [0.0, 5.0_f64.next_down(), 5.0, 5.0_f64.next_up()] {
                let expected: Vec<_> = candidates
                    .iter()
                    .filter(|point| {
                        targets.iter().any(|target| {
                            let delta = subtract(point.position, target.position);
                            dot(delta, delta) <= cutoff * cutoff
                        })
                    })
                    .map(|point| SceneAtomRef {
                        object: document.instance(point.instance).unwrap().object,
                        instance: point.instance,
                        atom: point.atom,
                    })
                    .collect();
                let query = parse_selection(&format!("all within {cutoff} of name CA")).unwrap();
                let actual = document.evaluate(&query, mode).unwrap();
                assert_eq!(actual.atom_refs(document).unwrap(), expected);

                let query = parse_selection(&format!("name CA around {cutoff}")).unwrap();
                let actual = document.evaluate(&query, mode).unwrap();
                let expected: Vec<_> = expected
                    .into_iter()
                    .filter(|atom| !source_members.contains(atom))
                    .collect();
                assert_eq!(actual.atom_refs(document).unwrap(), expected);
            }
            document
                .evaluate(&parse_selection("name CA around 0").unwrap(), mode)
                .unwrap()
                .atom_refs(document)
                .unwrap()
        };
        let initial = check(&document);
        assert_eq!(initial.len(), 1);
        assert_eq!(initial[0].object(), probe);
        document
            .set_object_frame(probe, probe_frame([20.0, 0.0, 10.0]))
            .unwrap();
        assert_eq!(check(&document), []);

        let moved_targets = CoordinateFrame::from_optional_positions(
            &topology,
            vec![Some([0.0, 0.0, 10.0]), Some([3.0, 4.0, 10.0]), None],
            FrameProperties::empty(),
        )
        .unwrap();
        document
            .set_object_frame(molecule, Arc::new(moved_targets))
            .unwrap();
        assert_eq!(check(&document), initial);
    }

    #[test]
    fn bare_ca_falls_back_to_atom_name_and_yields_to_a_named_selection() {
        let (topology, frame) = structure(
            vec![
                Some([0.0, 0.0, 0.0]),
                Some([1.0, 0.0, 0.0]),
                Some([2.0, 0.0, 0.0]),
            ],
            false,
        );
        let ca = topology.atoms()[0].key();
        let cb = topology.atoms()[1].key();
        let mut document = Document::new();
        document.add_object("molecule", topology, frame).unwrap();
        let expression = parse_selection("ca").unwrap();
        let alpha_carbon = document
            .evaluate(&expression, DistanceMode::Cartesian)
            .unwrap();
        assert_eq!(alpha_carbon.len(), 1);
        assert_eq!(
            alpha_carbon
                .atom_refs(&document)
                .unwrap()
                .first()
                .copied()
                .map(SceneAtomRef::atom),
            Some(ca)
        );

        document.define_named_query("ca", parse_selection("name CB").unwrap());
        let named = document
            .evaluate(&expression, DistanceMode::Cartesian)
            .unwrap();
        assert_eq!(named.len(), 1);
        assert_eq!(
            named
                .atom_refs(&document)
                .unwrap()
                .first()
                .copied()
                .map(SceneAtomRef::atom),
            Some(cb)
        );
    }

    #[test]
    fn scoped_boolean_selection_keeps_scene_order_and_instance_membership() {
        let (topology, frame) = structure(vec![Some([0.0; 3]); 3], false);
        let [ca, cb, oxygen] = std::array::from_fn(|slot| topology.atoms()[slot].key());
        let mut document = Document::new();
        let object = document.add_object("molecule", topology, frame).unwrap();
        let first = InstanceKey(1);
        let second = document
            .add_instance(object, InstanceTransform::identity())
            .unwrap();
        let third = document
            .add_instance(object, InstanceTransform::identity())
            .unwrap();
        let scope = [third, first];
        for (query, expected) in [
            ("reference and not name O", vec![(first, ca), (third, cb)]),
            (
                "reference or name CB",
                vec![(first, ca), (first, cb), (third, cb)],
            ),
            (
                "not reference",
                vec![(first, cb), (first, oxygen), (third, ca), (third, oxygen)],
            ),
        ] {
            let selection = document
                .evaluate_in_instances(
                    &parse_selection(query).unwrap(),
                    &scope,
                    |instance, leaf| {
                        matches!(leaf, SelectionExpr::Named(_))
                            .then(|| vec![instance == first, instance == third, false])
                    },
                )
                .unwrap();
            let refs = selection.atom_refs(&document).unwrap();
            assert!(
                refs.iter()
                    .all(|atom| atom.object() == object && atom.instance() != second)
            );
            assert!(
                refs.into_iter()
                    .map(|atom| (atom.instance(), atom.atom()))
                    .eq(expected)
            );
        }
    }

    #[test]
    fn minimum_image_is_explicit_and_requires_one_untransformed_instance() {
        let (topology, frame) = structure(
            vec![
                Some([0.25, 0.0, 0.0]),
                Some([9.75, 0.0, 0.0]),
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

    fn periodic_structure() -> (Document, ObjectKey, UnitCell) {
        let mut builder = TopologyBuilder::new();
        let chain = builder.add_chain(ChainSpec::default()).unwrap();
        let residue = builder
            .add_residue(ResidueSpec {
                chain,
                name: "GLY".into(),
                auth_sequence: None,
                label_sequence: None,
                insertion_code: None,
            })
            .unwrap();
        let carbon = axmol_core::Element::from_symbol("C").unwrap();
        let cell = UnitCell::new([10.0, 40.0, 40.0], [90.0; 3]).unwrap();
        let mut coordinates = Vec::new();
        for pair in 0..32 {
            let y = 4.0 * f64::from(pair % 8);
            let z = 4.0 * f64::from(pair / 8);
            let (source_x, probe_x) = match pair % 4 {
                0 => (0.25, 9.75),
                1 => (-9.75, 20.25),
                2 => (9990.25, -10_250.25),
                _ => (0.25, 8.75),
            };
            builder
                .add_atom(AtomSpec::new("CA", carbon, residue))
                .unwrap();
            builder
                .add_atom(AtomSpec::new("CB", carbon, residue))
                .unwrap();
            coordinates.extend([
                Some([source_x, y, z]),
                (pair != 31).then_some([probe_x, y, z]),
            ]);
        }
        let topology = Arc::new(builder.build().unwrap());
        let frame = Arc::new(
            CoordinateFrame::from_optional_positions(
                &topology,
                coordinates,
                FrameProperties::empty(),
            )
            .unwrap()
            .with_unit_cell(cell),
        );
        let mut document = Document::new();
        let object = document.add_object("cell", topology, frame).unwrap();
        (document, object, cell)
    }

    #[test]
    fn indexed_orthogonal_selection_matches_pairwise_across_periodic_seams() {
        let (document, _, cell) = periodic_structure();
        let mode = DistanceMode::MinimumImage;
        let source = document
            .evaluate(&parse_selection("name CA").unwrap(), mode)
            .unwrap();
        let targets = document.positions(&source).unwrap();
        let points = document.positions(&document.all_atoms()).unwrap();
        let source_members = source.atom_refs(&document).unwrap();
        for cutoff in [0.0, 0.5_f64.next_down(), 0.5, 0.5_f64.next_up(), 3.0, 50.0] {
            assert_eq!(
                OrthogonalPositionIndex::new(&targets, cell, cutoff).is_some(),
                cutoff < 50.0
            );
            let expected: Vec<_> = points
                .iter()
                .filter(|point| {
                    targets.iter().any(|target| {
                        cell.minimum_image_distance(subtract(point.position, target.position))
                            .unwrap()
                            <= cutoff
                    })
                })
                .map(|point| point.atom)
                .collect();
            for (expression, expected) in [
                (format!("all within {cutoff} of name CA"), expected.clone()),
                (
                    format!("name CA around {cutoff}"),
                    expected
                        .into_iter()
                        .filter(|atom| {
                            !source_members
                                .iter()
                                .any(|reference| reference.atom() == *atom)
                        })
                        .collect(),
                ),
            ] {
                let refs = document
                    .evaluate(&parse_selection(&expression).unwrap(), mode)
                    .unwrap()
                    .atom_refs(&document)
                    .unwrap();
                assert!(
                    refs.into_iter().map(SceneAtomRef::atom).eq(expected),
                    "{expression}"
                );
            }
        }
    }

    #[test]
    fn large_periodic_selections_keep_instance_and_cell_errors() {
        let (mut document, object, _) = periodic_structure();
        let mode = DistanceMode::MinimumImage;
        let shifted = document
            .add_instance(
                object,
                InstanceTransform::translation([1.0, 0.0, 0.0]).unwrap(),
            )
            .unwrap();
        let shifted_query = parse_selection(&format!(
            "instance {} within 1 of instance {}",
            shifted.get(),
            shifted.get()
        ))
        .unwrap();
        assert!(
            matches!(document.evaluate(&shifted_query, mode), Err(DocumentError::PbcTransformedInstance { instance }) if instance == shifted)
        );
        let crossed_query = parse_selection(&format!(
            "instance {} within 1 of instance 1",
            shifted.get()
        ))
        .unwrap();
        assert!(
            matches!(document.evaluate(&crossed_query, mode), Err(DocumentError::PbcDifferentInstances { first, second }) if first == shifted && second == InstanceKey(1))
        );
        let mixed_query = parse_selection("instance 1 within 0 of all").unwrap();
        assert_eq!(document.evaluate(&mixed_query, mode).unwrap().len(), 63);

        let topology = document.object(object).unwrap().shared_topology();
        let frame = CoordinateFrame::from_optional_positions(
            &topology,
            vec![Some([0.0; 3]); topology.atom_count()],
            FrameProperties::empty(),
        )
        .unwrap();
        document.set_object_frame(object, Arc::new(frame)).unwrap();
        let query = parse_selection("instance 1 within 1 of instance 1").unwrap();
        assert!(
            matches!(document.evaluate(&query, mode), Err(DocumentError::PbcMissingUnitCell { instance }) if instance == InstanceKey(1))
        );
    }

    #[test]
    fn minimum_image_finds_a_closer_image_in_a_skewed_cell() {
        let (topology, frame) = structure(
            vec![
                Some([7.35, 0.49 * 5.0 * 3.0_f64.sqrt(), 0.0]),
                Some([0.0; 3]),
                None,
            ],
            false,
        );
        let cell = UnitCell::new([10.0; 3], [90.0, 90.0, 60.0]).unwrap();
        let frame = Arc::new(Arc::unwrap_or_clone(frame).with_unit_cell(cell));
        let mut document = Document::new();
        let ca = topology.atoms()[0].key();
        document.add_object("skewed", topology, frame).unwrap();
        for (query, expected) in [
            ("name CA within 5.01 of name CB", Some(ca)),
            ("name CA within 5.00 of name CB", None),
            ("name CB around 5.01", Some(ca)),
        ] {
            assert_eq!(
                document
                    .evaluate(&parse_selection(query).unwrap(), DistanceMode::MinimumImage)
                    .unwrap()
                    .atom_refs(&document)
                    .unwrap()
                    .into_iter()
                    .map(SceneAtomRef::atom)
                    .collect::<Vec<_>>(),
                expected.into_iter().collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn named_snapshots_count_members_without_coordinates() {
        let (topology, frame) = structure(
            vec![Some([0.0, 0.0, 0.0]), Some([1.0, 0.0, 0.0]), None],
            false,
        );
        let mut document = Document::new();
        let object = document
            .add_object("molecule", topology.clone(), frame)
            .unwrap();
        let query = parse_selection("all within 0 of name CA").unwrap();
        let selection = document.evaluate(&query, DistanceMode::Cartesian).unwrap();
        let members = selection.atom_refs(&document).unwrap();
        document.define_named_snapshot("trace", selection).unwrap();
        let frame = CoordinateFrame::from_optional_positions(
            &topology,
            vec![None, Some([1.0, 0.0, 0.0]), None],
            axmol_core::FrameProperties::default(),
        )
        .unwrap();
        document.set_object_frame(object, Arc::new(frame)).unwrap();
        assert!(
            document
                .evaluate(&query, DistanceMode::Cartesian)
                .unwrap()
                .is_empty()
        );
        let snapshot = document
            .evaluate(&parse_selection("trace").unwrap(), DistanceMode::Cartesian)
            .unwrap();
        assert_eq!(snapshot.len(), 1);
        assert_eq!(snapshot.atom_refs(&document).unwrap(), members);
    }

    #[test]
    fn named_snapshots_keep_members_after_append_and_live_queries_reject_cycles() {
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
        let members = snapshot.atom_refs(&document).unwrap();
        document
            .define_named_snapshot("frozen", snapshot.clone())
            .unwrap();
        document.add_object("second", topology, frame).unwrap();
        assert!(matches!(
            snapshot.atom_refs(&document),
            Err(DocumentError::StaleSelection { .. })
        ));
        let refreshed = document
            .evaluate(&parse_selection("frozen").unwrap(), DistanceMode::Cartesian)
            .unwrap();
        assert_eq!(refreshed.atom_refs(&document).unwrap(), members);
        document.define_named_query("a", parse_selection("b").unwrap());
        document.define_named_query("b", parse_selection("a").unwrap());
        assert!(matches!(
            document.evaluate(&parse_selection("a").unwrap(), DistanceMode::Cartesian),
            Err(DocumentError::NamedSelectionCycle { .. })
        ));
    }

    #[test]
    #[ignore = "measures Cartesian scene selection in a release build"]
    fn scene_spatial_selection_benchmark() {
        use std::{hint::black_box, time::Instant};

        let imported = axmol_io::import_text(
            axmol_io::ImportFormat::Pdb,
            include_str!("../assets/1tii.pdb"),
        )
        .unwrap();
        let structure = &imported.structures()[0];
        let mut document = Document::new();
        let object = document
            .add_object(
                "1TII",
                structure.shared_topology(),
                Arc::new(structure.frames()[0].clone()),
            )
            .unwrap();
        for instance in 1..16 {
            document
                .add_instance(
                    object,
                    InstanceTransform::translation([
                        f64::from(instance % 4) * 200.0,
                        f64::from(instance / 4) * 200.0,
                        0.0,
                    ])
                    .unwrap(),
                )
                .unwrap();
        }

        for (label, query, expected) in [
            ("many targets", "all within 4 of name CA", 82_144),
            (
                "one target",
                "all within 4 of (instance 1 and chain A and resi 1 and name CA)",
                10,
            ),
        ] {
            let expression = parse_selection(query).unwrap();
            let run = || {
                document
                    .evaluate(black_box(&expression), DistanceMode::Cartesian)
                    .unwrap()
            };
            let selection = run();
            assert_eq!(selection.len(), expected);
            let mut samples = [0.0; 7];
            for sample in &mut samples {
                let start = Instant::now();
                black_box(run());
                *sample = start.elapsed().as_secs_f64() * 1000.0;
            }
            samples.sort_unstable_by(f64::total_cmp);
            eprintln!(
                "{label}: {} hits, median {:.3} ms",
                selection.len(),
                samples[3]
            );
        }
    }
}
