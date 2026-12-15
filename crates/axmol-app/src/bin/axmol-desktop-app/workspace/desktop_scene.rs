//! Desktop projection of Document objects and their per-object view state.

use std::collections::BTreeMap;

use axmol_app::{Document, InstanceKey, ObjectKey, SceneAtomRef, commands::register_structure};
use axmol_io::ImportResult;

use crate::{
    AxmolApp, LoadedFile, Measure, Measurement, Molecule, Style, command::SceneTarget,
    object_tree::NodeId, representation::Backbone, scene::fit_atoms, selection::SelStore,
    view_edit::History, viewport::RenderObject,
};

impl LoadedFile {
    pub(crate) fn register(
        document: &mut Document,
        name: String,
        result: ImportResult,
    ) -> Result<Self, String> {
        let mut identities = Vec::with_capacity(result.structures().len());
        for structure in result.structures() {
            if structure.frame_count() == 0 {
                identities.push(None);
                continue;
            }
            let base = Self::molecule_name(structure, &name);
            let mut unique = base.to_owned();
            let mut suffix = 2;
            while document
                .objects()
                .iter()
                .any(|object| object.name() == unique)
            {
                unique = format!("{base} ({suffix})");
                suffix += 1;
            }
            let key = register_structure(document, unique, structure, false)
                .map_err(|error| error.to_string())?;
            let instance = document
                .identity_instance(key)
                .ok_or("missing identity instance")?;
            identities.push(Some((key, instance)));
        }
        let dssp = crate::dssp_job::State::new(&result);
        Ok(Self {
            node: 0,
            name,
            result,
            active: None,
            identities,
            session: None,
            dssp,
        })
    }

    pub(crate) fn identity(&self) -> Option<(ObjectKey, InstanceKey)> {
        self.identities.get(self.active?.0).copied().flatten()
    }

    pub(crate) fn build_backbone(
        &self,
        document: &Document,
        molecule: &Molecule,
        style: &Style,
    ) -> Option<Result<Backbone, String>> {
        let (record, frame) = self.active?;
        let (key, _) = self.identity()?;
        let data = document.object(key).ok()?.frame();
        Some(Backbone::build_styled_frame(
            &self.result.structures()[record],
            frame,
            data,
            molecule,
            self.dssp.assignment(record, key, data),
            style.representation_styles.cartoon,
        ))
    }
}

#[cfg(test)]
mod tests;

pub(crate) struct ObjectWorkspace {
    pub(crate) file: LoadedFile,
    pub(crate) molecule: Molecule,
    pub(crate) style: Style,
    pub(crate) backbone: Option<Result<Backbone, String>>,
    pub(crate) measure: Measure,
    pub(crate) measurements: BTreeMap<String, Measurement>,
    pub(crate) history: History,
    pub(crate) selections: SelStore,
}

impl ObjectWorkspace {
    pub(crate) fn prepare_backbone(&mut self, document: &Document) {
        if self.backbone.is_some()
            || !crate::Representation::ALL.into_iter().any(|kind| {
                kind.is_backbone() && self.molecule.has_representation(&self.style, kind)
            })
        {
            return;
        }
        self.backbone = self
            .file
            .build_backbone(document, &self.molecule, &self.style);
    }

    pub(crate) fn render_object(&self) -> RenderObject<'_> {
        RenderObject {
            node: self.file.node,
            molecule: &self.molecule,
            style: &self.style,
            backbone: self
                .backbone
                .as_ref()
                .and_then(|result| result.as_ref().ok()),
        }
    }
}

pub(crate) struct ObjectPick {
    pub node: crate::object_tree::NodeId,
    pub identity: SceneAtomRef,
    pub slot: usize,
    pub label: String,
}

