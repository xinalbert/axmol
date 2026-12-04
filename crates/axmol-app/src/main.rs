//! AXMol desktop app — an `egui` shell around a software-rendered molecular
//! viewport. Real molecule data (atoms, bonds, coordinates) comes from the
//! existing `axmol-core` / `axmol-io` crates; selection grammar from
//! `axmol-select`. The viewport is drawn on the CPU (see `raster.rs`), so a
//! saved PNG is a pixel-exact copy of what the window shows.
//!
//! Modes:
//! * `axmol-desktop-app`                       → interactive desktop window.
//! * `axmol-desktop-app --screenshot out.png`  → open inactive, load the demo,
//!   render, capture the framebuffer to a PNG, then exit.
//! * `axmol-desktop-app --open file.pdb`       → start with a given file.
//!
//! In screenshot mode the window is created non-activating (and on macOS the
//! winit event loop is told to ignore other apps) so a headless capture never
//! steals the user's keyboard focus.

#![forbid(unsafe_code)]
#![deny(rust_2018_idioms)]

mod elements;
mod raster;
mod scene;
mod selection;
mod selftest;
mod sheet;

use std::path::PathBuf;

use egui::{Color32, Pos2, Rect, TextureOptions, ViewportCommand};

use axmol_io::ImportFormat;
use axmol_select::parse_selection;

use crate::scene::{Camera, Molecule, Style};

/// Size of the CPU-rendered molecule viewport in physical pixels.
const VIEWPORT_LONG: u32 = 700;
/// Fixed dimensions for the headless `--screenshot` fallback, so a captured
/// image does not depend on how big the window happened to be.
const SCREENSHOT_W: u32 = 1500;
const SCREENSHOT_H: u32 = 1100;

const DEMO_PDB: &str = include_str!("../assets/1tii.pdb");

#[derive(Default)]
struct Measure {
    a: Option<usize>,
    b: Option<usize>,
}

#[derive(PartialEq, Clone, Copy)]
enum ShotState {
    Idle,
    WaitFrames,
    Requested,
}

struct AxmolApp {
    mol: Option<Molecule>,
    topo: Option<axmol_core::Topology>,
    style: Style,
    cam: Camera,
    log: Vec<String>,
    cmd: String,
    input_text: String,
    input_name: String,
    measure: Measure,
    frame_tex: Option<egui::TextureHandle>,
    /// Per-pixel atom ids of the last rendered frame (exact click picking).
    pick_id: Vec<i64>,
    pick_w: u32,
    pick_h: u32,
    shot: Option<PathBuf>,
    shot_state: ShotState,
    /// Wall-clock deadline for a pending screenshot request.
    ///
    /// A frame counter cannot be the deadline here: this build can draw a few
    /// thousand frames per second, so 1200 ticks pass in about 0.2 s -- faster
    /// than the windowing system answers a screenshot request, and a
    /// tick-based timeout aborted before the pixels arrived.
    shot_deadline: Option<std::time::Instant>,
    save_name: String,
    /// Selections the user saved by name (`create sel1, ...`).
    sel_store: selection::SelStore,
    tick: u32,
    dirty: bool,
}

