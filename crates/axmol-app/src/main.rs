//! `AXMol` desktop app with an egui shell and a wgpu molecular viewport.
//! Molecule data comes from axmol-core and axmol-io, and selection grammar
//! comes from axmol-select. The CPU rasterizer is available as a fallback.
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

mod appearance;
mod capture;
mod command;
mod console;
mod desktop_scene;
mod dssp_job;
mod elements;
mod export_structure;
mod gpu;
mod measurement;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod native_menu;
mod object_panel;
mod object_tree;
mod playback;
mod raster;
mod render_data;
mod representation;
mod scalar_color;
mod scene;
mod selection;
mod selection_ui;
mod selftest;
mod sequence_panel;
mod session;
mod sheet;
mod surface;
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

use axmol_app::{Document, InstanceKey, ObjectKey};
use axmol_io::{ImportFormat, ImportResult, ImportedStructure, MdcrdBox, TrajectoryFormat};
use axmol_select::parse_selection;

use crate::{
    command::{Color, Command, Selection},
    measurement::Measurement,
    representation::Backbone,
    scalar_color::ScalarField,
    scene::{Camera, Molecule, ProjectionMode, Representation, Style},
    surface::{GAUSSIAN_ISO_RANGE, GAUSSIAN_SCALE_RANGE, SurfaceDrawMode, SurfaceKind},
    view_edit::{History, ViewEdit},
    volume::Volume,
};

const DEMO_PDB: &str = include_str!("../assets/1tii.pdb");
const CAMERA_HELP: [&str; 3] = [
    "zoom [TARGET] | scene fit  fit the visible atoms and keep the camera orientation",
    "orient [TARGET]  fit the visible atoms and align their principal axes",
    "zoom N  replay a zoom scale; TARGET defaults to all and accepts active, sele, a scene name, or #ID",
];

#[derive(Default)]
struct Measure {
    a: Option<usize>,
    b: Option<usize>,
}

struct ViewportDrag {
    button: egui::PointerButton,
    previous: Option<egui::Pos2>,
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

struct AxmolApp {
    mol: Option<Molecule>,
    loaded: Option<LoadedFile>,
    document: Document,
    other_objects: Vec<desktop_scene::ObjectWorkspace>,
    object_tree: object_tree::ObjectTree,
    object_panel: object_panel::ObjectPanel,
    scene_history: object_panel::SceneHistory,
    volume: Option<Volume>,
    style: Style,
    backbone: Option<Result<Backbone, String>>,
    cam: Camera,
    log: Vec<String>,
    console: console::Console,
    input_path: String,
    input_text: String,
    input_name: String,
    measure: Measure,
    named_measurements: BTreeMap<String, Measurement>,
    measure_pick: Option<measurement::PickDraft>,
    measure_name: String,
    measure_kind: measurement::Kind,
    history: History,
    playback: playback::Playback,
    dssp_job: Option<dssp_job::Job>,
    viewport: viewport::Viewport,
    viewport_drag: Option<ViewportDrag>,
    viewport_scrolling: bool,
    pending_orientation: Option<[[f32; 3]; 3]>,
    pending_pan: Option<[f32; 2]>,
    pending_zoom: Option<f32>,
    pending_control: Option<(egui::Id, String)>,
    console_width: Option<f32>,
    shot: Option<PathBuf>,
    commands: VecDeque<String>,
    viewport_exports: Vec<PathBuf>,
    capture: Option<capture::Capture>,
    deadline: Option<capture::Deadline>,
    occluded_frames: Arc<AtomicUsize>,
    batch_result: Option<mpsc::Sender<Result<(), String>>>,
    save_name: String,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    native_menu: Option<native_menu::NativeMenu>,
    sidebar_panel: Option<SidebarPanel>,
    appearance_window: appearance::AppearanceWindow,
    /// Selections the user saved by name (`create sel1, ...`).
    sel_store: selection::SelStore,
    sele: selection_ui::SelectionView,
    sequence_panel: sequence_panel::SequencePanel,
    dirty: bool,
    geometry_dirty: bool,
}

impl AxmolApp {
    fn new(
        shot: Option<PathBuf>,
        commands: Vec<String>,
        batch_result: Option<mpsc::Sender<Result<(), String>>>,
        occluded_frames: Arc<AtomicUsize>,
    ) -> Self {
        let mut app = AxmolApp {
            mol: None,
            loaded: None,
            document: Document::default(),
            other_objects: Vec::new(),
            object_tree: object_tree::ObjectTree::default(),
            object_panel: object_panel::ObjectPanel::default(),
            scene_history: object_panel::SceneHistory::default(),
            volume: None,
            style: {
                let mut style = Style::default();
                appearance::Lighting::Soft.apply(&mut style);
                style
            },
            backbone: None,
            cam: Camera::default(),
            log: vec!["AXMol ready — type a command, press Enter (help for the list)".to_string()],
            console: console::Console::default(),
            input_path: String::new(),
            input_text: String::new(),
            input_name: String::new(),
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            native_menu: None,
            sidebar_panel: None,
            appearance_window: appearance::AppearanceWindow::default(),
            sequence_panel: sequence_panel::SequencePanel::default(),
            measure: Measure::default(),
            named_measurements: BTreeMap::new(),
            measure_pick: None,
            measure_name: String::new(),
            measure_kind: measurement::Kind::default(),
            history: History::default(),
            playback: playback::Playback::default(),
            dssp_job: None,
            viewport: viewport::Viewport::default(),
            viewport_drag: None,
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
            capture: None,
            batch_result,
            save_name: "axmol_view.png".to_string(),
            sel_store: selection::SelStore::default(),
            sele: selection_ui::SelectionView::default(),
            dirty: true,
            geometry_dirty: true,
        };
        app.submit_quiet(Command::demo());
        app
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

    #[cfg(test)]
    fn load_text(&mut self, text: &str, format: ImportFormat, name: &str) {
        self.submit_quiet(Command::LoadText { text, format, name });
    }

    fn load_path(&mut self, path: &Path) -> Result<(), String> {
        if session::is_session_path(path) {
            return self.session_command(session::SessionCommand::Open(path));
        }
        if trajectory_format(path).is_some() {
            return Err("open the matching GRO or PDB, then use Attach trajectory".into());
        }
        if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("dx"))
        {
            let volume =
                Volume::load(path).map_err(|error| format!("{}: {error}", path.display()))?;
            self.say(volume.description());
            self.volume = Some(volume);
            self.fit_volume();
            self.invalidate_geometry();
            if !self.viewport.gpu_enabled() {
                self.say("volume display needs the wgpu viewport");
            }
            return Ok(());
        }
        let result =
            axmol_io::import_file(path).map_err(|error| format!("{}: {error}", path.display()))?;
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("molecule")
            .to_string();
        self.load_result(result, name)
    }