impl AxmolApp {
    pub(crate) fn create_object(&mut self, name: &str, selection: &str) -> Result<(), String> {
        axmol_app::commands::validate_selection_name(name).map_err(|error| error.to_string())?;
        if matches!(
            name.to_ascii_lowercase().as_str(),
            "active" | "everything" | "selections"
        ) {
            return Err(format!("scene name {name:?} is reserved"));
        }
        if self
            .object_tree
            .nodes()
            .iter()
            .any(|node| node.name.eq_ignore_ascii_case(name))
            || self.named_selection_masks(name).is_some()
            || self
                .document
                .objects()
                .iter()
                .any(|object| object.name().eq_ignore_ascii_case(name))
        {
            return Err(format!("scene name {name:?} is already in use"));
        }
        let scopes = self.selection_scopes(selection, true)?;
        let mut matches = self.displayed_objects().filter_map(|(file, _)| {
            let mask = scopes.get(&file.node)?;
            mask.contains(&true).then_some((file, mask))
        });
        let (file, mask) = matches
            .next()
            .ok_or_else(|| format!("selection matches no atoms: {selection}"))?;
        if matches.next().is_some() {
            return Err(
                "create requires atoms from one object; narrow the selection with object NAME"
                    .into(),
            );
        }
        let (record, frame) = file.active.ok_or("object has no active record")?;
        let result = file.result.extract_frame(record, frame, mask, name)?;
        drop(matches);
        let atoms = result.structures()[0].topology().atom_count();
        let before = self.object_change_snapshot();
        let mut camera = self.cam.clone();
        if let Some(molecule) = &self.mol {
            camera.target.get_or_insert(molecule.center);
        }
        self.append_structure(result, name.to_owned(), false)?;
        self.cam = camera;
        self.sequence_panel.show_structure();
        self.record_object_creation(before);
        self.say(format!(
            "created {name}: {atoms} atoms from frame {}",
            frame + 1
        ));
        Ok(())
    }

    pub(crate) fn append_result(
        &mut self,
        result: ImportResult,
        name: String,
    ) -> Result<(), String> {
        self.append_structure(result, name, true)
    }

    fn append_structure(
        &mut self,
        result: ImportResult,
        name: String,
        inherit_style: bool,
    ) -> Result<(), String> {
        let structure = result
            .structures()
            .first()
            .filter(|structure| !structure.frames().is_empty())
            .ok_or_else(|| format!("{name}: no structure with coordinates"))?;
        let mut molecule =
            Molecule::from_structure(structure, 0, LoadedFile::molecule_name(structure, &name));
        molecule.highlight_selection = self.sele.highlight;
        let mut document = self.document.clone();
        let mut file = LoadedFile::register(&mut document, name, result)?;
        file.node = self.object_tree.add_source(&file.name)?;
        let (object, instance) = file.identities[0].ok_or("missing object identity")?;
        for diagnostic in file.result.diagnostics() {
            self.say(format!(
                "{}:{}: {}",
                file.name,
                diagnostic.location().line(),
                diagnostic.message()
            ));
        }
        let message = format!(
            "added {} (object {}, instance {})",
            file.name,
            object.get(),
            instance.get()
        );
        self.install_appended(document, file, molecule, inherit_style)?;
        self.say(message);
        Ok(())
    }

    pub(crate) fn install_appended(
        &mut self,
        document: Document,
        mut file: LoadedFile,
        mut molecule: Molecule,
        inherit_style: bool,
    ) -> Result<(), String> {
        self.flush_control_command();
        file.active = Some((0, 0));
        let mut style = Style::default();
        let mut representations = BTreeMap::new();
        if inherit_style && let Some(active) = &self.loaded {
            let source = self.object_tree.node(active.node)?;
            let palette = source.palette;
            let label_style = source.label_style;
            representations = source.representations.clone();
            let target = self.object_tree.node_mut(file.node)?;
            target.palette = palette;
            target.label_style = label_style;
            target.representations.clone_from(&representations);
            if let Some(palette) = palette {
                palette.apply(&mut molecule);
            }
            style = self.style.clone();
        } else {
            crate::appearance::copy_appearance(&self.style, &mut style);
        }
        self.prepare_backbone();
        if let Some(previous) = self.take_object() {
            self.other_objects.push(previous);
        }
        self.document = document;
        self.graph_view.visible = false;
        self.loaded = Some(file);
        self.mol = Some(molecule);
        self.style = style;
        self.set_initial_representation();
        self.apply_representation_overrides(representations);
        self.fit_scene();
        self.invalidate_geometry();
        Ok(())
    }

