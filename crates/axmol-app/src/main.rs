//! `AXMol` desktop app with an egui shell and a wgpu molecular viewport.
//! Molecule data comes from axmol-core and axmol-io, and selection grammar
//! comes from the axmol-app library. The CPU rasterizer is available as a fallback.
//! Viewport PNGs include the measurement labels from the composed desktop frame.
//!
//! Modes:
//! * `axmol-desktop-app`                       → interactive desktop window.
//! * `axmol-desktop-app --screenshot out.png`  → open inactive, load the demo,
//!   render, capture the framebuffer to a PNG, then exit.
//! * `axmol-desktop-app --open file.pdb`       → start with a given file.
//!
//! Screenshot mode preserves keyboard focus by default. Pass
//! `--capture-foreground` to activate the window for capture.

#![cfg_attr(not(target_os = "windows"), forbid(unsafe_code))]
#![deny(rust_2018_idioms)]

mod alignment;
mod appearance;
mod atom_move;
mod capture;
mod color_history;
mod color_input;
mod command;
mod command_console;
mod console;
mod deletion;
mod desktop_scene;
mod dssp_job;
mod edit_history;
mod edit_menu;
mod export_structure;
mod graph_view;
mod import_jobs;
mod labels;
mod measurement;
mod mouse_mode;
mod movie;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod native_menu;
mod object_panel;
mod object_tree;
mod playback;
mod saved_selection;
mod selection;
mod selection_ui;
mod selftest;
mod sequence_panel;
mod session;
mod settings;
mod sheet;
mod trajectory_smooth;
mod view_edit;
mod viewport;
mod volume;

use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
};

use egui::{Color32, ViewportCommand};

use axmol_app::{gpu, jobs, raster, render_data, representation, scalar_color, scene, surface};

use axmol_app::{Document, InstanceKey, ObjectKey, commands::named_color, elements};
use axmol_io::{
    ImportFormat, ImportResult, ImportedStructure, MdcrdBox, PartialChargeSource, TrajectoryFormat,
};

use crate::{
    command::{Color, Command, SceneTarget, Selection},
    measurement::Measurement,
    mouse_mode::DragAction,
    representation::Backbone,
    scalar_color::ScalarField,
    scene::{
        AromaticStyle, BackboneRadialSegments, BackboneSampling, BondAppearance, BondDisplay,
        BondValence, Camera, CartoonArrows, CartoonStyle, HelixMode, HelixProfile, LineValenceMode,
        Molecule, ProjectionMode, PuttyStyle, Representation, RepresentationMaterial,
        RepresentationStyles, Style, WaterDotStyle,
    },
    surface::{GAUSSIAN_ISO_RANGE, GAUSSIAN_SCALE_RANGE, SurfaceDrawMode, SurfaceKind},
    view_edit::{History, ViewEdit},
    volume::Volume,
};

const DEMO_PDB: &str = include_str!("../assets/1tii.pdb");
const CAMERA_PRESETS: &[(&str, f32, f32)] = &[
    ("front", 0.0, 0.0),
    ("rear", std::f32::consts::PI, 0.0),
    ("right", std::f32::consts::FRAC_PI_2, 0.0),
    ("left", -std::f32::consts::FRAC_PI_2, 0.0),
    ("top", 0.0, std::f32::consts::FRAC_PI_2),
    ("bottom", 0.0, -std::f32::consts::FRAC_PI_2),
];
const CAMERA_HELP: [&str; 4] = [
    "zoom [TARGET] | scene fit  fit the visible atoms and keep the camera orientation",
    "orient [TARGET]  fit the visible atoms and align their principal axes",
    "zoom N  replay a zoom scale; TARGET defaults to all",
    "TARGET accepts all, active, sele, a named selection, an object or group name, or #ID",
];

#[derive(Default)]
struct Measure {
    a: Option<usize>,
    b: Option<usize>,
}

struct ViewportDrag {
    button: egui::PointerButton,
    action: DragAction,
    previous: Option<egui::Pos2>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FrameChange {
    Silent,
    Announce,
    AttachTrajectory,
}

struct LoadedFile {
    node: object_tree::NodeId,
    name: String,
    result: ImportResult,
    active: Option<(usize, usize)>,
    identities: Vec<Option<(ObjectKey, InstanceKey)>>,
    session: Option<session::SessionState>,
    dssp: dssp_job::State,
}

impl LoadedFile {
    fn molecule_name<'a>(structure: &'a ImportedStructure, fallback: &'a str) -> &'a str {
        structure
            .record()
            .filter(|metadata| !metadata.name.is_empty())
            .map_or(fallback, |metadata| &metadata.name)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SidebarPanel {
    Scene,
    Representation,
    Measurements,
    Load,
}

impl SidebarPanel {
    const ALL: [Self; 4] = [
        Self::Scene,
        Self::Representation,
        Self::Measurements,
        Self::Load,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::Scene => "Scene",
            Self::Representation => "Representation",
            Self::Measurements => "Measurements",
            Self::Load => "Load",
        }
    }
}

struct PendingControl {
    id: egui::Id,
    command: String,
    patch: Option<object_panel::ScenePatch>,
}

struct AxmolApp {
    mol: Option<Molecule>,
    loaded: Option<LoadedFile>,
    document: Document,
    other_objects: Vec<desktop_scene::ObjectWorkspace>,
    object_tree: object_tree::ObjectTree,
    object_panel: object_panel::ObjectPanel,
    color_history: color_history::ColorHistory,
    scene_history: object_panel::SceneHistory,
    volume: Option<Volume>,
    style: Style,
    backbone: Option<Result<Backbone, String>>,
    cam: Camera,
    offscreen: Option<gpu::offscreen::Offscreen>,
    video_export: Option<movie::Export>,
    video_controls: movie::Controls,
    log: Vec<String>,
    console: console::Console,
    input_path: String,
    input_text: String,
    input_name: String,
    input_format: Option<ImportFormat>,
    measure: Measure,
    named_measurements: BTreeMap<String, Measurement>,
    scene_measurements: BTreeMap<String, measurement::SceneMeasurement>,
    measure_pick: Option<measurement::PickDraft>,
    measure_name: String,
    measure_kind: measurement::Kind,
    history: History,
    edit_order: u64,
    pending_edit_actions: Vec<edit_menu::EditRequest>,
    playback: playback::Playback,
    dssp_job: Option<dssp_job::ReferenceJob>,
    imports: import_jobs::ImportJobs,
    smooth_job: Option<trajectory_smooth::SmoothJob>,
    property_job: Option<object_panel::properties::Pending>,
    startup_failure: Option<mpsc::Sender<String>>,
    viewport: viewport::Viewport,
    viewport_drag: Option<ViewportDrag>,
    mouse_mode: mouse_mode::MouseMode,
    viewport_press: Option<(egui::PointerButton, DragAction)>,
    atom_drag: Option<atom_move::AtomDrag>,
    viewport_scrolling: bool,
    pending_orientation: Option<[[f32; 3]; 3]>,
    pending_pan: Option<[f32; 2]>,
    pending_zoom: Option<f32>,
    pending_control: Option<PendingControl>,
    console_width: Option<f32>,
    shot: Option<PathBuf>,
    commands: VecDeque<String>,
    viewport_exports: Vec<PathBuf>,
    scene_export: Option<capture::SceneExport>,
    capture: Option<capture::Capture>,
    deadline: Option<capture::Deadline>,
    occluded_frames: Arc<AtomicUsize>,
    batch_result: Option<mpsc::Sender<Result<(), String>>>,
    save_name: String,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    native_menu: Option<native_menu::NativeMenu>,
    sidebar_panel: Option<SidebarPanel>,
    appearance_window: appearance::AppearanceWindow,
    /// Selections the user saved by name (`select sel1, ...`).
    sel_store: selection::SelStore,
    sele: selection_ui::SelectionView,
    saved_selection: saved_selection::SelectionState,
    selection_surfaces: Vec<render_data::SurfaceLayer>,
    sequence_panel: sequence_panel::SequencePanel,
    graph_view: graph_view::GraphView,
    dirty: bool,
    geometry_dirty: bool,
}

impl AxmolApp {
    fn load_color_history(&mut self, capture_window: bool) {
        if !capture_window && let Some(path) = color_history::ColorHistory::user_path() {
            match color_history::ColorHistory::open(path) {
                Ok(history) => self.color_history = history,
                Err(error) => self.say(format!("Could not load color history: {error}")),
            }
        }
    }

    #[cfg(test)]
    fn new(
        shot: Option<PathBuf>,
        commands: Vec<String>,
        batch_result: Option<mpsc::Sender<Result<(), String>>>,
        occluded_frames: Arc<AtomicUsize>,
    ) -> Self {
        let mut app = Self::new_empty(shot, commands, batch_result, occluded_frames);
        app.load_demo();
        app
    }

