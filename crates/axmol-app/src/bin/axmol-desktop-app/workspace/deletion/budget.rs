//! Conservative retained-data estimates for the existing bounded undo history.
use super::{
    AxmolApp, BTreeMap, DeletePatch, ObjectTree, SceneEndpoint, SceneMeasurement, SelectionState,
    mem, workspace_bytes,
};

impl AxmolApp {
    pub(super) fn deletion_bytes(&self, patch: &DeletePatch) -> usize {
        let metadata = metadata_bytes(
            &self.object_tree,
            &self.saved_selection,
            &self.scene_measurements,
        )
        .max(metadata_bytes(
            &patch.tree,
            &patch.saved,
            &patch.measurements,
        ));
        let definitions = self
            .document
            .named_selection_bytes()
            .max(patch.document.named_selection_bytes());
        let stores = patch
            .stores
            .iter()
            .map(|(node, store)| {
                let previous = if self.loaded.as_ref().is_some_and(|file| file.node == *node) {
                    &self.sel_store
                } else {
                    &self
                        .other_objects
                        .iter()
                        .find(|entry| entry.file.node == *node)
                        .expect("prepared selection workspace")
                        .selections
                };
                store_bytes(store).max(store_bytes(previous))
            })
            .sum::<usize>();
        let masks = patch
            .selection_masks
            .iter()
            .map(|(_, mask)| mask.len())
            .sum::<usize>();
        let workspaces = self
            .displayed_objects()
            .filter_map(|(file, view)| {
                let (_, next) = patch.changes.iter().find(|(node, _)| *node == file.node)?;
                let (history, store) = if self
                    .loaded
                    .as_ref()
                    .is_some_and(|active| active.node == file.node)
                {
                    (&self.history, &self.sel_store)
                } else {
                    let entry = self
                        .other_objects
                        .iter()
                        .find(|entry| entry.file.node == file.node)?;
                    (&entry.history, &entry.selections)
                };
                let previous = workspace_bytes(file, view.molecule)
                    .saturating_add(history.retained_bytes())
                    .saturating_add(store_bytes(store));
                let next = next.as_ref().map_or(0, |entry| {
                    workspace_bytes(&entry.file, &entry.molecule)
                        .saturating_add(entry.history.retained_bytes())
                        .saturating_add(store_bytes(&entry.selections))
                });
                Some(previous.max(next))
            })
            .sum::<usize>();
        metadata
            .saturating_add(definitions)
            .saturating_add(stores)
            .saturating_add(masks)
            .saturating_add(workspaces)
    }
}

fn store_bytes(store: &crate::selection::SelStore) -> usize {
    store
        .named
        .iter()
        .map(|(name, mask)| name.len() + mask.len())
        .sum()
}

fn metadata_bytes(
    tree: &ObjectTree,
    saved: &SelectionState,
    measurements: &BTreeMap<String, SceneMeasurement>,
) -> usize {
    let tree = tree
        .nodes()
        .iter()
        .map(|node| {
            mem::size_of::<crate::object_tree::Node>()
                + node.name.len()
                + node.representations.len() * 32
        })
        .sum::<usize>();
    let selections = saved
        .saved
        .iter()
        .map(|(name, atoms)| {
            let surface = saved
                .surfaces
                .get(name)
                .map_or(0, |surface| name.len() + mem::size_of_val(surface) + 64);
            name.len() + atoms.len() * mem::size_of::<SceneEndpoint>() + surface
        })
        .sum::<usize>();
    let labels = saved
        .labels
        .values()
        .flat_map(|labels| labels.values())
        .map(|label| {
            mem::size_of::<crate::saved_selection::AtomLabel>() + 64 + label.content.text_bytes()
        })
        .sum::<usize>();
    let measurements = measurements
        .keys()
        .map(|name| name.len() + mem::size_of::<SceneMeasurement>() + 64)
        .sum::<usize>();
    tree.saturating_add(selections)
        .saturating_add(labels)
        .saturating_add(
            saved.label_offsets.len()
                * (mem::size_of::<(crate::labels::LabelTarget, [f32; 2])>() + 64),
        )
        .saturating_add(measurements)
}