    pub(crate) fn take_object(&mut self) -> Option<ObjectWorkspace> {
        let file = self.loaded.take()?;
        let molecule = self.mol.take()?;
        self.playback.pause();
        self.measure_pick = None;
        Some(ObjectWorkspace {
            file,
            molecule,
            style: std::mem::take(&mut self.style),
            backbone: self.backbone.take(),
            measure: std::mem::take(&mut self.measure),
            measurements: std::mem::take(&mut self.named_measurements),
            history: std::mem::take(&mut self.history),
            selections: std::mem::take(&mut self.sel_store),
        })
    }

    pub(crate) fn focus_object(&mut self, argument: Option<&str>) -> Result<(), String> {
        let id = argument
            .and_then(|value| value.parse::<u32>().ok())
            .ok_or("usage: object <ID from objects>")?;
        if self
            .loaded
            .as_ref()
            .and_then(LoadedFile::identity)
            .is_some_and(|(object, _)| object.get() == id)
        {
            return Ok(());
        }
        let index = self
            .other_objects
            .iter()
            .position(|entry| {
                entry
                    .file
                    .identity()
                    .is_some_and(|(object, _)| object.get() == id)
            })
            .ok_or_else(|| format!("no displayed object with ID {id}"))?;
        self.prepare_backbone();
        let next = self.other_objects.remove(index);
        if let Some(previous) = self.take_object() {
            self.other_objects.insert(index, previous);
        }
        self.loaded = Some(next.file);
        self.mol = Some(next.molecule);
        self.style = next.style;
        self.backbone = next.backbone;
        self.measure = next.measure;
        self.named_measurements = next.measurements;
        self.history = next.history;
        self.sel_store = next.selections;
        self.invalidate_geometry();
        self.say(format!("active object {id}"));
        Ok(())
    }

    pub(crate) fn displayed_objects(
        &self,
    ) -> impl Iterator<Item = (&LoadedFile, RenderObject<'_>)> {
        self.loaded
            .as_ref()
            .zip(self.mol.as_ref())
            .map(|(file, molecule)| {
                (
                    file,
                    RenderObject {
                        node: file.node,
                        molecule,
                        style: &self.style,
                        backbone: self
                            .backbone
                            .as_ref()
                            .and_then(|result| result.as_ref().ok()),
                    },
                )
            })
            .into_iter()
            .chain(
                self.other_objects
                    .iter()
                    .map(|entry| (&entry.file, entry.render_object())),
            )
    }

    pub(crate) fn visible_objects(&self) -> impl Iterator<Item = (&LoadedFile, RenderObject<'_>)> {
        self.displayed_objects()
            .filter(|(file, _)| self.object_tree.visible(file.node))
    }

    fn object_rows(&self) -> Vec<(u32, String, bool)> {
        let mut rows: Vec<_> = self
            .displayed_objects()
            .enumerate()
            .filter_map(|(index, (file, _))| {
                let (key, instance) = file.identity()?;
                let definition = self
                    .document
                    .objects()
                    .iter()
                    .find(|object| object.key() == key)?;
                let name = self
                    .object_tree
                    .node(file.node)
                    .map_or(definition.name(), |node| &node.name);
                Some((
                    key.get(),
                    format!("{}  {}  (instance {})", key.get(), name, instance.get()),
                    index == 0,
                ))
            })
            .collect();
        rows.sort_by_key(|row| row.0);
        rows
    }

    pub(crate) fn list_objects(&mut self) {
        for (_, label, active) in self.object_rows() {
            self.say(if active {
                format!("{label} [active]")
            } else {
                label
            });
        }
    }

