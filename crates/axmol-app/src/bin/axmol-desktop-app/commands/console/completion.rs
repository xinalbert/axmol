use std::ops::Range;

use crate::{
    CAMERA_PRESETS,
    appearance::Lighting,
    command::SceneTarget,
    elements,
    labels::{LABEL_HELP_TOPICS, LabelContent},
    mouse_mode::MouseMode,
    object_tree::Node,
    scalar_color::ScalarField,
    scene::Representation,
    settings::{self, SETTINGS, Setting},
    surface::{SurfaceDrawMode, SurfaceKind},
};

pub(super) const COMMANDS: &[&str] = &[
    "align",
    "angle",
    "appearance",
    "append",
    "as",
    "atoms",
    "attach_dcd",
    "attach_mdcrd",
    "attach_netcdf",
    "attach_trr",
    "attach_xtc",
    "ax",
    "background",
    "bg_color",
    "cartoon",
    "center",
    "centre",
    "clear",
    "color",
    "color_property",
    "color_sticks",
    "console",
    "create",
    "delete",
    "demo",
    "dihedral",
    "dist",
    "distance",
    "dssp",
    "export_structure",
    "export_video",
    "frame",
    "get",
    "graph",
    "help",
    "hide",
    "import_text",
    "invert",
    "jobs",
    "label",
    "lighting",
    "load",
    "log",
    "measure",
    "move",
    "mouse",
    "movie",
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
    "jpg",
    "jpeg",
    "tif",
    "tiff",
    "svg",
    "pdf",
    "export_image",
    "projection",
    "properties",
    "record",
    "redo",
    "remove",
    "reinitialize",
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
    "smooth",
    "surface",
    "surface_display",
    "surface_mode",
    "turn",
    "undo",
    "unselect",
    "unset",
    "values",
    "view",
    "volume",
    "zoom",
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
        ("appearance", []) => vec!["aa", "ao", "hide", "selection", "shadows", "show"],
        ("appearance", ["aa" | "ao" | "shadows"]) => vec!["on", "off"],
        ("appearance", ["window"]) => vec!["hide", "selection", "show"],
        ("sele", _) => current_selection_candidates(args),
        ("label", []) => LabelContent::OPTIONS
            .into_iter()
            .map(|(_, name, _)| name)
            .chain(["clear", "name", "style"])
            .collect(),
        ("label", ["name"]) => vec!["off", "on"],
        ("label", ["style", rest @ ..]) => label_style_candidates(rest),
        ("lighting", []) => Lighting::ALL.map(Lighting::name).to_vec(),
        ("reinitialize", []) => axmol_app::commands::ResetScope::ALL
            .map(|(_, name)| name)
            .to_vec(),
        ("background" | "bg_color", []) | ("color_sticks", ["by", "element"]) => colors().collect(),
        ("set" | "get" | "unset", []) | ("help", ["set" | "get" | "unset"]) => {
            SETTINGS.iter().map(|setting| setting.name).collect()
        }
        ("set", [setting]) => Setting::find(setting).map_or_else(Vec::new, |setting| {
            setting
                .values()
                .iter()
                .copied()
                .chain(colors().filter(|_| setting.takes_color()))
                .collect()
        }),
        ("help", []) => COMMANDS.to_vec(),
        ("help", ["label"]) => LABEL_HELP_TOPICS.to_vec(),
        ("help", ["scene"]) => vec!["group", "label"],
        ("open" | "load", []) => vec!["demo"],
        ("mouse", []) => MouseMode::ALL.map(MouseMode::name).to_vec(),
        ("projection", []) => vec!["perspective", "orthographic"],
        ("view", []) => CAMERA_PRESETS.iter().map(|&(name, _, _)| name).collect(),
        ("surface", []) => vec!["separate"],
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
        ("color_sticks", []) => ["auto", "by"].into_iter().chain(colors()).collect(),
        ("color" | "color_sticks", ["by"]) => vec!["element", "chain"],
        ("show" | "hide", []) => representations()
            .chain(["hydrogens", "water", "labels"])
            .chain((*command == "hide").then_some("everything"))
            .collect(),
        ("as", []) => representations().collect(),
        ("turn", []) => vec!["x", "y", "z"],
        ("cartoon", []) => vec!["automatic", "dash"],
        ("delete", []) => vec!["all", "everything", "selections", "sele", "active"],
        ("remove", _) if before.contains(',') => vec!["all", "active"],
        ("remove" | "select", _) => SELECTION.to_vec(),
        ("color", _) if before.contains(',') => vec!["active", "sele"],
        ("show" | "hide" | "as", _) if before.contains(',') => std::iter::once("active")
            .chain(SELECTION.iter().copied())
            .collect(),
        ("create" | "cartoon", _) if before.contains(',') => SELECTION.to_vec(),
        ("scene", _) => scene_candidates(args),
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
            "smooth",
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
        ("png" | "jpg" | "jpeg" | "tif" | "tiff" | "pdf" | "svg", _) => image_options(before),
        ("save_session", []) => vec!["--external-xtc"],
        ("export_structure", _) => vec!["--all-frames", "--all-records", "--frame", "--selected"],
        ("attach_mdcrd", []) => vec!["--box"],
        ("attach_mdcrd", ["--box"]) => vec!["lengths", "lengths-angles", "none"],
        _ => Vec::new(),
    }
}

