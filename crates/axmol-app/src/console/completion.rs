use std::ops::Range;

use crate::{
    CAMERA_PRESETS,
    appearance::{Appearance, Light, Lighting},
    command::CameraTarget,
    elements,
    labels::LabelContent,
    object_tree::Node,
    scalar_color::ScalarField,
    scene::Representation,
    surface::{SurfaceDrawMode, SurfaceKind},
};

pub(super) const COMMANDS: &[&str] = &[
    "angle",
    "appearance",
    "append",
    "atoms",
    "attach_dcd",
    "attach_mdcrd",
    "attach_netcdf",
    "attach_trr",
    "attach_xtc",
    "ax",
    "background",
    "bg_color",
    "center",
    "centre",
    "clear",
    "color",
    "console",
    "create",
    "delete",
    "demo",
    "dihedral",
    "dist",
    "distance",
    "dssp",
    "export_structure",
    "frame",
    "graph",
    "help",
    "hide",
    "import_text",
    "invert",
    "jobs",
    "lighting",
    "load",
    "log",
    "measure",
    "object",
    "objects",
    "open",
    "open_gromacs",
    "open_inchi",
    "open_session",
    "open_smiles",
    "open_topology",
    "orient",
    "orientation",
    "pan",
    "panel",
    "pause",
    "play",
    "png",
    "projection",
    "properties",
    "record",
    "remove",
    "reset",
    "save",
    "save_session",
    "scene",
    "sele",
    "select",
    "selftest",
    "sequence",
    "set",
    "show",
    "surface_display",
    "surface_mode",
    "undo",
    "unselect",
    "values",
    "view",
    "volume",
    "zoom",
];

pub(super) const SETTINGS: &[&str] = &[
    "fov",
    "gaussian_isovalue",
    "gaussian_radius_scale",
    "line_width",
    "power",
    "sphere_scale",
    "stick_radius",
    "bond_valence",
    "aromatic_style",
    "bond_spacing",
    "surface_dot_spacing",
    "surface_opacity",
    "surface_spacing",
];

pub(super) const SELECTION: &[&str] = &[
    "all",
    "and",
    "around",
    "byres",
    "chain",
    "elem",
    "element",
    "hetatm",
    "instance",
    "label_resi",
    "ligand",
    "name",
    "none",
    "not",
    "object",
    "of",
    "or",
    "polymer",
    "protein",
    "resi",
    "resn",
    "sel",
    "sele",
    "solvent",
    "water",
    "within",
];

