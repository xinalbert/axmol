//! Typed commands shared by the desktop controls, scripts and console.

use std::path::Path;

use axmol_io::{GraphFormat, ImportFormat};

use crate::{
    AxmolApp, CAMERA_PRESETS, DEMO_PDB, SidebarPanel,
    appearance::Appearance,
    dssp_job, elements,
    graph_view::GraphCommand,
    labels::LabelContent,
    named_color,
    object_panel::SelectionStyle,
    object_tree::{NodeId, Palette},
    scalar_color::ScalarField,
    scene::{AromaticStyle, BondDisplay, BondValence, ProjectionMode, Representation},
    selection_ui::{PickMode, is_sele},
    sequence_panel::SequenceCommand,
};

pub(super) const GROMACS_HELP: &str =
    "open_gromacs \"TOPOLOGY.top|itp\" \"COORDINATES.gro\"   load a processed topology and GRO";

pub(super) const MD_TOPOLOGY_HELP: &str = "open_topology \"TOPOLOGY.prmtop|parm7|psf\" \"COORDINATES.inpcrd|rst7|pdb|dcd\"   load a paired MD structure";

#[derive(Clone, Copy)]
pub(super) enum Command<'a> {
    Load(&'a Path),
    LoadTopology {
        gromacs: bool,
        topology: &'a Path,
        coordinates: &'a Path,
    },
    Append(&'a Path),
    LoadText {
        text: &'a str,
        format: ImportFormat,
        name: &'a str,
    },
    Select(Selection<'a>),
    Sequence(SequenceCommand<'a>),
    LoadGraph(GraphFormat, &'a str),
    Graph(GraphCommand),
    Color(Color<'a>),
    Projection(ProjectionMode),
    Appearance(Appearance),
    BondDisplay(BondDisplaySetting),
    Scene(crate::object_panel::SceneCommand<'a>),
    Dssp(dssp_job::Action),
    Jobs(bool),
    Orientation([[f32; 3]; 3]),
    Pan([f32; 2]),
    Zoom(f32),
    Center(CameraTarget<'a>),
    Frame(CameraTarget<'a>, bool),
    Panel(Option<SidebarPanel>),
}

#[derive(Clone, Copy)]
pub(super) enum BondDisplaySetting {
    Valence(BondValence),
    Aromatic(AromaticStyle),
    Spacing(f32),
}

impl BondDisplaySetting {
    pub(super) fn parse(name: &str, value: &str) -> Option<Result<Self, &'static str>> {
        Some(match (name, value) {
            ("bond_valence", "offset") => Ok(Self::Valence(BondValence::Offset)),
            ("bond_valence", "symmetric") => Ok(Self::Valence(BondValence::Symmetric)),
            ("bond_valence", "off") => Ok(Self::Valence(BondValence::Off)),
            ("bond_valence", _) => Err("set bond_valence: expected offset, symmetric, or off"),
            ("aromatic_style", "dashed") => Ok(Self::Aromatic(AromaticStyle::Dashed)),
            ("aromatic_style", "solid") => Ok(Self::Aromatic(AromaticStyle::Solid)),
            ("aromatic_style", _) => Err("set aromatic_style: expected dashed or solid"),
            ("bond_spacing", _) => value
                .parse::<f32>()
                .map(Self::Spacing)
                .map_err(|_| "set bond_spacing: expected a multiplier from 0.5 to 3.0"),
            _ => return None,
        })
    }

    fn words(self) -> (&'static str, String) {
        match self {
            Self::Valence(mode) => (
                "bond_valence",
                match mode {
                    BondValence::Offset => "offset",
                    BondValence::Symmetric => "symmetric",
                    BondValence::Off => "off",
                }
                .into(),
            ),
            Self::Aromatic(mode) => (
                "aromatic_style",
                match mode {
                    AromaticStyle::Dashed => "dashed",
                    AromaticStyle::Solid => "solid",
                }
                .into(),
            ),
            Self::Spacing(value) => ("bond_spacing", value.to_string()),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum CameraTarget<'a> {
    All,
    Active,
    Selected,
    Node(NodeId),
    Name(&'a str),
}

impl<'a> CameraTarget<'a> {
    pub(super) const KEYWORDS: [&'static str; 3] = ["all", "active", "sele"];

    fn parse(argument: &'a str) -> Result<Self, String> {
        if let Some(quoted) = argument.strip_prefix('"') {
            return quoted
                .strip_suffix('"')
                .filter(|name| !name.is_empty())
                .map(Self::Name)
                .ok_or_else(|| "usage: quote the complete scene name".into());
        }
        if let Some(id) = argument.strip_prefix('#') {
            return id
                .parse()
                .map(Self::Node)
                .map_err(|_| "usage: # followed by an ID from scene list".into());
        }
        Ok(match argument.to_ascii_lowercase().as_str() {
            "" | "all" => Self::All,
            "active" => Self::Active,
            "sele" | "(sele)" => Self::Selected,
            _ => Self::Name(argument),
        })
    }

    pub(super) fn console_text(self) -> String {
        match self {
            Self::All => "all".into(),
            Self::Active => "active".into(),
            Self::Selected => "sele".into(),
            Self::Node(id) => format!("#{id}"),
            Self::Name(name) => format!("\"{name}\""),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Selection<'a> {
    Expression(&'a str),
    SceneExpression(&'a str),
    Named(&'a str, &'a str),
    Toggle(axmol_app::SceneAtomRef),
    ToggleAt(NodeId, usize),
    Count,
    Clear,
    Invert,
    Mode(PickMode),
    Highlight(bool),
    Labels(bool),
    LabelBy(LabelContent),
    Display(Representation, bool),
    Color(Palette),
}

#[derive(Clone, Copy)]
pub(super) enum Color<'a> {
    Element,
    Chain,
    Grey,
    Solid { rgb: [f32; 3], label: &'a str },
    Scalar(ScalarField, Option<[f64; 2]>),
}

impl<'a> Command<'a> {
    pub(super) const fn demo() -> Self {
        Self::LoadText {
            text: DEMO_PDB,
            format: ImportFormat::Pdb,
            name: "1tii.pdb",
        }
    }

    pub(super) fn parse(name: &str, arguments: &'a str) -> Option<Result<Self, String>> {
        Some(match name {
            "open" | "load" | "append" => {
                let path = arguments
                    .strip_prefix('"')
                    .and_then(|value| value.strip_suffix('"'))
                    .unwrap_or(arguments);
                match (name, path) {
                    ("append", _) => Ok(Self::Append(Path::new(path))),
                    (_, "demo") => Ok(Self::demo()),
                    (_, "") => Err(
                        "usage: open <structure, FASTA, SMILES, InChI, .axmol session or .dx file>"
                            .into(),
                    ),
                    _ => Ok(Self::Load(Path::new(path))),
                }
            }
            "open_smiles" => parse_graph(GraphFormat::Smiles, arguments),
            "open_inchi" => parse_graph(GraphFormat::Inchi, arguments),
            "graph" => GraphCommand::parse(arguments).map(Self::Graph),
            "open_gromacs" => parse_topology_paths(arguments, true),
            "open_topology" => parse_topology_paths(arguments, false),
            "demo" => Ok(Self::demo()),
            "jobs" => match arguments.to_ascii_lowercase().as_str() {
                "" => Ok(Self::Jobs(false)),
                "cancel" => Ok(Self::Jobs(true)),
                _ => Err("usage: jobs [cancel]".into()),
            },
            "select" => Selection::parse_expression(arguments).map(Self::Select),
            "create" => Selection::parse_named(arguments).map(Self::Select),
            "sele" => Selection::parse_control(arguments).map(Self::Select),
            "sequence" => SequenceCommand::parse(arguments).map(Self::Sequence),
            "unselect" => Ok(Self::Select(Selection::Clear)),
            "invert" => Ok(Self::Select(Selection::Invert)),
            "color" => {
                if let Some((color, scope)) = arguments.rsplit_once(',')
                    && is_sele(scope)
                {
                    Color::parse(color).and_then(|color| {
                        let palette = match color {
                            Color::Element => Palette::Element,
                            Color::Chain => Palette::Chain,
                            Color::Grey => Palette::Solid([0.75; 3]),
                            Color::Solid { rgb, .. } => Palette::Solid(rgb),
                            Color::Scalar(..) => {
                                return Err(
                                    "use an element, chain, named or RGB color for sele".into()
                                );
                            }
                        };
                        Ok(Self::Select(Selection::Color(palette)))
                    })
                } else {
                    Color::parse(arguments).map(Self::Color)
                }
            }
            "scene" => crate::object_panel::SceneCommand::parse(arguments).map(Self::Scene),
            "orientation" => parse_orientation(arguments).map(Self::Orientation),
            "pan" => parse_pan(arguments).map(Self::Pan),
            "zoom" | "orient" => match arguments.parse::<f32>() {
                Ok(value) if name == "zoom" && !value.is_finite() => {
                    Err("zoom scale must be finite".into())
                }
                // Integer scene IDs use an explicit prefix to keep `zoom N` replayable.
                Ok(value) if name == "zoom" => Ok(Self::Zoom(value.max(0.05))),
                _ => CameraTarget::parse(arguments)
                    .map(|target| Self::Frame(target, name == "orient")),
            },
            "center" | "centre"
                if !arguments.is_empty()
                    && !CAMERA_PRESETS
                        .iter()
                        .any(|(direction, _, _)| direction.eq_ignore_ascii_case(arguments)) =>
            {
                CameraTarget::parse(arguments).map(Self::Center)
            }
            "panel" => {
                if arguments == "hide" {
                    Ok(Self::Panel(None))
                } else {
                    SidebarPanel::ALL
                        .into_iter()
                        .find(|panel| panel.title().eq_ignore_ascii_case(arguments))
                        .map(|panel| Self::Panel(Some(panel)))
                        .ok_or_else(|| {
                            "usage: panel scene|representation|measurements|load|hide".into()
                        })
                }
            }
            "appearance" => Appearance::window(arguments).map(Self::Appearance),
            "lighting" => Appearance::lighting(arguments).map(Self::Appearance),
            "background" | "bg_color" => Appearance::background(arguments).map(Self::Appearance),
            "dssp" => dssp_job::Action::parse(arguments).map(Self::Dssp),
            _ => return None,
        })
    }
}

fn parse_graph(format: GraphFormat, arguments: &str) -> Result<Command<'_>, String> {
    if arguments.is_empty() {
        return Err(match format {
            GraphFormat::Smiles => crate::graph_view::SMILES_HELP,
            GraphFormat::Inchi => crate::graph_view::INCHI_HELP,
        }
        .into());
    }
    Ok(Command::LoadGraph(format, arguments))
}

fn parse_topology_paths(arguments: &str, gromacs: bool) -> Result<Command<'_>, String> {
    fn take_path(input: &str) -> Option<(&Path, &str)> {
        let (path, rest) = if let Some(quoted) = input.strip_prefix('"') {
            let (path, rest) = quoted.split_once('"')?;
            if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
                return None;
            }
            (path, rest)
        } else {
            input.split_once(char::is_whitespace).unwrap_or((input, ""))
        };
        (!path.is_empty()).then(|| (Path::new(path), rest.trim_start()))
    }
    let help = if gromacs {
        GROMACS_HELP
    } else {
        MD_TOPOLOGY_HELP
    };
    let usage = || format!("usage: {help}");
    let (topology, rest) = take_path(arguments).ok_or_else(usage)?;
    let (coordinates, tail) = take_path(rest).ok_or_else(usage)?;
    if !tail.is_empty() {
        return Err(usage());
    }
    Ok(Command::LoadTopology {
        gromacs,
        topology,
        coordinates,
    })
}

impl<'a> Selection<'a> {
    fn parse_expression(arguments: &'a str) -> Result<Self, String> {
        if let Some((target, expression)) = arguments.split_once(',')
            && !target.trim().contains(char::is_whitespace)
            && !target.contains('"')
        {
            if is_sele(target) {
                Ok(Self::SceneExpression(expression.trim()))
            } else {
                Self::parse_named(arguments)
            }
        } else if is_sele(arguments) {
            Ok(Self::Count)
        } else {
            Ok(Self::Expression(arguments))
        }
    }

    fn parse_named(arguments: &'a str) -> Result<Self, String> {
        let (name, expression) = arguments
            .split_once(',')
            .map(|(name, expression)| (name.trim(), expression.trim()))
            .filter(|(name, expression)| !name.is_empty() && !expression.is_empty())
            .ok_or("usage: select NAME, EXPR (or create NAME, EXPR)")?;
        if is_sele(name) {
            return Err("sele is the current selection; use select sele, EXPR".into());
        }
        Ok(Self::Named(name, expression))
    }

    fn parse_control(arguments: &str) -> Result<Self, String> {
        match arguments.split_whitespace().collect::<Vec<_>>().as_slice() {
            [] | ["count"] => Ok(Self::Count),
            ["clear"] => Ok(Self::Clear),
            ["mode", "atom"] => Ok(Self::Mode(PickMode::Atom)),
            ["mode", "residue"] => Ok(Self::Mode(PickMode::Residue)),
            ["toggle", node, atom] => Ok(Self::ToggleAt(
                node.parse().map_err(|_| "expected a scene node ID")?,
                atom.parse()
                    .map_err(|_| "expected a zero-based atom index")?,
            )),
            ["highlight", "show"] => Ok(Self::Highlight(true)),
            ["highlight", "hide"] => Ok(Self::Highlight(false)),
            ["label", "show"] => Ok(Self::Labels(true)),
            ["label", "hide" | "clear"] => Ok(Self::Labels(false)),
            ["label", "by", field] => LabelContent::parse(field)
                .map(Self::LabelBy)
                .ok_or_else(|| format!("unknown label field {field}; use help scene label")),
            _ => Err("usage: sele [count|clear|mode|toggle|highlight|label]; see help sele".into()),
        }
    }
}

fn parse_orientation(arguments: &str) -> Result<[[f32; 3]; 3], String> {
    let values = arguments
        .split_whitespace()
        .map(str::parse::<f32>)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| "orientation needs nine axis components")?;
    let &[rx, ry, rz, ux, uy, uz, bx, by, bz] = values.as_slice() else {
        return Err("orientation needs nine axis components".into());
    };
    Ok([[rx, ry, rz], [ux, uy, uz], [bx, by, bz]])
}

fn parse_pan(arguments: &str) -> Result<[f32; 2], String> {
    let mut values = arguments.split_whitespace();
    match (values.next(), values.next(), values.next()) {
        (Some(x), Some(y), None) => x
            .parse()
            .and_then(|x| y.parse().map(|y| [x, y]))
            .map_err(|_| pan_usage()),
        _ => Err(pan_usage()),
    }
}

fn pan_usage() -> String {
    "usage: pan <finite X offset> <finite Y offset> in viewport pixels".into()
}

pub(super) fn show_hide(show: bool) -> &'static str {
    if show { "show" } else { "hide" }
}

pub(super) fn rgb_text([r, g, b]: [f32; 3]) -> String {
    format!("{r} {g} {b}")
}

pub(super) fn palette_text(palette: Palette) -> String {
    match palette {
        Palette::Element => "element".into(),
        Palette::Chain => "chain".into(),
        Palette::Solid(rgb) => rgb_text(rgb),
    }
}

impl Command<'_> {
    pub(super) fn console_text(self, app: &AxmolApp) -> String {
        match self {
            Self::Load(path) => format!("open \"{}\"", path.display()),
            Self::LoadTopology {
                gromacs,
                topology,
                coordinates,
            } => format!(
                "{} \"{}\" \"{}\"",
                if gromacs {
                    "open_gromacs"
                } else {
                    "open_topology"
                },
                topology.display(),
                coordinates.display()
            ),
            Self::Append(path) => format!("append \"{}\"", path.display()),
            Self::LoadText {
                text,
                format: ImportFormat::Pdb,
                name: "1tii.pdb",
            } if text == DEMO_PDB => "demo".into(),
            Self::LoadText { text, format, name } => {
                let payload = serde_json::json!([name, text]);
                format!("import_text {format} {payload}")
            }
            Self::Select(selection) => selection.console_text(app),
            Self::LoadGraph(GraphFormat::Smiles, text) => format!("open_smiles {text}"),
            Self::LoadGraph(GraphFormat::Inchi, text) => format!("open_inchi {text}"),
            Self::Graph(command) => command.console_text(),
            Self::Sequence(sequence) => sequence.console_text(),
            Self::Color(color) => format!("color {}", color.console_text()),
            Self::Projection(mode) => format!("projection {}", mode.name()),
            Self::Appearance(appearance) => appearance.console_text(),
            Self::BondDisplay(setting) => {
                let (name, value) = setting.words();
                format!("set {name} {value}")
            }
            Self::Scene(scene) => scene.console_text(),
            Self::Dssp(action) => format!("dssp {}", action.name()),
            Self::Jobs(cancel) => if cancel { "jobs cancel" } else { "jobs" }.into(),
            Self::Orientation(axes) => {
                let [right, up, back] = axes.map(rgb_text);
                format!("orientation {right} {up} {back}")
            }
            Self::Pan([x, y]) => format!("pan {x} {y}"),
            Self::Zoom(value) => format!("zoom {value}"),
            Self::Center(target) => format!("center {}", target.console_text()),
            Self::Frame(target, orient) => {
                let command = if orient { "orient" } else { "zoom" };
                format!("{command} {}", target.console_text())
            }
            Self::Panel(panel) => format!(
                "panel {}",
                panel.map_or_else(|| "hide".into(), |panel| panel.title().to_ascii_lowercase())
            ),
        }
    }
}

impl Selection<'_> {
    fn console_text(self, app: &AxmolApp) -> String {
        match self {
            Self::Expression(expression) => format!("select {expression}"),
            Self::SceneExpression(expression) => format!("select sele, {expression}"),
            Self::Named(name, expression) => format!("select {name}, {expression}"),
            Self::Toggle(atom) => app
                .displayed_objects()
                .find(|(file, _)| file.identity() == Some((atom.object(), atom.instance())))
                .and_then(|(file, _)| {
                    let object = app.document.object(atom.object()).ok()?;
                    let slot = object.topology().atom_index(atom.atom())?.get();
                    Some(Self::ToggleAt(file.node, slot).console_text(app))
                })
                .unwrap_or_default(),
            Self::ToggleAt(node, slot) => format!("sele toggle {node} {slot}"),
            Self::Count => "sele count".into(),
            Self::Clear => "unselect".into(),
            Self::Invert => "invert".into(),
            Self::Mode(mode) => format!(
                "sele mode {}",
                match mode {
                    PickMode::Atom => "atom",
                    PickMode::Residue => "residue",
                }
            ),
            Self::Highlight(show) => format!("sele highlight {}", show_hide(show)),
            Self::Labels(show) => format!("sele label {}", show_hide(show)),
            Self::LabelBy(content) => format!("sele label by {}", content.name()),
            Self::Display(kind, show) => format!("{} {}, sele", show_hide(show), kind.name()),
            Self::Color(palette) => format!("color {}, sele", palette_text(palette)),
        }
    }
}

impl<'a> Color<'a> {
    fn console_text(self) -> String {
        match self {
            Self::Element => "element".into(),
            Self::Chain => "chain".into(),
            Self::Grey => "all".into(),
            Self::Solid { rgb, .. } => rgb_text(rgb),
            Self::Scalar(field, None) => field.name().into(),
            Self::Scalar(field, Some([min, max])) => format!("{} {min} {max}", field.name()),
        }
    }

    pub(super) fn parse(arguments: &'a str) -> Result<Self, String> {
        let args: Vec<_> = arguments
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|arg| !arg.is_empty())
            .collect();
        match args.as_slice() {
            ["by", "element"] => return Ok(Self::Element),
            ["by", "chain"] => return Ok(Self::Chain),
            ["by", ..] => return Err("usage: color by element|chain".into()),
            _ => {}
        }
        let mode = args.first().copied().unwrap_or("cpk");
        if let Some(field) = ScalarField::ALL
            .into_iter()
            .find(|field| field.name() == mode)
        {
            let limits = match &args[1..] {
                [] => None,
                [min, max] => {
                    let min = min.parse::<f64>().ok();
                    let max = max.parse::<f64>().ok();
                    let (Some(min), Some(max)) = (min, max) else {
                        return Err("scalar color range needs two finite numbers".into());
                    };
                    Some([min, max])
                }
                _ => return Err(format!("usage: color {} [minimum maximum]", field.name())),
            };
            return Ok(Self::Scalar(field, limits));
        }
        Ok(match mode {
            "cpk" | "element" => Self::Element,
            "chain" | "spectrum" => Self::Chain,
            "all" if args.len() == 1 => Self::Grey,
            label => {
                let rgb = if let Ok(red) = label.parse::<f32>() {
                    let green = args.get(1).and_then(|value| value.parse().ok());
                    let blue = args.get(2).and_then(|value| value.parse().ok());
                    let (Some(green), Some(blue)) = (green, blue) else {
                        return Err("colour needs three numbers 0..1".into());
                    };
                    let rgb = [red, green, blue];
                    if !rgb.into_iter().all(f32::is_finite) {
                        return Err("colour needs three finite numbers 0..1".into());
                    }
                    rgb.map(|value| value.clamp(0.0, 1.0))
                } else {
                    named_color(label).ok_or_else(|| unknown_color(label))?
                };
                Self::Solid { rgb, label }
            }
        })
    }
}

fn unknown_color(label: &str) -> String {
    let prefix = label.to_ascii_lowercase();
    let mut nearby: Vec<_> = elements::color_names()
        .into_iter()
        .filter(|name| name.starts_with(&prefix))
        .take(6)
        .collect();
    if nearby.is_empty() {
        nearby = vec!["carbon", "nitrogen", "oxygen", "yellow", "white", "gray"];
    }
    format!("unknown color {label} (try: {})", nearby.join(", "))
}

impl AxmolApp {
    pub(super) fn execute(&mut self, command: Command<'_>) -> Result<(), String> {
        use crate::import_jobs::{Mode, Request};

        match command {
            Command::Load(path) => self.queue_import(Request::Path(path.to_path_buf()), Mode::Open),
            Command::LoadTopology {
                gromacs,
                topology,
                coordinates,
            } => self.queue_import(
                Request::Topology {
                    gromacs,
                    topology: topology.to_path_buf(),
                    coordinates: coordinates.to_path_buf(),
                },
                Mode::Open,
            ),
            Command::Append(path) => {
                self.queue_import(Request::Path(path.to_path_buf()), Mode::Append)
            }
            Command::LoadText { text, format, name } => self.queue_import(
                Request::Text {
                    text: text.to_owned(),
                    format,
                    name: name.to_owned(),
                },
                Mode::Open,
            ),
            Command::Jobs(cancel) => {
                if cancel {
                    self.cancel_jobs();
                } else {
                    self.job_status();
                }
                Ok(())
            }
            Command::Select(selection) => self.apply_selection(selection),
            Command::LoadGraph(format, text) => {
                self.queue_import(Request::Graph(format, text.to_owned()), Mode::Open)
            }
            Command::Graph(command) => self.execute_graph(command),
            Command::Sequence(command) => self.execute_sequence(command),
            Command::Projection(mode) => {
                if self.cam.projection != mode {
                    self.cam.projection = mode;
                    self.dirty = true;
                }
                Ok(())
            }
            Command::Color(color) => self.apply_color(color),
            Command::Appearance(appearance) => {
                self.execute_appearance(appearance);
                Ok(())
            }
            Command::BondDisplay(setting) => {
                let display = &mut self.style.bond_display;
                match setting {
                    BondDisplaySetting::Valence(mode) => display.valence = mode,
                    BondDisplaySetting::Aromatic(mode) => display.aromatic = mode,
                    BondDisplaySetting::Spacing(value) => {
                        if !BondDisplay::SPACING.contains(&value) {
                            return Err(
                                "set bond_spacing: expected a multiplier from 0.5 to 3.0".into()
                            );
                        }
                        display.spacing = value;
                    }
                }
                self.invalidate_geometry();
                let (name, value) = setting.words();
                self.say(format!("set {name} = {value}"));
                Ok(())
            }
            Command::Dssp(action) => self.set_dssp(action),
            Command::Scene(command) => self.execute_scene(command),
            Command::Orientation(axes) => {
                self.cam.set_orientation(axes)?;
                self.dirty = true;
                Ok(())
            }
            Command::Pan(offset) => {
                if !offset.into_iter().all(f32::is_finite) {
                    return Err(pan_usage());
                }
                self.cam.pan = offset;
                self.dirty = true;
                Ok(())
            }
            Command::Zoom(value) => {
                self.cam.zoom = value;
                self.dirty = true;
                Ok(())
            }
            Command::Center(target) => self.center_target(target),
            Command::Frame(target, orient) => self.frame_target(target, orient),
            Command::Panel(panel) => {
                self.sidebar_panel = panel;
                Ok(())
            }
        }
    }

    pub(super) fn submit(&mut self, command: Command<'_>) {
        let line = command.console_text(self);
        if !line.is_empty() {
            self.record_command(&line);
        }
        self.submit_quiet(command);
    }

    pub(super) fn record_command(&mut self, line: &str) {
        self.finish_camera_gestures(false, false);
        self.flush_control_command();
        self.echo_command(line);
    }

    pub(super) fn echo_command(&mut self, line: &str) {
        self.say(format!("> {line}"));
    }

    pub(super) fn submit_quiet(&mut self, command: Command<'_>) {
        if let Err(error) = self.execute(command) {
            self.say(error);
        }
    }

    fn apply_selection(&mut self, selection: Selection<'_>) -> Result<(), String> {
        match selection {
            Selection::Expression(expression) => return self.select_expr(expression),
            Selection::SceneExpression(expression) => return self.select_scene(expression),
            Selection::Named(name, expression) => return self.define_selection(name, expression),
            Selection::Toggle(atom) => return self.toggle_selected(atom),
            Selection::ToggleAt(node, slot) => {
                let (object, instance) = self
                    .displayed_objects()
                    .find(|(file, _)| file.node == node)
                    .and_then(|(file, _)| file.identity())
                    .ok_or("unknown scene object")?;
                let topology = self
                    .document
                    .object(object)
                    .map_err(|error| error.to_string())?
                    .topology();
                let key = topology
                    .atoms()
                    .get(slot)
                    .ok_or("atom index is outside the active record")?
                    .key();
                let atom = self
                    .document
                    .scene_atom(instance, key)
                    .ok_or("atom is no longer loaded")?;
                return self.toggle_selected(atom);
            }
            Selection::Count => self.report_sele(),
            Selection::Clear => {
                self.clear_sele();
                self.say("selection cleared");
            }
            Selection::Invert => {
                if let Some(mol) = self.mol.as_mut() {
                    let mask: Vec<_> = mol.selected.iter().map(|&selected| !selected).collect();
                    let count = mask.iter().filter(|&&selected| selected).count();
                    mol.set_selection(mask);
                    self.say(format!("inverted: {count} atoms selected"));
                }
                self.invalidate_geometry();
            }
            Selection::Mode(mode) => self.sele.mode = mode,
            Selection::Highlight(show) => self.highlight_sele(show),
            Selection::Labels(show) => self.sele.labels = show.then_some(LabelContent::AtomName),
            Selection::LabelBy(content) => self.sele.labels = Some(content),
            Selection::Display(kind, show) => return self.display_sele(kind, show),
            Selection::Color(palette) => return self.style_sele(SelectionStyle::Color(palette)),
        }
        Ok(())
    }

    fn apply_color(&mut self, color: Color<'_>) -> Result<(), String> {
        let mol = self.mol.as_mut().ok_or("load a molecule first")?;
        match color {
            Color::Element => mol.color_cpk(),
            Color::Chain => mol.color_chain(),
            Color::Grey => {
                mol.color_all([0.75; 3]);
                self.say("coloured all atoms grey");
            }
            Color::Solid { rgb, label } => {
                let count = mol.selected.iter().filter(|&&selected| selected).count();
                if count == 0 {
                    mol.color_all(rgb);
                    self.say(format!("coloured all atoms {label}"));
                } else {
                    mol.color_selected(rgb);
                    self.say(format!(
                        "coloured {count} selected atoms {label} [{}] [{}] [{}]",
                        rgb[0], rgb[1], rgb[2]
                    ));
                }
            }
            Color::Scalar(field, limits) => return self.apply_scalar_color(field, limits),
        }
        self.invalidate_geometry();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn center_targets_and_standard_views_keep_distinct_command_paths() {
        assert!(matches!(
            Command::parse("center", "#3"),
            Some(Ok(Command::Center(CameraTarget::Node(3))))
        ));
        assert!(matches!(
            Command::parse("centre", "all"),
            Some(Ok(Command::Center(CameraTarget::All)))
        ));
        for direction in ["front", "rear", "left", "right", "top", "bottom"] {
            assert!(Command::parse("center", direction).is_none());
            assert!(Command::parse("centre", direction).is_none());
        }
    }

    #[test]
    fn crambin_selection_and_color_match_the_windowless_session() {
        use axmol_app::{
            DistanceMode,
            commands::{Color as AtomColor, Command as SessionCommand, SelectionQuery, Session},
        };

        let path = Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../axmol-io/tests/fixtures/rcsb/1crn.pdb"
        ));
        let query = "chain A and name CA";
        let mut session = Session::new();
        session
            .execute(SessionCommand::Load {
                path,
                name: Some("crambin"),
                replace: false,
            })
            .unwrap();
        session
            .execute(SessionCommand::Select {
                name: "trace",
                expression: query,
            })
            .unwrap();
        session
            .execute(SessionCommand::Color {
                color: AtomColor::parse("cyan").unwrap(),
                selection: Some("trace"),
            })
            .unwrap();

        let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        app.execute(Command::Load(path)).unwrap();
        app.wait_for_imports();
        app.run_command(&format!("select {query}"));
        let active_mask = app.mol.as_ref().unwrap().selected.clone();
        app.run_command(&format!("create trace, {query}"));
        assert_eq!(app.sel_store.get("trace"), Some(&active_mask));
        app.run_command("select sele, trace");
        app.run_command("color cyan, sele");

        let document = session.document();
        let topology = document.objects()[0].topology();
        let selected = SelectionQuery("trace")
            .evaluate(document, DistanceMode::Cartesian)
            .unwrap()
            .atom_refs(document)
            .unwrap();
        let slots: Vec<_> = selected
            .iter()
            .map(|atom| topology.atom_index(atom.atom()).unwrap().get())
            .collect();
        let molecule = app.mol.as_ref().unwrap();
        let desktop_slots: Vec<_> = molecule
            .selected
            .iter()
            .enumerate()
            .filter_map(|(slot, &selected)| selected.then_some(slot))
            .collect();
        assert_eq!(slots.len(), 46);
        assert_eq!(desktop_slots, slots);
        assert_eq!(molecule.selected, active_mask);
        for atom in SelectionQuery("all")
            .evaluate(document, DistanceMode::Cartesian)
            .unwrap()
            .atom_refs(document)
            .unwrap()
        {
            let slot = topology.atom_index(atom.atom()).unwrap().get();
            assert_eq!(
                molecule.color[slot].map(f32::to_bits),
                session.atom_color(atom).unwrap().map(f32::to_bits)
            );
        }
    }

    #[test]
    fn color_by_accepts_element_and_chain() {
        assert!(matches!(Color::parse("by element"), Ok(Color::Element)));
        assert!(matches!(Color::parse("by chain"), Ok(Color::Chain)));
        assert!(matches!(
            Color::parse("by"),
            Err(error) if error == "usage: color by element|chain"
        ));
    }

    #[test]
    fn typed_and_console_commands_produce_the_same_view() {
        let mut typed = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        let mut console = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("two atoms.pdb");
        std::fs::write(
            &path,
            concat!(
                "HETATM    1  C   LIG A   1       0.000   0.000   0.000  1.00  0.00           C\n",
                "HETATM    2  O   LIG A   1       1.200   0.000   0.000  1.00  0.00           O\n",
                "END\n",
            ),
        )
        .unwrap();
        typed.execute(Command::Load(&path)).unwrap();
        typed.wait_for_imports();
        typed
            .execute(Command::Select(Selection::Expression("r. LIG&e. O+N")))
            .unwrap();
        typed
            .execute(Command::Color(Color::Solid {
                rgb: [1.0, 0.0, 0.0],
                label: "1",
            }))
            .unwrap();
        for command in [
            format!(r#"open "{}""#, path.display()),
            "select r. LIG&e. O+N".into(),
            "color 1 0 0".into(),
        ] {
            console.run_command(&command);
            console.wait_for_imports();
        }
        assert_eq!(typed.loaded.as_ref().unwrap().name, "two atoms.pdb");
        assert!(
            typed
                .execute(Command::Select(Selection::Expression("(")))
                .is_err()
        );
        let missing = dir.path().join("missing.pdb");
        typed.execute(Command::Load(&missing)).unwrap();
        typed.wait_for_imports();
        assert!(typed.log.last().unwrap().starts_with("load failed:"));
        assert_eq!(typed.loaded.as_ref().unwrap().name, "two atoms.pdb");
        let expected = typed.mol.as_ref().unwrap();
        assert_eq!(expected.selected, [false, true]);
        assert_eq!(expected.selected, console.mol.as_ref().unwrap().selected);
        assert_eq!(expected.color, console.mol.as_ref().unwrap().color);
        console.run_command("color NaN 0 0");
        console.run_command("select (");
        assert_eq!(expected.selected, console.mol.as_ref().unwrap().selected);
        assert_eq!(expected.color, console.mol.as_ref().unwrap().color);
    }

    #[test]
    fn selection_syntax_is_shared_and_invalid_commands_preserve_selection() {
        let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        app.load_text(
            concat!(
                "ATOM      1  CA  GLY A   1       0.000   0.000   0.000  1.00  0.00           C\n",
                "ATOM      2  N   GLY A   1       1.200   0.000   0.000  1.00  0.00           N\n",
                "END\n",
            ),
            ImportFormat::Pdb,
            "selection.pdb",
        );

        app.run_command("select ca");
        assert_eq!(app.mol.as_ref().unwrap().selected, [true, false]);
        app.run_command("select sele, c. A & i. 1+2 & !(n. CA | r. ALA)");
        assert_eq!(app.mol.as_ref().unwrap().selected, [false, true]);
        app.run_command("create nitrogen, e. N & resn GLY+ALA");
        assert_eq!(app.sel_store.get("nitrogen").unwrap(), &[false, true]);
        app.run_command("select trace, name CA");
        assert_eq!(app.sel_store.get("trace").unwrap(), &[true, false]);
        assert_eq!(app.mol.as_ref().unwrap().selected, [false, true]);
        app.run_command("select trace");
        assert_eq!(app.mol.as_ref().unwrap().selected, [true, false]);
        app.run_command("select trace, elem N");
        assert_eq!(app.sel_store.get("trace").unwrap(), &[false, true]);
        app.run_command("select trace");
        assert_eq!(app.mol.as_ref().unwrap().selected, [false, true]);
        app.run_command("show spheres, r. GLY & n. N");
        let molecule = app.mol.as_ref().unwrap();
        assert!(!molecule.representation_at(&app.style, Representation::Spheres, 0));
        assert!(molecule.representation_at(&app.style, Representation::Spheres, 1));

        for command in [
            "select resi missing",
            "select name CA+",
            "select sele, name CA | |",
            "select trace, name CA+",
            "create nitrogen, e. N++O",
        ] {
            app.run_command(command);
            assert_eq!(app.mol.as_ref().unwrap().selected, [false, true]);
            assert_eq!(app.sel_store.get("nitrogen").unwrap(), &[false, true]);
            assert_eq!(app.sel_store.get("trace").unwrap(), &[false, true]);
            assert!(app.log.last().unwrap().contains("at byte"));
        }
        app.run_command("select all, none");
        assert!(app.sel_store.get("all").is_none());
        assert!(app.log.last().unwrap().contains("selection name"));
    }
}