    fn new_empty(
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

    fn say(&mut self, text: impl Into<String>) {
        let line = text.into();
        // Mirrored to stderr so headless runs (--run/--screenshot) are verifiable.
        eprintln!("{line}");
        self.log.push(line);
        if self.log.len() > 400 {
            self.log.remove(0);
        }
    }

    fn load_result(&mut self, result: ImportResult, name: String) -> Result<(), String> {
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

    fn active_structure(&self) -> Option<&ImportedStructure> {
        let file = self.loaded.as_ref()?;
        file.result.structures().get(file.active?.0)
    }

    fn active_frame(&self) -> Option<&axmol_core::CoordinateFrame> {
        let (object, _) = self.loaded.as_ref()?.identity()?;
        Some(self.document.object(object).ok()?.frame())
    }

    fn activate_record(&mut self, record: usize, frame: usize) -> Result<(), String> {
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

    fn attach_trajectory(&mut self, path: &std::path::Path) -> Result<(), String> {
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

    fn trajectory_console(&mut self, command: &str, argument: &str) {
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

    fn apply_record_frame(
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
            for (kind, show) in representations {
                self.style.set_representation(kind, show);
                if let Some(molecule) = &mut self.mol {
                    molecule.representation_masks[kind as usize] =
                        if kind == Representation::Surface && show {
                            view_edit::default_surface_mask(molecule)
                        } else {
                            None
                        };
                }
            }
            self.prepare_backbone();
        }
        self.invalidate_geometry();
        if let Some(message) = message {
            self.say(message);
        }
        Ok(())
    }

    fn handle_record_command(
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

    fn record_controls(&mut self, ui: &mut egui::Ui) {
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

    fn select_expr(&mut self, expr: &str) -> Result<(), String> {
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

    fn display_command(&mut self, show: bool, as_mode: bool, args: &str) -> Result<(), String> {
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

    fn set_initial_representation(&mut self) {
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

    fn has_cartoon(backbone: Option<&Result<Backbone, String>>) -> bool {
        backbone.is_some_and(|backbone| {
            backbone.as_ref().is_ok_and(|backbone| {
                !backbone.bases.is_empty() || backbone.spans.iter().any(|span| !span.trace_only)
            })
        })
    }

    fn prepare_backbone(&mut self) {
        if self.viewport.gpu_enabled() {
            self.prepare_gpu_backbones();
        }
    }

    fn prepare_gpu_backbones(&mut self) {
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

    #[expect(
        clippy::too_many_lines,
        reason = "the console dispatcher keeps command aliases and argument handling together"
    )]
    fn run_command(&mut self, raw: &str) {
        let raw = raw.trim();
        let line = raw.strip_prefix("> ").unwrap_or(raw).trim();
        if line.is_empty() {
            return;
        }
        self.record_command(line);
        let mut it = line.split_whitespace();
        let Some(cmd) = it.next() else { return };
        let args: Vec<&str> = it.collect();
        let normalized_command = cmd.to_ascii_lowercase();
        if normalized_command == "help" && !args.is_empty() {
            self.show_named_desktop_help(&args);
            return;
        }
        if let Some((&("--help" | "-h"), topic)) = args.split_last() {
            match (normalized_command.as_str(), topic) {
                ("scene", [topic, ..]) => {
                    self.show_scene_help(Some(topic));
                    return;
                }
                ("set" | "get" | "unset", [topic]) => {
                    self.setting_help(&normalized_command, Some(topic));
                    return;
                }
                ("label", [topic]) => {
                    self.label_help(Some(topic));
                    return;
                }
                (_, []) if self.run_desktop_help(&normalized_command) => return,
                _ => {}
            }
        }
        if normalized_command == "ax" {
            if let Err(error) = self.ax_command(line[cmd.len()..].trim()) {
                self.say(error);
            }
            return;
        }
        if let Some(command) = Command::parse(&normalized_command, line[cmd.len()..].trim()) {
            match command {
                Ok(command) => self.submit_quiet(command),
                Err(error) => self.say(error),
            }
            return;
        }
        match normalized_command.as_str() {
            "show" | "hide" | "as" => {
                let as_mode = normalized_command == "as";
                if let Err(error) = self.display_command(
                    normalized_command == "show",
                    as_mode,
                    line[cmd.len()..].trim(),
                )
                {
                    self.say(error);
                }
            }
            "surface_mode" => {
                let Some(mode) = args.first().copied() else {
                    self.say("usage: surface_mode vdw|sas|ses|gaussian");
                    return;
                };
                let Some(kind) = SurfaceKind::ALL
                    .into_iter()
                    .find(|kind| mode.eq_ignore_ascii_case(kind.name()))
                else {
                    self.say("usage: surface_mode vdw|sas|ses|gaussian");
                    return;
                };
                self.set_surface_kind(kind);
                self.say(format!("surface mode: {}", self.style.surface_kind.name()));
            }
            "surface_display" => {
                let Some(mode) = args.first().copied() else {
                    self.say("usage: surface_display solid|wireframe|dots");
                    return;
                };
                let mode = match mode.to_ascii_lowercase().as_str() {
                    "solid" => SurfaceDrawMode::Solid,
                    "wireframe" => SurfaceDrawMode::Wireframe,
                    "dots" => SurfaceDrawMode::Dots,
                    _ => {
                        self.say("usage: surface_display solid|wireframe|dots");
                        return;
                    }
                };
                if mode == SurfaceDrawMode::Dots && !self.style.surface_kind.supports_dots() {
                    self.say(format!(
                        "{} supports solid and wireframe surface display",
                        self.style.surface_kind.name()
                    ));
                    return;
                }
                self.style.surface_draw_mode = mode;
                self.invalidate_geometry();
                self.say(format!("surface display: {}", mode.name()));
            }
            "angle" | "dihedral" | "measure" => {
                if let Err(error) = self.measurement_command(cmd, &args) {
                    self.say(error);
                }
            }
            "dist" | "distance" if args.iter().any(|reference| reference.contains(':')) => {
                if let Err(error) = self.measurement_command("distance", &args) {
                    self.say(error);
                }
            }
            "dist" | "distance" => {
                let (Some(a), Some(b)) = (
                    args.first().and_then(|v| v.parse::<usize>().ok()),
                    args.get(1).and_then(|v| v.parse::<usize>().ok()),
                ) else {
                    self.say("usage: dist <atomIndexA> <atomIndexB>");
                    return;
                };
                let Some(mol) = self.mol.as_ref() else {
                    self.say("load a molecule first");
                    return;
                };
                match self.measurement_value(Measurement::Distance([a, b])) {
                    Ok(d) => {
                        self.say(format!(
                            "dist {}..{} = {d:.2} A  ({} {} → {} {})",
                            a,
                            b,
                            mol.atoms[a].symbol,
                            mol.atoms[a].name,
                            mol.atoms[b].symbol,
                            mol.atoms[b].name
                        ));
                        self.measure.a = Some(a);
                        self.measure.b = Some(b);
                        self.dirty = true;
                    }
                    Err(error) => self.say(error),
                }
            }
            "atoms" => {
                // List atoms matching the current selection (or the first few).
                let Some(mol) = self.mol.as_ref() else {
                    self.say("load a molecule first");
                    return;
                };
                let n = mol.atoms.len();
                let structure = self.active_structure();
                let any_sel = mol.selected.iter().any(|s| *s);
                let mut shown = 0usize;
                let mut buf = String::new();
                for (i, a) in mol.atoms.iter().enumerate() {
                    if any_sel && !mol.selected[i] {
                        continue;
                    }
                    let _ = std::fmt::write(
                        &mut buf,
                        format_args!(
                            "#{i} {} {} res{r} ch{c} {:>6.2} u",
                            a.symbol,
                            a.name,
                            // from _ElementTable @0x414310, the same 0x18-byte
                            // record the radii come from; evidence
                            // ev_dbfd479fed555e15b3baf5f5c9b0d4d4272716c86c7789cd96fd053d8584f546
                            elements::atomic_mass(a.z),
                            r = a.residue,
                            c = a.chain
                        ),
                    );
                    if let Some(structure) = structure
                        && let Some(record) = structure.record()
                    {
                        use std::fmt::Write as _;
                        let atom = &structure.topology().atoms()[i];
                        let annotation = &record.atoms[i];
                        if let Some(id) = &atom.source_ids().file_atom_id {
                            let _ = write!(buf, " id={id}");
                        }
                        if let Some(formal) = atom.formal_charge() {
                            let _ = write!(buf, " formal_charge={formal:+}");
                        }
                        if let Some(partial) = annotation.partial_charge {
                            let _ = write!(buf, " partial_charge={partial:+}");
                        }
                        if let Some(source) = annotation.partial_charge_source {
                            let format = match source {
                                PartialChargeSource::Pdbqt => ImportFormat::Pdbqt,
                                PartialChargeSource::Pqr => ImportFormat::Pqr,
                                PartialChargeSource::Tpr => ImportFormat::Tpr,
                                PartialChargeSource::Maestro => ImportFormat::Maestro,
                                PartialChargeSource::AmberTopology => ImportFormat::AmberTopology,
                                PartialChargeSource::CharmmTopology => ImportFormat::CharmmTopology,
                            };
                            let _ = write!(buf, " charge_source={format}");
                        }
                        if let Some(radius) = annotation.radius_angstrom {
                            let _ = write!(buf, " radius={radius} Å");
                        }
                        if let Some(source_type) = &annotation.source_type {
                            let _ = write!(buf, " type={source_type}");
                        }
                    }
                    buf.push_str("   ");
                    shown += 1;
                    if shown >= 24 {
                        break;
                    }
                }
                if shown == 0 {
                    self.say(format!("{n} atoms, none selected (select first)"));
                } else {
                    self.say(format!("{n} atoms; first {shown}: {buf}"));
                }
            }
            "centre" | "center" | "view" => {
                // `centre` recentres; `view` with a direction also resets the
                // orbit angles, like the camera buttons in the Display panel.
                let dir = args.first().copied().unwrap_or("").to_ascii_lowercase();
                if dir.is_empty() {
                    self.cam.pan = [0.0, 0.0];
                } else if let Some(&(_, y, p)) = CAMERA_PRESETS.iter().find(|(k, _, _)| *k == dir) {
                    self.cam.set_angles(y, p);
                    self.cam.pan = [0.0, 0.0];
                    self.fit_scene();
                } else {
                    self.say("usage: view front|rear|left|right|top|bottom");
                    return;
                }
                self.dirty = true;
                let [yaw, pitch] = self.cam.angles().map(f32::to_degrees);
                self.say(format!("camera: yaw {yaw:.0}° pitch {pitch:.0}°"));
            }
            "log" => {
                for line in self.log.clone() {
                    eprintln!("{line}");
                }
                self.say(format!(
                    "{} log lines shown above (also in the Log panel)",
                    self.log.len()
                ));
            }
            "reset" => {
                self.cam = Camera::default();
                self.fit_scene();
                self.dirty = true;
            }
            "projection" => match args.as_slice() {
                [] => self.say(format!("projection: {}", self.cam.projection.name())),
                [mode] if mode.eq_ignore_ascii_case("perspective") => {
                    self.submit_quiet(Command::Projection(ProjectionMode::Perspective));
                }
                [mode] if mode.eq_ignore_ascii_case("orthographic") => {
                    self.submit_quiet(Command::Projection(ProjectionMode::Orthographic));
                }
                _ => self.say("usage: projection [perspective|orthographic]"),
            },
            "import_text" => {
                if let Err(error) = self.import_console_text(line[cmd.len()..].trim()) {
                    self.say(error);
                }
            }
            "console" => match args.as_slice() {
                ["width", value] => match value.parse::<f32>() {
                    Ok(width) if width.is_finite() && width > 0.0 => {
                        self.console_width = Some(width);
                    }
                    _ => self.say("usage: console width <positive number>"),
                },
                _ => self.say("usage: console width <positive number>"),
            },
            "objects" => self.list_objects(),
            "object" => {
                if let Err(error) = self.focus_object(args.first().copied()) {
                    self.say(error);
                }
            }
            "save_session" | "open_session" => {
                let path = line[cmd.len()..].trim();
                let saving = cmd.eq_ignore_ascii_case("save_session");
                let (link_xtc, path) = if saving {
                    match path.strip_prefix("--external-xtc") {
                        Some(rest) if rest.is_empty() || rest.starts_with(char::is_whitespace) => {
                            (true, rest.trim())
                        }
                        _ => (false, path),
                    }
                } else {
                    (false, path)
                };
                let path = path
                    .strip_prefix('"')
                    .and_then(|value| value.strip_suffix('"'))
                    .unwrap_or(path);
                if path.is_empty() {
                    let option = if saving { " [--external-xtc]" } else { "" };
                    self.say(format!("usage: {cmd}{option} <path.axmol>"));
                } else {
                    let path = std::path::Path::new(path);
                    let command = match (saving, link_xtc) {
                        (true, true) => session::SessionCommand::SaveLinked(path),
                        (true, false) => session::SessionCommand::Save(path),
                        (false, _) => session::SessionCommand::Open(path),
                    };
                    if let Err(error) = self.session_command(command) {
                        self.say(format!("session command failed: {error}"));
                    }
                }
            }
            "volume" => self.volume_command(line[cmd.len()..].trim()),
            "attach_xtc" | "attach_trr" | "attach_dcd" | "attach_netcdf" | "attach_mdcrd" => {
                self.trajectory_console(&normalized_command, line[cmd.len()..].trim());
            }
            "record" | "frame" => {
                if let Err(error) =
                    self.handle_record_command(&cmd.to_ascii_lowercase(), args.first().copied())
                {
                    self.say(error);
                }
            }
            "play" | "pause" => {
                if let Err(error) = self.playback_console(cmd.eq_ignore_ascii_case("play"), &args) {
                    self.say(error);
                }
            }
            "export_video" => {
                let arguments = line[cmd.len()..].trim();
                if arguments.is_empty() {
                    self.open_video_controls();
                } else if arguments == "cancel" {
                    if let Some(video) = &self.video_export {
                        video.cancel();
                    }
                } else if let Err(error) = self.export_video(arguments) {
                    self.say(format!("video export failed: {error}"));
                    if let Some(sender) = self.batch_result.take() {
                        let _ = sender.send(Err(error));
                        self.commands.clear();
                    }
                }
            }
            "movie" => {
                if let Err(error) = self.movie_command(line[cmd.len()..].trim()) {
                    self.say(error);
                }
            }
            "properties" => {
                if let Some(record) = self.active_structure().and_then(ImportedStructure::record)
                    && !record.properties.is_empty()
                {
                    let fields = record
                        .properties
                        .iter()
                        .map(|(name, value)| format!("{name}: {value}"))
                        .collect::<Vec<_>>()
                        .join("\n");
                    self.say(fields);
                } else {
                    self.say("no data fields on the current record");
                }
            }
            "save" | "png" => {
                let arguments = line[cmd.len()..].trim();
                let result = if cmd.eq_ignore_ascii_case("png") {
                    self.png_console(arguments)
                } else {
                    self.save_console(arguments)
                };
                if let Err(error) = result {
                    self.say(error);
                }
            }
            "export_structure" => {
                let message = self
                    .export_structure(line[cmd.len()..].trim())
                    .unwrap_or_else(|error| format!("structure export failed: {error}"));
                self.say(message);
            }
            "clear" => self.log.clear(),
            "values" => {
                // Prints what mechanics.json says next to what this compiled
                // program uses. The sheet is read by the app itself (sheet.rs),
                // not only by `--selftest`, so the numbers in the deliverable
                // are demonstrably consumed while the program runs.
                for line in crate::sheet::report() {
                    self.say(line);
                }
            }
            "selftest" => {
                // The same measurement `--selftest` prints, reached through the
                // normal command path: every row of the sheet is compared
                // against this program's own behaviour and the tally is logged.
                let checks = selftest::run();
                let failed = checks
                    .iter()
                    .filter(|c| c.status == selftest::Status::Fail)
                    .count();
                self.say(format!(
                    "selftest: {} of {} checks pass, {} fail",
                    checks.len() - failed,
                    checks.len(),
                    failed
                ));
                for c in checks.iter().filter(|c| c.status == selftest::Status::Fail) {
                    self.say(format!("  FAIL [{}] {}: {}", c.group, c.name, c.detail));
                }
            }
            "help" if args.is_empty() => {
                for h in [
                    "help COMMAND or COMMAND --help   show parameters and examples",
                    "mouse [viewing|editing]   report or set the viewport mouse mode",
                    "Try help label, help label style, help show, or help hide",
                    "select <expr>    e.g. select c. A & i. 10-20 & n. CA",
                    "                 resn GLY+ALA | e. C+N | ca",
                    "                 within 4 of sel / chain A around 5 / byres name CA",
                    "select NAME, EXPR   save a scene selection (help select)",
                    "unselect|invert  selection / help select for mouse selection and sele",
                    "dist A B | angle A B C | dihedral A B C D",
                    "measure          help measure for named, mouse, and cross-object measurements",
                    "undo | redo      reverse or reapply view edits. Use scene undo or scene redo for scene edits.",
                    "show|hide X      sticks / spheres / lines / cartoon / ribbon / putty / surface / water_dots",
                    "show X, expr     display on a selection (e.g. chain A or ligand)",
                    "hide everything  disable the display representations",
                    "label residues   label the active object. Use help label for targets and styles.",
                    "projection [perspective|orthographic]  camera projection",
                    "orientation RX RY RZ UX UY UZ BX BY BZ  camera axes",
                    "turn x|y|z, ANGLE  rotate the view in degrees",
                    "align MOBILE, TARGET   fit two protein selections. See help align.",
                    "pan X Y          absolute viewport offset in pixels (right and down positive)",
                    "move X Y Z       translate the selection in Å. See help mouse for 3D dragging.",
                    CAMERA_HELP[0],
                    CAMERA_HELP[1],
                    CAMERA_HELP[2],
                    "console width N | sequence height N | scene panel width N",
                    "panel scene|representation|measurements|load|hide",
                    "import_text FORMAT [\"name\",\"contents\"]  e.g. mae, cml or pqr",
                    "dssp [auto|on|file|list]  choose the secondary structure source or list DSSP results",
                    "color MODE       element / chain / red / blue ...",
                    "color by element|chain",
                    "color r g b      numbers 0..1, applied to selection",
                    "color FIELD [min max]  b_factor / occupancy / partial_charge",
                    "volume            show the active map and range",
                    "volume level N    set the map isovalue",
                    "volume name TEXT / volume unit TEXT / volume fit / volume close",
                    "attach_xtc PATH   bind an XTC to the current GRO/PDB by source atom order",
                    "attach_trr PATH   bind a TRR to the current GRO/PDB by source atom order",
                    "attach_dcd PATH   bind a DCD to the current GRO/PDB by source atom order",
                    "attach_netcdf PATH   bind an AMBER .nc to the current GRO/PDB by source atom order",
                    "attach_mdcrd [--box none|lengths|lengths-angles] PATH",
                    "play [FPS] | pause [FRAME]   target wall-clock FPS; 0 uses movie_delay, negative is full speed",
                    movie::HELP,
                    "smooth [selection, passes, window]   average coordinate states; help smooth for parameters",
                    appearance::WINDOW_HELP,
                    sequence_panel::HELP,
                    graph_view::SMILES_HELP,
                    graph_view::INCHI_HELP,
                    graph_view::HELP,
                    "lighting [soft|classic|flat]  change viewport lighting",
                    "background [COLOR|#RRGGBB|R G B]  change viewport background",
                    "Tab in the command box completes common commands and arguments",
                    "set NAME [, VALUE [, TARGET]]   use help set NAME for scope and examples",
                    "get NAME [, TARGET]   query a setting / unset NAME [, TARGET]   restore its default",
                    "surface_mode     vdw / sas / ses / gaussian (SAS and SES probe radius 1.4 Å)",
                    "surface separate [, OBJECT_OR_GROUP [, ...]]   show separate object surfaces (help surface)",
                    "surface_display  solid / wireframe / dots",
                    "open FILE        load a structure, FASTA, SMILES, InChI, .axmol session or OpenDX map (.dx)",
                    command::GROMACS_HELP,
                    command::MD_TOPOLOGY_HELP,
                    "append FILE      add a structure, FASTA sequence or 2D molecular graph",
                    "jobs [cancel]    inspect or cancel pending imports and surface preparation",
                    "scene list       list groups and objects; help scene shows all scene commands",
                    "objects          list displayed objects and their instance IDs",
                    "object N         make the displayed object with ID N active",
                    "                 .gz is supported for structure files",
                    "save_session [--external-xtc] FILE.axmol / open_session FILE.axmol",
                    "record N        choose a molecular record; frame N chooses a model",
                    "properties      show SDF data fields; atoms lists source atom fields",
                    "save [FILE]   write structure text, PNG or an AXMol session by extension (help save)",
                    export_structure::EXPORT_STRUCTURE_USAGE,
                    export_structure::EXPORT_RECORDS_USAGE,
                    "view DIR|centre  front/rear/left/right/top/bottom; centre recentres",
                    "reset zoom N     camera;   log   print the log;   clear   help",
                    "ax help [COMMAND]   shared script commands;   ax run FILE.axm",
                    "values           mechanics.json rows vs this build's numbers",
                    "selftest         measure every mechanics.json row now",
                ] {
                    self.say(h);
                }
            }
            "help" => self.say(format!(
                "no detailed help for {:?}; use help for the desktop command list or ax help for script commands",
                args.join(" ")
            )),
            other => self.say(format!("unknown command: {other} (help)")),
        }
    }

    fn show_named_desktop_help(&mut self, args: &[&str]) {
        let command = args[0].to_ascii_lowercase();
        let handled = match command.as_str() {
            "scene" => {
                self.show_scene_help(args.get(1).copied());
                true
            }
            "set" | "get" | "unset" => {
                self.setting_help(&command, args.get(1).copied());
                true
            }
            "label" => {
                self.label_help(args.get(1).copied());
                true
            }
            _ => self.run_desktop_help(&command),
        };
        if !handled {
            self.say(format!(
                "no detailed help for {:?}; use help for the command list or ax help for script commands",
                args.join(" ")
            ));
        }
    }

    fn show_scene_help(&mut self, subcommand: Option<&str>) {
        match subcommand.map(str::to_ascii_lowercase).as_deref() {
            Some("group") => self.scene_group_help(),
            Some("label") => self.scene_label_help(),
            Some("atoms") => self.scene_atom_visibility_help(),
            Some("color") => {
                self.run_desktop_help("color");
            }
            Some("repr") => {
                self.run_desktop_help("show");
            }
            Some("delete" | "remove") => self.say("scene delete ID   delete one object and all its source records; use scene list for IDs"),
            _ => self.scene_help(),
        }
    }

    fn run_desktop_help(&mut self, name: &str) -> bool {
        let name = name.to_ascii_lowercase();
        match name.as_str() {
            "save" | "png" => {
                self.save_help();
                return true;
            }
            "select" | "sele" => {
                self.sele_help();
                return true;
            }
            "create" => {
                self.say("create NAME, SELECTION   copy selected atoms from one object's displayed frame");
                self.say("create pocket_object, pocket");
                self.say("show surface, pocket_object");
                return true;
            }
            "scene" => {
                self.scene_help();
                return true;
            }
            "set" | "get" | "unset" => {
                self.setting_help(&name, None);
                return true;
            }
            "label" => {
                self.label_help(None);
                return true;
            }
            _ => {}
        }
        if self.run_other_desktop_help(&name) {
            return true;
        }
        let lines = Self::file_command_help(&name)
            .or_else(|| Self::view_command_help(&name))
            .or_else(|| Self::representation_command_help(&name))
            .or_else(|| Self::trajectory_command_help(&name))
            .or_else(|| Self::scene_command_help(&name));
        let Some(lines) = lines else {
            return false;
        };
        for &line in lines {
            self.say(line);
        }
        true
    }

    fn run_other_desktop_help(&mut self, name: &str) -> bool {
        match name {
            "help" => {
                self.say("help [COMMAND]   show desktop command parameters and examples");
                self.say("Try help label or help label style. COMMAND --help opens the same command help.");
                self.say(
                    "Use help scene group for group creation, naming, and hierarchy commands.",
                );
            }
            "ax" => {
                self.say("ax help [COMMAND]   show shared script command parameters");
                self.say("ax run PATH.axm   run a script against the current desktop scene");
            }
            "scene_group" => self.scene_group_help(),
            "measure" | "angle" | "dihedral" | "dist" | "distance" => {
                for line in measurement::HELP {
                    self.say(*line);
                }
            }
            "appearance" | "lighting" | "background" | "bg_color" => {
                for line in appearance::HELP {
                    self.say(line);
                }
            }
            "open_smiles" => self.say(graph_view::SMILES_HELP),
            "open_inchi" => self.say(graph_view::INCHI_HELP),
            "graph" => self.say(graph_view::HELP),
            "sequence" => self.say(sequence_panel::HELP),
            "jobs" => {
                self.say("jobs   show pending imports and surface preparation");
                self.say("jobs cancel   cancel active and queued imports and unfinished molecular surfaces");
            }
            "dssp" => {
                self.say("dssp [auto|on|file|list]");
                self.say(
                    "auto uses imported annotations or calculates one reference assignment for a trajectory",
                );
                self.say("on recalculates from the displayed frame. file uses imported annotations. list prints the reference frame and residue assignments.");
            }
            "open_gromacs" => {
                self.say(command::GROMACS_HELP);
                self.say("For TOP files with #include or macros, use gmx grompp -pp and open its processed .top output.");
            }
            "zoom" | "orient" => {
                for line in CAMERA_HELP {
                    self.say(line);
                }
            }
            "undo" | "redo" => {
                self.say(
                    "undo | redo   use the active object's history for view edits, measurements and atom movement",
                );
                self.say(
                    "scene undo | scene redo   use the scene history for object-tree edits and scene measurements",
                );
            }
            _ => return false,
        }
        true
    }

    fn scene_group_help(&mut self) {
        self.say("scene group \"NAME WITH SPACES\"   create a named group");
        self.say("scene list   look up object and group IDs");
        self.say("scene move OBJECT_ID GROUP_ID|root   move an object into or out of a group");
        self.say("scene rename ID \"NEW NAME\"   rename a group or object");
        self.say("scene before ID SIBLING_ID   reorder within one group");
        self.say("Example: run scene group \"Ligand and waters\", then run scene move 1 3");
    }

    fn file_command_help(name: &str) -> Option<&'static [&'static str]> {
        let lines: &[&str] = match name {
            "open" | "load" | "append" => &[
                "open|load PATH   replace the scene. append PATH adds another object",
                "Common files: PDB/PDBQT/PQR, mmCIF/BinaryCIF, MOL/SDF/MOL2, CML/Maestro, GRO, XYZ, FASTA, SMILES/InChI, .axmol and OpenDX .dx.",
                "Use open_gromacs or open_topology for paired topology and coordinate files. Quote paths containing spaces.",
                "Example: open \"protein model.cif\". To add a ligand, run append ligand.sdf.",
            ],
            "open_session" | "save_session" => &[
                "open_session PATH.axmol | save_session [--external-xtc] PATH.axmol",
                "The option keeps XTC coordinates in their source file and records a relative path.",
                "Example: save_session work.axmol. Reopen it with open_session work.axmol.",
            ],
            "import_text" => &[
                "import_text FORMAT [\"name\",\"contents\"]",
                "Formats: pdb, pdbqt, pqr, mmcif, mol, sdf, mol2, cml, mae, gro, xyz.",
                "Example: import_text pdb [\"example.pdb\",\"ATOM ...\\nEND\\n\"]",
            ],
            "open_gromacs" => &[command::GROMACS_HELP],
            "open_topology" => &[command::MD_TOPOLOGY_HELP],
            "export_structure" => &[
                export_structure::EXPORT_STRUCTURE_USAGE,
                export_structure::EXPORT_RECORDS_USAGE,
                "Example: export_structure model.pdb",
            ],
            _ => return None,
        };
        Some(lines)
    }

    fn view_command_help(name: &str) -> Option<&'static [&'static str]> {
        let lines: &[&str] = match name {
            "projection" => &[
                "projection [perspective|orthographic]",
                "With no argument, report the current projection.",
                "Example: projection orthographic",
            ],
            "mouse" => mouse_mode::MouseMode::HELP,
            "view" | "center" | "centre" => &[
                "view [front|rear|left|right|top|bottom]   orient to a standard view",
                "center TARGET   move to visible atoms while keeping zoom and orientation. TARGET accepts all, active, sele, a named selection, a scene name or #ID",
                "center with no target resets pan while keeping the camera orientation",
                "Standard views also work with center, for example center front.",
                "Examples: center #2, center sele",
            ],
            "pan" => &[
                "pan X Y   set the viewport offset in pixels; positive X is right and positive Y is down",
                "Example: pan 120 -40",
            ],
            "move" => &[
                "move [#ID:SLOT[,SLOT...]] X Y Z   translate atoms in Cartesian Å",
                "Example: move 1 0 0   move the current selection 1 Å along X",
                "Use mouse editing, then Ctrl + Shift + left drag to move atoms. Press Escape to cancel or use undo after moving.",
            ],
            "orientation" => &[
                "orientation RX RY RZ UX UY UZ BX BY BZ   set right, up, and back camera axes",
                "Each axis is a three-number vector. The axes are normalized and checked for a valid frame.",
            ],
            "turn" => &[
                "turn x|y|z, ANGLE   rotate about a view axis through the current camera target",
                "Angles are in degrees. Example: turn y, 45",
            ],
            "align" => alignment::HELP,
            _ => return None,
        };
        Some(lines)
    }

    fn representation_command_help(name: &str) -> Option<&'static [&'static str]> {
        let lines: &[&str] = match name {
            "color_property" => object_panel::properties::HELP,
            "color_sticks" => &[
                "color_sticks COLOR|by element [CARBON_COLOR]|by chain|auto [, TARGET]",
                "Colors the stick ball and its end of each bond. Use auto to inherit.",
                "Targets: active (default), sele, a named selection, #ID, object, group or all.",
                "color_sticks by element, sele",
                "color_sticks by element #3CBEC8, sele",
            ],
            "cartoon" => &[
                "cartoon dash|automatic [, SELECTION]   change the Cartoon style at protein residues",
                "Without a selection, apply to the active record. Explicit selections can match multiple objects.",
                "Use show cartoon to display Cartoon. Dashed traces keep its color and transparency.",
                "Examples: cartoon dash, chain A and resi 7-19; cartoon automatic, sele",
            ],
            "show" | "as" => &[
                "show REPRESENTATION [, TARGET|EXPR]",
                "show adds a representation without hiding others.",
                "as REPRESENTATION [, TARGET|EXPR] replaces shown representations in the target, like PyMOL.",
                "Representations: sticks, spheres, lines, cartoon, ribbon, putty, surface and water_dots.",
                "Targets: active (default), all (whole scene), sele, a named selection, #ID, or an object or group name.",
                "Use quotes for scene names with spaces. Use #ID when the same name identifies a saved selection.",
                "An atom selection expression for a representation is evaluated in the active object.",
                "show surface, NAME creates a separate Surface row under the saved selection NAME.",
                "show hydrogens|water|labels [, TARGET]   restore visibility for the target",
                "Examples",
                "show lines, all",
                "show sticks, chain A",
                "as lines, sele",
                "show surface, #2",
                "surface separate, #1, #2",
                "show labels, pocket",
            ],
            "hide" => &[
                "hide REPRESENTATION [, TARGET|EXPR]",
                "Representations: sticks, spheres, lines, cartoon, ribbon, putty, surface and water_dots.",
                "Targets: active (default), all (whole scene), sele, a named selection, #ID, or an object or group name.",
                "Use quotes for scene names with spaces. Use #ID when the same name identifies a saved selection.",
                "An atom selection expression for a representation is evaluated in the active object.",
                "hide surface, NAME hides the saved selection's Surface. Use hide surface, all to hide every surface.",
                "hide hydrogens|water|labels [, TARGET]   hide only the specified atoms or labels",
                "hide everything, TARGET   hide representations and labels for the target",
                "hide everything   turn off the active object's representations",
                "hide   hide the active object's atoms",
                "Use scene hide ID and scene show ID to hide and restore an entire object or group with its display settings.",
                "Examples",
                "hide lines, all",
                "hide ribbon",
                "hide everything, all",
                "hide everything, pocket",
                "hide labels, pocket",
                "hide hydrogens, #2",
            ],
            "surface" => &[
                "surface separate [, OBJECT_OR_GROUP [, ...]]",
                "Show one independent surface per molecular object. A group targets every object in that group.",
                "Targets accept #IDs or object and group names. Omit targets to apply to all objects.",
                "Use undo to revert the command as one scene edit.",
                "Example: surface separate, #1, #2",
            ],
            "surface_mode" => &[
                "surface_mode vdw|sas|ses|gaussian",
                "SAS and SES use a 1.4 Å probe. Gaussian settings are surface_spacing, gaussian_radius_scale, and gaussian_isovalue.",
                "Example: surface_mode ses",
            ],
            "surface_display" => &[
                "surface_display solid|wireframe|dots",
                "Dots are available for VDW and Gaussian surfaces.",
                "Example: surface_display wireframe",
            ],
            "color" => &[
                "color PALETTE [, TARGET]   use element, chain, a named color or RGB channels in 0..1",
                "color #RRGGBB / #RGB / 0xRRGGBB or rgb(R,G,B)   sRGB integers 0..255",
                "color by element|chain   use atom element or chain colors",
                "TARGET: all, active, sele, a named selection, #ID from scene list, or an object or group name.",
                "color FIELD [MIN MAX]   fields: b_factor, occupancy, partial_charge",
                "Examples",
                "color cyan, #2",
                "color cyan, pocket",
                "color cyan, \"My complex\"",
                "color 0.2 0.7 0.9, sele",
                "color #3399CC, pocket",
                "color rgb(51,153,204), all",
                "color by chain",
                "color b_factor 0 50",
            ],
            _ => return None,
        };
        Some(lines)
    }

    fn trajectory_command_help(name: &str) -> Option<&'static [&'static str]> {
        let lines: &[&str] = match name {
            "attach_xtc" | "attach_trr" | "attach_dcd" | "attach_netcdf" => &[
                "attach_xtc PATH.xtc | attach_trr PATH.trr | attach_dcd PATH.dcd | attach_netcdf PATH.nc",
                "Attach a trajectory whose atom order matches the active GRO, PDB, or paired topology.",
                "Example: attach_xtc \"production run.xtc\"",
            ],
            "attach_mdcrd" => &[
                "attach_mdcrd [--box none|lengths|lengths-angles] PATH.mdcrd",
                "Use --box when the AMBER ASCII trajectory's box record needs an explicit interpretation.",
                "Example: attach_mdcrd --box lengths-angles production.mdcrd",
            ],
            "record" | "frame" => &[
                "record N   activate record N. frame N selects a frame in the active record",
                "N starts at 1. Use the record and frame controls when a structure has multiple entries.",
                "Example: record 2, then frame 12",
            ],
            "delete" | "remove" => crate::deletion::HELP,
            "smooth" => &[
                crate::trajectory_smooth::USAGE,
                "Defaults: selection=all, passes=1, window=5, first=1, last=0 (final frame), ends=0, quiet=1, cutoff=-1 Å, pbc=1.",
                "Window averaging changes coordinates. ends: 0 keeps endpoints, 1 averages endpoints, 2 keeps half-window ends, 3 cyclic.",
                "Positive cutoff limits jumps. PBC unwraps and wraps whole bonded molecules. Use undo to restore coordinates.",
                "Large indexed trajectories use background disk storage. jobs shows progress; jobs cancel retains current coordinates.",
                "Example: smooth all, 2, 5, pbc=0; then play 12.",
            ],
            "play" | "pause" => &[
                "play [FPS]   target coordinate frames per wall-clock second (initial: 30; fractional values accepted)",
                "movie_fps > 0 sets FPS; movie_fps = 0 uses movie_delay in ms; movie_fps < 0 runs full speed",
                "Use set movie_fps, 29.97 and set movie_delay, 100. These are targets, not measured render Hz or simulation time.",
                "pause [FRAME]   stop playback, optionally selecting a 1-based frame",
                "Examples: play 12, play fps -1, or pause 40",
            ],
            "export_video" => &[
                movie::HELP,
                "Stream the 3D scene to FFmpeg as an H.264 MP4. Source frames start at 1. Defaults: all frames, 30 FPS, 1920 × 1080.",
            ],
            "movie" => &[
                "movie camera N [POSE] | movie remove N | movie preview N [SOURCE_FRAME] | movie list",
                "N is a 1-based video frame. Record viewport poses, then export with --keyframes on.",
            ],
            _ => return None,
        };
        Some(lines)
    }

    fn scene_command_help(name: &str) -> Option<&'static [&'static str]> {
        let lines: &[&str] = match name {
            "volume" => &[
                "volume [level VALUE|name TEXT|unit TEXT|fit|close]",
                "Open a .dx map with open PATH.dx, then set its isovalue or camera framing.",
                "Example: volume level 0.25",
            ],
            "console" | "panel" => &[
                "console width POINTS   set the command and log panel width",
                "panel scene|representation|measurements|load|hide   show or hide a sidebar panel",
                "Examples: console width 420, or panel measurements",
            ],
            "object" | "objects" => &[
                "objects   list displayed objects and their IDs",
                "object ID   make the displayed object active",
                "Use scene list for group and object IDs, then scene focus ID or scene move ID GROUP.",
            ],
            "delete" | "remove" => &[
                "delete   clear the scene",
                "Use scene delete ID for one object or ax help delete object for deletion by name.",
            ],
            "demo" => &["demo   load the built-in 1tii example structure"],
            "invert" => &["invert   invert the current selection across the scene"],
            "reset" => &["reset   restore the default camera and fit the displayed scene"],
            "clear" => &["clear   clear the visible command log"],
            "log" => &["log   print the current log to the terminal"],
            "values" => &["values   compare mechanics.json entries with this build"],
            "selftest" => &["selftest   check mechanics.json entries against this build"],
            "unselect" => &[
                "unselect   clear the current selection across the scene",
                "This command takes no argument.",
            ],
            "atoms" | "properties" => &[
                "atoms   list atom fields for the current selection, or the first atoms when none are selected",
                "properties   show data fields on the active record",
                "These commands take no argument.",
            ],
            _ => return None,
        };
        Some(lines)
    }

    fn import_console_text(&mut self, args: &str) -> Result<(), String> {
        let (format, payload) = args
            .split_once(char::is_whitespace)
            .ok_or("usage: import_text FORMAT [\"name\",\"contents\"]")?;
        let format = match format.to_ascii_lowercase().as_str() {
            "pdb" => ImportFormat::Pdb,
            "pdbqt" => ImportFormat::Pdbqt,
            "pqr" => ImportFormat::Pqr,
            "mmcif" => ImportFormat::Mmcif,
            "mol" => ImportFormat::Mol,
            "sdf" => ImportFormat::Sdf,
            "mol2" => ImportFormat::Mol2,
            "cml" => ImportFormat::Cml,
            "mae" | "maestro" => ImportFormat::Maestro,
            "gro" => ImportFormat::Gro,
            "xyz" => ImportFormat::Xyz,
            _ => return Err(format!("unknown text import format: {format}")),
        };
        let (name, text): (String, String) = serde_json::from_str(payload)
            .map_err(|error| format!("invalid import_text payload: {error}"))?;
        self.execute(Command::LoadText {
            text: &text,
            format,
            name: &name,
        })
    }

    fn log_control(&mut self, response: &egui::Response, command: String) {
        self.log_control_change(&response.ctx, response.id, command, None);
    }

    fn begin_control_change(&mut self, id: egui::Id) {
        if self
            .pending_control
            .as_ref()
            .is_some_and(|pending| pending.id != id)
        {
            self.flush_control_command();
        }
    }

    fn log_control_change(
        &mut self,
        ctx: &egui::Context,
        id: egui::Id,
        command: String,
        patch: Option<object_panel::ScenePatch>,
    ) {
        self.begin_control_change(id);
        if let Some(pending) = &mut self.pending_control {
            pending.command = command;
        } else {
            self.pending_control = Some(PendingControl { id, command, patch });
        }
        if !ctx.input(|input| input.pointer.any_down()) {
            self.flush_control_command();
        }
    }

    fn flush_control_command(&mut self) {
        if let Some(pending) = self.pending_control.take() {
            self.echo_command(&pending.command);
            if let Some(patch) = pending.patch {
                self.record_scene_patch(patch);
            }
        }
    }

    fn resized_panel(ui: &egui::Ui, name: &str) -> Option<egui::Vec2> {
        let id = egui::Id::new(name);
        // egui gives Panel's resize handle its own widget ID. Read its release
        // so automatic layout and command-driven sizing don't echo as mouse edits.
        ui.read_response(id.with("__resize"))
            .filter(egui::Response::drag_stopped)?;
        egui::containers::panel::PanelState::load(ui.ctx(), id).map(|state| state.size())
    }

    fn volume_command(&mut self, args: &str) {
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

    fn fit_volume(&mut self) {
        if let Some(volume) = &self.volume {
            let (center, radius) = volume.bounds();
            self.cam.fit_at(center, radius);
            self.dirty = true;
        }
    }

    fn volume_controls(&mut self, ui: &mut egui::Ui) {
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

    fn apply_scalar_color(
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

    fn invalidate_geometry(&mut self) {
        self.dirty = true;
        self.geometry_dirty = true;
    }

    fn overlay(&self) -> Option<render_data::Overlay> {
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

    fn set_surface_kind(&mut self, kind: SurfaceKind) {
        self.style.surface_kind = kind;
        if !kind.supports_dots() && self.style.surface_draw_mode == SurfaceDrawMode::Dots {
            self.style.surface_draw_mode = SurfaceDrawMode::Solid;
            self.say(format!(
                "surface display: solid ({})",
                kind.name().to_ascii_uppercase()
            ));
        }
        self.invalidate_geometry();
    }

    fn surface_type_control(&mut self, ui: &mut egui::Ui) {
        let mut surface_kind = self.style.surface_kind;
        egui::ComboBox::from_label("Surface type")
            .selected_text(surface_kind.name())
            .show_ui(ui, |ui| {
                for kind in SurfaceKind::ALL {
                    ui.selectable_value(&mut surface_kind, kind, kind.name());
                }
            });
        if surface_kind != self.style.surface_kind {
            self.run_command(&format!("surface_mode {}", surface_kind.name()));
        }
        if surface_kind == SurfaceKind::Gaussian {
            self.setting_slider(
                ui,
                "gaussian_radius_scale",
                self.style.gaussian_radius_scale,
                GAUSSIAN_SCALE_RANGE,
                "Radius scale",
                true,
            );
            self.setting_slider(
                ui,
                "gaussian_isovalue",
                self.style.gaussian_isovalue,
                GAUSSIAN_ISO_RANGE,
                "Isovalue",
                true,
            );
        }
        self.setting_slider(
            ui,
            "surface_spacing",
            self.style.surface_spacing,
            0.25..=1.0,
            "surface_spacing (Å)",
            true,
        );
        let mut draw_mode = self.style.surface_draw_mode;
        egui::ComboBox::from_label("Surface display")
            .selected_text(draw_mode.name())
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut draw_mode, SurfaceDrawMode::Solid, "solid");
                ui.selectable_value(&mut draw_mode, SurfaceDrawMode::Wireframe, "wireframe");
                if self.style.surface_kind.supports_dots() {
                    ui.selectable_value(&mut draw_mode, SurfaceDrawMode::Dots, "dots");
                }
            });
        if draw_mode != self.style.surface_draw_mode {
            self.run_command(&format!("surface_display {}", draw_mode.name()));
        }
        if let Some(rgb) = color_input::color_button(
            ui,
            "Surface color",
            self.style.surface_color.unwrap_or([1.0; 3]),
            self.color_history.entries(),
        ) {
            self.set_color_setting("surface_color", settings::Value::Color(rgb));
        }
        if ui
            .add_enabled(
                self.style.surface_color.is_some()
                    || self.mol.as_ref().is_some_and(|mol| {
                        !mol.surface_fields.is_empty()
                            || mol
                                .property_colors
                                .values()
                                .any(|color| color.surface.is_some())
                    }),
                egui::Button::new("Use inherited colors"),
            )
            .clicked()
        {
            self.set_color_setting("surface_color", settings::Value::Auto);
        }
        let transparency_supported = self.viewport.supports_transparency();
        self.setting_slider(
            ui,
            "surface_opacity",
            self.style.surface_opacity,
            0.0..=1.0,
            "surface_opacity",
            transparency_supported.unwrap_or(true),
        );
        if transparency_supported == Some(false) {
            ui.label("Surface transparency is unavailable on this adapter");
        }
        if self.style.surface_draw_mode == SurfaceDrawMode::Dots {
            self.setting_slider(
                ui,
                "surface_dot_spacing",
                self.style.surface_dot_spacing,
                0.5..=4.0,
                "dot spacing (Å)",
                true,
            );
        }
    }

    fn setting_slider(
        &mut self,
        ui: &mut egui::Ui,
        setting: &str,
        mut value: f32,
        range: std::ops::RangeInclusive<f32>,
        label: &str,
        enabled: bool,
    ) {
        let response = ui.add_enabled(
            enabled,
            egui::Slider::new(&mut value, range)
                .update_while_editing(false)
                .text(label),
        );
        if response.changed() {
            let setting =
                settings::Setting::find(setting).expect("slider has a registered setting");
            self.preview_setting(&response, setting, settings::Value::Number(value));
        }
    }

    fn view_controls(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("View", |ui| {
            ui.menu_button("Mouse Mode", |ui| self.mouse_mode_options(ui));
            ui.menu_button("Selection", |ui| {
                if ui.button("Select all").clicked() {
                    self.submit(Command::Select(Selection::Expression("all")));
                    ui.close();
                }
                if ui.button("Clear").clicked() {
                    self.submit(Command::Select(Selection::Clear));
                    ui.close();
                }
                if ui.button("Invert").clicked() {
                    self.submit(Command::Select(Selection::Invert));
                    ui.close();
                }
            });
            ui.menu_button("Projection", |ui| {
                for mode in [ProjectionMode::Perspective, ProjectionMode::Orthographic] {
                    if ui
                        .selectable_label(self.cam.projection == mode, mode.name())
                        .clicked()
                    {
                        self.submit(Command::Projection(mode));
                    }
                }
            });
        });
    }

    fn representation_visible(&self, kind: Representation) -> bool {
        self.mol.as_ref().map_or_else(
            || self.style.representation(kind),
            |mol| mol.has_representation(&self.style, kind),
        )
    }

    fn set_representation(&mut self, kind: Representation, show: bool) {
        self.run_command(&format!("{} {}", command::show_hide(show), kind.name()));
    }

    fn representation_controls(&mut self, ui: &mut egui::Ui, native: bool) {
        if !native {
            for kind in Representation::ALL {
                let mut visible = self.representation_visible(kind);
                if ui.checkbox(&mut visible, kind.name()).changed() {
                    self.set_representation(kind, visible);
                }
            }
            ui.menu_button("Color by scalar", |ui| {
                for field in ScalarField::ALL {
                    if ui.button(field.label()).clicked() {
                        self.submit(Command::Color(Color::Scalar(field, None)));
                        ui.close();
                    }
                }
            });
        }
        let styles = self.style.representation_styles;
        let object = self.loaded.is_some();
        ui.add_enabled_ui(object, |ui| {
            ui.collapsing("Cartoon", |ui| self.cartoon_controls(ui, styles));
            ui.collapsing("Putty", |ui| self.putty_controls(ui, styles.cartoon.putty));
            ui.collapsing("Backbone quality", |ui| {
                self.backbone_quality_controls(ui, styles.cartoon.sampling);
            });
            ui.collapsing("Bond order", |ui| self.bond_order_controls(ui));
            ui.collapsing("Sticks", |ui| {
                self.setting_slider(
                    ui,
                    "stick_radius",
                    self.style.stick_radius,
                    0.01..=1.5,
                    "Stick radius (Å)",
                    true,
                );
                self.setting_slider(
                    ui,
                    "stick_valence_scale",
                    self.style.bond_appearance.stick_valence_scale,
                    BondAppearance::STICK_SCALE,
                    "Multiple-bond scale",
                    self.style.bond_display.valence != BondValence::Off,
                );
                self.setting_checkbox(ui, "stick_ball", "Ball and stick", styles.stick_ball);
                self.setting_slider(
                    ui,
                    "stick_ball_ratio",
                    styles.stick_ball_ratio,
                    RepresentationStyles::STICK_BALL_RATIO,
                    "Ball radius ratio",
                    styles.stick_ball,
                );
                self.representation_material_controls(
                    ui,
                    styles.stick_material,
                    "stick_color",
                    "stick_transparency",
                );
            });
            ui.collapsing("Lines", |ui| self.line_controls(ui));
            ui.collapsing("Spheres", |ui| {
                self.setting_slider(
                    ui,
                    "sphere_scale",
                    self.style.sphere_scale,
                    0.05..=3.0,
                    "Radius scale",
                    true,
                );
                self.representation_material_controls(
                    ui,
                    styles.sphere_material,
                    "sphere_color",
                    "sphere_transparency",
                );
            });
            ui.collapsing("Water Dots", |ui| self.water_dot_controls(ui));
        });
        ui.collapsing("Surface", |ui| self.surface_type_control(ui));
    }

    fn water_dot_controls(&mut self, ui: &mut egui::Ui) {
        let dots = self.style.water_dot_style;
        self.setting_slider(
            ui,
            "water_dot_radius",
            dots.radius,
            WaterDotStyle::RADIUS,
            "Water dot radius (Å)",
            true,
        );
        self.representation_material_controls(
            ui,
            dots.material,
            "water_dot_color",
            "water_dot_transparency",
        );
    }

    fn bond_order_controls(&mut self, ui: &mut egui::Ui) {
        use settings::Value;
        let display = self.style.bond_display;
        self.setting_choices(
            ui,
            "bond_valence",
            "Multiple bonds",
            Value::Valence(display.valence),
            &[
                ("Offset sticks", Value::Valence(BondValence::Offset)),
                ("Centered sticks", Value::Valence(BondValence::Symmetric)),
                ("Off", Value::Valence(BondValence::Off)),
            ],
        );
        self.setting_choices(
            ui,
            "aromatic_style",
            "Aromatic stroke",
            Value::Aromatic(display.aromatic),
            &[
                ("Dashed", Value::Aromatic(AromaticStyle::Dashed)),
                ("Solid", Value::Aromatic(AromaticStyle::Solid)),
            ],
        );
        self.setting_slider(
            ui,
            "bond_spacing",
            display.spacing,
            BondDisplay::SPACING,
            "Multiple-bond spacing",
            display.valence != BondValence::Off,
        );
    }

    fn line_controls(&mut self, ui: &mut egui::Ui) {
        use settings::Value;
        let display = self.style.bond_appearance;
        self.setting_slider(
            ui,
            "line_width",
            self.style.line_width,
            0.5..=8.0,
            "Line width (px)",
            true,
        );
        self.setting_choices(
            ui,
            "valence_mode",
            "Multiple-bond layout",
            Value::LineValenceMode(display.line_valence_mode),
            &[
                (
                    "Screen spacing",
                    Value::LineValenceMode(LineValenceMode::Screen),
                ),
                (
                    "Centered",
                    Value::LineValenceMode(LineValenceMode::Symmetric),
                ),
                (
                    "Ring inward",
                    Value::LineValenceMode(LineValenceMode::Offset),
                ),
            ],
        );
        self.setting_slider(
            ui,
            "valence_size",
            display.line_valence_size,
            BondAppearance::LINE_SIZE,
            "Multiple-bond half-spacing (Å)",
            display.line_valence_mode != LineValenceMode::Screen
                && self.style.bond_display.valence != BondValence::Off,
        );
        ui.push_id("line_color", |ui| {
            self.representation_color_control(ui, display.line_color, "line_color");
        });
    }

    fn setting_choices(
        &mut self,
        ui: &mut egui::Ui,
        name: &str,
        label: &str,
        value: settings::Value,
        choices: &[(&str, settings::Value)],
    ) {
        let selected = choices.iter().find(|(_, choice)| *choice == value);
        egui::ComboBox::new(name, label)
            .selected_text(selected.map_or("", |(text, _)| text))
            .show_ui(ui, |ui| {
                for &(text, choice) in choices {
                    if ui.selectable_label(value == choice, text).clicked() && choice != value {
                        let setting = settings::Setting::find(name).expect("registered choice");
                        self.submit(Command::Setting(settings::SettingCommand::set(
                            setting, choice,
                        )));
                    }
                }
            });
    }

    fn cartoon_trace_control(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("Trace style", |ui| {
            for (label, selection) in [("Active object", None), ("Current selection", Some("sele"))]
            {
                ui.menu_button(label, |ui| {
                    for (label, dashed) in [("Automatic", false), ("Dashed", true)] {
                        if ui.button(label).clicked() {
                            self.submit(Command::CartoonMode { dashed, selection });
                            ui.close();
                        }
                    }
                });
            }
        });
    }

    fn backbone_quality_controls(&mut self, ui: &mut egui::Ui, sampling: BackboneSampling) {
        use settings::Value;
        let mut samples = sampling.longitudinal;
        let response = ui.add(
            egui::Slider::new(&mut samples, BackboneSampling::LONGITUDINAL)
                .step_by(2.0)
                .update_while_editing(false)
                .text("Samples per Cα interval"),
        );
        if response.changed() {
            let setting =
                settings::Setting::find("cartoon_sampling").expect("registered sampling setting");
            self.preview_setting(&response, setting, Value::BackboneLongitudinal(samples));
        }
        self.setting_choices(
            ui,
            "cartoon_radial_segments",
            "Radial segments",
            Value::BackboneRadial(sampling.radial),
            &[
                ("8", Value::BackboneRadial(BackboneRadialSegments::Eight)),
                ("16", Value::BackboneRadial(BackboneRadialSegments::Sixteen)),
            ],
        );
    }

    fn putty_controls(&mut self, ui: &mut egui::Ui, style: PuttyStyle) {
        use settings::Value;
        self.setting_choices(
            ui,
            "cartoon_putty_attribute",
            "Radius by",
            Value::PuttyAttribute(style.attribute),
            &ScalarField::ALL.map(|field| (field.label(), Value::PuttyAttribute(field))),
        );
        let mut range = style.radius_range;
        let setting =
            settings::Setting::find("cartoon_putty_radius_range").expect("registered Putty range");
        for (i, label) in ["Minimum radius (Å)", "Maximum radius (Å)"]
            .into_iter()
            .enumerate()
        {
            let bounds = if i == 0 {
                *PuttyStyle::RADIUS.start()..=range[1]
            } else {
                range[0]..=*PuttyStyle::RADIUS.end()
            };
            let response = ui.add(
                egui::Slider::new(&mut range[i], bounds)
                    .update_while_editing(false)
                    .text(label),
            );
            if response.changed() {
                self.preview_setting(&response, setting, Value::PuttyRadiusRange(range));
            }
        }
        self.setting_slider(
            ui,
            "cartoon_putty_power",
            style.power,
            PuttyStyle::POWER,
            "Mapping exponent",
            true,
        );
    }

    fn cartoon_controls(&mut self, ui: &mut egui::Ui, styles: RepresentationStyles) {
        use settings::Value;

        let cartoon = styles.cartoon;
        self.cartoon_trace_control(ui);
        self.setting_choices(
            ui,
            "cartoon_cylindrical_helices",
            "Helix style",
            Value::HelixMode(cartoon.helix_cylinder.mode),
            &[
                ("Ribbon", Value::HelixMode(HelixMode::Ribbon)),
                ("Curved cylinder", Value::HelixMode(HelixMode::Curved)),
                ("Straight cylinder", Value::HelixMode(HelixMode::Straight)),
            ],
        );
        let ribbon = cartoon.helix_cylinder.mode == HelixMode::Ribbon;
        ui.add_enabled_ui(ribbon, |ui| {
            self.setting_choices(
                ui,
                "cartoon_helix_profile",
                "Ribbon cross-section",
                Value::HelixProfile(cartoon.helix_profile),
                &[
                    ("Oval", Value::HelixProfile(HelixProfile::Oval)),
                    ("Rectangle", Value::HelixProfile(HelixProfile::Rectangle)),
                    ("Rounded", Value::HelixProfile(HelixProfile::Rounded)),
                    ("Dumbbell", Value::HelixProfile(HelixProfile::Dumbbell)),
                ],
            );
        });
        self.setting_slider(
            ui,
            "cartoon_helix_radius",
            cartoon.helix_cylinder.radius,
            RepresentationStyles::CARTOON_SIZE,
            "Cylinder radius (Å)",
            !ribbon,
        );
        for (name, value, label) in [
            (
                "cartoon_oval_length",
                cartoon.oval_length,
                "Helix half-width (Å)",
            ),
            (
                "cartoon_oval_width",
                cartoon.oval_width,
                "Helix half-thickness (Å)",
            ),
            (
                "cartoon_rect_length",
                cartoon.rect_length,
                "Strand half-width (Å)",
            ),
            (
                "cartoon_rect_width",
                cartoon.rect_width,
                "Strand half-thickness (Å)",
            ),
            (
                "cartoon_loop_radius",
                cartoon.loop_radius,
                "Loop radius (Å)",
            ),
        ] {
            self.setting_slider(
                ui,
                name,
                value,
                RepresentationStyles::CARTOON_SIZE,
                label,
                ribbon || !name.starts_with("cartoon_oval_"),
            );
        }
        for (name, label, value) in [
            (
                "cartoon_round_helices",
                "Round helices",
                cartoon.round_helices,
            ),
            ("cartoon_flat_sheets", "Flat sheets", cartoon.flat_sheets),
            (
                "cartoon_rectangular_sheets",
                "Rectangular sheets",
                cartoon.rectangular_sheets,
            ),
        ] {
            ui.add_enabled_ui(ribbon || name != "cartoon_round_helices", |ui| {
                self.setting_checkbox(ui, name, label, value);
            });
        }
        self.cartoon_arrow_controls(ui, cartoon, ribbon);
        self.representation_material_controls(
            ui,
            styles.cartoon_material,
            "cartoon_color",
            "cartoon_transparency",
        );
    }

    fn cartoon_arrow_controls(&mut self, ui: &mut egui::Ui, cartoon: CartoonStyle, ribbon: bool) {
        self.setting_checkbox(
            ui,
            "cartoon_fancy_sheets",
            "Strand arrowheads",
            cartoon.fancy_sheets,
        );
        ui.add_enabled_ui(ribbon, |ui| {
            self.setting_checkbox(
                ui,
                "cartoon_helix_arrows",
                "Helix arrowheads",
                cartoon.arrowheads.helices,
            );
        });
        let enabled = cartoon.fancy_sheets || (ribbon && cartoon.arrowheads.helices);
        self.setting_slider(
            ui,
            "cartoon_arrow_width",
            cartoon.arrowheads.width,
            CartoonArrows::WIDTH,
            "Arrow width multiplier",
            enabled,
        );
        self.setting_slider(
            ui,
            "cartoon_arrow_length",
            cartoon.arrowheads.length,
            CartoonArrows::LENGTH,
            "Arrow length multiplier",
            enabled,
        );
    }

    fn setting_checkbox(&mut self, ui: &mut egui::Ui, name: &str, label: &str, mut value: bool) {
        if ui.checkbox(&mut value, label).changed() {
            let setting = settings::Setting::find(name).expect("checkbox has a registered setting");
            self.submit(Command::Setting(settings::SettingCommand::set(
                setting,
                settings::Value::Bool(value),
            )));
        }
    }

    fn representation_material_controls(
        &mut self,
        ui: &mut egui::Ui,
        material: RepresentationMaterial,
        color_setting: &str,
        transparency_setting: &str,
    ) {
        ui.push_id(color_setting, |ui| {
            self.representation_color_control(ui, material.color, color_setting);
            self.setting_slider(
                ui,
                transparency_setting,
                material.transparency,
                0.0..=1.0,
                "Transparency",
                self.viewport.supports_transparency() == Some(true),
            );
        });
    }

    fn representation_color_control(
        &mut self,
        ui: &mut egui::Ui,
        color: Option<[f32; 3]>,
        setting: &str,
    ) {
        if let Some(rgb) = color_input::color_button(
            ui,
            "Color",
            color.unwrap_or([1.0; 3]),
            self.color_history.entries(),
        ) {
            self.set_color_setting(setting, settings::Value::Color(rgb));
        }
        if ui
            .add_enabled(color.is_some(), egui::Button::new("Use atom colors"))
            .clicked()
        {
            self.set_color_setting(setting, settings::Value::Auto);
        }
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "viewport extents fit exactly in f32 pixels"
    )]
    #[expect(
        clippy::too_many_lines,
        reason = "viewport pointer, layout, capture and picking lifecycle share frame-local state"
    )]
    fn draw_viewport(&mut self, ui: &mut egui::Ui) {
        let scale = ui.pixels_per_point();
        let resp = ui.allocate_response(ui.available_size(), egui::Sense::click_and_drag());
        let bounds = capture::pixel_bounds(resp.rect, scale);
        let layout = viewport::Layout::new(bounds, scale);
        let changed = self.viewport.set_layout(layout);
        if changed {
            self.cancel_atom_drag();
            self.viewport_press = None;
        }
        if layout.size.contains(&0) {
            self.viewport_drag = None;
            self.viewport_scrolling = false;
            self.finish_camera_gestures(false, false);
            return;
        }
        let rect = layout.rect();
        let visible_rect = rect.intersect(ui.clip_rect());
        let [w, h] = layout.size.map(|dim| dim as f32);
        let pointer_on_viewport = resp.contains_pointer() && ui.rect_contains_pointer(visible_rect);
        self.move_viewport_camera(ui, &resp, visible_rect, pointer_on_viewport);
        self.refresh_atom_preview(ui, h);
        if pointer_on_viewport && resp.secondary_clicked() {
            let action = if self.measure_pick.is_some() {
                "cancel"
            } else {
                "clear"
            };
            self.run_command(&format!("measure {action}"));
        }

        let active_visible = self
            .loaded
            .as_ref()
            .is_some_and(|file| self.object_tree.visible(file.node));
        let overlay = active_visible.then(|| self.overlay()).flatten();
        let frame_changed = self.dirty || changed;
        if frame_changed || self.sele.needs_redraw {
            self.prepare_backbone();
            if self.geometry_dirty {
                self.selection_surfaces = self.visible_selection_surfaces();
            }
            if let Some(molecule) = &self.mol {
                let preview = self
                    .atom_drag
                    .as_ref()
                    .and_then(atom_move::AtomDrag::preview);
                let additional: Vec<_> = self
                    .other_objects
                    .iter()
                    .filter(|entry| self.object_tree.visible(entry.file.node))
                    .map(desktop_scene::ObjectWorkspace::render_object)
                    .map(|view| {
                        preview
                            .and_then(|preview| preview.for_node(view.node))
                            .map_or(view, |preview| preview.render_object(view))
                    })
                    .collect();
                let active_node = self.loaded.as_ref().map_or(0, |file| file.node);
                let active = viewport::RenderObject {
                    node: active_node,
                    molecule,
                    style: &self.style,
                    backbone: self
                        .backbone
                        .as_ref()
                        .and_then(|result| result.as_ref().ok()),
                };
                let active = preview
                    .and_then(|preview| preview.for_node(active_node))
                    .map_or(active, |preview| preview.render_object(active));
                let frame = viewport::Frame {
                    active_node,
                    molecule: active.molecule,
                    active_visible,
                    active_has_multiple_frames: self
                        .active_structure()
                        .is_some_and(|structure| structure.frame_count() > 1),
                    camera: &self.cam,
                    style: &self.style,
                    size: layout.size,
                    overlay: overlay.as_ref(),
                    volume: self.volume.as_ref(),
                    additional: &additional,
                    surface_layers: &self.selection_surfaces,
                    backbone: active.backbone,
                };
                if let Some(error) = self.viewport.render(
                    ui.ctx(),
                    &frame,
                    self.geometry_dirty,
                    self.sele.needs_redraw,
                    frame_changed,
                ) {
                    self.say(format!("using CPU viewport: {error}"));
                }
            } else {
                self.viewport.clear();
            }
            self.dirty = false;
            self.geometry_dirty = false;
            self.sele.needs_redraw = false;
        }

        let (redraw, surface_issues) = self.viewport.poll_surface(ui.ctx());
        self.dirty |= redraw;
        for issue in surface_issues {
            self.say(issue);
        }

        let [red, green, blue] = raster::to_u8(self.style.background);
        ui.painter()
            .rect_filled(rect, 0.0, Color32::from_rgb(red, green, blue));
        let first = self.first_scene_shape(ui.painter());
        self.viewport.paint(ui.painter(), rect);
        self.paint_scene_labels(
            &ui.painter().with_clip_rect(visible_rect),
            rect,
            [w, h],
            scale,
        );
        self.paint_named_measurements(
            &ui.painter().with_clip_rect(visible_rect),
            rect,
            [w, h],
            scale,
            active_visible,
        );
        if let (Some(ov), Some(mol)) = (&overlay, &self.mol) {
            let mid = std::array::from_fn(|axis| ov.a[axis].midpoint(ov.b[axis]));
            if let Some(s) = self.cam.project(mid, mol.center, w, h) {
                ui.painter().text(
                    rect.min + egui::vec2(s.x / scale, s.y / scale),
                    egui::Align2::CENTER_BOTTOM,
                    &ov.label,
                    egui::FontId::proportional(13.0),
                    Color32::from_rgb(240, 230, 120),
                );
            }
        }

        self.request_atom_pick(layout, [w, h]);
        if self.atom_drag.is_none()
            && pointer_on_viewport
            && resp.clicked_by(egui::PointerButton::Primary)
            && let Some(pos) = resp.interact_pointer_pos()
            && let Some(pick) = self.viewport.click(layout, pos)
        {
            self.on_pick(pick, w, h);
        }
        while let Some(pick) = self.viewport.poll_pick(ui.ctx()) {
            if self.atom_drag.is_some() {
                self.receive_atom_pick(pick, [w, h]);
            } else {
                self.on_pick(pick, w, h);
            }
        }
        self.refresh_atom_preview(ui, h);
        let visible = capture::pixel_bounds(visible_rect, scale);
        let ready = !redraw
            && !self.dirty
            && !self.sele.needs_redraw
            && self.atom_drag.is_none()
            && !self.viewport.surface_status_pending();
        self.capture_viewport(ui.painter(), first, visible, ready);
        if self.dirty || self.sele.needs_redraw {
            ui.ctx().request_repaint();
        }
    }

    fn first_scene_shape(&self, painter: &egui::Painter) -> Option<usize> {
        (!self.viewport_exports.is_empty()).then(|| capture::SceneExport::first_shape(painter))
    }

    fn capture_viewport(
        &mut self,
        painter: &egui::Painter,
        first: Option<usize>,
        bounds: egui::Rect,
        ready: bool,
    ) {
        let ctx = painter.ctx();
        if let Some(request) = &mut self.capture {
            request.update(ctx);
        } else if ready && !self.dssp_pending() && !self.imports_pending() && !ctx.will_discard() {
            if let Some(first) = first {
                self.scene_export = Some(capture::SceneExport::new(
                    painter,
                    first,
                    bounds,
                    std::mem::take(&mut self.viewport_exports),
                ));
            } else if self.scene_export.is_none()
                && self.commands.is_empty()
                && self.video_export.is_none()
                && !self.playback.is_playing()
                && let Some(path) = self.shot.take()
            {
                self.capture = Some(capture::Capture::request(ctx, path));
                self.deadline = Some(capture::Deadline::new(
                    self.occluded_frames.load(Ordering::Relaxed),
                ));
            }
        }
        if self.capture.is_some() || self.scene_export.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
    }

    fn move_viewport_camera(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        visible_rect: egui::Rect,
        pointer_on_viewport: bool,
    ) {
        self.capture_drag_button(ui, response, visible_rect);
        let (has_pointer, wheel_moved, scroll) = ui.input(|input| {
            let wheel_moved = input.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::MouseWheel {
                        phase: egui::TouchPhase::Move,
                        ..
                    }
                )
            });
            (
                input.pointer.has_pointer(),
                wheel_moved,
                input.smooth_scroll_delta().y,
            )
        });
        let pointer_on_viewport = pointer_on_viewport && has_pointer;
        if self.update_atom_drag(ui, response, visible_rect, pointer_on_viewport) {
            self.viewport_scrolling = false;
            self.finish_camera_gestures(false, false);
            return;
        }
        self.move_viewport_drag(ui, response, visible_rect, pointer_on_viewport);