fn current_selection_candidates(args: &[&str]) -> Vec<&'static str> {
    match args {
        [] => vec![
            "clear",
            "count",
            "delete",
            "highlight",
            "label",
            "mode",
            "save",
            "toggle",
        ],
        ["highlight"] => vec!["hide", "show"],
        ["label"] => vec!["by", "clear", "hide", "show"],
        ["label", "by"] => LabelContent::OPTIONS.map(|(_, name, _)| name).to_vec(),
        ["mode"] => vec!["atom", "residue"],
        _ => Vec::new(),
    }
}

fn image_options(before: &str) -> Vec<&'static str> {
    use axmol_app::commands::Format;
    let mut options = vec!["--aa", "--ao", "--dpi", "--bg", "--shadows"];
    let words = axmol_app::commands::parse_line(before).unwrap_or_default();
    let format = words.first().and_then(|s| Format::parse(s));
    if words
        .get(1)
        .is_some_and(|path| Format::from_path(std::path::Path::new(path)) != format)
    {
        return Vec::new();
    }
    if format == Some(Format::Jpeg) {
        options.push("--quality");
    }
    if !words
        .iter()
        .any(|s| matches!(s.as_str(), "--width-mm" | "--height-mm"))
    {
        options.extend(["--width", "--height"]);
    }
    if !words
        .iter()
        .any(|s| matches!(s.as_str(), "--width" | "--height"))
    {
        options.extend(["--width-mm", "--height-mm"]);
    }
    let mut args = words.iter().skip(1);
    while let Some(arg) = args.next() {
        if options.contains(&arg.as_str()) && args.next().is_none() {
            return match arg.as_str() {
                "--aa" => vec!["1", "4", "16"],
                "--ao" | "--shadows" => vec!["on", "off"],
                "--bg" if format == Some(Format::Jpeg) => vec!["white", "black"],
                "--bg" => vec!["white", "black", "transparent"],
                _ => Vec::new(),
            };
        }
    }
    options
        .into_iter()
        .filter(|&option| !words.iter().any(|word| word == option))
        .collect()
}

fn scene_candidates(args: &[&str]) -> Vec<&'static str> {
    let colors = || elements::NAMED_COLORS.iter().map(|&(name, _)| name);
    match args {
        [] => scene_commands(),
        ["panel"] => vec!["hide", "show", "width"],
        ["label", _] => vec!["by", "clear", "hide", "show", "style"],
        ["label", _, "by"] => LabelContent::OPTIONS.map(|(_, name, _)| name).to_vec(),
        ["label", _, "style", rest @ ..] => label_style_candidates(rest),
        ["repr" | "atoms", _] => vec!["hide", "show"],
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

fn label_style_candidates(args: &[&str]) -> Vec<&'static str> {
    match args {
        [] => vec![
            "background",
            "color",
            "font",
            "line",
            "line-color",
            "line-width",
            "offset",
            "reset",
            "size",
        ],
        ["font"] => vec!["mono", "sans"],
        ["color" | "line-color"] => elements::NAMED_COLORS
            .iter()
            .map(|&(name, _)| name)
            .collect(),
        ["background"] => std::iter::once("none")
            .chain(elements::NAMED_COLORS.iter().map(|&(name, _)| name))
            .collect(),
        ["line"] => vec!["hide", "show"],
        _ => Vec::new(),
    }
}

