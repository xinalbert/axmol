use crate::{
    AxmolApp,
    edit_history::{EditHistory, HistoryAction, PatchSize},
    measurement::{MEASUREMENT_LIMIT, Measurement, SceneMeasurement, valid_name},
    scene::{Molecule, Representation, Style},
    selection::is_water_residue,
};

pub(crate) enum ViewEdit<'a> {
    Representations {
        kinds: &'a [Representation],
        show: bool,
        scope: Option<&'a [bool]>,
    },
    ShowAs {
        kind: Representation,
        scope: Option<&'a [bool]>,
    },
    Measurement {
        name: String,
        value: Option<Measurement>,
    },
    SceneMeasurement {
        name: String,
        value: Option<SceneMeasurement>,
    },
}

pub(crate) struct RepresentationPatch {
    kind: Representation,
    show: bool,
    mask: Option<Vec<bool>>,
    object_override: Option<(crate::object_tree::NodeId, Option<bool>)>,
}

pub(crate) enum Patch {
    Representations(Vec<RepresentationPatch>),
    Measurement(String, Option<Measurement>),
    Coordinates(crate::atom_move::CoordinatePatch),
}

pub(crate) fn default_surface_mask(molecule: &Molecule) -> Option<Vec<bool>> {
    let includes_atom = |atom: &crate::scene::AtomView| !is_water_residue(&atom.residue_name);
    if molecule.atoms.iter().any(includes_atom) && !molecule.atoms.iter().all(includes_atom) {
        return Some(molecule.atoms.iter().map(includes_atom).collect());
    }
    None
}

pub(crate) fn scoped_representation_mask(
    previous: Option<&[bool]>,
    enabled: bool,
    scope: &[bool],
    show: bool,
) -> Vec<bool> {
    let mut mask = previous.map_or_else(|| vec![enabled; scope.len()], <[bool]>::to_vec);
    for (&included, visible) in scope.iter().zip(&mut mask) {
        if included {
            *visible = show;
        }
    }
    mask
}

impl PatchSize for Patch {
    fn bytes(&self) -> usize {
        match self {
            Self::Representations(parts) => parts
                .iter()
                .map(|p| p.mask.as_ref().map_or(0, Vec::len))
                .sum(),
            Self::Measurement(..) => 0,
            Self::Coordinates(patch) => patch.bytes(),
        }
    }
}

pub(crate) type History = EditHistory<Patch>;

impl History {
    pub(crate) fn record_coordinates(
        &mut self,
        order: u64,
        patch: crate::atom_move::CoordinatePatch,
    ) -> bool {
        self.record(order, Patch::Coordinates(patch))
    }

    pub(crate) fn edit_scoped_representation(
        &mut self,
        molecule: &mut Molecule,
        style: &Style,
        edit: (Representation, bool),
        slots: &[usize],
        order: u64,
    ) -> bool {
        let (kind, show) = edit;
        if slots
            .iter()
            .all(|&slot| molecule.representation_at(style, kind, slot) == show)
        {
            return false;
        }
        let enabled = style.representation(kind);
        let previous = &mut molecule.representation_masks[kind as usize];
        let mut next = previous
            .clone()
            .unwrap_or_else(|| vec![enabled; molecule.atoms.len()]);
        for &slot in slots {
            next[slot] = show;
        }
        let mask = previous.replace(next);
        self.record(
            order,
            Patch::Representations(vec![RepresentationPatch {
                kind,
                show: enabled,
                mask,
                object_override: None,
            }]),
        );
        true
    }
}

impl AxmolApp {
    pub(crate) fn edit_view(&mut self, command: ViewEdit<'_>) -> Result<(), String> {
        let patch = match command {
            ViewEdit::Representations { kinds, show, scope } => {
                let edits = kinds
                    .iter()
                    .copied()
                    .map(|kind| (kind, show))
                    .collect::<Vec<_>>();
                let parts = self.apply_representations(&edits, scope)?;
                if parts.is_empty() {
                    return Ok(());
                }
                Patch::Representations(parts)
            }
            ViewEdit::ShowAs { kind, scope } => {
                let edits = Representation::ALL.map(|candidate| (candidate, candidate == kind));
                let parts = self.apply_representations(&edits, scope)?;
                if parts.is_empty() {
                    return Ok(());
                }
                Patch::Representations(parts)
            }
            ViewEdit::Measurement { name, value } => {
                if !valid_name(&name) {
                    return Err(
                        "measurement name must have 1–64 letters, digits, underscores or hyphens"
                            .into(),
                    );
                }
                let previous = self.named_measurements.get(&name).copied();
                if let Some(value) = value {
                    if previous.is_none() && self.named_measurements.len() == MEASUREMENT_LIMIT {
                        return Err(format!(
                            "at most {MEASUREMENT_LIMIT} named measurements are supported"
                        ));
                    }
                    let number = self.measurement_value(value)?;
                    if previous == Some(value) {
                        return Ok(());
                    }
                    self.named_measurements.insert(name.clone(), value);
                    self.say(format!("{name} = {}", value.format(number)));
                } else if self.named_measurements.remove(&name).is_none() {
                    return Err(format!("unknown measurement {name}"));
                }
                self.dirty = true;
                Patch::Measurement(name, previous)
            }
            ViewEdit::SceneMeasurement { name, value } => {
                return self.edit_scene_measurement(name, value);
            }
        };
        let order = self.record_edit_order();
        if !self.history.record(order, patch) {
            self.say("edit exceeded the undo budget; earlier history was cleared");
        }
        Ok(())
    }