fn candidates(before: &str) -> Vec<&'static str> {
    let words: Vec<_> = before
        .split(delimiter)
        .filter(|word| !word.is_empty())
        .collect();
    let Some((command, args)) = words.split_first() else {
        return COMMANDS.to_vec();
    };
    let colors = || elements::NAMED_COLORS.iter().map(|&(name, _)| name);
    let representations = || Representation::ALL.into_iter().map(Representation::name);
    match (command.to_ascii_lowercase().as_str(), args) {
        ("appearance", []) => vec!["window"],
        ("appearance", ["window"]) | ("sele", ["highlight"]) => vec!["hide", "show"],
        ("sele", ["label"]) => vec!["by", "clear", "hide", "show"],
        ("sele", ["label", "by"]) => LabelContent::OPTIONS.map(|(_, name, _)| name).to_vec(),
        ("lighting", []) => Lighting::ALL.map(Lighting::name).to_vec(),
        ("background" | "bg_color", []) => Appearance::BACKGROUNDS
            .iter()
            .copied()
            .chain(colors())
            .collect(),
        ("set", []) => SETTINGS
            .iter()
            .copied()
            .chain(Light::ALL.map(Light::name))
            .collect(),
        ("set", ["bond_valence"]) => vec!["offset", "symmetric", "off"],
        ("set", ["aromatic_style"]) => vec!["dashed", "solid"],
        ("help", []) => COMMANDS.to_vec(),
        ("help", ["scene"]) => vec!["atoms", "group", "label"],
        ("open" | "load", []) => vec!["demo"],
        ("projection", []) => vec!["perspective", "orthographic"],
        ("view", []) => CAMERA_PRESETS.iter().map(|&(name, _, _)| name).collect(),
        ("surface_mode", []) => SurfaceKind::ALL.map(SurfaceKind::name).to_vec(),
        ("surface_display", []) => [
            SurfaceDrawMode::Solid,
            SurfaceDrawMode::Wireframe,
            SurfaceDrawMode::Dots,
        ]
        .map(SurfaceDrawMode::name)
        .to_vec(),
        ("dssp", []) => vec!["auto", "file", "list", "on"],
        ("color", []) => ["by", "element", "chain"]
            .into_iter()
            .chain(ScalarField::ALL.map(ScalarField::name))
            .chain(colors())
            .collect(),
        ("color", ["by"]) => vec!["element", "chain"],
        ("show" | "hide", []) => representations().chain(["everything"]).collect(),
        ("select", _) => SELECTION.to_vec(),
        ("color" | "show" | "hide" | "create", _) if before.contains(',') => SELECTION.to_vec(),
        ("scene", _) => scene_candidates(args),
        ("sele", []) => vec!["clear", "count", "highlight", "label", "mode", "toggle"],
        ("sele", ["mode"]) => vec!["atom", "residue"],
        ("graph", []) => vec!["clear", "hide", "record", "show"],
        ("sequence", []) => vec![
            "add",
            "clear",
            "fasta",
            "height",
            "hide",
            "record",
            "select",
            "show",
            "structure",
            "toggle",
        ],
        ("measure", ["delete"]) => vec!["local", "scene"],
        ("measure", []) => vec!["cancel", "clear", "delete", "kind", "list", "pick", "point"],
        ("play", []) => vec!["fps"],
        ("console", []) => vec!["width"],
        ("panel", []) => vec!["hide", "load", "measurements", "representation", "scene"],
        ("measure", ["pick", _] | [_]) => vec!["angle", "dihedral", "distance"],
        ("volume", []) => vec!["close", "fit", "level", "name", "unit"],
        ("save" | "png", _) => {
            let options = ["--width", "--height"];
            let words = axmol_app::commands::parse_line(before).unwrap_or_default();
            let mut args = words.iter().skip(1);
            while let Some(arg) = args.next() {
                if options.contains(&arg.as_str()) && args.next().is_none() {
                    return Vec::new();
                }
            }
            options
                .into_iter()
                .filter(|&option| !words.iter().any(|word| word == option))
                .collect()
        }
        ("save_session", []) => vec!["--external-xtc"],
        ("export_structure", _) => vec!["--all-frames", "--all-records", "--frame", "--selected"],
        ("attach_mdcrd", []) => vec!["--box"],
        ("attach_mdcrd", ["--box"]) => vec!["lengths", "lengths-angles", "none"],
        _ => Vec::new(),
    }
}

fn scene_candidates(args: &[&str]) -> Vec<&'static str> {
    let colors = || elements::NAMED_COLORS.iter().map(|&(name, _)| name);
    match args {
        [] => scene_commands(),
        ["panel"] => vec!["hide", "show", "width"],
        ["label", _] => vec!["by", "clear", "hide", "show", "style"],
        ["label", _, "by"] => LabelContent::OPTIONS.map(|(_, name, _)| name).to_vec(),
        ["label", _, "style"] => vec![
            "color",
            "font",
            "line",
            "line-color",
            "line-width",
            "offset",
            "reset",
            "size",
        ],
        ["label", _, "style", "font"] => vec!["mono", "sans"],
        ["label", _, "style", "color" | "line-color"] => colors().collect(),
        ["label", _, "style", "line"] | ["repr" | "atoms", _] => vec!["hide", "show"],
        ["color", _] => ["element", "chain"].into_iter().chain(colors()).collect(),
        ["repr", _, "show" | "hide"] => Representation::ALL
            .into_iter()
            .map(Representation::name)
            .collect(),
        ["atoms", _, "hide" | "show"] => vec!["hydrogens", "water"],
        ["move", _] => vec!["root"],
        _ => Vec::new(),
    }
}

fn scene_commands() -> Vec<&'static str> {
    vec![
        "atoms", "before", "collapse", "color", "delete", "expand", "fit", "focus", "group",
        "hide", "label", "list", "move", "panel", "rename", "repr", "show", "undo", "ungroup",
    ]
}