        // egui smooths wheel input over several frames. Do not pick up a tail from the log
        // after the pointer moves into the viewport.
        self.viewport_scrolling = pointer_on_viewport && (wheel_moved || self.viewport_scrolling);
        let scrolling =
            self.viewport_scrolling && response.hovered() && scroll.abs() > f32::EPSILON;
        if scrolling {
            self.preview_zoom(1.0 + scroll * 0.002);
        }
        let zoom_drag = self
            .viewport_drag
            .as_ref()
            .is_some_and(|drag| drag.action == DragAction::Zoom);
        self.finish_camera_gestures(self.viewport_drag.is_some(), scrolling || zoom_drag);
        if scrolling && self.pending_zoom.is_some() {
            ui.ctx().request_repaint();
        }
    }

    fn capture_drag_button(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        visible: egui::Rect,
    ) {
        if ui.input(|input| !input.focused || input.key_pressed(egui::Key::Escape)) {
            self.viewport_press = None;
            return;
        }
        if let Some((pos, button, modifiers)) = ui.input(|input| {
            input.events.iter().rev().find_map(|event| match event {
                egui::Event::PointerButton {
                    pos,
                    button,
                    modifiers,
                    pressed: true,
                } => Some((*pos, *button, *modifiers)),
                _ => None,
            })
        }) {
            self.viewport_press = visible
                .contains(pos)
                .then(|| self.mouse_mode.drag(button, modifiers))
                .flatten()
                .filter(|_| ui.ctx().layer_id_at(pos) == Some(response.layer_id))
                .map(|action| (button, action));
        }
    }

