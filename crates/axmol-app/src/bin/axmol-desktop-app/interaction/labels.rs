//! Desktop molecular labels use the current frame and stable topology identities.

mod command;
mod expression;

pub(crate) use command::{LABEL_HELP_TOPICS, LabelAction, LabelCommand};

use std::{
    borrow::Cow,
    collections::{BTreeMap, HashSet},
};

use axmol_core::{CoordinateFrame, Topology};
use serde::{Deserialize, Serialize};

use crate::{
    AxmolApp, LoadedFile, Molecule, object_panel::paint_label, object_tree::LabelStyle,
    saved_selection::AtomLabelContent, scene::AtomView,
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
}

#[derive(Clone, Copy)]
struct LabelData<'a> {
    molecule: &'a Molecule,
    topology: &'a Topology,
    frame: &'a CoordinateFrame,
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

    fn paint_atoms(
        &self,
        data: LabelData<'_>,
        content: LabelContent,
        style: LabelStyle,
        slots: &(impl Iterator<Item = usize> + Clone),
    ) {
        let LabelData {
            molecule,
            topology,
            frame,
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
            match content {
                LabelContent::Residues if !seen_residues.insert(atom.residue_key) => continue,
                LabelContent::Chains => {
                    let Some(residue) = topology.residue(atom.residue_key) else {
                        continue;
                    };
                    if !seen_chains.insert(residue.chain()) {
                        continue;
                    }
                }
                _ => {}
            }
            let Some(text) = content.text(atom, slot, topology, frame) else {
                continue;
            };
            paint_label(self.painter, point, &text, style, 11.0, 1.0);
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
        let topology = file.result.structures().get(file.active?.0)?.topology();
        let (key, _) = file.identity()?;
        Some(LabelData {
            molecule,
            topology,
            frame: self.document.object(key).ok()?.frame(),
        })
    }

    pub(crate) fn paint_scene_labels(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        pixel_size: [f32; 2],
        scale: f32,
    ) {
        let Some(active) = self.mol.as_ref() else {
            return;
        };
        let viewport = LabelViewport {
            painter,
            rect,
            pixel_size,
            scale,
            camera: &self.cam,
            center: active.center,
        };
        for (file, object) in self.visible_objects() {
            let Ok(node) = self.object_tree.node(file.node) else {
                continue;
            };
            if node.label
                && !node.labels_hidden
                && let Some(anchor) = viewport.project(object.molecule.center)
            {
                paint_label(painter, anchor, &node.name, node.label_style, 12.0, 2.0);
            }
            let object_content = node.label_content.filter(|_| !node.labels_hidden);
            let Some((record, _)) = file.active else {
                continue;
            };
            let atom_labels = self.saved_selection.labels.get(&(file.node, record));
            if object_content.is_none() && atom_labels.is_none() {
                continue;
            }
            let Some(data) = self.label_data(file, object.molecule) else {
                continue;
            };
            if let Some(content) = object_content {
                viewport.paint_atoms(
                    data,
                    content,
                    node.label_style,
                    &(0..data.molecule.atoms.len()),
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
                            let atom = &data.molecule.atoms[slot.get()];
                            if atom.present
                                && data.molecule.visible[slot.get()]
                                && let Some(point) = viewport.project(atom.pos)
                            {
                                paint_label(painter, point, text, node.label_style, 11.0, 1.0);
                            }
                        }
                    }
                }
            }
            for (content, mut slots) in by_content {
                slots.sort_unstable();
                viewport.paint_atoms(data, content, node.label_style, &slots.into_iter());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
