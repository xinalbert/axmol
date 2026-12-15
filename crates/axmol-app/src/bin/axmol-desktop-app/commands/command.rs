//! Typed commands shared by the desktop controls, scripts and console.

use std::path::Path;

use axmol_core::CoordinateAxis;
use axmol_io::{GraphFormat, ImportFormat};

use crate::{
    AxmolApp, CAMERA_PRESETS, DEMO_PDB, SidebarPanel,
    appearance::Appearance,
    dssp_job,
    edit_history::HistoryAction,
    elements,
    graph_view::GraphCommand,
    labels::{LabelCommand, LabelContent},
    mouse_mode::MouseMode,
    object_panel::{DisplayCommand, SelectionStyle},
    object_tree::{NodeId, Palette},
    scalar_color::ScalarField,
    scene::{ProjectionMode, Representation},
    selection_ui::{PickMode, is_sele},
    sequence_panel::SequenceCommand,
    settings::SettingCommand,
};

pub(crate) const GROMACS_HELP: &str =
    "open_gromacs \"TOPOLOGY.top|itp\" \"COORDINATES.gro\"   load a processed topology and GRO";

pub(crate) const MD_TOPOLOGY_HELP: &str = "open_topology \"TOPOLOGY.prmtop|parm7|psf\" \"COORDINATES.inpcrd|rst7|pdb|dcd\"   load a paired MD structure";

