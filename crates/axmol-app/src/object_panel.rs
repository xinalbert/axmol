//! Docked scene controls and the shared desktop scene commands.

use std::collections::{HashSet, VecDeque};

use crate::{
    AxmolApp, Color, Command, LoadedFile, Molecule, Representation, Selection, Style,
    labels::LabelContent,
    object_tree::{LabelFont, LabelStyle, LabelStyleProperty, Node, NodeId, ObjectTree, Palette},
    representation::Backbone,
    selection_ui::PickMode,
    view_edit::scoped_representation_mask,
};

const HELP: &[&str] = &[
    "scene delete ID: delete one object and its source records",
    "scene list / scene panel show|hide|width POINTS / scene expand ID / scene collapse ID",
    "scene group NAME / scene rename ID NAME / scene ungroup ID",
    "scene move ID GROUP|root / scene before ID SIBLING / scene focus ID",
    "scene show ID / scene hide ID / scene fit",
    "scene atoms ID show|hide hydrogens|water   change atom visibility",
    "scene color ID COLOR   named color, RGB (0..1), element or chain",
    "scene repr ID show|hide sticks|spheres|lines|cartoon|ribbon|putty|water_dots",
    "scene label ID ...   label objects, residues, chains or atoms (help scene label)",
    "scene undo   undo the last scene edit",
];
const ACTION_WIDTH: f32 = 15.0;
const ROW_HEIGHT: f32 = 17.0;

const LABEL_HELP: &[&str] = &[
    "scene label ID show|hide   display object names",
    "scene label ID by FIELD   label the object or group using FIELD",
    "scene label ID clear   clear object names and molecular labels",
    "sele label by FIELD   label the current selection",
    "Fields: residues, chains, atom-name, element, residue-name, residue-code, residue-id, chain-id",
    "        b-factor, occupancy, vdw-radius, atom-id, atom-index",
    "Residues and chains use one label per group. Atom index is one-based in the current record.",
    "scene label ID style font sans|mono | size POINTS | color COLOR",
    "scene label ID style line show|hide | line-color COLOR | line-width POINTS",
    "scene label ID style offset X Y | reset",
    "Size 6–32 pt, line width 0.5–4 pt, offsets -80 to 80 pt. Positive offsets move right and down.",
    "Use a named color or three RGB values in 0..1. Group edits apply to all current descendants.",
    "Example: scene label 1 style line show",
    "Example: scene label 1 style offset 20 -12",
    "Example: scene label 1 by residues",
];

const ATOM_VISIBILITY_HELP: &[&str] = &[
    "scene atoms ID show|hide hydrogens|water",
    "Change atom visibility on one object or every molecular object in a group.",
    "Hydrogens matches atoms with atomic number 1. Water matches every atom in a recognized water residue.",
    "Water dots follow water atom visibility. Use scene repr ID show|hide water_dots to control the water-dot representation.",
    "Examples: scene atoms 1 hide hydrogens, scene atoms 2 show water",
];