fn scene_commands() -> Vec<&'static str> {
    vec![
        "before", "collapse", "delete", "expand", "fit", "focus", "group", "hide", "label", "list",
        "move", "panel", "redo", "rename", "show", "undo", "ungroup",
    ]
}

fn setting_target<'a>(command: &str, input: &'a str) -> Option<(&'a str, bool)> {
    let command = command.to_ascii_lowercase();
    if !matches!(command.as_str(), "set" | "get" | "unset") {
        return None;
    }
    let mut fields = settings::arguments(input);
    let (name, value) = settings::setting_name(fields.next()?);
    let setting = Setting::find(name)?;
    if !setting.takes_target() {
        return None;
    }
    if command == "set" && value.is_empty() {
        fields.next()?;
    }
    let target = fields.next()?;
    fields
        .next()
        .is_none()
        .then_some((target, setting.takes_selection()))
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
            && let Some((target, takes_selection)) = setting_target(name, argument)
        {
            let start = input.trim_end().len() - target.len();
            let start = if target.is_empty() {
                input.len()
            } else {
                start
            };
            if let Some(prefix) = input.get(start..cursor) {
                return Self::scene_target(
                    start..input.len(),
                    prefix,
                    nodes,
                    if takes_selection {
                        &["active", "all", "sele"]
                    } else {
                        &["active", "all"]
                    },
                    false,
                );
            }
        }
        if let Some((name, argument)) = command.split_once(char::is_whitespace)
            && let Some((_, target)) = argument.split_once(',')
            && (name.eq_ignore_ascii_case("label")
                || name.eq_ignore_ascii_case("color_sticks")
                || (matches!(
                    name.to_ascii_lowercase().as_str(),
                    "show" | "hide" | "as" | "color"
                ) && target.trim_start().starts_with(['#', '"'])))
        {
            let start = input.len() - target.trim_start().len();
            if let Some(prefix) = input.get(start..cursor) {
                return Self::scene_target(
                    start..input.len(),
                    prefix,
                    nodes,
                    &["active", "sele"],
                    false,
                );
            }
        }
        if let Some((name, argument)) = command.split_once(char::is_whitespace)
            && (name.eq_ignore_ascii_case("zoom")
                || name.eq_ignore_ascii_case("orient")
                || name.eq_ignore_ascii_case("center")
                || name.eq_ignore_ascii_case("centre"))
        {
            let start = input.len() - argument.trim_start().len();
            let prefix = input.get(start..cursor)?;
            let center = name.eq_ignore_ascii_case("center") || name.eq_ignore_ascii_case("centre");
            return Self::scene_target(
                start..input.len(),
                prefix,
                nodes,
                &SceneTarget::KEYWORDS,
                center,
            );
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

    fn scene_target(
        range: Range<usize>,
        prefix: &str,
        nodes: &[Node],
        keywords: &[&str],
        include_presets: bool,
    ) -> Option<Self> {
        let quoted = prefix.starts_with('"');
        let prefix = prefix.trim().trim_matches('"').to_ascii_lowercase();
        let mut choices = Vec::new();
        if !quoted {
            choices.extend(
                keywords
                    .iter()
                    .copied()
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
                let id = SceneTarget::Node(node.id).console_text();
                if id.starts_with(&prefix) {
                    choices.push(id);
                }
            } else if node.name.to_ascii_lowercase().starts_with(&prefix) {
                choices.push(SceneTarget::Name(&node.name).console_text());
            }
        }
        let mut completion = Self::from_choices(range, choices)?;
        completion.choices.sort_by_key(|choice| {
            keywords
                .iter()
                .position(|&keyword| keyword == choice)
                .unwrap_or(keywords.len())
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
