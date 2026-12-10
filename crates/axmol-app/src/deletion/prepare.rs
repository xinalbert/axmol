//! Validate every source before a deletion changes the live document.
use super::{
    AxmolApp, DeletePatch, HashMap, HashSet, LoadedFile, Molecule, RecordEdit, SceneTarget,
    SelectionState, preserve_display, remap_measurements, remap_removed_record,
};

impl AxmolApp {
    pub(super) fn prepare_selection_deletion(
        &self,
        patch: &mut DeletePatch,
        name: Option<&str>,
    ) -> Result<(), String> {
        let normalized = name.map(str::to_ascii_lowercase);
        let name = normalized.as_deref();
        if let Some(name) = name
            && name != "sele"
            && !patch.saved.saved.contains_key(name)
        {
            return Err(format!("unknown saved selection {name:?}"));
        }
        if let Some(name) = name {
            patch.saved.saved.remove(name);
            patch.saved.surfaces.remove(name);
        } else {
            patch.saved.saved.clear();
            patch.saved.surfaces.clear();
        }
        patch.document.delete_named_selections(name);
        for (file, view) in self.displayed_objects() {
            if name.is_none_or(|name| name == "sele") {
                patch
                    .selection_masks
                    .push((file.node, vec![false; view.molecule.atoms.len()]));
            }
            let mut selections = if self
                .loaded
                .as_ref()
                .is_some_and(|active| active.node == file.node)
            {
                self.sel_store.clone()
            } else {
                self.other_objects
                    .iter()
                    .find(|entry| entry.file.node == file.node)
                    .ok_or("missing workspace")?
                    .selections
                    .clone()
            };
            if let Some(name) = name {
                selections.named.remove(name);
            } else {
                selections.named.clear();
            }
            patch.stores.push((file.node, selections));
        }

        Ok(())
    }
    pub(super) fn prepare_object_deletion(
        &self,
        patch: &mut DeletePatch,
        target: SceneTarget<'_>,
    ) -> Result<(), String> {
        let node = self.scene_target_node(target)?;
        let targets = node.map(|id| self.object_tree.targets(id)).transpose()?;
        for (file, _) in self
            .displayed_objects()
            .filter(|(file, _)| targets.as_ref().is_none_or(|ids| ids.contains(&file.node)))
        {
            patch.remove_source(file)?;
        }
        if let Some(node) = node {
            if patch.tree.node(node).is_ok() {
                patch.tree.remove_node(node)?;
            }
        } else {
            patch.tree.clear();
            patch.saved = SelectionState::default();
            patch.document.delete_named_selections(None);
        }

        Ok(())
    }
    pub(super) fn prepare_atoms_deletion(
        &self,
        patch: &mut DeletePatch,
        expression: &str,
        target: SceneTarget<'_>,
    ) -> Result<(), String> {
        let scopes = self.selection_scopes(expression, true)?;
        let node = self.scene_target_node(target)?;
        let targets = node.map(|id| self.object_tree.targets(id)).transpose()?;
        for (file, view) in self.displayed_objects() {
            if targets
                .as_ref()
                .is_some_and(|ids| !ids.contains(&file.node))
            {
                continue;
            }
            let mask = &scopes[&file.node];
            let selected_mask;
            let mask = if matches!(target, SceneTarget::Selected) {
                selected_mask = mask
                    .iter()
                    .zip(&view.molecule.selected)
                    .map(|(a, b)| *a && *b)
                    .collect::<Vec<_>>();
                &selected_mask
            } else {
                mask
            };
            if !mask.contains(&true) {
                continue;
            }
            self.prepare_atom_removal(patch, file, view.molecule, mask)?;
        }

        Ok(())
    }
    fn prepare_atom_removal(
        &self,
        patch: &mut DeletePatch,
        file: &LoadedFile,
        previous: &Molecule,
        mask: &[bool],
    ) -> Result<(), String> {
        let (record, frame) = file.active.ok_or("object has no active record")?;
        let old = &file.result.structures()[record];
        let atoms = old
            .topology()
            .atoms()
            .iter()
            .zip(mask)
            .filter_map(|(atom, selected)| selected.then_some(atom.key()))
            .collect::<HashSet<_>>();
        patch.add_keys(file);
        if atoms.len() == old.topology().atom_count() {
            if file.result.structures().len() == 1 {
                return patch.remove_source(file);
            }
            return self.prepare_record_removal(patch, file, previous, record);
        }
        let edited = old.edited(frame, RecordEdit::DeleteAtoms(&atoms))?;
        let data = edited
            .structure
            .load_frame(frame)
            .map_err(|e| e.to_string())?;
        let mut molecule =
            Molecule::from_record_frame(&edited.structure, frame, &data, &previous.name)
                .map_err(|e| e.to_string())?;
        preserve_display(&mut molecule, previous, &edited.previous_slots);
        let (key, _) = file.identity().ok_or("missing object identity")?;
        patch
            .document
            .install_edited_record(key, &edited, data)
            .map_err(|e| e.to_string())?;
        patch.saved.remap_record(
            file.node,
            record,
            old.topology(),
            edited.structure.topology(),
            &edited.previous_slots,
        );
        remap_measurements(&mut patch.measurements, file.node, record, old, &edited);
        let mut result = file.result.clone();
        result
            .replace_record(record, edited.structure)
            .ok_or("missing record")?;
        let mut next = self.deletion_workspace(file, molecule, result, file.active)?;
        for mask in next.selections.named.values_mut() {
            *mask = edited
                .previous_slots
                .iter()
                .map(|slot| slot.is_some_and(|i| mask[i]))
                .collect();
        }
        let reverse = edited
            .previous_slots
            .iter()
            .enumerate()
            .filter_map(|(new, old)| old.map(|old| (old, new)))
            .collect::<HashMap<_, _>>();
        next.measurements = self
            .local_measurements(file.node)
            .iter()
            .filter_map(|(name, measurement)| {
                measurement
                    .try_map(|slot| {
                        reverse
                            .get(&slot)
                            .copied()
                            .ok_or_else(|| "removed atom".into())
                    })
                    .ok()
                    .map(|value| (name.clone(), value))
            })
            .collect();
        patch.changes.push((file.node, Some(next)));
        Ok(())
    }
    fn prepare_record_removal(
        &self,
        patch: &mut DeletePatch,
        file: &LoadedFile,
        molecule: &Molecule,
        record: usize,
    ) -> Result<(), String> {
        let mut result = file.result.clone();
        result.remove_record(record).ok_or("missing record")?;
        let next_record = record.min(result.structures().len() - 1);
        let data = result.structures()[next_record]
            .load_frame(0)
            .map_err(|e| e.to_string())?;
        let molecule = Molecule::from_record_frame(
            &result.structures()[next_record],
            0,
            &data,
            &molecule.name,
        )
        .map_err(|e| e.to_string())?;
        let mut next = self.deletion_workspace(file, molecule, result, Some((next_record, 0)))?;
        let (key, _) = next
            .file
            .identities
            .remove(record)
            .ok_or("missing object identity")?;
        patch
            .document
            .remove_object(key)
            .map_err(|e| e.to_string())?;
        let (next_key, _) = next.file.identity().ok_or("missing next object identity")?;
        patch
            .document
            .set_object_frame(next_key, data)
            .map_err(|e| e.to_string())?;
        remap_removed_record(patch, file.node, record);
        next.selections.named.clear();
        patch.changes.push((file.node, Some(next)));
        Ok(())
    }
}