#[derive(Clone, Copy)]
pub(super) enum SceneCommand<'a> {
    List,
    Panel(bool),
    PanelWidth(u16),
    Expand(NodeId, bool),
    Group(&'a str),
    Rename(NodeId, &'a str),
    Ungroup(NodeId),
    Move(NodeId, Option<NodeId>),
    Before(NodeId, NodeId),
    Focus(NodeId),
    Delete(NodeId),
    Visibility(NodeId, bool),
    Label(NodeId, bool),
    LabelBy(NodeId, LabelContent),
    LabelClear(NodeId),
    LabelStyle(NodeId, LabelStyleProperty),
    Color(NodeId, Palette),
    Representation(NodeId, Representation, bool),
    AtomVisibility(NodeId, AtomCategory, bool),
    Fit,
    Undo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AtomCategory {
    Hydrogens,
    Water,
}

impl AtomCategory {
    fn name(self) -> &'static str {
        match self {
            Self::Hydrogens => "hydrogens",
            Self::Water => "water",
        }
    }

    fn matches(self, atom: &crate::scene::AtomView) -> bool {
        match self {
            Self::Hydrogens => atom.z == 1,
            Self::Water => crate::selection::is_water_residue(&atom.residue_name),
        }
    }
}

impl<'a> SceneCommand<'a> {
    pub(super) fn console_text(self) -> String {
        use crate::command::{palette_text, rgb_text, show_hide};
        let action = match self {
            Self::List => "list".into(),
            Self::Panel(show) => format!("panel {}", show_hide(show)),
            Self::PanelWidth(width) => format!("panel width {width}"),
            Self::Expand(id, open) => format!("{} {id}", if open { "expand" } else { "collapse" }),
            Self::Group(name) => format!("group \"{name}\""),
            Self::Rename(id, name) => format!("rename {id} \"{name}\""),
            Self::Ungroup(id) => format!("ungroup {id}"),
            Self::Move(id, Some(group)) => format!("move {id} {group}"),
            Self::Move(id, None) => format!("move {id} root"),
            Self::Before(id, sibling) => format!("before {id} {sibling}"),
            Self::Focus(id) => format!("focus {id}"),
            Self::Delete(id) => format!("delete {id}"),
            Self::Visibility(id, show) => format!("{} {id}", show_hide(show)),
            Self::Label(id, show) => format!("label {id} {}", show_hide(show)),
            Self::LabelBy(id, content) => format!("label {id} by {}", content.name()),
            Self::LabelClear(id) => format!("label {id} clear"),
            Self::LabelStyle(id, property) => {
                let property = match property {
                    LabelStyleProperty::Reset => "reset".into(),
                    LabelStyleProperty::Font(font) => format!("font {}", font.name()),
                    LabelStyleProperty::Size(size) => format!("size {size}"),
                    LabelStyleProperty::Color(rgb) => format!("color {}", rgb_text(rgb)),
                    LabelStyleProperty::Leader(show) => format!("line {}", show_hide(show)),
                    LabelStyleProperty::LeaderColor(rgb) => {
                        format!("line-color {}", rgb_text(rgb))
                    }
                    LabelStyleProperty::LeaderWidth(width) => format!("line-width {width}"),
                    LabelStyleProperty::Offset([x, y]) => format!("offset {x} {y}"),
                };
                format!("label {id} style {property}")
            }
            Self::Color(id, palette) => format!("color {id} {}", palette_text(palette)),
            Self::Representation(id, kind, show) => {
                format!("repr {id} {} {}", show_hide(show), kind.name())
            }
            Self::AtomVisibility(id, category, show) => {
                format!("atoms {id} {} {}", show_hide(show), category.name())
            }
            Self::Fit => "fit".into(),
            Self::Undo => "undo".into(),
        };
        format!("scene {action}")
    }

    pub fn parse(arguments: &'a str) -> Result<Self, String> {
        let (verb, rest) = split_word(arguments);
        match verb {
            "" | "list" if rest.is_empty() => return Ok(Self::List),
            "group" => return Ok(Self::Group(unquote(rest))),
            "undo" if rest.is_empty() => return Ok(Self::Undo),
            "fit" if rest.is_empty() => return Ok(Self::Fit),
            "panel" => {
                let (action, value) = split_word(rest);
                return if action == "width" {
                    value
                        .parse::<u16>()
                        .ok()
                        .filter(|width| (184..=420).contains(width))
                        .map(Self::PanelWidth)
                        .ok_or_else(|| {
                            "scene panel width requires an integer from 184 to 420".into()
                        })
                } else {
                    display_flag(rest).map(Self::Panel)
                };
            }
            _ => {}
        }
        let (id, rest) = split_word(rest);
        let id = parse_id(id)?;
        Ok(match verb {
            "rename" => Self::Rename(id, unquote(rest)),
            "move" => Self::Move(
                id,
                if rest == "root" {
                    None
                } else {
                    Some(parse_id(rest)?)
                },
            ),
            "before" => Self::Before(id, parse_id(rest)?),
            "label" => return Self::parse_label(id, rest),
            "color" => {
                if rest.is_empty() {
                    return Err("usage: scene color ID COLOR".into());
                }
                let palette = match Color::parse(rest)? {
                    Color::Element => Palette::Element,
                    Color::Chain => Palette::Chain,
                    Color::Grey => Palette::Solid([0.75; 3]),
                    Color::Solid { rgb, .. } => Palette::Solid(rgb),
                    Color::Scalar(..) => {
                        return Err("scene color supports a solid color, element or chain".into());
                    }
                };
                Self::Color(id, palette)
            }
            "repr" => {
                let (flag, name) = split_word(rest);
                let kind = tree_representations()
                    .find(|kind| kind.name() == name)
                    .ok_or(
                        "scene repr supports sticks, spheres, lines, cartoon, ribbon, putty or water_dots",
                    )?;
                Self::Representation(id, kind, display_flag(flag)?)
            }
            "atoms" => {
                let (flag, rest) = split_word(rest);
                let (name, trailing) = split_word(rest);
                if !trailing.is_empty() {
                    return Err("usage: scene atoms ID show|hide hydrogens|water".into());
                }
                let category = match name {
                    "hydrogen" | "hydrogens" => AtomCategory::Hydrogens,
                    "water" | "waters" => AtomCategory::Water,
                    _ => {
                        return Err("usage: scene atoms ID show|hide hydrogens|water".into());
                    }
                };
                Self::AtomVisibility(id, category, display_flag(flag)?)
            }
            "focus" if rest.is_empty() => Self::Focus(id),
            "delete" | "remove" if rest.is_empty() => Self::Delete(id),
            "ungroup" if rest.is_empty() => Self::Ungroup(id),
            "show" | "hide" if rest.is_empty() => Self::Visibility(id, display_flag(verb)?),
            "expand" | "collapse" if rest.is_empty() => Self::Expand(id, verb == "expand"),
            _ => {
                return Err(
                    "unknown scene operation or unexpected arguments; use help scene".into(),
                );
            }
        })
    }

    fn parse_label(id: NodeId, arguments: &str) -> Result<Self, String> {
        let (action, value) = split_word(arguments);
        match action {
            "show" | "hide" if value.is_empty() => Ok(Self::Label(id, display_flag(action)?)),
            "clear" if value.is_empty() => Ok(Self::LabelClear(id)),
            "by" => LabelContent::parse(value)
                .map(|content| Self::LabelBy(id, content))
                .ok_or_else(|| format!("unknown label field {value:?}; use help scene label")),
            "style" => parse_label_style_property(value).map(|style| Self::LabelStyle(id, style)),
            _ => Err("usage: scene label ID show|hide|clear|by|style; use help scene label".into()),
        }
    }
}

fn parse_label_style_property(arguments: &str) -> Result<LabelStyleProperty, String> {
    let (property, value) = split_word(arguments);
    let usage = || "invalid label style option or value; use help scene label".to_owned();
    let parse_number = |value: &str| {
        value
            .parse::<f32>()
            .ok()
            .filter(|number| number.is_finite())
            .ok_or_else(usage)
    };
    let parse_color = |value: &str| -> Result<[f32; 3], String> {
        let color = |message: &str| format!("invalid label color: {message}");
        let channels: Vec<_> = value.split_whitespace().collect();
        match channels.as_slice() {
            [name] => crate::named_color(name).ok_or_else(|| color("expected a named color")),
            [r, g, b] => {
                let rgb = [parse_number(r)?, parse_number(g)?, parse_number(b)?];
                rgb.into_iter()
                    .all(|channel| (0.0..=1.0).contains(&channel))
                    .then_some(rgb)
                    .ok_or_else(|| color("RGB channels must be in 0..1"))
            }
            _ => Err(color("expected a named color or three RGB channels")),
        }
    };
    match property {
        "reset" if value.is_empty() => Ok(LabelStyleProperty::Reset),
        "font" if split_word(value).1.is_empty() => LabelFont::parse(value)
            .map(LabelStyleProperty::Font)
            .ok_or_else(usage),
        "size" if split_word(value).1.is_empty() => {
            let size = parse_number(value)?;
            (6.0..=32.0)
                .contains(&size)
                .then_some(LabelStyleProperty::Size(size))
                .ok_or_else(usage)
        }
        "color" if !value.is_empty() => parse_color(value).map(LabelStyleProperty::Color),
        "line" => display_flag(value).map(LabelStyleProperty::Leader),
        "line-color" if !value.is_empty() => {
            parse_color(value).map(LabelStyleProperty::LeaderColor)
        }
        "line-width" if split_word(value).1.is_empty() => {
            let width = parse_number(value)?;
            (0.5..=4.0)
                .contains(&width)
                .then_some(LabelStyleProperty::LeaderWidth(width))
                .ok_or_else(usage)
        }
        "offset" => {
            let (x, rest) = split_word(value);
            let (y, extra) = split_word(rest);
            if x.is_empty() || y.is_empty() || !extra.is_empty() {
                return Err(usage());
            }
            let offset = [parse_number(x)?, parse_number(y)?];
            offset
                .into_iter()
                .all(|component| component.abs() <= 80.0)
                .then_some(LabelStyleProperty::Offset(offset))
                .ok_or_else(usage)
        }
        _ => Err(usage()),
    }
}

fn split_word(text: &str) -> (&str, &str) {
    text.split_once(char::is_whitespace)
        .map_or((text, ""), |(word, rest)| (word, rest.trim()))
}

fn unquote(text: &str) -> &str {
    text.strip_prefix('"')
        .and_then(|text| text.strip_suffix('"'))
        .unwrap_or(text)
}

fn parse_id(text: &str) -> Result<NodeId, String> {
    text.parse()
        .map_err(|_| "expected a scene node ID from scene list; use help scene".into())
}

fn display_flag(text: &str) -> Result<bool, String> {
    match text {
        "show" => Ok(true),
        "hide" => Ok(false),
        _ => Err("expected show or hide".into()),
    }
}

fn tree_representations() -> impl Iterator<Item = Representation> {
    Representation::ALL
        .into_iter()
        .filter(|kind| *kind != Representation::Surface)
}

pub(super) struct ObjectPanel {
    pub open: bool,
    width: Option<u16>,
    collapsed: HashSet<NodeId>,
    name_edit: Option<NameEdit>,
}

impl Default for ObjectPanel {
    fn default() -> Self {
        Self {
            open: true,
            width: None,
            collapsed: HashSet::new(),
            name_edit: None,
        }
    }
}

struct NameEdit {
    id: Option<NodeId>,
    text: String,
    focus: bool,
}

#[derive(Default)]
pub(super) struct SceneHistory {
    patches: VecDeque<ScenePatch>,
    bytes: usize,
}

#[derive(Default)]
struct ScenePatch {
    tree: Option<ObjectTree>,
    objects: Vec<ObjectPatch>,
    measurement: Option<(String, Option<crate::measurement::SceneMeasurement>)>,
}

enum ObjectPatch {
    Color {
        id: NodeId,
        record: usize,
        scoped: bool,
        palette: Option<Palette>,
        colors: Vec<[f32; 3]>,
        explicit: Vec<bool>,
    },
    Representation {
        id: NodeId,
        record: usize,
        scoped: bool,
        kind: Representation,
        previous: Option<bool>,
        enabled: bool,
        mask: Option<Vec<bool>>,
    },
    AtomVisibility {
        id: NodeId,
        record: usize,
        visible: Vec<bool>,
    },
}

#[derive(Clone, Copy)]
pub(super) enum SelectionStyle {
    Color(Palette),
    Representation(Representation, bool),
}

impl ScenePatch {
    fn bytes(&self) -> usize {
        let tree = self.tree.as_ref().map_or(0, |tree| {
            tree.nodes()
                .iter()
                .map(|node| std::mem::size_of::<Node>() + node.name.len())
                .sum()
        });
        let measurement = self
            .measurement
            .as_ref()
            .map_or(0, |(name, value)| name.len() + std::mem::size_of_val(value));
        tree + measurement
            + self
                .objects
                .iter()
                .map(|patch| match patch {
                    ObjectPatch::Color {
                        colors, explicit, ..
                    } => colors.len() * std::mem::size_of::<[f32; 3]>() + explicit.len(),
                    ObjectPatch::Representation { mask, .. } => mask.as_ref().map_or(0, Vec::len),
                    ObjectPatch::AtomVisibility { visible, .. } => visible.len(),
                })
                .sum::<usize>()
    }
}

struct ObjectView<'a> {
    file: &'a LoadedFile,
    molecule: &'a mut Molecule,
    style: &'a mut Style,
    backbone: &'a mut Option<Result<Backbone, String>>,
}

impl ObjectView<'_> {
    fn prepare_backbone(&mut self, document: &axmol_app::Document) {
        if self.backbone.is_none() {
            *self.backbone = self.file.build_backbone(document, self.molecule);
        }
    }

    fn default_representation(
        &mut self,
        kind: Representation,
        document: &axmol_app::Document,
        gpu: bool,
    ) -> (bool, Option<Vec<bool>>) {
        let cartoon = if gpu
            && matches!(kind, Representation::Sticks | Representation::Cartoon)
            && self.file.active.is_some_and(|(record, _)| {
                self.file.result.structures()[record]
                    .topology()
                    .residues()
                    .iter()
                    .any(|residue| crate::selection::is_polymer_residue(residue.name()))
            }) {
            self.prepare_backbone(document);
            AxmolApp::has_cartoon(self.backbone.as_ref())
        } else {
            false
        };
        self.molecule.default_representation(kind, cartoon)
    }
}