    fn open_dropped_files(&mut self, ctx: &egui::Context) {
        let files = ctx.input_mut(|input| std::mem::take(&mut input.raw.dropped_files));
        let mut opened = false;
        for file in files {
            let path = file.path();
            let command = if opened {
                Command::Append(path)
            } else {
                Command::Load(path)
            };
            self.record_command(&command.console_text(self));
            match self.execute(command) {
                Ok(()) => opened = true,
                Err(error) => self.say(error),
            }
        }
    }

    fn load_result(&mut self, result: ImportResult, name: String) -> Result<(), String> {
        if result
            .structures()
            .first()
            .is_none_or(|structure| structure.frames().is_empty())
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
        self.loaded = Some(file);
        self.activate_record(0, 0)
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
        self.playback.pause();
        if self.loaded.as_ref().and_then(|file| file.active) == Some((record, frame)) {
            return Ok(());
        }
        self.refresh_record(record, frame)
    }

    fn attach_trajectory(&mut self, path: &std::path::Path) -> Result<(), String> {
        let format = trajectory_format(path)
            .ok_or("expected an .xtc, .trr, .dcd, .nc or .mdcrd trajectory")?;
        let verb = match format {
            TrajectoryFormat::Xtc => "attach_xtc",
            TrajectoryFormat::Trr => "attach_trr",
            TrajectoryFormat::Dcd => "attach_dcd",
            TrajectoryFormat::AmberNetcdf => "attach_netcdf",
            TrajectoryFormat::AmberAscii => "attach_mdcrd",
        };
        self.record_command(&format!("{verb} \"{}\"", path.display()));
        self.attach_trajectory_as(path, format, MdcrdBox::Auto)
    }