fn delimiter(ch: char) -> bool {
    ch.is_whitespace() || matches!(ch, ',' | '(' | ')')
}

pub(super) struct Completion {
    pub range: Range<usize>,
    pub choices: Vec<String>,
}

impl Completion {
    pub fn at(input: &str, cursor: usize, nodes: &[Node]) -> Option<Self> {
        let left = input.get(..cursor)?;
        let right = input.get(cursor..)?;
        let command = input.trim_start();
        if let Some((name, argument)) = command.split_once(char::is_whitespace)
            && (name.eq_ignore_ascii_case("zoom")
                || name.eq_ignore_ascii_case("orient")
                || name.eq_ignore_ascii_case("center")
                || name.eq_ignore_ascii_case("centre"))
        {
            let start = input.len() - argument.trim_start().len();
            let prefix = input.get(start..cursor)?;
            let center = name.eq_ignore_ascii_case("center") || name.eq_ignore_ascii_case("centre");
            return Self::camera_target(start..input.len(), prefix, nodes, center);
        }
        if left.matches('"').count() % 2 != 0 {
            return None;
        }
        let start = left.rfind(delimiter).map_or(0, |index| {
            index + left[index..].chars().next().map_or(0, char::len_utf8)
        });
        let end = cursor + right.find(delimiter).unwrap_or(right.len());
        let prefix = left[start..].to_ascii_lowercase();
        let choices = candidates(&left[..start])
            .into_iter()
            .filter(|choice| choice.starts_with(&prefix))
            .map(str::to_owned)
            .collect();
        Self::from_choices(start..end, choices)
    }

    fn camera_target(
        range: Range<usize>,
        prefix: &str,
        nodes: &[Node],
        include_presets: bool,
    ) -> Option<Self> {
        let quoted = prefix.starts_with('"');
        let prefix = prefix.trim().trim_matches('"').to_ascii_lowercase();
        let mut choices = Vec::new();
        if !quoted {
            choices.extend(
                CameraTarget::KEYWORDS
                    .into_iter()
                    .filter(|name| name.starts_with(&prefix))
                    .map(str::to_owned),
            );
        }
        if include_presets && !quoted {
            choices.extend(
                CAMERA_PRESETS
                    .iter()
                    .map(|&(name, _, _)| name)
                    .filter(|name| name.starts_with(&prefix))
                    .map(str::to_owned),
            );
        }
        for node in nodes {
            if !quoted && prefix.starts_with('#') {
                let id = CameraTarget::Node(node.id).console_text();
                if id.starts_with(&prefix) {
                    choices.push(id);
                }
            } else if node.name.to_ascii_lowercase().starts_with(&prefix) {
                choices.push(CameraTarget::Name(&node.name).console_text());
            }
        }
        let mut completion = Self::from_choices(range, choices)?;
        completion.choices.sort_by_key(|choice| {
            CameraTarget::KEYWORDS
                .iter()
                .position(|&keyword| keyword == choice)
                .unwrap_or(CameraTarget::KEYWORDS.len())
        });
        Some(completion)
    }

    fn from_choices(range: Range<usize>, mut choices: Vec<String>) -> Option<Self> {
        choices.sort_unstable();
        choices.dedup();
        (!choices.is_empty()).then_some(Self { range, choices })
    }

    pub fn common_prefix(&self, input: &str) -> Option<&str> {
        let first = self.choices.iter().min()?;
        let last = self.choices.iter().max()?;
        let count = first
            .chars()
            .zip(last.chars())
            .take_while(|(a, b)| a == b)
            .map(|(ch, _)| ch.len_utf8())
            .sum();
        first
            .get(..count)
            .filter(|prefix| prefix.len() > input[self.range.clone()].len())
    }

    pub fn replace(&mut self, input: &mut String, choice: Option<usize>, finish: bool) -> usize {
        let Some(text) = choice.map_or_else(
            || self.common_prefix(input),
            |index| Some(self.choices[index].as_str()),
        ) else {
            return self.range.end;
        };
        let len = text.len();
        input.replace_range(self.range.clone(), text);
        self.range.end = self.range.start + len;
        if finish && input.len() == self.range.end {
            input.push(' ');
            return input.len();
        }
        self.range.end
    }
}