impl AxmolApp {
    pub(super) fn replace_object_tree(&mut self, tree: ObjectTree) {
        self.viewport.invalidate_surfaces();
        self.object_tree = tree;
        self.scene_history = SceneHistory::default();
        self.scene_measurements.clear();
        self.object_panel.collapsed.clear();
        self.object_panel.name_edit = None;
        self.sele.highlight = true;
        self.sele.labels = None;
    }

    pub(super) fn scene_help(&mut self) {
        for line in HELP {
            self.say(*line);
        }
    }

    pub(super) fn scene_label_help(&mut self) {
        for &line in LABEL_HELP {
            self.say(line);
        }
    }

    pub(super) fn scene_atom_visibility_help(&mut self) {
        for &line in ATOM_VISIBILITY_HELP {
            self.say(line);
        }
    }

    pub(super) fn execute_scene(&mut self, command: SceneCommand<'_>) -> Result<(), String> {
        use SceneCommand as S;
        match command {
            S::List => {
                let rows: Vec<_> = self
                    .object_tree
                    .sort_rows()
                    .into_iter()
                    .map(|(depth, node)| {
                        let state = if self.object_tree.visible(node.id) {
                            "visible"
                        } else {
                            "hidden"
                        };
                        let active = self
                            .loaded
                            .as_ref()
                            .is_some_and(|file| file.node == node.id);
                        format!(
                            "{}{} {} {} [{state}]{}",
                            "  ".repeat(depth),
                            node.id,
                            if node.group { "group" } else { "object" },
                            node.name,
                            if active { " [active]" } else { "" }
                        )
                    })
                    .collect();
                for row in rows {
                    self.say(row);
                }
                if self.object_tree.nodes().is_empty() {
                    self.say("scene is empty");
                }
            }
            S::Panel(open) => self.object_panel.open = open,
            S::PanelWidth(points) => self.object_panel.width = Some(points),
            S::Expand(id, open) => {
                if !self.object_tree.node(id)?.group {
                    return Err("only groups can be expanded or collapsed".into());
                }
                if open {
                    self.object_panel.collapsed.remove(&id);
                } else {
                    self.object_panel.collapsed.insert(id);
                }
            }
            S::Focus(id) => {
                let key = self
                    .displayed_objects()
                    .find(|(file, _)| file.node == id)
                    .and_then(|(file, _)| file.identity())
                    .ok_or("scene focus requires an object ID")?
                    .0;
                self.focus_object(Some(&key.get().to_string()))?;
            }
            S::Delete(id) => {
                let name = self.delete_source(id)?;
                self.say(format!("deleted object {name}"));
            }
            S::Fit => self.frame_target(crate::command::CameraTarget::All, false)?,
            S::Undo => self.undo_scene()?,
            S::Color(id, palette) => self.change_scene_objects(id, Some(palette), None)?,
            S::Representation(id, kind, show) => {
                self.change_scene_objects(id, None, Some((kind, show)))?;
            }
            S::AtomVisibility(id, category, show) => {
                self.change_scene_atom_visibility(id, category, show)?;
            }
            edit => self.edit_scene_tree(edit)?,
        }
        Ok(())
    }

    fn edit_scene_tree(&mut self, command: SceneCommand<'_>) -> Result<(), String> {
        let mut next = self.object_tree.clone();
        match command {
            SceneCommand::Group(name) => {
                let id = next.add(name, true)?;
                self.object_panel.collapsed.remove(&id);
                self.say(format!("created group {id} {name}"));
            }
            SceneCommand::Rename(id, name) => next.rename(id, name)?,
            SceneCommand::Ungroup(id) => next.ungroup(id)?,
            SceneCommand::Move(id, parent) => next.move_into(id, parent)?,
            SceneCommand::Before(id, before) => next.place_before(id, before)?,
            SceneCommand::Visibility(id, show) => next.node_mut(id)?.visible = show,
            SceneCommand::Label(id, show) => {
                for target in next.targets(id)? {
                    next.node_mut(target)?.label = show;
                }
            }
            SceneCommand::LabelBy(id, content) => {
                for target in next.targets(id)? {
                    next.node_mut(target)?.label_content = Some(content);
                }
            }
            SceneCommand::LabelClear(id) => {
                for target in next.targets(id)? {
                    let node = next.node_mut(target)?;
                    node.label = false;
                    node.label_content = None;
                }
            }
            SceneCommand::LabelStyle(id, property) => {
                for target in next.targets(id)? {
                    let label_style = &mut next.node_mut(target)?.label_style;
                    label_style.set(property);
                    label_style.validate()?;
                }
            }
            _ => return Err("invalid scene tree edit".into()),
        }
        if next != self.object_tree {
            let previous = std::mem::replace(&mut self.object_tree, next);
            self.record_scene_patch(ScenePatch {
                tree: Some(previous),
                ..ScenePatch::default()
            });
            if !matches!(
                command,
                SceneCommand::Label(..)
                    | SceneCommand::LabelBy(..)
                    | SceneCommand::LabelClear(..)
                    | SceneCommand::LabelStyle(..)
            ) {
                self.invalidate_geometry();
            }
        }
        Ok(())
    }

    fn change_scene_objects(
        &mut self,
        id: NodeId,
        palette: Option<Palette>,
        repr: Option<(Representation, bool)>,
    ) -> Result<(), String> {
        let targets = self.object_tree.targets(id)?;
        if targets.is_empty() {
            return Err("this group has no molecular objects".into());
        }
        if repr.is_some_and(|(kind, _)| kind == Representation::Surface) {
            return Err("use the active object's Surface controls".into());
        }
        let mut patches = Vec::new();
        let gpu = self.viewport.gpu_enabled();
        for object in targets {
            let node = self.object_tree.node_mut(object)?;
            let previous_palette = node.palette;
            if palette.is_some() {
                node.palette = palette;
            }
            let document = &self.document;
            let Some(mut view) = find_object_view(
                &mut self.loaded,
                &mut self.mol,
                &mut self.style,
                &mut self.backbone,
                &mut self.other_objects,
                object,
            ) else {
                continue;
            };
            let record = view.file.active.ok_or("object has no active record")?.0;
            if let Some(palette) = palette {
                patches.push(ObjectPatch::Color {
                    id: object,
                    record,
                    scoped: false,
                    palette: previous_palette,
                    colors: view.molecule.color.clone(),
                    explicit: view.molecule.explicit_color.clone(),
                });
                palette.apply(view.molecule);
            }
            if let Some((kind, show)) = repr {
                let previous = node.representations.insert(kind, show);
                let mask = view.molecule.representation_masks[kind as usize].take();
                let enabled = view.style.representation(kind);
                if previous != Some(show) || enabled != show || mask.is_some() {
                    patches.push(ObjectPatch::Representation {
                        id: object,
                        record,
                        scoped: false,
                        kind,
                        previous,
                        enabled,
                        mask,
                    });
                    view.style.set_representation(kind, show);
                }
                if show && kind.is_backbone() && gpu {
                    view.prepare_backbone(document);
                }
            }
        }
        if !patches.is_empty() {
            self.record_scene_patch(ScenePatch {
                objects: patches,
                ..ScenePatch::default()
            });
            self.invalidate_geometry();
        }
        Ok(())
    }

    fn atom_category_visible(&self, id: NodeId, category: AtomCategory) -> Option<bool> {
        let targets = self.object_tree.targets(id).ok()?;
        let mut found = false;
        let mut visible = false;
        for (file, view) in self.displayed_objects() {
            if !targets.contains(&file.node) {
                continue;
            }
            for (atom, &is_visible) in view.molecule.atoms.iter().zip(&view.molecule.visible) {
                if category.matches(atom) {
                    found = true;
                    visible |= is_visible;
                }
            }
        }
        found.then_some(visible)
    }

    fn change_scene_atom_visibility(
        &mut self,
        id: NodeId,
        category: AtomCategory,
        show: bool,
    ) -> Result<(), String> {
        let targets = self.object_tree.targets(id)?;
        if targets.is_empty() {
            return Err("this group has no molecular objects".into());
        }
        let eligible: Vec<_> = self
            .displayed_objects()
            .filter(|(file, view)| {
                targets.contains(&file.node)
                    && view
                        .molecule
                        .atoms
                        .iter()
                        .any(|atom| category.matches(atom))
            })
            .filter_map(|(file, _)| file.active.map(|(record, _)| (file.node, record)))
            .collect();
        if eligible.is_empty() {
            return Err(format!("no {} atoms in the target", category.name()));
        }

        let mut patches = Vec::new();
        for (object, record) in eligible {
            let Some(view) = find_object_view(
                &mut self.loaded,
                &mut self.mol,
                &mut self.style,
                &mut self.backbone,
                &mut self.other_objects,
                object,
            ) else {
                continue;
            };
            if view.file.active.is_none_or(|(active, _)| active != record) {
                continue;
            }
            let previous = view.molecule.visible.clone();
            let mut changed = false;
            for (atom, visible) in view.molecule.atoms.iter().zip(&mut view.molecule.visible) {
                if category.matches(atom) && *visible != show {
                    *visible = show;
                    changed = true;
                }
            }
            if changed {
                // Save the pre-edit mask so scene undo restores this object's visibility.
                patches.push(ObjectPatch::AtomVisibility {
                    id: object,
                    record,
                    visible: previous,
                });
            }
        }
        if !patches.is_empty() {
            self.record_scene_patch(ScenePatch {
                objects: patches,
                ..ScenePatch::default()
            });
            self.invalidate_geometry();
        }
        Ok(())
    }