    fn preview_zoom(&mut self, factor: f32) {
        let zoom = (self.cam.zoom * factor).clamp(0.05, 50.0);
        if zoom.to_bits() != self.cam.zoom.to_bits() {
            self.cam.zoom = zoom;
            self.pending_zoom = Some(zoom);
            self.dirty = true;
        }
    }

    fn move_viewport_drag(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        visible_rect: egui::Rect,
        pointer_on_viewport: bool,
    ) {
        let pointer = response
            .interact_pointer_pos()
            .filter(|_| pointer_on_viewport);
        if let Some((button, action)) = self
            .viewport_press
            .take_if(|(button, _)| response.drag_started_by(*button))
        {
            // Include movement before egui distinguished a drag from a click.
            let previous = pointer
                .zip(response.total_drag_delta())
                .map(|(pos, delta)| pos - delta);
            self.viewport_drag = Some(ViewportDrag {
                button,
                action,
                previous,
            });
        }
        let Some(drag) = self.viewport_drag.as_mut() else {
            return;
        };
        let button = drag.button;
        let action = drag.action;
        let previous = std::mem::replace(&mut drag.previous, pointer);
        if !response.dragged_by(button) {
            self.viewport_drag = None;
            if !response.drag_stopped_by(button) {
                return;
            }
        }
        let Some((previous, pointer)) = previous.zip(pointer).filter(|&(previous, pointer)| {
            previous != pointer
                && visible_rect.contains(previous)
                && ui.ctx().layer_id_at(previous) == Some(response.layer_id)
        }) else {
            return;
        };
        match action {
            DragAction::Pan => {
                let delta = (pointer - previous) * ui.pixels_per_point();
                let offset = [self.cam.pan[0] + delta.x, self.cam.pan[1] + delta.y];
                if self.execute(Command::Pan(offset)).is_ok() {
                    self.pending_pan = Some(offset);
                }
            }
            DragAction::Zoom => {
                self.preview_zoom(((pointer.y - previous.y) / 400.0).exp());
            }
            DragAction::Rotate => {
                let rect = response.rect;
                let center = rect.center();
                let radius = 0.45 * rect.width().min(rect.height());
                if self.cam.orbit(
                    ((previous - center) / radius).into(),
                    ((pointer - center) / radius).into(),
                ) {
                    self.pending_orientation = Some(self.cam.axes);
                    self.dirty = true;
                }
            }
            DragAction::MoveAtoms => {}
        }
    }

