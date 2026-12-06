//! Typed commands shared by the desktop controls, scripts and console.

use std::path::Path;

use axmol_io::ImportFormat;

use crate::{
    AxmolApp, DEMO_PDB, SidebarPanel,
    appearance::Appearance,
    dssp_job, elements,
    labels::LabelContent,
    named_color,
    object_panel::SelectionStyle,
    object_tree::{NodeId, Palette},
    scalar_color::ScalarField,
    scene::{ProjectionMode, Representation},
    selection_ui::{PickMode, is_sele},
    sequence_panel::SequenceCommand,
};

#[derive(Clone, Copy)]
pub(super) enum Command<'a> {
    Load(&'a Path),
    Append(&'a Path),
    LoadText {
        text: &'a str,
        format: ImportFormat,
        name: &'a str,
    },
    Select(Selection<'a>),
    Sequence(SequenceCommand<'a>),
    Color(Color<'a>),
    Projection(ProjectionMode),
    Appearance(Appearance),
    Scene(crate::object_panel::SceneCommand<'a>),
    Dssp(dssp_job::Action),
    Orientation([[f32; 3]; 3]),
    Pan([f32; 2]),
    Zoom(f32),
    Frame(CameraTarget<'a>, bool),
    Panel(Option<SidebarPanel>),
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
    Toggle(axmol_app::SceneAtomRef),
    ToggleAt(NodeId, usize),
    Count,
    Clear,
    Invert,
    Mode(PickMode),
    Highlight(bool),
    LabelBy(LabelContent),
    Labels(bool),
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
                    (_, "") => Err("usage: open <structure, .axmol session or .dx file>".into()),
                    _ => Ok(Self::Load(Path::new(path))),
                }
            }
            "demo" => Ok(Self::demo()),
            "select" => Ok(Self::Select(
                if let Some((target, expression)) = arguments.split_once(',')
                    && is_sele(target)
                {
                    Selection::SceneExpression(expression.trim())
                } else if is_sele(arguments) {
                    Selection::Count
                } else {
                    Selection::Expression(arguments)
                },
            )),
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
            "pan" => {
                let mut values = arguments.split_whitespace();
                match (values.next(), values.next(), values.next()) {
                    (Some(x), Some(y), None) => x
                        .parse()
                        .and_then(|x| y.parse().map(|y| Self::Pan([x, y])))
                        .map_err(|_| pan_usage()),
                    _ => Err(pan_usage()),
                }
            }
            "zoom" | "orient" => match arguments.parse::<f32>() {
                Ok(value) if name == "zoom" && !value.is_finite() => {
                    Err("zoom scale must be finite".into())
                }
                // Integer scene IDs use an explicit prefix to keep `zoom N` replayable.
                Ok(value) if name == "zoom" => Ok(Self::Zoom(value.max(0.05))),
                _ => CameraTarget::parse(arguments)
                    .map(|target| Self::Frame(target, name == "orient")),
            },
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

impl Selection<'_> {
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
            Self::Sequence(sequence) => sequence.console_text(),
            Self::Color(color) => format!("color {}", color.console_text()),
            Self::Projection(mode) => format!("projection {}", mode.name()),
            Self::Appearance(appearance) => appearance.console_text(),
            Self::Scene(scene) => scene.console_text(),
            Self::Dssp(action) => format!("dssp {}", action.name()),
            Self::Orientation(axes) => {
                let [right, up, back] = axes.map(rgb_text);
                format!("orientation {right} {up} {back}")
            }
            Self::Pan([x, y]) => format!("pan {x} {y}"),
            Self::Zoom(value) => format!("zoom {value}"),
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
            Self::LabelBy(content) => format!("sele label by {}", content.name()),
            Self::Labels(show) => format!("sele label {}", show_hide(show)),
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
        match command {
            Command::Load(path) => self
                .load_path(path)
                .map_err(|error| format!("load failed: {error}")),
            Command::Append(path) => self
                .append_path(path)
                .map_err(|error| format!("append failed: {error}")),
            Command::LoadText { text, format, name } => axmol_io::import_text(format, text)
                .map_err(|error| error.to_string())
                .and_then(|result| self.load_result(result, name.to_owned()))
                .map_err(|error| format!("load failed: {error}")),
            Command::Select(selection) => self.apply_selection(selection),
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
        typed
            .execute(Command::Select(Selection::Expression("elem O")))
            .unwrap();
        typed
            .execute(Command::Color(Color::Solid {
                rgb: [1.0, 0.0, 0.0],
                label: "1",
            }))
            .unwrap();
        for command in [
            format!(r#"open "{}""#, path.display()),
            "select elem O".into(),
            "color 1 0 0".into(),
        ] {
            console.run_command(&command);
        }
        assert_eq!(typed.loaded.as_ref().unwrap().name, "two atoms.pdb");
        assert!(
            typed
                .execute(Command::Select(Selection::Expression("(")))
                .is_err()
        );
        let missing = dir.path().join("missing.pdb");
        assert!(typed.execute(Command::Load(&missing)).is_err());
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
}