    pub(super) fn style_sele(&mut self, edit: SelectionStyle) -> Result<(), String> {
        let targets: Vec<_> = self
            .displayed_objects()
            .filter(|(_, view)| view.molecule.selected.contains(&true))
            .map(|(file, _)| file.node)
            .collect();
        if targets.is_empty() {
            return Err("sele is empty".into());
        }

        let mut patches = Vec::new();
        let gpu = self.viewport.gpu_enabled();
        for id in targets {
            let node = self.object_tree.node(id)?;
            let Some(mut view) = find_object_view(
                &mut self.loaded,
                &mut self.mol,
                &mut self.style,
                &mut self.backbone,
                &mut self.other_objects,
                id,
            ) else {
                continue;
            };
            let record = view.file.active.ok_or("object has no active record")?.0;
            let mol = &mut *view.molecule;
            match edit {
                SelectionStyle::Color(palette) => {
                    patches.push(ObjectPatch::Color {
                        id,
                        record,
                        scoped: true,
                        palette: node.palette,
                        colors: mol.color.clone(),
                        explicit: mol.explicit_color.clone(),
                    });
                    match palette {
                        Palette::Solid(rgb) => mol.color_selected(rgb),
                        Palette::Element | Palette::Chain => {
                            let colors = match palette {
                                Palette::Chain => mol.chain_colors(),
                                _ => mol
                                    .atoms
                                    .iter()
                                    .map(|atom| crate::elements::cpk_color(&atom.symbol))
                                    .collect(),
                            };
                            for (slot, rgb) in colors.into_iter().enumerate() {
                                if mol.selected[slot] {
                                    mol.color[slot] = rgb;
                                    mol.explicit_color[slot] = true;
                                }
                            }
                        }
                    }
                }
                SelectionStyle::Representation(kind, show) => {
                    let enabled = view.style.representation(kind);
                    let mut scope = mol.selected.clone();
                    if kind.is_backbone() {
                        crate::selection::expand_residues(mol, &mut scope);
                    }
                    let mask = &mut mol.representation_masks[kind as usize];
                    let next = scoped_representation_mask(mask.as_deref(), enabled, &scope, show);
                    if mask.as_ref() == Some(&next) {
                        continue;
                    }
                    patches.push(ObjectPatch::Representation {
                        id,
                        record,
                        scoped: true,
                        kind,
                        previous: node.representations.get(&kind).copied(),
                        enabled,
                        mask: mask.replace(next),
                    });
                    if show && kind.is_backbone() && gpu {
                        view.prepare_backbone(&self.document);
                    }
                }
            }
        }
        if !patches.is_empty() {
            self.record_scene_patch(ScenePatch {
                objects: patches,
                ..ScenePatch::default()
            });
            self.invalidate_geometry();
            if !gpu
                && matches!(edit, SelectionStyle::Representation(kind, true) if kind.is_backbone())
            {
                self.say("cartoon, ribbon and putty need the wgpu viewport");
            }
        }
        Ok(())
    }

    pub(super) fn edit_scene_measurement(
        &mut self,
        name: String,
        value: Option<crate::measurement::SceneMeasurement>,
    ) -> Result<(), String> {
        use crate::measurement::{MEASUREMENT_LIMIT, valid_name};

        if !valid_name(&name) {
            return Err(
                "measurement name must have 1–64 letters, digits, underscores or hyphens".into(),
            );
        }
        let previous = self.scene_measurements.get(&name).copied();
        if let Some(value) = value {
            if previous == Some(value) {
                return Ok(());
            }
            if previous.is_none() && self.scene_measurements.len() == MEASUREMENT_LIMIT {
                return Err(format!(
                    "at most {MEASUREMENT_LIMIT} scene measurements are supported"
                ));
            }
            let number = self.scene_measurement_value(value)?;
            self.scene_measurements.insert(name.clone(), value);
            self.say(format!("{name} = {} [scene]", value.format(number)));
        } else if self.scene_measurements.remove(&name).is_none() {
            return Err(format!("unknown scene measurement {name}"));
        }
        self.record_scene_patch(ScenePatch {
            measurement: Some((name, previous)),
            ..ScenePatch::default()
        });
        self.dirty = true;
        Ok(())
    }

    fn record_scene_patch(&mut self, patch: ScenePatch) {
        const BUDGET: usize = 32 * 1024 * 1024;
        let bytes = patch.bytes();
        let history = &mut self.scene_history;
        if bytes > BUDGET {
            *history = SceneHistory::default();
            self.say("scene edit exceeded the undo budget; scene history was cleared");
            return;
        }
        while history.patches.len() >= 32 || history.bytes + bytes > BUDGET {
            if let Some(old) = history.patches.pop_front() {
                history.bytes -= old.bytes();
            }
        }
        history.bytes += bytes;
        history.patches.push_back(patch);
    }

    fn restore_scene_measurement(
        &mut self,
        name: String,
        previous: Option<crate::measurement::SceneMeasurement>,
    ) {
        if let Some(previous) = previous {
            self.scene_measurements.insert(name, previous);
        } else {
            self.scene_measurements.remove(&name);
        }
        self.dirty = true;
    }

    fn undo_scene(&mut self) -> Result<(), String> {
        let patch = self
            .scene_history
            .patches
            .pop_back()
            .ok_or("nothing to undo in the scene")?;
        self.scene_history.bytes -= patch.bytes();
        if let Some((name, previous)) = patch.measurement {
            self.restore_scene_measurement(name, previous);
            self.say("undid last scene edit");
            return Ok(());
        }
        if let Some(mut previous) = patch.tree {
            // New imports are independent of tree edits and remain in the scene.
            previous.keep_new_sources(&self.object_tree);
            self.object_tree = previous;
        }
        self.undo_scene_objects(patch.objects)?;
        self.invalidate_geometry();
        self.say("undid last scene edit");
        Ok(())
    }

