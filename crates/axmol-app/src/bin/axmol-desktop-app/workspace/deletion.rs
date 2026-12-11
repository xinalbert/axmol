//! Atomic, undoable object/selection deletion and trajectory-safe atom removal.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    mem,
};

use axmol_app::{Document, ObjectKey};
use axmol_io::{EditedRecord, ImportedStructure, RecordEdit};

use crate::{
    AxmolApp, LoadedFile, Molecule,
    command::SceneTarget,
    desktop_scene::ObjectWorkspace,
    measurement::{SceneEndpoint, SceneMeasurement},
    object_panel::ScenePatch,
    object_tree::{NodeId, ObjectTree},
    saved_selection::SelectionState,
};

pub(crate) const HELP: &[&str] = &[
    "remove EXPR [, TARGET]   delete matching atoms from every trajectory frame",
    "remove solvent | remove hydro | remove sele | remove solvent, #2",
    "TARGET defaults to all displayed records; accepts active, #ID, object or group name.",
    "delete [all|everything|selections|TARGET]   delete objects or selection definitions",
    "delete selections removes definitions only; remove sele deletes selected atoms.",
    "delete NAME deletes a saved selection first; use delete #ID to disambiguate an object.",
    "Deletion supports undo/redo within the existing 32 MiB history budget. Source files are unchanged.",
];

