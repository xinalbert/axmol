//! Atom annotations and named snapshots of the desktop scene selection.

use std::collections::{BTreeMap, HashMap};

use axmol_core::{AtomKey, Topology};
use serde::{Deserialize, Serialize};

use crate::labels::{LabelSite, LabelTarget};
use crate::{AxmolApp, labels::LabelContent, measurement::SceneEndpoint, object_tree::NodeId};

pub(crate) const MAX_LABEL_TEXT_CHARS: usize = 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub(crate) enum AtomLabelContent {
    Field(LabelContent),
    Text { text: Box<str> },
}

impl AtomLabelContent {
    pub fn text_bytes(&self) -> usize {
        match self {
            Self::Field(_) => 0,
            Self::Text { text } => text.len(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AtomLabel {
    pub content: AtomLabelContent,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

pub(crate) type LabelPatch = Vec<(SceneEndpoint, Option<AtomLabel>)>;
pub(crate) type SavedSelectionPatch = (String, Option<Vec<SceneEndpoint>>);
pub(crate) type SelectionSurfacePatch = (String, Option<SelectionSurface>);

#[derive(Clone, Copy)]
pub(crate) struct SelectionSurface {
    pub id: u32,
    pub shown: bool,
}

#[derive(Clone, Default)]
pub(crate) struct SelectionState {
    pub labels: BTreeMap<(NodeId, usize), BTreeMap<AtomKey, AtomLabel>>,
    pub label_offsets: BTreeMap<LabelTarget, [f32; 2]>,
    // Members are grouped in ascending (source, record) order.
    pub saved: BTreeMap<String, Vec<SceneEndpoint>>,
    pub surfaces: BTreeMap<String, SelectionSurface>,
    next_surface_id: u32,
}

impl SelectionState {
    pub fn is_empty(&self) -> bool {
        self.labels.is_empty()
            && self.label_offsets.is_empty()
            && self.saved.values().all(Vec::is_empty)
    }

    pub fn exchange_label_offset(
        &mut self,
        target: LabelTarget,
        value: Option<[f32; 2]>,
    ) -> Option<[f32; 2]> {
        match value {
            Some(offset) => self.label_offsets.insert(target, offset),
            None => self.label_offsets.remove(&target),
        }
    }

    pub fn label(&self, atom: SceneEndpoint) -> Option<&AtomLabel> {
        self.labels
            .get(&(atom.source, atom.record))?
            .get(&atom.atom)
    }

    pub fn label_visibility_edits(
        &self,
        file: &crate::LoadedFile,
        record: usize,
        scope: &[bool],
        hidden: bool,
    ) -> impl Iterator<Item = (SceneEndpoint, Option<AtomLabel>)> {
        let source = file.node;
        let topology = file
            .result
            .structures()
            .get(record)
            .map(axmol_io::ImportedStructure::topology);
        self.labels
            .get(&(source, record))
            .into_iter()
            .flatten()
            .filter_map(move |(&atom, label)| {
                let slot = topology?.atom_index(atom)?.get();
                (scope.get(slot) == Some(&true) && label.hidden != hidden).then(|| {
                    (
                        SceneEndpoint {
                            source,
                            record,
                            atom,
                        },
                        Some(AtomLabel {
                            hidden,
                            ..label.clone()
                        }),
                    )
                })
            })
    }

    pub fn exchange_label(
        &mut self,
        atom: SceneEndpoint,
        next: Option<AtomLabel>,
    ) -> Option<AtomLabel> {
        let record = (atom.source, atom.record);
        if let Some(label) = next {
            return self
                .labels
                .entry(record)
                .or_default()
                .insert(atom.atom, label);
        }
        let labels = self.labels.get_mut(&record)?;
        let previous = labels.remove(&atom.atom);
        if labels.is_empty() {
            self.labels.remove(&record);
        }
        previous
    }

    pub fn exchange_saved(
        &mut self,
        name: &str,
        next: Option<Vec<SceneEndpoint>>,
    ) -> Option<Vec<SceneEndpoint>> {
        if let Some(atoms) = next {
            self.saved.insert(name.to_owned(), atoms)
        } else {
            self.saved.remove(name)
        }
    }

    pub fn set_surface(
        &mut self,
        name: &str,
        shown: bool,
    ) -> Result<Option<SelectionSurfacePatch>, String> {
        let previous = self.surfaces.get(name).copied();
        if previous.is_some_and(|surface| surface.shown == shown) {
            return Ok(None);
        }
        let id = if let Some(surface) = previous {
            surface.id
        } else {
            self.next_surface_id = self
                .next_surface_id
                .checked_add(1)
                .ok_or("selection surface ID capacity exhausted")?;
            self.next_surface_id
        };
        self.surfaces
            .insert(name.to_owned(), SelectionSurface { id, shown });
        Ok(Some((name.to_owned(), previous)))
    }

    pub fn exchange_surface(
        &mut self,
        name: &str,
        next: Option<SelectionSurface>,
    ) -> Option<SelectionSurface> {
        if let Some(next) = next {
            self.surfaces.insert(name.to_owned(), next)
        } else {
            self.surfaces.remove(name)
        }
    }

    fn retain_surfaces(&mut self) {
        self.surfaces
            .retain(|name, _| self.saved.contains_key(name));
    }

    pub fn forget_source(&mut self, node: NodeId) {
        self.labels.retain(|&(source, _), _| source != node);
        self.label_offsets.retain(|target, _| target.source != node);
        self.saved.retain(|_, atoms| {
            let was_empty = atoms.is_empty();
            atoms.retain(|atom| atom.source != node);
            was_empty || !atoms.is_empty()
        });
        self.retain_surfaces();
    }

    pub fn remap_record(
        &mut self,
        node: NodeId,
        record: usize,
        before: &Topology,
        after: &Topology,
        previous_slots: &[Option<usize>],
    ) {
        let matches = |atom: &SceneEndpoint| (atom.source, atom.record) == (node, record);
        self.remap_label_offsets(node, record, before, after, previous_slots);
        let labels = self.labels.remove(&(node, record)).unwrap_or_default();
        if labels.is_empty() && !self.saved.values().flatten().any(matches) {
            return;
        }
        let keys: HashMap<_, _> = after
            .atoms()
            .iter()
            .zip(previous_slots)
            .filter_map(|(atom, old)| Some((before.atoms()[(*old)?].key(), atom.key())))
            .collect();
        let labels: BTreeMap<_, _> = labels
            .into_iter()
            .filter_map(|(atom, label)| Some((*keys.get(&atom)?, label)))
            .collect();
        if !labels.is_empty() {
            self.labels.insert((node, record), labels);
        }
        self.saved.retain(|_, atoms| {
            let was_empty = atoms.is_empty();
            atoms.retain_mut(|atom| {
                if !matches(atom) {
                    return true;
                }
                if let Some(&key) = keys.get(&atom.atom) {
                    atom.atom = key;
                    true
                } else {
                    false
                }
            });
            was_empty || !atoms.is_empty()
        });
        self.retain_surfaces();
    }

    fn remap_label_offsets(
        &mut self,
        node: NodeId,
        record: usize,
        before: &Topology,
        after: &Topology,
        previous_slots: &[Option<usize>],
    ) {
        let belongs = |target: &LabelTarget| {
            target.source == node && target.member.is_some_and(|member| member.0 == record)
        };
        let offsets: Vec<_> = self
            .label_offsets
            .extract_if(.., |target, _| belongs(target))
            .collect();
        if offsets.is_empty() {
            return;
        }
        let mut sites = HashMap::new();
        for (atom, previous) in after.atoms().iter().zip(previous_slots) {
            let Some(previous) = previous else { continue };
            let old = &before.atoms()[*previous];
            sites.insert(LabelSite::Atom(old.key()), LabelSite::Atom(atom.key()));
            if let (Some(old), Some(new)) =
                (before.residue(old.residue()), after.residue(atom.residue()))
            {
                sites.insert(LabelSite::Residue(old.key()), LabelSite::Residue(new.key()));
                sites.insert(LabelSite::Chain(old.chain()), LabelSite::Chain(new.chain()));
            }
        }
        for (mut target, offset) in offsets {
            if let Some((record, selection, site)) = target.member
                && let Some(&mapped) = sites.get(&site)
            {
                target.member = Some((record, selection, mapped));
                self.label_offsets.insert(target, offset);
            }
        }
    }
}

impl AxmolApp {
    pub(crate) fn record_instances(
        &self,
    ) -> impl Iterator<Item = (NodeId, usize, axmol_app::InstanceKey)> {
        self.displayed_objects().flat_map(|(file, _)| {
            file.identities
                .iter()
                .enumerate()
                .filter_map(|(record, identity)| {
                    identity.map(|(_, instance)| (file.node, record, instance))
                })
        })
    }

    /// Resolves the desktop's persisted members in a temporary query document.
    pub(crate) fn script_selection_document(&self) -> Result<axmol_app::Document, String> {
        let mut document = self.document.clone();
        document.use_case_insensitive_selection_names();
        if self.saved_selection.saved.is_empty() {
            return Ok(document);
        }
        let instances: HashMap<_, _> = self
            .record_instances()
            .map(|(source, record, instance)| ((source, record), instance))
            .collect();
        for (name, atoms) in &self.saved_selection.saved {
            let mut groups = BTreeMap::<_, Vec<_>>::new();
            for atom in atoms {
                let instance = instances
                    .get(&(atom.source, atom.record))
                    .ok_or("saved selection source record is no longer loaded")?;
                groups.entry(*instance).or_default().push(atom.atom);
            }
            let snapshot = document
                .selection_at_atoms(groups)
                .map_err(|error| error.to_string())?;
            document
                .define_named_snapshot(name, snapshot)
                .map_err(|error| error.to_string())?;
        }
        Ok(document)
    }

    pub(crate) fn visible_selection_surfaces(&self) -> Vec<crate::render_data::SurfaceLayer> {
        self.visible_objects()
            .flat_map(|(file, view)| {
                self.saved_selection
                    .surfaces
                    .iter()
                    .filter_map(move |(name, surface)| {
                        if !surface.shown {
                            return None;
                        }
                        let atoms = self.saved_selection.saved.get(name)?;
                        let members = members_for_active_record(file, atoms);
                        if members.is_empty() {
                            return None;
                        }
                        Some(crate::render_data::SurfaceLayer::new(
                            file.node,
                            surface.id,
                            member_mask(file, view.molecule.atoms.len(), members),
                        ))
                    })
            })
            .collect()
    }

    pub(crate) fn named_selection_masks(&self, name: &str) -> Option<Vec<(NodeId, Vec<bool>)>> {
        if let Some(atoms) = self.saved_selection.saved.get(&name.to_ascii_lowercase()) {
            return Some(
                self.displayed_objects()
                    .filter_map(|(file, view)| {
                        let members = members_for_active_record(file, atoms);
                        if members.is_empty() {
                            return None;
                        }
                        let mask = member_mask(file, view.molecule.atoms.len(), members);
                        mask.contains(&true).then_some((file.node, mask))
                    })
                    .collect(),
            );
        }
        let node = self.loaded.as_ref()?.node;
        let mask = self.sel_store.get(name)?;
        (mask.len() == self.mol.as_ref()?.atoms.len()).then(|| vec![(node, mask.clone())])
    }

    pub(crate) fn selected_atoms(&self) -> Vec<SceneEndpoint> {
        self.atoms_in_masks(|_, molecule| Some(&molecule.selected))
    }

    pub(crate) fn atoms_in_masks<'a>(
        &'a self,
        mask: impl Fn(&crate::LoadedFile, &'a crate::Molecule) -> Option<&'a [bool]>,
    ) -> Vec<SceneEndpoint> {
        self.displayed_objects()
            .filter_map(|(file, view)| {
                let (record, _) = file.active?;
                let atoms = file.result.structures().get(record)?.topology().atoms();
                Some(
                    atoms
                        .iter()
                        .zip(mask(file, view.molecule)?)
                        .filter(|&(_, selected)| *selected)
                        .map(move |(atom, _)| SceneEndpoint {
                            source: file.node,
                            record,
                            atom: atom.key(),
                        }),
                )
            })
            .flatten()
            .collect()
    }

    pub(crate) fn recall_saved_selection(&mut self, name: &str) -> bool {
        let Some(atoms) = self
            .saved_selection
            .saved
            .get(&name.trim().to_ascii_lowercase())
        else {
            return false;
        };
        if let Some((file, molecule)) = self.loaded.as_ref().zip(self.mol.as_mut()) {
            crate::selection_ui::remember_selection(molecule, &mut self.sel_store);
            molecule.set_selection(saved_mask(file, molecule.atoms.len(), atoms));
        }
        for entry in &mut self.other_objects {
            crate::selection_ui::remember_selection(&entry.molecule, &mut entry.selections);
            entry.molecule.set_selection(saved_mask(
                &entry.file,
                entry.molecule.atoms.len(),
                atoms,
            ));
        }
        self.sele.needs_redraw = true;
        self.report_sele();
        true
    }
}

pub(crate) fn saved_mask(
    file: &crate::LoadedFile,
    count: usize,
    atoms: &[SceneEndpoint],
) -> Vec<bool> {
    member_mask(file, count, members_for_active_record(file, atoms))
}

fn members_for_active_record<'a>(
    file: &crate::LoadedFile,
    atoms: &'a [SceneEndpoint],
) -> &'a [SceneEndpoint] {
    let Some((record, _)) = file.active else {
        return &[];
    };
    let target = (file.node, record);
    let first = atoms.partition_point(|atom| (atom.source, atom.record) < target);
    let end = first + atoms[first..].partition_point(|atom| (atom.source, atom.record) == target);
    &atoms[first..end]
}

fn member_mask(file: &crate::LoadedFile, count: usize, members: &[SceneEndpoint]) -> Vec<bool> {
    let mut selected = vec![false; count];
    for atom in members {
        if let Ok(slot) = atom.slot(file) {
            selected[slot] = true;
        }
    }
    selected
}
