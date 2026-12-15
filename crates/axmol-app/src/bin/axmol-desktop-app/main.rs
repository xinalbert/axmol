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

mod app;
mod commands;
mod interaction;
mod panels;
mod selftest;
mod session;
mod sheet;
mod startup;
mod tasks;
mod view;
mod window;
mod workspace;

use commands::{command, console, settings};
use interaction::{atom_move, labels, measurement, mouse_mode, selection, selection_ui};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use panels::native_menu;
use panels::{appearance, color_input, edit_menu, object_panel, sequence_panel};
use tasks::{dssp_job, export_structure, import_jobs, playback, trajectory_smooth};
use view::{capture, graph_view, movie, viewport, volume};
use workspace::{
    alignment, color_history, deletion, desktop_scene, edit_history, object_tree, saved_selection,
    view_edit,
};

use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicUsize, mpsc},
};

use axmol_app::{gpu, jobs, raster, render_data, representation, scalar_color, scene, surface};

use axmol_app::{Document, InstanceKey, ObjectKey, commands::named_color, elements};
use axmol_io::{ImportFormat, ImportResult, ImportedStructure, MdcrdBox, TrajectoryFormat};

use crate::{
    command::{Color, Command, Selection},
    measurement::Measurement,
    mouse_mode::DragAction,
    representation::Backbone,
    scene::{Camera, Molecule, Representation, Style},
    view_edit::History,
    volume::Volume,
};

const DEMO_PDB: &str = include_str!("../../../assets/1tii.pdb");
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
    image_controls: view::image_export::Controls,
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
    label_drag: Option<labels::LabelDrag>,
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

fn main() -> Result<(), Box<dyn std::error::Error>> {
    startup::run()
}

#[cfg(test)]
mod viewport_input_tests;

#[cfg(test)]
mod scalar_color_tests;