    fn undo_scene_objects(&mut self, patches: Vec<ObjectPatch>) -> Result<(), String> {
        for patch in patches {
            let (id, edited, scoped) = match &patch {
                ObjectPatch::Color {
                    id, record, scoped, ..
                }
                | ObjectPatch::Representation {
                    id, record, scoped, ..
                } => (*id, *record, *scoped),
                ObjectPatch::AtomVisibility { id, record, .. } => (*id, *record, true),
            };
            if scoped {
                let current = self
                    .displayed_objects()
                    .find_map(|(file, _)| (file.node == id).then_some(file.active).flatten());
                if current.is_none_or(|(record, _)| record != edited) {
                    continue;
                }
            }
            let node = self.object_tree.node_mut(id)?;
            match &patch {
                ObjectPatch::Color { palette, .. } => node.palette = *palette,
                ObjectPatch::Representation { kind, previous, .. } => {
                    if let Some(show) = previous {
                        node.representations.insert(*kind, *show);
                    } else {
                        node.representations.remove(kind);
                    }
                }
                ObjectPatch::AtomVisibility { .. } => {}
            }
            let document = &self.document;
            let gpu = self.viewport.gpu_enabled();
            let Some(mut view) = find_object_view(
                &mut self.loaded,
                &mut self.mol,
                &mut self.style,
                &mut self.backbone,
                &mut self.other_objects,
                id,
            ) else {
                continue;
            };
            let record = view.file.active.ok_or("object has no active record")?.0;
            match patch {
                ObjectPatch::Color {
                    palette,
                    colors,
                    explicit,
                    ..
                } => {
                    if record == edited {
                        view.molecule.color = colors;
                        view.molecule.explicit_color = explicit;
                    } else if let Some(palette) = palette {
                        palette.apply(view.molecule);
                    } else {
                        view.molecule.color_cpk();
                        view.molecule.explicit_color.fill(false);
                    }
                }
                ObjectPatch::Representation {
                    kind,
                    previous,
                    enabled,
                    mask,
                    ..
                } => {
                    let (enabled, mask) = if record == edited {
                        (enabled, mask)
                    } else {
                        previous.map_or_else(
                            || view.default_representation(kind, document, gpu),
                            |show| (show, None),
                        )
                    };
                    view.style.set_representation(kind, enabled);
                    view.molecule.representation_masks[kind as usize] = mask;
                    if gpu
                        && kind.is_backbone()
                        && view.molecule.has_representation(view.style, kind)
                    {
                        view.prepare_backbone(document);
                    }
                }
                ObjectPatch::AtomVisibility { visible, .. } => {
                    if record == edited {
                        view.molecule.visible = visible;
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn draw_object_panel(&mut self, ui: &mut egui::Ui) {
        if self.object_panel.open && ui.available_width() >= 456.0 {
            let max = (ui.available_width() - 272.0).min(420.0);
            let mut panel = egui::Panel::right("objects")
                .resizable(true)
                .default_size(210.0)
                .size_range(184.0..=max);
            if let Some(width) = self.object_panel.width.take() {
                panel = panel.exact_size(f32::from(width).min(max));
                ui.ctx().request_repaint();
            }
            panel.show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                self.show_object_tree(ui);
            });
            if let Some(size) = Self::resized_panel(ui, "objects") {
                self.echo_command(&format!("scene panel width {:.0}", size.x));
            }
        }
        self.draw_object_name(ui.ctx());
    }

    fn show_object_tree(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing = egui::vec2(2.0, 1.0);
        ui.horizontal(|ui| {
            ui.strong("Objects");
            if ui.small_button("+ Group").clicked() {
                self.object_panel.name_edit = Some(NameEdit {
                    id: None,
                    text: String::new(),
                    focus: true,
                });
            }
            ui.menu_button("...", |ui| {
                if ui.button("Fit visible").clicked() {
                    self.submit(Command::Scene(SceneCommand::Fit));
                    ui.close();
                }
                if ui
                    .add_enabled(
                        !self.scene_history.patches.is_empty(),
                        egui::Button::new("Undo scene edit"),
                    )
                    .clicked()
                {
                    self.submit(Command::Scene(SceneCommand::Undo));
                    ui.close();
                }
                if ui.button("Hide Objects panel").clicked() {
                    self.submit(Command::Scene(SceneCommand::Panel(false)));
                    ui.close();
                }
            });
        });
        ui.separator();
        let rows: Vec<_> = self
            .object_tree
            .sort_rows()
            .into_iter()
            .filter(|(_, node)| {
                !self
                    .object_tree
                    .ancestors(node.id)
                    .any(|parent| self.object_panel.collapsed.contains(&parent.id))
            })
            .map(|(depth, node)| (depth, node.clone()))
            .collect();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if rows.is_empty() {
                    ui.weak("Open or append a structure.");
                }
                self.selection_row(ui);
                for (depth, node) in &rows {
                    self.object_row(ui, *depth, node);
                }
                if egui::DragAndDrop::has_payload_of_type::<SceneDrag>(ui.ctx()) {
                    let root = ui.add(egui::Label::new("Move to root").sense(egui::Sense::hover()));
                    if let Some(drag) = root.dnd_release_payload::<SceneDrag>() {
                        self.submit(Command::Scene(SceneCommand::Move(drag.0, None)));
                    }
                }
            });
    }

    fn object_row(&mut self, ui: &mut egui::Ui, depth: usize, node: &Node) {
        ui.push_id(node.id, |ui| {
            let active = self
                .loaded
                .as_ref()
                .is_some_and(|file| file.node == node.id);
            let visible = self.object_tree.visible(node.id);
            let open = !self.object_panel.collapsed.contains(&node.id);
            let before =
                ui.allocate_response(egui::vec2(ui.available_width(), 3.0), egui::Sense::hover());
            if let Some(drag) = before.dnd_hover_payload::<SceneDrag>()
                && drag.0 != node.id
            {
                ui.painter().hline(
                    before.rect.x_range(),
                    before.rect.center().y,
                    ui.visuals().selection.stroke,
                );
            }
            if let Some(drag) = before.dnd_release_payload::<SceneDrag>() {
                self.submit(Command::Scene(SceneCommand::Before(drag.0, node.id)));
            }
            ui.horizontal(|ui| {
                let indent = [0.0, 7.0, 14.0, 21.0, 28.0, 35.0][depth.min(5)];
                ui.add_space(indent);
                if node.group {
                    if ui
                        .add_sized(
                            [14.0, ROW_HEIGHT],
                            egui::Button::new(if open { "-" } else { "+" }).small(),
                        )
                        .on_hover_text("Expand or collapse group")
                        .clicked()
                    {
                        self.submit(Command::Scene(SceneCommand::Expand(node.id, !open)));
                    }
                } else if depth > 0 {
                    ui.allocate_space(egui::vec2(14.0, ROW_HEIGHT));
                }
                let width = row_name_width(ui);
                let name = if visible {
                    egui::RichText::new(&node.name)
                } else {
                    egui::RichText::new(&node.name).weak()
                };
                let name = if node.group { name.strong() } else { name };
                let label = ui
                    .add_sized(
                        [width, ROW_HEIGHT],
                        egui::Button::selectable(active, (name, egui::Atom::grow()))
                            .small()
                            .truncate()
                            .sense(egui::Sense::click_and_drag()),
                    )
                    .on_hover_text(format!("{} · ID {}", node.name, node.id));
                label.dnd_set_drag_payload(SceneDrag(node.id));
                if label.clicked() {
                    let command = if node.group {
                        SceneCommand::Expand(node.id, !open)
                    } else {
                        SceneCommand::Focus(node.id)
                    };
                    self.submit(Command::Scene(command));
                }
                if node.group {
                    if let Some(drag) = label.dnd_hover_payload::<SceneDrag>()
                        && drag.0 != node.id
                    {
                        ui.painter().rect_stroke(
                            label.rect,
                            2.0,
                            ui.visuals().selection.stroke,
                            egui::StrokeKind::Inside,
                        );
                    }
                    if let Some(drag) = label.dnd_release_payload::<SceneDrag>() {
                        self.submit(Command::Scene(SceneCommand::Move(drag.0, Some(node.id))));
                    }
                }
                self.object_row_actions(ui, node);
            });
        });
    }

    fn selection_row(&mut self, ui: &mut egui::Ui) {
        let count = self.selection_count();
        if count == 0 {
            return;
        }
        ui.push_id("current_selection", |ui| {
            ui.horizontal(|ui| {
                let active = self.sele.highlight;
                if ui
                    .add_sized(
                        [row_name_width(ui), ROW_HEIGHT],
                        egui::Button::selectable(
                            active,
                            (format!("(sele) {count}"), egui::Atom::grow()),
                        )
                        .small()
                        .truncate(),
                    )
                    .on_hover_text(format!("{count} atoms selected · toggle outline"))
                    .clicked()
                {
                    self.submit(Command::Select(Selection::Highlight(!active)));
                }
                row_actions(ui, None, |ui, letter| match letter {
                    "A" => {
                        if ui.button("Clear selection").clicked() {
                            self.submit(Command::Select(Selection::Clear));
                            ui.close();
                        }
                        ui.separator();
                        for (label, mode) in [
                            ("Pick residues", PickMode::Residue),
                            ("Pick atoms", PickMode::Atom),
                        ] {
                            if ui.selectable_label(self.sele.mode == mode, label).clicked() {
                                self.submit(Command::Select(Selection::Mode(mode)));
                                ui.close();
                            }
                        }
                    }
                    "S" | "H" => {
                        for kind in tree_representations() {
                            if ui.button(kind.name()).clicked() {
                                self.submit(Command::Select(Selection::Display(
                                    kind,
                                    letter == "S",
                                )));
                                ui.close();
                            }
                        }
                    }
                    "L" => {
                        if ui.button("Clear labels").clicked() {
                            self.submit(Command::Select(Selection::Labels(false)));
                            ui.close();
                        }
                        label_content_menu(ui, self.sele.labels, |content| {
                            self.submit(Command::Select(Selection::LabelBy(content)));
                        });
                    }
                    "C" => color_menu(ui, |palette| {
                        self.submit(Command::Select(Selection::Color(palette)));
                    }),
                    _ => unreachable!(),
                });
            });
        });
    }

    fn object_row_actions(&mut self, ui: &mut egui::Ui, node: &Node) {
        row_actions(ui, node.palette, |ui, letter| match letter {
            "A" => self.object_menu(ui, node),
            "S" => self.object_display_menu(ui, node, true),
            "H" => self.object_display_menu(ui, node, false),
            "L" => self.object_label_menu(ui, node),
            "C" => color_menu(ui, |palette| {
                self.submit(Command::Scene(SceneCommand::Color(node.id, palette)));
            }),
            _ => unreachable!(),
        });
    }

    fn object_label_menu(&mut self, ui: &mut egui::Ui, node: &Node) {
        if ui.button("Clear labels").clicked() {
            self.submit(Command::Scene(SceneCommand::LabelClear(node.id)));
            ui.close();
        }
        label_content_menu(ui, node.label_content, |content| {
            self.submit(Command::Scene(SceneCommand::LabelBy(node.id, content)));
        });
        ui.separator();
        label_menu(ui, "names", |show| {
            self.submit(Command::Scene(SceneCommand::Label(node.id, show)));
        });
        ui.separator();
        if node.group {
            ui.label("Affects all objects in this group");
        }
        let label_style = if node.group {
            let Ok(targets) = self.object_tree.targets(node.id) else {
                return;
            };
            let Some(first) = targets
                .first()
                .and_then(|&id| self.object_tree.node(id).ok())
            else {
                return;
            };
            first.label_style
        } else {
            node.label_style
        };
        label_controls(ui, label_style, |property| {
            self.submit(Command::Scene(SceneCommand::LabelStyle(node.id, property)));
        });
    }

    fn object_display_menu(&mut self, ui: &mut egui::Ui, node: &Node, show: bool) {
        let verb = if show { "Show" } else { "Hide" };
        let kind = if node.group { "group" } else { "object" };
        if ui.button(format!("{verb} {kind}")).clicked() {
            self.submit(Command::Scene(SceneCommand::Visibility(node.id, show)));
            ui.close();
        }
        ui.separator();
        for kind in tree_representations() {
            if ui.button(kind.name()).clicked() {
                self.submit(Command::Scene(SceneCommand::Representation(
                    node.id, kind, show,
                )));
                ui.close();
            }
        }
    }

    fn object_menu(&mut self, ui: &mut egui::Ui, node: &Node) {
        let id = node.id;
        let can_target = self
            .object_tree
            .targets(id)
            .is_ok_and(|targets| !targets.is_empty());
        if ui
            .add_enabled(can_target, egui::Button::new("Zoom to"))
            .clicked()
        {
            self.submit(Command::Frame(
                crate::command::CameraTarget::Node(id),
                false,
            ));
            ui.close();
        }
        if ui
            .add_enabled(can_target, egui::Button::new("Orient"))
            .clicked()
        {
            self.submit(Command::Frame(crate::command::CameraTarget::Node(id), true));
            ui.close();
        }
        if ui
            .add_enabled(can_target, egui::Button::new("Center on"))
            .clicked()
        {
            self.submit(Command::Center(crate::command::CameraTarget::Node(id)));
            ui.close();
        }
        ui.separator();
        for (category, label) in [
            (AtomCategory::Hydrogens, "hydrogens"),
            (AtomCategory::Water, "water atoms"),
        ] {
            if let Some(any_visible) = self.atom_category_visible(id, category) {
                let action = if any_visible { "Hide" } else { "Show" };
                if ui.button(format!("{action} {label}")).clicked() {
                    self.submit(Command::Scene(SceneCommand::AtomVisibility(
                        id,
                        category,
                        !any_visible,
                    )));
                    ui.close();
                }
            }
        }
        ui.separator();
        if ui.button("Rename…").clicked() {
            self.object_panel.name_edit = Some(NameEdit {
                id: Some(node.id),
                text: node.name.clone(),
                focus: true,
            });
            ui.close();
        }
        ui.menu_button("Move to", |ui| {
            let mut destinations: Vec<_> = self
                .object_tree
                .sort_rows()
                .into_iter()
                .filter(|(_, group)| {
                    group.group
                        && group.id != node.id
                        && !self
                            .object_tree
                            .ancestors(group.id)
                            .any(|parent| parent.id == node.id)
                })
                .map(|(depth, group)| {
                    (
                        Some(group.id),
                        format!("{}{} · {}", "  ".repeat(depth), group.name, group.id),
                    )
                })
                .collect();
            destinations.insert(0, (None, "Root".into()));
            for (id, label) in destinations {
                if ui.button(label).clicked() {
                    self.submit(Command::Scene(SceneCommand::Move(node.id, id)));
                    ui.close();
                }
            }
        });
        if node.group && ui.button("Dissolve group").clicked() {
            self.submit(Command::Scene(SceneCommand::Ungroup(node.id)));
            ui.close();
        }
    }

    fn draw_object_name(&mut self, ctx: &egui::Context) {
        let Some(mut edit) = self.object_panel.name_edit.take() else {
            return;
        };
        let mut accepted = false;
        let mut open = true;
        egui::Window::new(if edit.id.is_some() {
            "Rename"
        } else {
            "New group"
        })
        .id(egui::Id::new("scene_name"))
        .collapsible(false)
        .resizable(false)
        .open(&mut open)
        .show(ctx, |ui| {
            let input = ui.text_edit_singleline(&mut edit.text);
            if std::mem::take(&mut edit.focus) {
                input.request_focus();
            }
            let enter = input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            accepted = (ui.button("Apply").clicked() || enter) && !edit.text.trim().is_empty();
        });
        if accepted {
            let command = edit.id.map_or(SceneCommand::Group(&edit.text), |id| {
                SceneCommand::Rename(id, &edit.text)
            });
            self.submit(Command::Scene(command));
        } else if open && !ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.object_panel.name_edit = Some(edit);
        }
    }
}

