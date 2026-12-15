//! Desktop navigation and sketch of coordinate-free molecular graph records.

use std::fmt::Write as _;

use axmol_io::{
    GRAPH_RECORD_LIMIT, GRAPH_TOTAL_ATOM_LIMIT, GraphAtom, GraphBondOrder, GraphFormat,
    MolecularGraphRecord,
};
use egui::{Align2, Color32, FontId, Rect, Stroke, Vec2, pos2, vec2};

use crate::{AxmolApp, command::Command, import_jobs::Mode};

pub(crate) const SMILES_HELP: &str = "open_smiles SMILES [TITLE]   load a 2D molecular graph";
pub(crate) const INCHI_HELP: &str = "open_inchi InChI [TITLE]   load a 2D molecular graph";
pub(crate) const HELP: &str = "graph [show|hide|record N|clear]   browse 2D molecular graphs";

#[derive(Clone, Copy)]
pub(crate) enum GraphCommand {
    Show,
    Hide,
    Record(usize),
    Clear,
}

impl GraphCommand {
    pub(crate) fn parse(arguments: &str) -> Result<Self, String> {
        let mut words = arguments.split_whitespace();
        match (words.next(), words.next(), words.next()) {
            (None | Some("show"), None, None) => Ok(Self::Show),
            (Some("hide"), None, None) => Ok(Self::Hide),
            (Some("clear"), None, None) => Ok(Self::Clear),
            (Some("record"), Some(index), None) => {
                index.parse().map(Self::Record).map_err(|_| HELP.into())
            }
            _ => Err(HELP.into()),
        }
    }

    pub(crate) fn console_text(self) -> String {
        match self {
            Self::Show => "graph show".into(),
            Self::Hide => "graph hide".into(),
            Self::Record(index) => format!("graph record {index}"),
            Self::Clear => "graph clear".into(),
        }
    }
}

#[derive(Default)]
pub(crate) struct GraphView {
    records: Vec<MolecularGraphRecord>,
    index: usize,
    pub(crate) visible: bool,
}

impl AxmolApp {
    pub(crate) fn paint_export_graph(&self, painter: &egui::Painter, rect: Rect) {
        if let Some(record) = self.graph_view.records.get(self.graph_view.index) {
            paint_graph(painter, rect, record);
        }
    }
    pub(crate) fn load_graphs(
        &mut self,
        mut records: Vec<MolecularGraphRecord>,
        format: GraphFormat,
        source: &str,
        mode: Mode,
    ) -> Result<(), String> {
        let view = &mut self.graph_view;
        let count = records.len();
        let atoms = records
            .iter()
            .map(|record| record.atoms.len())
            .sum::<usize>();
        match mode {
            Mode::Open => {
                view.records = records;
                view.index = 0;
            }
            Mode::Append => {
                let existing_atoms: usize =
                    view.records.iter().map(|record| record.atoms.len()).sum();
                if existing_atoms + atoms > GRAPH_TOTAL_ATOM_LIMIT
                    || view.records.len() + count > GRAPH_RECORD_LIMIT
                {
                    return Err("2D graph view is full; open a new file or use graph clear".into());
                }
                view.index = view.records.len();
                view.records.append(&mut records);
            }
        }
        view.visible = true;
        self.say(format!(
            "loaded {format} {source}: {count} molecular graph(s), {atoms} atoms"
        ));
        Ok(())
    }

    pub(crate) fn execute_graph(&mut self, command: GraphCommand) -> Result<(), String> {
        let view = &mut self.graph_view;
        match command {
            GraphCommand::Hide => view.visible = false,
            GraphCommand::Clear => *view = GraphView::default(),
            GraphCommand::Show | GraphCommand::Record(_) => {
                if view.records.is_empty() {
                    return Err("open a SMILES or InChI file first".into());
                }
                if let GraphCommand::Record(index) = command {
                    view.index = index
                        .checked_sub(1)
                        .filter(|&index| index < view.records.len())
                        .ok_or_else(|| {
                            format!("graph record must be between 1 and {}", view.records.len())
                        })?;
                }
                view.visible = true;
            }
        }
        Ok(())
    }

    pub(crate) fn draw_central_view(&mut self, ui: &mut egui::Ui) {
        let view = &self.graph_view;
        if !view.records.is_empty() {
            let mut action = None;
            ui.horizontal(|ui| {
                if ui.selectable_label(!view.visible, "3D Structure").clicked() {
                    action = Some(GraphCommand::Hide);
                }
                if ui.selectable_label(view.visible, "2D Graph").clicked() {
                    action = Some(GraphCommand::Show);
                }
                if view.visible {
                    let index = view.index + 1;
                    let count = view.records.len();
                    if ui
                        .add_enabled(index > 1, egui::Button::new("‹"))
                        .on_hover_text("Previous molecular graph")
                        .clicked()
                    {
                        action = Some(GraphCommand::Record(index - 1));
                    }
                    ui.label(format!(
                        "{index}/{count} · {}",
                        view.records[view.index].format
                    ));
                    if ui
                        .add_enabled(index < count, egui::Button::new("›"))
                        .on_hover_text("Next molecular graph")
                        .clicked()
                    {
                        action = Some(GraphCommand::Record(index + 1));
                    }
                }
            });
            if let Some(action) = action {
                self.submit(Command::Graph(action));
            }
        }
        if let Some(record) = self
            .graph_view
            .visible
            .then(|| &self.graph_view.records[self.graph_view.index])
        {
            if let Some(title) = &record.name {
                ui.add(egui::Label::new(title).truncate());
            }
            ui.add(
                egui::Label::new(egui::RichText::new(&record.source).monospace())
                    .truncate()
                    .selectable(true),
            );
            let (rect, _) = ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
            let rect = rect.intersect(ui.clip_rect());
            if rect.is_positive() {
                ui.painter()
                    .rect_filled(rect, 0.0, Color32::from_rgb(249, 249, 246));
                let first = self.first_scene_shape(ui.painter());
                paint_graph(ui.painter(), rect, record);
                let bounds = crate::capture::pixel_bounds(rect, ui.pixels_per_point());
                self.capture_viewport(ui.painter(), first, bounds, true);
            }
            let (redraw, issues) = self.viewport.poll_surface(ui.ctx());
            self.dirty |= redraw;
            for issue in issues {
                self.say(issue);
            }
            self.viewport.cancel_picks();
            self.viewport_drag = None;
            self.viewport_scrolling = false;
            self.finish_camera_gestures(false, false);
        } else {
            self.draw_viewport(ui);
        }
    }
}

