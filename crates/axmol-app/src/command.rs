//! Typed commands shared by the desktop controls, scripts and console.

use std::path::Path;

use axmol_io::ImportFormat;

use crate::{
    AxmolApp, DEMO_PDB, dssp_job, elements, named_color,
    object_panel::SelectionStyle,
    object_tree::Palette,
    scalar_color::ScalarField,
    scene::{ProjectionMode, Representation},
    selection_ui::{PickMode, is_sele},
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
    Color(Color<'a>),
    Projection(ProjectionMode),
    Scene(crate::object_panel::SceneCommand<'a>),
    Dssp(dssp_job::Action),
}

#[derive(Clone, Copy)]
pub(super) enum Selection<'a> {
    Expression(&'a str),
    SceneExpression(&'a str),
    Toggle(axmol_app::SceneAtomRef),
    Count,
    Clear,
    Invert,
    Mode(PickMode),
    Highlight(bool),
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
            ["highlight", "show"] => Ok(Self::Highlight(true)),
            ["highlight", "hide"] => Ok(Self::Highlight(false)),
            ["label", "show"] => Ok(Self::Labels(true)),
            ["label", "hide"] => Ok(Self::Labels(false)),
            _ => Err("usage: sele [count|clear|mode atom|mode residue|highlight show|highlight hide|label show|label hide]".into()),
        }
    }
}

impl<'a> Color<'a> {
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
            Command::Projection(mode) => {
                if self.cam.projection != mode {
                    self.cam.projection = mode;
                    self.dirty = true;
                }
                Ok(())
            }
            Command::Color(color) => self.apply_color(color),
            Command::Dssp(action) => self.set_dssp(action),
            Command::Scene(command) => self.execute_scene(command),
        }
    }

    pub(super) fn submit(&mut self, command: Command<'_>) {
        if let Err(error) = self.execute(command) {
            self.say(error);
        }
    }

    fn apply_selection(&mut self, selection: Selection<'_>) -> Result<(), String> {
        match selection {
            Selection::Expression(expression) => return self.select_expr(expression),
            Selection::SceneExpression(expression) => return self.select_scene(expression),
            Selection::Toggle(atom) => return self.toggle_selected(atom),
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
            Selection::Labels(show) => self.sele.labels = show,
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