pub(super) fn paint_label(
    painter: &egui::Painter,
    anchor: egui::Pos2,
    text: &str,
    style: LabelStyle,
    default_size: f32,
    padding: f32,
) {
    let size = style.size.unwrap_or(default_size);
    let font = match style.font {
        LabelFont::Sans => egui::FontId::proportional(size),
        LabelFont::Monospace => egui::FontId::monospace(size),
    };
    let color = label_color(style.color);
    let galley = painter.layout_no_wrap(text.to_owned(), font, color);
    let [x, y] = style.offset;
    let gap = if style.leader { 12.0 } else { 0.0 };
    let position = egui::Align2::CENTER_BOTTOM
        .anchor_size(anchor + egui::vec2(x, y - gap), galley.size())
        .min;
    let bounds = egui::Rect::from_min_size(position, galley.size()).expand(padding);
    if style.leader {
        let endpoint = egui::pos2(
            anchor.x.clamp(bounds.left(), bounds.right()),
            anchor.y.clamp(bounds.top(), bounds.bottom()),
        );
        if anchor != endpoint {
            painter.line_segment(
                [anchor, endpoint],
                egui::Stroke::new(style.leader_width, label_color(style.leader_color)),
            );
        }
    }
    painter.rect_filled(bounds, 2.0, egui::Color32::from_black_alpha(200));
    painter.galley(position, galley, color);
}

fn row_name_width(ui: &egui::Ui) -> f32 {
    (ui.available_width() - 5.0 * (ACTION_WIDTH + ui.spacing().item_spacing.x)).max(12.0)
}

fn row_actions(
    ui: &mut egui::Ui,
    palette: Option<Palette>,
    mut menu: impl FnMut(&mut egui::Ui, &str),
) {
    for (letter, title) in [
        ("A", "Actions"),
        ("S", "Show"),
        ("H", "Hide"),
        ("L", "Labels"),
        ("C", "Color"),
    ] {
        let mut text = egui::RichText::new(letter).small();
        if let ("C", Some(Palette::Solid([red, green, blue]))) = (letter, palette) {
            text = text.color(egui::Color32::from(egui::Rgba::from_rgb(red, green, blue)));
        }
        let button = ui
            .add_sized([ACTION_WIDTH, ROW_HEIGHT], egui::Button::new(text).small())
            .on_hover_text(title);
        let popup = egui::Popup::menu(&button);
        let popup = if letter == "L" {
            popup.close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        } else {
            popup
        };
        popup.show(|ui| menu(ui, letter));
    }
}

fn label_menu(ui: &mut egui::Ui, subject: &str, mut action: impl FnMut(bool)) {
    for (label, show) in [("Show", true), ("Hide", false)] {
        if ui.button(format!("{label} {subject}")).clicked() {
            action(show);
            ui.close();
        }
    }
}

fn label_content_menu(
    ui: &mut egui::Ui,
    current: Option<LabelContent>,
    mut apply: impl FnMut(LabelContent),
) {
    let mut item = |ui: &mut egui::Ui, &(content, _, title)| {
        if ui
            .selectable_label(current == Some(content), title)
            .clicked()
        {
            apply(content);
            ui.close_kind(egui::UiKind::Menu);
        }
    };
    for option in LabelContent::OPTIONS
        .iter()
        .filter(|option| option.0.grouped())
    {
        item(ui, option);
    }
    ui.menu_button("Atom properties", |ui| {
        for option in LabelContent::OPTIONS
            .iter()
            .filter(|option| !option.0.grouped())
        {
            item(ui, option);
        }
    });
}