    pub(crate) fn scene_target_node(
        &self,
        target: SceneTarget<'_>,
    ) -> Result<Option<NodeId>, String> {
        match target {
            SceneTarget::All | SceneTarget::Selected => Ok(None),
            SceneTarget::Active => Ok(Some(self.loaded.as_ref().ok_or("no active object")?.node)),
            SceneTarget::Node(id) => self.object_tree.node(id).map(|node| Some(node.id)),
            SceneTarget::Name(name) => {
                let mut matches = self
                    .object_tree
                    .nodes()
                    .iter()
                    .filter(|node| node.name == name);
                let node = matches
                    .next()
                    .ok_or_else(|| format!("unknown scene name {name:?}; use scene list"))?;
                if matches.next().is_some() {
                    return Err(format!(
                        "ambiguous scene name {name:?}; use #ID from scene list"
                    ));
                }
                Ok(Some(node.id))
            }
        }
    }

    fn camera_target_atoms(
        &self,
        target: SceneTarget<'_>,
    ) -> Result<Vec<&crate::scene::AtomView>, String> {
        let scopes = if let SceneTarget::Name(name) = target {
            self.named_selection_masks(name)
        } else {
            None
        };
        let named = scopes.is_some();
        let nodes = if named {
            None
        } else {
            self.scene_target_node(target)?
                .map(|node| self.object_tree.targets(node))
                .transpose()?
        };
        Ok(self
            .visible_objects()
            .filter(|(file, _)| nodes.as_ref().is_none_or(|ids| ids.contains(&file.node)))
            .flat_map(|(file, view)| {
                let scope = scopes.as_ref().and_then(|scopes| {
                    scopes
                        .iter()
                        .find(|(id, _)| *id == file.node)
                        .map(|(_, mask)| mask)
                });
                view.molecule
                    .atoms
                    .iter()
                    .zip(&view.molecule.visible)
                    .zip(&view.molecule.selected)
                    .enumerate()
                    .filter(move |&(slot, ((atom, visible), selected))| {
                        atom.present
                            && *visible
                            && if named {
                                scope.is_some_and(|mask| mask[slot])
                            } else {
                                !matches!(target, SceneTarget::Selected) || *selected
                            }
                    })
                    .map(|(_, ((atom, _), _))| atom)
            })
            .collect())
    }

    pub(crate) fn center_target(&mut self, target: SceneTarget<'_>) -> Result<(), String> {
        let atoms = self.camera_target_atoms(target)?;
        let camera = fit_atoms(
            &self.cam,
            &atoms,
            self.viewport.aspect_ratio().unwrap_or(1.0),
            false,
        )
        .ok_or("camera target has no visible atom coordinates to center")?;
        self.cam.target = camera.target;
        self.cam.pan = [0.0; 2];
        self.dirty = true;
        Ok(())
    }

    pub(crate) fn frame_target(
        &mut self,
        target: SceneTarget<'_>,
        orient: bool,
    ) -> Result<(), String> {
        let atoms = self.camera_target_atoms(target)?;
        let camera = fit_atoms(
            &self.cam,
            &atoms,
            self.viewport.aspect_ratio().unwrap_or(1.0),
            orient,
        )
        .ok_or("camera target has no visible atom coordinates to fit")?;
        self.cam = camera;
        self.dirty = true;
        Ok(())
    }

    pub(crate) fn fit_scene(&mut self) {
        let Some(molecule) = &self.mol else { return };
        if self.other_objects.is_empty()
            && self
                .loaded
                .as_ref()
                .is_some_and(|file| self.object_tree.visible(file.node))
        {
            self.cam.fit(molecule.radius);
            return;
        }
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for (_, view) in self.visible_objects() {
            for atom in view.molecule.atoms.iter().filter(|atom| atom.present) {
                for axis in 0..3 {
                    lo[axis] = lo[axis].min(atom.pos[axis] - atom.radius);
                    hi[axis] = hi[axis].max(atom.pos[axis] + atom.radius);
                }
            }
        }
        if lo.iter().chain(&hi).all(|value| value.is_finite()) {
            let center = std::array::from_fn(|axis| lo[axis].midpoint(hi[axis]));
            let radius = (0..3)
                .map(|axis| (hi[axis] - center[axis]).powi(2))
                .sum::<f32>()
                .sqrt();
            self.cam.fit_at(center, radius);
        }
    }

