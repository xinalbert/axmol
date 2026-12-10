//! Adapts the shared script commands to the desktop's live document and view state.

use std::path::Path;

use axmol_app::{
    ObjectKey,
    commands::{self, Color, Command, CommandError, Invocation, Outcome},
};

use crate::{AxmolApp, LoadedFile, Molecule, Style, view_edit::History};

const SAVE_USAGE: &str = "save [PATH] | save PATH.png --width N --height N";

impl AxmolApp {
    pub(super) fn save_help(&mut self) {
        for line in [
            SAVE_USAGE,
            "The extension selects PDB/ENT, CIF/mmCIF, MOL2, MOL, SDF, PNG or an AXMol session (.axmol).",
            "Structure files are standard text; only an explicit .gz suffix compresses them.",
            "AXMol sessions use the compressed session container. Use export_structure for selection or frame options.",
            "PATH defaults to axmol_view.png. Quote a path containing spaces when using options.",
            "PNG without dimensions exports the scene at the viewport's displayed pixel size.",
            "PNG only: supply both --width and --height in pixels to render the 3D scene with wgpu.",
            "PNG exports have a transparent background.",
            "Example: save \"publication figure.png\" --width 2400 --height 1600",
        ] {
            self.say(line);
        }
    }

    pub(super) fn save_console(&mut self, arguments: &str) -> Result<(), String> {
        let path = arguments
            .strip_prefix('"')
            .and_then(|path| path.strip_suffix('"'))
            .unwrap_or(arguments);
        let has_options = arguments
            .split_whitespace()
            .any(|word| word.starts_with("--"))
            && !matches!(commands::parse_line(arguments)?.as_slice(), [_] if arguments.starts_with('"'));
        if arguments.is_empty()
            || Path::new(path)
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("png"))
            || has_options
        {
            return self.png_console(arguments);
        }
        if path.is_empty() {
            return Err(format!("usage: {SAVE_USAGE}"));
        }
        if crate::session::is_session_path(Path::new(path)) {
            return self.session_command(crate::session::SessionCommand::Save(Path::new(path)));
        }
        let message = self.export_structure(arguments)?;
        self.say(message);
        Ok(())
    }

    pub(super) fn png_console(&mut self, arguments: &str) -> Result<(), String> {
        if arguments
            .split_whitespace()
            .any(|word| word.starts_with("--"))
        {
            let words = commands::parse_line(&format!("export png {arguments}"))?;
            let args = &words[2..];
            if !matches!(args, [_] if arguments.starts_with('"'))
                && args.iter().any(|word| word.starts_with("--"))
            {
                let invocation = Invocation::parse(&words, "")
                    .map_err(|error| error.replace("usage: export png", "usage: save"))?;
                if self.graph_view.visible {
                    return Err("PNG size options require the 3D viewport; use graph hide or save PATH to capture the 2D graph".into());
                }
                let Invocation::Command(command) = invocation else {
                    return Err(format!("usage: {SAVE_USAGE}"));
                };
                let Command::ExportPng { path, .. } = command else {
                    return Err(format!("usage: {SAVE_USAGE}"));
                };
                validate_png_path(path)?;
                return self.run_ax_command(command);
            }
        }
        let path = arguments
            .strip_prefix('"')
            .and_then(|path| path.strip_suffix('"'))
            .unwrap_or(arguments);
        if arguments.is_empty() {
            self.save_viewport_png("axmol_view.png");
        } else if path.is_empty() {
            return Err(format!("usage: {SAVE_USAGE}"));
        } else {
            validate_png_path(Path::new(path))?;
            self.save_viewport_png(path);
        }
        Ok(())
    }

    pub(super) fn ax_command(&mut self, line: &str) -> Result<(), String> {
        let words = commands::parse_line(line)?;
        match Invocation::parse(&words, "ax ")? {
            Invocation::Command(command) => self.run_ax_command(command),
            Invocation::Help(help) => {
                for line in help.lines() {
                    self.say(line);
                }
                Ok(())
            }
            Invocation::Run(path) => {
                commands::run_script(path, |command| self.run_ax_command(command))
                    .map_err(|error| error.to_string())
            }
        }
    }

    fn run_ax_command(&mut self, command: Command<'_>) -> Result<(), String> {
        let outcome = self.execute_ax(command)?;
        for line in outcome.to_string().lines() {
            self.say(line);
        }
        Ok(())
    }

    pub(super) fn execute_ax(&mut self, command: Command<'_>) -> Result<Outcome, String> {
        if let Some(outcome) = commands::execute_document(&mut self.document, command)
            .map_err(|error| error.to_string())?
        {
            return Ok(outcome);
        }
        match command {
            Command::Load {
                path,
                name,
                replace,
            } => self.ax_load(path, name, replace).map(Outcome::Loaded),
            Command::DeleteObject { object_name } => {
                let key = self.ax_edit_object(object_name)?;
                let file = self
                    .displayed_objects()
                    .find(|(file, _)| file.contains_object(key))
                    .map(|(file, _)| file)
                    .ok_or("object has no desktop source")?;
                if file.identities.iter().flatten().count() != 1 {
                    return Err(format!(
                        "use scene delete {} to delete this source and its records",
                        file.node
                    ));
                }
                self.delete_source(file.node).map(Outcome::DeletedObject)
            }
            Command::Edit { object_name, edit } => self.ax_edit(object_name, edit),
            Command::Frame {
                object_name,
                number,
            } => self.ax_frame(object_name, number),
            Command::Display {
                representation,
                selection,
                show,
            } => self.ax_display(representation, selection, show),
            Command::Color { color, selection } => {
                let scopes = commands::selection_slots(&self.document, selection)
                    .map_err(|error| error.to_string())?;
                let atoms = self.edit_ax_view(&scopes, |topology, molecule, _, _, slots| {
                    let palette = color.for_topology(topology);
                    for &slot in slots {
                        molecule.color[slot] = palette[slot];
                        molecule.explicit_color[slot] = true;
                    }
                })?;
                Ok(Outcome::Colored(atoms))
            }
            Command::Fit { selection } => {
                let points = commands::selection_fit_points(&self.document, selection)
                    .map_err(|error| error.to_string())?;
                self.cam = crate::scene::fit_points(
                    &self.cam,
                    points.iter().copied(),
                    self.viewport.aspect_ratio().unwrap_or(1.0),
                )
                .ok_or("selection exceeds the camera coordinate range")?;
                self.dirty = true;
                Ok(Outcome::Fitted(points.len()))
            }
            Command::Projection { mode } => {
                self.cam.projection = mode;
                self.dirty = true;
                Ok(Outcome::Projection(mode))
            }
            Command::ExportPng {
                path,
                width,
                height,
            } => self
                .ax_png(path, [width, height])
                .map(Outcome::Png)
                .map_err(|message| {
                    CommandError::Png {
                        path: path.to_owned(),
                        message,
                    }
                    .to_string()
                }),
            Command::Select { .. } | Command::Count { .. } | Command::Distance { .. } => {
                unreachable!("handled by execute_document")
            }
        }
    }

    fn ax_display(
        &mut self,
        representation: commands::ScriptRepresentation,
        selection: Option<&str>,
        show: bool,
    ) -> Result<Outcome, String> {
        let scopes = commands::representation_slots(&self.document, representation, selection)
            .map_err(|error| error.to_string())?;
        let kind = representation.render_kind();
        let order = self.edit_order.saturating_add(1);
        let mut changed = false;
        let atoms = self.edit_ax_view(&scopes, |_, molecule, style, history, slots| {
            changed |=
                history.edit_scoped_representation(molecule, style, (kind, show), slots, order);
        })?;
        if changed {
            self.record_edit_order();
        }
        Ok(Outcome::Displayed {
            representation,
            show,
            atoms,
        })
    }

    fn ax_png(&mut self, path: &Path, size: [u32; 2]) -> Result<commands::PngReport, String> {
        use crate::{
            gpu::offscreen::{Image, Offscreen, validate_size},
            render_data::Geometry,
        };

        validate_size(size)?;
        self.prepare_gpu_backbones();
        for object in &mut self.other_objects {
            if self.object_tree.visible(object.file.node) {
                object.prepare_backbone(&self.document);
            }
        }
        let camera = self.export_camera(size);
        let mut renderer = match self.offscreen.take() {
            Some(renderer) => renderer,
            None => Offscreen::new()?,
        };
        let visible = self
            .visible_objects()
            .map(|(_, view)| view)
            .collect::<Vec<_>>();
        let center = self
            .mol
            .as_ref()
            .map_or([0.0; 3], |molecule| molecule.center);
        let volume = self
            .volume
            .as_ref()
            .map(|volume| (&*volume.grid, volume.level));
        let surface_layers = self.visible_selection_surfaces();
        let result = renderer.write_png(
            path,
            Image {
                geometry: Geometry(visible.into_iter()),
                surface_layers: &surface_layers,
                camera: &camera,
                style: &self.style,
                size,
                center,
                volume,
            },
        );
        self.offscreen = Some(renderer);
        result.map(|backend| commands::PngReport {
            path: path.to_owned(),
            width: size[0],
            height: size[1],
            backend,
        })
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "export sizes are validated before use"
    )]
    pub(super) fn export_camera(&self, size: [u32; 2]) -> crate::Camera {
        let mut camera = self.cam.clone();
        let aspect = size[0] as f32 / size[1] as f32;
        let source_aspect = self.viewport.aspect_ratio().unwrap_or(1.0);
        camera.zoom *= source_aspect.min(1.0) / aspect.min(1.0);
        if let Some(height) = self.viewport.pixel_height() {
            let scale = size[1] as f32 / height * self.cam.zoom / camera.zoom;
            camera.pan = camera.pan.map(|offset| offset * scale);
        }
        camera
    }

    fn ax_load(
        &mut self,
        path: &Path,
        name: Option<&str>,
        replace: bool,
    ) -> Result<commands::LoadReport, String> {
        let prepared = commands::prepare_load(&self.document, path, name, replace)
            .map_err(|error| error.to_string())?;
        let mut document = self.document.clone();
        let object = prepared
            .register(&mut document, path)
            .map_err(|error| error.to_string())?;
        let instance = document
            .identity_instance(object)
            .ok_or("missing object identity")?;
        let report = prepared.report(object);
        let structure = &prepared.result.structures()[0];
        let current = document.object(object).map_err(|error| error.to_string())?;
        let mut molecule = Molecule::from_frame(structure, Some(current.frame()), &prepared.name);
        molecule.highlight_selection = self.sele.highlight;
        molecule.color = Color::Element.for_topology(current.topology());

        let mut tree = self.object_tree.clone();
        let active_replaced = self.loaded.as_ref().is_some_and(|file| {
            prepared
                .previous
                .is_some_and(|key| file.contains_object(key))
        });
        let other_replaced = prepared.previous.and_then(|key| {
            self.other_objects
                .iter()
                .position(|entry| entry.file.contains_object(key))
        });
        let replaced = if active_replaced {
            self.loaded.as_ref()
        } else {
            other_replaced.map(|index| &self.other_objects[index].file)
        };
        let node = if let Some(file) = replaced {
            if file.identities.iter().flatten().count() > 1 {
                return Err("replacement requires a source with one coordinate-bearing record; load the replacement under a new name".into());
            }
            file.node
        } else {
            tree.add_source(&prepared.name)?
        };
        let file = LoadedFile {
            node,
            name: prepared.name,
            active: None,
            identities: vec![Some((object, instance))],
            session: None,
            dssp: crate::dssp_job::State::new(&prepared.result),
            result: prepared.result,
        };

        self.object_tree = tree;
        if active_replaced {
            // Keep the global appearance, but reset the workspace for the replaced object.
            self.loaded = None;
            self.mol = None;
            self.backbone = None;
            self.measure = crate::Measure::default();
            self.sel_store = crate::selection::SelStore::default();
            self.clear_measurement_workspace();
        }
        if let Some(index) = other_replaced {
            self.other_objects.remove(index);
        }
        if replace && prepared.previous.is_some() {
            self.viewport.forget_surface(node);
            self.saved_selection.forget_source(node);
            self.scene_history = crate::object_panel::SceneHistory::default();
        }
        self.install_appended(document, file, molecule);
        self.sequence_panel.show_structure();
        Ok(report)
    }

    fn ax_edit_object(&self, name: &str) -> Result<ObjectKey, String> {
        let mut matches = self.displayed_objects().filter_map(|(file, _)| {
            let (object, _) = file.identity()?;
            let node = self.object_tree.node(file.node).ok()?;
            (node.name == name).then_some(object)
        });
        if let Some(key) = matches.next() {
            if matches.next().is_some() {
                return Err(format!(
                    "ambiguous scene name {name:?}; use the shared object name from objects"
                ));
            }
            return Ok(key);
        }
        commands::edit_object(&self.document, name).map_err(|error| error.to_string())
    }

    pub(super) fn edit_selection_document(
        &self,
        file: &crate::LoadedFile,
        instance: axmol_app::InstanceKey,
        molecule: &Molecule,
    ) -> Result<axmol_app::Document, String> {
        let selections = if self
            .loaded
            .as_ref()
            .is_some_and(|active| active.node == file.node)
        {
            &self.sel_store
        } else {
            &self
                .other_objects
                .iter()
                .find(|entry| entry.file.node == file.node)
                .ok_or("object has no desktop workspace")?
                .selections
        };
        let mut selection_document = self.document.clone();
        let names = selections
            .named
            .iter()
            .map(|(name, mask)| (name.as_str(), mask.as_slice()));
        for (name, mask) in names.chain([("sele", molecule.selected.as_slice())]) {
            if name == "sele" || !selection_document.has_named_selection(name) {
                let selection = selection_document
                    .selection_at_slots(
                        instance,
                        mask.iter()
                            .enumerate()
                            .filter_map(|(slot, &selected)| selected.then_some(slot)),
                    )
                    .map_err(|error| error.to_string())?;
                selection_document
                    .define_named_snapshot(name, selection)
                    .map_err(|error| error.to_string())?;
            }
        }
        for (name, atoms) in &self.saved_selection.saved {
            let mask = crate::saved_selection::saved_mask(file, molecule.atoms.len(), atoms);
            let selection = selection_document
                .selection_at_slots(
                    instance,
                    mask.into_iter()
                        .enumerate()
                        .filter_map(|(slot, selected)| selected.then_some(slot)),
                )
                .map_err(|error| error.to_string())?;
            selection_document
                .define_named_snapshot(name, selection)
                .map_err(|error| error.to_string())?;
        }
        Ok(selection_document)
    }

    fn ax_edit(
        &mut self,
        name: &str,
        edit: commands::StructureEdit<'_>,
    ) -> Result<Outcome, String> {
        let key = self.ax_edit_object(name)?;
        let (file, view) = self
            .displayed_objects()
            .find(|(file, _)| file.identity().is_some_and(|(object, _)| object == key))
            .ok_or("display the object's record before editing it")?;
        let (record, frame) = file.active.ok_or("no active record")?;
        let node = file.node;
        let old = &file.result.structures()[record];
        let (_, instance) = file.identity().ok_or("no active object")?;
        let selection_document = self.edit_selection_document(file, instance, view.molecule)?;
        let edited = commands::prepare_edit(&selection_document, key, old, frame, edit)
            .map_err(|error| error.to_string())?;
        let data = edited
            .structure
            .load_frame(frame)
            .map_err(|error| error.to_string())?;
        let mut molecule =
            Molecule::from_record_frame(&edited.structure, frame, &data, &view.molecule.name)
                .map_err(|error| error.to_string())?;
        molecule.highlight_selection = self.sele.highlight;
        if let Some(palette) = self.object_tree.node(node)?.palette {
            palette.apply(&mut molecule);
        }
        let previous = view.molecule;
        for (slot, old_slot) in edited.previous_slots.iter().copied().enumerate() {
            if let Some(old_slot) = old_slot {
                if previous.explicit_color[old_slot] {
                    molecule.color[slot] = previous.color[old_slot];
                    molecule.explicit_color[slot] = true;
                }
                molecule.copy_atom_overrides(slot, previous, old_slot);
                molecule.visible[slot] = previous.visible[old_slot];
                molecule.selected[slot] = previous.selected[old_slot];
            }
        }
        for kind in crate::Representation::ALL {
            molecule.representation_masks[kind as usize] = previous.representation_masks
                [kind as usize]
                .as_ref()
                .map(|mask| {
                    edited
                        .previous_slots
                        .iter()
                        .map(|slot| {
                            slot.map_or_else(|| view.style.representation(kind), |old| mask[old])
                        })
                        .collect()
                });
        }
        molecule.remap_cartoon_dash(previous, &edited.previous_slots);
        let outcome = Outcome::Edited {
            atoms: molecule.atoms.len(),
            residues: edited.structure.topology().residues().len(),
        };
        let mut document = self.document.clone();
        document
            .install_edited_record(key, &edited, data)
            .map_err(|error| error.to_string())?;
        self.focus_object(Some(&key.get().to_string()))?;
        self.playback.pause();
        self.document = document;
        let file = self.loaded.as_mut().expect("focused source");
        self.saved_selection.remap_record(
            node,
            record,
            file.result.structures()[record].topology(),
            edited.structure.topology(),
            &edited.previous_slots,
        );
        file.result
            .replace_record(record, edited.structure)
            .expect("active record");
        file.dssp.refresh(&file.result);
        self.mol = Some(molecule);
        self.backbone = None;
        self.measure = crate::Measure::default();
        for mask in self.sel_store.named.values_mut() {
            *mask = edited
                .previous_slots
                .iter()
                .map(|slot| slot.is_some_and(|i| mask[i]))
                .collect();
        }
        self.scene_measurements.retain(|_, measurement| {
            measurement
                .slots()
                .iter()
                .all(|point| point.source != node || point.record != record)
        });
        self.clear_measurement_workspace();
        self.scene_history = crate::object_panel::SceneHistory::default();
        self.viewport.forget_surface(node);
        self.sele.needs_redraw = true;
        self.invalidate_geometry();
        Ok(outcome)
    }

    fn ax_frame(&mut self, name: &str, number: usize) -> Result<Outcome, String> {
        let key = commands::object_key(&self.document, name).ok_or_else(|| {
            CommandError::UnknownObjectName {
                name: name.to_owned(),
            }
            .to_string()
        })?;
        let file = self
            .loaded
            .iter()
            .chain(self.other_objects.iter().map(|entry| &entry.file))
            .find(|file| file.contains_object(key))
            .ok_or("object has no desktop source")?;
        let record = file
            .identities
            .iter()
            .position(|identity| identity.is_some_and(|(object, _)| object == key))
            .ok_or("object has no desktop record")?;
        let (index, frame) = commands::read_frame(&file.result.structures()[record], name, number)
            .map_err(|error| error.to_string())?;
        let (active, _) = file.identity().ok_or("source has no active record")?;
        self.focus_object(Some(&active.get().to_string()))?;
        self.playback.pause();
        self.apply_record_frame(record, index, &frame, crate::FrameChange::Silent)?;
        Ok(Outcome::Frame(number))
    }

    fn edit_ax_view(
        &mut self,
        scopes: &std::collections::BTreeMap<ObjectKey, Vec<usize>>,
        mut edit: impl FnMut(&axmol_core::Topology, &mut Molecule, &mut Style, &mut History, &[usize]),
    ) -> Result<usize, String> {
        let active = self
            .loaded
            .as_ref()
            .and_then(LoadedFile::identity)
            .zip(self.mol.as_mut())
            .map(|((object, _), molecule)| (object, molecule, &mut self.style, &mut self.history));
        let others = self.other_objects.iter_mut().filter_map(|entry| {
            let (object, _) = entry.file.identity()?;
            Some((
                object,
                &mut entry.molecule,
                &mut entry.style,
                &mut entry.history,
            ))
        });
        let mut applied = 0;
        for (object, molecule, style, history) in active.into_iter().chain(others) {
            if let Some(slots) = scopes.get(&object) {
                let topology = self
                    .document
                    .object(object)
                    .map_err(|error| error.to_string())?
                    .topology();
                edit(topology, molecule, style, history, slots);
                applied += slots.len();
            }
        }
        if applied > 0 {
            self.invalidate_geometry();
        }
        Ok(applied)
    }
}

