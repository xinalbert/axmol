//! Docked scene controls and the shared desktop scene commands.

mod colors;
mod display;
pub(crate) mod properties;
mod status;

pub(crate) use display::DisplayCommand;

use std::{collections::HashSet, mem};

use crate::{
    AxmolApp, Color, Command, LoadedFile, Molecule, Representation, Selection, Style,
    command::SceneTarget,
    edit_history::{EditHistory, HistoryAction, PatchSize},
    labels::{LabelAction, LabelCommand, LabelContent},
    object_panel::display::DisplayAction,
    object_tree::{LabelFont, LabelStyle, LabelStyleProperty, Node, NodeId, ObjectTree, Palette},
    representation::Backbone,
    saved_selection::{
        AtomLabel, AtomLabelContent, LabelPatch, SavedSelectionPatch, SelectionState,
        SelectionSurfacePatch,
    },
    selection_ui::PickMode,
    view_edit::{default_surface_mask, scoped_representation_mask},
};

const HELP: &[&str] = &[
    "scene delete ID: delete one object and its source records",
    "scene list / scene panel show|hide|width POINTS / scene expand ID / scene collapse ID",
    "Expand or collapse a group or an object's representation list by node ID",
    "scene group NAME / scene rename ID NAME / scene ungroup ID",
    "scene move ID GROUP|root / scene before ID SIBLING / scene focus ID",
    "scene show ID / scene hide ID / scene fit",
    "show sticks, #ID / hide hydrogens, #ID   edit an object's or group's display (help show)",
    "color cyan, #ID   color an object or group (help color)",
    "label residues [, TARGET]   label objects or the current selection (help label)",
    "scene undo | scene redo   undo or redo a scene edit",
];
const ACTION_WIDTH: f32 = 15.0;
const ROW_HEIGHT: f32 = 17.0;

const fn representation_label(kind: Representation) -> &'static str {
    match kind {
        Representation::Sticks => "Sticks",
        Representation::Spheres => "Spheres",
        Representation::Lines => "Lines",
        Representation::Cartoon => "Cartoon",
        Representation::Ribbon => "Ribbon",
        Representation::Surface => "Surface",
        Representation::Putty => "Putty",
        Representation::WaterDots => "Water dots",
    }
}

const LABEL_HELP: &[&str] = &[
    "scene label ID show|hide   display object names",
    "scene label ID by FIELD   label the object or group using FIELD",
    "scene label ID clear   clear object names and molecular labels",
    "sele label by FIELD   label the current selection",
    "Fields: residues, chains, atom-name, element, residue-name, residue-code, residue-id, chain-id",
    "        b-factor, occupancy, vdw-radius, atom-id, atom-index",
    "Residues and chains use one label per group. Atom index is one-based in the current record.",
    "scene label ID style font sans|mono | size POINTS | color COLOR",
    "scene label ID style background none|COLOR (help label style)",
    "scene label ID style line show|hide | line-color COLOR | line-width POINTS",
    "scene label ID style offset X Y | reset",
    "Size 6–32 pt, line width 0.5–4 pt, offsets -80 to 80 pt. Positive offsets move right and down.",
    "Use a named color, HEX, rgb(R,G,B) in 0..255, or linear RGB in 0..1. Group edits apply to all current descendants.",
    "Example: scene label 1 style line show",
    "Example: scene label 1 style offset 20 -12",
    "Example: scene label 1 by residues",
];

const ATOM_VISIBILITY_HELP: &[&str] = &[
    "show|hide hydrogens|water [, TARGET]",
    "Targets: active (default), all, sele, a named selection, #ID, or an object or group name.",
    "Hydrogens matches atoms with atomic number 1. Water matches every atom in a recognized water residue.",
    "Water dots follow water atom visibility. Use show|hide water_dots, #ID to change the representation.",
    "hide hydrogens, #1",
    "show water, #2",
];

