use std::collections::VecDeque;

use crate::{
    AxmolApp,
    measurement::{MEASUREMENT_LIMIT, Measurement, SceneMeasurement, valid_name},
    scene::{Molecule, Representation, Style},
    selection::is_water_residue,
};

pub(super) enum ViewEdit<'a> {
    Representations {
        kinds: &'a [Representation],
        show: bool,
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
    Undo,
}

struct RepresentationPatch {
    kind: Representation,
    show: bool,
    mask: Option<Vec<bool>>,
}

enum Patch {
    Representations(Vec<RepresentationPatch>),
    Measurement(String, Option<Measurement>),
}

fn default_surface_mask(molecule: &Molecule) -> Option<Vec<bool>> {
    let includes_atom = |atom: &crate::scene::AtomView| !is_water_residue(&atom.residue_name);
    if molecule.atoms.iter().any(includes_atom) && !molecule.atoms.iter().all(includes_atom) {
        return Some(molecule.atoms.iter().map(includes_atom).collect());
    }
    None
}

pub(super) fn scoped_representation_mask(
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

impl Patch {
    fn bytes(&self) -> usize {
        match self {
            Self::Representations(parts) => parts
                .iter()
                .map(|p| p.mask.as_ref().map_or(0, Vec::len))
                .sum(),
            Self::Measurement(..) => 0,
        }
    }
}

#[derive(Default)]
pub(super) struct History {
    patches: VecDeque<Patch>,
    bytes: usize,
}

impl History {
    pub(super) fn is_empty(&self) -> bool {
        self.patches.is_empty()
    }

    pub(super) fn edit_scoped_representation(
        &mut self,
        molecule: &mut Molecule,
        style: &Style,
        kind: Representation,
        slots: &[usize],
        show: bool,
    ) {
        if slots
            .iter()
            .all(|&slot| molecule.representation_at(style, kind, slot) == show)
        {
            return;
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
        self.push(Patch::Representations(vec![RepresentationPatch {
            kind,
            show: enabled,
            mask,
        }]));
    }

    fn push(&mut self, patch: Patch) -> bool {
        const BYTE_LIMIT: usize = 32 * 1024 * 1024;
        let bytes = patch.bytes();
        if bytes > BYTE_LIMIT {
            *self = Self::default();
            return false;
        }
        while self.patches.len() >= 32 || self.bytes + bytes > BYTE_LIMIT {
            if let Some(old) = self.patches.pop_front() {
                self.bytes -= old.bytes();
            }
        }
        self.bytes += bytes;
        self.patches.push_back(patch);
        true
    }

    fn pop(&mut self) -> Option<Patch> {
        let patch = self.patches.pop_back()?;
        self.bytes -= patch.bytes();
        Some(patch)
    }
}

impl AxmolApp {
    pub(super) fn edit_view(&mut self, command: ViewEdit<'_>) -> Result<(), String> {
        let patch = match command {
            ViewEdit::Representations { kinds, show, scope } => {
                let parts = self.apply_representations(kinds, show, scope)?;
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
            ViewEdit::Undo => return self.undo_view(),
        };
        if !self.history.push(patch) {
            self.say("edit exceeded the undo budget; earlier history was cleared");
        }
        Ok(())
    }

    fn apply_representations(
        &mut self,
        kinds: &[Representation],
        show: bool,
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
        for &kind in kinds {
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
            if old_show == new_show && !mask_changed {
                continue;
            }
            if let Some(old_mask) = old_mask {
                std::mem::swap(old_mask, &mut next);
            }
            parts.push(RepresentationPatch {
                kind,
                show: old_show,
                mask: next,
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

    fn undo_view(&mut self) -> Result<(), String> {
        match self.history.pop().ok_or("nothing to undo")? {
            Patch::Representations(parts) => {
                for part in parts {
                    self.style.set_representation(part.kind, part.show);
                    if let Some(mol) = &mut self.mol {
                        mol.representation_masks[part.kind as usize] = part.mask;
                    }
                }
                self.invalidate_geometry();
            }
            Patch::Measurement(name, previous) => {
                if let Some(previous) = previous {
                    self.named_measurements.insert(name, previous);
                } else {
                    self.named_measurements.remove(&name);
                }
                self.dirty = true;
            }
        }
        self.say("undid last view edit");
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