#[allow(clippy::cast_possible_truncation)]
fn paint_graph(painter: &egui::Painter, rect: Rect, record: &MolecularGraphRecord) {
    let painter = painter.with_clip_rect(rect);
    let ink = Color32::from_rgb(38, 44, 49);
    let bounds = Rect::from_points(
        &record
            .drawing_positions
            .iter()
            .map(|&[x, y]| pos2(x as f32, y as f32))
            .collect::<Vec<_>>(),
    );
    let scale = ((rect.width() - 96.0).max(1.0) / bounds.width().max(40.0))
        .min((rect.height() - 96.0).max(1.0) / bounds.height().max(40.0))
        .min(2.8);
    let font_size = (14.0 * scale.sqrt()).clamp(9.0, 24.0);
    let mut bonded = vec![false; record.atoms.len()];
    for bond in &record.bonds {
        for &index in &bond.atoms {
            bonded[index] = true;
        }
    }
    let atoms: Vec<_> = record
        .atoms
        .iter()
        .zip(&record.drawing_positions)
        .zip(bonded)
        .map(|((atom, &[x, y]), bonded)| {
            let position = rect.center() + (pos2(x as f32, y as f32) - bounds.center()) * scale;
            let label = atom_label(atom, bonded, record.format)
                .map(|label| painter.layout_no_wrap(label, FontId::proportional(font_size), ink));
            (position, label)
        })
        .collect();
    let gap = (scale * 3.0).clamp(1.5, 5.0);
    let stroke = Stroke::new((scale * 1.5).clamp(0.8, 3.0), ink);
    for bond in &record.bonds {
        let [a, b] = bond.atoms;
        let (start, start_label) = &atoms[a];
        let (end, end_label) = &atoms[b];
        let delta = *end - *start;
        let axis = delta.normalized();
        let side = vec2(-axis.y, axis.x);
        let start = *start + axis * label_clearance(start_label.as_ref(), axis);
        let end = *end - axis * label_clearance(end_label.as_ref(), axis);
        if (end - start).dot(axis) <= 0.0 {
            continue;
        }
        let offsets: &[f32] = match bond.order {
            GraphBondOrder::Single | GraphBondOrder::Aromatic => &[0.0],
            GraphBondOrder::Double => &[-0.5, 0.5],
            GraphBondOrder::Triple => &[-1.0, 0.0, 1.0],
            GraphBondOrder::Quadruple => &[-1.5, -0.5, 0.5, 1.5],
        };
        for offset in offsets {
            let offset = side * (gap * offset);
            painter.line_segment([start + offset, end + offset], stroke);
        }
        if bond.order == GraphBondOrder::Aromatic {
            let offset = side * gap;
            let along = (end - start) * 0.14;
            painter.extend(egui::Shape::dashed_line(
                &[start + along + offset, end - along + offset],
                stroke,
                4.0,
                3.0,
            ));
        }
    }
    for (position, label) in atoms {
        if let Some(label) = label {
            let position = Align2::CENTER_CENTER
                .anchor_size(position, label.size())
                .min;
            painter.galley(position, label, ink);
        }
    }
}

fn label_clearance(label: Option<&std::sync::Arc<egui::Galley>>, axis: Vec2) -> f32 {
    label.map_or(0.0, |label| {
        let half = label.size() * 0.5 + vec2(3.0, 2.0);
        (half.x / axis.x.abs()).min(half.y / axis.y.abs())
    })
}

fn atom_label(atom: &GraphAtom, bonded: bool, format: GraphFormat) -> Option<String> {
    if bonded
        && atom.atomic_number == 6
        && atom.isotope.is_none()
        && atom.formal_charge == 0
        && atom.chirality.is_none()
        && atom.atom_map.is_none()
        && (atom.hydrogen_count.is_none() || format == GraphFormat::Inchi)
    {
        return None;
    }
    let mut label = String::new();
    if let Some(mass) = atom.isotope {
        label.push_str(&mass.to_string());
    }
    label.push_str(atom.symbol);
    if let Some(chirality) = &atom.chirality {
        label.push_str(chirality);
    }
    match atom.hydrogen_count {
        None | Some(0) => {}
        Some(1) => label.push('H'),
        Some(count) => {
            let _ = write!(label, "H{count}");
        }
    }
    let magnitude = atom.formal_charge.unsigned_abs();
    if magnitude > 1 {
        label.push_str(&magnitude.to_string());
    }
    match atom.formal_charge.cmp(&0) {
        std::cmp::Ordering::Less => label.push('−'),
        std::cmp::Ordering::Greater => label.push('+'),
        std::cmp::Ordering::Equal => {}
    }
    if let Some(map) = atom.atom_map {
        let _ = write!(label, ":{map}");
    }
    Some(label)
}