#[derive(Clone, Copy)]
pub(crate) enum SceneCommand<'a> {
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
    Color(SceneTarget<'a>, Palette),
    StickColor(SceneTarget<'a>, StickColor),
    Representation(NodeId, Representation, bool),
    AtomVisibility(NodeId, AtomCategory, bool),
    Fit,
    Undo,
    Redo,
}

#[derive(Clone, Copy)]
pub(crate) enum StickColor {
    Inherit,
    Element(Option<[f32; 3]>),
    Chain,
    Solid([f32; 3]),
}

impl From<Palette> for StickColor {
    fn from(palette: Palette) -> Self {
        match palette {
            Palette::Element => Self::Element(None),
            Palette::Chain => Self::Chain,
            Palette::Solid(rgb) => Self::Solid(rgb),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AtomCategory {
    Hydrogens,
    Water,
}

impl AtomCategory {
    const ALL: [(Self, &'static str); 2] = [(Self::Hydrogens, "Hydrogens"), (Self::Water, "Water")];

    fn parse(name: &str) -> Option<Self> {
        match name {
            "hydrogen" | "hydrogens" => Some(Self::Hydrogens),
            "water" | "waters" => Some(Self::Water),
            _ => None,
        }
    }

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
    pub(crate) fn console_text(self) -> String {
        use crate::command::{palette_text, show_hide};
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
                format!("label {id} style {}", property.console_text())
            }
            Self::Color(target, palette) => {
                return format!("color {}, {}", palette_text(palette), target.console_text());
            }
            Self::StickColor(target, palette) => {
                let color = match palette {
                    StickColor::Element(None) => "by element".into(),
                    StickColor::Element(Some(rgb)) => {
                        format!("by element {}", crate::command::rgb_text(rgb))
                    }
                    StickColor::Chain => "by chain".into(),
                    StickColor::Solid(rgb) => palette_text(Palette::Solid(rgb)),
                    StickColor::Inherit => "auto".into(),
                };
                return format!("color_sticks {color}, {}", target.console_text());
            }
            Self::Representation(id, kind, show) => {
                return DisplayCommand::representation(SceneTarget::Node(id), kind, show)
                    .console_text();
            }
            Self::AtomVisibility(id, category, show) => {
                return DisplayCommand::new(
                    SceneTarget::Node(id),
                    DisplayAction::Atoms(category, show),
                )
                .console_text();
            }
            Self::Fit => "fit".into(),
            Self::Undo => "undo".into(),
            Self::Redo => "redo".into(),
        };
        format!("scene {action}")
    }

    pub fn parse(arguments: &'a str) -> Result<Self, String> {
        let (verb, rest) = split_word(arguments);
        match verb {
            "" | "list" if rest.is_empty() => return Ok(Self::List),
            "group" => return Ok(Self::Group(unquote(rest))),
            "undo" if rest.is_empty() => return Ok(Self::Undo),
            "redo" if rest.is_empty() => return Ok(Self::Redo),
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
            "color" => Self::Color(SceneTarget::Node(id), parse_palette(Color::parse(rest)?)?),
            "repr" => {
                let (flag, name) = split_word(rest);
                let kind = Representation::ALL
                    .into_iter()
                    .find(|kind| kind.name() == name)
                    .ok_or("unknown scene representation; use help show")?;
                Self::Representation(id, kind, display_flag(flag)?)
            }
            "atoms" => {
                let (flag, rest) = split_word(rest);
                let (name, trailing) = split_word(rest);
                if !trailing.is_empty() {
                    return Err("usage: scene atoms ID show|hide hydrogens|water".into());
                }
                let category = AtomCategory::parse(name)
                    .ok_or("usage: scene atoms ID show|hide hydrogens|water")?;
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

impl LabelStyleProperty {
    pub(crate) fn console_text(self) -> String {
        use crate::command::{rgb_text, show_hide};

        match self {
            Self::Reset => "reset".into(),
            Self::Font(font) => format!("font {}", font.name()),
            Self::Size(size) => format!("size {size}"),
            Self::Color(rgb) => format!("color {}", rgb_text(rgb)),
            Self::Background(None) => "background none".into(),
            Self::Background(Some(rgb)) => format!("background {}", rgb_text(rgb)),
            Self::Leader(show) => format!("line {}", show_hide(show)),
            Self::LeaderColor(rgb) => format!("line-color {}", rgb_text(rgb)),
            Self::LeaderWidth(width) => format!("line-width {width}"),
            Self::Offset([x, y]) => format!("offset {x} {y}"),
        }
    }
}

pub(crate) fn parse_label_style_property(arguments: &str) -> Result<LabelStyleProperty, String> {
    let (property, value) = split_word(arguments);
    let usage = || "invalid label style option or value; use help label style".to_owned();
    let parse_number = |value: &str| {
        value
            .parse::<f32>()
            .ok()
            .filter(|number| number.is_finite())
            .ok_or_else(usage)
    };
    let parse_color = crate::color_input::parse;
    match property {
        "reset" if value.is_empty() => Ok(LabelStyleProperty::Reset),
        "font" if split_word(value).1.is_empty() => LabelFont::parse(value)
            .map(LabelStyleProperty::Font)
            .ok_or_else(usage),
        "size" if split_word(value).1.is_empty() => {
            let size = parse_number(value)?;
            LabelStyle::SIZE_RANGE
                .contains(&size)
                .then_some(LabelStyleProperty::Size(size))
                .ok_or_else(usage)
        }
        "color" if !value.is_empty() => parse_color(value).map(LabelStyleProperty::Color),
        "background" if value.eq_ignore_ascii_case("none") => {
            Ok(LabelStyleProperty::Background(None))
        }
        "background" => parse_color(value).map(|rgb| LabelStyleProperty::Background(Some(rgb))),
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

pub(crate) fn parse_palette(color: Color<'_>) -> Result<Palette, String> {
    Ok(match color {
        Color::Element => Palette::Element,
        Color::Chain => Palette::Chain,
        Color::Grey => Palette::Solid([0.75; 3]),
        Color::Solid { rgb, .. } => Palette::Solid(rgb),
        Color::Scalar(..) => {
            return Err("use a named color, RGB, element or chain for this target".into());
        }
    })
}

pub(crate) struct ObjectPanel {
    pub open: bool,
    width: Option<u16>,
    collapsed: HashSet<NodeId>,
    name_edit: Option<NameEdit>,
    label_style_target: Option<NodeId>,
    color_edit: Option<colors::ColorEdit>,
    property_edit: Option<properties::Draft>,
}

impl Default for ObjectPanel {
    fn default() -> Self {
        Self {
            open: true,
            width: None,
            collapsed: HashSet::new(),
            name_edit: None,
            label_style_target: None,
            color_edit: None,
            property_edit: None,
        }
    }
}

struct NameEdit {
    action: NameEditAction,
    text: String,
    focus: bool,
}

enum NameEditAction {
    Group,
    Rename(NodeId),
    SaveSelection,
    CreateObject(String),
}

pub(crate) type SceneHistory = EditHistory<ScenePatch>;

#[derive(Default)]
pub(crate) struct ScenePatch {
    tree: Option<ObjectTree>,
    objects: Vec<ObjectPatch>,
    measurement: Option<(String, Option<crate::measurement::SceneMeasurement>)>,
    selection_labels: LabelPatch,
    saved_selection: Option<SavedSelectionPatch>,
    selection_surfaces: Vec<SelectionSurfacePatch>,
    object_labels: Vec<(NodeId, bool)>,
    label_styles: Vec<(NodeId, LabelStyle)>,
    setting: Option<crate::settings::SettingPatch>,
    smoothing: Vec<crate::trajectory_smooth::SmoothPatch>,
    deletion: Option<Box<crate::deletion::DeletePatch>>,
}

impl ScenePatch {
    pub(crate) fn deletion(patch: crate::deletion::DeletePatch) -> Self {
        Self {
            deletion: Some(Box::new(patch)),
            ..Self::default()
        }
    }

    pub(crate) fn smoothing(smoothing: Vec<crate::trajectory_smooth::SmoothPatch>) -> Self {
        Self {
            smoothing,
            ..Self::default()
        }
    }

    pub(crate) fn has_setting_or_objects(&self) -> bool {
        self.setting.is_some() || !self.objects.is_empty()
    }

    pub(crate) fn setting(setting: crate::settings::SettingPatch) -> Self {
        Self {
            setting: Some(setting),
            ..Self::default()
        }
    }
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
    PropertyColors {
        id: NodeId,
        record: usize,
        previous: std::collections::BTreeMap<usize, crate::scene::PropertyColors>,
        potential: Vec<crate::scene::SurfaceField>,
    },
    Lighting {
        id: NodeId,
        record: usize,
        field: usize,
        values: Vec<(usize, Option<f32>)>,
    },
    StickColors {
        id: NodeId,
        record: usize,
        values: Vec<(usize, Option<[f32; 3]>)>,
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
    CartoonMode {
        id: NodeId,
        record: usize,
        mask: Option<Vec<bool>>,
    },
}

impl ObjectPatch {
    fn target(&self) -> (NodeId, usize, bool) {
        match self {
            Self::Color {
                id, record, scoped, ..
            }
            | Self::Representation {
                id, record, scoped, ..
            } => (*id, *record, *scoped),
            Self::AtomVisibility { id, record, .. }
            | Self::CartoonMode { id, record, .. }
            | Self::PropertyColors { id, record, .. }
            | Self::Lighting { id, record, .. }
            | Self::StickColors { id, record, .. } => (*id, *record, true),
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "keep each patch variant and its inverse together"
    )]
    fn exchange(
        &mut self,
        node: &mut Node,
        view: Option<ObjectView<'_>>,
        document: &crate::Document,
        gpu: bool,
    ) {
        let view = view.and_then(|view| view.file.active.map(|(record, _)| (view, record)));
        match self {
            Self::StickColors { record, values, .. } => {
                if let Some((view, active)) = view
                    && *record == active
                {
                    for (slot, color) in values {
                        *color = exchange_stick_color(view.molecule, *slot, *color);
                    }
                }
            }
            Self::Lighting {
                record,
                field,
                values,
                ..
            } => {
                if let Some((view, active)) = view
                    && *record == active
                {
                    for (slot, value) in values {
                        *value = exchange_atom_light(view.molecule, *slot, *field, *value);
                    }
                }
            }
            Self::PropertyColors {
                record,
                previous,
                potential,
                ..
            } => {
                if let Some((view, active)) = view
                    && *record == active
                {
                    mem::swap(&mut view.molecule.property_colors, previous);
                    mem::swap(&mut view.molecule.surface_fields, potential);
                }
            }
            Self::Color {
                record,
                palette,
                colors,
                explicit,
                ..
            } => {
                mem::swap(&mut node.palette, palette);
                if let Some((view, active)) = view {
                    if *record == active {
                        mem::swap(&mut view.molecule.color, colors);
                        mem::swap(&mut view.molecule.explicit_color, explicit);
                    } else {
                        colors.clone_from(&view.molecule.color);
                        explicit.clone_from(&view.molecule.explicit_color);
                        if let Some(palette) = node.palette {
                            palette.apply(view.molecule);
                        } else {
                            view.molecule.color_cpk();
                            view.molecule.explicit_color.fill(false);
                        }
                        *record = active;
                    }
                }
            }
            Self::Representation {
                record,
                kind,
                previous,
                enabled,
                mask,
                ..
            } => {
                *previous = if let Some(show) = *previous {
                    node.representations.insert(*kind, show)
                } else {
                    node.representations.remove(kind)
                };
                if let Some((mut view, active)) = view {
                    let (next_show, next_mask) = if *record == active {
                        (*enabled, mask.take())
                    } else if let Some(&show) = node.representations.get(kind) {
                        let mask = if *kind == Representation::Surface && show {
                            default_surface_mask(view.molecule)
                        } else {
                            None
                        };
                        (show, mask)
                    } else {
                        view.default_representation(*kind, document, gpu)
                    };
                    *enabled = view.style.representation(*kind);
                    *mask = mem::replace(
                        &mut view.molecule.representation_masks[*kind as usize],
                        next_mask,
                    );
                    *record = active;
                    view.style.set_representation(*kind, next_show);
                    if gpu
                        && kind.is_backbone()
                        && view.molecule.has_representation(view.style, *kind)
                    {
                        view.prepare_backbone(document);
                    }
                }
            }
            Self::AtomVisibility { visible, .. } => {
                if let Some((view, _)) = view {
                    mem::swap(&mut view.molecule.visible, visible);
                }
            }
            Self::CartoonMode { mask, .. } => {
                if let Some((view, _)) = view {
                    mem::swap(&mut view.molecule.cartoon_dash, mask);
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum SelectionStyle {
    Color(Palette),
    Representation(Representation, bool),
    ShowAs(Representation),
    Atoms(AtomCategory, bool),
    HideAll,
    Labels(bool),
}

fn atom_visibility_patch(
    molecule: &mut Molecule,
    id: NodeId,
    record: usize,
    scope: &[bool],
    show: bool,
) -> Option<ObjectPatch> {
    if !scope
        .iter()
        .zip(&molecule.visible)
        .any(|(&included, &visible)| included && visible != show)
    {
        return None;
    }
    let visible = molecule.visible.clone();
    for (&included, slot) in scope.iter().zip(&mut molecule.visible) {
        if included {
            *slot = show;
        }
    }
    Some(ObjectPatch::AtomVisibility {
        id,
        record,
        visible,
    })
}

fn residue_scope(molecule: &Molecule, scope: &[bool]) -> Vec<bool> {
    let mut expanded = scope.to_vec();
    crate::selection::expand_residues(molecule, &mut expanded);
    expanded
}

fn exchange_atom_light(
    molecule: &mut Molecule,
    slot: usize,
    field: usize,
    value: Option<f32>,
) -> Option<f32> {
    let lighting = molecule.lighting.entry(slot).or_default();
    let previous = mem::replace(&mut lighting[field], value);
    if lighting.iter().all(Option::is_none) {
        molecule.lighting.remove(&slot);
    }
    previous
}

fn exchange_stick_color(
    molecule: &mut Molecule,
    slot: usize,
    color: Option<[f32; 3]>,
) -> Option<[f32; 3]> {
    match color {
        Some(color) => molecule.stick_colors.insert(slot, color),
        None => molecule.stick_colors.remove(&slot),
    }
}

fn selection_color(
    node: &Node,
    molecule: &mut Molecule,
    record: usize,
    palette: Palette,
    scope: &[bool],
) -> ObjectPatch {
    let previous = ObjectPatch::Color {
        id: node.id,
        record,
        scoped: true,
        palette: node.palette,
        colors: molecule.color.clone(),
        explicit: molecule.explicit_color.clone(),
    };
    let colors = (palette == Palette::Chain).then(|| molecule.chain_colors());
    for (slot, &included) in scope.iter().enumerate() {
        if included {
            molecule.color[slot] = match palette {
                Palette::Solid(rgb) => rgb,
                Palette::Element | Palette::Chain => colors.as_ref().map_or_else(
                    || crate::elements::cpk_color(&molecule.atoms[slot].symbol),
                    |colors| colors[slot],
                ),
            };
            molecule.explicit_color[slot] = true;
        }
    }
    previous
}

fn paint_selection(
    patches: &mut Vec<ObjectPatch>,
    node: &Node,
    view: ObjectView<'_>,
    record: usize,
    palette: Palette,
    scope: &[bool],
) {
    if !scope.contains(&true) {
        return;
    }
    let mol = &mut *view.molecule;
    patches.push(selection_color(node, mol, record, palette, scope));
    let residue_palette = match palette {
        Palette::Solid(rgb) => vec![rgb; mol.atoms.len()],
        Palette::Chain => mol.chain_colors(),
        Palette::Element => mol
            .atoms
            .iter()
            .map(|atom| crate::elements::cpk_color(&atom.symbol))
            .collect(),
    };
    replace_atom_paint(
        patches,
        view,
        node.id,
        record,
        scope,
        Some(&residue_palette),
    );
}

fn replace_atom_paint(
    patches: &mut Vec<ObjectPatch>,
    view: ObjectView<'_>,
    id: NodeId,
    record: usize,
    scope: &[bool],
    residue_palette: Option<&[[f32; 3]]>,
) {
    use crate::scene::PropertyColors;

    let molecule = view.molecule;
    let residues = residue_palette.map(|_| residue_scope(molecule, scope));
    let mut palette_priority = PropertyColors::default();
    for kind in Representation::ALL {
        if view.style.representation_color(kind).is_some() {
            palette_priority.prefer_palette(kind);
        }
    }
    patches.push(ObjectPatch::PropertyColors {
        id,
        record,
        previous: molecule.property_colors.clone(),
        potential: molecule.surface_fields.clone(),
    });
    let mut sticks = Vec::new();
    for (slot, &selected) in scope.iter().enumerate() {
        if selected {
            molecule.property_colors.remove(&slot);
            if !palette_priority.is_empty() {
                molecule.property_colors.insert(slot, palette_priority);
            }
            if let Some(value) = molecule.stick_colors.remove(&slot) {
                sticks.push((slot, Some(value)));
            }
        } else if let (Some(residues), Some(colors)) = (&residues, residue_palette)
            && residues[slot]
        {
            let row = molecule.property_colors.entry(slot).or_default();
            row.clear_priority(Representation::Cartoon);
            row.backbone = Some(colors[slot]);
        }
    }
    remove_surface_field_targets(
        molecule,
        scope
            .iter()
            .enumerate()
            .filter_map(|(slot, &selected)| selected.then_some(slot)),
    );
    if !sticks.is_empty() {
        patches.push(ObjectPatch::StickColors {
            id,
            record,
            values: sticks,
        });
    }
}

fn remove_surface_field_targets(molecule: &mut Molecule, slots: impl IntoIterator<Item = usize>) {
    for slot in slots {
        for field in &mut molecule.surface_fields {
            field.mask[slot] = false;
        }
    }
    molecule
        .surface_fields
        .retain(|field| field.mask.contains(&true));
}

fn selection_representation(
    node: &Node,
    view: &mut ObjectView<'_>,
    record: usize,
    kind: Representation,
    show: bool,
    scope: &[bool],
) -> Option<ObjectPatch> {
    let enabled = view.style.representation(kind);
    let mask = &mut view.molecule.representation_masks[kind as usize];
    if !scope.iter().enumerate().any(|(slot, &included)| {
        included && mask.as_ref().map_or(enabled, |slots| slots[slot]) != show
    }) {
        return None;
    }
    let next = scoped_representation_mask(mask.as_deref(), enabled, scope, show);
    Some(ObjectPatch::Representation {
        id: node.id,
        record,
        scoped: true,
        kind,
        previous: node.representations.get(&kind).copied(),
        enabled,
        mask: mask.replace(next),
    })
}

impl PatchSize for ScenePatch {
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
            + self.deletion.as_ref().map_or(0, |patch| patch.bytes())
            + self
                .smoothing
                .iter()
                .map(crate::trajectory_smooth::SmoothPatch::bytes)
                .sum::<usize>()
            + self
                .setting
                .as_ref()
                .map_or(0, crate::settings::SettingPatch::bytes)
            + mem::size_of_val(self.selection_labels.as_slice())
            + self
                .selection_labels
                .iter()
                .filter_map(|(_, label)| label.as_ref())
                .map(|label| label.content.text_bytes())
                .sum::<usize>()
            + self.saved_selection.as_ref().map_or(0, |(name, atoms)| {
                name.len()
                    + atoms
                        .as_ref()
                        .map_or(0, |atoms| mem::size_of_val(atoms.as_slice()))
            })
            + self
                .selection_surfaces
                .iter()
                .map(|(name, _)| name.len())
                .sum::<usize>()
            + mem::size_of_val(self.selection_surfaces.as_slice())
            + self.object_labels.len() * mem::size_of::<(NodeId, bool)>()
            + mem::size_of_val(self.label_styles.as_slice())
            + self
                .objects
                .iter()
                .map(|patch| match patch {
                    ObjectPatch::Color {
                        colors, explicit, ..
                    } => colors.len() * std::mem::size_of::<[f32; 3]>() + explicit.len(),
                    ObjectPatch::Representation { mask, .. }
                    | ObjectPatch::CartoonMode { mask, .. } => mask.as_ref().map_or(0, Vec::len),
                    ObjectPatch::AtomVisibility { visible, .. } => visible.len(),
                    ObjectPatch::Lighting { values, .. } => mem::size_of_val(values.as_slice()),
                    ObjectPatch::StickColors { values, .. } => mem::size_of_val(values.as_slice()),
                    ObjectPatch::PropertyColors {
                        previous,
                        potential,
                        ..
                    } => {
                        previous.len() * mem::size_of::<(usize, crate::scene::PropertyColors)>()
                            + potential
                                .iter()
                                .map(|value| value.source.bytes() + value.mask.len())
                                .sum::<usize>()
                    }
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
            *self.backbone = self
                .file
                .build_backbone(document, self.molecule, self.style);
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
    pub(crate) fn replace_object_tree(&mut self, tree: ObjectTree) {
        self.flush_control_command();
        self.viewport.invalidate_surfaces();
        self.object_tree = tree;
        self.scene_history = SceneHistory::default();
        self.scene_measurements.clear();
        self.object_panel.collapsed.clear();
        self.object_panel.name_edit = None;
        self.object_panel.label_style_target = None;
        self.sele.highlight = true;
        self.saved_selection = SelectionState::default();
    }

    pub(crate) fn scene_help(&mut self) {
        for line in HELP {
            self.say(*line);
        }
    }

    pub(crate) fn scene_label_help(&mut self) {
        for &line in LABEL_HELP {
            self.say(line);
        }
    }

    pub(crate) fn scene_atom_visibility_help(&mut self) {
        for &line in ATOM_VISIBILITY_HELP {
            self.say(line);
        }
    }

    pub(crate) fn execute_scene(&mut self, command: SceneCommand<'_>) -> Result<(), String> {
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
                self.object_tree.node(id)?;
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
                self.execute_delete(crate::deletion::DeleteCommand::Objects(SceneTarget::Node(
                    id,
                )))?;
            }
            S::Fit => self.frame_target(crate::command::SceneTarget::All, false)?,
            S::Undo => self.apply_scene_history(HistoryAction::Undo)?,
            S::Redo => self.apply_scene_history(HistoryAction::Redo)?,
            S::Color(target, palette) => self.color_target(target, palette)?,
            S::StickColor(target, palette) => self.color_stick_target(target, palette)?,
            S::Representation(id, kind, show) => {
                self.change_scene_display(id, DisplayAction::Representation(kind, show))?;
            }
            S::AtomVisibility(id, category, show) => {
                self.change_scene_atom_visibility(id, category, show)?;
            }
            S::LabelStyle(id, property) => {
                if let Some(patch) = self.apply_label_style(id, property)? {
                    self.record_scene_patch(patch);
                }
            }
            edit => self.edit_scene_tree(edit)?,
        }
        Ok(())
    }

    fn edit_scene_tree(&mut self, command: SceneCommand<'_>) -> Result<(), String> {
        let mut next = self.object_tree.clone();
        let mut patch = ScenePatch::default();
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
                    let node = next.node_mut(target)?;
                    node.label = show;
                    if show || node.label_content.is_none() {
                        node.labels_hidden = false;
                    }
                }
            }
            SceneCommand::LabelBy(id, content) => {
                for target in next.targets(id)? {
                    let node = next.node_mut(target)?;
                    node.label_content = Some(content);
                    node.labels_hidden = false;
                }
            }
            SceneCommand::LabelClear(id) => {
                let targets = next.targets(id)?;
                for &target in &targets {
                    let node = next.node_mut(target)?;
                    node.label = false;
                    node.label_content = None;
                    node.labels_hidden = false;
                }
                patch.selection_labels = self.edit_labels_on_sources(&targets, |_| None);
            }
            _ => return Err("invalid scene tree edit".into()),
        }
        if next != self.object_tree {
            patch.tree = Some(std::mem::replace(&mut self.object_tree, next));
            if !matches!(
                command,
                SceneCommand::Label(..) | SceneCommand::LabelBy(..) | SceneCommand::LabelClear(..)
            ) {
                self.invalidate_geometry();
            }
        }
        if patch.tree.is_some() || !patch.selection_labels.is_empty() {
            self.record_scene_patch(patch);
        }
        Ok(())
    }

    pub(crate) fn color_target(
        &mut self,
        target: SceneTarget<'_>,
        palette: Palette,
    ) -> Result<(), String> {
        if matches!(target, SceneTarget::Selected) {
            return self.style_sele(SelectionStyle::Color(palette));
        }
        if matches!(target, SceneTarget::All) {
            let targets = self
                .displayed_objects()
                .map(|(file, _)| file.node)
                .collect();
            return self.color_scene_targets(targets, palette);
        }
        if let SceneTarget::Name(name) = target
            && let Some(scopes) = self.named_selection_masks(name)
        {
            if scopes.iter().all(|(_, mask)| !mask.contains(&true)) {
                return Err(format!("selection matches no atoms: {name}"));
            }
            return self.style_selection(SelectionStyle::Color(palette), &scopes);
        }
        let id = self
            .scene_target_node(target)?
            .ok_or("color requires an object, group or named selection target")?;
        self.color_scene_objects(id, palette)
    }

    fn color_stick_target(
        &mut self,
        target: SceneTarget<'_>,
        palette: StickColor,
    ) -> Result<(), String> {
        let scopes = self.atom_style_targets(target)?;
        if scopes.iter().all(|(_, mask)| !mask.contains(&true)) {
            return Err("stick color target has no atoms".into());
        }
        self.cancel_all_representation_property_colors_for(
            scopes
                .iter()
                .filter(|(_, scope)| scope.contains(&true))
                .map(|(id, _)| *id),
        );
        let mut patch = ScenePatch::default();
        for (id, scope) in scopes {
            let Some(view) = find_object_view(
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
            let molecule = view.molecule;
            let chain_colors =
                matches!(palette, StickColor::Chain).then(|| molecule.chain_colors());
            let mut values = Vec::new();
            for (slot, _) in scope
                .into_iter()
                .enumerate()
                .filter(|(_, included)| *included)
            {
                let atom = &molecule.atoms[slot];
                let color = match palette {
                    StickColor::Solid(rgb) => Some(rgb),
                    StickColor::Element(Some(rgb)) if atom.z == 6 => Some(rgb),
                    StickColor::Element(_) => Some(crate::elements::cpk_color(&atom.symbol)),
                    StickColor::Chain => chain_colors.as_ref().map(|colors| colors[slot]),
                    StickColor::Inherit => None,
                };
                if molecule.stick_colors.get(&slot).copied() != color {
                    values.push((slot, exchange_stick_color(molecule, slot, color)));
                }
            }
            if !values.is_empty() {
                patch
                    .objects
                    .push(ObjectPatch::StickColors { id, record, values });
            }
        }
        if !patch.objects.is_empty() {
            self.record_scene_patch(patch);
            self.invalidate_geometry();
        }
        Ok(())
    }

    pub(crate) fn record_scalar_color(
        &mut self,
        id: NodeId,
        record: usize,
        scoped: &[bool],
        colors: Vec<[f32; 3]>,
        explicit: Vec<bool>,
    ) {
        self.cancel_property_colors_for([id]);
        let palette = self.object_tree.node(id).ok().and_then(|node| node.palette);
        let Some(view) = find_object_view(
            &mut self.loaded,
            &mut self.mol,
            &mut self.style,
            &mut self.backbone,
            &mut self.other_objects,
            id,
        ) else {
            return;
        };
        let mut objects = vec![ObjectPatch::Color {
            id,
            record,
            scoped: true,
            palette,
            colors,
            explicit,
        }];
        replace_atom_paint(&mut objects, view, id, record, scoped, None);
        self.record_scene_patch(ScenePatch {
            objects,
            ..ScenePatch::default()
        });
        self.invalidate_geometry();
    }

    fn color_scene_objects(&mut self, id: NodeId, palette: Palette) -> Result<(), String> {
        let targets = self.object_tree.targets(id)?;
        self.color_scene_targets(targets, palette)
    }

    fn color_scene_targets(
        &mut self,
        targets: Vec<NodeId>,
        palette: Palette,
    ) -> Result<(), String> {
        if targets.is_empty() {
            return Err("this group has no molecular objects".into());
        }
        self.cancel_property_colors_for(targets.iter().copied());
        let mut patches = Vec::new();
        for id in targets {
            let node = self.object_tree.node_mut(id)?;
            let previous_palette = node.palette.replace(palette);
            let Some(view) = find_object_view(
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
            patches.push(ObjectPatch::Color {
                id,
                record,
                scoped: false,
                palette: previous_palette,
                colors: view.molecule.color.clone(),
                explicit: view.molecule.explicit_color.clone(),
            });
            let scope = vec![true; view.molecule.atoms.len()];
            palette.apply(view.molecule);
            replace_atom_paint(&mut patches, view, id, record, &scope, None);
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

    fn change_scene_atom_visibility(
        &mut self,
        id: NodeId,
        category: AtomCategory,
        show: bool,
    ) -> Result<(), String> {
        let targets = self.object_tree.targets(id)?;
        self.change_atom_visibility_on_sources(&targets, category, show)
    }

    fn change_atom_visibility_on_sources(
        &mut self,
        targets: &[NodeId],
        category: AtomCategory,
        show: bool,
    ) -> Result<(), String> {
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
            let scope = view
                .molecule
                .atoms
                .iter()
                .map(|atom| category.matches(atom))
                .collect::<Vec<_>>();
            patches.extend(atom_visibility_patch(
                view.molecule,
                object,
                record,
                &scope,
                show,
            ));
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

    pub(crate) fn edit_cartoon_mode(
        &mut self,
        dashed: bool,
        selection: Option<&str>,
    ) -> Result<(), String> {
        use crate::selection_ui::is_sele;
        let mut scopes: Vec<_> = if selection.is_some_and(is_sele) {
            self.displayed_objects()
                .map(|(file, view)| (file.node, view.molecule.selected.clone()))
                .collect()
        } else {
            self.selection_scopes(selection.unwrap_or("all"), selection.is_some())?
                .into_iter()
                .collect()
        };
        scopes.sort_unstable_by_key(|(id, _)| *id);
        let mut patch = ScenePatch::default();
        let mut matched = false;
        for (id, scope) in scopes {
            let Some(view) = find_object_view(
                &mut self.loaded,
                &mut self.mol,
                &mut self.style,
                &mut self.backbone,
                &mut self.other_objects,
                id,
            ) else {
                continue;
            };
            let Some((record, _)) = view.file.active else {
                continue;
            };
            let mut scope = residue_scope(view.molecule, &scope);
            for (atom, selected) in view.molecule.atoms.iter().zip(&mut scope) {
                *selected &= crate::selection::is_protein_residue(&atom.residue_name);
            }
            if !scope.contains(&true) {
                continue;
            }
            matched = true;
            let old = &mut view.molecule.cartoon_dash;
            if old.is_none() && !dashed {
                continue;
            }
            let next = scoped_representation_mask(old.as_deref(), false, &scope, dashed);
            let next = next.contains(&true).then_some(next);
            if *old != next {
                patch.objects.push(ObjectPatch::CartoonMode {
                    id,
                    record,
                    mask: mem::replace(old, next),
                });
            }
        }
        if !matched {
            return Err("cartoon style selection matches no protein residues".into());
        }
        if !patch.objects.is_empty() {
            self.record_scene_patch(patch);
            self.invalidate_geometry();
        }
        Ok(())
    }

    pub(crate) fn style_sele(&mut self, edit: SelectionStyle) -> Result<(), String> {
        let scopes: Vec<_> = self
            .displayed_objects()
            .filter(|(_, view)| view.molecule.selected.contains(&true))
            .map(|(file, view)| (file.node, view.molecule.selected.clone()))
            .collect();
        if scopes.is_empty() && !matches!(edit, SelectionStyle::Labels(_)) {
            return Err("sele is empty".into());
        }
        self.style_selection(edit, &scopes)
    }

    pub(crate) fn style_selection(
        &mut self,
        edit: SelectionStyle,
        scopes: &[(NodeId, Vec<bool>)],
    ) -> Result<(), String> {
        self.style_selection_with_surface(edit, scopes, None)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "selection edits share one traversal and one undo patch"
    )]
    fn style_selection_with_surface(
        &mut self,
        edit: SelectionStyle,
        scopes: &[(NodeId, Vec<bool>)],
        surface: Option<(&str, bool)>,
    ) -> Result<(), String> {
        let mut patch = ScenePatch::default();
        if let Some((name, show)) = surface
            && (show || self.saved_selection.surfaces.contains_key(name))
        {
            patch
                .selection_surfaces
                .extend(self.saved_selection.set_surface(name, show)?);
        }
        if matches!(edit, SelectionStyle::Color(_)) {
            self.cancel_property_colors_for(
                scopes
                    .iter()
                    .filter(|(_, scope)| scope.contains(&true))
                    .map(|(id, _)| *id),
            );
        }
        let gpu = self.viewport.gpu_enabled();
        let label_hidden = match edit {
            SelectionStyle::HideAll => Some(true),
            SelectionStyle::Labels(show) => Some(!show),
            _ => None,
        };
        let shown = match edit {
            SelectionStyle::ShowAs(kind) | SelectionStyle::Representation(kind, true) => Some(kind),
            _ => None,
        };
        let representations: Vec<_> = match edit {
            SelectionStyle::Representation(kind, show) => vec![(kind, show)],
            SelectionStyle::ShowAs(_) | SelectionStyle::HideAll => Representation::ALL
                .into_iter()
                .map(|kind| (kind, Some(kind) == shown))
                .collect(),
            _ => Vec::new(),
        };
        for &(id, ref scope) in scopes {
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
            if let Some(hidden) = label_hidden {
                patch.selection_labels.extend(
                    self.saved_selection
                        .label_visibility_edits(view.file, record, scope, hidden),
                );
            }
            let mol = &mut *view.molecule;
            match edit {
                SelectionStyle::Color(palette) => {
                    paint_selection(&mut patch.objects, node, view, record, palette, scope);
                }
                SelectionStyle::Representation(..)
                | SelectionStyle::ShowAs(_)
                | SelectionStyle::HideAll => {
                    let backbone = representations
                        .iter()
                        .any(|(kind, _)| kind.is_backbone())
                        .then(|| residue_scope(mol, scope));
                    patch
                        .objects
                        .extend(representations.iter().filter_map(|&(kind, show)| {
                            if kind == Representation::Surface && surface.is_some() {
                                return None;
                            }
                            let scope = if kind.is_backbone() {
                                backbone.as_deref().unwrap_or(scope)
                            } else {
                                scope
                            };
                            selection_representation(node, &mut view, record, kind, show, scope)
                        }));
                    if gpu && shown.is_some_and(Representation::is_backbone) {
                        view.prepare_backbone(&self.document);
                    }
                }
                SelectionStyle::Atoms(category, show) => {
                    let scope = mol
                        .atoms
                        .iter()
                        .zip(scope)
                        .map(|(atom, selected)| *selected && category.matches(atom))
                        .collect::<Vec<_>>();
                    patch
                        .objects
                        .extend(atom_visibility_patch(mol, id, record, &scope, show));
                }
                SelectionStyle::Labels(_) => {}
            }
        }
        for (atom, label) in &mut patch.selection_labels {
            *label = self.saved_selection.exchange_label(*atom, label.take());
        }
        if !patch.objects.is_empty()
            || !patch.selection_labels.is_empty()
            || !patch.selection_surfaces.is_empty()
        {
            let geometry_changed =
                !patch.objects.is_empty() || !patch.selection_surfaces.is_empty();
            self.record_scene_patch(patch);
            if geometry_changed {
                self.invalidate_geometry();
            }
            if !gpu
                && shown.is_some_and(|kind| kind.is_backbone() || kind == Representation::Surface)
            {
                self.say("this representation needs the wgpu viewport");
            }
        }
        Ok(())
    }

    pub(crate) fn set_scoped_light(
        &mut self,
        field: crate::appearance::Light,
        target: SceneTarget<'_>,
        value: Option<f32>,
    ) -> Result<Option<ScenePatch>, String> {
        let scopes = self.atom_style_targets(target)?;
        if scopes.iter().all(|(_, mask)| !mask.contains(&true)) {
            return Err("lighting target has no atoms".into());
        }
        let mut patch = ScenePatch::default();
        let field = field as usize;
        let mut changed = false;
        for (id, scope) in scopes {
            let Some(view) = find_object_view(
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
            let mut values = Vec::new();
            for (slot, included) in scope.into_iter().enumerate() {
                if included {
                    let old = view.molecule.lighting.get(&slot).and_then(|row| row[field]);
                    if old != value {
                        exchange_atom_light(view.molecule, slot, field, value);
                        changed = true;
                    }
                    // The first slider update supplies the undo snapshot for the entire gesture.
                    values.push((slot, old));
                }
            }
            if !values.is_empty() {
                patch.objects.push(ObjectPatch::Lighting {
                    id,
                    record,
                    field,
                    values,
                });
            }
        }
        if !changed {
            return Ok(None);
        }
        self.viewport.invalidate_lighting();
        self.dirty = true;
        Ok(Some(patch))
    }

    pub(crate) fn edit_scene_measurement(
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

    pub(crate) fn record_scene_patch(&mut self, patch: ScenePatch) {
        let order = self.record_edit_order();
        if !self.scene_history.record(order, patch) {
            self.say("scene edit exceeded the undo budget and cleared earlier scene history");
        }
    }

    pub(crate) fn set_selection_labels(&mut self, content: Option<LabelContent>) {
        self.set_atom_labels(self.selected_atoms(), content);
    }

    pub(crate) fn set_atom_labels(
        &mut self,
        atoms: Vec<crate::measurement::SceneEndpoint>,
        content: Option<LabelContent>,
    ) {
        self.edit_atom_labels(atoms.into_iter().map(|atom| {
            (
                atom,
                content.map(|content| AtomLabel {
                    content: AtomLabelContent::Field(content),
                    hidden: false,
                }),
            )
        }));
    }

    pub(crate) fn edit_atom_labels(
        &mut self,
        edits: impl IntoIterator<Item = (crate::measurement::SceneEndpoint, Option<AtomLabel>)>,
    ) {
        let selection_labels = edits
            .into_iter()
            .filter_map(|(atom, next)| {
                (next.as_ref() != self.saved_selection.label(atom))
                    .then(|| (atom, self.saved_selection.exchange_label(atom, next)))
            })
            .collect::<LabelPatch>();
        if !selection_labels.is_empty() {
            self.record_scene_patch(ScenePatch {
                selection_labels,
                ..ScenePatch::default()
            });
        }
    }

    fn edit_labels_on_sources(
        &mut self,
        sources: &[NodeId],
        change: impl Fn(&AtomLabel) -> Option<AtomLabel>,
    ) -> LabelPatch {
        let edits: Vec<_> = self
            .saved_selection
            .labels
            .iter()
            .filter(|((source, _), _)| sources.contains(source))
            .flat_map(|(&(source, record), labels)| {
                labels.iter().map(move |(&atom, label)| {
                    (
                        crate::measurement::SceneEndpoint {
                            source,
                            record,
                            atom,
                        },
                        label,
                    )
                })
            })
            .filter_map(|(atom, label)| {
                let next = change(label);
                (next.as_ref() != Some(label)).then_some((atom, next))
            })
            .collect();
        edits
            .into_iter()
            .map(|(atom, next)| (atom, self.saved_selection.exchange_label(atom, next)))
            .collect()
    }

    pub(crate) fn edit_saved_selection(&mut self, name: &str, save: bool) -> Result<(), String> {
        axmol_app::commands::validate_selection_name(name).map_err(|error| error.to_string())?;
        let next = if save {
            let atoms = self.selected_atoms();
            if atoms.is_empty() {
                return Err("sele is empty".into());
            }
            Some(atoms)
        } else if self
            .saved_selection
            .saved
            .contains_key(&name.to_ascii_lowercase())
        {
            None
        } else {
            return Err(format!("unknown saved selection {name:?}"));
        };
        self.update_saved_selection(name, next, true);
        Ok(())
    }

    pub(crate) fn update_saved_selection(
        &mut self,
        name: &str,
        mut next: Option<Vec<crate::measurement::SceneEndpoint>>,
        report: bool,
    ) {
        let name = name.to_ascii_lowercase();
        if let Some(atoms) = &mut next {
            atoms.sort_unstable();
        }
        let count = next.as_ref().map(Vec::len);
        if next.as_ref() == self.saved_selection.saved.get(&name) {
            return;
        }
        let previous = self.saved_selection.exchange_saved(&name, next);
        let selection_surfaces = if count.is_none_or(|count| count == 0) {
            self.saved_selection
                .surfaces
                .remove(&name)
                .map(|surface| (name.clone(), Some(surface)))
                .into_iter()
                .collect()
        } else {
            Vec::new()
        };
        if report {
            self.say(if let Some(count) = count {
                format!("saved selection {name}: {count} atoms")
            } else {
                format!("deleted selection {name}")
            });
        }
        self.record_scene_patch(ScenePatch {
            saved_selection: Some((name, previous)),
            selection_surfaces,
            ..ScenePatch::default()
        });
        self.invalidate_geometry();
    }

    fn apply_scene_history(&mut self, action: HistoryAction) -> Result<(), String> {
        let mut entry = self
            .scene_history
            .pop(action)
            .ok_or_else(|| format!("nothing to {} in the scene", action.command()))?;
        if let Err(error) = self.exchange_scene_patch(&mut entry.patch) {
            self.scene_history.push(action, entry);
            return Err(error);
        }
        if entry.patch.tree.is_some()
            || entry.patch.measurement.is_some()
            || !entry.patch.selection_labels.is_empty()
            || entry.patch.saved_selection.is_some()
            || !entry.patch.selection_surfaces.is_empty()
            || !entry.patch.object_labels.is_empty()
            || !entry.patch.label_styles.is_empty()
            || !entry.patch.objects.is_empty()
            || entry.patch.setting.is_some()
            || entry.patch.deletion.is_some()
            || !entry.patch.smoothing.is_empty()
        {
            entry.order = self.next_edit_order();
            self.scene_history.push(action.opposite(), entry);
        }
        let verb = match action {
            HistoryAction::Undo => "undid",
            HistoryAction::Redo => "redid",
        };
        self.say(format!("{verb} last scene edit"));
        Ok(())
    }

    fn exchange_scene_patch(&mut self, patch: &mut ScenePatch) -> Result<(), String> {
        if let Some(deletion) = &mut patch.deletion {
            return self.exchange_deletion(deletion);
        }
        if !patch.smoothing.is_empty() {
            return self.exchange_smoothing(&mut patch.smoothing);
        }
        if let Some(setting) = &mut patch.setting {
            setting.exchange(self)?;
            if patch.objects.is_empty() {
                return Ok(());
            }
        }
        if !patch.label_styles.is_empty() {
            return self.exchange_label_styles(&mut patch.label_styles);
        }
        for (atom, previous) in &mut patch.selection_labels {
            *previous = self.saved_selection.exchange_label(*atom, previous.take());
        }
        if let Some((name, previous)) = &mut patch.saved_selection {
            *previous = self.saved_selection.exchange_saved(name, previous.take());
        }
        for (name, previous) in &mut patch.selection_surfaces {
            *previous = self.saved_selection.exchange_surface(name, previous.take());
        }
        if let Some((name, previous)) = &mut patch.measurement {
            *previous = if let Some(value) = *previous {
                self.scene_measurements.insert(name.clone(), value)
            } else {
                self.scene_measurements.remove(name)
            };
            self.dirty = true;
            return Ok(());
        }
        patch.objects.retain(|object| {
            let (id, edited, scoped) = object.target();
            !scoped
                || self.displayed_objects().any(|(file, _)| {
                    file.node == id && file.active.is_some_and(|(record, _)| record == edited)
                })
        });
        for object in &patch.objects {
            self.object_tree.node(object.target().0)?;
        }
        for (id, hidden) in &mut patch.object_labels {
            let node = self.object_tree.node_mut(*id)?;
            mem::swap(&mut node.labels_hidden, hidden);
        }
        if let Some(previous) = &mut patch.tree {
            previous.keep_new_sources(&self.object_tree);
            mem::swap(&mut self.object_tree, previous);
        }
        let gpu = self.viewport.gpu_enabled();
        for object in &mut patch.objects {
            let id = object.target().0;
            let node = self.object_tree.node_mut(id)?;
            let view = find_object_view(
                &mut self.loaded,
                &mut self.mol,
                &mut self.style,
                &mut self.backbone,
                &mut self.other_objects,
                id,
            );
            object.exchange(node, view, &self.document, gpu);
        }
        if !patch.objects.is_empty()
            && patch
                .objects
                .iter()
                .all(|object| matches!(object, ObjectPatch::Lighting { .. }))
        {
            self.viewport.invalidate_lighting();
            self.dirty = true;
        } else {
            self.invalidate_geometry();
        }
        Ok(())
    }

    pub(crate) fn draw_object_panel(&mut self, ui: &mut egui::Ui) -> bool {
        let visible = self.object_panel.open && ui.available_width() >= 456.0;
        if visible {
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
                self.draw_viewport_status(ui);
                self.show_object_tree(ui);
            });
            if let Some(size) = Self::resized_panel(ui, "objects") {
                self.echo_command(&format!("scene panel width {:.0}", size.x));
            }
        }
        self.draw_object_name(ui.ctx());
        self.draw_label_style(ui.ctx());
        self.draw_atom_color(ui.ctx());
        self.draw_property_color(ui.ctx());
        visible
    }

    fn show_object_tree(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing = egui::vec2(2.0, 1.0);
        ui.horizontal(|ui| {
            ui.strong("Objects");
            if ui.small_button("+ Group").clicked() {
                self.object_panel.name_edit = Some(NameEdit {
                    action: NameEditAction::Group,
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
                        !self.scene_history.is_empty(),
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
        // Keep the scrollbar from intercepting clicks on the rightmost menu.
        ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if rows.is_empty() {
                    ui.weak("Open or append a structure.");
                }
                self.selection_row(ui);
                let saved: Vec<_> = self
                    .saved_selection
                    .saved
                    .iter()
                    .map(|(name, atoms)| (name.clone(), atoms.len()))
                    .collect();
                for (name, count) in saved {
                    self.saved_selection_row(ui, &name, count);
                }
                for (depth, node) in &rows {
                    self.object_row(ui, *depth, node);
                }
                if !rows.is_empty() {
                    self.all_objects_row(ui);
                }
                if egui::DragAndDrop::has_payload_of_type::<SceneDrag>(ui.ctx()) {
                    let root = ui.add(egui::Label::new("Move to root").sense(egui::Sense::hover()));
                    if let Some(drag) = root.dnd_release_payload::<SceneDrag>() {
                        self.submit(Command::Scene(SceneCommand::Move(drag.0, None)));
                    }
                }
            });
    }

    fn all_objects_row(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add_sized([row_name_width(ui), ROW_HEIGHT], egui::Label::new("all"));
            row_actions(ui, None, |ui, letter| match letter {
                "A" => {
                    self.camera_actions(ui, SceneTarget::All, true);
                    self.remove_menu(ui, SceneTarget::All);
                    ui.separator();
                    for (label, command) in [
                        (
                            "Delete selections",
                            crate::deletion::DeleteCommand::Selections(None),
                        ),
                        (
                            "Delete everything",
                            crate::deletion::DeleteCommand::Objects(SceneTarget::All),
                        ),
                    ] {
                        if ui.button(label).clicked() {
                            self.submit(Command::Delete(command));
                            ui.close();
                        }
                    }
                }
                "S" | "H" => {
                    self.display_menu(ui, SceneTarget::All, None, letter == "S");
                }
                "L" => self.selection_label_menu(ui, SceneTarget::All),
                "C" => self.atom_color_menu(ui, SceneTarget::All),
                _ => unreachable!(),
            });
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
            let indent = [0.0, 7.0, 14.0, 21.0, 28.0, 35.0][depth.min(5)];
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
                ui.add_space(indent);
                if ui
                    .add_sized(
                        [14.0, ROW_HEIGHT],
                        egui::Button::new(if open { "-" } else { "+" }).small(),
                    )
                    .on_hover_text(if node.group {
                        "Expand or collapse group"
                    } else {
                        "Expand or collapse representations"
                    })
                    .clicked()
                {
                    self.submit(Command::Scene(SceneCommand::Expand(node.id, !open)));
                }
                let mut shown = node.visible;
                if ui
                    .add(
                        egui::Checkbox::without_text(&mut shown)
                            .indeterminate(node.visible && !visible),
                    )
                    .on_hover_text(if node.visible && !visible {
                        "Hidden by a parent group"
                    } else if node.visible {
                        "Hide this object or group"
                    } else {
                        "Show this object or group"
                    })
                    .changed()
                {
                    self.submit(Command::Scene(SceneCommand::Visibility(node.id, shown)));
                }
                let width = row_name_width(ui);
                let name = egui::RichText::new(&node.name);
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
            if !node.group && open {
                self.object_representation_rows(ui, node, indent + 16.0);
            }
        });
    }

    fn object_representation_rows(&mut self, ui: &mut egui::Ui, node: &Node, indent: f32) {
        let Some((_, view)) = self
            .displayed_objects()
            .find(|(file, _)| file.node == node.id)
        else {
            return;
        };
        let visible =
            Representation::ALL.map(|kind| view.molecule.has_representation(view.style, kind));
        let colors = Representation::ALL.map(|kind| view.style.representation_color(kind));
        let target = SceneTarget::Node(node.id);
        let addable = |kind: Representation| {
            !visible[kind as usize] && !node.representations.contains_key(&kind)
        };
        for kind in Representation::ALL
            .into_iter()
            .filter(|&kind| !addable(kind))
        {
            ui.push_id(kind.name(), |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(indent);
                    self.representation_toggle(ui, target, kind, visible[kind as usize]);
                    self.representation_row_actions(ui, node, kind, colors[kind as usize]);
                });
            });
        }
        if Representation::ALL.into_iter().any(addable) {
            ui.horizontal(|ui| {
                ui.add_space(indent);
                ui.menu_button("+ Representation", |ui| {
                    for kind in Representation::ALL
                        .into_iter()
                        .filter(|&kind| addable(kind))
                    {
                        if ui.button(representation_label(kind)).clicked() {
                            self.submit(Command::Display(DisplayCommand::representation(
                                target, kind, true,
                            )));
                            ui.close();
                        }
                    }
                });
            });
        }
    }

    fn representation_toggle(
        &mut self,
        ui: &mut egui::Ui,
        target: SceneTarget<'_>,
        kind: Representation,
        mut shown: bool,
    ) {
        let label = representation_label(kind);
        let checked = ui
            .add(egui::Checkbox::without_text(&mut shown))
            .on_hover_text(label)
            .changed();
        let clicked = ui
            .add_sized(
                [row_name_width(ui), ROW_HEIGHT],
                egui::Button::new((label, egui::Atom::grow()))
                    .small()
                    .frame(false)
                    .truncate(),
            )
            .on_hover_text(label)
            .clicked();
        if checked || clicked {
            self.submit(Command::Display(DisplayCommand::representation(
                target,
                kind,
                if clicked { !shown } else { shown },
            )));
        }
    }

    fn representation_display_menu(
        &mut self,
        ui: &mut egui::Ui,
        target: SceneTarget<'_>,
        kind: Representation,
        show: bool,
    ) {
        let verb = if show { "Show" } else { "Hide" };
        if ui
            .button(format!("{verb} {}", representation_label(kind)))
            .clicked()
        {
            self.submit(Command::Display(DisplayCommand::representation(
                target, kind, show,
            )));
            ui.close();
        }
    }

    fn representation_row_actions(
        &mut self,
        ui: &mut egui::Ui,
        node: &Node,
        kind: Representation,
        color: Option<[f32; 3]>,
    ) {
        let target = SceneTarget::Node(node.id);
        row_actions(ui, color.map(Palette::Solid), |ui, letter| match letter {
            "A" => {
                if ui.button("Representation settings…").clicked() {
                    self.submit(Command::Scene(SceneCommand::Focus(node.id)));
                    self.submit(Command::Panel(Some(crate::SidebarPanel::Representation)));
                    ui.close();
                }
                self.camera_actions(ui, target, true);
            }
            "S" | "H" => self.representation_display_menu(ui, target, kind, letter == "S"),
            "L" => {
                ui.weak("Object labels");
                self.object_label_menu(ui, node);
            }
            "C" => self.representation_color_menu(ui, target, kind, color),
            _ => unreachable!(),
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
                        self.camera_actions(ui, SceneTarget::Selected, true);
                        ui.separator();
                        if ui.button("Save selection as…").clicked() {
                            self.object_panel.name_edit = Some(NameEdit {
                                action: NameEditAction::SaveSelection,
                                text: String::new(),
                                focus: true,
                            });
                            ui.close();
                        }
                        if ui.button("Create object from selection…").clicked() {
                            self.open_create_object("sele");
                            ui.close();
                        }
                        if ui.button("Remove selected atoms").clicked() {
                            self.submit(Command::Delete(crate::deletion::DeleteCommand::Atoms {
                                expression: "sele",
                                target: SceneTarget::All,
                            }));
                            ui.close();
                        }
                        if ui.button("Lighting…").clicked() {
                            self.submit(Command::Appearance(
                                crate::appearance::Appearance::Window(
                                    crate::appearance::AppearanceWindow::Selection,
                                ),
                            ));
                            ui.close();
                        }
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
                    "S" | "H" => self.display_menu(ui, SceneTarget::Selected, None, letter == "S"),
                    "L" => self.selection_label_menu(ui, SceneTarget::Selected),
                    "C" => self.atom_color_menu(ui, SceneTarget::Selected),
                    _ => unreachable!(),
                });
            });
        });
    }

    fn saved_selection_row(&mut self, ui: &mut egui::Ui, name: &str, count: usize) {
        ui.push_id(("saved_selection", name), |ui| {
            let target = SceneTarget::Name(name);
            ui.horizontal(|ui| {
                let select = Command::Select(Selection::Expression(name));
                let width = row_name_width(ui);
                if ui
                    .add_sized(
                        [width, ROW_HEIGHT],
                        egui::Button::new((name, egui::Atom::grow()))
                            .small()
                            .truncate(),
                    )
                    .on_hover_text(format!("Restore selection · {count} atoms"))
                    .clicked()
                {
                    self.submit(select);
                }
                row_actions(ui, None, |ui, letter| match letter {
                    "A" => {
                        self.camera_actions(ui, target, true);
                        ui.separator();
                        if ui.button("Select").clicked() {
                            self.submit(select);
                            ui.close();
                        }
                        if ui.button("Create object from selection…").clicked() {
                            self.open_create_object(name);
                            ui.close();
                        }
                        if ui.button("Remove selected atoms").clicked() {
                            self.submit(Command::Delete(crate::deletion::DeleteCommand::Atoms {
                                expression: name,
                                target: SceneTarget::All,
                            }));
                            ui.close();
                        }
                        if ui.button("Delete selection").clicked() {
                            self.submit(Command::Delete(
                                crate::deletion::DeleteCommand::Selections(Some(name)),
                            ));
                            ui.close();
                        }
                    }
                    "S" | "H" => self.display_menu(ui, target, None, letter == "S"),
                    "L" => self.selection_label_menu(ui, target),
                    "C" => self.atom_color_menu(ui, target),
                    _ => unreachable!(),
                });
            });
            if let Some(surface) = self.saved_selection.surfaces.get(name).copied() {
                ui.push_id("surface", |ui| {
                    ui.horizontal(|ui| {
                        ui.add_space(16.0);
                        let kind = Representation::Surface;
                        self.representation_toggle(ui, target, kind, surface.shown);
                        row_actions(ui, None, |ui, letter| match letter {
                            "A" => self.camera_actions(ui, target, true),
                            "S" | "H" => {
                                self.representation_display_menu(ui, target, kind, letter == "S");
                            }
                            "L" => self.selection_label_menu(ui, target),
                            "C" => self.representation_color_menu(ui, target, kind, None),
                            _ => unreachable!(),
                        });
                    });
                });
            }
        });
    }

    fn object_row_actions(&mut self, ui: &mut egui::Ui, node: &Node) {
        row_actions(ui, node.palette, |ui, letter| match letter {
            "A" => self.object_menu(ui, node),
            "S" | "H" => {
                self.display_menu(ui, SceneTarget::Node(node.id), Some(node), letter == "S");
            }
            "L" => self.object_label_menu(ui, node),
            "C" => self.atom_color_menu(ui, SceneTarget::Node(node.id)),
            _ => unreachable!(),
        });
    }

    fn selection_label_menu(&mut self, ui: &mut egui::Ui, target: SceneTarget<'_>) {
        if ui.button("Clear labels").clicked() {
            self.submit_label(target, LabelAction::Clear);
            ui.close();
        }
        label_content_menu(ui, None, |content| {
            self.submit_label(target, LabelAction::Content(content));
        });
    }

    fn object_label_menu(&mut self, ui: &mut egui::Ui, node: &Node) {
        let target = SceneTarget::Node(node.id);
        if ui.button("Clear labels").clicked() {
            self.submit_label(target, LabelAction::Clear);
            ui.close();
        }
        if ui.selectable_label(node.label, "Object name").clicked() {
            self.submit_label(target, LabelAction::Name(!node.label));
            ui.close();
        }
        label_content_menu(ui, node.label_content, |content| {
            self.submit_label(target, LabelAction::Content(content));
        });
        ui.separator();
        let can_style = self
            .object_tree
            .targets(node.id)
            .is_ok_and(|targets| !targets.is_empty());
        if ui
            .add_enabled(can_style, egui::Button::new("Label style…"))
            .clicked()
        {
            self.object_panel.label_style_target = Some(node.id);
            ui.close();
        }
    }

    fn draw_label_style(&mut self, ctx: &egui::Context) {
        let Some(id) = self.object_panel.label_style_target.take() else {
            return;
        };
        let Ok(targets) = self.object_tree.targets(id) else {
            return;
        };
        let Some(source) = targets
            .first()
            .and_then(|&id| self.object_tree.node(id).ok())
        else {
            return;
        };
        let style = source.label_style;
        let Ok(node) = self.object_tree.node(id) else {
            return;
        };
        let title = format!("Label style · {}", node.name);
        let color_history = self.color_history.entries().to_vec();
        let mut open = true;
        egui::Window::new(title)
            .id(egui::Id::new("scene_label_style"))
            .collapsible(false)
            .default_width(320.0)
            .vscroll(true)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.push_id(id, |ui| {
                    label_controls(ui, style, &color_history, |property, control| {
                        if let Some(control) = control {
                            self.preview_label_style(ctx, control, id, property);
                        } else {
                            self.submit_label(SceneTarget::Node(id), LabelAction::Style(property));
                        }
                    });
                });
            });
        if open {
            self.object_panel.label_style_target = Some(id);
        }
    }

    fn submit_label(&mut self, target: SceneTarget<'_>, action: LabelAction) {
        self.submit(Command::Label(LabelCommand::Preset { action, target }));
    }

    fn exchange_label_styles(&mut self, styles: &mut [(NodeId, LabelStyle)]) -> Result<(), String> {
        for &(id, _) in styles.iter() {
            self.object_tree.node(id)?;
        }
        for (id, style) in styles {
            mem::swap(&mut self.object_tree.node_mut(*id)?.label_style, style);
        }
        Ok(())
    }

    fn apply_label_style(
        &mut self,
        id: NodeId,
        property: LabelStyleProperty,
    ) -> Result<Option<ScenePatch>, String> {
        let mut styles = Vec::new();
        let mut changed = false;
        for target in self.object_tree.targets(id)? {
            let current = self.object_tree.node(target)?.label_style;
            let mut next = current;
            next.set(property);
            next.validate()?;
            changed |= next != current;
            // Keep every target's starting style, including targets whose
            // value matches the first preview of a group edit.
            styles.push((target, next));
        }
        if !changed {
            return Ok(None);
        }
        self.exchange_label_styles(&mut styles)?;
        Ok(Some(ScenePatch {
            label_styles: styles,
            ..ScenePatch::default()
        }))
    }

    fn preview_label_style(
        &mut self,
        ctx: &egui::Context,
        control: egui::Id,
        id: NodeId,
        property: LabelStyleProperty,
    ) {
        self.begin_control_change(control);
        match self.apply_label_style(id, property) {
            Ok(Some(patch)) => {
                let command = LabelCommand::Preset {
                    action: LabelAction::Style(property),
                    target: SceneTarget::Node(id),
                };
                self.log_control_change(ctx, control, command.console_text(), Some(patch));
            }
            Ok(None) => {}
            Err(error) => self.say(error),
        }
    }

    fn display_menu(
        &mut self,
        ui: &mut egui::Ui,
        target: SceneTarget<'_>,
        node: Option<&Node>,
        show: bool,
    ) {
        let verb = if show { "Show" } else { "Hide" };
        let mut item = |ui: &mut egui::Ui, label: &str, action: DisplayAction| {
            if ui.button(label).clicked() {
                self.submit(Command::Display(DisplayCommand::new(target, action)));
                ui.close();
            }
        };
        if !show {
            item(ui, "Everything", DisplayAction::HideAll);
            ui.separator();
        }
        for (kind, label) in [
            (Representation::Lines, "Lines"),
            (Representation::Sticks, "Sticks"),
            (Representation::Spheres, "Spheres"),
            (Representation::Cartoon, "Cartoon"),
            (Representation::Ribbon, "Ribbon"),
            (Representation::Putty, "Putty"),
            (Representation::Surface, "Surface"),
            (Representation::WaterDots, "Water dots"),
        ] {
            item(ui, label, DisplayAction::Representation(kind, show));
        }
        if show {
            ui.menu_button("Show as", |ui| {
                for (kind, label) in [
                    (Representation::Lines, "Lines"),
                    (Representation::Sticks, "Sticks"),
                    (Representation::Spheres, "Spheres"),
                    (Representation::Cartoon, "Cartoon"),
                    (Representation::Ribbon, "Ribbon"),
                    (Representation::Putty, "Putty"),
                    (Representation::Surface, "Surface"),
                    (Representation::WaterDots, "Water dots"),
                ] {
                    item(ui, label, DisplayAction::ShowAs(kind));
                }
            });
        }
        ui.separator();
        item(ui, "Labels", DisplayAction::Labels(show));
        ui.separator();
        for (category, label) in AtomCategory::ALL {
            item(ui, label, DisplayAction::Atoms(category, show));
        }
        if let Some(node) = node {
            ui.separator();
            let kind = if node.group { "group" } else { "object" };
            if ui.button(format!("{verb} {kind}")).clicked() {
                self.submit(Command::Scene(SceneCommand::Visibility(node.id, show)));
                ui.close();
            }
        }
    }

    fn camera_actions(&mut self, ui: &mut egui::Ui, target: SceneTarget<'_>, enabled: bool) {
        for (label, command) in [
            ("Zoom to", Command::Frame(target, false)),
            ("Orient", Command::Frame(target, true)),
            ("Center on", Command::Center(target)),
        ] {
            if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                self.submit(command);
                ui.close();
            }
        }
    }

    fn remove_menu(&mut self, ui: &mut egui::Ui, target: SceneTarget<'_>) {
        ui.separator();
        for (label, expression) in [("Remove waters", "solvent"), ("Remove hydrogens", "hydro")] {
            if ui.button(label).clicked() {
                self.submit(Command::Delete(crate::deletion::DeleteCommand::Atoms {
                    expression,
                    target,
                }));
                ui.close();
            }
        }
    }

    fn object_menu(&mut self, ui: &mut egui::Ui, node: &Node) {
        let target = SceneTarget::Node(node.id);
        let can_target = self
            .object_tree
            .targets(node.id)
            .is_ok_and(|targets| !targets.is_empty());
        self.camera_actions(ui, target, can_target);
        self.remove_menu(ui, target);
        ui.separator();
        if ui
            .button(if node.group {
                "Delete group and objects"
            } else {
                "Delete object"
            })
            .clicked()
        {
            self.submit(Command::Delete(crate::deletion::DeleteCommand::Objects(
                target,
            )));
            ui.close();
        }
        if ui.button("Rename…").clicked() {
            self.object_panel.name_edit = Some(NameEdit {
                action: NameEditAction::Rename(node.id),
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

    fn open_create_object(&mut self, selection: &str) {
        self.object_panel.name_edit = Some(NameEdit {
            action: NameEditAction::CreateObject(selection.to_owned()),
            text: String::new(),
            focus: true,
        });
    }

    fn draw_object_name(&mut self, ctx: &egui::Context) {
        let Some(mut edit) = self.object_panel.name_edit.take() else {
            return;
        };
        let mut accepted = false;
        let mut open = true;
        egui::Window::new(match edit.action {
            NameEditAction::Rename(_) => "Rename",
            NameEditAction::Group => "New group",
            NameEditAction::SaveSelection => "Save selection",
            NameEditAction::CreateObject(_) => "Create object",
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
            let name = edit.text.trim();
            let command = match &edit.action {
                NameEditAction::Rename(id) => Command::Scene(SceneCommand::Rename(*id, name)),
                NameEditAction::Group => Command::Scene(SceneCommand::Group(name)),
                NameEditAction::SaveSelection => Command::Select(Selection::Save(name)),
                NameEditAction::CreateObject(selection) => {
                    Command::CreateObject { name, selection }
                }
            };
            self.submit(command);
        } else if open && !ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.object_panel.name_edit = Some(edit);
        }
    }
}

pub(crate) fn paint_label(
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
    let color = crate::color_input::to_color32(style.color);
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
                egui::Stroke::new(
                    style.leader_width,
                    crate::color_input::to_color32(style.leader_color),
                ),
            );
        }
    }
    if let Some(rgb) = style.background {
        painter.rect_filled(bounds, 2.0, crate::color_input::to_color32(rgb));
    }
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
        egui::Popup::menu(&button).show(|ui| menu(ui, letter));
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
    let common = |content: LabelContent| content.grouped() || content == LabelContent::AtomName;
    for option in LabelContent::OPTIONS
        .iter()
        .filter(|option| common(option.0))
    {
        item(ui, option);
    }
    ui.menu_button("Atom properties", |ui| {
        for option in LabelContent::OPTIONS
            .iter()
            .filter(|option| !common(option.0))
        {
            item(ui, option);
        }
    });
}

fn label_controls(
    ui: &mut egui::Ui,
    current: LabelStyle,
    color_history: &[crate::color_history::ColorUse],
    mut style: impl FnMut(LabelStyleProperty, Option<egui::Id>),
) {
    ui.horizontal(|ui| {
        ui.label("Font");
        for (font, name) in [
            (LabelFont::Sans, "Sans"),
            (LabelFont::Monospace, "Monospace"),
        ] {
            if ui.selectable_label(current.font == font, name).clicked() {
                style(LabelStyleProperty::Font(font), None);
            }
        }
    });

    let mut size = current.size.unwrap_or(12.0);
    let response = ui.add(
        egui::Slider::new(&mut size, LabelStyle::SIZE_RANGE)
            .update_while_editing(false)
            .text("Size"),
    );
    if response.changed() {
        style(LabelStyleProperty::Size(size), Some(response.id));
    }

    if let Some(color) =
        crate::color_input::color_button(ui, "Text color", current.color, color_history)
    {
        style(LabelStyleProperty::Color(color), None);
    }

    let mut show_background = current.background.is_some();
    if ui
        .checkbox(&mut show_background, "Label background")
        .changed()
    {
        style(
            LabelStyleProperty::Background(show_background.then_some([0.0; 3])),
            None,
        );
    } else if let Some(background) = current.background
        && let Some(color) =
            crate::color_input::color_button(ui, "Background color", background, color_history)
    {
        style(LabelStyleProperty::Background(Some(color)), None);
    }

    let mut leader = current.leader;
    if ui.checkbox(&mut leader, "Connector line").changed() {
        style(LabelStyleProperty::Leader(leader), None);
    }
    if leader {
        if let Some(color) =
            crate::color_input::color_button(ui, "Line color", current.leader_color, color_history)
        {
            style(LabelStyleProperty::LeaderColor(color), None);
        }

        let mut width = current.leader_width;
        let response = ui.add(
            egui::Slider::new(&mut width, 0.5..=4.0)
                .update_while_editing(false)
                .text("Line width"),
        );
        if response.changed() {
            style(LabelStyleProperty::LeaderWidth(width), Some(response.id));
        }
    }

    let mut offset = current.offset;
    ui.horizontal(|ui| {
        ui.label("Offset");
        for (axis, prefix) in ["X ", "Y "].into_iter().enumerate() {
            let response = ui.add(
                egui::DragValue::new(&mut offset[axis])
                    .speed(1.0)
                    .range(-80.0..=80.0)
                    .update_while_editing(false)
                    .prefix(prefix),
            );
            if response.changed() {
                style(LabelStyleProperty::Offset(offset), Some(response.id));
            }
        }
    });
    if ui.button("Reset style").clicked() {
        style(LabelStyleProperty::Reset, None);
    }
}

fn color_menu(ui: &mut egui::Ui, mut action: impl FnMut(Palette)) -> bool {
    let custom = ui.button("Custom color / cards…").clicked();
    if custom {
        ui.close();
    }
    ui.separator();
    for (name, palette) in [
        ("By element", Palette::Element),
        ("By chain", Palette::Chain),
    ] {
        if ui.button(name).clicked() {
            action(palette);
            ui.close();
        }
    }
    ui.separator();
    solid_color_presets(ui, |rgb| action(Palette::Solid(rgb)));
    custom
}

fn solid_color_presets(ui: &mut egui::Ui, mut apply: impl FnMut([f32; 3])) {
    for name in [
        "red", "orange", "yellow", "green", "cyan", "blue", "magenta", "white", "grey",
    ] {
        if let Some(rgb) = crate::named_color(name)
            && ui
                .button((
                    egui::RichText::new("●").color(crate::color_input::to_color32(rgb)),
                    name,
                ))
                .clicked()
        {
            apply(rgb);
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

    pub(crate) const ATOM_CATEGORIES: &str = concat!(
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
            "background yellow",
            "background 0.25 0.5 0.75",
            "background none",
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
            "background",
            "background 0.25 1.5 0.75",
            "background none red",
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
            "hide hydrogens, #3"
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

        app.run_command("hide water, \"Both\"");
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
        app.run_command("hide hydrogens, #2");
        app.run_command("show hydrogens, active");
        assert!(app.mol.as_ref().unwrap().visible[1]);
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

    pub(crate) fn label_bounds(
        shapes: &[egui::epaint::ClippedShape],
        name: &str,
    ) -> Option<egui::Rect> {
        matching_label_bounds(shapes.iter(), name)
    }

    pub(crate) fn label_bounds_last(
        shapes: &[egui::epaint::ClippedShape],
        name: &str,
    ) -> Option<egui::Rect> {
        matching_label_bounds(shapes.iter().rev(), name)
    }

    fn matching_label_bounds<'a>(
        mut shapes: impl Iterator<Item = &'a egui::epaint::ClippedShape>,
        name: &str,
    ) -> Option<egui::Rect> {
        shapes.find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == name => {
                let bounds = text.visual_bounding_rect();
                assert!(
                    shape.clip_rect.contains_rect(bounds),
                    "clipped {name}: {bounds:?} outside {:?}",
                    shape.clip_rect
                );
                Some(bounds)
            }
            _ => None,
        })
    }

    pub(crate) fn row_action_center(
        shapes: &[egui::epaint::ClippedShape],
        name: &str,
        letter: &str,
    ) -> egui::Pos2 {
        let row = label_bounds(shapes, name).unwrap();
        shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == letter => {
                    let bounds = text.visual_bounding_rect();
                    if (bounds.center().y - row.center().y).abs() > ROW_HEIGHT * 0.5 {
                        return None;
                    }
                    assert!(shape.clip_rect.contains_rect(bounds), "clipped {letter}");
                    Some(bounds.center())
                }
                _ => None,
            })
            .unwrap()
    }

    fn assert_ligand_menu_display(app: &AxmolApp) {
        let cyan = crate::named_color("cyan").unwrap().map(f32::to_bits);
        for (_, view) in app.displayed_objects() {
            for slot in 0..4 {
                assert_eq!(
                    view.molecule.color[slot].map(f32::to_bits) == cyan,
                    slot < 2
                );
                for (kind, expected) in [
                    (Representation::Lines, slot >= 2),
                    (Representation::Spheres, slot < 2),
                ] {
                    assert_eq!(
                        view.molecule.representation_at(view.style, kind, slot),
                        expected
                    );
                }
            }
        }
    }

    #[test]
    fn docked_status_shows_bindings_and_replays_picking_and_frame_controls() {
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
        app.load_text(
            include_str!("../../../../../axmol-io/tests/fixtures/water-topology.gro"),
            ImportFormat::Gro,
            "water.gro",
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("water.xtc");
        std::fs::write(
            &path,
            include_bytes!("../../../../../axmol-io/tests/fixtures/water-trajectory.xtc"),
        )
        .unwrap();
        app.attach_trajectory(&path).unwrap();

        let context = egui::Context::default();
        context.all_styles_mut(|style| style.animation_time = 0.0);
        let draw_at_width = |app: &mut AxmolApp, events, width| {
            let mut output = context.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 480.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    app.draw_sidebar(ui);
                    app.draw_viewport_side_panels(ui);
                },
            );
            output.textures_delta.clear();
            output.shapes
        };
        let draw = |app: &mut AxmolApp, events| draw_at_width(app, events, 1000.0);
        draw(&mut app, Vec::new());
        let shapes = draw(&mut app, Vec::new());
        let job = label_bounds(&shapes, "Importing…").unwrap();
        assert!(job.left() > 790.0 && job.bottom() > 400.0);
        draw_at_width(&mut app, Vec::new(), 720.0);
        let compact = draw_at_width(&mut app, Vec::new(), 720.0);
        let compact_job = label_bounds(&compact, "Importing…").unwrap();
        assert!(compact_job.left() > 330.0 && compact_job.bottom() > 400.0);
        assert!(label_bounds(&compact, "Mouse").is_none());
        app.wait_for_imports();
        app.run_command("scene panel width 184");
        draw(&mut app, Vec::new());

        let click = |app: &mut AxmolApp, text| {
            let shapes = draw(app, Vec::new());
            let pos = label_bounds(&shapes, text)
                .unwrap_or_else(|| panic!("missing {text}"))
                .center();
            let button = |pressed| egui::Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: egui::Modifiers::NONE,
            };
            draw(app, vec![egui::Event::PointerMoved(pos), button(true)]);
            draw(app, vec![button(false)]);
        };

        let shapes = draw(&mut app, Vec::new());
        let mouse = label_bounds(&shapes, "Mouse").unwrap();
        let frame = label_bounds(&shapes, "Frame 1 / 3").unwrap();
        assert!(mouse.left() > 810.0 && mouse.top() > 290.0);
        assert!(frame.top() > mouse.bottom());
        assert!(
            label_bounds(&shapes, "command · Tab to complete")
                .unwrap()
                .right()
                < mouse.left()
        );
        click(&mut app, "Viewing");
        click(&mut app, "Editing");
        click(&mut app, "Pick residues");
        click(&mut app, "Pick atoms");
        click(&mut app, "›");
        let shapes = draw(&mut app, Vec::new());
        for label in ["Editing", "Pick atoms", "Frame 2 / 3"] {
            assert!(label_bounds(&shapes, label).is_some(), "missing {label}");
        }
        assert!(label_bounds(&shapes, "Ctrl+Shift+left").is_some());
        assert!(label_bounds(&shapes, "Move atoms").is_some());
        click(&mut app, "\u{25b6}");
        assert!(app.playback.is_playing());
        click(&mut app, "\u{23f8}");
        assert!(!app.playback.is_playing());
        assert!(app.log.iter().any(|line| line == "> mouse editing"));
        assert!(app.log.iter().any(|line| line == "> sele mode atom"));
        assert!(app.log.iter().any(|line| line == "> frame 2"));
        assert!(app.log.iter().any(|line| line == "> play 30"));
        assert!(app.log.iter().any(|line| line == "> pause 2"));
    }

    #[test]
    fn label_menu_opens_style_controls_and_keeps_them_open_during_edits() {
        let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        let context = egui::Context::default();
        context.all_styles_mut(|style| style.animation_time = 0.0);
        let draw = |app: &mut AxmolApp, events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200.0, 720.0),
                )),
                events,
                ..Default::default()
            };
            let mut output = context.run_ui(input, |ui| {
                app.draw_object_panel(ui);
            });
            output.textures_delta.clear();
            output.shapes
        };
        draw(&mut app, Vec::new());
        let mut shapes = draw(&mut app, Vec::new());
        for label in [
            "L",
            "Label style…",
            "Monospace",
            "Connector line",
            "Label background",
            "Text color",
        ] {
            let previous_shapes = shapes.len();
            let pos = label_bounds(&shapes, label)
                .unwrap_or_else(|| panic!("missing menu item: {label}"))
                .center();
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
        let style = app.object_tree.node(1).unwrap().label_style;
        assert_eq!(style.font, LabelFont::Monospace);
        assert!(style.leader);
        assert_eq!(style.background, Some([0.0; 3]));
        assert!(
            app.log
                .iter()
                .any(|line| line == "> label style background 0 0 0, #1")
        );
        assert!(
            app.log
                .iter()
                .any(|line| line == "> label style font mono, #1")
        );
        assert!(
            app.log
                .iter()
                .any(|line| line == "> label style line show, #1")
        );
    }

    #[test]
    fn label_color_editors_apply_hex_as_one_undoable_command() {
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
        app.load_text("1\nProbe\nC 0 0 0\n", ImportFormat::Xyz, "probe.xyz");
        app.run_command("label style background black, #1");
        app.run_command("label style line show, #1");
        app.object_panel.label_style_target = Some(1);
        let context = egui::Context::default();
        context.all_styles_mut(|style| style.animation_time = 0.0);
        let draw = |app: &mut AxmolApp, events| draw_tree(&context, app, events);
        draw(&mut app, Vec::new());
        let mut shapes = draw(&mut app, Vec::new());
        for (index, title) in ["Text color", "Background color", "Line color"]
            .into_iter()
            .enumerate()
        {
            let pos = label_bounds(&shapes, title).unwrap().center();
            click_tree(&context, &mut app, pos);
            shapes = draw(&mut app, Vec::new());
            let hex = label_bounds(&shapes, "HEX").unwrap();
            let pos = egui::pos2(hex.right() + 60.0, hex.center().y);
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            draw(
                &mut app,
                vec![egui::Event::PointerMoved(pos), button(pos, true)],
            );
            draw(&mut app, vec![button(pos, false)]);
            draw(
                &mut app,
                vec![
                    egui::Event::Key {
                        key: egui::Key::A,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::COMMAND,
                    },
                    egui::Event::Paste("#3399CC".into()),
                ],
            );
            let color = |app: &AxmolApp| {
                let style = app.object_tree.node(1).unwrap().label_style;
                [style.color, style.background.unwrap(), style.leader_color][index]
                    .map(f32::to_bits)
            };
            let before = color(&app);
            shapes = draw(&mut app, Vec::new());
            let pos = label_bounds(&shapes, "Apply color").unwrap().center();
            draw(
                &mut app,
                vec![egui::Event::PointerMoved(pos), button(pos, true)],
            );
            draw(&mut app, vec![button(pos, false)]);
            let expected = crate::color_input::parse("#3399CC")
                .unwrap()
                .map(f32::to_bits);
            assert_eq!(color(&app), expected, "{title}");
            app.run_command("undo");
            assert_eq!(color(&app), before, "{title}");
            app.run_command("redo");
            assert_eq!(color(&app), expected, "{title}");
            draw(&mut app, Vec::new());
            shapes = draw(&mut app, Vec::new());
        }
    }

    #[test]
    fn label_slider_previews_a_group_and_commits_one_replayable_edit() {
        let sample = "1\nprobe\nC 0 0 0\n";
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
        app.load_text(sample, ImportFormat::Xyz, "first.xyz");
        app.append_result(
            import_text(ImportFormat::Xyz, sample).unwrap(),
            "second.xyz".into(),
        )
        .unwrap();
        for command in [
            "scene group Pair",
            "scene move 1 3",
            "scene move 2 3",
            "label style size 18, #2",
        ] {
            app.run_command(command);
        }
        app.object_panel.label_style_target = Some(3);
        app.log.clear();
        let context = egui::Context::default();
        let draw = |app: &mut AxmolApp, events| {
            let mut output = context.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1000.0, 680.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    app.draw_label_style(ui.ctx());
                    if !ui.input(|input| input.pointer.any_down()) {
                        app.flush_control_command();
                    }
                },
            );
            output.textures_delta.clear();
            output.shapes
        };
        draw(&mut app, Vec::new());
        let shapes = draw(&mut app, Vec::new());
        let window = context
            .memory(|memory| memory.area_rect(egui::Id::new("scene_label_style")))
            .unwrap();
        let y = label_bounds(&shapes, "Size").unwrap().center().y;
        let start = egui::pos2(window.left() + 24.0, y);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let sizes =
            |app: &AxmolApp| [1, 2].map(|id| app.object_tree.node(id).unwrap().label_style.size);
        draw(
            &mut app,
            vec![egui::Event::PointerMoved(start), button(start, true)],
        );
        let mut previous = sizes(&app);
        let mut finish = start;
        for dx in [15.0, 37.0, 63.0, 48.0] {
            finish = start + egui::vec2(dx, 0.0);
            draw(&mut app, vec![egui::Event::PointerMoved(finish)]);
            let current = sizes(&app);
            assert_ne!(current, previous);
            assert_eq!(current[0], current[1]);
            assert!(app.log.is_empty());
            previous = current;
        }
        draw(&mut app, vec![button(finish, false)]);
        let committed = sizes(&app);
        let command = format!("> label style size {}, #3", committed[0].unwrap());
        assert_eq!(app.log, std::slice::from_ref(&command));
        app.run_command("undo");
        assert_eq!(sizes(&app), [None, Some(18.0)]);
        app.run_command("redo");
        assert_eq!(sizes(&app), committed);
        app.run_command("undo");
        app.run_command(&command);
        assert_eq!(sizes(&app), committed);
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
        assert!(app.log.iter().any(|line| line == "> label residues, #1"));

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
        assert!(
            app.selected_atoms().into_iter().all(|atom| app
                .saved_selection
                .label(atom)
                .unwrap()
                .content
                == AtomLabelContent::Field(LabelContent::Chains))
        );
        assert!(app.log.iter().any(|line| line == "> label chains, sele"));
    }

    #[test]
    fn action_menu_saves_and_recalls_a_named_selection_after_unselect() {
        let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        app.run_command("select sele, name CA");
        let expected = app.selection_count();
        let context = egui::Context::default();
        draw_tree(&context, &mut app, Vec::new());
        let shapes = draw_tree(&context, &mut app, Vec::new());
        let shapes = click_tree(
            &context,
            &mut app,
            label_bounds(&shapes, "A").unwrap().center(),
        );
        click_tree(
            &context,
            &mut app,
            label_bounds(&shapes, "Save selection as…")
                .unwrap()
                .center(),
        );
        let shapes = draw_tree(&context, &mut app, vec![egui::Event::Text("trace".into())]);
        click_tree(
            &context,
            &mut app,
            label_bounds(&shapes, "Apply").unwrap().center(),
        );
        assert!(app.log.iter().any(|line| line == "> sele save trace"));
        assert_eq!(app.saved_selection.saved["trace"].len(), expected);
        app.run_command("unselect");
        assert_eq!(app.selection_count(), 0);
        let shapes = draw_tree(&context, &mut app, Vec::new());
        click_tree(
            &context,
            &mut app,
            label_bounds(&shapes, "trace").unwrap().center(),
        );
        assert_eq!(app.selection_count(), expected);
    }

    #[test]
    fn named_selection_action_creates_a_distinct_object_and_echoes_the_command() {
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
        app.load_text(ATOM_CATEGORIES, ImportFormat::Pdb, "source.pdb");
        app.run_command("select oxygen_atoms, elem O");
        let count = app.saved_selection.saved["oxygen_atoms"].len();
        let context = egui::Context::default();
        draw_tree(&context, &mut app, Vec::new());
        let shapes = draw_tree(&context, &mut app, Vec::new());
        let menu = click_tree(
            &context,
            &mut app,
            row_action_center(&shapes, "oxygen_atoms", "A"),
        );
        click_tree(
            &context,
            &mut app,
            label_bounds(&menu, "Create object from selection…")
                .unwrap()
                .center(),
        );
        let shapes = draw_tree(
            &context,
            &mut app,
            vec![egui::Event::Text("oxygen_object".into())],
        );
        let tree = click_tree(
            &context,
            &mut app,
            label_bounds(&shapes, "Apply").unwrap().center(),
        );
        assert!(
            app.log
                .iter()
                .any(|line| line == "> create oxygen_object, oxygen_atoms")
        );
        assert_eq!(
            app.active_structure().unwrap().topology().atom_count(),
            count
        );
        assert_eq!(app.other_objects.len(), 1);
        for row in ["source.pdb", "oxygen_atoms", "oxygen_object"] {
            assert!(label_bounds(&tree, row).is_some(), "missing row {row}");
        }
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
        assert!(object.left() > title.left() + 20.0);
        let actions = ["A", "S", "H", "L", "C"].map(|letter| locate(&shapes, letter).unwrap());
        assert!(
            actions
                .windows(2)
                .all(|pair| pair[0].right() < pair[1].left())
        );
        for (letter, item) in [
            ("H", "Hide object"),
            ("S", "Show object"),
            ("L", "Object name"),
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
    fn named_selection_surface_row_belongs_to_the_selection_and_stays_when_hidden() {
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
        app.load_text(
            include_str!("../../../../assets/1tii.pdb"),
            ImportFormat::Pdb,
            "1tii.pdb",
        );
        app.run_command("scene panel width 184");
        app.run_command("select cha, chain A");
        app.run_command("show surface, \"cha\"");
        let context = egui::Context::default();
        context.all_styles_mut(|style| style.animation_time = 0.0);
        draw_tree(&context, &mut app, Vec::new());
        let shapes = draw_tree(&context, &mut app, Vec::new());
        let selection = label_bounds(&shapes, "cha").unwrap();
        let surface = label_bounds(&shapes, "Surface").unwrap();
        let source = label_bounds(&shapes, "1tii.pdb").unwrap();
        assert!(selection.bottom() < surface.top() && surface.bottom() < source.top());
        assert!(selection.left() < surface.left());
        assert!(
            !app.object_tree
                .node(1)
                .unwrap()
                .representations
                .contains_key(&Representation::Surface)
        );
        assert!(!app.style.surface);
        assert_eq!(app.visible_selection_surfaces().len(), 1);

        let shapes = click_tree(&context, &mut app, surface.center());
        assert_eq!(app.log.last().unwrap(), "> hide surface, \"cha\"");
        assert!(app.visible_selection_surfaces().is_empty());
        let surface = label_bounds(&shapes, "Surface").unwrap();
        click_tree(&context, &mut app, surface.center());
        assert_eq!(app.visible_selection_surfaces().len(), 1);
        assert!(
            app.log
                .iter()
                .rev()
                .any(|line| line == "> show surface, \"cha\"")
        );
    }

    #[test]
    fn object_rows_keep_hidden_objects_and_representations_clickable() {
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
        app.load_text(ATOM_CATEGORIES, ImportFormat::Pdb, "water.pdb");
        app.run_command("show sticks, #1");
        let context = egui::Context::default();
        context.all_styles_mut(|style| style.animation_time = 0.0);

        draw_tree(&context, &mut app, Vec::new());
        let shapes = draw_tree(&context, &mut app, Vec::new());
        assert!(label_bounds(&shapes, "water.pdb").is_some());
        assert!(label_bounds(&shapes, "Sticks").is_some());

        let shapes = click_tree(
            &context,
            &mut app,
            label_bounds(&shapes, "Sticks").unwrap().center(),
        );
        assert!(label_bounds(&shapes, "water.pdb").is_some());
        assert!(label_bounds(&shapes, "Sticks").is_some());
        assert!(
            !app.displayed_objects()
                .find(|(file, _)| file.node == 1)
                .unwrap()
                .1
                .style
                .representation(Representation::Sticks)
        );
        assert_eq!(app.log.last().unwrap(), "> hide sticks, #1");

        let shapes = click_tree(
            &context,
            &mut app,
            label_bounds(&shapes, "Sticks").unwrap().center(),
        );
        assert!(label_bounds(&shapes, "water.pdb").is_some());
        assert!(
            app.displayed_objects()
                .next()
                .unwrap()
                .1
                .style
                .representation(Representation::Sticks)
        );
        assert_eq!(app.log.last().unwrap(), "> show sticks, #1");

        let name = label_bounds(&shapes, "water.pdb").unwrap();
        let visibility = egui::pos2(name.left() - 14.0, name.center().y);
        let shapes = click_tree(&context, &mut app, visibility);
        assert!(label_bounds(&shapes, "water.pdb").is_some());
        assert!(label_bounds(&shapes, "Sticks").is_some());
        assert!(!app.object_tree.visible(1));
        assert_eq!(app.log.last().unwrap(), "> scene hide 1");

        let shapes = click_tree(&context, &mut app, visibility);
        assert!(app.object_tree.visible(1));
        assert_eq!(app.log.last().unwrap(), "> scene show 1");
        let expanded = label_bounds(&shapes, "-").unwrap().center();
        let shapes = click_tree(&context, &mut app, expanded);
        assert_eq!(app.log.last().unwrap(), "> scene collapse 1");
        assert!(label_bounds(&shapes, "water.pdb").is_some());
        assert!(label_bounds(&shapes, "Sticks").is_none());
        let collapsed = label_bounds(&shapes, "+").unwrap().center();
        let shapes = click_tree(&context, &mut app, collapsed);
        assert_eq!(app.log.last().unwrap(), "> scene expand 1");
        assert!(label_bounds(&shapes, "Sticks").is_some());
    }

    #[test]
    fn representation_row_menus_target_their_object_at_the_minimum_width() {
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
        app.load_text(ATOM_CATEGORIES, ImportFormat::Pdb, "first.pdb");
        app.append_result(
            import_text(ImportFormat::Pdb, ATOM_CATEGORIES).unwrap(),
            "second.pdb".into(),
        )
        .unwrap();
        for command in [
            "show sticks, all",
            "show spheres, #1",
            "scene collapse 2",
            "scene group Level1",
            "scene group Level2",
            "scene group Level3",
            "scene group Level4",
            "scene group Level5",
            "scene move 1 7",
            "scene move 7 6",
            "scene move 6 5",
            "scene move 5 4",
            "scene move 4 3",
            "scene focus 2",
            "scene panel width 184",
        ] {
            app.run_command(command);
        }
        let context = egui::Context::default();
        context.all_styles_mut(|style| style.animation_time = 0.0);
        draw_tree(&context, &mut app, Vec::new());
        let mut shapes = draw_tree(&context, &mut app, Vec::new());
        let actions =
            ["A", "S", "H", "L", "C"].map(|letter| row_action_center(&shapes, "Sticks", letter));
        assert!(actions.windows(2).all(|pair| pair[0].x < pair[1].x));

        let click_item = |app: &mut AxmolApp, shapes: &[_], letter, item| {
            let pos = row_action_center(shapes, "Sticks", letter);
            let menu = click_tree(&context, app, pos);
            click_tree(&context, app, label_bounds(&menu, item).unwrap().center())
        };
        for (letter, item, shown, command) in [
            ("H", "Hide Sticks", false, "> hide sticks, #1"),
            ("S", "Show Sticks", true, "> show sticks, #1"),
        ] {
            shapes = click_item(&mut app, &shapes, letter, item);
            assert_eq!(app.log.last().unwrap(), command);
            assert!(label_bounds(&shapes, "Sticks").is_some());
            assert!(app.object_tree.visible(1));
            for (file, view) in app.displayed_objects() {
                assert_eq!(view.style.sticks, file.node == 2 || shown);
                assert_eq!(view.style.spheres, file.node == 1);
            }
        }

        shapes = click_item(&mut app, &shapes, "C", "cyan");
        let cyan = crate::named_color("cyan").unwrap().map(f32::to_bits);
        for (file, view) in app.displayed_objects() {
            assert_eq!(
                view.style
                    .representation_color(Representation::Sticks)
                    .map(|rgb| rgb.map(f32::to_bits)),
                (file.node == 1).then_some(cyan)
            );
            assert!(
                view.style
                    .representation_color(Representation::Spheres)
                    .is_none()
            );
        }
        app.run_command("scene undo");
        assert!(app.displayed_objects().all(|(_, view)| {
            view.style
                .representation_color(Representation::Sticks)
                .is_none()
        }));

        shapes = click_item(&mut app, &shapes, "L", "Object name");
        assert!(app.object_tree.node(1).unwrap().label);
        assert!(!app.object_tree.node(2).unwrap().label);
        assert_eq!(app.loaded.as_ref().unwrap().node, 2);
        click_item(&mut app, &shapes, "A", "Representation settings…");
        assert_eq!(app.loaded.as_ref().unwrap().node, 1);
        assert!(matches!(
            app.sidebar_panel,
            Some(crate::SidebarPanel::Representation)
        ));
    }

    #[test]
    fn object_menus_dispatch_camera_display_and_color_commands() {
        let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        app.load_text(ATOM_CATEGORIES, ImportFormat::Pdb, "atoms.pdb");
        app.run_command("scene panel width 184");
        let context = egui::Context::default();
        draw_tree(&context, &mut app, Vec::new());
        let mut shapes = draw_tree(&context, &mut app, Vec::new());
        for (menu, label, command) in [
            ("A", "Zoom to", "zoom #1"),
            ("A", "Orient", "orient #1"),
            ("A", "Center on", "center #1"),
            ("H", "Hydrogens", "hide hydrogens, #1"),
            ("H", "Water", "hide water, #1"),
            ("S", "Spheres", "show spheres, #1"),
            ("C", "cyan", "color cyan, #1"),
            ("H", "Everything", "hide everything, #1"),
        ] {
            let action = label_bounds(&shapes, menu).unwrap().center();
            shapes = click_tree(&context, &mut app, action);
            if menu == "A" {
                assert!(label_bounds(&shapes, "Hydrogens").is_none());
                assert!(label_bounds(&shapes, "Water").is_none());
            }
            let item = label_bounds(&shapes, label).unwrap().center();
            shapes = click_tree(&context, &mut app, item);
            assert_eq!(app.log.last().unwrap(), &format!("> {command}"));
        }
        assert_eq!(
            app.mol.as_ref().unwrap().visible,
            [true, false, false, false]
        );
        assert!(app.object_tree.visible(1));
        assert!(!app.style.spheres);
        app.run_command("scene undo");
        assert!(app.style.spheres);
        app.run_command("scene undo");
        app.run_command("scene undo");
        app.run_command("scene undo");
        assert_eq!(
            app.mol.as_ref().unwrap().visible,
            [true, false, true, false]
        );
    }

    #[test]
    fn hide_everything_is_scoped_and_undo_restores_the_same_representations() {
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
        app.load_text(ATOM_CATEGORIES, ImportFormat::Pdb, "atoms.pdb");
        app.append_result(
            import_text(ImportFormat::Pdb, ATOM_CATEGORIES).unwrap(),
            "second.pdb".into(),
        )
        .unwrap();
        for command in [
            "show lines, #1",
            "show spheres, #2",
            "label residues, #1",
            "color cyan, #2",
        ] {
            app.run_command(command);
        }
        let first = &app.other_objects[0];
        let before = Representation::ALL.map(|kind| first.style.representation(kind));
        app.run_command("hide everything, #1");
        assert!(app.object_tree.visible(1));
        assert!(app.object_tree.node(1).unwrap().labels_hidden);
        assert!(
            Representation::ALL
                .into_iter()
                .all(|kind| !app.other_objects[0].style.representation(kind))
        );
        assert!(app.style.spheres);
        app.run_command("scene undo");
        assert_eq!(
            Representation::ALL.map(|kind| app.other_objects[0].style.representation(kind)),
            before
        );
        assert!(!app.object_tree.node(1).unwrap().labels_hidden);
        app.run_command("scene redo");
        app.run_command("show labels, #1");
        assert_eq!(
            app.object_tree.node(1).unwrap().label_content,
            Some(LabelContent::Residues)
        );
        assert!(!app.object_tree.node(1).unwrap().labels_hidden);

        app.run_command("select name H1 and resn LIG");
        app.run_command("hide hydrogens, sele");
        assert_eq!(app.mol.as_ref().unwrap().visible, [true, false, true, true]);
        app.run_command("scene undo");
        app.run_command("label atom-name, sele");
        app.run_command("hide everything, sele");
        let molecule = app.mol.as_ref().unwrap();
        assert!(!molecule.representation_at(&app.style, Representation::Spheres, 1));
        assert!(molecule.representation_at(&app.style, Representation::Spheres, 0));
        let atom = app.selected_atoms()[0];
        assert!(app.saved_selection.label(atom).unwrap().hidden);
        app.run_command("scene undo");
        assert!(!app.saved_selection.label(atom).unwrap().hidden);
        assert!(app.mol.as_ref().unwrap().representation_at(
            &app.style,
            Representation::Spheres,
            1
        ));

        app.run_command("show lines, #1");
        app.run_command("scene group Comparison");
        app.run_command("scene move 1 3");
        app.run_command("scene move 2 3");
        app.run_command("hide everything, Comparison");
        assert!(app.object_tree.visible(3));
        assert!(!app.style.spheres);
        assert!(!app.other_objects[0].style.lines);
        app.run_command("scene undo");
        assert!(app.style.spheres);
        assert!(app.other_objects[0].style.lines);
    }

    #[test]
    fn display_all_changes_both_objects_and_undo_restores_labels_and_representations() {
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
        app.load_text(ATOM_CATEGORIES, ImportFormat::Pdb, "first.pdb");
        app.append_result(
            import_text(ImportFormat::Pdb, ATOM_CATEGORIES).unwrap(),
            "second.pdb".into(),
        )
        .unwrap();
        app.run_command("show lines, all");
        app.run_command("hide lines");
        assert!(!app.style.lines);
        assert!(app.other_objects[0].style.lines);
        app.run_command("show lines, all");
        app.run_command("label residues, #1");
        app.run_command("label residues, #2");
        app.run_command("hide lines, all");
        assert!(!app.style.lines);
        assert!(!app.other_objects[0].style.lines);
        app.run_command("show lines, all");
        app.run_command("hide labels, all");
        assert!(app.object_tree.node(1).unwrap().labels_hidden);
        assert!(app.object_tree.node(2).unwrap().labels_hidden);
        app.run_command("show labels, all");
        app.run_command("hide hydrogens, all");
        for (_, object) in app.displayed_objects() {
            assert_eq!(object.molecule.visible, [true, false, true, false]);
        }
        app.run_command("hide everything, all");
        for (file, object) in app.displayed_objects() {
            assert!(app.object_tree.visible(file.node));
            assert!(!object.style.lines);
            assert!(app.object_tree.node(file.node).unwrap().labels_hidden);
        }
        app.run_command("scene undo");
        for (file, object) in app.displayed_objects() {
            assert!(object.style.lines);
            assert!(!app.object_tree.node(file.node).unwrap().labels_hidden);
        }
    }

    #[test]
    fn display_named_selections_use_saved_atoms_without_replacing_the_current_selection() {
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
        app.load_text(ATOM_CATEGORIES, ImportFormat::Pdb, "first.pdb");
        app.append_result(
            import_text(ImportFormat::Pdb, ATOM_CATEGORIES).unwrap(),
            "second.pdb".into(),
        )
        .unwrap();
        for command in [
            "show lines, all",
            "select sele, all",
            "label atom-name, sele",
            "select sele, name H1 and resn LIG",
            "sele save pocket",
            "select local, object second.pdb and name H1 and resn LIG",
            "select sele, not name H1",
        ] {
            app.run_command(command);
        }
        let picked = app.selected_atoms();
        let pocket = app.saved_selection.saved["pocket"].clone();
        assert_eq!(pocket.len(), 2);

        app.run_command("hide lines, local");
        for (file, view) in app.displayed_objects() {
            assert_eq!(
                view.molecule
                    .representation_at(view.style, Representation::Lines, 1),
                file.node == 1,
            );
        }
        app.run_command("scene undo");
        app.run_command("hide lines, pocket");
        for (_, view) in app.displayed_objects() {
            assert!(
                !view
                    .molecule
                    .representation_at(view.style, Representation::Lines, 1)
            );
        }
        app.run_command("scene undo");
        app.run_command("hide labels, local");
        for &atom in &pocket {
            assert_eq!(
                app.saved_selection.label(atom).unwrap().hidden,
                atom.source == 2
            );
        }
        app.run_command("show labels, local");
        app.run_command("hide labels, \"POCKET\"");
        assert!(
            pocket
                .iter()
                .all(|&atom| app.saved_selection.label(atom).unwrap().hidden)
        );
        app.run_command("show labels, pocket");
        app.run_command("hide everything, pocket");
        for (_, view) in app.displayed_objects() {
            assert!(
                view.molecule
                    .representation_at(view.style, Representation::Lines, 0)
            );
            assert!(
                !view
                    .molecule
                    .representation_at(view.style, Representation::Lines, 1)
            );
        }
        assert!(
            pocket
                .iter()
                .all(|&atom| app.saved_selection.label(atom).unwrap().hidden)
        );
        assert!(
            picked
                .iter()
                .all(|&atom| !app.saved_selection.label(atom).unwrap().hidden)
        );
        app.run_command("scene undo");
        for (_, view) in app.displayed_objects() {
            assert!(
                view.molecule
                    .representation_at(view.style, Representation::Lines, 1)
            );
        }
        assert!(
            pocket
                .iter()
                .all(|&atom| !app.saved_selection.label(atom).unwrap().hidden)
        );
        app.run_command("scene redo");
        assert!(
            pocket
                .iter()
                .all(|&atom| app.saved_selection.label(atom).unwrap().hidden)
        );
        assert_eq!(app.selected_atoms(), picked);
    }

    #[test]
    fn named_selection_menus_target_saved_atoms_without_changing_current_selection() {
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
        app.load_text(ATOM_CATEGORIES, ImportFormat::Pdb, "first.pdb");
        app.append_result(
            import_text(ImportFormat::Pdb, ATOM_CATEGORIES).unwrap(),
            "second.pdb".into(),
        )
        .unwrap();
        for command in [
            "scene panel width 184",
            "hide everything, all",
            "show lines, all",
            "select sele, all",
            "label atom-name, sele",
            "select pocket, resn LIG",
            "select (name O)",
        ] {
            app.run_command(command);
        }
        let picked = app.selected_atoms();
        let pocket = app.saved_selection.saved["pocket"].clone();
        assert_eq!(pocket.len(), 4);
        let context = egui::Context::default();
        draw_tree(&context, &mut app, Vec::new());
        let mut shapes = draw_tree(&context, &mut app, Vec::new());
        let action = |shapes: &[egui::epaint::ClippedShape], letter| {
            row_action_center(shapes, "pocket", letter)
        };
        let buttons = ["A", "S", "H", "L", "C"].map(|letter| action(&shapes, letter));
        assert!(buttons.windows(2).all(|pair| pair[0].x < pair[1].x));
        for (menu, item, command) in [
            ("A", "Zoom to", "zoom \"pocket\""),
            ("A", "Orient", "orient \"pocket\""),
            ("A", "Center on", "center \"pocket\""),
            ("L", "Residues", "label residues, \"pocket\""),
            ("H", "Labels", "hide labels, \"pocket\""),
            ("S", "Labels", "show labels, \"pocket\""),
            ("C", "cyan", "color cyan, \"pocket\""),
            ("H", "Hydrogens", "hide hydrogens, \"pocket\""),
            ("S", "Hydrogens", "show hydrogens, \"pocket\""),
            ("H", "Everything", "hide everything, \"pocket\""),
            ("S", "Spheres", "show spheres, \"pocket\""),
            ("L", "Clear labels", "label clear, \"pocket\""),
        ] {
            let button = action(&shapes, menu);
            shapes = click_tree(&context, &mut app, button);
            let button = label_bounds_last(&shapes, item).unwrap().center();
            shapes = click_tree(&context, &mut app, button);
            assert_eq!(app.log.last().unwrap(), &format!("> {command}"));
            assert_eq!(app.selected_atoms(), picked);
            assert_eq!(app.saved_selection.saved["pocket"], pocket);
            if item == "Hydrogens" {
                for (_, view) in app.displayed_objects() {
                    assert_eq!(view.molecule.visible, [true, menu == "S", true, true]);
                }
            }
            if item == "Residues" {
                assert!(pocket.iter().all(|&atom| {
                    app.saved_selection.label(atom).unwrap().content
                        == AtomLabelContent::Field(LabelContent::Residues)
                }));
            }
        }
        assert_ligand_menu_display(&app);
        assert!(
            pocket
                .iter()
                .all(|&atom| app.saved_selection.label(atom).is_none())
        );
        assert!(
            picked
                .iter()
                .all(|&atom| !app.saved_selection.label(atom).unwrap().hidden)
        );
        app.run_command("scene undo");
        assert!(
            pocket
                .iter()
                .all(|&atom| app.saved_selection.label(atom).unwrap().hidden)
        );
        app.run_command("scene redo");
        assert!(
            pocket
                .iter()
                .all(|&atom| app.saved_selection.label(atom).is_none())
        );

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("selection-menus.axmol");
        app.run_command(&format!("save_session \"{}\"", path.display()));
        assert!(path.is_file());
        app.run_command("remove");
        assert!(app.saved_selection.saved.is_empty());
        app.run_command(&format!("open_session \"{}\"", path.display()));
        app.wait_for_imports();
        let shapes = draw_tree(&context, &mut app, Vec::new());
        for letter in ["A", "S", "H", "L", "C"] {
            action(&shapes, letter);
        }
        assert_eq!(app.named_selection_masks("pocket").unwrap().len(), 2);
        assert_eq!(app.selection_count(), 2);
        assert_ligand_menu_display(&app);
    }

    #[test]
    fn named_selection_from_expression_appears_in_objects_and_colors_exact_members() {
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
        app.load_text(ATOM_CATEGORIES, ImportFormat::Pdb, "first.pdb");
        app.append_result(
            import_text(ImportFormat::Pdb, ATOM_CATEGORIES).unwrap(),
            "second.pdb".into(),
        )
        .unwrap();
        app.run_command("select pocket, name H1 and resn LIG");
        app.run_command("select (name O)");
        let picked = app.selected_atoms();
        let context = egui::Context::default();
        draw_tree(&context, &mut app, Vec::new());
        let shapes = draw_tree(&context, &mut app, Vec::new());
        assert!(label_bounds(&shapes, "pocket").is_some());
        app.run_command("color cyan, pocket");
        let cyan = crate::named_color("cyan").unwrap().map(f32::to_bits);
        for (_, view) in app.displayed_objects() {
            assert_eq!(view.molecule.color[1].map(f32::to_bits), cyan);
            assert_ne!(view.molecule.color[0].map(f32::to_bits), cyan);
        }
        assert_eq!(app.selected_atoms(), picked);
        app.run_command("scene undo");
        for (_, view) in app.displayed_objects() {
            assert_ne!(view.molecule.color[1].map(f32::to_bits), cyan);
        }
        app.run_command("scene undo");
        assert!(!app.saved_selection.saved.contains_key("pocket"));
        app.run_command("scene redo");
        assert_eq!(app.saved_selection.saved["pocket"].len(), 2);
    }

    #[test]
    fn action_menu_removes_atoms_and_deletes_definitions_or_everything_with_echo_and_undo() {
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
        app.load_text(ATOM_CATEGORIES, ImportFormat::Pdb, "atoms.pdb");
        let context = egui::Context::default();
        context.all_styles_mut(|style| style.animation_time = 0.0);
        let invoke = |app: &mut AxmolApp, row, action| {
            draw_tree(&context, app, Vec::new());
            let shapes = draw_tree(&context, app, Vec::new());
            let position = row_action_center(&shapes, row, "A");
            let shapes = click_tree(&context, app, position);
            let position = label_bounds(&shapes, action).unwrap().center();
            click_tree(&context, app, position);
        };
        for (action, expression) in [("Remove waters", "solvent"), ("Remove hydrogens", "hydro")] {
            invoke(&mut app, "atoms.pdb", action);
            assert_eq!(app.mol.as_ref().unwrap().atoms.len(), 2, "{:?}", app.log);
            assert!(app.log.contains(&format!("> remove {expression}, #1")));
            app.run_command("undo");
            assert_eq!(app.mol.as_ref().unwrap().atoms.len(), 4);
        }
        app.run_command("select pocket, resn LIG");
        invoke(&mut app, "pocket", "Delete selection");
        assert!(!app.saved_selection.saved.contains_key("pocket"));
        assert_eq!(app.mol.as_ref().unwrap().atoms.len(), 4);
        app.run_command("undo");
        app.run_command("select sele, all");
        invoke(&mut app, "all", "Delete selections");
        assert!(app.saved_selection.saved.is_empty());
        assert_eq!(app.selection_count(), 0);
        assert!(app.log.contains(&"> delete selections".into()));
        app.run_command("undo");
        assert_eq!(app.selection_count(), 4);
        invoke(&mut app, "all", "Delete everything");
        assert!(app.document.objects().is_empty());
        assert!(app.log.contains(&"> delete all".into()));
        app.run_command("undo");
        assert_eq!(app.mol.as_ref().unwrap().atoms.len(), 4);
        invoke(&mut app, "pocket", "Remove selected atoms");
        assert_eq!(app.mol.as_ref().unwrap().atoms.len(), 2);
        app.run_command("undo");
        assert_eq!(app.mol.as_ref().unwrap().atoms.len(), 4);
    }

    pub(crate) fn draw_tree(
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
        let mut output = context.run_ui(input, |ui| {
            app.draw_object_panel(ui);
        });
        output.textures_delta.clear();
        output.shapes
    }

    pub(crate) fn click_tree(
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
            let mut output = context.run_ui(input, |ui| {
                app.draw_object_panel(ui);
            });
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