fn validate_png_path(path: &Path) -> Result<(), String> {
    if path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("png"))
    {
        Ok(())
    } else {
        Err("PNG output requires a .png path; use save PATH for structures or sessions. Size options apply only to PNG".into())
    }
}

impl LoadedFile {
    fn contains_object(&self, key: ObjectKey) -> bool {
        self.identities
            .iter()
            .flatten()
            .any(|&(object, _)| object == key)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, atomic::AtomicUsize};

    use super::*;
    use crate::Representation;
    use axmol_app::DistanceMode;
    use std::path::PathBuf;

    #[test]
    fn save_writes_standard_structure_text_and_compresses_only_explicit_gzip_paths() {
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, Arc::default());
        let directory = tempfile::tempdir().unwrap();
        for suffix in ["pdb", "ent", "cif", "mmcif", "mol2", "mol", "sdf", "PDB"] {
            let (format, source) = match suffix {
                "mol2" => (
                    axmol_io::ImportFormat::Mol2,
                    include_str!("../../axmol-io/tests/fixtures/ligands/basic.mol2"),
                ),
                "mol" | "sdf" => (
                    axmol_io::ImportFormat::Sdf,
                    include_str!("../../axmol-io/tests/fixtures/ligands/records.sdf"),
                ),
                _ => (
                    axmol_io::ImportFormat::Pdb,
                    concat!(
                        "HETATM    1  C1  LIG A   1       1.250   2.500   3.750  1.00  0.00           C\n",
                        "HETATM    2  O1  LIG A   1       2.500   2.500   3.750  1.00  0.00           O\nEND\n",
                    ),
                ),
            };
            app.load_text(source, format, "probe");
            let original = app.active_structure().unwrap();
            let positions: Vec<_> = original
                .topology()
                .atoms()
                .iter()
                .map(|atom| {
                    original.frames()[0]
                        .position(original.topology().atom_index(atom.key()).unwrap())
                        .unwrap()
                })
                .collect();
            for gzip in [false, true] {
                let path = directory.path().join(format!(
                    "probe --notes.{suffix}{}",
                    if gzip { ".gz" } else { "" }
                ));
                app.run_command(&format!("save \"{}\"", path.display()));
                let bytes = std::fs::read(&path)
                    .unwrap_or_else(|error| panic!("{}: {error}; {:?}", path.display(), app.log));
                assert_eq!(bytes.starts_with(&[0x1f, 0x8b]), gzip);
                if !gzip {
                    assert!(std::str::from_utf8(&bytes).is_ok());
                    assert!(!bytes.starts_with(b"AXMOL"));
                    assert!(!bytes.starts_with(b"\x89PNG"));
                }
                let imported = axmol_io::import_file(&path).unwrap();
                let structure = &imported.structures()[0];
                assert_eq!(structure.topology().atoms().len(), positions.len());
                let restored: Vec<_> = structure
                    .topology()
                    .atoms()
                    .iter()
                    .map(|atom| {
                        structure.frames()[0]
                            .position(structure.topology().atom_index(atom.key()).unwrap())
                            .unwrap()
                    })
                    .collect();
                assert_eq!(restored, positions);
                assert!(
                    app.log
                        .last()
                        .unwrap()
                        .contains(&format!("exported {} atoms", positions.len()))
                );
            }
        }
        assert!(app.viewport_exports.is_empty());
    }

    #[test]
    fn save_axmol_writes_a_compressed_session_that_reopens() {
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, Arc::default());
        app.load_text(
            "1\nprobe\nC 1 2 3\n",
            axmol_io::ImportFormat::Xyz,
            "probe.xyz",
        );
        app.run_command("select probe, all");
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("work session.axmol");
        app.run_command(&format!("save \"{}\"", path.display()));
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.starts_with(b"AXMOL\0\r\n\x01\0\x01\0"));
        assert_eq!(&bytes[20..22], &[0x1f, 0x8b]);
        assert!(app.viewport_exports.is_empty());
        app.run_command("remove");
        app.run_command(&format!("open_session \"{}\"", path.display()));
        app.wait_for_imports();
        assert_eq!(app.saved_selection.saved["probe"].len(), 1);
        assert_eq!(app.mol.as_ref().unwrap().atoms.len(), 1);
    }

    #[test]
    fn save_rejects_mismatched_png_paths_and_preserves_existing_files() {
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, Arc::default());
        app.load_text(
            "1\nprobe\nC 1 2 3\n",
            axmol_io::ImportFormat::Xyz,
            "probe.xyz",
        );
        let directory = tempfile::tempdir().unwrap();
        for (name, command) in [
            ("existing.pdb", "png PATH"),
            ("existing.cif", "save PATH --width 100 --height 100"),
            ("existing.axmol", "png PATH --width 100 --height 100"),
            ("existing.xyz", "save PATH"),
        ] {
            let path = directory.path().join(name);
            std::fs::write(&path, "original").unwrap();
            let command = command.replace("PATH", &format!("\"{}\"", path.display()));
            app.run_command(&command);
            assert_eq!(std::fs::read_to_string(path).unwrap(), "original");
            assert!(app.viewport_exports.is_empty());
            assert!(!app.log.last().unwrap().starts_with('>'));
        }
        let path = directory.path().join("dialog.pdb");
        app.save_png_from_ui(&path);
        assert!(!path.exists());
        assert!(app.viewport_exports.is_empty());
    }

    #[test]
    fn viewport_save_preserves_paths_and_validates_size_options() {
        let mut app = AxmolApp::new(None, Vec::new(), None, Arc::default());
        app.run_command("save");
        app.run_command("save view with spaces.png");
        app.run_command("png \"view --notes.png\"");
        assert_eq!(
            app.viewport_exports,
            ["axmol_view.png", "view with spaces.png", "view --notes.png"].map(PathBuf::from)
        );
        for (command, message) in [
            ("save invalid.png --width 100", "missing --height"),
            ("save invalid.png --height 100", "missing --width"),
            (
                "save invalid.png --width 100 --width 200 --height 100",
                "duplicate option --width",
            ),
            ("save invalid.png --width 0 --height 100", "positive"),
            ("save invalid.png --units inches", "unknown option --units"),
        ] {
            app.run_command(command);
            let last = app.log.last().unwrap();
            assert!(last.contains(message), "{last}");
            assert_eq!(app.viewport_exports.len(), 3);
        }
        app.run_command("save --help");
        assert!(
            app.log
                .last()
                .unwrap()
                .contains("--width 2400 --height 1600")
        );
        assert_eq!(app.viewport_exports.len(), 3);
    }

    #[test]
    fn desktop_help_documents_command_arguments_and_examples() {
        let mut app = AxmolApp::new(None, Vec::new(), None, Arc::default());
        for (command, expected) in [
            ("help open", "open|load PATH"),
            ("help select", "select NAME, EXPR"),
            ("HELP SELECT", "select NAME, EXPR"),
            ("select --help", "select NAME, EXPR"),
            ("help scene group", "Ligand and waters"),
            ("help scene label", "scene label 1 style offset 20 -12"),
            ("scene label --help", "scene label 1 style offset 20 -12"),
            ("help SCENE GROUP", "Ligand and waters"),
            (
                "help measure distance",
                "measure NAME distance|angle|dihedral",
            ),
            ("scene --help", "scene group NAME"),
            ("show --help", "REPRESENTATION [, TARGET|EXPR]"),
            ("help show", "show surface, #2"),
            ("help hide", "hide hydrogens, #2"),
            ("help color", "color 0.2 0.7 0.9, sele"),
            ("help open_topology", "open_topology"),
            ("help projection", "perspective|orthographic"),
            ("help", "See help mouse for 3D dragging."),
            ("help mouse", "In Editing, hold Ctrl + Shift"),
            ("help surface_mode", "surface_mode vdw|sas|ses|gaussian"),
            ("help save", "--width 2400 --height 1600"),
            ("scene group --help", "create a named group"),
            ("dist --help", "measure NAME distance|angle|dihedral"),
            ("appearance --help", "background [COLOR|#RGB|#RRGGBB"),
            ("help appearance", "appearance show|selection|hide"),
            ("help set", "set NAME [, VALUE [, TARGET [, STATE]]]"),
            ("help set surface_color", "set surface_color, white, ligand"),
            ("get line_width --help", "Default 1.49"),
            ("help unset bg_rgb", "Viewport scope"),
            ("open_inchi --help", "open_inchi InChI [TITLE]"),
            ("sequence --help", "sequence show|hide"),
            ("jobs --help", "jobs cancel"),
            ("dssp --help", "dssp [auto|on|file|list]"),
            ("orient --help", "principal axes"),
            ("ax --help", "ax help [COMMAND]"),
        ] {
            app.log.clear();
            app.run_command(command);
            assert!(
                app.log.iter().any(|line| line.contains(expected)),
                "{command} did not show {expected:?}"
            );
        }
    }

    #[test]
    fn shared_commands_edit_the_live_view_and_preserve_prior_script_results() {
        let mut app = AxmolApp::new(None, Vec::new(), None, Arc::new(AtomicUsize::new(0)));
        app.run_command("remove");
        let dir = tempfile::tempdir().unwrap();
        std::fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../axmol-io/tests/fixtures/rcsb/1crn.pdb"),
            dir.path().join("晶体 sample.pdb"),
        )
        .unwrap();
        let script = dir.path().join("scene.axm");
        std::fs::write(
            &script,
            r#"load "晶体 sample.pdb" --name crambin
select trace --expr "object crambin and chain A and ca"
load "晶体 sample.pdb" --name second
show spheres --selection trace
color cyan --selection trace
frame 2 --object crambin
hide spheres --selection trace
"#,
        )
        .unwrap();
        app.run_command(&format!("ax run \"{}\"", script.display()));
        assert!(
            app.log
                .last()
                .unwrap()
                .contains("scene.axm:6: frame 2 is out of range")
        );
        assert_eq!(app.document.objects().len(), 2);
        let count = app
            .execute_ax(Command::Count {
                selection: Some("trace"),
            })
            .unwrap();
        assert!(matches!(count, Outcome::Count(46)));
        assert_eq!(app.loaded.as_ref().unwrap().name, "second");
        let original = &app.other_objects[0];
        assert_eq!(original.file.name, "crambin");
        let atoms = commands::SelectionQuery("trace")
            .evaluate(&app.document, DistanceMode::Cartesian)
            .unwrap();
        let topology = app.document.objects()[0].topology();
        for atom in atoms.atom_refs(&app.document).unwrap() {
            let slot = topology.atom_index(atom.atom()).unwrap().get();
            assert!(original.molecule.representation_at(
                &original.style,
                Representation::Spheres,
                slot
            ));
            assert_eq!(
                original.molecule.color[slot].map(f32::to_bits),
                commands::named_color("cyan").unwrap().map(f32::to_bits)
            );
        }
        app.run_command("ax help measure distance");
        assert!(
            app.log
                .iter()
                .any(|line| line.contains("Example: ax measure distance"))
        );
        app.run_command(&format!(
            "ax load \"{}\" --name crambin --replace",
            dir.path().join("晶体 sample.pdb").display()
        ));
        assert_eq!(app.document.objects().len(), 2);
        assert_eq!(app.object_tree.nodes().len(), 2);
        assert!(
            app.execute_ax(Command::Count {
                selection: Some("trace")
            })
            .is_err()
        );
    }
}