    fn apply_representations(
        &mut self,
        edits: &[(Representation, bool)],
        scope: Option<&[bool]>,
    ) -> Result<Vec<RepresentationPatch>, String> {
        if let Some(scope) = scope
            && self
                .mol
                .as_ref()
                .is_none_or(|mol| mol.atoms.len() != scope.len())
        {
            return Err("representation selection does not match the active record".into());
        }
        let mut parts = Vec::new();
        for &(kind, show) in edits {
            let old_show = self.style.representation(kind);
            let default_mask = if kind == Representation::Surface && show && scope.is_none() {
                self.mol.as_ref().and_then(default_surface_mask)
            } else {
                None
            };
            let old_mask = self
                .mol
                .as_mut()
                .map(|mol| &mut mol.representation_masks[kind as usize]);
            let mut next = scope.map_or(default_mask, |scope| {
                let previous = old_mask.as_ref().and_then(|mask| mask.as_deref());
                Some(scoped_representation_mask(previous, old_show, scope, show))
            });
            let new_show = if scope.is_some() { old_show } else { show };
            let mask_changed = old_mask.as_ref().is_some_and(|mask| **mask != next);
            let object_override = if scope.is_none()
                && let Some(file) = &self.loaded
            {
                let node = self.object_tree.node_mut(file.node)?;
                let previous = node.representations.insert(kind, show);
                (previous != Some(show)).then_some((file.node, previous))
            } else {
                None
            };
            if old_show == new_show && !mask_changed && object_override.is_none() {
                continue;
            }
            if let Some(old_mask) = old_mask {
                std::mem::swap(old_mask, &mut next);
            }
            parts.push(RepresentationPatch {
                kind,
                show: old_show,
                mask: next,
                object_override,
            });
            self.style.set_representation(kind, new_show);
            if kind == Representation::Surface
                && !show
                && scope.is_none()
                && let Some(file) = &self.loaded
            {
                self.viewport.forget_surface(file.node);
            }
            if show
                && (kind.is_backbone() || kind == Representation::Surface)
                && !self.viewport.gpu_enabled()
            {
                self.say(format!("{} needs the wgpu viewport", kind.name()));
            }
        }
        if !parts.is_empty() {
            self.invalidate_geometry();
        }
        Ok(parts)
    }

    pub(crate) fn apply_view_history(&mut self, action: HistoryAction) -> Result<(), String> {
        let mut entry = self
            .history
            .pop(action)
            .ok_or_else(|| format!("nothing to {}", action.command()))?;
        let description = match &mut entry.patch {
            Patch::Representations(parts) => {
                for part in parts {
                    if let Some((id, previous)) = &mut part.object_override {
                        let representations = &mut self.object_tree.node_mut(*id)?.representations;
                        *previous = if let Some(show) = *previous {
                            representations.insert(part.kind, show)
                        } else {
                            representations.remove(&part.kind)
                        };
                    }
                    let enabled = self.style.representation(part.kind);
                    self.style.set_representation(part.kind, part.show);
                    part.show = enabled;
                    if let Some(mol) = &mut self.mol {
                        std::mem::swap(
                            &mut mol.representation_masks[part.kind as usize],
                            &mut part.mask,
                        );
                    }
                }
                self.invalidate_geometry();
                "last view edit"
            }
            Patch::Measurement(name, previous) => {
                *previous = if let Some(value) = *previous {
                    self.named_measurements.insert(name.clone(), value)
                } else {
                    self.named_measurements.remove(name)
                };
                self.dirty = true;
                "last view edit"
            }
            Patch::Coordinates(patch) => {
                if let Err(error) = self.exchange_positions(patch) {
                    self.history.push(action, entry);
                    return Err(error);
                }
                "coordinate edit"
            }
        };
        entry.order = self.next_edit_order();
        self.history.push(action.opposite(), entry);
        let verb = match action {
            HistoryAction::Undo => "undid",
            HistoryAction::Redo => "redid",
        };
        self.say(format!("{verb} {description}"));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axmol_io::ImportFormat;

    use super::*;
    use crate::surface::SurfaceKind;

    #[test]
    fn show_surface_defaults_to_ses_without_water_and_accepts_explicit_scope() {
        let mut viewer = AxmolApp::new(None, Vec::new(), None, Arc::default());
        viewer.load_text(crate::DEMO_PDB, ImportFormat::Pdb, "1tii.pdb");
        viewer.run_command("show surface");
        assert_eq!(viewer.style.surface_kind, SurfaceKind::Ses);
        let molecule = viewer.mol.as_ref().unwrap();
        let slot = |is_water| {
            molecule
                .atoms
                .iter()
                .position(|atom| is_water_residue(&atom.residue_name) == is_water)
                .unwrap()
        };
        let (protein, water) = (slot(false), slot(true));
        let contains = |viewer: &AxmolApp, slot| {
            viewer.mol.as_ref().unwrap().representation_at(
                &viewer.style,
                Representation::Surface,
                slot,
            )
        };
        assert!(contains(&viewer, protein));
        assert!(!contains(&viewer, water));
        viewer.run_command("show surface, water");
        assert!(contains(&viewer, water));
        viewer.run_command("undo");
        assert!(!contains(&viewer, water));
        viewer.run_command("surface_mode vdw");
        assert_eq!(viewer.style.surface_kind, SurfaceKind::Vdw);
    }
}