    fn finish_camera_gestures(&mut self, dragging: bool, scrolling: bool) {
        if !dragging {
            if let Some(axes) = self.pending_orientation.take() {
                self.echo_command(&Command::Orientation(axes).console_text(self));
            }
            if let Some(offset) = self.pending_pan.take() {
                self.echo_command(&Command::Pan(offset).console_text(self));
            }
        }
        if !scrolling && let Some(zoom) = self.pending_zoom.take() {
            self.echo_command(&Command::Zoom(zoom).console_text(self));
        }
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "viewport pixels fit exactly in f32"
    )]
    fn on_pick(&mut self, pick: viewport::Pick, width: f32, height: f32) {
        let exact = match pick.result {
            Ok(hit) => hit,
            Err(error) => {
                self.say(format!("GPU pick readback failed: {error}"));
                return;
            }
        };
        if exact == Some(gpu::VOLUME_PICK_SLOT) {
            self.run_command("volume");
            return;
        }
        let pixel = pick.pixel.map(|coord| coord as f32);
        let mut hit = exact;
        if let Some((endpoint, label)) =
            exact.and_then(|id| self.resolve_bond_pick(id, pixel, [width, height]))
        {
            if self.measure_pick.is_none() {
                self.say(format!("pick: {label}"));
            }
            hit = Some(endpoint);
        }
        if self.measure_pick.is_some() && hit.is_none() {
            hit = self.nearest_object_atom(pixel, [width, height]);
        }
        let Some(hit) = hit.and_then(|id| self.resolve_pick(id)) else {
            if self.measure_pick.is_none() && exact.is_none() && self.selection_count() != 0 {
                self.submit(Command::Select(Selection::Clear));
            }
            return;
        };
        let object = hit.identity.object();
        let instance = hit.identity.instance();
        let label = format!(
            "{} [object {}, instance {}]",
            hit.label,
            object.get(),
            instance.get()
        );
        if let Some(surface) = pick.surface
            && let Some(molecule) = &self.mol
        {
            let [x, y, z] =
                self.cam
                    .unproject(pixel, surface.view_depth, molecule.center, [width, height]);
            let primitive = match surface.primitive {
                gpu::SurfacePrimitive::Triangle(index) => format!("triangle {index}"),
                gpu::SurfacePrimitive::Dot(index) => format!("dot {index}"),
            };
            self.say(format!(
                "surface pick: {primitive} at ({x:.3}, {y:.3}, {z:.3}) Å, atom {label} [source #{}]",
                hit.node
            ));
        }
        if self.measure_pick.is_some() {
            self.run_command(&format!("measure point #{}:{}", hit.node, hit.slot));
            return;
        }
        self.submit(Command::Select(Selection::Toggle(hit.identity)));
        self.say(format!("pick: {label}"));
    }

    fn save_viewport_png(&mut self, path: impl AsRef<Path>) {
        self.viewport_exports.push(path.as_ref().to_path_buf());
        if !self.dssp_pending() && !self.imports_pending() {
            self.start_capture_deadline();
        }
    }

    fn run_script_commands(&mut self, ctx: &egui::Context) {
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

    fn start_capture_deadline(&mut self) {
        self.deadline.get_or_insert_with(|| {
            capture::Deadline::new(self.occluded_frames.load(Ordering::Relaxed))
        });
    }

    fn finish_capture(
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

/// Normalises desktop-only slash and dot shortcuts before shared parsing.
fn normalize_selection(expr: &str) -> String {
    let expr = expr.trim();
    let mut out = String::with_capacity(expr.len() + 8);
    // PyMOL lets you omit the subject of a distance predicate: `within 4 of
    // chain A` means `all within 4 of chain A`. The crate's grammar requires
    // one, so supply it.
    let lower = expr.to_ascii_lowercase();
    // Only `within` takes an omitted subject; the crate (like PyMOL) parses
    // `around` as a postfix operator: `chain A around 5`.
    let expr = if lower.starts_with("not within ") {
        out.push_str("not all");
        &expr[4..]
    } else if lower.starts_with("within ") {
        out.push_str("all");
        expr
    } else {
        expr
    };
    let mut quoted = false;
    let mut escaped = false;
    let tokens = expr.split(|ch: char| {
        if escaped {
            escaped = false;
            return false;
        }
        match ch {
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            _ => {}
        }
        !quoted && ch.is_whitespace()
    });
    for tok in tokens.filter(|tok| !tok.is_empty()) {
        if !out.is_empty() {
            out.push(' ');
        }
        if let Some(rest) = tok.strip_prefix('/') {
            out.push_str("chain ");
            out.push_str(rest);
        } else if let Some(rest) = tok.strip_prefix('.') {
            out.push_str("resi ");
            out.push_str(rest);
        } else {
            out.push_str(tok);
        }
    }
    out
}

impl eframe::App for AxmolApp {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if let Some(mut export) = self.scene_export.take() {
            let result = frame
                .wgpu_render_state()
                .ok_or_else(|| "eframe did not provide a wgpu render state".to_owned())
                .and_then(|state| export.save(ctx, state));
            if result.is_ok() {
                for path in &export.paths {
                    eprintln!("wrote {}", path.display());
                }
                if let Some(path) = export.paths.last() {
                    self.say(format!("saved PNG → {}", path.display()));
                }
            }
            self.finish_capture(ctx, result, false);
        }
        if let Some(request) = &self.capture
            && let Some(frame) = request.image(ctx)
        {
            let result = request.save(&frame).map_err(|e| e.to_string());
            if result.is_ok() {
                eprintln!("wrote {}", request.path.display());
            }
            self.capture = None;
            self.finish_capture(ctx, result, true);
        } else if let Some(deadline) = &self.deadline
            && deadline.expired()
        {
            let error = deadline.error(
                self.occluded_frames.load(Ordering::Relaxed),
                self.capture.is_some(),
            );
            self.capture = None;
            self.viewport_exports.clear();
            self.finish_capture(ctx, Err(error.into()), false);
        }

        self.open_dropped_files(ctx);
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        self.handle_native_menu(ctx, frame);
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let _ = frame;

        if let Err(error) = self.update_imports() {
            self.say(&error);
            if let Some(sender) = self.startup_failure.take() {
                let _ = sender.send(error);
            }
            self.commands.clear();
            self.shot = None;
            self.viewport_exports.clear();
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }

        // Run scripts in order and present each saved state before the next command.
        if self.capture.is_none() && self.viewport_exports.is_empty() {
            self.tick_playback(ctx);
        }
        self.update_dssp();
        self.update_smoothing();
        self.poll_property_colors(ctx);
        self.update_video_export(ctx);
        self.run_script_commands(ctx);
        if self.dssp_job.is_some() || self.imports_busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(20));
        }
        if self.deadline.is_some()
            || (!self.dssp_pending()
                && !self.imports_pending()
                && (!self.viewport_exports.is_empty()
                    || (self.shot.is_some()
                        && self.commands.is_empty()
                        && self.video_export.is_none()
                        && !self.playback.is_playing())))
        {
            self.start_capture_deadline();
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.handle_edit_actions(ui.ctx());
        let native = self.has_native_menu();
        if !native {
            self.fallback_menu(ui);
        }
        self.draw_sidebar(ui);
        self.draw_viewport_side_panels(ui);
        self.draw_video_controls(ui.ctx());

        self.draw_appearance_window(ui.ctx());
        self.draw_sequence_panel(ui);
        egui::CentralPanel::default().show(ui, |ui| self.draw_central_view(ui));
        self.draw_settings(ui.ctx(), native);
        if !ui.input(|input| input.pointer.any_down()) {
            self.flush_control_command();
        }
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        if let Some(menu) = &self.native_menu {
            menu.sync(self, ui.ctx());
        }
    }

    fn on_exit(&mut self) {
        if let Some(export) = self.video_export.take() {
            export.cancel_and_wait();
        }
        // Drop the Win32 menu and detach its subclass while eframe still owns the window.
        #[cfg(target_os = "windows")]
        {
            self.native_menu = None;
        }
    }
}