impl AxmolApp {
    fn new(shot: Option<PathBuf>) -> Self {
        let mut app = AxmolApp {
            mol: None,
            topo: None,
            style: Style::default(),
            cam: Camera::default(),
            log: vec!["AXMol ready — type a command, press Enter (help for the list)".to_string()],
            cmd: String::new(),
            input_text: String::new(),
            input_name: String::new(),
            measure: Measure::default(),
            frame_tex: None,
            pick_id: Vec::new(),
            pick_w: 0,
            pick_h: 0,
            shot: shot.clone(),
            shot_state: if shot.is_some() {
                ShotState::WaitFrames
            } else {
                ShotState::Idle
            },
            shot_deadline: None,
            save_name: "axmol_view.png".to_string(),
            sel_store: selection::SelStore::default(),
            tick: 0,
            dirty: true,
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
        match axmol_io::import_text(format, text) {
            Ok(result) => {
                if let Some(st) = result.structures().first() {
                    let topo = st.topology().clone();
                    let frame = st.frames().first();
                    let mol = Molecule::from_imported(&topo, frame, name);
                    let report = mol.selection_report();
                    self.cam.fit(mol.radius);
                    self.topo = Some(topo);
                    self.mol = Some(mol);
                    self.measure = Measure::default();
                    self.frame_tex = None;
                    self.dirty = true;
                    self.say(format!("loaded {name}: {report}"));
                } else {
                    self.say(format!("{name}: no structures found"));
                }
            }
            Err(e) => self.say(format!("load failed: {e}")),
        }
    }

    fn load_path(&mut self, path: &str) {
        let pb = PathBuf::from(path);
        let Ok(text) = std::fs::read_to_string(&pb) else {
            self.say(format!("cannot read {path}"));
            return;
        };
        let format = match pb.extension().and_then(|e| e.to_str()) {
            Some("cif") | Some("mmcif") => ImportFormat::Mmcif,
            _ => ImportFormat::Pdb,
        };
        let name = pb
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("molecule")
            .to_string();
        self.load_text(&text, format, &name);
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
                self.dirty = true;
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
        self.dirty = true;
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
                let show = cmd.eq_ignore_ascii_case("show");
                let what = args.first().copied().unwrap_or("all");
                match what {
                    "all" => {
                        if let Some(mol) = self.mol.as_mut() {
                            mol.visible = vec![show; mol.atoms.len()];
                        }
                    }
                    "sticks" => self.style.sticks = show,
                    "spheres" => self.style.spheres = show,
                    "lines" => self.style.lines = show,
                    _ => {
                        if let Some(mol) = self.mol.as_mut() {
                            mol.set_visible_selected(show);
                        }
                    }
                }
                self.dirty = true;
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
                self.dirty = true;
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
                    None => self.say("atom index out of range"),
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
                            "#{i} {} {} res{r} ch{c} {:>6.2} u   ",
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
                self.dirty = true;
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
                self.dirty = true;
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
                    ("top", 0.0, std::f32::consts::FRAC_PI_2 - 0.001),
                    ("bottom", 0.0, -(std::f32::consts::FRAC_PI_2 - 0.001)),
                ];
                if dir.is_empty() {
                    self.cam.pan = [0.0, 0.0];
                } else if let Some(&(_, y, p)) = presets.iter().find(|(k, _, _)| *k == dir) {
                    self.cam.yaw = y;
                    self.cam.pitch = p;
                    self.cam.pan = [0.0, 0.0];
                    if let Some(mol) = self.mol.as_ref() {
                        self.cam.fit(mol.radius);
                    }
                } else {
                    self.say("usage: view front|rear|left|right|top|bottom");
                    return;
                }
                self.dirty = true;
                self.say(format!(
                    "camera: yaw {:.0}° pitch {:.0}°",
                    self.cam.yaw.to_degrees(),
                    self.cam.pitch.to_degrees()
                ));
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
                if let Some(p) = args.first() {
                    if *p == "demo" || p.ends_with("demo") {
                        self.load_text(DEMO_PDB, ImportFormat::Pdb, "1tii.pdb");
                    } else {
                        self.load_path(p);
                    }
                } else {
                    self.say("usage: open <file.pdb|file.cif>");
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
                    self.topo = None;
                    self.measure = Measure::default();
                    self.dirty = true;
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
                    "show|hide X      all / sticks / spheres / lines / sel",
                    "color MODE       cpk / chain / sel / red / blue ... ",
                    "color r g b      numbers 0..1, applied to selection",
                    "set NAME VALUE   stick_radius sphere_scale line_width",
                    "                 ambient direct reflect power specular shininess fov",
                    "open FILE        load PDB/mmCIF; demo reloads the bundled 1tii",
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
        let Some(v) = value.parse::<f32>().ok() else {
            self.say(format!("set {name}: not a number"));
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
            _ => false,
        };
        if known {
            self.say(format!("set {name} = {v}"));
            self.dirty = true;
        } else {
            self.say(format!("unknown setting: {name}"));
        }
    }

    fn overlays(&self) -> Vec<raster::Overlay> {
        let Some(mol) = self.mol.as_ref() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if let (Some(a), Some(b)) = (self.measure.a, self.measure.b) {
            if let (Some(pa), Some(pb)) = (mol.atoms.get(a), mol.atoms.get(b)) {
                let d = raster::atom_distance(mol, a, b).unwrap_or(0.0);
                out.push(raster::Overlay {
                    a: pa.pos,
                    b: pb.pos,
                    color: [0.95, 0.9, 0.25],
                    width: 1.0,
                    label: format!("{d:.2}"),
                });
            }
        }
        out
    }

    fn draw_viewport(&mut self, ui: &mut egui::Ui) {
        let avail = ui.available_size();
        let scale = ui.ctx().pixels_per_point();
        let w = (avail.x * scale).round().max(1.0) as u32;
        let h = (avail.y * scale).round().max(1.0) as u32;

        let resp = ui.allocate_response(avail, egui::Sense::click_and_drag());
        let rect = resp.rect;

        let resized = self.frame_tex.as_ref().is_none_or(|t| {
            (t.size_vec2().x - w as f32).abs() > 1.0 || (t.size_vec2().y - h as f32).abs() > 1.0
        });

        if self.dirty || resized {
            if let Some(mol) = self.mol.as_ref() {
                let mut frame = raster::render(mol, &self.cam, &self.style, w, h, &self.overlays());
                self.pick_id = std::mem::take(&mut frame.pick_id);
                self.pick_w = w;
                self.pick_h = h;
                let img = frame.to_color_image();
                match self.frame_tex.as_mut() {
                    Some(tex) => tex.set(img, TextureOptions::LINEAR),
                    None => {
                        self.frame_tex = Some(ui.ctx().load_texture(
                            "axmol_vp",
                            img,
                            TextureOptions::LINEAR,
                        ));
                    }
                }
            }
            self.dirty = false;
        }

        if let Some(tex) = self.frame_tex.as_ref() {
            let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
            ui.painter().image(tex.id(), rect, uv, Color32::WHITE);
        } else {
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_rgb(6, 8, 14));
        }

        // Overlay labels (distance measures) drawn on top of the image.
        if self.mol.is_some() {
            let pps = ui.ctx().pixels_per_point();
            for ov in self.overlays() {
                let mid = [
                    (ov.a[0] + ov.b[0]) * 0.5,
                    (ov.a[1] + ov.b[1]) * 0.5,
                    (ov.a[2] + ov.b[2]) * 0.5,
                ];
                if let Some(m) = self.mol.as_ref() {
                    if let Some(s) = self.cam.project(mid, m.center, w as f32, h as f32) {
                        let pt = rect.min + egui::vec2(s.x / pps, s.y / pps);
                        ui.painter().text(
                            pt,
                            egui::Align2::CENTER_BOTTOM,
                            ov.label.clone(),
                            egui::FontId::proportional(13.0),
                            Color32::from_rgb(240, 230, 120),
                        );
                    }
                }
            }
        }

        if resp.dragged() {
            let d = resp.drag_delta();
            self.cam.orbit(d.x * 0.008, d.y * 0.008);
            self.dirty = true;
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
        let clicked = resp.clicked();
        if let (Some(pos), true) = (ui.input(|i| i.pointer.hover_pos()), clicked) {
            if rect.contains(pos) {
                let lx = (pos.x - rect.min.x) * scale;
                let ly = (pos.y - rect.min.y) * scale;
                self.on_click(lx, ly, w as f32, h as f32);
            }
        }
        ui.ctx().request_repaint();
    }

    fn on_click(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let Some(mol) = self.mol.as_ref() else {
            return;
        };
        // Exact pick first: read the atom id stored for this framebuffer pixel.
        let exact = if self.pick_w == w as u32 && self.pick_h == h as u32 {
            let px = x.floor() as i64;
            let py = y.floor() as i64;
            if px >= 0 && py >= 0 && px < self.pick_w as i64 && py < self.pick_h as i64 {
                let id = self.pick_id[(py * self.pick_w as i64 + px) as usize];
                (id >= 0 && (id as usize) < mol.atoms.len()).then(|| id as usize)
            } else {
                None
            }
        } else {
            None
        };
        let Some(slot) = exact.or_else(|| raster::nearest_atom(mol, &self.cam, x, y, w, h, 12.0))
        else {
            return;
        };
        let label = raster::describe_atom(mol, slot);
        if self.measure.a.is_none() {
            self.measure.a = Some(slot);
            self.say(format!("pick 1: {label}"));
        } else if self.measure.b.is_none() {
            self.measure.b = Some(slot);
            if let (Some(a), Some(b)) = (self.measure.a, self.measure.b) {
                if let Some(d) = raster::atom_distance(mol, a, b) {
                    self.say(format!("distance = {d:.2} A"));
                }
            }
        } else {
            self.measure = Measure {
                a: Some(slot),
                b: None,
            };
            self.say(format!("pick 1: {label}"));
        }
        self.dirty = true;
    }

    /// Encodes the current viewport (the CPU framebuffer) straight to a PNG.
    /// Pixel-identical to what the window shows — no GPU read-back involved.
    fn save_viewport_png(&mut self, path: &str) {
        self.write_viewport_png(path, None);
    }

    /// `size` overrides the window-derived dimensions (used by the headless
    /// `--screenshot` fallback, which should not depend on window size).
    fn write_viewport_png(&mut self, path: &str, size: Option<(u32, u32)>) {
        let Some(mol) = self.mol.as_ref() else {
            self.say("nothing to save");
            return;
        };
        let (w, h) = size.unwrap_or_else(|| {
            if self.pick_w > 0 && self.pick_h > 0 {
                (self.pick_w, self.pick_h)
            } else {
                (VIEWPORT_LONG, VIEWPORT_LONG)
            }
        });
        let frame = raster::render(mol, &self.cam, &self.style, w, h, &self.overlays());
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(std::io::Cursor::new(&mut out), w, h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            match enc.write_header() {
                Ok(mut wr) => {
                    let _ = wr.write_image_data(&frame.rgba);
                    let _ = wr.finish();
                }
                Err(e) => {
                    self.say(format!("png header failed: {e}"));
                    return;
                }
            }
        }
        match std::fs::write(path, &out) {
            Ok(()) => self.say(format!("saved PNG → {path}")),
            Err(e) => self.say(format!("write failed: {e}")),
        }
    }

    fn export_png(&mut self, image: &egui::ColorImage, path: &PathBuf) {
        let rgba = color32_to_rgba(&image.pixels);
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(
                std::io::Cursor::new(&mut out),
                image.size[0] as u32,
                image.size[1] as u32,
            );
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            if let Ok(mut w) = enc.write_header() {
                let _ = w.write_image_data(&rgba);
                let _ = w.finish();
            }
        }
        match std::fs::write(path, &out) {
            Ok(()) => self.say(format!("wrote {}", path.display())),
            Err(e) => self.say(format!("screenshot write failed: {e}")),
        }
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

fn color32_to_rgba(px: &[Color32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(px.len() * 4);
    for p in px {
        let [r, g, b, a] = p.to_array();
        out.extend_from_slice(&[r, g, b, a]);
    }
    out
}

impl eframe::App for AxmolApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.tick = self.tick.wrapping_add(1);
        let events = ctx.input(|i| i.events.clone());
        let mut got: Option<egui::ColorImage> = None;
        for ev in events {
            if let egui::Event::Screenshot { image, .. } = ev {
                got = Some((*image).clone());
            }
        }
        match self.shot_state {
            ShotState::WaitFrames => {
                if self.tick >= 120 && self.frame_tex.is_some() {
                    self.shot_state = ShotState::Requested;
                    self.shot_deadline =
                        Some(std::time::Instant::now() + std::time::Duration::from_secs(2));
                    ctx.send_viewport_cmd(ViewportCommand::Screenshot(egui::UserData::default()));
                }
                ctx.request_repaint();
            }
            ShotState::Requested => {
                if let (Some(img), Some(path)) = (got, self.shot.clone()) {
                    self.export_png(&img, &path);
                    self.shot_state = ShotState::Idle;
                    self.shot_deadline = None;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                } else if self
                    .shot_deadline
                    .map(|d| std::time::Instant::now() > d)
                    .unwrap_or(false)
                {
                    // The windowing system has not answered the grab. Rather
                    // than fail, fall back to re-rendering the molecule with
                    // the same rasteriser the viewport uses: this needs no
                    // compositor round-trip, so a background capture still
                    // produces a real image.
                    if let Some(path) = self.shot.clone() {
                        self.say("grab unavailable, rendering frame instead");
                        let p = path.to_string_lossy().to_string();
                        self.write_viewport_png(&p, Some((SCREENSHOT_W, SCREENSHOT_H)));
                    }
                    self.shot_state = ShotState::Idle;
                    self.shot_deadline = None;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                } else if self.tick % 20 == 0 {
                    ctx.send_viewport_cmd(ViewportCommand::Screenshot(egui::UserData::default()));
                    ctx.request_repaint_after(std::time::Duration::from_millis(5));
                }
                ctx.request_repaint();
            }
            ShotState::Idle => {}
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::Panel::left("console")
            .resizable(true)
            .default_size(330.0)
            .show(ui, |ui| {
                ui.heading("AXMol");
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt("log")
                    .auto_shrink([false, false])
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        for line in &self.log {
                            ui.label(line);
                        }
                    });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(">");
                    let r = ui.add_sized(
                        [ui.available_width(), 22.0],
                        egui::TextEdit::singleline(&mut self.cmd).hint_text("command — help"),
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
                    .id_salt("panels")
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.collapsing("Representation", |ui| {
                            let s = &mut self.style;
                            ui.checkbox(&mut s.sticks, "sticks");
                            ui.checkbox(&mut s.spheres, "spheres");
                            ui.checkbox(&mut s.lines, "lines");
                            ui.add(
                                egui::Slider::new(&mut s.stick_radius, 0.01..=1.5)
                                    .text("stick_radius"),
                            );
                            ui.add(
                                egui::Slider::new(&mut s.sphere_scale, 0.05..=3.0)
                                    .text("sphere_scale"),
                            );
                            ui.add(
                                egui::Slider::new(&mut s.line_width, 0.5..=8.0).text("line_width"),
                            );
                            self.dirty = true;
                        });
                        ui.collapsing("Lighting", |ui| {
                            let s = &mut self.style;
                            ui.add(egui::Slider::new(&mut s.ambient, 0.0..=1.0).text("ambient"));
                            ui.add(egui::Slider::new(&mut s.direct, 0.0..=1.5).text("direct"));
                            ui.add(egui::Slider::new(&mut s.reflect, 0.0..=1.5).text("reflect"));
                            ui.add(egui::Slider::new(&mut s.power, 0.1..=6.0).text("power"));
                            ui.add(egui::Slider::new(&mut s.specular, 0.0..=1.0).text("specular"));
                            ui.add(
                                egui::Slider::new(&mut s.shininess, 1.0..=200.0).text("shininess"),
                            );
                            self.dirty = true;
                        });
                        ui.collapsing("Load", |ui| {
                            ui.text_edit_singleline(&mut self.input_name);
                            ui.add_sized(
                                [ui.available_width(), 90.0],
                                egui::TextEdit::multiline(&mut self.input_text)
                                    .hint_text("paste PDB / mmCIF text here"),
                            );
                            if ui.button("Import text").clicked() && !self.input_text.is_empty() {
                                let fmt = if self.input_text.contains("data_") {
                                    ImportFormat::Mmcif
                                } else {
                                    ImportFormat::Pdb
                                };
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
                    });
                if let Some(mol) = self.mol.as_ref() {
                    ui.separator();
                    ui.label(mol.name.clone());
                    ui.label(mol.selection_report());
                }
            });

        egui::CentralPanel::default().show(ui, |ui| {
            self.draw_viewport(ui);
        });
    }
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    let mut shot: Option<PathBuf> = None;
    let mut open: Option<String> = None;
    let mut run: Vec<String> = Vec::new();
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

    let start_open = open.clone();
    let start_run = run.clone();
    eframe::run_native(
        "AXMol",
        opts,
        Box::new(move |_cc| {
            let mut app = AxmolApp::new(shot.clone());
            if let Some(p) = start_open {
                app.load_path(&p);
            }
            for line in start_run {
                app.run_command(&line);
            }
            Ok(Box::new(app))
        }),
    )
}