fn label_controls(
    ui: &mut egui::Ui,
    current: LabelStyle,
    mut style: impl FnMut(LabelStyleProperty),
) {
    ui.label("Label style");

    ui.horizontal(|ui| {
        ui.label("Font");
        for (font, name) in [
            (LabelFont::Sans, "Sans"),
            (LabelFont::Monospace, "Monospace"),
        ] {
            if ui.selectable_label(current.font == font, name).clicked() {
                style(LabelStyleProperty::Font(font));
            }
        }
    });

    let mut size = current.size.unwrap_or(12.0);
    if ui
        .add(egui::Slider::new(&mut size, 6.0..=32.0).text("Size"))
        .changed()
    {
        style(LabelStyleProperty::Size(size));
    }

    if let Some(color) = label_color_picker(ui, "Text color", current.color) {
        style(LabelStyleProperty::Color(color));
    }

    let mut leader = current.leader;
    if ui.checkbox(&mut leader, "Connector line").changed() {
        style(LabelStyleProperty::Leader(leader));
    }
    if leader {
        if let Some(color) = label_color_picker(ui, "Line color", current.leader_color) {
            style(LabelStyleProperty::LeaderColor(color));
        }

        let mut width = current.leader_width;
        if ui
            .add(egui::Slider::new(&mut width, 0.5..=4.0).text("Line width"))
            .changed()
        {
            style(LabelStyleProperty::LeaderWidth(width));
        }
    }

    let mut offset = current.offset;
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label("Offset");
        changed |= ui
            .add(
                egui::DragValue::new(&mut offset[0])
                    .speed(1.0)
                    .range(-80.0..=80.0)
                    .prefix("X "),
            )
            .changed();
        changed |= ui
            .add(
                egui::DragValue::new(&mut offset[1])
                    .speed(1.0)
                    .range(-80.0..=80.0)
                    .prefix("Y "),
            )
            .changed();
    });
    if changed {
        style(LabelStyleProperty::Offset(offset));
    }
    if ui.button("Reset style").clicked() {
        style(LabelStyleProperty::Reset);
    }
}

fn label_color_picker(ui: &mut egui::Ui, title: &str, rgb: [f32; 3]) -> Option<[f32; 3]> {
    let mut color = label_color(rgb);
    let changed = egui::CollapsingHeader::new(title)
        .show(ui, |ui| {
            egui::widgets::color_picker::color_picker_color32(
                ui,
                &mut color,
                egui::widgets::color_picker::Alpha::Opaque,
            )
        })
        .body_returned
        .unwrap_or(false);
    changed.then(|| {
        let linear = egui::Rgba::from(color);
        [linear.r(), linear.g(), linear.b()]
    })
}

fn label_color(rgb: [f32; 3]) -> egui::Color32 {
    egui::Color32::from(egui::Rgba::from_rgb(rgb[0], rgb[1], rgb[2]))
}

fn color_menu(ui: &mut egui::Ui, mut action: impl FnMut(Palette)) {
    for (name, palette) in [
        ("By element", Palette::Element),
        ("By chain", Palette::Chain),
    ]
    .into_iter()
    .chain(
        [
            "red", "orange", "yellow", "green", "cyan", "blue", "magenta", "white", "gray",
        ]
        .into_iter()
        .filter_map(|name| crate::named_color(name).map(|rgb| (name, Palette::Solid(rgb)))),
    ) {
        if ui.button(name).clicked() {
            action(palette);
            ui.close();
        }
    }
}

#[derive(Clone, Copy)]
struct SceneDrag(NodeId);