impl AxmolApp {
    fn has_native_menu(&self) -> bool {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            self.native_menu.is_some()
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = self;
            false
        }
    }

    fn fallback_menu(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("fallback_menu").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                self.fallback_edit_menu(ui);
                ui.menu_button("Panels", |ui| {
                    let mut open = self.object_panel.open;
                    if ui.checkbox(&mut open, "Objects").changed() {
                        self.submit(Command::Scene(object_panel::SceneCommand::Panel(open)));
                        ui.close();
                    }
                    let mut open = self.sequence_panel.open;
                    if ui.checkbox(&mut open, "Sequence").changed() {
                        self.submit(Command::Sequence(sequence_panel::SequenceCommand::Panel(
                            open,
                        )));
                        ui.close();
                    }
                    let mut open = self.appearance_window.is_open();
                    if ui.checkbox(&mut open, "Appearance").changed() {
                        self.submit(Command::Appearance(appearance::Appearance::Window(
                            self.appearance_window.toggle(),
                        )));
                        ui.close();
                    }
                    for panel in SidebarPanel::ALL {
                        if ui.button(panel.title()).clicked() {
                            self.submit(Command::Panel(Some(panel)));
                            ui.close();
                        }
                    }
                });
                self.view_controls(ui);
            });
        });
    }

    fn draw_sidebar(&mut self, ui: &mut egui::Ui) {
        let mut panel = egui::Panel::left("console")
            .resizable(true)
            .default_size(330.0);
        if let Some(width) = self.console_width.take() {
            panel = panel.exact_size(width.max(1.0).min(ui.available_width().max(1.0)));
            ui.ctx().request_repaint();
        }
        panel.show(ui, |ui| {
            egui::Panel::bottom("console_input").show(ui, |ui| {
                if let Some(command) = self.console.show(ui, self.object_tree.nodes()) {
                    self.run_command(&command);
                    ui.ctx().request_repaint();
                }
            });
            egui::ScrollArea::vertical()
                .id_salt("log")
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    console::show_log(ui, &self.log);
                });
        });
        if let Some(size) = Self::resized_panel(ui, "console") {
            self.record_command(&format!("console width {}", size.x));
        }
    }

    fn draw_settings(&mut self, ctx: &egui::Context, native: bool) {
        let Some(panel) = self.sidebar_panel else {
            return;
        };
        let mut open = true;
        egui::Window::new(panel.title())
            .default_width(320.0)
            .scroll([false, true])
            .open(&mut open)
            .show(ctx, |ui| match panel {
                SidebarPanel::Scene => self.scene_controls(ui),
                SidebarPanel::Representation => self.representation_controls(ui, native),
                SidebarPanel::Measurements => self.measurement_controls(ui),
                SidebarPanel::Load => self.load_controls(ui, native),
            });
        if !open {
            self.submit(Command::Panel(None));
        }
    }

    fn scene_controls(&mut self, ui: &mut egui::Ui) {
        if let Some(mol) = self.mol.as_ref() {
            ui.label(mol.selection_report());
        }
        self.record_controls(ui);
        self.dssp_controls(ui);
        self.playback_controls(ui);
        self.volume_controls(ui);
    }

    fn load_controls(&mut self, ui: &mut egui::Ui, native: bool) {
        if !native {
            self.load_path_controls(ui);
        }
        if !native && ui.button("Save session").clicked() {
            let path = PathBuf::from(self.input_path.trim());
            self.save_session_from_ui(&path, false);
        }
        if !native && self.can_save_linked_session() && ui.button("Save linked session").clicked() {
            let path = PathBuf::from(self.input_path.trim());
            self.save_session_from_ui(&path, true);
        }
        self.load_pasted_text(ui);
        if !native {
            if ui.button("Load demo 1tii.pdb").clicked() {
                self.submit(Command::demo());
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.text_edit_singleline(&mut self.save_name);
                if ui.button("Save PNG").clicked() {
                    let name = self.save_name.clone();
                    self.save_png_from_ui(Path::new(&name));
                }
            });
        }
    }

    fn save_session_from_ui(&mut self, path: &Path, linked: bool) {
        let (option, command) = if linked {
            (" --external-xtc", session::SessionCommand::SaveLinked(path))
        } else {
            ("", session::SessionCommand::Save(path))
        };
        self.record_command(&format!("save_session{option} \"{}\"", path.display()));
        if let Err(error) = self.session_command(command) {
            self.say(format!("session save failed: {error}"));
        }
    }

    fn save_png_from_ui(&mut self, path: &Path) {
        self.run_command(&format!("png \"{}\"", path.display()));
    }

    fn load_path_controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.input_path)
                    .hint_text("Structure, FASTA, SMILES, InChI, session, map or trajectory path")
                    .desired_width(160.0),
            );
            if ui.button("Open").clicked() {
                let path = self.input_path.trim().to_owned();
                self.submit(Command::Load(Path::new(&path)));
            }
            if ui.button("Add").clicked() {
                let path = self.input_path.trim().to_owned();
                self.submit(Command::Append(Path::new(&path)));
            }
        });
        if ui.button("Attach trajectory").clicked() {
            let path = PathBuf::from(self.input_path.trim());
            if let Err(error) = self.attach_trajectory(&path) {
                self.say(format!("trajectory attachment failed: {error}"));
            }
        }
    }

    fn can_save_linked_session(&self) -> bool {
        self.displayed_objects().any(|(file, _)| {
            file.result.structures().iter().any(|structure| {
                structure
                    .xtc_source()
                    .is_some_and(axmol_io::XtcSource::is_indexed)
            })
        })
    }

    fn load_pasted_text(&mut self, ui: &mut egui::Ui) {
        ui.text_edit_singleline(&mut self.input_name);
        let format_label = self
            .input_format
            .map_or_else(|| "Auto".into(), |format| format.to_string());
        egui::ComboBox::from_label("Format")
            .selected_text(format_label)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.input_format, None, "Auto");
                for format in [
                    ImportFormat::Pdb,
                    ImportFormat::Pdbqt,
                    ImportFormat::Pqr,
                    ImportFormat::Mmcif,
                    ImportFormat::Sdf,
                    ImportFormat::Mol,
                    ImportFormat::Mol2,
                    ImportFormat::Cml,
                    ImportFormat::Maestro,
                    ImportFormat::Gro,
                    ImportFormat::Xyz,
                ] {
                    ui.selectable_value(&mut self.input_format, Some(format), format.to_string());
                }
            });
        ui.add_sized(
            [ui.available_width(), 90.0],
            egui::TextEdit::multiline(&mut self.input_text).hint_text(
                "Paste PDB, PDBQT, PQR, mmCIF, SDF, MOL, MOL2, CML, Maestro, GRO or XYZ",
            ),
        );
        if ui.button("Import text").clicked() && !self.input_text.is_empty() {
            let fmt = self
                .input_format
                .or_else(|| axmol_io::detect_text_format(&self.input_text))
                .unwrap_or(ImportFormat::Pdb);
            let name = if self.input_name.is_empty() {
                "pasted".to_string()
            } else {
                self.input_name.clone()
            };
            let txt = std::mem::take(&mut self.input_text);
            self.submit(Command::LoadText {
                text: &txt,
                format: fmt,
                name: &name,
            });
        }
    }
}

fn trajectory_command_text(path: &Path, format: TrajectoryFormat) -> String {
    let verb = match format {
        TrajectoryFormat::Xtc => "attach_xtc",
        TrajectoryFormat::Trr => "attach_trr",
        TrajectoryFormat::Dcd => "attach_dcd",
        TrajectoryFormat::AmberNetcdf => "attach_netcdf",
        TrajectoryFormat::AmberAscii => "attach_mdcrd",
    };
    format!("{verb} \"{}\"", path.display())
}

fn trajectory_format(path: &std::path::Path) -> Option<TrajectoryFormat> {
    let extension = path.extension()?;
    if extension.eq_ignore_ascii_case("xtc") {
        Some(TrajectoryFormat::Xtc)
    } else if extension.eq_ignore_ascii_case("trr") {
        Some(TrajectoryFormat::Trr)
    } else if extension.eq_ignore_ascii_case("dcd") {
        Some(TrajectoryFormat::Dcd)
    } else if extension.eq_ignore_ascii_case("nc") {
        Some(TrajectoryFormat::AmberNetcdf)
    } else if extension.eq_ignore_ascii_case("mdcrd") {
        Some(TrajectoryFormat::AmberAscii)
    } else {
        None
    }
}