#[derive(Clone, Copy)]
pub(crate) enum Command<'a> {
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
    CreateObject {
        name: &'a str,
        selection: &'a str,
    },
    Sequence(SequenceCommand<'a>),
    LoadGraph(GraphFormat, &'a str),
    Graph(GraphCommand),
    Color(Color<'a>),
    PropertyColor(crate::object_panel::properties::PropertyCommand<'a>),
    Projection(ProjectionMode),
    Mouse(Option<MouseMode>),
    Appearance(Appearance),
    Reinitialize(axmol_app::commands::ResetScope, Option<&'a str>),
    Setting(SettingCommand<'a>),
    CartoonMode {
        dashed: bool,
        selection: Option<&'a str>,
    },
    Scene(crate::object_panel::SceneCommand<'a>),
    Label(LabelCommand<'a>),
    Display(DisplayCommand<'a>),
    SeparateSurfaces(&'a str),
    Dssp(dssp_job::Action),
    Jobs(bool),
    Orientation([[f32; 3]; 3]),
    Turn(CoordinateAxis, f32),
    Align(crate::alignment::AlignCommand<'a>),
    Pan([f32; 2]),
    Move(crate::atom_move::MoveCommand<'a>),
    Smooth(crate::trajectory_smooth::SmoothCommand<'a>),
    Delete(crate::deletion::DeleteCommand<'a>),
    History(HistoryAction),
    Zoom(f32),
    Center(SceneTarget<'a>),
    Frame(SceneTarget<'a>, bool),
    Panel(Option<SidebarPanel>),
}

#[derive(Clone, Copy)]
pub(crate) enum SceneTarget<'a> {
    All,
    Active,
    Selected,
    Node(NodeId),
    Name(&'a str),
}

impl<'a> SceneTarget<'a> {
    pub(crate) const KEYWORDS: [&'static str; 3] = ["all", "active", "sele"];

    pub(crate) fn is_explicit_object(argument: &str) -> bool {
        argument.starts_with('#')
            || argument.eq_ignore_ascii_case("active")
            || argument
                .strip_prefix('"')
                .and_then(|value| value.strip_suffix('"'))
                .is_some_and(|name| !name.contains('"'))
    }

    pub(crate) fn parse(argument: &'a str) -> Result<Self, String> {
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

    pub(crate) fn console_text(self) -> String {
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
pub(crate) enum Selection<'a> {
    Expression(&'a str),
    SceneExpression(&'a str),
    Named(&'a str, &'a str),
    Save(&'a str),
    DeleteSaved(&'a str),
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
pub(crate) enum Color<'a> {
    Element,
    Chain,
    Grey,
    Solid { rgb: [f32; 3], label: &'a str },
    Scalar(ScalarField, Option<[f64; 2]>),
}

impl<'a> Command<'a> {
    fn applied_solid_color(self) -> Option<[f32; 3]> {
        use crate::{
            labels::LabelAction,
            object_panel::{SceneCommand, StickColor},
            object_tree::LabelStyleProperty,
        };
        match self {
            Self::Color(Color::Grey) => Some([0.75; 3]),
            Self::Color(Color::Solid { rgb, .. })
            | Self::Select(Selection::Color(Palette::Solid(rgb)))
            | Self::Scene(
                SceneCommand::Color(_, Palette::Solid(rgb))
                | SceneCommand::StickColor(
                    _,
                    StickColor::Solid(rgb) | StickColor::Element(Some(rgb)),
                ),
            ) => Some(rgb),
            Self::Appearance(Appearance::Background(rgb)) => {
                Some(crate::color_input::background_to_linear(rgb))
            }
            Self::Setting(setting) => setting.applied_color(),
            Self::Label(LabelCommand::Preset {
                action: LabelAction::Style(property),
                ..
            })
            | Self::Scene(SceneCommand::LabelStyle(_, property)) => match property {
                LabelStyleProperty::Color(rgb) | LabelStyleProperty::LeaderColor(rgb) => Some(rgb),
                LabelStyleProperty::Background(rgb) => rgb,
                _ => None,
            },
            _ => None,
        }
    }

    pub(crate) const fn demo() -> Self {
        Self::LoadText {
            text: DEMO_PDB,
            format: ImportFormat::Pdb,
            name: "1tii.pdb",
        }
    }

    pub(crate) fn parse(name: &str, arguments: &'a str) -> Option<Result<Self, String>> {
        if matches!(name, "show" | "hide") {
            return DisplayCommand::parse(name, arguments).map(|result| result.map(Self::Display));
        }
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
            "create" => named_query(arguments, "usage: create NAME, SELECTION")
                .map(|(name, selection)| Self::CreateObject { name, selection }),
            "sele" => Selection::parse_control(arguments).map(Self::Select),
            "sequence" => SequenceCommand::parse(arguments).map(Self::Sequence),
            "unselect" => Ok(Self::Select(Selection::Clear)),
            "invert" => Ok(Self::Select(Selection::Invert)),
            "color" => parse_color_command(arguments),
            "color_sticks" => parse_stick_color(arguments),
            "color_property" => crate::object_panel::properties::PropertyCommand::parse(arguments)
                .map(Self::PropertyColor),
            "cartoon" => parse_cartoon_mode(arguments),
            "scene" => crate::object_panel::SceneCommand::parse(arguments).map(Self::Scene),
            "surface" => parse_surface_command(arguments),
            "label" => LabelCommand::parse(arguments).map(Self::Label),
            "orientation" => parse_orientation(arguments).map(Self::Orientation),
            "turn" => parse_turn(arguments),
            "align" => crate::alignment::AlignCommand::parse(arguments).map(Self::Align),
            "pan" => parse_pan(arguments).map(Self::Pan),
            "move" => crate::atom_move::MoveCommand::parse(arguments).map(Self::Move),
            "delete" | "remove" => {
                crate::deletion::DeleteCommand::parse(name, arguments).map(Self::Delete)
            }
            "smooth" => crate::trajectory_smooth::SmoothCommand::parse(arguments).map(Self::Smooth),
            "undo" => parse_history(arguments, HistoryAction::Undo),
            "redo" => parse_history(arguments, HistoryAction::Redo),
            "zoom" | "orient" => match arguments.parse::<f32>() {
                Ok(value) if name == "zoom" && !value.is_finite() => {
                    Err("zoom scale must be finite".into())
                }
                // Integer scene IDs use an explicit prefix to keep `zoom N` replayable.
                Ok(value) if name == "zoom" => Ok(Self::Zoom(value.max(0.05))),
                _ => SceneTarget::parse(arguments)
                    .map(|target| Self::Frame(target, name == "orient")),
            },
            "center" | "centre"
                if !arguments.is_empty()
                    && !CAMERA_PRESETS
                        .iter()
                        .any(|(direction, _, _)| direction.eq_ignore_ascii_case(arguments)) =>
            {
                SceneTarget::parse(arguments).map(Self::Center)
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
            "set" | "get" | "unset" => SettingCommand::parse(name, arguments).map(Self::Setting),
            "appearance" => Appearance::window(arguments).map(Self::Appearance),
            "reinitialize" => {
                let (scope, target) = arguments
                    .split_once(',')
                    .map_or((arguments, None), |(name, target)| {
                        (name, Some(target.trim()))
                    });
                let name = if arguments.trim().is_empty() {
                    "everything"
                } else {
                    scope
                };
                axmol_app::commands::ResetScope::parse(name, target)
                    .map(|scope| Self::Reinitialize(scope, target))
            }
            "lighting" => Appearance::lighting(arguments).map(Self::Appearance),
            "background" | "bg_color" => Appearance::background(arguments).map(Self::Appearance),
            "dssp" => dssp_job::Action::parse(arguments).map(Self::Dssp),
            "mouse" => MouseMode::parse(arguments).map(Self::Mouse),
            _ => return None,
        })
    }
}

fn parse_surface_command(arguments: &str) -> Result<Command<'_>, String> {
    let (action, targets) = split_at_top_level_comma(arguments).unwrap_or((arguments, "all"));
    if action.trim().eq_ignore_ascii_case("separate") && !targets.trim().is_empty() {
        Ok(Command::SeparateSurfaces(targets.trim()))
    } else {
        Err("usage: surface separate [, OBJECT_OR_GROUP [, ...]]".into())
    }
}

fn parse_cartoon_mode(arguments: &str) -> Result<Command<'_>, String> {
    let (mode, selection) = arguments
        .split_once(',')
        .map_or((arguments, None), |(mode, selection)| {
            (mode, Some(selection.trim()))
        });
    let dashed = match mode.trim().to_ascii_lowercase().as_str() {
        "dash" => true,
        "automatic" => false,
        _ => return Err("usage: cartoon dash|automatic [, SELECTION]".into()),
    };
    if selection == Some("") {
        return Err("specify a selection after the comma".into());
    }
    Ok(Command::CartoonMode { dashed, selection })
}

fn parse_stick_color(arguments: &str) -> Result<Command<'_>, String> {
    use crate::object_panel::{SceneCommand, StickColor, parse_palette};
    let mut fields = crate::settings::arguments(arguments);
    let usage = "usage: color_sticks COLOR|by element [CARBON_COLOR]|by chain|auto [, TARGET]";
    let value = fields
        .next()
        .filter(|value| !value.is_empty())
        .ok_or(usage)?;
    let target = match fields.next() {
        Some(scope) if !scope.is_empty() && fields.next().is_none() => SceneTarget::parse(scope)?,
        Some(_) => return Err(usage.into()),
        None => SceneTarget::Active,
    };
    let (first, rest) = crate::settings::setting_name(value);
    let (second, tint) = crate::settings::setting_name(rest);
    let palette = if value.eq_ignore_ascii_case("auto") {
        StickColor::Inherit
    } else if first.eq_ignore_ascii_case("by")
        && second.eq_ignore_ascii_case("element")
        && !tint.is_empty()
    {
        StickColor::Element(Some(crate::color_input::parse(tint)?))
    } else {
        parse_palette(Color::parse(value)?)?.into()
    };
    Ok(Command::Scene(SceneCommand::StickColor(target, palette)))
}

pub(crate) fn split_at_top_level_comma(arguments: &str) -> Option<(&str, &str)> {
    let mut quoted = false;
    let mut escaped = false;
    let mut depth = 0_u32;
    for (index, ch) in arguments.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            '(' | '[' if !quoted => depth += 1,
            ')' | ']' if !quoted => depth = depth.saturating_sub(1),
            ',' if !quoted && depth == 0 => {
                return Some((&arguments[..index], &arguments[index + 1..]));
            }
            _ => {}
        }
    }
    None
}

fn parse_color_command(arguments: &str) -> Result<Command<'_>, String> {
    use crate::object_panel::{SceneCommand, parse_palette};

    let mut depth = 0_usize;
    let separator = arguments.char_indices().find_map(|(i, c)| {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => return Some(i),
            _ => {}
        }
        None
    });
    if let Some(separator) = separator {
        let (color, scope) = (&arguments[..separator], &arguments[separator + 1..]);
        let scope = scope.trim();
        if scope.is_empty() {
            return Err("specify a color target after the comma".into());
        }
        if is_sele(scope) {
            return Ok(Command::Select(Selection::Color(parse_palette(
                Color::parse(color)?,
            )?)));
        }
        // Existing RGB inputs can separate the three channels with commas.
        let values = || {
            arguments
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter(|value| !value.is_empty())
        };
        if color.trim().parse::<f32>().is_ok()
            && values().count() == 3
            && values().all(|value| value.parse::<f32>().is_ok())
        {
            return Color::parse(arguments).map(Command::Color);
        }
        return Ok(Command::Scene(SceneCommand::Color(
            SceneTarget::parse(scope)?,
            parse_palette(Color::parse(color)?)?,
        )));
    }
    Color::parse(arguments).map(Command::Color)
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

fn named_query<'a>(arguments: &'a str, usage: &str) -> Result<(&'a str, &'a str), String> {
    arguments
        .split_once(',')
        .map(|(name, expression)| (name.trim(), expression.trim()))
        .filter(|(name, expression)| !name.is_empty() && !expression.is_empty())
        .ok_or_else(|| usage.into())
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
        } else if arguments.starts_with('(') {
            Ok(Self::SceneExpression(arguments))
        } else {
            Ok(Self::Expression(arguments))
        }
    }

    fn parse_named(arguments: &'a str) -> Result<Self, String> {
        let (name, expression) = named_query(arguments, "usage: select NAME, EXPR")?;
        if is_sele(name) {
            return Err("sele is the current selection; use select sele, EXPR".into());
        }
        Ok(Self::Named(name, expression))
    }

    fn parse_control(arguments: &'a str) -> Result<Self, String> {
        match arguments.split_whitespace().collect::<Vec<_>>().as_slice() {
            [] | ["count"] => Ok(Self::Count),
            ["clear"] => Ok(Self::Clear),
            ["save", name] => Ok(Self::Save(name)),
            ["delete", name] => Ok(Self::DeleteSaved(name)),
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
            _ => Err(
                "usage: sele [count|clear|save|delete|mode|toggle|highlight|label]; see help sele"
                    .into(),
            ),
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

fn parse_turn(arguments: &str) -> Result<Command<'_>, String> {
    const USAGE: &str = "usage: turn x|y|z, ANGLE (finite degrees)";
    let (axis, angle) = arguments
        .split_once(',')
        .or_else(|| arguments.split_once(char::is_whitespace))
        .ok_or(USAGE)?;
    let axis = match axis.trim().to_ascii_lowercase().as_str() {
        "x" => CoordinateAxis::X,
        "y" => CoordinateAxis::Y,
        "z" => CoordinateAxis::Z,
        _ => return Err(USAGE.into()),
    };
    let angle = angle
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|angle| angle.is_finite())
        .ok_or(USAGE)?;
    Ok(Command::Turn(axis, angle))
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

fn parse_history(arguments: &str, action: HistoryAction) -> Result<Command<'_>, String> {
    arguments
        .is_empty()
        .then_some(Command::History(action))
        .ok_or_else(|| format!("usage: {}", action.command()))
}

pub(crate) fn show_hide(show: bool) -> &'static str {
    if show { "show" } else { "hide" }
}

pub(crate) fn rgb_text([r, g, b]: [f32; 3]) -> String {
    format!("{r} {g} {b}")
}

pub(crate) fn palette_text(palette: Palette) -> String {
    match palette {
        Palette::Element => "element".into(),
        Palette::Chain => "chain".into(),
        Palette::Solid(rgb) => elements::NAMED_COLORS
            .iter()
            .find(|(_, named_rgb)| named_rgb.map(f32::to_bits) == rgb.map(f32::to_bits))
            .map_or_else(|| rgb_text(rgb), |(name, _)| (*name).into()),
    }
}

impl Command<'_> {
    pub(crate) fn console_text(self, app: &AxmolApp) -> String {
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
            Self::CreateObject { name, selection } => format!("create {name}, {selection}"),
            Self::LoadGraph(GraphFormat::Smiles, text) => format!("open_smiles {text}"),
            Self::LoadGraph(GraphFormat::Inchi, text) => format!("open_inchi {text}"),
            Self::Graph(command) => command.console_text(),
            Self::Sequence(sequence) => sequence.console_text(),
            Self::Color(color) => format!("color {}", color.console_text()),
            Self::Projection(mode) => format!("projection {}", mode.name()),
            Self::Mouse(mode) => {
                mode.map_or_else(|| "mouse".into(), |mode| format!("mouse {}", mode.name()))
            }
            Self::Appearance(appearance) => appearance.console_text(),
            Self::Reinitialize(scope, target) => format!(
                "reinitialize {}{}",
                scope.name(),
                target.map_or_else(String::new, |name| format!(", {name}"))
            ),
            Self::Setting(setting) => setting.console_text(),
            Self::CartoonMode { dashed, selection } => {
                let mode = if dashed { "dash" } else { "automatic" };
                selection.map_or_else(
                    || format!("cartoon {mode}"),
                    |selection| format!("cartoon {mode}, {selection}"),
                )
            }
            Self::Scene(scene) => scene.console_text(),
            Self::Label(label) => label.console_text(),
            Self::Display(display) => display.console_text(),
            Self::SeparateSurfaces(targets) => format!("surface separate, {targets}"),
            Self::Dssp(action) => format!("dssp {}", action.name()),
            Self::Jobs(cancel) => if cancel { "jobs cancel" } else { "jobs" }.into(),
            Self::Orientation(axes) => {
                let [right, up, back] = axes.map(rgb_text);
                format!("orientation {right} {up} {back}")
            }
            Self::Turn(axis, angle) => format!("turn {axis}, {angle}"),
            Self::Align(command) => command.console_text(),
            Self::Pan([x, y]) => format!("pan {x} {y}"),
            Self::Move(command) => command.console_text(),
            Self::Delete(command) => command.console_text(),
            Self::Smooth(command) => command.console_text(),
            Self::PropertyColor(command) => command.console_text(),
            Self::History(action) => action.command().into(),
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
            Self::Save(name) => format!("sele save {name}"),
            Self::DeleteSaved(name) => format!("sele delete {name}"),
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

    pub(crate) fn parse(arguments: &'a str) -> Result<Self, String> {
        let value = arguments.trim();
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
                let rgb = crate::color_input::parse(value).map_err(|error| {
                    if args.len() == 1
                        && !value.starts_with(['#', '['])
                        && !value.starts_with("0x")
                        && !value.starts_with("0X")
                    {
                        unknown_color(label)
                    } else {
                        error
                    }
                })?;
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
    #[expect(
        clippy::too_many_lines,
        reason = "desktop command dispatch keeps the match exhaustive in one place"
    )]
    pub(crate) fn execute(&mut self, command: Command<'_>) -> Result<(), String> {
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
            Command::CreateObject { name, selection } => self.create_object(name, selection),
            Command::LoadGraph(format, text) => {
                self.queue_import(Request::Graph(format, text.to_owned()), Mode::Open)
            }
            Command::Graph(command) => self.execute_graph(command),
            Command::Sequence(command) => self.execute_sequence(command),
            Command::Projection(mode) => {
                self.dirty |= self.cam.projection != mode;
                self.cam.projection = mode;
                Ok(())
            }
            Command::Mouse(mode) => {
                self.mouse_mode_command(mode);
                Ok(())
            }
            Command::Color(color) => self.apply_color(color),
            Command::Reinitialize(scope, target) => self.reinitialize(scope, target),
            Command::Appearance(appearance) => {
                self.execute_appearance(appearance);
                Ok(())
            }
            Command::Setting(setting) => setting.execute(self),
            Command::CartoonMode { dashed, selection } => self.edit_cartoon_mode(dashed, selection),
            Command::Dssp(action) => self.set_dssp(action),
            Command::Scene(command) => self.execute_scene(command),
            Command::Label(label) => label.execute(self),
            Command::Display(display) => display.execute(self),
            Command::SeparateSurfaces(targets) => self.show_separate_surfaces(targets),
            Command::Orientation(axes) => {
                self.cam.set_orientation(axes)?;
                self.dirty = true;
                Ok(())
            }
            Command::Turn(axis, angle) => {
                self.cam.turn(axis, angle)?;
                self.dirty = true;
                Ok(())
            }
            Command::Align(command) => self.align_structures(command),
            Command::Pan(offset) => {
                if !offset.into_iter().all(f32::is_finite) {
                    return Err(pan_usage());
                }
                self.cam.pan = offset;
                self.dirty = true;
                Ok(())
            }
            Command::Move(command) => self.move_atoms(command),
            Command::Delete(command) => self.execute_delete(command),
            Command::Smooth(command) => self.smooth_coordinates(command),
            Command::PropertyColor(command) => self.apply_property_color(command),
            Command::History(action) => match self.history_command(action) {
                Some(Command::Scene(scene)) => self.execute_scene(scene),
                _ => self.apply_view_history(action),
            },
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

    pub(crate) fn submit(&mut self, command: Command<'_>) {
        let line = command.console_text(self);
        if !line.is_empty() {
            self.record_command(&line);
        }
        self.submit_quiet(command);
    }

    pub(crate) fn record_command(&mut self, line: &str) {
        self.cancel_atom_drag();
        self.label_drag = None;
        self.finish_camera_gestures(false, false);
        self.flush_control_command();
        self.echo_command(line);
    }

    pub(crate) fn echo_command(&mut self, line: &str) {
        self.say(format!("> {line}"));
    }

    pub(crate) fn submit_quiet(&mut self, command: Command<'_>) {
        if let Err(error) = self.execute(command) {
            self.say(error);
        } else if let Some(rgb) = command.applied_solid_color()
            && let Err(error) = self.color_history.record(crate::color_input::to_srgb(rgb))
        {
            self.say(format!("Could not save color history: {error}"));
        }
    }

    fn apply_selection(&mut self, selection: Selection<'_>) -> Result<(), String> {
        match selection {
            Selection::Expression(expression) => return self.select_expr(expression),
            Selection::SceneExpression(expression) => return self.select_scene(expression),
            Selection::Named(name, expression) => return self.define_selection(name, expression),
            Selection::Save(name) => return self.edit_saved_selection(name, true),
            Selection::DeleteSaved(name) => {
                return self.execute_delete(crate::deletion::DeleteCommand::Selections(Some(name)));
            }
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
            Selection::Labels(show) => {
                self.set_selection_labels(show.then_some(LabelContent::AtomName));
            }
            Selection::LabelBy(content) => self.set_selection_labels(Some(content)),
            Selection::Display(kind, show) => return self.display_sele(kind, show),
            Selection::Color(palette) => return self.style_sele(SelectionStyle::Color(palette)),
        }
        Ok(())
    }

    fn apply_color(&mut self, color: Color<'_>) -> Result<(), String> {
        if let Color::Scalar(field, limits) = color {
            return self.apply_scalar_color(field, limits);
        }
        let palette = crate::object_panel::parse_palette(color)?;
        let mol = self.mol.as_ref().ok_or("load a molecule first")?;
        let id = self.loaded.as_ref().ok_or("load a molecule first")?.node;
        let count = mol.selected.iter().filter(|&&selected| selected).count();
        let selected = count != 0 && matches!(color, Color::Solid { .. });
        if selected {
            let scope = mol.selected.clone();
            self.style_selection(SelectionStyle::Color(palette), &[(id, scope)])?;
        } else {
            self.color_target(SceneTarget::Node(id), palette)?;
        }
        match color {
            Color::Grey => self.say("coloured all atoms grey"),
            Color::Solid { rgb, label } if selected => self.say(format!(
                "coloured {count} selected atoms {label} [{}] [{}] [{}]",
                rgb[0], rgb[1], rgb[2]
            )),
            Color::Solid { label, .. } => self.say(format!("coloured all atoms {label}")),
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turn_matches_pymol_view_axes_and_preserves_the_orbit_target() {
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
        app.cam.set_angles(0.0, 0.0);
        app.cam.fit_at([1.0, 2.0, 3.0], 4.0);
        app.cam.pan = [14.0, -3.0];
        app.cam.zoom = 1.25;
        let before = app.cam.clone();
        app.run_command("turn x, 90");
        app.run_command("turn y -45");
        // PyMOL 3.1.0 get_view() from these two turns, transposed to the AXMol basis layout.
        let d = std::f32::consts::FRAC_1_SQRT_2;
        let expected = [[d, -d, 0.0], [0.0, 0.0, -1.0], [d, d, 0.0]];
        let close = |left: [[f32; 3]; 3], right: [[f32; 3]; 3]| {
            left.into_iter()
                .flatten()
                .zip(right.into_iter().flatten())
                .all(|(a, b)| (a - b).abs() < 1e-6)
        };
        let axes = app.cam.axes;
        assert!(close(axes, expected));
        let target_bits =
            |camera: &crate::Camera| camera.target.map(|point| point.map(f32::to_bits));
        assert_eq!(target_bits(&app.cam), target_bits(&before));
        assert_eq!(app.cam.pan.map(f32::to_bits), before.pan.map(f32::to_bits));
        assert_eq!(app.cam.zoom.to_bits(), before.zoom.to_bits());
        app.run_command("turn z, NaN");
        assert!(close(app.cam.axes, axes));
        app.run_command("turn z, 30");
        app.run_command("turn z, -30");
        assert!(close(app.cam.axes, axes));
        app.run_command("help turn");
        assert!(app.log.last().unwrap().contains("turn y, 45"));
    }

    #[test]
    fn center_targets_and_standard_views_keep_distinct_command_paths() {
        assert!(matches!(
            Command::parse("center", "#3"),
            Some(Ok(Command::Center(SceneTarget::Node(3))))
        ));
        assert!(matches!(
            Command::parse("centre", "all"),
            Some(Ok(Command::Center(SceneTarget::All)))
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
        app.run_command(&format!("select trace, {query}"));
        assert_eq!(
            app.named_selection_masks("trace").unwrap()[0].1,
            active_mask
        );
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
    fn explicit_srgb_commands_parse_targets_outside_rgb_parentheses() {
        let rgb = crate::object_panel::parse_palette(Color::parse("#39C").unwrap()).unwrap();
        for (text, target) in [
            ("#39C, #3", "#3"),
            ("rgb(51, 153, 204), #3", "#3"),
            ("rgb(51,153,204), all", "all"),
            ("rgb(51,153,204), \"Pocket, one\"", "\"Pocket, one\""),
        ] {
            let command = parse_color_command(text).unwrap();
            let expected = format!("color {}, {target}", palette_text(rgb));
            let app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
            assert_eq!(command.console_text(&app), expected);
        }
        for text in [
            "#39C",
            "rgb(51,153,204)",
            "RGB(51, 153, 204)",
            "0.2,0.7,0.9",
            "0.2 0.7 0.9",
        ] {
            assert!(
                matches!(
                    parse_color_command(text),
                    Ok(Command::Color(Color::Solid { .. }))
                ),
                "{text}"
            );
        }
        for text in [
            "rgb(1,2,3),",
            "rgb(1,2,3), #bad",
            "rgb(1,2,3",
            "#ab, #1",
            "rgb(300,0,0), all",
        ] {
            assert!(parse_color_command(text).is_err(), "{text}");
        }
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
        app.run_command("select nitrogen, e. N & resn GLY+ALA");
        assert_eq!(
            app.named_selection_masks("nitrogen").unwrap()[0].1,
            [false, true]
        );
        app.run_command("select trace, name CA");
        assert_eq!(
            app.named_selection_masks("trace").unwrap()[0].1,
            [true, false]
        );
        assert_eq!(app.mol.as_ref().unwrap().selected, [false, true]);
        app.run_command("select trace");
        assert_eq!(app.mol.as_ref().unwrap().selected, [true, false]);
        app.run_command("select trace, elem N");
        assert_eq!(
            app.named_selection_masks("trace").unwrap()[0].1,
            [false, true]
        );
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
            "select nitrogen, e. N++O",
        ] {
            app.run_command(command);
            assert_eq!(app.mol.as_ref().unwrap().selected, [false, true]);
            assert_eq!(
                app.named_selection_masks("nitrogen").unwrap()[0].1,
                [false, true]
            );
            assert_eq!(
                app.named_selection_masks("trace").unwrap()[0].1,
                [false, true]
            );
            assert!(app.log.last().unwrap().contains("at byte"));
        }
        app.run_command("select all, none");
        assert!(app.named_selection_masks("all").is_none());
        assert!(app.log.last().unwrap().contains("selection name"));
    }
}