fn find_object_view<'a>(
    loaded: &'a mut Option<LoadedFile>,
    molecule: &'a mut Option<Molecule>,
    style: &'a mut Style,
    backbone: &'a mut Option<Result<Backbone, String>>,
    others: &'a mut [crate::desktop_scene::ObjectWorkspace],
    id: NodeId,
) -> Option<ObjectView<'a>> {
    if let Some(file) = loaded.as_ref().filter(|file| file.node == id) {
        return Some(ObjectView {
            file,
            molecule: molecule.as_mut()?,
            style,
            backbone,
        });
    }
    let entry = others.iter_mut().find(|entry| entry.file.node == id)?;
    Some(ObjectView {
        file: &entry.file,
        molecule: &mut entry.molecule,
        style: &mut entry.style,
        backbone: &mut entry.backbone,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use axmol_io::{ImportFormat, import_text};

    const ATOM_CATEGORIES: &str = concat!(
        "HETATM    1  C1  LIG A   1       0.000   0.000   0.000  1.00  0.00           C\n",
        "HETATM    2  H1  LIG A   1       1.000   0.000   0.000  1.00  0.00           H\n",
        "HETATM    3  O   HOH A   2       4.000   0.000   0.000  1.00  0.00           O\n",
        "HETATM    4  H1  HOH A   2       5.000   0.000   0.000  1.00  0.00           H\n",
        "END\n",
    );

    #[test]
    fn label_style_commands_round_trip_and_reject_invalid_values() {
        for input in [
            "font mono",
            "size 17.625",
            "color 0.25 0.5 0.75",
            "line show",
            "line-color yellow",
            "line-width 1.75",
            "offset 12.25 -14.5",
            "reset",
        ] {
            let input = format!("label 1 style {input}");
            let parsed = SceneCommand::parse(&input).unwrap();
            let written = parsed.console_text();
            let replayed = SceneCommand::parse(written.strip_prefix("scene ").unwrap()).unwrap();
            let (SceneCommand::LabelStyle(1, expected), SceneCommand::LabelStyle(1, actual)) =
                (parsed, replayed)
            else {
                panic!("expected label style commands");
            };
            assert_eq!(actual, expected);
        }
        for input in [
            "font serif",
            "size NaN",
            "size 33",
            "color chain",
            "color 0.25 1.5 0.75",
            "color red green",
            "line-width 0.25",
            "offset 5 81",
            "offset 5 2 extra",
            "reset now",
        ] {
            assert!(
                SceneCommand::parse(&format!("label 1 style {input}")).is_err(),
                "{input}"
            );
        }
    }

    #[test]
    fn atom_visibility_commands_apply_to_groups_and_undo_each_category() {
        let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        app.load_text(ATOM_CATEGORIES, ImportFormat::Pdb, "atoms.pdb");
        app.append_result(
            import_text(ImportFormat::Pdb, ATOM_CATEGORIES).unwrap(),
            "atoms-copy.pdb".into(),
        )
        .unwrap();
        app.run_command("scene group Both");
        app.run_command("scene move 1 3");
        app.run_command("scene move 2 3");

        assert_eq!(
            SceneCommand::parse("atoms 3 hide hydrogens")
                .unwrap()
                .console_text(),
            "scene atoms 3 hide hydrogens"
        );
        app.run_command("scene atoms 3 hide hydrogens");
        assert!(
            app.log
                .iter()
                .any(|line| line == "> scene atoms 3 hide hydrogens")
        );
        for (file, view) in app.displayed_objects() {
            if file.node == 1 || file.node == 2 {
                assert_eq!(view.molecule.visible, [true, false, true, false]);
            }
        }
        app.run_command("scene undo");
        for (file, view) in app.displayed_objects() {
            if file.node == 1 || file.node == 2 {
                assert!(view.molecule.visible.iter().all(|&visible| visible));
            }
        }

        app.run_command("scene atoms 3 hide water");
        for (file, view) in app.displayed_objects() {
            if file.node == 1 || file.node == 2 {
                assert_eq!(view.molecule.visible, [true, true, false, false]);
            }
        }
        app.run_command("scene undo");
        for (file, view) in app.displayed_objects() {
            if file.node == 1 || file.node == 2 {
                assert!(view.molecule.visible.iter().all(|&visible| visible));
            }
        }
    }

    #[test]
    fn docked_tree_keeps_a_viewport_at_small_and_normal_widths() {
        let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        app.run_command("scene group Demo");
        app.run_command("scene rename 2 Demo");
        let context = egui::Context::default();
        let mut viewport = egui::Rect::NOTHING;
        let mut draw = |app: &mut AxmolApp, width| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 480.0),
                )),
                ..Default::default()
            };
            let mut output = context.run_ui(input, |ui| {
                app.draw_sidebar(ui);
                app.draw_object_panel(ui);
                egui::CentralPanel::default().show(ui, |ui| viewport = ui.max_rect());
            });
            output.textures_delta.clear();
            let has_objects = output.shapes.into_iter().any(|shape| {
                matches!(shape.shape, egui::Shape::Text(text) if text.galley.text() == "Objects")
            });
            (viewport, has_objects)
        };
        let (small, has_objects) = draw(&mut app, 720.0);
        assert!(!has_objects);
        assert!(small.width() > 360.0);
        let (regular, has_objects) = draw(&mut app, 1200.0);
        assert!(has_objects);
        assert!(regular.width() > 550.0);
        assert!(1200.0 - regular.right() > 180.0);
        app.run_command("scene panel width 360");
        draw(&mut app, 1200.0);
        let (resized, _) = draw(&mut app, 1200.0);
        let (next_frame, _) = draw(&mut app, 1200.0);
        assert!((resized.right() - 832.0).abs() <= 2.0, "{resized:?}");
        assert_eq!(resized, next_frame);
    }

    fn label_bounds(shapes: &[egui::epaint::ClippedShape], name: &str) -> Option<egui::Rect> {
        shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == name => {
                let bounds = text.visual_bounding_rect();
                assert!(shape.clip_rect.contains_rect(bounds), "clipped {name}");
                Some(bounds)
            }
            _ => None,
        })
    }

    #[test]
    fn label_menu_keeps_style_controls_open_during_edits() {
        let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        let context = egui::Context::default();
        let draw = |app: &mut AxmolApp, events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200.0, 720.0),
                )),
                events,
                ..Default::default()
            };
            let mut output = context.run_ui(input, |ui| app.draw_object_panel(ui));
            output.textures_delta.clear();
            output.shapes
        };
        draw(&mut app, Vec::new());
        let mut shapes = draw(&mut app, Vec::new());
        for label in ["L", "Monospace", "Connector line", "Text color"] {
            let previous_shapes = shapes.len();
            let pos = label_bounds(&shapes, label).unwrap().center();
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            draw(&mut app, vec![egui::Event::PointerMoved(pos), button(true)]);
            draw(&mut app, vec![button(false)]);
            shapes = draw(&mut app, Vec::new());
            if label == "Text color" {
                assert!(shapes.len() > previous_shapes, "color picker did not open");
            }
        }
        assert!(label_bounds(&shapes, "Line width").is_some());
        let style = app.object_tree.node(1).unwrap().label_style;
        assert_eq!(style.font, LabelFont::Monospace);
        assert!(style.leader);
        assert!(
            app.log
                .iter()
                .any(|line| line == "> scene label 1 style font mono")
        );
    }

    #[test]
    fn label_menu_dispatches_residue_and_chain_actions() {
        let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        let context = egui::Context::default();
        draw_tree(&context, &mut app, Vec::new());
        let shapes = draw_tree(&context, &mut app, Vec::new());
        let shapes = click_tree(
            &context,
            &mut app,
            label_bounds(&shapes, "L").unwrap().center(),
        );
        click_tree(
            &context,
            &mut app,
            label_bounds(&shapes, "Residues").unwrap().center(),
        );
        assert_eq!(
            app.object_tree.node(1).unwrap().label_content,
            Some(LabelContent::Residues)
        );
        assert!(
            app.log
                .iter()
                .any(|line| line == "> scene label 1 by residues")
        );

        app.run_command("select sele, name CA");
        let shapes = draw_tree(&context, &mut app, Vec::new());
        let shapes = click_tree(
            &context,
            &mut app,
            label_bounds(&shapes, "L").unwrap().center(),
        );
        click_tree(
            &context,
            &mut app,
            label_bounds(&shapes, "Chains").unwrap().center(),
        );
        assert_eq!(app.sele.labels, Some(LabelContent::Chains));
        assert!(app.log.iter().any(|line| line == "> sele label by chains"));
    }

    #[test]
    fn compact_row_actions_fit_and_dispatch_at_the_minimum_width() {
        let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        app.run_command("scene rename 1 RootObject");
        app.run_command("scene panel width 184");
        let context = egui::Context::default();
        let draw = |app: &mut AxmolApp, events| draw_tree(&context, app, events);
        let locate = label_bounds;
        let click = |app: &mut AxmolApp, pos| click_tree(&context, app, pos);
        draw(&mut app, Vec::new());
        let mut shapes = draw(&mut app, Vec::new());
        let title = locate(&shapes, "Objects").unwrap();
        let object = locate(&shapes, "RootObject").unwrap();
        assert!((object.left() - title.left()).abs() <= 8.0);
        let actions = ["A", "S", "H", "L", "C"].map(|letter| locate(&shapes, letter).unwrap());
        assert!(
            actions
                .windows(2)
                .all(|pair| pair[0].right() < pair[1].left())
        );
        for (letter, item) in [
            ("H", "Hide object"),
            ("S", "Show object"),
            ("L", "Show names"),
        ] {
            shapes = click(&mut app, locate(&shapes, letter).unwrap().center());
            shapes = click(&mut app, locate(&shapes, item).unwrap().center());
            let node = app.object_tree.node(1).unwrap();
            assert_eq!(node.visible, letter != "H");
            assert_eq!(node.label, letter == "L");
        }
        app.run_command("scene undo");
        assert!(!app.object_tree.node(1).unwrap().label);
        app.run_command("scene group Folder");
        app.run_command("scene move 1 2");
        let shapes = draw(&mut app, Vec::new());
        let parent = locate(&shapes, "Folder").unwrap();
        let child = locate(&shapes, "RootObject").unwrap();
        assert!(child.left() > parent.left());

        app.run_command("select sele, name CA");
        let label = format!("(sele) {}", app.selection_count());
        let shapes = draw(&mut app, Vec::new());
        let selection = locate(&shapes, label.as_str()).unwrap();
        let title = locate(&shapes, "Objects").unwrap();
        assert!((selection.left() - title.left()).abs() <= 8.0);
        let actions = ["A", "S", "H", "L", "C"].map(|letter| locate(&shapes, letter).unwrap());
        assert!(
            actions
                .windows(2)
                .all(|pair| pair[0].right() < pair[1].left())
        );
        let shapes = click(&mut app, selection.center());
        assert!(!app.sele.highlight);
        assert!(app.selection_count() > 0);
        let shapes = click(&mut app, locate(&shapes, "A").unwrap().center());
        click(
            &mut app,
            locate(&shapes, "Clear selection").unwrap().center(),
        );
        assert_eq!(app.selection_count(), 0);
    }

    #[test]
    fn object_menu_dispatches_camera_and_atom_visibility_commands() {
        let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        app.load_text(ATOM_CATEGORIES, ImportFormat::Pdb, "atoms.pdb");
        app.run_command("scene panel width 184");
        let context = egui::Context::default();
        draw_tree(&context, &mut app, Vec::new());
        let mut shapes = draw_tree(&context, &mut app, Vec::new());
        for (label, command) in [
            ("Zoom to", "zoom #1"),
            ("Orient", "orient #1"),
            ("Center on", "center #1"),
            ("Hide hydrogens", "scene atoms 1 hide hydrogens"),
            ("Hide water atoms", "scene atoms 1 hide water"),
        ] {
            let action = label_bounds(&shapes, "A").unwrap().center();
            shapes = click_tree(&context, &mut app, action);
            let item = label_bounds(&shapes, label).unwrap().center();
            shapes = click_tree(&context, &mut app, item);
            assert_eq!(app.log.last().unwrap(), &format!("> {command}"));
        }
        assert_eq!(
            app.mol.as_ref().unwrap().visible,
            [true, false, false, false]
        );
        app.run_command("scene undo");
        assert_eq!(
            app.mol.as_ref().unwrap().visible,
            [true, false, true, false]
        );
    }

    fn draw_tree(
        context: &egui::Context,
        app: &mut AxmolApp,
        events: Vec<egui::Event>,
    ) -> Vec<egui::epaint::ClippedShape> {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 480.0),
            )),
            events,
            ..Default::default()
        };
        let mut output = context.run_ui(input, |ui| app.draw_object_panel(ui));
        output.textures_delta.clear();
        output.shapes
    }

    fn click_tree(
        context: &egui::Context,
        app: &mut AxmolApp,
        pos: egui::Pos2,
    ) -> Vec<egui::epaint::ClippedShape> {
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        draw_tree(
            context,
            app,
            vec![egui::Event::PointerMoved(pos), button(true)],
        );
        draw_tree(context, app, vec![button(false)]);
        draw_tree(context, app, Vec::new())
    }

    #[test]
    fn dragging_an_object_onto_a_group_moves_it_through_the_scene_command() {
        let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        app.run_command("scene rename 1 DragObject");
        app.run_command("scene group DropGroup");
        let context = egui::Context::default();
        let draw = |app: &mut AxmolApp, events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200.0, 480.0),
                )),
                events,
                ..Default::default()
            };
            let mut output = context.run_ui(input, |ui| app.draw_object_panel(ui));
            output.textures_delta.clear();
            output.shapes
        };
        draw(&mut app, Vec::new());
        let shapes = draw(&mut app, Vec::new());
        let center = |name| {
            shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.text() == name => {
                        Some(text.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap()
        };
        let start = center("DragObject");
        let finish = center("DropGroup");
        let pointer = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        draw(&mut app, vec![egui::Event::PointerMoved(start)]);
        draw(&mut app, vec![pointer(start, true)]);
        draw(&mut app, vec![egui::Event::PointerMoved(finish)]);
        draw(&mut app, vec![pointer(finish, false)]);
        assert_eq!(app.object_tree.node(1).unwrap().parent, Some(2));
        app.run_command("scene undo");
        assert_eq!(app.object_tree.node(1).unwrap().parent, None);
    }
}
