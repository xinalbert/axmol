//! Desktop molecular labels use the current frame and stable topology identities.

mod command;
mod expression;
mod placement;

pub(crate) use command::{LABEL_HELP_TOPICS, LabelAction, LabelCommand};
pub(crate) use placement::{LabelKind, LabelSite, LabelTarget, valid_offset};
use placement::{LabelMove, OFFSET_LIMIT};

use std::{
    borrow::Cow,
    collections::{BTreeMap, HashSet},
};

use axmol_core::{CoordinateFrame, Topology};
use serde::{Deserialize, Serialize};

use crate::{
    AxmolApp, LoadedFile, Molecule,
    object_tree::{LabelFont, LabelStyle, NodeId},
    saved_selection::AtomLabelContent,
    scene::AtomView,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum LabelContent {
    Residues,
    Chains,
    AtomName,
    Element,
    ResidueName,
    ResidueCode,
    ResidueId,
    ChainId,
    BFactor,
    Occupancy,
    VdwRadius,
    AtomId,
    AtomIndex,
}

impl LabelContent {
    pub const OPTIONS: [(Self, &'static str, &'static str); 13] = [
        (Self::Residues, "residues", "Residues"),
        (Self::Chains, "chains", "Chains"),
        (Self::AtomName, "atom-name", "Atom name"),
        (Self::Element, "element", "Element symbol"),
        (Self::ResidueName, "residue-name", "Residue name"),
        (Self::ResidueCode, "residue-code", "One-letter residue code"),
        (Self::ResidueId, "residue-id", "Residue identifier"),
        (Self::ChainId, "chain-id", "Chain identifier"),
        (Self::BFactor, "b-factor", "B-factor"),
        (Self::Occupancy, "occupancy", "Occupancy"),
        (Self::VdwRadius, "vdw-radius", "van der Waals radius"),
        (Self::AtomId, "atom-id", "Source atom ID"),
        (Self::AtomIndex, "atom-index", "Atom index"),
    ];

    pub fn parse(text: &str) -> Option<Self> {
        Self::OPTIONS
            .into_iter()
            .find_map(|(content, token, _)| text.eq_ignore_ascii_case(token).then_some(content))
    }

    pub fn name(self) -> &'static str {
        Self::OPTIONS
            .into_iter()
            .find_map(|(content, token, _)| (self == content).then_some(token))
            .expect("all label content has a command name")
    }

    fn text<'a>(
        self,
        atom: &'a AtomView,
        slot: usize,
        topology: &'a Topology,
        frame: &'a CoordinateFrame,
    ) -> Option<Cow<'a, str>> {
        let text = match self {
            Self::AtomName => Cow::Borrowed(atom.name.as_str()),
            Self::Element => Cow::Borrowed(atom.symbol.as_str()),
            Self::ResidueName => Cow::Borrowed(atom.residue_name.as_str()),
            Self::ResidueCode => {
                Cow::Borrowed(crate::sequence_panel::residue_code(&atom.residue_name)?)
            }
            Self::Chains | Self::ChainId => Cow::Borrowed(atom.chain_id.as_str()),
            Self::Residues | Self::ResidueId => {
                let residue = topology.residue(atom.residue_key)?;
                let id = residue.auth_sequence().or(residue.label_sequence());
                let insertion = residue.insertion_code().unwrap_or("");
                match (self, id) {
                    (Self::Residues, Some(id)) => {
                        format!("{}-{}{insertion}", residue.name(), id.raw()).into()
                    }
                    (Self::Residues, None) => Cow::Borrowed(residue.name()),
                    (_, Some(id)) if insertion.is_empty() => Cow::Borrowed(id.raw()),
                    (_, Some(id)) => format!("{}{insertion}", id.raw()).into(),
                    (_, None) => return None,
                }
            }
            Self::BFactor | Self::Occupancy => {
                let key = topology.atoms().get(slot)?.key();
                let index = topology.atom_index(key)?;
                let value = if self == Self::BFactor {
                    frame.b_factor(index)?
                } else {
                    frame.occupancy(index)?
                };
                format!("{value:.2}").into()
            }
            Self::VdwRadius => format!("{:.2}", atom.vdw).into(),
            Self::AtomId => {
                let ids = topology.atoms().get(slot)?.source_ids();
                match (ids.serial, ids.file_atom_id.as_deref()) {
                    (Some(serial), _) => serial.to_string().into(),
                    (_, Some(id)) => Cow::Borrowed(id),
                    _ => return None,
                }
            }
            Self::AtomIndex => (slot + 1).to_string().into(),
        };
        (!text.trim().is_empty()).then_some(text)
    }

    pub(crate) fn grouped(self) -> bool {
        matches!(self, Self::Residues | Self::Chains)
    }
}

