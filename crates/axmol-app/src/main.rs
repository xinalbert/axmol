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
//! In screenshot mode the window is created non-activating (and on macOS the
//! winit event loop is told to ignore other apps) to preserve keyboard focus.

#![forbid(unsafe_code)]
#![deny(rust_2018_idioms)]

mod capture;
mod elements;
mod gpu;
mod raster;
mod render_data;
mod representation;
mod scene;
mod selection;
mod selftest;
mod sheet;
mod surface;
mod viewport;

use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
};

use egui::{Color32, ViewportCommand};

use axmol_io::{ImportFormat, ImportResult, ImportedStructure};
use axmol_select::parse_selection;

use crate::{
    representation::Backbone,
    scene::{Camera, Molecule, Representation, Style},
    surface::{SurfaceDrawMode, SurfaceKind},
};

const DEMO_PDB: &str = include_str!("../assets/1tii.pdb");

#[derive(Default)]
struct Measure {
    a: Option<usize>,
    b: Option<usize>,
}

struct LoadedFile {
    name: String,
    result: ImportResult,
    active: Option<(usize, usize)>,
}

struct AxmolApp {
    mol: Option<Molecule>,
    loaded: Option<LoadedFile>,
    style: Style,
    backbone: Option<Result<Backbone, String>>,
    cam: Camera,
    log: Vec<String>,
    cmd: String,
    input_path: String,
    input_text: String,
    input_name: String,
    measure: Measure,
    viewport: viewport::Viewport,
    shot: Option<PathBuf>,
    commands: VecDeque<String>,
    viewport_exports: Vec<PathBuf>,
    capture: Option<capture::Capture>,
    deadline: Option<capture::Deadline>,
    occluded_frames: Arc<AtomicUsize>,
    batch_result: Option<mpsc::Sender<Result<(), String>>>,
    save_name: String,
    /// Selections the user saved by name (`create sel1, ...`).
    sel_store: selection::SelStore,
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
            style: Style::default(),
            backbone: None,
            cam: Camera::default(),
            log: vec!["AXMol ready — type a command, press Enter (help for the list)".to_string()],
            cmd: String::new(),
            input_path: String::new(),
            input_text: String::new(),
            input_name: String::new(),
            measure: Measure::default(),
            viewport: viewport::Viewport::default(),
            deadline: None,
            occluded_frames,
            shot,
            commands: commands.into(),
            viewport_exports: Vec::new(),
            capture: None,
            batch_result,
            save_name: "axmol_view.png".to_string(),
            sel_store: selection::SelStore::default(),
            dirty: true,
            geometry_dirty: true,
        };
        app.load_text(DEMO_PDB, ImportFormat::Pdb, "1tii.pdb");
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

    fn load_text(&mut self, text: &str, format: ImportFormat, name: &str) {
        match axmol_io::import_text(format, text)
            .map_err(|error| error.to_string())
            .and_then(|result| self.load_result(result, name.to_owned()))
        {
            Ok(()) => {}
            Err(error) => self.say(format!("load failed: {error}")),
        }
    }

    fn load_path(&mut self, path: &str) -> Result<(), String> {
        let pb = PathBuf::from(path);
        let result = axmol_io::import_file(&pb).map_err(|error| format!("{path}: {error}"))?;
        let name = pb
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("molecule")
            .to_string();
        self.load_result(result, name)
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
        self.loaded = Some(LoadedFile {
            name,
            result,
            active: None,
        });
        self.activate_record(0, 0)
    }

    fn active_structure(&self) -> Option<&ImportedStructure> {
        let file = self.loaded.as_ref()?;
        file.result.structures().get(file.active?.0)
    }

    fn activate_record(&mut self, record: usize, frame: usize) -> Result<(), String> {
        let file = self.loaded.as_mut().ok_or("load a molecule first")?;
        let structures = file.result.structures();
        let structure = structures
            .get(record)
            .ok_or_else(|| format!("record must be 1–{}", structures.len()))?;
        let frames = structure.frames().len();
        if frame >= frames {
            return Err(format!("frame must be 1–{frames}"));
        }
        if file.active == Some((record, frame)) {
            return Ok(());
        }
        let name = structure
            .record()
            .filter(|metadata| !metadata.name.is_empty())
            .map_or(&file.name, |metadata| &metadata.name);
        let mut molecule = Molecule::from_structure(structure, frame, name);
        if file.active.is_some_and(|(previous, _)| previous == record)
            && let Some(previous) = self.mol.take()
        {
            molecule.color = previous.color;
            molecule.visible = previous.visible;
            molecule.selected = previous.selected;
            molecule.representation_masks = previous.representation_masks;
        } else {
            self.cam.fit(molecule.radius);
            self.sel_store = selection::SelStore::default();
            self.measure = Measure::default();
        }
        let message = format!(
            "loaded {name}: record {}/{}, frame {}/{frames} | {}",
            record + 1,
            structures.len(),
            frame + 1,
            molecule.selection_report(),
        );
        file.active = Some((record, frame));
        self.mol = Some(molecule);
        self.backbone = None;
        self.invalidate_geometry();
        self.say(message);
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
        if structures.len() > 1 {
            ui.add(
                egui::DragValue::new(&mut record_number)
                    .range(1..=structures.len())
                    .prefix("Record ")
                    .suffix(format!(" / {}", structures.len())),
            );
        }
        if structure.frames().len() > 1 {
            ui.add(
                egui::DragValue::new(&mut frame_number)
                    .range(1..=structure.frames().len())
                    .prefix("Frame ")
                    .suffix(format!(" / {}", structure.frames().len())),
            );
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
        if record_number != record + 1 {
            frame_number = 1;
        }
        if (record_number, frame_number) != (record + 1, frame + 1)
            && let Err(error) = self.activate_record(record_number - 1, frame_number - 1)
        {
            self.say(error);
        }
    }

    /// PyMOL's `sel` names the selection that is current *before* a new one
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

    fn select_expr(&mut self, expr: &str) {
        if self.mol.is_none() {
            self.say("load a molecule first");
            return;
        }
        // Normalise the PyMOL shorthand the crate's grammar does not spell out:
        // `elem` → `element`, `/C` → `chain C`, `.12` → `resi 12`.
        let text = normalize_selection(expr);
        self.refresh_sel();
        match parse_selection(&text) {
            Ok(parsed) => {
                let mol = self.mol.clone().expect("checked above");
                let mask = selection::eval(&mol, &self.sel_store, &parsed);
                let n = mask.iter().filter(|b| **b).count();
                if let Some(mol) = self.mol.as_mut() {
                    mol.set_selection(mask);
                }
                self.say(format!("selected {n} atoms  ({})", text.trim()));
                self.invalidate_geometry();
            }
            Err(e) => {
                // Last resort: treat the line as a list of keyword atoms.
                let words: Vec<&str> = expr.split_whitespace().collect();
                if words.is_empty() {
                    self.say("usage: select <expr>   (help)");
                } else {
                    self.select_words(&words);
                    let _ = e;
                }
            }
        }
    }

    fn select_words(&mut self, words: &[&str]) {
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
                    let Some(m) = self.select_atom_mask(&mut i, words) else {
                        return;
                    };
                    mask = Some(match (mask, o) {
                        (None, _) => m,
                        (Some(a), "and") => a.into_iter().zip(m).map(|(x, y)| x && y).collect(),
                        (Some(a), "or") => a.into_iter().zip(m).map(|(x, y)| x || y).collect(),
                        (_, _) => m,
                    });
                }
                continue;
            }
            if neg {
                negate = !negate;
                i += 1;
                continue;
            }
            if lw == "sele" {
                i += 1;
                continue;
            }
            let Some(m) = self.select_atom_mask(&mut i, words) else {
                return;
            };
            mask = Some(match mask {
                None => m,
                Some(a) => a.into_iter().zip(m).map(|(x, y)| x && y).collect(),
            });
        }
        let Some(mut mask) = mask else {
            self.say("nothing selected");
            return;
        };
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
    }

    /// Parses one simple atom mask starting at `*cursor`, advancing it.
    fn select_atom_mask(&mut self, cursor: &mut usize, words: &[&str]) -> Option<Vec<bool>> {
        let Some(mol) = self.mol.clone() else {
            self.say("load a molecule first");
            return None;
        };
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
            selection::keyword_mask(&mol, lw.as_str())
        } else {
            // Try the crate's grammar; fall back to a named selection.
            let mut rest = vec![w];
            for x in words.iter().skip(*cursor) {
                rest.push(x);
            }
            let expr = rest.join(" ");
            *cursor = words.len();
            match parse_selection(&expr) {
                Ok(parsed) => selection::eval(&mol, &self.sel_store, &parsed),
                Err(_) => {
                    if let Some(m) = self.sel_store.get(&expr)
                        && m.len() == n
                    {
                        m.clone()
                    } else {
                        self.say(format!("cannot select {expr}"));
                        return Some(vec![false; n]);
                    }
                }
            }
        };
        Some(out)
    }

    fn set_representation(&mut self, kind: Representation, show: bool, scope: Option<&[bool]>) {
        if let Some(scope) = scope {
            if let Some(mol) = &mut self.mol {
                let mask = mol.representation_masks[kind as usize]
                    .get_or_insert_with(|| vec![self.style.representation(kind); scope.len()]);
                for (included, visible) in scope.iter().zip(mask) {
                    if *included {
                        *visible = show;
                    }
                }
            }
        } else {
            self.style.set_representation(kind, show);
            if let Some(mol) = &mut self.mol {
                mol.representation_masks[kind as usize] = None;
            }
        }
        if show
            && (kind.is_backbone() || kind == Representation::Surface)
            && !self.viewport.gpu_enabled()
        {
            self.say(format!("{} needs the wgpu viewport", kind.name()));
        }
        self.invalidate_geometry();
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
            let mask = if let Some(scope) = scope {
                let mol = self.mol.as_ref().ok_or("load a molecule first")?;
                if scope.is_empty() {
                    return Err(format!("usage: show|hide {}, <selection>", kind.name()));
                }
                let mut mask = if matches!(scope.to_ascii_lowercase().as_str(), "sel" | "sele") {
                    mol.selected.clone()
                } else {
                    let expr =
                        parse_selection(&normalize_selection(scope)).map_err(|e| e.to_string())?;
                    selection::eval(mol, &self.sel_store, &expr)
                };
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
            self.set_representation(kind, show, mask.as_deref());
        } else if name == "everything" && !show && scope.is_none() {
            for kind in Representation::ALL {
                self.set_representation(kind, false, None);
            }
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

    fn prepare_backbone(&mut self) {
        if self.backbone.is_some() || !self.viewport.gpu_enabled() {
            return;
        }
        let (Some(mol), Some(structure), Some((_, frame))) = (
            self.mol.as_ref(),
            self.active_structure(),
            self.loaded.as_ref().and_then(|file| file.active),
        ) else {
            return;
        };
        if [Representation::Cartoon, Representation::Ribbon]
            .into_iter()
            .any(|kind| mol.has_representation(&self.style, kind))
        {
            let backbone = Backbone::build(structure, frame, mol);
            if let Err(error) = &backbone {
                self.say(error);
            }
            self.backbone = Some(backbone);
        }
    }

    fn run_command(&mut self, raw: &str) {
        let line = raw.trim();
        if line.is_empty() {
            return;
        }
        self.say(format!("> {line}"));
        let mut it = line.split_whitespace();
        let Some(cmd) = it.next() else { return };
        let args: Vec<&str> = it.collect();
        match cmd.to_ascii_lowercase().as_str() {
            "select" => self.select_expr(&args.join(" ")),
            "show" | "hide" => {
                if let Err(error) =
                    self.display_command(cmd.eq_ignore_ascii_case("show"), &args.join(" "))
                {
                    self.say(error);
                }
            }
            "surface_mode" => {
                let Some(mode) = args.first().copied() else {
                    self.say("usage: surface_mode vdw|sas|ses");
                    return;
                };
                let kind = match mode.to_ascii_lowercase().as_str() {
                    "vdw" => SurfaceKind::Vdw,
                    "sas" => SurfaceKind::Sas,
                    "ses" => SurfaceKind::Ses,
                    _ => {
                        self.say("usage: surface_mode vdw|sas|ses");
                        return;
                    }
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
                if mode == SurfaceDrawMode::Dots && self.style.surface_kind == SurfaceKind::Ses {
                    self.say("SES supports solid and wireframe surface display");
                    return;
                }
                self.style.surface_draw_mode = mode;
                self.invalidate_geometry();
                self.say(format!("surface display: {}", mode.name()));
            }
            "color" => {
                let Some(mol) = self.mol.as_mut() else {
                    self.say("load a molecule first");
                    return;
                };
                // Any comma is just a separator (PyMOL uses "color red, sel").
                let args: Vec<&str> = args
                    .iter()
                    .flat_map(|a| a.split(','))
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                    .collect();
                let mode = args.first().copied().unwrap_or("cpk");
                let any_sel = mol.selected.iter().any(|s| *s);
                match mode {
                    "cpk" | "element" => mol.color_cpk(),
                    "chain" | "spectrum" => mol.color_chain(),
                    "all" if args.len() == 1 => {
                        for c in mol.color.iter_mut() {
                            *c = [0.75, 0.75, 0.75];
                        }
                        self.say("coloured all atoms grey");
                    }
                    other => {
                        // Colour a selection: either numbers ("color 0.8 0.2 0.2")
                        // or a name ("color red"). Applies to the current
                        // selection, or to everything if nothing is selected.
                        let rgb = if let Ok(r) = other.parse::<f32>() {
                            if let (Some(g), Some(b)) = (
                                args.get(1).and_then(|v| v.parse::<f32>().ok()),
                                args.get(2).and_then(|v| v.parse::<f32>().ok()),
                            ) {
                                [r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0)]
                            } else {
                                self.say("colour needs three numbers 0..1");
                                return;
                            }
                        } else if let Some(c) = named_color(other) {
                            c
                        } else {
                            // `color_names()` is the same table the lookup above
                            // uses, so the hint can never list a name the
                            // command would then refuse.
                            let mut near: Vec<&str> = elements::color_names()
                                .into_iter()
                                .filter(|c| c.starts_with(&other.to_ascii_lowercase()))
                                .take(6)
                                .collect();
                            if near.is_empty() {
                                near =
                                    vec!["carbon", "nitrogen", "oxygen", "yellow", "white", "gray"];
                            }
                            self.say(format!("unknown color {other} (try: {})", near.join(", ")));
                            return;
                        };
                        if any_sel {
                            mol.color_selected(rgb);
                            let n = mol.selected.iter().filter(|s| **s).count();
                            self.say(format!(
                                "coloured {n} selected atoms {other} [{}] [{}] [{}]",
                                rgb[0], rgb[1], rgb[2]
                            ));
                        } else {
                            for c in mol.color.iter_mut() {
                                *c = rgb;
                            }
                            self.say(format!("coloured all atoms {other}"));
                        }
                    }
                }
                self.invalidate_geometry();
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
                match raster::atom_distance(mol, a, b) {
                    Some(d) => {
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
                    None => {
                        self.say("atom index out of range or coordinates missing in this frame");
                    }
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
            "unselect" => {
                if let Some(mol) = self.mol.as_mut() {
                    let n = mol.atoms.len();
                    mol.set_selection(vec![false; n]);
                }
                self.invalidate_geometry();
                self.say("selection cleared");
            }
            "invert" => {
                if let Some(mol) = self.mol.as_mut() {
                    let mut m = mol.selected.clone();
                    for b in m.iter_mut() {
                        *b = !*b;
                    }
                    let n = m.iter().filter(|b| **b).count();
                    mol.set_selection(m);
                    self.say(format!("inverted: {n} atoms selected"));
                }
                self.invalidate_geometry();
            }
            "demo" => self.load_text(DEMO_PDB, ImportFormat::Pdb, "1tii.pdb"),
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
                    if let Some(mol) = self.mol.as_ref() {
                        self.cam.fit(mol.radius);
                    }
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
                if let Some(mol) = self.mol.as_ref() {
                    self.cam.fit(mol.radius);
                }
                self.dirty = true;
            }
            "zoom" => {
                if let Some(v) = args.first().and_then(|a| a.parse::<f32>().ok()) {
                    self.cam.zoom = v.max(0.05);
                    self.dirty = true;
                }
            }
            "open" | "load" => {
                let path = line[cmd.len()..].trim();
                let path = path
                    .strip_prefix('"')
                    .and_then(|value| value.strip_suffix('"'))
                    .unwrap_or(path);
                if path == "demo" {
                    self.load_text(DEMO_PDB, ImportFormat::Pdb, "1tii.pdb");
                } else if path.is_empty() {
                    self.say("usage: open <structure file>");
                } else if let Err(error) = self.load_path(path) {
                    self.say(format!("load failed: {error}"));
                }
            }
            "record" | "frame" => {
                if let Err(error) =
                    self.handle_record_command(&cmd.to_ascii_lowercase(), args.first().copied())
                {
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
                let p = args.first().copied().unwrap_or("axmol_view.png");
                self.save_viewport_png(p);
            }
            "clear" => self.log.clear(),
            "delete" | "remove" => {
                if args.is_empty() {
                    self.mol = None;
                    self.loaded = None;
                    self.sel_store = selection::SelStore::default();
                    self.measure = Measure::default();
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
            "help" => {
                for h in [
                    "select <expr>    e.g. select elem C, chain A, resi 10-20",
                    "                 within 4 of sel / chain A around 5 / byres name CA",
                    "create N,EXPR    save a selection under a name; select N",
                    "unselect|invert  selection",
                    "show|hide X      sticks / spheres / lines / cartoon / ribbon / surface",
                    "show X, expr     display on a selection (e.g. chain A or ligand)",
                    "hide everything  disable the display representations",
                    "color MODE       cpk / chain / sel / red / blue ... ",
                    "color r g b      numbers 0..1, applied to selection",
                    "set NAME VALUE   stick_radius sphere_scale line_width",
                    "                 surface_spacing (0.25–1.0 Å)",
                    "                 surface_opacity (0.05–1.0), surface_dot_spacing (0.5–4.0 Å)",
                    "                 ambient direct reflect power specular shininess fov",
                    "surface_mode     vdw / sas / ses (SAS and SES probe radius 1.4 Å)",
                    "surface_display  solid / wireframe / dots",
                    "open FILE        load PDB/mmCIF, SDF/MOL, MOL2; .gz is supported",
                    "record N        choose a molecular record; frame N chooses a model",
                    "properties      show SDF data fields; atoms lists source atom fields",
                    "save FILE.png    write the viewport to a PNG",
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

    fn set_setting(&mut self, args: &[&str]) {
        let (Some(name), Some(value)) = (args.first(), args.get(1)) else {
            self.say("usage: set <name> <value>");
            return;
        };
        let Some(v) = value.parse::<f32>().ok().filter(|v| v.is_finite()) else {
            self.say(format!("set {name}: expected a finite number"));
            return;
        };
        let known = match *name {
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
            "ambient" => {
                self.style.ambient = v;
                true
            }
            "direct" => {
                self.style.direct = v;
                true
            }
            "reflect" => {
                self.style.reflect = v;
                true
            }
            "power" => {
                self.style.power = v;
                true
            }
            "specular" => {
                self.style.specular = v;
                true
            }
            "shininess" => {
                self.style.shininess = v.max(0.0);
                true
            }
            "fov" => {
                self.cam.fov_deg = v.clamp(1.0, 120.0);
                true
            }
            "surface_spacing" => {
                if !(0.25..=1.0).contains(&v) {
                    self.say("set surface_spacing: expected 0.25..=1.0 Å");
                    return;
                }
                self.style.surface_spacing = v;
                true
            }
            "surface_dot_spacing" => {
                if !(0.5..=4.0).contains(&v) {
                    self.say("set surface_dot_spacing: expected 0.5..=4.0 Å");
                    return;
                }
                self.style.surface_dot_spacing = v;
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
            self.say(format!("set {name} = {v}"));
            if matches!(
                *name,
                "stick_radius"
                    | "sphere_scale"
                    | "line_width"
                    | "surface_spacing"
                    | "surface_dot_spacing"
            ) {
                self.invalidate_geometry();
            } else {
                self.dirty = true;
            }
        } else {
            self.say(format!("unknown setting: {name}"));
        }
    }

    fn invalidate_geometry(&mut self) {
        self.dirty = true;
        self.geometry_dirty = true;
    }

    fn overlay(&self) -> Option<render_data::Overlay> {
        let mol = self.mol.as_ref()?;
        let (a, b) = (self.measure.a?, self.measure.b?);
        let d = raster::atom_distance(mol, a, b)?;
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
        if kind == SurfaceKind::Ses && self.style.surface_draw_mode == SurfaceDrawMode::Dots {
            self.style.surface_draw_mode = SurfaceDrawMode::Solid;
            self.say("surface display: solid (SES)");
        }
        self.invalidate_geometry();
    }

    fn surface_type_control(&mut self, ui: &mut egui::Ui) {
        let mut surface_kind = self.style.surface_kind;
        egui::ComboBox::from_label("Surface type")
            .selected_text(surface_kind.name())
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut surface_kind, SurfaceKind::Vdw, "vdw");
                ui.selectable_value(&mut surface_kind, SurfaceKind::Sas, "sas");
                ui.selectable_value(&mut surface_kind, SurfaceKind::Ses, "ses");
            });
        if surface_kind != self.style.surface_kind {
            self.set_surface_kind(surface_kind);
        }
        let mut spacing = self.style.surface_spacing;
        if ui
            .add(egui::Slider::new(&mut spacing, 0.25..=1.0).text("surface_spacing (Å)"))
            .changed()
        {
            self.style.surface_spacing = spacing;
            self.invalidate_geometry();
        }
        let mut draw_mode = self.style.surface_draw_mode;
        egui::ComboBox::from_label("Surface display")
            .selected_text(draw_mode.name())
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut draw_mode, SurfaceDrawMode::Solid, "solid");
                ui.selectable_value(&mut draw_mode, SurfaceDrawMode::Wireframe, "wireframe");
                if self.style.surface_kind != SurfaceKind::Ses {
                    ui.selectable_value(&mut draw_mode, SurfaceDrawMode::Dots, "dots");
                }
            });
        if draw_mode != self.style.surface_draw_mode {
            self.style.surface_draw_mode = draw_mode;
            self.invalidate_geometry();
        }
        let mut opacity = self.style.surface_opacity;
        let transparency_supported = self.viewport.supports_surface_transparency();
        if ui
            .add_enabled(
                transparency_supported.unwrap_or(true),
                egui::Slider::new(&mut opacity, 0.05..=1.0).text("surface_opacity"),
            )
            .changed()
        {
            self.style.surface_opacity = opacity;
            self.dirty = true;
        }
        if transparency_supported == Some(false) {
            ui.label("Surface transparency is unavailable on this adapter");
        }
        if self.style.surface_draw_mode == SurfaceDrawMode::Dots {
            let mut dot_spacing = self.style.surface_dot_spacing;
            if ui
                .add(egui::Slider::new(&mut dot_spacing, 0.5..=4.0).text("dot spacing (Å)"))
                .changed()
            {
                self.style.surface_dot_spacing = dot_spacing;
                self.invalidate_geometry();
            }
        }
    }

    fn display_controls(&mut self, ui: &mut egui::Ui) {
        ui.collapsing("Representation", |ui| {
            for kind in Representation::ALL {
                let mut visible = self.mol.as_ref().map_or_else(
                    || self.style.representation(kind),
                    |mol| mol.has_representation(&self.style, kind),
                );
                if ui.checkbox(&mut visible, kind.name()).changed() {
                    self.set_representation(kind, visible, None);
                }
            }
            self.surface_type_control(ui);
            let style = &mut self.style;
            let changed = ui
                .add(egui::Slider::new(&mut style.stick_radius, 0.01..=1.5).text("stick_radius"))
                .changed()
                | ui.add(
                    egui::Slider::new(&mut style.sphere_scale, 0.05..=3.0).text("sphere_scale"),
                )
                .changed()
                | ui.add(egui::Slider::new(&mut style.line_width, 0.5..=8.0).text("line_width"))
                    .changed();
            if changed {
                self.invalidate_geometry();
            }
        });
        ui.collapsing("Lighting", |ui| {
            let style = &mut self.style;
            self.dirty |= ui
                .add(egui::Slider::new(&mut style.ambient, 0.0..=1.0).text("ambient"))
                .changed()
                | ui.add(egui::Slider::new(&mut style.direct, 0.0..=1.5).text("direct"))
                    .changed()
                | ui.add(egui::Slider::new(&mut style.reflect, 0.0..=1.5).text("reflect"))
                    .changed()
                | ui.add(egui::Slider::new(&mut style.power, 0.1..=6.0).text("power"))
                    .changed()
                | ui.add(egui::Slider::new(&mut style.specular, 0.0..=1.0).text("specular"))
                    .changed()
                | ui.add(egui::Slider::new(&mut style.shininess, 1.0..=200.0).text("shininess"))
                    .changed();
        });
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
            return;
        }
        let rect = layout.rect();
        let [w, h] = layout.size.map(|dim| dim as f32);

        if resp.dragged()
            && let Some(pointer) = resp.interact_pointer_pos()
        {
            let radius = 0.45 * rect.width().min(rect.height());
            let delta = if resp.drag_started() {
                resp.total_drag_delta().unwrap_or_else(|| resp.drag_delta())
            } else {
                resp.drag_delta()
            };
            let position = (pointer - rect.center()) / radius;
            let previous = position - delta / radius;
            self.dirty |= self.cam.orbit(previous.into(), position.into());
        }
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > f32::EPSILON {
            self.cam.zoom = (self.cam.zoom * (1.0 + scroll * 0.002)).clamp(0.05, 50.0);
            self.dirty = true;
        }
        if resp.secondary_clicked() {
            self.measure = Measure::default();
            self.dirty = true;
            self.say("cleared measurement");
        }

        let overlay = self.overlay();
        if self.dirty || changed {
            self.prepare_backbone();
            if let Some(molecule) = &self.mol {
                let frame = viewport::Frame {
                    molecule,
                    camera: &self.cam,
                    style: &self.style,
                    size: layout.size,
                    overlay: overlay.as_ref(),
                    backbone: self
                        .backbone
                        .as_ref()
                        .and_then(|result| result.as_ref().ok()),
                };
                if let Some(error) = self.viewport.render(ui.ctx(), &frame, self.geometry_dirty) {
                    self.say(format!("using CPU viewport: {error}"));
                }
            } else {
                self.viewport.clear();
            }
            self.dirty = false;
            self.geometry_dirty = false;
        }

        if let Some(issue) = self.viewport.poll_surface_issue(ui.ctx()) {
            self.say(issue);
        }

        self.viewport.paint(ui.painter(), rect);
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

        if resp.clicked()
            && let Some(pos) = resp.interact_pointer_pos()
            && let Some(pick) = self.viewport.click(layout, pos)
        {
            self.on_pick(pick, w, h);
        }
        while let Some(pick) = self.viewport.poll_pick(ui.ctx()) {
            self.on_pick(pick, w, h);
        }
        let visible = capture::pixel_bounds(rect.intersect(ui.clip_rect()), scale);
        if let Some(request) = &mut self.capture {
            request.update(ui.ctx(), visible);
        } else if !self.viewport_exports.is_empty()
            || (self.shot.is_some() && self.commands.is_empty())
        {
            let window = if self.commands.is_empty() {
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
        if self.dirty {
            ui.ctx().request_repaint();
        } else if self.capture.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(30));
        }
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "viewport pixels fit exactly in f32"
    )]
    fn on_pick(&mut self, pick: viewport::Pick, w: f32, h: f32) {
        let exact = match pick.result {
            Ok(hit) => hit,
            Err(error) => {
                self.say(format!("GPU pick readback failed: {error}"));
                None
            }
        };
        let Some(mol) = self.mol.as_ref() else {
            return;
        };
        let [x, y] = pick.pixel.map(|coord| coord as f32);
        let residue = exact.and_then(|id| id.checked_sub(mol.atoms.len()));
        let slot = if let Some(residue) = residue {
            self.backbone
                .as_ref()
                .and_then(|result| result.as_ref().ok())
                .and_then(|backbone| backbone.anchors.get(residue).copied().flatten())
        } else {
            exact.or_else(|| raster::nearest_atom(mol, &self.cam, x, y, w, h, 12.0))
        };
        let Some(slot) = slot else { return };
        let label = if residue.is_some() {
            self.active_structure()
                .and_then(|structure| {
                    let residue = structure.topology().residue(mol.atoms[slot].residue_key)?;
                    let sequence = residue
                        .auth_sequence()
                        .or(residue.label_sequence())
                        .map_or("?", axmol_core::ResidueNumber::raw);
                    Some(format!(
                        "residue /{}/{}/{}{} (CA)",
                        mol.atoms[slot].chain_id,
                        residue.name(),
                        sequence,
                        residue.insertion_code().unwrap_or("")
                    ))
                })
                .unwrap_or_else(|| raster::describe_atom(mol, slot))
        } else {
            raster::describe_atom(mol, slot)
        };
        let had_overlay = self.measure.a.is_some() && self.measure.b.is_some();
        if self.measure.a.is_none() {
            self.measure.a = Some(slot);
            self.say(format!("pick 1: {label}"));
        } else if self.measure.b.is_none() {
            self.measure.b = Some(slot);
            if let (Some(a), Some(b)) = (self.measure.a, self.measure.b)
                && let Some(d) = raster::atom_distance(mol, a, b)
            {
                self.say(format!("distance = {d:.2} A"));
            }
        } else {
            self.measure = Measure {
                a: Some(slot),
                b: None,
            };
            self.say(format!("pick 1: {label}"));
        }
        if had_overlay || self.measure.b.is_some() {
            self.dirty = true;
        }
    }

    fn save_viewport_png(&mut self, path: &str) {
        self.viewport_exports.push(PathBuf::from(path));
        self.start_capture_deadline();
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

/// Normalises PyMOL selection shorthand into the grammar the crate parses:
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
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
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

        // Run scripts in order. Present each saved state before applying the
        // next command, including saves requested before the first layout.
        while self.capture.is_none() && self.viewport_exports.is_empty() {
            let Some(command) = self.commands.pop_front() else {
                break;
            };
            self.run_command(&command);
        }
        if self.deadline.is_some() || self.shot.is_some() {
            self.start_capture_deadline();
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw_sidebar(ui);

        egui::CentralPanel::default().show(ui, |ui| {
            self.draw_viewport(ui);
        });
    }
}

impl AxmolApp {
    fn draw_sidebar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::left("console")
            .resizable(true)
            .default_size(330.0)
            .show(ui, |ui| {
                ui.heading("AXMol");
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(">");
                    let r = ui.add_sized(
                        [ui.available_width(), 22.0],
                        egui::TextEdit::singleline(&mut self.cmd)
                            .id(egui::Id::new("console_command"))
                            .hint_text("command — help"),
                    );
                    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (r.lost_focus() && enter) || enter && r.has_focus() {
                        if !self.cmd.is_empty() {
                            let c = std::mem::take(&mut self.cmd);
                            self.run_command(&c);
                        }
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt("log")
                    .max_height(ui.available_height() / 3.0)
                    .auto_shrink([false, true])
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        for line in &self.log {
                            ui.label(line);
                        }
                    });
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt("panels")
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        self.display_controls(ui);
                        ui.collapsing("Load", |ui| {
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.input_path)
                                        .hint_text("Structure file path")
                                        .desired_width(160.0),
                                );
                                if ui.button("Open").clicked() {
                                    let path = self.input_path.trim().to_owned();
                                    if let Err(error) = self.load_path(&path) {
                                        self.say(format!("load failed: {error}"));
                                    }
                                }
                            });
                            ui.text_edit_singleline(&mut self.input_name);
                            ui.add_sized(
                                [ui.available_width(), 90.0],
                                egui::TextEdit::multiline(&mut self.input_text)
                                    .hint_text("Paste PDB, mmCIF, SDF, MOL or MOL2"),
                            );
                            if ui.button("Import text").clicked() && !self.input_text.is_empty() {
                                let fmt = axmol_io::detect_text_format(&self.input_text)
                                    .unwrap_or(ImportFormat::Pdb);
                                let name = if self.input_name.is_empty() {
                                    "pasted".to_string()
                                } else {
                                    self.input_name.clone()
                                };
                                let txt = std::mem::take(&mut self.input_text);
                                self.load_text(&txt, fmt, &name);
                            }
                            if ui.button("Load demo 1tii.pdb").clicked() {
                                self.load_text(DEMO_PDB, ImportFormat::Pdb, "1tii.pdb");
                            }
                            ui.separator();
                            ui.horizontal(|ui| {
                                ui.text_edit_singleline(&mut self.save_name);
                                if ui.button("Save PNG").clicked() {
                                    let name = self.save_name.clone();
                                    self.save_viewport_png(&name);
                                }
                            });
                        });
                        if let Some(mol) = self.mol.as_ref() {
                            ui.separator();
                            ui.label(mol.name.clone());
                            ui.label(mol.selection_report());
                        }
                        self.record_controls(ui);
                    });
            });
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let mut shot: Option<PathBuf> = None;
    let mut open: Option<String> = None;
    let mut run: Vec<String> = Vec::new();
    let mut cpu_viewport = false;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--screenshot" if i + 1 < args.len() => {
                shot = Some(PathBuf::from(&args[i + 1]));
                i += 2;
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
                std::process::exit(if failed == 0 { 0 } else { 1 });
            }
            _ => i += 1,
        }
    }

    let mut opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1200.0, 780.0])
            .with_min_inner_size([720.0, 480.0])
            .with_title("AXMol")
            .with_visible(true),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    let occluded_frames = capture::observe_occlusion(&mut opts.wgpu_options);
    if shot.is_some() {
        // Capture mode: create the window without stealing focus.
        opts.viewport.active = Some(false);
        #[cfg(target_os = "macos")]
        {
            opts.event_loop_builder = Some(Box::new(|builder| {
                use winit::platform::macos::ActivationPolicy;
                use winit::platform::macos::EventLoopBuilderExtMacOS as _;
                builder.with_activate_ignoring_other_apps(false);
                // Accessory: the app never becomes "active", so the window can
                // not steal the front position from whatever the user is using.
                builder.with_activation_policy(ActivationPolicy::Accessory);
            }));
        }
    }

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
                    }
                    Err(error) => app.say(format!("using CPU viewport: {error}")),
                }
            }
            if let Some(p) = open {
                app.load_path(&p)?;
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
    use super::AxmolApp;

    #[test]
    fn console_accepts_commands_in_a_small_window_with_a_long_log() {
        let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        app.log
            .extend((0..80).map(|index| format!("Log line {index}")));
        let context = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(720.0, 480.0));
        let mut draw = |events| {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            context
                .run_ui(input, |ui| app.draw_sidebar(ui))
                .drop_without_applying_deltas();
            context
                .read_response(egui::Id::new("console_command"))
                .unwrap()
        };
        let response = draw(Vec::new());
        assert!(screen.contains_rect(response.rect));
        let position = response.rect.center();
        let click = |pressed| egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        draw(vec![egui::Event::PointerMoved(position), click(true)]);
        draw(vec![click(false)]);
        draw(vec![egui::Event::Text("help".into())]);
        draw(vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        assert!(app.cmd.is_empty());
        assert!(app.log.iter().any(|line| line == "> help"));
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
    }
}