    fn attach_trajectory_as(
        &mut self,
        path: &std::path::Path,
        format: TrajectoryFormat,
        box_mode: MdcrdBox,
    ) -> Result<(), String> {
        let file = self
            .loaded
            .as_mut()
            .ok_or("open the matching GRO or PDB first")?;
        let (record, _) = file.active.ok_or("no active topology")?;
        if file.session.is_some() {
            return Err(format!(
                "open the original GRO or PDB to bind {format} by source atom order"
            ));
        }
        let first = if format == TrajectoryFormat::AmberAscii {
            file.result.attach_indexed_mdcrd(record, path, box_mode)
        } else {
            file.result.attach_indexed_trajectory(record, path, format)
        }
        .map_err(|error| error.to_string())?;
        let structure = &file.result.structures()[record];
        let count = structure.frame_count();
        let notes = structure
            .trajectory_source()
            .map_or_else(Vec::new, |source| source.notes().to_vec());
        self.playback.pause();
        self.apply_record_frame(record, 0, first, true)?;
        self.say(format!(
            "attached {format} {} by source atom order ({count} frames)",
            path.display()
        ));
        for note in notes {
            self.say(note);
        }
        Ok(())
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

    fn refresh_record(&mut self, record: usize, frame: usize) -> Result<(), String> {
        let file = self.loaded.as_ref().ok_or("load a molecule first")?;
        let structures = file.result.structures();
        let structure = structures
            .get(record)
            .ok_or_else(|| format!("record must be 1–{}", structures.len()))?;
        let data = structure
            .load_frame(frame)
            .map_err(|error| error.to_string())?;
        self.apply_record_frame(record, frame, data, true)
    }

    fn apply_record_frame(
        &mut self,
        record: usize,
        frame: usize,
        data: Arc<axmol_core::CoordinateFrame>,
        announce: bool,
    ) -> Result<(), String> {
        let file = self.loaded.as_mut().ok_or("load a molecule first")?;
        let structures = file.result.structures();
        let structure = &structures[record];
        let frames = structure.frame_count();
        let (object, _) = file.identities[record].ok_or("record has no coordinate frame")?;
        let name = LoadedFile::molecule_name(structure, &file.name);
        let mut molecule = Molecule::from_frame(structure, Some(&data), name);
        molecule.highlight_selection = self.sele.highlight;
        self.document
            .set_object_frame(object, data)
            .map_err(|error| error.to_string())?;
        self.measure_pick = None;
        let same_record = file.active.is_some_and(|(previous, _)| previous == record);
        if same_record && let Some(previous) = self.mol.take() {
            molecule.color = previous.color;
            molecule.explicit_color = previous.explicit_color;
            molecule.visible = previous.visible;
            molecule.selected = previous.selected;
            molecule.representation_masks = previous.representation_masks;
        } else {
            if self.other_objects.is_empty() {
                self.cam.fit(molecule.radius);
            }
            self.sel_store = selection::SelStore::default();
            self.measure = Measure::default();
            self.named_measurements.clear();
            self.history = History::default();
        }
        let message = announce.then(|| {
            format!(
                "loaded {name}: record {}/{}, frame {}/{frames} | {}",
                record + 1,
                structures.len(),
                frame + 1,
                molecule.selection_report(),
            )
        });
        file.active = Some((record, frame));
        self.mol = Some(molecule);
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
                    molecule.representation_masks[kind as usize] = None;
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
                    .prefix("Record ")
                    .suffix(format!(" / {}", structures.len())),
            )
        });
        let frame_control = (structure.frame_count() > 1).then(|| {
            ui.add(
                egui::DragValue::new(&mut frame_number)
                    .range(1..=structure.frame_count())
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
            let number = number.to_string();
            match self.handle_record_command(verb, Some(&number)) {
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
        let prev = mol.selected.clone();
        let n = prev.iter().filter(|b| **b).count();
        self.sel_store.define("sel", prev.clone());
        if n > 0 {
            self.sel_store.define("previous", prev);
        }
    }

    fn select_expr(&mut self, expr: &str) -> Result<(), String> {
        if self.mol.is_none() {
            return Err("load a molecule first".into());
        }
        // Normalise the PyMOL shorthand the crate's grammar does not spell out:
        // `elem` → `element`, `/C` → `chain C`, `.12` → `resi 12`.
        let text = normalize_selection(expr);
        let prior = ["sel", "previous"].map(|name| self.sel_store.get(name).cloned());
        self.refresh_sel();
        let result = if let Ok(parsed) = parse_selection(&text) {
            let mol = self.mol.as_mut().ok_or("load a molecule first")?;
            let mask = selection::eval(mol, &self.sel_store, &parsed);
            let n = mask.iter().filter(|b| **b).count();
            mol.set_selection(mask);
            self.say(format!("selected {n} atoms  ({})", text.trim()));
            self.invalidate_geometry();
            Ok(())
        } else {
            // Last resort: treat the line as a list of keyword atoms.
            let words: Vec<&str> = expr.split_whitespace().collect();
            if words.is_empty() {
                Err("usage: select <expr>   (help)".into())
            } else {
                self.select_words(&words)
            }
        };
        if result.is_err() {
            for (name, mask) in ["sel", "previous"].into_iter().zip(prior) {
                if let Some(mask) = mask {
                    self.sel_store.define(name, mask);
                } else {
                    self.sel_store.named.remove(name);
                }
            }
        }
        result
    }

    fn select_words(&mut self, words: &[&str]) -> Result<(), String> {
        // PyMOL-style atoms: [selection and|or|not] [sele] [atom...]
        // Keywords: /chain | .resi | elem X | element X | name X | resi a-b |
        // protein | polymer | organic | het | solvent | water | all | none
        let mut mask: Option<Vec<bool>> = None;
        let mut negate = false;
        let mut i = 0usize;
        while i < words.len() {
            let w = words[i];
            let lw = w.to_ascii_lowercase();
            let (op, neg): (Option<&str>, bool) = match lw.as_str() {
                "and" => (Some("and"), false),
                "or" => (Some("or"), false),
                "not" => (None, true),
                _ => (None, false),
            };
            if let Some(o) = op {
                i += 1;
                if i < words.len() {
                    let m = self.select_atom_mask(&mut i, words)?;
                    mask = Some(match (mask, o) {
                        (Some(a), "and") => a.into_iter().zip(m).map(|(x, y)| x && y).collect(),
                        (Some(a), "or") => a.into_iter().zip(m).map(|(x, y)| x || y).collect(),
                        _ => m,
                    });
                }
                continue;
            }
            if neg {
                negate = !negate;
                i += 1;
                continue;
            }
            let m = self.select_atom_mask(&mut i, words)?;
            mask = Some(match mask {
                None => m,
                Some(a) => a.into_iter().zip(m).map(|(x, y)| x && y).collect(),
            });
        }
        let mut mask = mask.ok_or("nothing selected")?;
        if negate {
            for v in &mut mask {
                *v = !*v;
            }
        }
        let n = mask.iter().filter(|b| **b).count();
        if let Some(mol) = self.mol.as_mut() {
            mol.set_selection(mask);
        }
        self.say(format!("selected {n} atoms"));
        self.invalidate_geometry();
        Ok(())
    }

    /// Parses one simple atom mask starting at `*cursor`, advancing it.
    fn select_atom_mask(&self, cursor: &mut usize, words: &[&str]) -> Result<Vec<bool>, String> {
        let mol = self.mol.as_ref().ok_or("load a molecule first")?;
        let n = mol.atoms.len();
        let w = words.get(*cursor).copied().unwrap_or("all");
        let lw = w.to_ascii_lowercase();
        *cursor += 1;
        let out = if let Some(rest) = w.strip_prefix('/') {
            let mut out = vec![false; n];
            let want = rest.to_ascii_uppercase();
            for (i, a) in mol.atoms.iter().enumerate() {
                if a.chain.to_ascii_uppercase().to_string() == want {
                    out[i] = true;
                }
            }
            out
        } else if lw == "elem" || lw == "element" {
            let sym = words.get(*cursor).copied().unwrap_or("");
            *cursor += 1;
            let mut out = vec![false; n];
            for (i, a) in mol.atoms.iter().enumerate() {
                if a.symbol.eq_ignore_ascii_case(sym) {
                    out[i] = true;
                }
            }
            out
        } else if lw == "name" {
            let nm = words.get(*cursor).copied().unwrap_or("");
            *cursor += 1;
            let mut out = vec![false; n];
            for (i, a) in mol.atoms.iter().enumerate() {
                if a.name.eq_ignore_ascii_case(nm) {
                    out[i] = true;
                }
            }
            out
        } else if lw == "resi" {
            let spec = words.get(*cursor).copied().unwrap_or("");
            *cursor += 1;
            let mut out = vec![false; n];
            let mut lo = i32::MIN;
            let mut hi = i32::MAX;
            let spec = spec.strip_prefix('=').unwrap_or(spec);
            if let Some((a, b)) = spec.split_once('-') {
                lo = a.parse().unwrap_or(lo);
                hi = b.parse().unwrap_or(hi);
            } else if let Ok(v) = spec.parse::<i32>() {
                lo = v;
                hi = v;
            }
            for (i, atom) in mol.atoms.iter().enumerate() {
                if atom.residue >= lo && atom.residue <= hi {
                    out[i] = true;
                }
            }
            out
        } else if lw == "all" {
            vec![true; n]
        } else if lw == "none" {
            vec![false; n]
        } else if selection::is_keyword(&lw) {
            // One definition lives in selection.rs (both here and in the crate's
            // `Named` path), so the word means the same thing either way.
            selection::keyword_mask(mol, lw.as_str())
        } else {
            // Try the crate's grammar; fall back to a named selection.
            let mut rest = vec![w];
            for x in words.iter().skip(*cursor) {
                rest.push(x);
            }
            let expr = rest.join(" ");
            *cursor = words.len();
            match parse_selection(&expr) {
                Ok(parsed) => selection::eval(mol, &self.sel_store, &parsed),
                Err(_) => {
                    if let Some(m) = self.sel_store.get(&expr)
                        && m.len() == n
                    {
                        m.clone()
                    } else {
                        return Err(format!("cannot select {expr}"));
                    }
                }
            }
        };
        Ok(out)
    }

    fn display_command(&mut self, show: bool, args: &str) -> Result<(), String> {
        let (name, scope) = args.split_once(',').map_or((args, None), |(name, scope)| {
            (name.trim(), Some(scope.trim()))
        });
        let name = name.trim().to_ascii_lowercase();
        if let Some(kind) = Representation::ALL
            .into_iter()
            .find(|kind| kind.name() == name)
        {
            if scope.is_some_and(selection_ui::is_sele) {
                return self.execute(Command::Select(Selection::Display(kind, show)));
            }
            let mask = if let Some(scope) = scope {
                let mol = self.mol.as_ref().ok_or("load a molecule first")?;
                if scope.is_empty() {
                    return Err(format!("usage: show|hide {}, <selection>", kind.name()));
                }
                let expr =
                    parse_selection(&normalize_selection(scope)).map_err(|e| e.to_string())?;
                let mut mask = selection::eval(mol, &self.sel_store, &expr);
                if !mask.iter().any(|&selected| selected) {
                    return Err(format!("selection matches no atoms: {scope}"));
                }
                if kind.is_backbone() {
                    selection::expand_residues(mol, &mut mask);
                }
                Some(mask)
            } else {
                None
            };
            self.edit_view(ViewEdit::Representations {
                kinds: std::slice::from_ref(&kind),
                show,
                scope: mask.as_deref(),
            })?;
        } else if name == "everything" && !show && scope.is_none() {
            self.edit_view(ViewEdit::Representations {
                kinds: &Representation::ALL,
                show: false,
                scope: None,
            })?;
        } else if scope.is_some() {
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
        if self.backbone.is_some() || !self.viewport.gpu_enabled() {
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
            let backbone =
                Backbone::build_frame(structure, frame, data, mol, self.dssp_assignment());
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
        if let Some(command) = Command::parse(&normalized_command, line[cmd.len()..].trim()) {
            match command {
                Ok(command) => self.submit_quiet(command),
                Err(error) => self.say(error),
            }
            return;
        }
        match normalized_command.as_str() {
            "show" | "hide" => {
                if let Err(error) =
                    self.display_command(cmd.eq_ignore_ascii_case("show"), &args.join(" "))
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
            "angle" | "dihedral" | "measure" | "undo" => {
                if let Err(error) = self.measurement_command(cmd, &args) {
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
            "create" => {
                // create NAME, <expr>  — remember a selection by name
                let joined = args.join(" ");
                let Some(spec) = joined.split_once(',') else {
                    self.say("usage: create <name>, <selection>");
                    return;
                };
                let name = spec.0.trim().to_string();
                let expr = spec.1.trim().to_string();
                if name.is_empty() || expr.is_empty() {
                    self.say("usage: create <name>, <selection>");
                    return;
                }
                if selection_ui::is_sele(&name) {
                    self.say("sele is the current selection; use select sele, <expression>");
                    return;
                }
                if let Some(mol) = self.mol.clone() {
                    let text = normalize_selection(&expr);
                    self.refresh_sel();
                    let mask = match parse_selection(&text) {
                        Ok(p) => selection::eval(&mol, &self.sel_store, &p),
                        Err(_) => vec![false; mol.atoms.len()],
                    };
                    let n = mask.iter().filter(|b| **b).count();
                    self.sel_store.define(&name, mask);
                    self.say(format!("created {name}: {n} atoms"));
                }
            }
            "set" => self.set_setting(&args),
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
                let presets: &[(&str, f32, f32)] = &[
                    ("front", 0.0, 0.0),
                    ("rear", std::f32::consts::PI, 0.0),
                    ("right", std::f32::consts::FRAC_PI_2, 0.0),
                    ("left", -std::f32::consts::FRAC_PI_2, 0.0),
                    ("top", 0.0, std::f32::consts::FRAC_PI_2),
                    ("bottom", 0.0, -std::f32::consts::FRAC_PI_2),
                ];
                if dir.is_empty() {
                    self.cam.pan = [0.0, 0.0];
                } else if let Some(&(_, y, p)) = presets.iter().find(|(k, _, _)| *k == dir) {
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
                let path = line[cmd.len()..].trim();
                let p = if path.is_empty() {
                    "axmol_view.png"
                } else {
                    path.strip_prefix('"')
                        .and_then(|p| p.strip_suffix('"'))
                        .unwrap_or(path)
                };
                self.save_viewport_png(p);
            }
            "export_structure" => {
                let message = self
                    .export_structure(line[cmd.len()..].trim())
                    .unwrap_or_else(|error| format!("structure export failed: {error}"));
                self.say(message);
            }
            "clear" => self.log.clear(),
            "delete" | "remove" => {
                if args.is_empty() {
                    self.playback.pause();
                    self.mol = None;
                    self.loaded = None;
                    self.document = Document::default();
                    self.other_objects.clear();
                    self.replace_object_tree(object_tree::ObjectTree::default());
                    self.backbone = None;
                    self.sel_store = selection::SelStore::default();
                    self.measure = Measure::default();
                    self.clear_measurement_workspace();
                    self.invalidate_geometry();
                }
            }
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
            "help" if args == ["scene"] => self.scene_help(),
            "help" if args == ["select"] || args == ["sele"] => self.sele_help(),
            "help"
                if matches!(
                    args.as_slice(),
                    ["appearance" | "lighting" | "background" | "bg_color"]
                ) =>
            {
                for line in appearance::HELP {
                    self.say(line);
                }
            }
            "help" if args.as_slice() == ["sequence"] => self.say(sequence_panel::HELP),
            "help" if matches!(args.as_slice(), ["zoom" | "orient"]) => {
                for line in CAMERA_HELP {
                    self.say(line);
                }
            }
            "help" => {
                for h in [
                    "select <expr>    e.g. select elem C, chain A, resi 10-20",
                    "                 within 4 of sel / chain A around 5 / byres name CA",
                    "create N,EXPR    save a selection under a name; select N",
                    "unselect|invert  selection / help select for mouse selection and sele",
                    "dist A B | angle A B C | dihedral A B C D   atom indices start at 0",
                    "measure NAME distance|angle|dihedral A B [C D]",
                    "measure kind distance|angle|dihedral | measure pick NAME KIND | measure point N",
                    "measure clear    clear the temporary distance overlay",
                    "measure list | measure cancel | measure delete NAME | undo",
                    "show|hide X      sticks / spheres / lines / cartoon / ribbon / putty / surface / water_dots",
                    "show X, expr     display on a selection (e.g. chain A or ligand)",
                    "hide everything  disable the display representations",
                    "projection [perspective|orthographic]  camera projection",
                    "orientation RX RY RZ UX UY UZ BX BY BZ  camera axes",
                    "pan X Y          absolute viewport offset in pixels (right and down positive)",
                    CAMERA_HELP[0],
                    CAMERA_HELP[1],
                    CAMERA_HELP[2],
                    "console width N | sequence height N | scene panel width N",
                    "panel scene|representation|measurements|load|hide",
                    "import_text FORMAT [\"name\",\"contents\"]",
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
                    "play [FPS] | pause [FRAME]   play the trajectory or stop on a frame",
                    appearance::WINDOW_HELP,
                    sequence_panel::HELP,
                    "lighting [soft|classic|flat]  change viewport lighting",
                    "background [COLOR|#RRGGBB|R G B]  change viewport background",
                    "Tab in the command box completes common commands and arguments",
                    "set NAME VALUE   stick_radius sphere_scale line_width",
                    "                 surface_spacing (0.25–1.0 Å)",
                    "                 surface_opacity (0.05–1.0), surface_dot_spacing (0.5–4.0 Å)",
                    "                 ambient direct reflect power specular shininess fov",
                    "surface_mode     vdw / sas / ses / gaussian (SAS and SES probe radius 1.4 Å)",
                    "set gaussian_radius_scale (0.25–1.0), gaussian_isovalue (0.05–0.95)",
                    "surface_display  solid / wireframe / dots",
                    "open FILE        load a structure, .axmol session or OpenDX map (.dx)",
                    "append FILE      add a structure to the current viewport",
                    "scene list       list groups and objects; help scene shows all scene commands",
                    "objects          list displayed objects and their instance IDs",
                    "object N         make the displayed object with ID N active",
                    "                 .gz is supported for structure files",
                    "save_session [--external-xtc] FILE.axmol / open_session FILE.axmol",
                    "record N        choose a molecular record; frame N chooses a model",
                    "properties      show SDF data fields; atoms lists source atom fields",
                    "save FILE.png    write the viewport to a PNG",
                    export_structure::EXPORT_STRUCTURE_USAGE,
                    export_structure::EXPORT_RECORDS_USAGE,
                    "view DIR|centre  front/rear/left/right/top/bottom; centre recentres",
                    "reset zoom N     camera;   log   print the log;   clear   help",
                    "values           mechanics.json rows vs this build's numbers",
                    "selftest         measure every mechanics.json row now",
                ] {
                    self.say(h);
                }
            }
            other => self.say(format!("unknown command: {other} (help)")),
        }
    }

    fn import_console_text(&mut self, args: &str) -> Result<(), String> {
        let (format, payload) = args
            .split_once(char::is_whitespace)
            .ok_or("usage: import_text FORMAT [\"name\",\"contents\"]")?;
        let format = match format.to_ascii_lowercase().as_str() {
            "pdb" => ImportFormat::Pdb,
            "mmcif" => ImportFormat::Mmcif,
            "mol" => ImportFormat::Mol,
            "sdf" => ImportFormat::Sdf,
            "mol2" => ImportFormat::Mol2,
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
        if self
            .pending_control
            .as_ref()
            .is_some_and(|(id, _)| *id != response.id)
        {
            self.flush_control_command();
        }
        self.pending_control = Some((response.id, command));
        if !response.ctx.input(|input| input.pointer.any_down()) {
            self.flush_control_command();
        }
    }

    fn flush_control_command(&mut self) {
        if let Some((_, command)) = self.pending_control.take() {
            self.echo_command(&command);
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
        let molecule = self.mol.as_mut().ok_or("load a molecule first")?;
        let applied = field
            .apply_frame(molecule, &file.result.structures()[record], data, limits)
            .map_err(|error| format!("color {}: {error}", field.name()))?;
        self.invalidate_geometry();
        self.say(format!(
            "colored {} atoms by {} ({} to {})",
            applied.count,
            field.label(),
            applied.min,
            applied.max,
        ));
        Ok(())
    }

    fn set_setting(&mut self, args: &[&str]) {
        let (Some(name), Some(value)) = (args.first(), args.get(1)) else {
            self.say("usage: set <name> <value>");
            return;
        };
        let Some(v) = value.parse::<f32>().ok().filter(|v| v.is_finite()) else {
            self.say(format!("set {name}: expected a finite number"));
            return;
        };
        self.apply_setting(name, v, true);
    }

    fn apply_setting(&mut self, name: &str, v: f32, report: bool) {
        if self.set_surface_geometry_setting(name, v, report) {
            return;
        }
        if let Some(appearance) = appearance::Appearance::setting(name, v) {
            self.submit_quiet(Command::Appearance(appearance));
            if report {
                self.say(format!("set {name} = {v}"));
            }
            return;
        }
        let known = match name {
            "stick_radius" => {
                self.style.stick_radius = v;
                true
            }
            "sphere_scale" => {
                self.style.sphere_scale = v;
                true
            }
            "line_width" => {
                self.style.line_width = v;
                true
            }
            "power" => {
                self.style.power = v;
                true
            }
            "fov" => {
                self.cam.fov_deg = v.clamp(1.0, 120.0);
                true
            }
            "surface_opacity" => {
                if !(0.05..=1.0).contains(&v) {
                    self.say("set surface_opacity: expected 0.05..=1.0");
                    return;
                }
                if v < 1.0 && self.viewport.supports_surface_transparency() == Some(false) {
                    self.say("surface transparency is unavailable on the active GPU adapter");
                    return;
                }
                self.style.surface_opacity = v;
                true
            }
            _ => false,
        };
        if known {
            if report {
                self.say(format!("set {name} = {v}"));
            }
            if matches!(name, "stick_radius" | "sphere_scale" | "line_width") {
                self.invalidate_geometry();
            } else {
                self.dirty = true;
            }
        } else {
            self.say(format!("unknown setting: {name}"));
        }
    }

    fn set_surface_geometry_setting(&mut self, name: &str, value: f32, report: bool) -> bool {
        let (setting, range, expected) = match name {
            "surface_spacing" => (&mut self.style.surface_spacing, 0.25..=1.0, "0.25..=1.0 Å"),
            "surface_dot_spacing" => (
                &mut self.style.surface_dot_spacing,
                0.5..=4.0,
                "0.5..=4.0 Å",
            ),
            "gaussian_radius_scale" => (
                &mut self.style.gaussian_radius_scale,
                GAUSSIAN_SCALE_RANGE,
                "0.25..=1.0",
            ),
            "gaussian_isovalue" => (
                &mut self.style.gaussian_isovalue,
                GAUSSIAN_ISO_RANGE,
                "0.05..=0.95",
            ),
            _ => return false,
        };
        if range.contains(&value) {
            *setting = value;
            if report {
                self.say(format!("set {name} = {value}"));
            }
            self.invalidate_geometry();
        } else {
            self.say(format!("set {name}: expected {expected}"));
        }
        true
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
        let transparency_supported = self.viewport.supports_surface_transparency();
        self.setting_slider(
            ui,
            "surface_opacity",
            self.style.surface_opacity,
            0.05..=1.0,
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
        let response = ui.add_enabled(enabled, egui::Slider::new(&mut value, range).text(label));
        if response.changed() {
            self.apply_setting(setting, value, false);
            self.log_control(&response, format!("set {setting} {value}"));
        }
    }

    fn selection_projection_controls(&mut self, ui: &mut egui::Ui) {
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
        egui::ComboBox::from_label("Projection")
            .selected_text(self.cam.projection.name())
            .show_ui(ui, |ui| {
                for mode in [ProjectionMode::Perspective, ProjectionMode::Orthographic] {
                    if ui
                        .selectable_label(self.cam.projection == mode, mode.name())
                        .clicked()
                    {
                        self.submit(Command::Projection(mode));
                    }
                }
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
        self.surface_type_control(ui);
        self.setting_slider(
            ui,
            "stick_radius",
            self.style.stick_radius,
            0.01..=1.5,
            "stick_radius",
            true,
        );
        self.setting_slider(
            ui,
            "sphere_scale",
            self.style.sphere_scale,
            0.05..=3.0,
            "sphere_scale",
            true,
        );
        self.setting_slider(
            ui,
            "line_width",
            self.style.line_width,
            0.5..=8.0,
            "line_width",
            true,
        );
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
            if let Some(molecule) = &self.mol {
                let additional: Vec<_> = self
                    .other_objects
                    .iter()
                    .filter(|entry| self.object_tree.visible(entry.file.node))
                    .map(desktop_scene::ObjectWorkspace::render_object)
                    .collect();
                let frame = viewport::Frame {
                    molecule,
                    active_visible,
                    camera: &self.cam,
                    style: &self.style,
                    size: layout.size,
                    overlay: overlay.as_ref(),
                    volume: self.volume.as_ref(),
                    additional: &additional,
                    backbone: self
                        .backbone
                        .as_ref()
                        .and_then(|result| result.as_ref().ok()),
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

        let (redraw, surface_issue) = self
            .viewport
            .poll_surface(ui.ctx(), self.style.surface_spacing);
        self.dirty |= redraw;
        if let Some(issue) = surface_issue {
            self.say(issue);
        }

        self.viewport
            .paint(ui.painter(), rect, self.style.background);
        self.paint_object_labels(
            &ui.painter().with_clip_rect(visible_rect),
            rect,
            [w, h],
            scale,
        );
        self.paint_selection_labels(
            &ui.painter().with_clip_rect(visible_rect),
            rect,
            [w, h],
            scale,
        );
        if active_visible {
            self.paint_named_measurements(&ui.painter().with_clip_rect(rect), rect, w, h, scale);
        }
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

        if pointer_on_viewport
            && resp.clicked_by(egui::PointerButton::Primary)
            && let Some(pos) = resp.interact_pointer_pos()
            && let Some(pick) = self.viewport.click(layout, pos)
        {
            self.on_pick(pick, w, h);
        }
        while let Some(pick) = self.viewport.poll_pick(ui.ctx()) {
            self.on_pick(pick, w, h);
        }
        let visible = capture::pixel_bounds(visible_rect, scale);
        if let Some(request) = &mut self.capture {
            request.update(ui.ctx(), visible);
        } else if !redraw
            && !self.sele.needs_redraw
            && !self.viewport.surface_status_pending()
            && !self.dssp_pending()
            && (!self.viewport_exports.is_empty()
                || (self.shot.is_some() && self.commands.is_empty() && !self.playback.is_playing()))
        {
            let window = if self.commands.is_empty() && !self.playback.is_playing() {
                self.shot.take()
            } else {
                None
            };
            self.capture = Some(capture::Capture::request(
                ui.ctx(),
                visible,
                std::mem::take(&mut self.viewport_exports),
                window,
            ));
            self.deadline = Some(capture::Deadline::new(
                self.occluded_frames.load(Ordering::Relaxed),
            ));
        }
        if self.dirty || self.sele.needs_redraw {
            ui.ctx().request_repaint();
        } else if self.capture.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(30));
        }
    }

    fn move_viewport_camera(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        visible_rect: egui::Rect,
        pointer_on_viewport: bool,
    ) {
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
        self.move_viewport_drag(ui, response, visible_rect, pointer_on_viewport);

        // egui smooths wheel input over several frames. Do not pick up a tail from the log
        // after the pointer moves into the viewport.
        self.viewport_scrolling = pointer_on_viewport && (wheel_moved || self.viewport_scrolling);
        let scrolling =
            self.viewport_scrolling && response.hovered() && scroll.abs() > f32::EPSILON;
        if scrolling {
            let zoom = (self.cam.zoom * (1.0 + scroll * 0.002)).clamp(0.05, 50.0);
            if zoom.to_bits() != self.cam.zoom.to_bits() {
                self.cam.zoom = zoom;
                self.pending_zoom = Some(zoom);
                self.dirty = true;
            }
        }
        self.finish_camera_gestures(self.viewport_drag.is_some(), scrolling);
        if self.pending_zoom.is_some() {
            ui.ctx().request_repaint();
        }
    }

    fn move_viewport_drag(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        visible_rect: egui::Rect,
        pointer_on_viewport: bool,
    ) {
        use egui::PointerButton::{Primary, Secondary};

        let pointer = response
            .interact_pointer_pos()
            .filter(|_| pointer_on_viewport);
        if let Some(button) = [Secondary, Primary]
            .into_iter()
            .find(|&button| response.drag_started_by(button))
        {
            // Include movement before egui distinguished a drag from a click.
            let previous = pointer
                .zip(response.total_drag_delta())
                .map(|(pos, delta)| pos - delta);
            self.viewport_drag = Some(ViewportDrag { button, previous });
        }
        let Some(drag) = self.viewport_drag.as_mut() else {
            return;
        };
        let button = drag.button;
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
        if button == Secondary {
            let delta = (pointer - previous) * ui.pixels_per_point();
            let offset = [self.cam.pan[0] + delta.x, self.cam.pan[1] + delta.y];
            if self.execute(Command::Pan(offset)).is_ok() {
                self.pending_pan = Some(offset);
            }
        } else {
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
                "surface pick: {primitive} at ({x:.3}, {y:.3}, {z:.3}) Å, atom {label}"
            ));
        }
        if self.measure_pick.is_some() {
            if self.loaded.as_ref().and_then(LoadedFile::identity) == Some((object, instance)) {
                self.record_command(&format!("measure point {}", hit.slot));
                self.pick_measurement_atom(hit.slot, &label);
            } else {
                self.say(format!(
                    "measurement uses the active object; picked {label}"
                ));
            }
            return;
        }
        self.submit(Command::Select(Selection::Toggle(hit.identity)));
        self.say(format!("pick: {label}"));
    }

    fn save_viewport_png(&mut self, path: impl AsRef<Path>) {
        self.viewport_exports.push(path.as_ref().to_path_buf());
        if !self.dssp_pending() {
            self.start_capture_deadline();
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

/// Named colours accepted by `color <name>`, from the target's own palette
/// built by `ColorReset` @0x11be04 (176 name sites, 149 of them with a full
/// RGB triple recovered instruction by instruction - see MECHANICS.md section 6
/// and `tools/named_colors.tsv`). Evidence
/// `ev_8aa7caf423e70a78c742f77759382a01fd536f74bac0f878a43d99f5f5c7fc7b`;
/// label: observed. The earlier hand-written guesses are gone; only the two
/// convenience aliases below are ours.
fn named_color(name: &str) -> Option<[f32; 3]> {
    let c = name.to_ascii_lowercase();
    match c.as_str() {
        "sel" | "selection" => return Some([0.9, 0.9, 0.25]),
        _ => {}
    }
    elements::named_color(&c)
}

/// Normalises `PyMOL` selection shorthand into the grammar the crate parses:
/// `elem` → `element`, `/C` → `chain C`, `.12` / `.10-20` → `resi …`.
fn normalize_selection(expr: &str) -> String {
    let mut out = String::with_capacity(expr.len() + 8);
    // PyMOL lets you omit the subject of a distance predicate: `within 4 of
    // chain A` means `all within 4 of chain A`. The crate's grammar requires
    // one, so supply it.
    let lower = expr.trim_start().to_ascii_lowercase();
    // Only `within` takes an omitted subject; the crate (like PyMOL) parses
    // `around` as a postfix operator: `chain A around 5`.
    let implicit = lower.starts_with("within ") || lower.starts_with("not within ");
    if implicit && !lower.starts_with("all ") {
        out.push_str("all");
    }
    for tok in expr.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        let lower = tok.to_ascii_lowercase();
        if lower == "elem" {
            out.push_str("element");
        } else if let Some(rest) = tok.strip_prefix('/') {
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
        if let Some(request) = &self.capture
            && let Some(frame) = request.image(ctx)
        {
            let result = request.save(&frame).map_err(|e| e.to_string());
            let final_window = request.window_path.is_some();
            if result.is_ok() {
                for path in request.viewport_paths.iter().chain(&request.window_path) {
                    eprintln!("wrote {}", path.display());
                }
                if let Some(path) = request.viewport_paths.last() {
                    self.say(format!("saved PNG → {}", path.display()));
                }
            }
            self.capture = None;
            self.finish_capture(ctx, result, final_window);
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

        // Run scripts in order and present each saved state before the next command.
        if self.capture.is_none() && self.viewport_exports.is_empty() {
            self.tick_playback(ctx);
        }
        self.update_dssp();
        while self.capture.is_none()
            && self.viewport_exports.is_empty()
            && !self.playback.is_playing()
            && !self.dssp_pending()
        {
            if self.viewport.aspect_ratio().is_none()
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
            self.run_command(&command);
            self.update_dssp();
            if self.playback.is_playing() {
                ctx.request_repaint();
            }
        }
        if self.dssp_job.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(20));
        }
        if self.deadline.is_some()
            || (!self.dssp_pending()
                && (!self.viewport_exports.is_empty()
                    || (self.shot.is_some() && !self.playback.is_playing())))
        {
            self.start_capture_deadline();
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let native = self.has_native_menu();
        if !native {
            self.fallback_menu(ui);
        }
        self.draw_sidebar(ui);
        self.draw_object_panel(ui);

        self.draw_appearance_window(ui.ctx());
        self.draw_sequence_panel(ui);
        egui::CentralPanel::default().show(ui, |ui| self.draw_viewport(ui));
        self.draw_settings(ui.ctx(), native);
        if !ui.input(|input| input.pointer.any_down()) {
            self.flush_control_command();
        }
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        if let Some(menu) = &self.native_menu {
            menu.sync(self);
        }
    }

    #[cfg(target_os = "windows")]
    fn on_exit(&mut self) {
        // Drop the Win32 menu and detach its subclass while eframe still owns the window.
        self.native_menu = None;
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
                self.selection_projection_controls(ui);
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
                    for line in &self.log {
                        ui.add(egui::Label::new(console::log_text(ui, line)).selectable(true));
                    }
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
        self.record_command(&format!("save \"{}\"", path.display()));
        self.save_viewport_png(path);
    }

    fn load_path_controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.input_path)
                    .hint_text("Structure, session, map or trajectory path")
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
        ui.add_sized(
            [ui.available_width(), 90.0],
            egui::TextEdit::multiline(&mut self.input_text)
                .hint_text("Paste PDB, mmCIF, SDF, MOL, MOL2, GRO or XYZ"),
        );
        if ui.button("Import text").clicked() && !self.input_text.is_empty() {
            let fmt = axmol_io::detect_text_format(&self.input_text).unwrap_or(ImportFormat::Pdb);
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
    eframe::run_native(
        "AXMol",
        opts,
        Box::new(move |cc| {
            let mut app =
                AxmolApp::new(shot, run, capture_window.then_some(sender), occluded_frames);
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
                app.execute(Command::Load(Path::new(&p)))?;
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
    use egui::Key::{ArrowDown, ArrowUp, Enter};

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
        assert!(!fallback.contains("Secondary structure"));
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

    #[test]
    fn dropped_files_use_the_desktop_open_and_add_commands() {
        let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing.pdb");
        let first = dir.path().join("带空格 structure.pdb");
        let second = dir.path().join("second.pdb");
        let pdb = include_str!("../../axmol-io/tests/fixtures/rcsb/1crn.pdb");
        std::fs::write(&first, pdb).unwrap();
        std::fs::write(&second, pdb).unwrap();

        let context = egui::Context::default();
        let drop_files = |app: &mut AxmolApp, paths: Vec<PathBuf>| {
            let input = egui::RawInput {
                dropped_files: paths
                    .into_iter()
                    .map(|path| std::sync::Arc::new(DroppedPath(path)) as egui::DroppedFileHandle)
                    .collect(),
                ..Default::default()
            };
            context
                .run_ui(input, |ui| {
                    app.open_dropped_files(ui.ctx());
                    assert!(ui.ctx().input(|input| input.raw.dropped_files.is_empty()));
                })
                .drop_without_applying_deltas();
        };

        drop_files(&mut app, vec![missing.clone()]);
        assert_eq!(app.loaded.as_ref().unwrap().name, "1tii.pdb");
        assert!(app.log.last().unwrap().contains("missing.pdb"));

        drop_files(&mut app, vec![missing, first, second]);
        assert_eq!(app.loaded.as_ref().unwrap().name, "second.pdb");
        assert_eq!(app.other_objects.len(), 1);
        assert!(
            app.log
                .iter()
                .any(|line| line.starts_with("loaded 带空格 structure.pdb"))
        );
        assert!(app.log.last().unwrap().starts_with("added second.pdb"));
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
    fn secondary_drag_pans_the_whole_viewport_and_logs_the_final_offset() {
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
            button: egui::PointerButton::Secondary,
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