    pub(crate) fn resolve_pick(&self, mut id: usize) -> Option<ObjectPick> {
        for (file, view) in self.visible_objects() {
            let count = view.pick_slots();
            if id >= count {
                id -= count;
                continue;
            }
            let residue = id.checked_sub(view.molecule.atoms.len());
            let slot = match residue {
                Some(index) => view.backbone?.anchors.get(index).copied().flatten()?,
                None => id,
            };
            let atom = view.molecule.atoms.get(slot).filter(|atom| atom.present)?;
            let (record, _) = file.active?;
            let topology = file.result.structures().get(record)?.topology();
            let stable_key = topology.atoms().get(slot)?.key();
            let (_, instance) = file.identity()?;
            let identity = self.document.scene_atom(instance, stable_key)?;
            let label = if residue.is_some() {
                let residue = topology.residue(atom.residue_key)?;
                let sequence = residue
                    .auth_sequence()
                    .or(residue.label_sequence())
                    .map_or("?", axmol_core::ResidueNumber::raw);
                format!(
                    "residue /{}/{}/{}{} ({})",
                    atom.chain_id,
                    residue.name(),
                    sequence,
                    residue.insertion_code().unwrap_or(""),
                    atom.name
                )
            } else {
                crate::raster::describe_atom(view.molecule, slot)
            };
            return Some(ObjectPick {
                node: file.node,
                identity,
                slot,
                label,
            });
        }
        None
    }

    pub(crate) fn resolve_bond_pick(
        &self,
        mut id: usize,
        pixel: [f32; 2],
        [width, height]: [f32; 2],
    ) -> Option<(usize, String)> {
        let center = self.mol.as_ref()?.center;
        let mut offset = 0;
        for (file, view) in self.visible_objects() {
            let count = view.pick_slots();
            if id >= count {
                id -= count;
                offset += count;
                continue;
            }
            let bond = view
                .molecule
                .bonds
                .get(id.checked_sub(view.first_bond_slot())?)?;
            let [left, right] =
                [bond.a, bond.b].map(|slot| crate::raster::describe_atom(view.molecule, slot));
            let distance = |slot: usize| {
                self.cam
                    .project(view.molecule.atoms[slot].pos, center, width, height)
                    .map_or(f32::INFINITY, |point| {
                        (point.x - pixel[0]).hypot(point.y - pixel[1])
                    })
            };
            let slot = if distance(bond.b) < distance(bond.a) {
                bond.b
            } else {
                bond.a
            };
            let (object, instance) = file.identity()?;
            let order = match bond.order {
                axmol_core::BondOrder::Unknown => "unknown order",
                axmol_core::BondOrder::Single => "single",
                axmol_core::BondOrder::Double => "double",
                axmol_core::BondOrder::Triple => "triple",
                axmol_core::BondOrder::Aromatic => "aromatic",
            };
            let source = match bond.source {
                axmol_core::BondSource::ExplicitFile => "file",
                axmol_core::BondSource::ComponentDictionary => "dictionary",
                axmol_core::BondSource::GeometryInferred => "distance inferred",
            };
            return Some((
                offset + slot,
                format!(
                    "bond ({order}, {source}): {left} — {right} [object {}, instance {}]",
                    object.get(),
                    instance.get()
                ),
            ));
        }
        None
    }

    pub(crate) fn nearest_object_atom(&self, pixel: [f32; 2], size: [f32; 2]) -> Option<usize> {
        let mut offset = 0;
        let mut best = None;
        for (_, view) in self.visible_objects() {
            if let Some((distance, slot)) = crate::raster::nearest_atom(
                view.molecule,
                &self.cam,
                pixel,
                size,
                best.map_or(12.0, |(distance, _)| distance),
            ) {
                best = Some((distance, offset + slot));
            }
            offset += view.pick_slots();
        }
        best.map(|(_, slot)| slot)
    }
}