#[derive(Clone, Copy)]
pub(crate) enum DeleteCommand<'a> {
    Atoms {
        expression: &'a str,
        target: SceneTarget<'a>,
    },
    Selections(Option<&'a str>),
    Objects(SceneTarget<'a>),
}

impl<'a> DeleteCommand<'a> {
    pub(crate) fn parse(name: &str, arguments: &'a str) -> Result<Self, String> {
        if name == "remove" {
            let (expression, target) = arguments
                .split_once(',')
                .map_or((arguments, "all"), |(a, b)| (a.trim(), b.trim()));
            if expression.is_empty() {
                return if arguments.is_empty() {
                    Ok(Self::Objects(SceneTarget::All))
                } else {
                    Err("usage: remove EXPR [, TARGET]".into())
                };
            }
            return Ok(Self::Atoms {
                expression,
                target: SceneTarget::parse(target)?,
            });
        }
        match arguments {
            "selections" => Ok(Self::Selections(None)),
            "" | "all" | "everything" => Ok(Self::Objects(SceneTarget::All)),
            _ => Ok(Self::Objects(SceneTarget::parse(arguments)?)),
        }
    }

    pub(crate) fn console_text(self) -> String {
        match self {
            Self::Atoms { expression, target } => {
                format!("remove {expression}, {}", target.console_text())
            }
            Self::Selections(None) => "delete selections".into(),
            Self::Selections(Some(name)) => format!("delete \"{name}\""),
            Self::Objects(target) => format!("delete {}", target.console_text()),
        }
    }
}

pub(crate) struct DeletePatch {
    document: Document,
    tree: ObjectTree,
    saved: SelectionState,
    measurements: BTreeMap<String, SceneMeasurement>,
    changes: Vec<(NodeId, Option<ObjectWorkspace>)>,
    keys: Vec<ObjectKey>,
    stores: Vec<(NodeId, crate::selection::SelStore)>,
    selection_masks: Vec<(NodeId, Vec<bool>)>,
    active: Option<NodeId>,
    bytes: usize,
}

impl DeletePatch {
    pub(crate) fn bytes(&self) -> usize {
        self.bytes
    }
}

impl AxmolApp {
    pub(crate) fn object_change_snapshot(&self) -> DeletePatch {
        DeletePatch {
            document: self.document.clone(),
            tree: self.object_tree.clone(),
            saved: self.saved_selection.clone(),
            measurements: self.scene_measurements.clone(),
            changes: Vec::new(),
            keys: Vec::new(),
            stores: Vec::new(),
            selection_masks: Vec::new(),
            active: self.loaded.as_ref().map(|file| file.node),
            bytes: 0,
        }
    }

    pub(crate) fn record_object_creation(&mut self, mut patch: DeletePatch) {
        let file = self.loaded.as_ref().expect("newly appended object");
        patch.add_keys(file);
        patch.changes.push((file.node, None));
        patch.document = patch.document.snapshot_object_subset(&patch.keys);
        patch.bytes = self.deletion_bytes(&patch);
        self.record_scene_patch(ScenePatch::deletion(patch));
    }

    pub(crate) fn delete_source(&mut self, node: NodeId) -> Result<String, String> {
        let name = self.object_tree.node(node)?.name.clone();
        self.execute_delete(DeleteCommand::Objects(SceneTarget::Node(node)))?;
        Ok(name)
    }

    pub(crate) fn execute_delete(&mut self, command: DeleteCommand<'_>) -> Result<(), String> {
        if let DeleteCommand::Objects(SceneTarget::Selected) = command {
            return self.execute_delete(DeleteCommand::Selections(Some("sele")));
        }
        if let DeleteCommand::Objects(SceneTarget::Name(name)) = command
            && self
                .saved_selection
                .saved
                .contains_key(&name.to_ascii_lowercase())
        {
            return self.execute_delete(DeleteCommand::Selections(Some(name)));
        }
        let mut patch = self.object_change_snapshot();
        match command {
            DeleteCommand::Selections(name) => self.prepare_selection_deletion(&mut patch, name)?,
            DeleteCommand::Objects(target) => self.prepare_object_deletion(&mut patch, target)?,
            DeleteCommand::Atoms { expression, target } => {
                self.prepare_atoms_deletion(&mut patch, expression, target)?;
            }
        }
        if patch.changes.is_empty() && matches!(command, DeleteCommand::Atoms { .. }) {
            self.say("remove: no matching atoms");
            return Ok(());
        }
        patch.keys.sort_unstable();
        patch.keys.dedup();
        patch.active = patch
            .active
            .filter(|node| {
                !patch
                    .changes
                    .iter()
                    .any(|(id, next)| id == node && next.is_none())
            })
            .or_else(|| {
                self.displayed_objects()
                    .find(|(file, _)| {
                        !patch
                            .changes
                            .iter()
                            .any(|(node, next)| *node == file.node && next.is_none())
                    })
                    .map(|(file, _)| file.node)
            });
        patch.document = patch.document.snapshot_object_subset(&patch.keys);
        patch.bytes = self.deletion_bytes(&patch);
        if matches!(command, DeleteCommand::Objects(SceneTarget::All)) {
            self.cancel_imports();
        }
        self.exchange_deletion(&mut patch)?;
        self.record_scene_patch(ScenePatch::deletion(patch));
        Ok(())
    }

    fn local_measurements(
        &self,
        node: NodeId,
    ) -> &BTreeMap<String, crate::measurement::Measurement> {
        if self.loaded.as_ref().is_some_and(|file| file.node == node) {
            &self.named_measurements
        } else {
            &self
                .other_objects
                .iter()
                .find(|entry| entry.file.node == node)
                .expect("displayed object")
                .measurements
        }
    }

    fn deletion_workspace(
        &self,
        file: &LoadedFile,
        molecule: Molecule,
        result: axmol_io::ImportResult,
        active: Option<(usize, usize)>,
    ) -> Result<ObjectWorkspace, String> {
        let (style, selections) = if self
            .loaded
            .as_ref()
            .is_some_and(|current| current.node == file.node)
        {
            (&self.style, &self.sel_store)
        } else {
            let entry = self
                .other_objects
                .iter()
                .find(|entry| entry.file.node == file.node)
                .ok_or("missing object workspace")?;
            (&entry.style, &entry.selections)
        };
        Ok(ObjectWorkspace {
            file: LoadedFile {
                node: file.node,
                name: file.name.clone(),
                dssp: file.dssp.for_result(&result),
                result,
                active,
                identities: file.identities.clone(),
                session: None,
            },
            molecule,
            style: style.clone(),
            selections: selections.clone(),
            backbone: None,
            measure: crate::Measure::default(),
            measurements: self.local_measurements(file.node).clone(),
            history: crate::view_edit::History::default(),
        })
    }

    pub(crate) fn exchange_deletion(&mut self, patch: &mut DeletePatch) -> Result<(), String> {
        for (node, _) in &patch.stores {
            if !self.displayed_objects().any(|(file, _)| file.node == *node) {
                return Err("selection object has closed".into());
            }
        }
        let mut document = self.document.clone();
        document
            .restore_object_subset(&patch.document, &patch.keys)
            .map_err(|error| error.to_string())?;
        let active = self.loaded.as_ref().map(|file| file.node);
        if let Some(current) = self.take_object() {
            self.other_objects.push(current);
        }
        for (node, next) in &mut patch.changes {
            let previous = self
                .other_objects
                .iter()
                .position(|entry| entry.file.node == *node)
                .map(|index| self.other_objects.remove(index));
            if let Some(mut workspace) = next.take() {
                workspace.file.dssp.refresh(&workspace.file.result);
                self.other_objects.push(workspace);
            }
            *next = previous;
            self.viewport.forget_surface(*node);
        }
        for (node, store) in &mut patch.stores {
            let workspace = self
                .other_objects
                .iter_mut()
                .find(|entry| entry.file.node == *node)
                .ok_or("selection object has closed")?;
            mem::swap(store, &mut workspace.selections);
        }
        for (node, mask) in &mut patch.selection_masks {
            let workspace = self
                .other_objects
                .iter_mut()
                .find(|entry| entry.file.node == *node)
                .expect("selection workspace validated before mutation");
            mem::swap(mask, &mut workspace.molecule.selected);
        }
        patch.document = self.document.snapshot_object_subset(&patch.keys);
        self.document = document;
        patch.tree.keep_new_sources_except(
            &self.object_tree,
            &patch
                .changes
                .iter()
                .map(|(node, _)| *node)
                .collect::<Vec<_>>(),
        );
        mem::swap(&mut patch.tree, &mut self.object_tree);
        mem::swap(&mut patch.saved, &mut self.saved_selection);
        mem::swap(&mut patch.measurements, &mut self.scene_measurements);
        if let Some(index) = patch.active.and_then(|node| {
            self.other_objects
                .iter()
                .position(|entry| entry.file.node == node)
        }) {
            let next = self.other_objects.remove(index);
            self.loaded = Some(next.file);
            self.mol = Some(next.molecule);
            self.style = next.style;
            self.backbone = next.backbone;
            self.measure = next.measure;
            self.named_measurements = next.measurements;
            self.sel_store = next.selections;
            self.history = next.history;
        }
        patch.active = active;
        self.playback.pause();
        self.measure_pick = None;
        self.graph_view.visible = false;
        self.sele.needs_redraw = true;
        self.invalidate_geometry();
        Ok(())
    }
}

impl DeletePatch {
    fn add_keys(&mut self, file: &LoadedFile) {
        self.keys
            .extend(file.identities.iter().flatten().map(|(key, _)| *key));
    }

    fn remove_source(&mut self, file: &LoadedFile) -> Result<(), String> {
        self.add_keys(file);
        for (key, _) in file.identities.iter().flatten() {
            self.document
                .remove_object(*key)
                .map_err(|e| e.to_string())?;
        }
        self.tree.remove_source(file.node)?;
        self.saved.forget_source(file.node);
        self.measurements
            .retain(|_, value| value.slots().iter().all(|point| point.source != file.node));
        self.changes.push((file.node, None));
        Ok(())
    }
}

fn preserve_display(next: &mut Molecule, old: &Molecule, slots: &[Option<usize>]) {
    next.highlight_selection = old.highlight_selection;
    for (new, old_slot) in slots.iter().enumerate() {
        let i = old_slot.expect("retained atom");
        next.color[new] = old.color[i];
        next.explicit_color[new] = old.explicit_color[i];
        next.copy_atom_overrides(new, old, i);
        next.visible[new] = old.visible[i];
        next.selected[new] = old.selected[i];
    }
    for (next, old) in next
        .representation_masks
        .iter_mut()
        .zip(&old.representation_masks)
    {
        *next = old.as_ref().map(|mask| {
            slots
                .iter()
                .map(|slot| mask[slot.expect("retained atom")])
                .collect()
        });
    }
    next.remap_cartoon_dash(old, slots);
}

fn remap_measurements(
    measurements: &mut BTreeMap<String, SceneMeasurement>,
    node: NodeId,
    record: usize,
    old: &ImportedStructure,
    edited: &EditedRecord,
) {
    let keys = edited
        .structure
        .topology()
        .atoms()
        .iter()
        .zip(&edited.previous_slots)
        .filter_map(|(atom, slot)| {
            slot.map(|slot| (old.topology().atoms()[slot].key(), atom.key()))
        })
        .collect::<HashMap<_, _>>();
    *measurements = measurements
        .iter()
        .filter_map(|(name, value)| {
            value
                .try_map(|point| {
                    if point.source != node || point.record != record {
                        return Ok(point);
                    }
                    keys.get(&point.atom)
                        .map(|atom| SceneEndpoint {
                            atom: *atom,
                            ..point
                        })
                        .ok_or_else(|| "removed measurement endpoint".into())
                })
                .ok()
                .map(|value| (name.clone(), value))
        })
        .collect();
}

fn remap_removed_record(patch: &mut DeletePatch, node: NodeId, record: usize) {
    let convert = |mut point: SceneEndpoint| {
        if point.source == node {
            if point.record == record {
                return None;
            }
            if point.record > record {
                point.record -= 1;
            }
        }
        Some(point)
    };
    for atoms in patch.saved.saved.values_mut() {
        *atoms = atoms.iter().copied().filter_map(convert).collect();
    }
    patch.saved.labels = mem::take(&mut patch.saved.labels)
        .into_iter()
        .filter_map(|((source, index), labels)| {
            convert(SceneEndpoint {
                source,
                record: index,
                atom: labels.keys().next().copied()?,
            })
            .map(|point| ((point.source, point.record), labels))
        })
        .collect();
    patch.saved.label_offsets = mem::take(&mut patch.saved.label_offsets)
        .into_iter()
        .filter_map(|(mut target, offset)| {
            if target.source == node
                && let Some((index, selection, site)) = target.member
            {
                if index == record {
                    return None;
                }
                target.member = Some((index - usize::from(index > record), selection, site));
            }
            Some((target, offset))
        })
        .collect();
    patch.measurements = mem::take(&mut patch.measurements)
        .into_iter()
        .filter_map(|(name, value)| {
            value
                .try_map(|point| convert(point).ok_or_else(|| "removed record".into()))
                .ok()
                .map(|value| (name, value))
        })
        .collect();
}

fn workspace_bytes(file: &LoadedFile, molecule: &Molecule) -> usize {
    let molecule_bytes = molecule.atoms.len() * (mem::size_of::<crate::scene::AtomView>() + 64);
    molecule_bytes
        + file
            .result
            .structures()
            .iter()
            .map(|structure| {
                let atoms = structure.topology().atom_count();
                let inline_frames = if structure
                    .trajectory_source()
                    .is_some_and(axmol_io::TrajectorySource::is_indexed)
                {
                    0
                } else {
                    structure.frame_count()
                };
                let projection = structure
                    .trajectory_source()
                    .and_then(axmol_io::TrajectorySource::atom_projection)
                    .map_or(0, |(seed, slots)| {
                        seed.topology()
                            .atom_count()
                            .saturating_mul(176)
                            .saturating_add(mem::size_of_val(slots))
                    });
                atoms
                    .saturating_mul(128 + inline_frames.saturating_mul(48))
                    .saturating_add(projection)
            })
            .sum::<usize>()
}

mod budget;
mod prepare;

#[cfg(test)]
mod tests;