fn mdcrd_attachment_arguments(argument: &str) -> Result<(MdcrdBox, &str), &'static str> {
    let mut tokens = argument.splitn(2, char::is_whitespace);
    if tokens.next() != Some("--box") {
        return Ok((MdcrdBox::Auto, argument));
    }
    let options = tokens.next().unwrap_or_default().trim_start();
    let mut tokens = options.splitn(2, char::is_whitespace);
    let mode = match tokens.next() {
        Some("none") => MdcrdBox::None,
        Some("lengths") => MdcrdBox::Lengths,
        Some("lengths-angles") => MdcrdBox::LengthsAndAngles,
        _ => return Err("AMBER ASCII box layout must be none, lengths or lengths-angles"),
    };
    let path = tokens.next().unwrap_or_default().trim_start();
    Ok((mode, path))
}

fn desktop_options(background_capture: bool) -> eframe::NativeOptions {
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1200.0, 780.0])
            .with_min_inner_size([720.0, 480.0])
            .with_title("AXMol")
            .with_visible(true),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    if background_capture {
        // Capture mode: create the window without stealing focus.
        options.viewport.active = Some(false);
        #[cfg(target_os = "macos")]
        {
            options.event_loop_builder = Some(Box::new(|builder| {
                use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS as _};
                builder.with_activate_ignoring_other_apps(false);
                builder.with_activation_policy(ActivationPolicy::Accessory);
            }));
        }
    }
    options
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let mut shot: Option<PathBuf> = None;
    let mut open: Option<String> = None;
    let mut run: Vec<String> = Vec::new();
    let mut cpu_viewport = false;
    let mut capture_foreground = false;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--screenshot" if i + 1 < args.len() => {
                shot = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--capture-foreground" => {
                capture_foreground = true;
                i += 1;
            }
            "--open" if i + 1 < args.len() => {
                open = Some(args[i + 1].clone());
                i += 2;
            }
            "--run" if i + 1 < args.len() => {
                run.push(args[i + 1].clone());
                i += 2;
            }
            "--cpu-viewport" => {
                cpu_viewport = true;
                i += 1;
            }
            "--selftest" => {
                // Compare the mechanics sheet against this binary's own
                // behaviour and stop: no window, no device, nothing run
                // besides ourselves.
                let checks = selftest::run();
                print!("{}", selftest::report(&checks));
                let failed = checks
                    .iter()
                    .filter(|c| c.status == selftest::Status::Fail)
                    .count();
                std::process::exit(i32::from(failed != 0));
            }
            _ => i += 1,
        }
    }

    let background_capture = shot.is_some() && !capture_foreground;
    let mut opts = desktop_options(background_capture);
    let occluded_frames = capture::observe_occlusion(&mut opts.wgpu_options);

    let (sender, receiver) = mpsc::channel();
    let capture_window = shot.is_some();
    let (startup_failure, startup_errors) = mpsc::channel();
    eframe::run_native(
        "AXMol",
        opts,
        Box::new(move |cc| {
            let mut app =
                AxmolApp::new_empty(shot, run, capture_window.then_some(sender), occluded_frames);
            app.load_color_history(capture_window);
            if !open.as_deref().is_some_and(|path| {
                let path = Path::new(path);
                axmol_io::is_fasta_path(path) || axmol_io::GraphFormat::from_path(path).is_some()
            }) {
                app.load_demo();
            }
            if !cpu_viewport {
                let viewport = cc
                    .wgpu_render_state
                    .clone()
                    .ok_or_else(|| "eframe did not provide a wgpu render state".to_owned())
                    .and_then(viewport::Viewport::with_gpu);
                match viewport {
                    Ok(viewport) => {
                        app.viewport = viewport;
                        app.say("molecular viewport: wgpu");
                        if open.is_none() {
                            app.set_initial_representation();
                        }
                    }
                    Err(error) => app.say(format!("using CPU viewport: {error}")),
                }
            }
            if let Some(p) = open {
                app.startup_failure = Some(startup_failure);
                app.queue_startup(PathBuf::from(p))?;
            }
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            if !background_capture {
                match native_menu::NativeMenu::install(cc) {
                    Ok(menu) => app.native_menu = Some(menu),
                    Err(error) => app.say(format!("native menu unavailable: {error}")),
                }
            }
            Ok(Box::new(app))
        }),
    )?;
    if let Ok(error) = startup_errors.try_recv() {
        return Err(error.into());
    }
    if capture_window {
        receiver
            .try_recv()
            .map_err(|_| "window closed before screenshot completed")??;
    }
    Ok(())
}

#[cfg(test)]
mod viewport_input_tests {
    use super::{AxmolApp, Path, PathBuf, SidebarPanel};
    use axmol_io::ImportFormat;
    use egui::Key::{ArrowDown, ArrowUp, Enter};

    #[test]
    fn water_show_as_replaces_representations_while_show_remains_additive() {
        use crate::render_data::{Primitive, primitives};

        let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
        app.load_text(
            include_str!("../../axmol-io/tests/fixtures/water-topology.gro"),
            ImportFormat::Gro,
            "waters.gro",
        );
        assert_eq!(app.mol.as_ref().unwrap().bonds.len(), 8);
        let geometry = |app: &AxmolApp| primitives(app.mol.as_ref().unwrap(), &app.style, 0);
        let dots = geometry(&app);
        assert_eq!(dots.len(), 4);

        app.run_command("show sticks, water");
        let additive_sticks = geometry(&app);
        assert!(
            additive_sticks
                .iter()
                .any(|item| matches!(item, Primitive::Cylinder { .. }))
        );
        assert!(additive_sticks.len() > dots.len());
        app.run_command("show lines, water");
        let lines = geometry(&app);
        assert!(lines.len() > additive_sticks.len());
        assert!(lines.iter().any(|item| matches!(item, Primitive::Line(_))));
        app.run_command("as lines, water");
        let replaced_lines = geometry(&app);
        assert!(!replaced_lines.is_empty());
        assert!(
            replaced_lines
                .iter()
                .all(|item| matches!(item, Primitive::Line(_)))
        );
        app.run_command("undo");
        assert_eq!(geometry(&app).len(), lines.len());
        app.run_command("redo");
        assert_eq!(geometry(&app).len(), replaced_lines.len());
        app.run_command("as sticks, water");
        let sticks = geometry(&app);
        assert!(
            sticks
                .iter()
                .any(|item| matches!(item, Primitive::Cylinder { .. }))
        );
        let oxygen_radius = sticks.iter().find_map(|item| match item {
            Primitive::Sphere {
                radius, material, ..
            } if material.slot == 0 => Some(*radius),
            _ => None,
        });
        assert_eq!(
            oxygen_radius.map(f32::to_bits),
            Some(app.style.stick_radius.to_bits())
        );
        app.run_command("hide hydrogens");
        let oxygen_only = geometry(&app);
        assert!(oxygen_only.is_empty());
        app.run_command("hide water");
        assert!(geometry(&app).is_empty());
    }

    #[test]
    fn isolated_water_oxygen_uses_the_regular_unbonded_stick_style() {
        use crate::render_data::{Primitive, primitives};
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
        app.load_text(
            "HETATM    1  O   HOH A   1       1.000   2.000   3.000  1.00 20.00           O\nEND\n",
            ImportFormat::Pdb,
            "water.pdb",
        );
        assert!(app.mol.as_ref().unwrap().bonds.is_empty());
        let geometry = |app: &AxmolApp| primitives(app.mol.as_ref().unwrap(), &app.style, 0);
        assert!(matches!(
            geometry(&app).as_slice(),
            [Primitive::Sphere { radius, .. }]
                if radius.to_bits() == app.style.water_dot_style.radius.to_bits()
        ));
        app.run_command("show lines, water");
        assert!(matches!(
            geometry(&app).as_slice(),
            [Primitive::Sphere { radius, .. }]
                if radius.to_bits() == app.style.water_dot_style.radius.to_bits()
        ));
        app.run_command("as sticks, water");
        assert!(matches!(
            geometry(&app).as_slice(),
            [Primitive::Sphere { radius, .. }]
                if radius.to_bits() == app.style.stick_radius.to_bits()
        ));
        app.run_command("as lines, water");
        assert!(geometry(&app).is_empty());
    }

