use axmol_app::{
    elements,
    scene::{Camera, ProjectionMode},
    surface::{SurfaceDrawMode, SurfaceKind},
};
use axmol_io::{ImportFormat, ImportedStructure, PartialChargeSource};

use crate::{
    AxmolApp, CAMERA_HELP, CAMERA_PRESETS, alignment, appearance,
    command::{self, Command},
    export_structure, graph_view,
    measurement::{self, Measurement},
    mouse_mode, movie, object_panel, selftest, sequence_panel, session,
};

impl AxmolApp {
    #[expect(
        clippy::too_many_lines,
        reason = "the console dispatcher keeps command aliases and argument handling together"
    )]
    pub(crate) fn run_command(&mut self, raw: &str) {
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
            "jpg" | "jpeg" | "tif" | "tiff" | "pdf" | "svg" | "export_image" => {
                let arguments = line[cmd.len()..].trim();
                if arguments.is_empty() && cmd.eq_ignore_ascii_case("export_image") { self.image_controls.open = true; }
                else if let Err(error) = self.image_console(cmd,arguments) { self.say(error); }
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
                    "lighting [soft|classic|flat|matte|gloss]  change viewport lighting",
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
                    "save FILE   write structure text or an AXMol session (help save)",
                    "png [FILE]   export a viewport or render a PNG (help png)",
                    "export_image   open image export (png, jpg, tiff, svg, pdf)",
                    export_structure::EXPORT_STRUCTURE_USAGE,
                    export_structure::EXPORT_RECORDS_USAGE,
                    "view DIR|centre  front/rear/left/right/top/bottom; centre recentres",
                    "reinitialize [scope] [, target]   restore defaults (help reinitialize)",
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
            "export_image" | "jpg" | "jpeg" | "tif" | "tiff" | "pdf" | "svg" => {
                self.say(format!("{name} PATH [--width N --height N | --width-mm W --height-mm H] [--dpi N] [--bg white|black|transparent|#RRGGBB] [--aa 1|4|16] [--ao on|off]"));
                self.say("JPEG only: --quality 1..100. Example: tiff figure.tiff --width-mm 180 --height-mm 120 --dpi 600");
                return true;
            }
            "png" => {
                self.png_help();
                return true;
            }
            "save" => {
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
                "Use mouse editing, then Ctrl + left drag to move atoms. Press Escape to cancel or use undo after moving.",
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
            "reinitialize" => &[
                "reinitialize [everything]   clear the session and undo history permanently",
                "reinitialize style|colors|representations [, all|active|#ID|name|sele]",
                "reinitialize settings|camera|lighting|selections|measurements|labels|animation|ui",
                "Partial resets support undo. Selection targets keep object-wide materials.",
            ],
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
}
