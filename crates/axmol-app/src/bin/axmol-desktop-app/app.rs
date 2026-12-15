use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
};

use axmol_app::{
    Document, render_data,
    representation::Backbone,
    scalar_color::ScalarField,
    scene::{Camera, Molecule, Representation, Style},
};
use axmol_io::{ImportResult, ImportedStructure, MdcrdBox, TrajectoryFormat};
use egui::ViewportCommand;

use crate::{
    AxmolApp, FrameChange, LoadedFile, Measure, appearance, capture, color_history,
    command::{Command, SceneTarget, Selection},
    console, graph_view, import_jobs, mdcrd_attachment_arguments,
    measurement::{self, Measurement},
    mouse_mode, movie, object_panel, object_tree, playback, saved_selection, selection,
    selection_ui, sequence_panel, trajectory_command_text, trajectory_format,
    view_edit::{self, History, ViewEdit},
    viewport,
};

impl AxmolApp {
    pub(crate) fn load_color_history(&mut self, capture_window: bool) {
        if !capture_window && let Some(path) = color_history::ColorHistory::user_path() {
            match color_history::ColorHistory::open(path) {
                Ok(history) => self.color_history = history,
                Err(error) => self.say(format!("Could not load color history: {error}")),
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn new(
        shot: Option<PathBuf>,
        commands: Vec<String>,
        batch_result: Option<mpsc::Sender<Result<(), String>>>,
        occluded_frames: Arc<AtomicUsize>,
    ) -> Self {
        let mut app = Self::new_empty(shot, commands, batch_result, occluded_frames);
        app.load_demo();
        app
    }

    pub(crate) fn new_empty(
        shot: Option<PathBuf>,
        commands: Vec<String>,
        batch_result: Option<mpsc::Sender<Result<(), String>>>,
        occluded_frames: Arc<AtomicUsize>,
    ) -> Self {
        AxmolApp {
            mol: None,
            loaded: None,
            document: Document::default(),
            other_objects: Vec::new(),
            object_tree: object_tree::ObjectTree::default(),
            object_panel: object_panel::ObjectPanel::default(),
            color_history: color_history::ColorHistory::default(),
            scene_history: object_panel::SceneHistory::default(),
            volume: None,
            style: {
                let mut style = Style::default();
                appearance::Lighting::Soft.apply(&mut style);
                style
            },
            backbone: None,
            cam: Camera::default(),
            offscreen: None,
            video_export: None,
            video_controls: movie::Controls::default(),
            image_controls: crate::view::image_export::Controls::default(),
            log: vec!["AXMol ready — type a command, press Enter (help for the list)".to_string()],
            console: console::Console::default(),
            input_path: String::new(),
            input_text: String::new(),
            input_name: String::new(),
            input_format: None,
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            native_menu: None,
            sidebar_panel: None,
            appearance_window: appearance::AppearanceWindow::default(),
            sequence_panel: sequence_panel::SequencePanel::default(),
            graph_view: graph_view::GraphView::default(),
            measure: Measure::default(),
            named_measurements: BTreeMap::new(),
            scene_measurements: BTreeMap::new(),
            measure_pick: None,
            measure_name: String::new(),
            measure_kind: measurement::Kind::default(),
            history: History::default(),
            edit_order: 0,
            pending_edit_actions: Vec::new(),
            playback: playback::Playback::default(),
            dssp_job: None,
            imports: import_jobs::ImportJobs::default(),
            smooth_job: None,
            property_job: None,
            startup_failure: None,
            viewport: viewport::Viewport::default(),
            viewport_drag: None,
            mouse_mode: mouse_mode::MouseMode::default(),
            viewport_press: None,
            atom_drag: None,
            label_drag: None,
            viewport_scrolling: false,
            pending_orientation: None,
            pending_pan: None,
            pending_zoom: None,
            pending_control: None,
            console_width: None,
            deadline: None,
            occluded_frames,
            shot,
            commands: commands.into(),
            viewport_exports: Vec::new(),
            scene_export: None,
            capture: None,
            batch_result,
            save_name: "axmol_view.png".to_string(),
            sel_store: selection::SelStore::default(),
            sele: selection_ui::SelectionView::default(),
            saved_selection: saved_selection::SelectionState::default(),
            selection_surfaces: Vec::new(),
            dirty: true,
            geometry_dirty: true,
        }
    }

    pub(crate) fn say(&mut self, text: impl Into<String>) {
        let line = text.into();
        // Mirrored to stderr so headless runs (--run/--screenshot) are verifiable.
        eprintln!("{line}");
        self.log.push(line);
        if self.log.len() > 400 {
            self.log.remove(0);
        }
    }

    pub(crate) fn load_result(&mut self, result: ImportResult, name: String) -> Result<(), String> {
        if result
            .structures()
            .first()
            .is_none_or(|structure| structure.frame_count() == 0)
        {
            return Err(format!("{name}: no structure with coordinates"));
        }
        for diagnostic in result.diagnostics() {
            self.say(format!(
                "{name}:{}: {}",
                diagnostic.location().line(),
                diagnostic.message()
            ));
        }
        let mut document = Document::default();
        let mut file = LoadedFile::register(&mut document, name, result)?;
        let mut tree = object_tree::ObjectTree::default();
        file.node = tree.add_source(&file.name)?;
        self.replace_object_tree(tree);
        self.playback.pause();
        self.document = document;
        self.other_objects.clear();
        self.style.surface_color = None;
        self.loaded = Some(file);
        self.activate_record(0, 0)?;
        self.sequence_panel.show_structure();
        self.graph_view.visible = false;
        Ok(())
    }

    pub(crate) fn active_structure(&self) -> Option<&ImportedStructure> {
        let file = self.loaded.as_ref()?;
        file.result.structures().get(file.active?.0)
    }

    pub(crate) fn active_frame(&self) -> Option<&axmol_core::CoordinateFrame> {
        let (object, _) = self.loaded.as_ref()?.identity()?;
        Some(self.document.object(object).ok()?.frame())
    }

    pub(crate) fn activate_record(&mut self, record: usize, frame: usize) -> Result<(), String> {
        self.activate_record_with_report(record, frame, true)
    }

    fn activate_record_with_report(
        &mut self,
        record: usize,
        frame: usize,
        announce: bool,
    ) -> Result<(), String> {
        self.playback.pause();
        if self.loaded.as_ref().and_then(|file| file.active) == Some((record, frame)) {
            return Ok(());
        }
        let file = self.loaded.as_ref().ok_or("load a molecule first")?;
        let structures = file.result.structures();
        let structure = structures
            .get(record)
            .ok_or_else(|| format!("record must be 1–{}", structures.len()))?;
        let data = structure
            .load_frame(frame)
            .map_err(|error| error.to_string())?;
        let change = if announce {
            FrameChange::Announce
        } else {
            FrameChange::Silent
        };
        self.apply_record_frame(record, frame, &data, change)
    }

    pub(crate) fn attach_trajectory(&mut self, path: &std::path::Path) -> Result<(), String> {
        let format = trajectory_format(path)
            .ok_or("expected an .xtc, .trr, .dcd, .nc or .mdcrd trajectory")?;
        self.record_command(&trajectory_command_text(path, format));
        self.attach_trajectory_as(path, format, MdcrdBox::Auto)
    }

    fn attach_trajectory_as(
        &mut self,
        path: &std::path::Path,
        format: TrajectoryFormat,
        box_mode: MdcrdBox,
    ) -> Result<(), String> {
        self.queue_import(
            import_jobs::Request::Trajectory(path.to_path_buf(), format, box_mode),
            import_jobs::Mode::Open,
        )
    }

    pub(crate) fn trajectory_console(&mut self, command: &str, argument: &str) {
        let (format, usage) = match command {
            "attach_trr" => (TrajectoryFormat::Trr, "<trajectory.trr>"),
            "attach_dcd" => (TrajectoryFormat::Dcd, "<trajectory.dcd>"),
            "attach_netcdf" => (TrajectoryFormat::AmberNetcdf, "<trajectory.nc>"),
            "attach_mdcrd" => (
                TrajectoryFormat::AmberAscii,
                "[--box none|lengths|lengths-angles] <trajectory.mdcrd>",
            ),
            _ => (TrajectoryFormat::Xtc, "<trajectory.xtc>"),
        };
        let (box_mode, argument) = if format == TrajectoryFormat::AmberAscii {
            match mdcrd_attachment_arguments(argument) {
                Ok(parsed) => parsed,
                Err(error) => {
                    self.say(error);
                    self.say(format!("usage: {command} {usage}"));
                    return;
                }
            }
        } else {
            (MdcrdBox::Auto, argument)
        };
        let path = argument
            .strip_prefix('"')
            .and_then(|path| path.strip_suffix('"'))
            .unwrap_or(argument);
        if path.is_empty() {
            self.say(format!("usage: {command} {usage}"));
        } else if let Err(error) =
            self.attach_trajectory_as(std::path::Path::new(path), format, box_mode)
        {
            self.say(format!("{format} attachment failed: {error}"));
        }
    }

    pub(crate) fn apply_record_frame(
        &mut self,
        record: usize,
        frame: usize,
        data: &Arc<axmol_core::CoordinateFrame>,
        change: FrameChange,
    ) -> Result<(), String> {
        let file = self.loaded.as_mut().ok_or("load a molecule first")?;
        let structures = file.result.structures();
        let structure = &structures[record];
        let frames = structure.frame_count();
        let (object, _) = file.identities[record].ok_or("record has no coordinate frame")?;
        let name = LoadedFile::molecule_name(structure, &file.name);
        let same_record = file.active.is_some_and(|(previous, _)| previous == record);
        let reuse = same_record
            && change != FrameChange::AttachTrajectory
            && self.mol.is_some()
            && Molecule::reuses_frame_bonds(structure);
        let replacement = (!reuse)
            .then(|| Molecule::from_record_frame(structure, frame, data, name))
            .transpose()
            .map_err(|error| error.to_string())?;
        self.document
            .set_object_frame(object, Arc::clone(data))
            .map_err(|error| error.to_string())?;
        self.measure_pick = None;
        if let Some(mut molecule) = replacement {
            if same_record && let Some(previous) = self.mol.take() {
                molecule.color = previous.color;
                molecule.explicit_color = previous.explicit_color;
                molecule.property_colors = previous.property_colors;
                molecule.stick_colors = previous.stick_colors;
                molecule.lighting = previous.lighting;
                molecule.surface_fields = previous.surface_fields;
                molecule.visible = previous.visible;
                molecule.selected = previous.selected;
                molecule.representation_masks = previous.representation_masks;
                molecule.cartoon_dash = previous.cartoon_dash;
            } else {
                if self.other_objects.is_empty() {
                    self.cam.fit(molecule.radius);
                }
                self.sel_store = selection::SelStore::default();
                self.measure = Measure::default();
                self.named_measurements.clear();
                self.history = History::default();
            }
            self.mol = Some(molecule);
        } else if let Some(molecule) = &mut self.mol {
            molecule.update_frame_positions(data);
        }
        let molecule = self.mol.as_mut().ok_or("missing viewport molecule")?;
        molecule.highlight_selection = self.sele.highlight;
        let message = (change != FrameChange::Silent).then(|| {
            format!(
                "loaded {name}: record {}/{}, frame {}/{frames} | {}",
                record + 1,
                structures.len(),
                frame + 1,
                molecule.selection_report(),
            )
        });
        file.active = Some((record, frame));
        self.backbone = None;
        if !same_record {
            let node = self.object_tree.node(file.node)?;
            let representations = node.representations.clone();
            if let Some(palette) = node.palette
                && let Some(molecule) = &mut self.mol
            {
                palette.apply(molecule);
            }
            self.set_initial_representation();
            self.apply_representation_overrides(representations);
        }
        self.invalidate_geometry();
        if let Some(message) = message {
            self.say(message);
        }
        Ok(())
    }

    pub(crate) fn handle_record_command(
        &mut self,
        command: &str,
        argument: Option<&str>,
    ) -> Result<(), String> {
        let (record, _) = self
            .loaded
            .as_ref()
            .and_then(|file| file.active)
            .ok_or("load a molecule first")?;
        let index = argument
            .and_then(|value| value.parse::<usize>().ok())
            .and_then(|value| value.checked_sub(1))
            .ok_or_else(|| format!("usage: {command} <number starting at 1>"))?;
        if command == "record" {
            self.activate_record(index, 0)
        } else {
            self.activate_record(record, index)
        }
    }

    pub(crate) fn record_controls(&mut self, ui: &mut egui::Ui) {
        let Some(file) = &self.loaded else { return };
        let Some((record, frame)) = file.active else {
            return;
        };
        let structures = file.result.structures();
        let structure = &structures[record];
        let mut record_number = record + 1;
        let mut frame_number = frame + 1;
        let record_control = (structures.len() > 1).then(|| {
            ui.add(
                egui::DragValue::new(&mut record_number)
                    .range(1..=structures.len())
                    .update_while_editing(false)
                    .prefix("Record ")
                    .suffix(format!(" / {}", structures.len())),
            )
        });
        let frame_control = (structure.frame_count() > 1).then(|| {
            ui.add(
                egui::DragValue::new(&mut frame_number)
                    .range(1..=structure.frame_count())
                    .update_while_editing(false)
                    .prefix("Frame ")
                    .suffix(format!(" / {}", structure.frame_count())),
            )
        });
        let time = self
            .active_frame()
            .and_then(axmol_core::CoordinateFrame::time_ps);
        if let Some(source) = structure.trajectory_source() {
            let label = match (source.steps().get(frame), time) {
                (Some(step), Some(time)) => Some(format!("Step {step} · {time:.3} ps")),
                (Some(step), None) => Some(format!("Step {step}")),
                (None, Some(time)) => Some(format!("{time:.3} ps")),
                (None, None) => None,
            };
            if let Some(label) = label {
                ui.label(label)
                    .on_hover_text(source.path().display().to_string());
            }
        } else if let Some(time) = time {
            ui.label(format!("{time:.3} ps"));
        }
        if let Some(metadata) = structure.record() {
            if metadata.dimension == Some(axmol_io::CoordinateDimension::Two) {
                ui.label("2D coordinates");
            }
            if !metadata.properties.is_empty() {
                ui.collapsing("Record properties", |ui| {
                    for (name, value) in &metadata.properties {
                        ui.label(name);
                        ui.label(value);
                    }
                });
            }
        }
        let edit = if record_number != record + 1 {
            record_control.map(|response| (response, "record", record_number))
        } else if frame_number != frame + 1 {
            frame_control.map(|response| (response, "frame", frame_number))
        } else {
            None
        };
        if let Some((response, verb, number)) = edit {
            let (record, frame) = if verb == "record" {
                (number - 1, 0)
            } else {
                (record, number - 1)
            };
            match self.activate_record_with_report(record, frame, false) {
                Ok(()) => self.log_control(&response, format!("{verb} {number}")),
                Err(error) => self.say(error),
            }
        }
    }

    /// `PyMOL`'s `sel` names the selection that is current *before* a new one
    /// replaces it, so define it (and `previous`) from the live mask before
    /// evaluating any expression.
    fn refresh_sel(&mut self) {
        let Some(mol) = self.mol.as_ref() else { return };
        selection_ui::remember_selection(mol, &mut self.sel_store);
    }

    pub(crate) fn select_expr(&mut self, expr: &str) -> Result<(), String> {
        if self.recall_saved_selection(expr) {
            return Ok(());
        }
        let mut masks = self.selection_scopes(expr, false)?;
        let file = self.loaded.as_ref().ok_or("load a molecule first")?;
        let mask = masks
            .remove(&file.node)
            .ok_or("missing active selection mask")?;
        self.refresh_sel();
        let mol = self.mol.as_mut().ok_or("load a molecule first")?;
        let n = mask.iter().filter(|b| **b).count();
        mol.set_selection(mask);
        self.say(format!("selected {n} atoms  ({})", expr.trim()));
        self.invalidate_geometry();
        Ok(())
    }

    pub(crate) fn display_command(
        &mut self,
        show: bool,
        as_mode: bool,
        args: &str,
    ) -> Result<(), String> {
        let (name, scope) = args.split_once(',').map_or((args, None), |(name, scope)| {
            (name.trim(), Some(scope.trim()))
        });
        let name = name.trim().to_ascii_lowercase();
        let name = match name.as_str() {
            "stick" => "sticks",
            "line" => "lines",
            name => name,
        };
        if let Some(kind) = Representation::ALL
            .into_iter()
            .find(|kind| kind.name() == name)
        {
            if scope.is_some_and(selection_ui::is_sele) {
                return if as_mode {
                    self.style_sele(object_panel::SelectionStyle::ShowAs(kind))
                } else {
                    self.execute(Command::Select(Selection::Display(kind, show)))
                };
            }
            let display = |target| {
                if as_mode {
                    object_panel::DisplayCommand::show_as(target, kind)
                } else {
                    object_panel::DisplayCommand::representation(target, kind, show)
                }
            };
            if let Some(scope) = scope.filter(|scope| !scope.is_empty()) {
                if SceneTarget::is_explicit_object(scope) || scope.eq_ignore_ascii_case("all") {
                    let target = SceneTarget::parse(scope)?;
                    return self.execute(Command::Display(display(target)));
                }
                let command = display(SceneTarget::Name(scope));
                if let Some(result) = command.execute_named(self) {
                    return result;
                }
                if !scope.contains(char::is_whitespace)
                    && self
                        .object_tree
                        .nodes()
                        .iter()
                        .any(|node| node.name == scope)
                {
                    return self.execute(Command::Display(command));
                }
            }
            let mask = if let Some(scope) = scope {
                if scope.is_empty() {
                    return Err(format!(
                        "specify a target after the comma for {}",
                        kind.name()
                    ));
                }
                let mut masks = self.selection_scopes(scope, false)?;
                let file = self.loaded.as_ref().ok_or("load a molecule first")?;
                let mut mask = masks
                    .remove(&file.node)
                    .ok_or("missing active selection mask")?;
                if !mask.iter().any(|&selected| selected) {
                    return Err(format!("selection matches no atoms: {scope}"));
                }
                if kind.is_backbone() {
                    let mol = self.mol.as_ref().ok_or("load a molecule first")?;
                    selection::expand_residues(mol, &mut mask);
                }
                Some(mask)
            } else {
                None
            };
            self.edit_view(if as_mode {
                ViewEdit::ShowAs {
                    kind,
                    scope: mask.as_deref(),
                }
            } else {
                ViewEdit::Representations {
                    kinds: std::slice::from_ref(&kind),
                    show,
                    scope: mask.as_deref(),
                }
            })?;
        } else if name == "everything" && !show && !as_mode && scope.is_none() {
            self.edit_view(ViewEdit::Representations {
                kinds: &Representation::ALL,
                show: false,
                scope: None,
            })?;
        } else if as_mode || scope.is_some() {
            return Err(format!("unknown representation: {name}"));
        } else if let Some(mol) = &mut self.mol {
            // Keep the legacy atom visibility commands for all and the current selection.
            if name.is_empty() || name == "all" {
                mol.visible.fill(show);
            } else {
                mol.set_visible_selected(show);
            }
            self.invalidate_geometry();
        }
        Ok(())
    }

    pub(crate) fn set_initial_representation(&mut self) {
        let Some(mol) = &mut self.mol else { return };
        mol.representation_masks = Default::default();
        for kind in Representation::ALL {
            self.style.set_representation(kind, false);
        }
        self.style.cartoon = self.viewport.gpu_enabled()
            && self.active_structure().is_some_and(|structure| {
                structure
                    .topology()
                    .residues()
                    .iter()
                    .any(|residue| selection::is_polymer_residue(residue.name()))
            });
        self.prepare_backbone();
        let cartoon = Self::has_cartoon(self.backbone.as_ref());
        if let Some(mol) = &mut self.mol {
            for kind in Representation::ALL {
                let (show, mask) = mol.default_representation(kind, cartoon);
                self.style.set_representation(kind, show);
                mol.representation_masks[kind as usize] = mask;
            }
        }
    }

    pub(crate) fn has_cartoon(backbone: Option<&Result<Backbone, String>>) -> bool {
        backbone.is_some_and(|backbone| {
            backbone.as_ref().is_ok_and(|backbone| {
                !backbone.bases.is_empty() || backbone.spans.iter().any(|span| !span.trace_only)
            })
        })
    }

    pub(crate) fn apply_representation_overrides(
        &mut self,
        representations: BTreeMap<Representation, bool>,
    ) {
        let Some(molecule) = &mut self.mol else {
            return;
        };
        for (kind, show) in representations {
            self.style.set_representation(kind, show);
            molecule.representation_masks[kind as usize] =
                if kind == Representation::Surface && show {
                    view_edit::default_surface_mask(molecule)
                } else {
                    None
                };
        }
        self.prepare_backbone();
    }

    pub(crate) fn prepare_backbone(&mut self) {
        if self.viewport.gpu_enabled() {
            self.prepare_gpu_backbones();
        }
    }

    pub(crate) fn prepare_gpu_backbones(&mut self) {
        if self.backbone.is_some() {
            return;
        }
        let (Some(mol), Some(structure), Some((_, frame)), Some(data)) = (
            self.mol.as_ref(),
            self.active_structure(),
            self.loaded.as_ref().and_then(|file| file.active),
            self.active_frame(),
        ) else {
            return;
        };
        if Representation::ALL
            .into_iter()
            .any(|kind| kind.is_backbone() && mol.has_representation(&self.style, kind))
        {
            let backbone = Backbone::build_styled_frame(
                structure,
                frame,
                data,
                mol,
                self.dssp_assignment(),
                self.style.representation_styles.cartoon,
            );
            if let Err(error) = &backbone {
                self.say(error);
            }
            self.backbone = Some(backbone);
        }
    }

    pub(crate) fn volume_command(&mut self, args: &str) {
        let Some(volume) = self.volume.as_mut() else {
            self.say("open an OpenDX map first");
            return;
        };
        let (action, value) = args
            .split_once(char::is_whitespace)
            .map_or((args, ""), |(action, value)| (action, value.trim()));
        match (action, value) {
            ("", "") => {
                let description = volume.description();
                self.say(description);
            }
            ("level", value) => {
                if let Some(level) = value.parse::<f32>().ok().filter(|level| level.is_finite()) {
                    volume.level = level;
                    let description = volume.description();
                    self.invalidate_geometry();
                    self.say(description);
                } else {
                    self.say("usage: volume level <finite number>");
                }
            }
            ("name", name) if !name.is_empty() => name.clone_into(&mut volume.name),
            ("unit", unit) if !unit.is_empty() => unit.clone_into(&mut volume.unit),
            ("fit", "") => self.fit_volume(),
            ("close", "") => {
                self.volume = None;
                self.fit_scene();
                self.invalidate_geometry();
            }
            _ => self.say("usage: volume [level <value>|name <text>|unit <text>|fit|close]"),
        }
    }

    pub(crate) fn fit_volume(&mut self) {
        if let Some(volume) = &self.volume {
            let (center, radius) = volume.bounds();
            self.cam.fit_at(center, radius);
            self.dirty = true;
        }
    }

    pub(crate) fn volume_controls(&mut self, ui: &mut egui::Ui) {
        let Some(volume) = self.volume.as_ref() else {
            return;
        };
        let mut level = volume.level;
        let controls = ui.collapsing("Volume", |ui| {
            ui.label(&volume.name);
            let [min, max] = volume.grid.range();
            ui.label(format!("{min} to {max} {}", volume.unit));
            let response = ui.add(
                egui::DragValue::new(&mut level)
                    .speed(((f64::from(max) - f64::from(min)) / 100.0).max(f64::MIN_POSITIVE))
                    .update_while_editing(false)
                    .prefix("Isovalue "),
            );
            let action = ui
                .horizontal(|ui| {
                    if ui.button("Fit").clicked() {
                        Some("volume fit")
                    } else if ui.button("Close").clicked() {
                        Some("volume close")
                    } else {
                        None
                    }
                })
                .inner;
            (response, action)
        });
        if let Some((response, action)) = controls.body_returned {
            if let Some(action) = action {
                self.run_command(action);
            } else if response.changed() && level.is_finite() {
                if let Some(volume) = &mut self.volume {
                    volume.level = level;
                }
                self.invalidate_geometry();
                self.log_control(&response, format!("volume level {level}"));
            }
        }
    }

    pub(crate) fn apply_scalar_color(
        &mut self,
        field: ScalarField,
        limits: Option<[f64; 2]>,
    ) -> Result<(), String> {
        let Some((file, (record, _), data)) = self.loaded.as_ref().and_then(|file| {
            let (object, _) = file.identity()?;
            Some((
                file,
                file.active?,
                self.document.object(object).ok()?.frame(),
            ))
        }) else {
            return Err("load a molecule first".into());
        };
        let id = file.node;
        let molecule = self.mol.as_mut().ok_or("load a molecule first")?;
        let colors = molecule.color.clone();
        let explicit = molecule.explicit_color.clone();
        let applied = field
            .apply_frame(molecule, &file.result.structures()[record], data, limits)
            .map_err(|error| format!("color {}: {error}", field.name()))?;
        let mut scoped = vec![false; molecule.atoms.len()];
        for slot in applied.slots {
            scoped[slot] = true;
        }
        self.record_scalar_color(id, record, &scoped, colors, explicit);
        self.say(format!(
            "colored {} atoms by {} ({} to {})",
            applied.count,
            field.label(),
            applied.min,
            applied.max,
        ));
        Ok(())
    }

    pub(crate) fn invalidate_geometry(&mut self) {
        self.dirty = true;
        self.geometry_dirty = true;
    }

    pub(crate) fn overlay(&self) -> Option<render_data::Overlay> {
        let mol = self.mol.as_ref()?;
        let (a, b) = (self.measure.a?, self.measure.b?);
        let d = self.measurement_value(Measurement::Distance([a, b])).ok()?;
        Some(render_data::Overlay {
            a: mol.atoms[a].pos,
            b: mol.atoms[b].pos,
            color: [0.95, 0.9, 0.25],
            width: 1.0,
            label: format!("{d:.2}"),
        })
    }

    pub(crate) fn run_script_commands(&mut self, ctx: &egui::Context) {
        while self.capture.is_none()
            && self.scene_export.is_none()
            && self.viewport_exports.is_empty()
            && self.video_export.is_none()
            && !self.playback.is_playing()
            && !self.dssp_pending()
            && !self.imports_pending()
        {
            if !self.graph_view.visible
                && self.viewport.aspect_ratio().is_none()
                && self.commands.front().is_some_and(|raw| {
                    let raw = raw.trim();
                    let line = raw.strip_prefix("> ").unwrap_or(raw).trim();
                    let (name, args) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
                    matches!(
                        Command::parse(&name.to_ascii_lowercase(), args.trim()),
                        Some(Ok(
                            Command::Frame(..) | Command::Scene(object_panel::SceneCommand::Fit)
                        ))
                    )
                })
            {
                // Let the viewport lay out the loaded scene before computing its fit.
                ctx.request_repaint();
                break;
            }
            let Some(command) = self.commands.pop_front() else {
                break;
            };
            let batch_open = self.batch_result.is_some();
            self.run_command(&command);
            if batch_open && self.batch_result.is_none() {
                ctx.send_viewport_cmd(ViewportCommand::Close);
                self.shot = None;
                break;
            }
            self.update_dssp();
            if self.playback.is_playing() {
                ctx.request_repaint();
            }
        }
    }

    pub(crate) fn start_capture_deadline(&mut self) {
        self.deadline.get_or_insert_with(|| {
            capture::Deadline::new(self.occluded_frames.load(Ordering::Relaxed))
        });
    }

    pub(crate) fn finish_capture(
        &mut self,
        ctx: &egui::Context,
        result: Result<(), String>,
        final_window: bool,
    ) {
        if let Err(error) = &result {
            self.say(format!("PNG export failed: {error}"));
        }
        if (final_window || result.is_err())
            && let Some(sender) = self.batch_result.take()
        {
            let _ = sender.send(result);
            ctx.send_viewport_cmd(ViewportCommand::Close);
            self.commands.clear();
            self.viewport_exports.clear();
            self.shot = None;
        }
        self.deadline = None;
    }
}