    #[test]
    fn sidebar_keeps_scene_controls_in_the_requested_panel() {
        let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        let context = egui::Context::default();
        let draw = |app: &mut AxmolApp, native: bool| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200.0, 780.0),
                )),
                ..Default::default()
            };
            let mut output = context.run_ui(input, |ui| {
                if !native {
                    app.fallback_menu(ui);
                }
                app.draw_sidebar(ui);
                app.draw_settings(ui.ctx(), native);
            });
            output.textures_delta.clear();
            output
                .shapes
                .into_iter()
                .filter_map(|shape| match shape.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                    _ => None,
                })
                .collect::<std::collections::HashSet<_>>()
        };
        let initial = draw(&mut app, true);
        assert!(
            SidebarPanel::ALL
                .iter()
                .all(|panel| !initial.contains(panel.title()))
        );
        assert!(initial.contains("command · Tab to complete"));
        assert!(!initial.contains("Mouse"));
        assert!(!initial.contains("AXMol"));
        assert!(!initial.contains("Secondary structure"));
        assert!(initial.iter().all(|line| !line.starts_with("5684 atoms,")));
        for panel in SidebarPanel::ALL {
            app.sidebar_panel = Some(panel);
            draw(&mut app, true);
            let visible = draw(&mut app, true);
            for candidate in SidebarPanel::ALL {
                assert_eq!(visible.contains(candidate.title()), candidate == panel);
            }
            assert_eq!(
                visible.contains("Secondary structure"),
                panel == SidebarPanel::Scene
            );
            assert!(visible.contains("command · Tab to complete"));
        }
        app.sidebar_panel = None;
        let fallback = draw(&mut app, false);
        assert!(fallback.contains("Panels"));
        assert!(!fallback.contains("Mouse"));
        assert!(!fallback.contains("Secondary structure"));
    }

    #[test]
    fn cartoon_panel_commits_the_selected_helix_profile_and_mode() {
        use egui::{Event, FullOutput, Modifiers, PointerButton, Pos2, RawInput, Rect, vec2};

        let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
        app.load_text(
            include_str!("../../axmol-io/tests/fixtures/rcsb/1crn.pdb"),
            ImportFormat::Pdb,
            "1crn.pdb",
        );
        app.run_command("panel representation");
        let context = egui::Context::default();
        context.all_styles_mut(|style| style.animation_time = 0.0);
        let draw = |app: &mut AxmolApp, events| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 780.0))),
                events,
                ..Default::default()
            };
            let mut output = context.run_ui(input, |ui| app.draw_settings(ui.ctx(), true));
            output.textures_delta.clear();
            output
        };
        let label = |output: &FullOutput, name: &str| {
            output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == name => {
                    Some(text.visual_bounding_rect().center())
                }
                _ => None,
            })
        };
        let click = |app: &mut AxmolApp, pos| {
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            draw(app, vec![Event::PointerMoved(pos)]);
            draw(app, vec![button(true)]);
            draw(app, vec![button(false)]);
        };

        draw(&mut app, Vec::new());
        let output = draw(&mut app, Vec::new());
        click(&mut app, label(&output, "Cartoon").unwrap());
        let output = draw(&mut app, Vec::new());
        assert!(label(&output, "Helix style").is_some());
        click(&mut app, label(&output, "Helix arrowheads").unwrap());
        assert!(app.style.representation_styles.cartoon.arrowheads.helices);
        assert!(
            app.log
                .iter()
                .any(|line| line == "> set cartoon_helix_arrows 1")
        );
        let output = draw(&mut app, Vec::new());
        click(&mut app, label(&output, "Oval").unwrap());
        let output = draw(&mut app, Vec::new());
        click(&mut app, label(&output, "Dumbbell").unwrap());
        assert_eq!(
            app.style.representation_styles.cartoon.helix_profile,
            crate::scene::HelixProfile::Dumbbell
        );
        assert!(
            app.log
                .iter()
                .any(|line| line == "> set cartoon_helix_profile dumbbell")
        );
        let output = draw(&mut app, Vec::new());
        click(&mut app, label(&output, "Ribbon").unwrap());
        let output = draw(&mut app, Vec::new());
        assert!(label(&output, "Curved cylinder").is_some());
        click(&mut app, label(&output, "Straight cylinder").unwrap());
        let output = draw(&mut app, Vec::new());
        assert!(label(&output, "Cylinder radius (Å)").is_some());
        assert_eq!(
            app.style.representation_styles.cartoon.helix_cylinder.mode,
            crate::scene::HelixMode::Straight
        );
        assert!(
            app.log
                .iter()
                .any(|line| line == "> set cartoon_cylindrical_helices 2")
        );
    }

    #[derive(Debug)]
    struct DroppedPath(PathBuf);

    impl egui::DroppedFile for DroppedPath {
        fn path(&self) -> &Path {
            &self.0
        }

        fn bytes(&self) -> Result<Vec<u8>, String> {
            std::fs::read(&self.0).map_err(|error| error.to_string())
        }
    }

    fn drop_files_on_viewport(app: &mut AxmolApp, paths: Vec<PathBuf>) {
        let input = egui::RawInput {
            dropped_files: paths
                .into_iter()
                .map(|path| std::sync::Arc::new(DroppedPath(path)) as egui::DroppedFileHandle)
                .collect(),
            ..Default::default()
        };
        egui::Context::default()
            .run_ui(input, |ui| {
                app.open_dropped_files(ui.ctx());
                assert!(ui.ctx().input(|input| input.raw.dropped_files.is_empty()));
            })
            .drop_without_applying_deltas();
    }

    #[test]
    fn dropped_xtc_binds_after_structure_load_and_logs_the_attach_command() {
        let dir = tempfile::tempdir().unwrap();
        let topology = dir.path().join("水体系.gro");
        let trajectory = dir.path().join("water trajectory.XTC");
        std::fs::write(
            &topology,
            include_bytes!("../../axmol-io/tests/fixtures/water-topology.gro"),
        )
        .unwrap();
        std::fs::write(
            &trajectory,
            include_bytes!("../../axmol-io/tests/fixtures/water-trajectory.xtc"),
        )
        .unwrap();
        for separate in [true, false] {
            let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
            if separate {
                drop_files_on_viewport(&mut app, vec![topology.clone()]);
                // Simulate dropping the trajectory before the structure import has finished.
                drop_files_on_viewport(&mut app, vec![trajectory.clone()]);
            } else {
                drop_files_on_viewport(&mut app, vec![trajectory.clone(), topology.clone()]);
            }
            app.wait_for_imports();
            assert_eq!(app.active_structure().unwrap().frame_count(), 3);
            let commands: Vec<_> = app
                .log
                .iter()
                .filter(|line| line.starts_with("> "))
                .collect();
            assert_eq!(
                commands,
                [
                    &format!("> append \"{}\"", topology.display()),
                    &format!("> attach_xtc \"{}\"", trajectory.display()),
                ]
            );
            let mut replay = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
            for command in commands {
                replay.run_command(command);
                replay.wait_for_imports();
            }
            assert_eq!(replay.active_structure().unwrap().frame_count(), 3);
        }
    }

    #[test]
    fn dropped_xtc_preserves_the_scene_after_a_failed_structure_or_count_check() {
        let dir = tempfile::tempdir().unwrap();
        let trajectory = dir.path().join("water.xtc");
        std::fs::write(
            &trajectory,
            include_bytes!("../../axmol-io/tests/fixtures/water-trajectory.xtc"),
        )
        .unwrap();
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
        drop_files_on_viewport(&mut app, vec![trajectory.clone()]);
        app.wait_for_imports();
        assert!(
            app.log
                .last()
                .unwrap()
                .contains("open the matching structure first")
        );

        app.load_text(super::DEMO_PDB, ImportFormat::Pdb, "demo.pdb");
        drop_files_on_viewport(&mut app, vec![trajectory.clone()]);
        app.wait_for_imports();
        assert!(app.log.last().unwrap().contains("topology has 5684"));
        assert_eq!(app.loaded.as_ref().unwrap().name, "demo.pdb");
        assert_eq!(app.active_structure().unwrap().frame_count(), 1);

        app.load_text(
            include_str!("../../axmol-io/tests/fixtures/water-topology.gro"),
            ImportFormat::Gro,
            "old.gro",
        );
        drop_files_on_viewport(&mut app, vec![dir.path().join("missing.gro"), trajectory]);
        app.wait_for_imports();
        assert!(
            app.log
                .last()
                .unwrap()
                .contains("structure in the same drop did not load")
        );
        assert_eq!(app.loaded.as_ref().unwrap().name, "old.gro");
        assert_eq!(app.active_structure().unwrap().frame_count(), 1);
    }

    #[test]
    fn dropped_structures_append_across_batches_and_keep_the_scene() {
        let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing.pdb");
        let first = dir.path().join("带空格 structure.pdb");
        let second = dir.path().join("second.pdb");
        let third = dir.path().join("third.pdb");
        let pdb = include_str!("../../axmol-io/tests/fixtures/rcsb/1crn.pdb");
        std::fs::write(&first, pdb).unwrap();
        std::fs::write(&second, pdb).unwrap();
        std::fs::write(&third, pdb).unwrap();
        let original = app.loaded.as_ref().unwrap().node;
        app.run_command("show spheres");

        drop_files_on_viewport(&mut app, vec![missing.clone()]);
        app.wait_for_imports();
        assert_eq!(app.loaded.as_ref().unwrap().name, "1tii.pdb");
        assert!(app.log.last().unwrap().contains("missing.pdb"));

        drop_files_on_viewport(&mut app, vec![missing, first.clone(), second.clone()]);
        drop_files_on_viewport(&mut app, vec![third.clone()]);
        app.wait_for_imports();
        assert_eq!(app.loaded.as_ref().unwrap().name, "third.pdb");
        let displayed: Vec<_> = app.displayed_objects().collect();
        assert_eq!(displayed.len(), 4);
        let (_, original_view) = displayed
            .iter()
            .find(|(file, _)| file.node == original)
            .unwrap();
        assert!(original_view.style.spheres);
        for path in [first, second, third] {
            assert!(
                app.log
                    .iter()
                    .any(|line| line == &format!("> append \"{}\"", path.display()))
            );
        }
        assert!(app.log.last().unwrap().starts_with("added third.pdb"));

        let fasta = dir.path().join("reference sequence.fasta");
        std::fs::write(&fasta, ">reference\naC-N\n").unwrap();
        drop_files_on_viewport(&mut app, vec![fasta]);
        app.wait_for_imports();
        assert_eq!(app.loaded.as_ref().unwrap().name, "third.pdb");
        assert_eq!(app.other_objects.len(), 3);
        assert!(
            app.log
                .last()
                .unwrap()
                .starts_with("loaded FASTA reference sequence.fasta")
        );
    }

    #[test]
    fn smiles_imports_keep_the_scene_and_reject_invalid_replacements() {
        let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("two records.smi");
        let second = dir.path().join("additional.smiles");
        std::fs::write(&first, "CCO Ethanol\nCC(=O)O Acetic acid\n").unwrap();
        std::fs::write(&second, "C1CCCCC1 Cyclohexane\n").unwrap();

        let input = egui::RawInput {
            dropped_files: vec![std::sync::Arc::new(DroppedPath(first))],
            ..Default::default()
        };
        egui::Context::default()
            .run_ui(input, |ui| app.open_dropped_files(ui.ctx()))
            .drop_without_applying_deltas();
        app.wait_for_imports();
        assert!(app.graph_view.visible);
        assert_eq!(app.loaded.as_ref().unwrap().name, "1tii.pdb");

        app.run_command(&format!("append \"{}\"", second.display()));
        app.wait_for_imports();
        app.run_command("graph hide");
        assert!(!app.graph_view.visible);
        app.run_command("graph record 3");
        assert!(app.graph_view.visible);
        assert!(!app.log.last().unwrap().contains("must be between"));

        app.run_command("open_smiles C1 invalid ring");
        app.wait_for_imports();
        assert!(app.log.last().unwrap().contains("SMILES line 1"));
        app.run_command("graph record 3");
        assert!(!app.log.last().unwrap().contains("must be between"));

        app.run_command(r"open_smiles C/C=C\C 2-butene");
        app.wait_for_imports();
        assert!(
            app.log
                .last()
                .unwrap()
                .contains("1 molecular graph(s), 4 atoms")
        );
        app.run_command("graph record 3");
        assert!(app.log.last().unwrap().contains("must be between 1 and 1"));
        app.run_command("graph clear");
        assert!(!app.graph_view.visible);
        assert_eq!(app.loaded.as_ref().unwrap().name, "1tii.pdb");
    }

    #[test]
    fn inchi_drop_keeps_the_scene_and_mixes_with_smiles() {
        let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ethanol.inchi");
        let ethanol = "InChI=1S/C2H6O/c1-2-3/h3H,2H2,1H3";
        std::fs::write(&path, format!("{ethanol} Ethanol")).unwrap();
        let input = egui::RawInput {
            dropped_files: vec![std::sync::Arc::new(DroppedPath(path.clone()))],
            ..Default::default()
        };
        egui::Context::default()
            .run_ui(input, |ui| app.open_dropped_files(ui.ctx()))
            .drop_without_applying_deltas();
        app.wait_for_imports();
        assert!(app.graph_view.visible);
        assert!(
            app.log
                .last()
                .unwrap()
                .contains("loaded InChI ethanol.inchi")
        );

        app.run_command("open_smiles CC Ethane");
        app.wait_for_imports();
        app.run_command(&format!("append \"{}\"", path.display()));
        app.wait_for_imports();
        assert!(
            app.log
                .last()
                .unwrap()
                .contains("loaded InChI ethanol.inchi")
        );

        app.run_command("open_inchi LFQSCWFLJHTTHZ-UHFFFAOYSA-N");
        app.wait_for_imports();
        assert!(app.log.last().unwrap().contains("InChI line 1"));
        app.run_command("graph record 2");
        assert_eq!(app.log.last().unwrap(), "> graph record 2");
        assert!(app.graph_view.visible);

        app.run_command(&format!("open_inchi {ethanol} Ethanol"));
        app.wait_for_imports();
        assert!(
            app.log
                .last()
                .unwrap()
                .contains("loaded InChI console input")
        );
        app.run_command("graph record 2");
        assert!(app.log.last().unwrap().contains("between 1 and 1"));
        app.run_command("graph hide");
        assert!(!app.graph_view.visible);
        assert_eq!(app.loaded.as_ref().unwrap().name, "1tii.pdb");
    }

    #[test]
    fn console_accepts_and_recalls_commands_at_the_bottom_of_a_small_window() {
        let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        app.log
            .extend((0..80).map(|index| format!("Log line {index}")));
        let context = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(720.0, 480.0));
        let other_field = egui::Id::new("other_input");
        let mut other_input = String::new();
        let mut draw = |events| {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            context
                .run_ui(input, |ui| {
                    app.draw_sidebar(ui);
                    ui.add(egui::TextEdit::singleline(&mut other_input).id(other_field));
                })
                .drop_without_applying_deltas();
            context
                .read_response(egui::Id::new("console_command"))
                .unwrap()
        };
        let response = draw(Vec::new());
        assert!(screen.contains_rect(response.rect));
        assert!(response.rect.bottom() > screen.bottom() - 24.0);
        assert!(response.has_focus());
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        assert!(draw(vec![egui::Event::Text("help".into()), key(Enter)]).has_focus());
        draw(vec![
            egui::Event::Text("projection orthographic".into()),
            key(Enter),
        ]);
        draw(vec![key(ArrowUp)]);
        draw(vec![key(ArrowUp)]);
        draw(vec![key(ArrowUp), key(Enter)]);
        draw(vec![egui::Event::Text("show cartoon".into())]);
        draw(vec![key(ArrowUp)]);
        draw(vec![key(ArrowUp)]);
        draw(vec![key(ArrowDown)]);
        draw(vec![key(ArrowDown), key(Enter)]);
        draw(vec![
            egui::Event::Text("objects".into()),
            egui::Event::Key {
                key: ArrowUp,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::SHIFT,
            },
            key(Enter),
        ]);
        context.memory_mut(|memory| memory.request_focus(other_field));
        assert!(
            !draw(vec![
                egui::Event::Text("other field draft".into()),
                key(ArrowUp)
            ])
            .has_focus()
        );
        assert_eq!(other_input, "other field draft");
        let submitted: Vec<_> = app
            .log
            .iter()
            .filter(|line| line.starts_with("> "))
            .collect();
        assert_eq!(
            submitted,
            [
                "> help",
                "> projection orthographic",
                "> help",
                "> show cartoon",
                "> objects"
            ]
        );
    }

    #[test]
    fn pointer_drag_rotates_the_viewport_in_the_drag_direction() {
        let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        app.mol = None;
        app.cam.set_angles(0.0, 0.0);
        let context = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(300.0, 200.0));
        let start = screen.center();
        let finish = start + egui::vec2(24.0, 17.0);

        let mut draw = |events| {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            context
                .run_ui(input, |ui| app.draw_viewport(ui))
                .drop_without_applying_deltas();
            app.cam
                .project([0.0, 0.0, 10.0], [0.0; 3], 300.0, 200.0)
                .unwrap()
        };
        draw(vec![egui::Event::PointerMoved(start)]);
        let before = draw(vec![egui::Event::PointerButton {
            pos: start,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }]);
        let after = draw(vec![egui::Event::PointerMoved(finish)]);
        assert!(after.x > before.x && after.y > before.y);
        let stationary = draw(Vec::new());
        assert!((stationary.x - after.x).abs() < 1e-4 && (stationary.y - after.y).abs() < 1e-4);
        draw(vec![egui::Event::PointerButton {
            pos: finish,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        let mut commands = app
            .log
            .iter()
            .filter(|line| line.starts_with("> orientation "));
        let command = commands.next().unwrap();
        assert!(commands.next().is_none());
        let mut replay = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        replay.run_command(command);
        assert_eq!(
            app.cam.axes.map(|axis| axis.map(f32::to_bits)),
            replay.cam.axes.map(|axis| axis.map(f32::to_bits))
        );
        assert_eq!(app.cam.pan.map(f32::to_bits), [0; 2]);
    }

    #[test]
    fn right_drag_zooms_and_alt_left_drag_pans() {
        use egui::{Event, Modifiers, PointerButton};

        let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
        let context = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(300.0, 200.0));
        let start = screen.center();
        let end = start + egui::vec2(24.0, 17.0);
        for (button, modifiers) in [
            (PointerButton::Secondary, Modifiers::NONE),
            (PointerButton::Primary, Modifiers::ALT),
        ] {
            let event = |pos, pressed| Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers,
            };
            let mut draw = |events| {
                let input = egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                };
                context
                    .run_ui(input, |ui| app.draw_viewport(ui))
                    .drop_without_applying_deltas();
            };
            draw(vec![Event::PointerMoved(start)]);
            draw(vec![event(start, true)]);
            draw(vec![Event::PointerMoved(end)]);
            draw(vec![event(end, false)]);
        }
        assert!(app.cam.zoom > 1.0);
        assert_eq!(
            app.cam.pan.map(f32::to_bits),
            [24.0_f32, 17.0].map(f32::to_bits)
        );
        let commands: Vec<_> = app
            .log
            .iter()
            .filter(|line| line.starts_with("> "))
            .collect();
        assert_eq!(commands.len(), 2);
        assert!(commands[0].starts_with("> zoom "));
        assert_eq!(commands[1], "> pan 24 17");
    }

    #[test]
    fn middle_drag_pans_the_whole_viewport_and_logs_the_final_offset() {
        use std::sync::Arc;

        let mut app = AxmolApp::new(None, Vec::new(), None, Arc::default());
        app.mol = None;
        let axes = app.cam.axes.map(|axis| axis.map(f32::to_bits));
        let context = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(300.0, 200.0));
        let start = screen.center();
        let finish = start + egui::vec2(24.0, -17.0);
        let press = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let mut draw = |events| {
            let mut input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(2.0);
            context
                .run_ui(input, |ui| app.draw_viewport(ui))
                .drop_without_applying_deltas();
            app.cam.pan.map(f32::to_bits)
        };
        draw(vec![egui::Event::PointerMoved(start)]);
        assert_eq!(draw(vec![press(start, true)]), [0; 2]);
        let midway = draw(vec![egui::Event::PointerMoved(
            start + egui::vec2(12.0, -6.0),
        )]);
        assert_eq!(midway, [24.0_f32, -12.0].map(f32::to_bits));
        let outside = egui::pos2(10.0, -5.0);
        assert_eq!(draw(vec![egui::Event::PointerMoved(outside)]), midway);
        assert_eq!(
            draw(vec![egui::Event::PointerMoved(
                start + egui::vec2(12.0, -6.0)
            )]),
            midway
        );
        let final_pan = draw(vec![
            egui::Event::PointerMoved(finish),
            press(finish, false),
        ]);
        assert_eq!(final_pan, [48.0_f32, -34.0].map(f32::to_bits));
        assert_eq!(axes, app.cam.axes.map(|axis| axis.map(f32::to_bits)));

        let commands: Vec<_> = app
            .log
            .iter()
            .filter(|line| line.starts_with("> "))
            .collect();
        assert_eq!(commands, ["> pan 48 -34"]);
        let mut replay = AxmolApp::new(None, Vec::new(), None, Arc::default());
        replay.run_command(commands[0]);
        replay.run_command("pan NaN 12");
        assert_eq!(final_pan, replay.cam.pan.map(f32::to_bits));
    }

    #[test]
    fn sidebar_and_overlaid_controls_do_not_move_the_viewport_camera() {
        let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        app.mol = None;
        let context = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 600.0));
        let sidebar = egui::pos2(180.0, 300.0);
        let viewport = egui::pos2(390.0, 300.0);
        let settings = egui::Id::new("settings");
        let mut draw = |events| {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            context
                .run_ui(input, |ui| {
                    app.draw_sidebar(ui);
                    egui::CentralPanel::default().show(ui, |ui| app.draw_viewport(ui));
                    egui::Window::new("Settings")
                        .id(settings)
                        .fixed_rect(egui::Rect::from_min_size(
                            egui::pos2(700.0, 140.0),
                            egui::vec2(140.0, 125.0),
                        ))
                        .show(ui.ctx(), |ui| ui.label("Settings panel"));
                })
                .drop_without_applying_deltas();
            (
                app.cam.zoom.to_bits(),
                app.cam.axes.map(|axis| axis.map(f32::to_bits)),
            )
        };
        let moved = egui::Event::PointerMoved;
        let wheel = || egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, 1.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        };
        let press = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };

        draw(Vec::new());
        draw(Vec::new());
        let covered = context
            .memory(|memory| memory.area_rect(settings))
            .unwrap()
            .center();
        assert!(covered.x > viewport.x);
        let initial = draw(vec![moved(sidebar)]);
        assert_eq!(draw(vec![wheel()]), initial);
        assert_eq!(draw(vec![moved(viewport)]), initial);
        assert_eq!(draw(vec![moved(covered), wheel()]), initial);
        assert_eq!(draw(vec![moved(viewport)]), initial);
        let zoomed = draw(vec![wheel()]);
        assert!(f32::from_bits(zoomed.0) > f32::from_bits(initial.0));

        let at_sidebar = draw(vec![moved(sidebar)]);
        draw(vec![press(sidebar, true)]);
        assert_eq!(draw(vec![moved(viewport)]), at_sidebar);
        draw(vec![press(viewport, false)]);
        draw(vec![moved(sidebar)]);
        draw(vec![moved(viewport)]);
        let pressed = draw(vec![press(viewport, true)]);
        let rotated = draw(vec![moved(viewport + egui::vec2(30.0, 8.0))]);
        assert_ne!(rotated.1, pressed.1);
        assert_eq!(draw(vec![moved(sidebar)]).1, rotated.1);
        assert_eq!(draw(vec![moved(viewport)]).1, rotated.1);
        assert_ne!(
            draw(vec![moved(viewport + egui::vec2(15.0, 0.0))]).1,
            rotated.1
        );
        let overlaid = draw(vec![moved(covered)]);
        assert_eq!(
            draw(vec![moved(covered + egui::vec2(10.0, 0.0)), wheel()]),
            overlaid
        );
        draw(vec![press(covered, false)]);
        let mut commands = app.log.iter().filter(|line| line.starts_with("> zoom "));
        let command = commands.next().unwrap();
        assert!(commands.next().is_none());
        let mut replay = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        replay.run_command(command);
        assert_eq!(app.cam.zoom.to_bits(), replay.cam.zoom.to_bits());
    }
}

#[cfg(test)]
mod scalar_color_tests;
