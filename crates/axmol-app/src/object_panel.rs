//! Docked scene controls and the shared desktop scene commands.

use std::collections::{HashSet, VecDeque};

use crate::{
    AxmolApp, Color, Command, LoadedFile, Molecule, Representation, Selection, Style,
    object_tree::{Node, NodeId, ObjectTree, Palette},
    representation::Backbone,
    selection_ui::PickMode,
    view_edit::scoped_representation_mask,
};

const HELP: &[&str] = &[
    "scene list / scene panel show|hide|width POINTS / scene expand ID / scene collapse ID",
    "scene group NAME / scene rename ID NAME / scene ungroup ID",
    "scene move ID GROUP|root / scene before ID SIBLING / scene focus ID",
    "scene show ID / scene hide ID / scene fit",
    "scene color ID COLOR   named color, RGB (0..1), element or chain",
    "scene repr ID show|hide sticks|spheres|lines|cartoon|ribbon|putty|water_dots",
    "scene label ID show|hide   display object names in the viewport",
    "scene undo   undo the last scene edit",
];
const ACTION_WIDTH: f32 = 15.0;
const ROW_HEIGHT: f32 = 17.0;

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
    Visibility(NodeId, bool),
    Label(NodeId, bool),
    Color(NodeId, Palette),
    Representation(NodeId, Representation, bool),
    Fit,
    Undo,
}

impl<'a> SceneCommand<'a> {
    pub(super) fn console_text(self) -> String {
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
            Self::Visibility(id, show) => format!("{} {id}", show_hide(show)),
            Self::Label(id, show) => format!("label {id} {}", show_hide(show)),
            Self::Color(id, palette) => format!("color {id} {}", palette_text(palette)),
            Self::Representation(id, kind, show) => {
                format!("repr {id} {} {}", show_hide(show), kind.name())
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
            "label" => Self::Label(id, display_flag(rest)?),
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
            "focus" if rest.is_empty() => Self::Focus(id),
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

struct ScenePatch {
    tree: Option<ObjectTree>,
    objects: Vec<ObjectPatch>,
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
        tree + self
            .objects
            .iter()
            .map(|patch| match patch {
                ObjectPatch::Color {
                    colors, explicit, ..
                } => colors.len() * std::mem::size_of::<[f32; 3]>() + explicit.len(),
                ObjectPatch::Representation { mask, .. } => mask.as_ref().map_or(0, Vec::len),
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
        self.object_tree = tree;
        self.scene_history = SceneHistory::default();
        self.object_panel.collapsed.clear();
        self.object_panel.name_edit = None;
        self.sele.highlight = true;
        self.sele.labels = false;
    }

    pub(super) fn scene_help(&mut self) {
        for line in HELP {
            self.say(*line);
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
            S::Fit => {
                self.fit_scene();
                self.dirty = true;
            }
            S::Undo => self.undo_scene()?,
            S::Color(id, palette) => self.change_scene_objects(id, Some(palette), None)?,
            S::Representation(id, kind, show) => {
                self.change_scene_objects(id, None, Some((kind, show)))?;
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
            _ => return Err("invalid scene tree edit".into()),
        }
        if next != self.object_tree {
            let previous = std::mem::replace(&mut self.object_tree, next);
            self.record_scene_patch(ScenePatch {
                tree: Some(previous),
                objects: Vec::new(),
            });
            if !matches!(command, SceneCommand::Label(..)) {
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
                tree: None,
                objects: patches,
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
                tree: None,
                objects: patches,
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

    fn undo_scene(&mut self) -> Result<(), String> {
        let patch = self
            .scene_history
            .patches
            .pop_back()
            .ok_or("nothing to undo in the scene")?;
        self.scene_history.bytes -= patch.bytes();
        if let Some(mut previous) = patch.tree {
            // New imports are independent of tree edits and remain in the scene.
            previous.keep_new_sources(&self.object_tree);
            self.object_tree = previous;
        }
        for patch in patch.objects {
            let (id, edited, scoped) = match &patch {
                ObjectPatch::Color {
                    id, record, scoped, ..
                }
                | ObjectPatch::Representation {
                    id, record, scoped, ..
                } => (*id, *record, *scoped),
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
            }
        }
        self.invalidate_geometry();
        self.say("undid last scene edit");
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
                    "L" => label_menu(ui, "atom names", |show| {
                        self.submit(Command::Select(Selection::Labels(show)));
                    }),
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
            "L" => label_menu(ui, "names", |show| {
                self.submit(Command::Scene(SceneCommand::Label(node.id, show)));
            }),
            "C" => color_menu(ui, |palette| {
                self.submit(Command::Scene(SceneCommand::Color(node.id, palette)));
            }),
            _ => unreachable!(),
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

    pub(super) fn paint_object_labels(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        pixel_size: [f32; 2],
        scale: f32,
    ) {
        let Some(active) = self
            .mol
            .as_ref()
            .filter(|_| self.object_tree.nodes().iter().any(|node| node.label))
        else {
            return;
        };
        for (file, object) in self.displayed_objects() {
            let Ok(node) = self.object_tree.node(file.node) else {
                continue;
            };
            if !node.label || !self.object_tree.visible(node.id) {
                continue;
            }
            let [width, height] = pixel_size;
            if let Some(anchor) =
                self.cam
                    .project(object.molecule.center, active.center, width, height)
            {
                let anchor = rect.min + egui::vec2(anchor.x / scale, anchor.y / scale);
                let galley = painter.layout_no_wrap(
                    node.name.clone(),
                    egui::FontId::proportional(12.0),
                    egui::Color32::WHITE,
                );
                let position = egui::Align2::CENTER_BOTTOM
                    .anchor_size(anchor, galley.size())
                    .min;
                painter.rect_filled(
                    egui::Rect::from_min_size(position, galley.size()).expand(2.0),
                    2.0,
                    egui::Color32::from_black_alpha(200),
                );
                painter.galley(position, galley, egui::Color32::WHITE);
            }
        }
    }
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

fn label_menu(ui: &mut egui::Ui, subject: &str, mut action: impl FnMut(bool)) {
    for (label, show) in [("Show", true), ("Hide", false)] {
        if ui.button(format!("{label} {subject}")).clicked() {
            action(show);
            ui.close();
        }
    }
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

    #[test]
    fn compact_row_actions_fit_and_dispatch_at_the_minimum_width() {
        let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        app.run_command("scene rename 1 RootObject");
        app.run_command("scene panel width 184");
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
        let locate = |shapes: &[egui::epaint::ClippedShape], name| {
            shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == name => {
                    let bounds = text.visual_bounding_rect();
                    assert!(shape.clip_rect.contains_rect(bounds), "clipped {name}");
                    Some(bounds)
                }
                _ => None,
            })
        };
        let click = |app: &mut AxmolApp, pos| {
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            draw(app, vec![egui::Event::PointerMoved(pos), button(true)]);
            draw(app, vec![button(false)]);
            draw(app, Vec::new())
        };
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