struct LabelViewport<'a> {
    painter: &'a egui::Painter,
    rect: egui::Rect,
    pixel_size: [f32; 2],
    scale: f32,
    camera: &'a crate::scene::Camera,
    center: [f32; 3],
    app: &'a AxmolApp,
    visit: &'a mut dyn FnMut(LabelTarget, LabelLayout),
}

#[derive(Clone, Copy)]
struct LabelData<'a> {
    molecule: &'a Molecule,
    topology: &'a Topology,
    frame: &'a CoordinateFrame,
    source: NodeId,
    record: usize,
}

struct LabelLayout {
    anchor: egui::Pos2,
    position: egui::Pos2,
    bounds: egui::Rect,
    galley: std::sync::Arc<egui::Galley>,
    color: egui::Color32,
    style: LabelStyle,
}

impl LabelLayout {
    fn paint(self, painter: &egui::Painter) {
        if self.style.leader {
            let endpoint = self.anchor.clamp(self.bounds.min, self.bounds.max);
            if self.anchor != endpoint {
                painter.line_segment(
                    [self.anchor, endpoint],
                    egui::Stroke::new(
                        self.style.leader_width,
                        crate::color_input::to_color32(self.style.leader_color),
                    ),
                );
            }
        }
        if let Some(rgb) = self.style.background {
            painter.rect_filled(self.bounds, 2.0, crate::color_input::to_color32(rgb));
        }
        painter.galley(self.position, self.galley, self.color);
    }
}

pub(crate) struct LabelDrag {
    target: LabelTarget,
    origin: egui::Pos2,
    initial: [f32; 2],
    offset: [f32; 2],
    moved: bool,
}

impl LabelViewport<'_> {
    fn project(&self, position: [f32; 3]) -> Option<egui::Pos2> {
        let [w, h] = self.pixel_size;
        let point = self.camera.project(position, self.center, w, h)?;
        let point = self.rect.min + egui::vec2(point.x / self.scale, point.y / self.scale);
        self.rect
            .intersect(self.painter.clip_rect())
            .contains(point)
            .then_some(point)
    }

    fn label(&mut self, target: LabelTarget, anchor: egui::Pos2, text: &str, style: LabelStyle) {
        let (default_size, padding) = if target.member.is_some() {
            (11.0, 1.0)
        } else {
            (12.0, 2.0)
        };
        let size = style.size.unwrap_or(default_size);
        let font = match style.font {
            LabelFont::Sans => egui::FontId::proportional(size),
            LabelFont::Monospace => egui::FontId::monospace(size),
        };
        let color = crate::color_input::to_color32(style.color);
        let galley = self.painter.layout_no_wrap(text.to_owned(), font, color);
        let offset = self
            .app
            .label_drag
            .as_ref()
            .filter(|drag| drag.target == target)
            .map_or_else(|| self.app.label_offset(target), |drag| drag.offset);
        let [x, y] = style.offset;
        let gap = if style.leader { 12.0 } else { 0.0 };
        let position = egui::Align2::CENTER_BOTTOM
            .anchor_size(
                anchor + egui::vec2(x + offset[0], y + offset[1] - gap),
                galley.size(),
            )
            .min;
        let bounds = egui::Rect::from_min_size(position, galley.size()).expand(padding);
        (self.visit)(
            target,
            LabelLayout {
                anchor,
                position,
                bounds,
                galley,
                color,
                style,
            },
        );
    }

    fn visit_atoms(
        &mut self,
        data: LabelData<'_>,
        content: LabelContent,
        style: LabelStyle,
        slots: &(impl Iterator<Item = usize> + Clone),
        selection: bool,
    ) {
        let LabelData {
            molecule,
            topology,
            frame,
            source,
            record,
        } = data;
        let candidates = |preferred| {
            slots
                .clone()
                .map(|slot| (slot, &molecule.atoms[slot]))
                .filter(move |&(slot, atom)| {
                    atom.present
                        && molecule.visible[slot]
                        && (!content.grouped() || preferred_anchor(atom) == preferred)
                })
        };
        let mut seen_residues = HashSet::new();
        let mut seen_chains = HashSet::new();
        let fallback = content.grouped().then(|| candidates(false));
        for (slot, atom) in candidates(true).chain(fallback.into_iter().flatten()) {
            let Some(point) = self.project(atom.pos) else {
                continue;
            };
            let site = match content {
                LabelContent::Residues if !seen_residues.insert(atom.residue_key) => continue,
                LabelContent::Residues => LabelSite::Residue(atom.residue_key),
                LabelContent::Chains => {
                    let Some(residue) = topology.residue(atom.residue_key) else {
                        continue;
                    };
                    if !seen_chains.insert(residue.chain()) {
                        continue;
                    }
                    LabelSite::Chain(residue.chain())
                }
                _ => LabelSite::Atom(topology.atoms()[slot].key()),
            };
            let Some(text) = content.text(atom, slot, topology, frame) else {
                continue;
            };
            self.label(
                LabelTarget {
                    source,
                    member: Some((record, selection, site)),
                },
                point,
                &text,
                style,
            );
        }
    }
}

fn preferred_anchor(atom: &AtomView) -> bool {
    atom.z == 6 && matches!(atom.name.as_str(), "CA" | "C4'" | "C4*" | "C1'" | "C1*")
}

impl AxmolApp {
    fn label_data<'a>(
        &'a self,
        file: &'a LoadedFile,
        molecule: &'a Molecule,
    ) -> Option<LabelData<'a>> {
        let (record, _) = file.active?;
        let topology = file.result.structures().get(record)?.topology();
        let (key, _) = file.identity()?;
        Some(LabelData {
            molecule,
            topology,
            frame: self.document.object(key).ok()?.frame(),
            source: file.node,
            record,
        })
    }

    pub(crate) fn paint_scene_labels(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        pixel_size: [f32; 2],
        scale: f32,
    ) {
        self.paint_export_labels(painter, rect, pixel_size, scale, &self.cam);
    }

    pub(crate) fn paint_export_labels(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        pixel_size: [f32; 2],
        scale: f32,
        camera: &crate::Camera,
    ) {
        self.visit_scene_labels(painter, rect, pixel_size, scale, camera, |_, label| {
            label.paint(painter);
        });
    }

    fn visit_scene_labels(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        pixel_size: [f32; 2],
        scale: f32,
        camera: &crate::Camera,
        mut visit: impl FnMut(LabelTarget, LabelLayout),
    ) {
        let Some(active) = self.mol.as_ref() else {
            return;
        };
        let mut viewport = LabelViewport {
            painter,
            rect,
            pixel_size,
            scale,
            camera,
            center: active.center,
            app: self,
            visit: &mut visit,
        };
        for (file, object) in self.visible_objects() {
            let molecule = self
                .atom_drag
                .as_ref()
                .and_then(crate::atom_move::AtomDrag::preview)
                .and_then(|preview| preview.for_node(file.node))
                .map_or(object.molecule, |preview| {
                    preview.render_object(object).molecule
                });
            let Ok(node) = self.object_tree.node(file.node) else {
                continue;
            };
            if node.label
                && !node.labels_hidden
                && let Some(anchor) = viewport.project(molecule.center)
            {
                viewport.label(
                    LabelTarget {
                        source: file.node,
                        member: None,
                    },
                    anchor,
                    &node.name,
                    node.label_style,
                );
            }
            let object_content = node.label_content.filter(|_| !node.labels_hidden);
            let Some((record, _)) = file.active else {
                continue;
            };
            let atom_labels = self.saved_selection.labels.get(&(file.node, record));
            if object_content.is_none() && atom_labels.is_none() {
                continue;
            }
            let Some(data) = self.label_data(file, molecule) else {
                continue;
            };
            if let Some(content) = object_content {
                viewport.visit_atoms(
                    data,
                    content,
                    node.label_style,
                    &(0..data.molecule.atoms.len()),
                    false,
                );
            }
            let mut by_content = BTreeMap::<_, Vec<_>>::new();
            for (&atom, label) in atom_labels.into_iter().flatten() {
                if !label.hidden
                    && let Some(slot) = data.topology.atom_index(atom)
                {
                    match &label.content {
                        AtomLabelContent::Field(content) => by_content
                            .entry(*content)
                            .or_insert_with(Vec::new)
                            .push(slot.get()),
                        AtomLabelContent::Text { text } => {
                            let view_atom = &data.molecule.atoms[slot.get()];
                            if view_atom.present
                                && data.molecule.visible[slot.get()]
                                && let Some(point) = viewport.project(view_atom.pos)
                            {
                                viewport.label(
                                    LabelTarget {
                                        source: file.node,
                                        member: Some((record, true, LabelSite::Atom(atom))),
                                    },
                                    point,
                                    text,
                                    node.label_style,
                                );
                            }
                        }
                    }
                }
            }
            for (content, mut slots) in by_content {
                slots.sort_unstable();
                viewport.visit_atoms(data, content, node.label_style, &slots.into_iter(), true);
            }
        }
    }

    fn label_offset(&self, target: LabelTarget) -> [f32; 2] {
        self.saved_selection
            .label_offsets
            .get(&target)
            .copied()
            .unwrap_or_default()
    }

    pub(crate) fn begin_label_drag(
        &mut self,
        ui: &egui::Ui,
        rect: egui::Rect,
        visible: egui::Rect,
        size: [f32; 2],
        origin: egui::Pos2,
    ) {
        let mut hit = None;
        self.visit_scene_labels(
            &ui.painter().with_clip_rect(visible),
            rect,
            size,
            ui.pixels_per_point(),
            &self.cam,
            |target, label| {
                if label.bounds.contains(origin) {
                    hit = Some(target);
                }
            },
        );
        if let Some(target) = hit {
            let initial = self.label_offset(target);
            self.viewport_press = None;
            self.viewport.cancel_picks();
            self.label_drag = Some(LabelDrag {
                target,
                origin,
                initial,
                offset: initial,
                moved: false,
            });
        }
    }

    pub(crate) fn update_label_drag(&mut self, ui: &egui::Ui, response: &egui::Response) -> bool {
        let Some(mut drag) = self.label_drag.take() else {
            return false;
        };
        if ui.input(|input| !input.focused || input.key_pressed(egui::Key::Escape)) {
            return true;
        }
        let button = egui::PointerButton::Primary;
        drag.moved |= response.dragged_by(button);
        if drag.moved
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let delta = pointer - drag.origin;
            drag.offset = std::array::from_fn(|axis| {
                (drag.initial[axis] + delta[axis]).clamp(-OFFSET_LIMIT, OFFSET_LIMIT)
            });
        }
        if response.drag_stopped_by(button) {
            if drag.offset.map(f32::to_bits) != drag.initial.map(f32::to_bits) {
                self.submit(crate::Command::Label(LabelCommand::Move(LabelMove::new(
                    drag.target,
                    drag.offset,
                ))));
            }
        } else if response.is_pointer_button_down_on() {
            self.label_drag = Some(drag);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw(
        app: &mut AxmolApp,
        context: &egui::Context,
        events: Vec<egui::Event>,
    ) -> Vec<egui::epaint::ClippedShape> {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(500.0, 360.0),
            )),
            events,
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(2.0);
        let mut output = context.run_ui(input, |ui| app.draw_viewport(ui));
        output.textures_delta.clear();
        output.shapes
    }

    #[test]
    fn editing_ctrl_drag_moves_top_label_and_switches_connector_edge() {
        use egui::{Event, Modifiers, PointerButton};

        let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
        app.load_text(
            "1\nprobe\nC 0 0 0\n",
            axmol_io::ImportFormat::Xyz,
            "probe.xyz",
        );
        app.run_command("label element");
        app.run_command("select sele, all");
        app.run_command("label element, sele");
        app.run_command("label style line show");
        app.run_command("mouse editing");
        let ctx = egui::Context::default();
        let text_positions = |shapes: &[egui::epaint::ClippedShape]| {
            shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) => Some(text.pos),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let connectors = |shapes: &[egui::epaint::ClippedShape]| {
            shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::LineSegment { points, .. } => Some(*points),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let original = draw(&mut app, &ctx, Vec::new());
        let label = original
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.visual_bounding_rect().center()),
                _ => None,
            })
            .unwrap();
        let delta = egui::vec2(0.0, 64.0);
        let end = label + delta;
        let button = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::CTRL,
        };
        let gesture = |app: &mut AxmolApp| {
            draw(app, &ctx, vec![Event::PointerMoved(label)]);
            draw(app, &ctx, vec![button(label, true)]);
            draw(app, &ctx, vec![Event::PointerMoved(end)])
        };

        let preview = gesture(&mut app);
        let text = text_positions(&original);
        assert_eq!(text_positions(&preview), [text[0], text[1] + delta]);
        let lines = connectors(&preview);
        assert!(lines[0][1].y < lines[0][0].y);
        assert!(lines[1][1].y > lines[1][0].y);
        assert_eq!(lines[0][0], lines[1][0]);
        assert!(app.atom_drag.is_none() && app.saved_selection.label_offsets.is_empty());

        draw(
            &mut app,
            &ctx,
            vec![Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::CTRL,
            }],
        );
        let cancelled = draw(&mut app, &ctx, vec![button(end, false)]);
        assert_eq!(text_positions(&cancelled), text);
        assert!(app.saved_selection.label_offsets.is_empty());

        gesture(&mut app);
        let committed = draw(&mut app, &ctx, vec![button(end, false)]);
        assert_eq!(text_positions(&committed), [text[0], text[1] + delta]);
        let logged: Vec<_> = app
            .log
            .iter()
            .filter(|line| line.starts_with("> label move"))
            .cloned()
            .collect();
        assert_eq!(logged, ["> label move #1:1:0 selection-atom 0 64"]);
        app.run_command("undo");
        assert_eq!(text_positions(&draw(&mut app, &ctx, Vec::new())), text);
        app.run_command("redo");
        assert_eq!(app.saved_selection.label_offsets.len(), 1);
        app.run_command("undo");
        app.run_command(logged[0].trim_start_matches("> "));
        assert_eq!(
            text_positions(&draw(&mut app, &ctx, Vec::new())),
            [text[0], text[1] + delta]
        );
    }

    #[test]
    fn demo_labels_cover_all_protein_residues() {
        let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        app.run_command("hide water, #1");
        app.run_command("zoom #1");
        let ctx = egui::Context::default();
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 1000.0));
        let count_labels = |app: &AxmolApp| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    ..Default::default()
                },
                |ui| app.paint_scene_labels(ui.painter(), rect, [1000.0; 2], 1.0),
            );
            output.textures_delta.clear();
            output
                .shapes
                .iter()
                .filter(|shape| matches!(shape.shape, egui::Shape::Text(_)))
                .count()
        };
        app.run_command("label residues, #1");
        assert_eq!(count_labels(&app), 712);
        app.run_command("label clear, #1");
        app.run_command("select sele, polymer");
        app.run_command("label residues, sele");
        assert_eq!(count_labels(&app), 712);
    }

    #[test]
    fn labels_use_stable_groups_and_current_frame_properties() {
        let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        app.load_text(
            concat!(
                "MODEL        1\n",
                "ATOM      7  N   GLY A  10A     -2.000   0.000   0.000  1.00  7.00           N\n",
                "ATOM      8  CA  GLY A  10A     -1.000   0.000   0.000  0.75 18.00           C\n",
                "ATOM      9  CA  ALA A  11       2.000   0.000   0.000  1.00 19.00           C\n",
                "ATOM     10  CA  ALA B  11       4.000   0.000   0.000  1.00 19.00           C\n",
                "ENDMDL\nMODEL        2\n",
                "ATOM      7  N   GLY A  10A     -2.000   0.000   0.000  1.00  7.00           N\n",
                "ATOM      8  CA  GLY A  10A     -1.000   0.000   0.000  0.50 24.00           C\n",
                "ATOM      9  CA  ALA A  11       2.000   0.000   0.000  1.00 19.00           C\n",
                "ATOM     10  CA  ALA B  11       4.000   0.000   0.000  1.00 19.00           C\n",
                "ENDMDL\nEND\n"
            ),
            axmol_io::ImportFormat::Pdb,
            "labels.pdb",
        );
        let ctx = egui::Context::default();
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0));
        let text = |app: &AxmolApp| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    ..Default::default()
                },
                |ui| {
                    app.paint_scene_labels(ui.painter(), rect, [1000.0, 700.0], 1.0);
                },
            );
            output.textures_delta.clear();
            output
                .shapes
                .into_iter()
                .filter_map(|shape| match shape.shape {
                    egui::Shape::Text(shape) => Some(shape.galley.text().to_owned()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        app.run_command("scene label 1 by residues");
        assert_eq!(text(&app), ["GLY-10A", "ALA-11", "ALA-11"]);
        app.run_command("scene label 1 by chains");
        assert_eq!(text(&app), ["A", "B"]);
        app.run_command("scene label 1 clear");
        app.run_command("select sele, resi 10 and name CA");
        app.run_command("sele label by residue-code");
        assert_eq!(text(&app), ["G"]);
        app.run_command("sele label by atom-id");
        assert_eq!(text(&app), ["8"]);
        app.run_command("unselect");
        assert_eq!(text(&app), ["8"]);
        app.run_command("select name N");
        assert_eq!(text(&app), ["8"]);
        app.run_command("label element, sele");
        assert_eq!(text(&app), ["N", "8"]);
        app.run_command("label clear, sele");
        assert_eq!(text(&app), ["8"]);
        app.run_command("select sele, resi 10 and name CA");
        app.run_command("sele label by b-factor");
        assert_eq!(text(&app), ["18.00"]);
        app.activate_record(0, 1).unwrap();
        assert_eq!(text(&app), ["24.00"]);
        app.run_command("sele label by occupancy");
        assert_eq!(text(&app), ["0.50"]);
        app.run_command("scene hide 1");
        assert!(text(&app).is_empty());
    }
}
