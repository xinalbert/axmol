//! Compact sequence view for structures and imported FASTA references.

mod fasta;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;

use axmol_app::{InstanceKey, ObjectKey};
use axmol_core::{Residue, ResidueKey, Topology, TopologyId, TopologyRevision};
use egui::{Pos2, Rect, Response, Ui, vec2};

use crate::{
    AxmolApp, LoadedFile, command::Command, object_panel::SceneCommand, selection::is_water_residue,
};

pub(crate) const HELP: &str = "sequence show|hide | sequence height N | sequence fasta|structure | sequence record N | sequence clear (clear FASTA) | sequence select|add|toggle [CHAIN:]RESI[-RESI] ... (model residue IDs, e.g. A:10-10A B:13)";

const RESIDUE_WIDTH: f32 = 12.0;
const ROW_HEIGHT: f32 = 25.0;
const NUMBER_INTERVAL: i32 = 10;

#[derive(Clone, Copy)]
pub(crate) enum SequenceCommand<'a> {
    Panel(bool),
    Height(f32),
    Fasta,
    Structure,
    FastaRecord(usize),
    ClearFasta,
    Select(Mode, &'a str),
}

#[derive(Clone, Copy)]
pub(crate) enum Mode {
    Replace,
    Add,
    Toggle,
}

impl<'a> SequenceCommand<'a> {
    pub(crate) fn console_text(self) -> String {
        let action = match self {
            Self::Panel(show) => crate::command::show_hide(show).into(),
            Self::Height(height) => format!("height {height}"),
            Self::Fasta => "fasta".into(),
            Self::Structure => "structure".into(),
            Self::FastaRecord(record) => format!("record {record}"),
            Self::ClearFasta => "clear".into(),
            Self::Select(mode, positions) => format!("{} {positions}", mode.name()),
        };
        format!("sequence {action}")
    }

    pub(crate) fn parse(args: &'a str) -> Result<Self, String> {
        let (verb, positions) = args.split_once(char::is_whitespace).unwrap_or((args, ""));
        let positions = positions.trim();
        match (verb, positions) {
            ("show", "") => Ok(Self::Panel(true)),
            ("hide", "") => Ok(Self::Panel(false)),
            ("height", value) => value
                .parse::<f32>()
                .ok()
                .filter(|height| height.is_finite() && *height > 0.0)
                .map(Self::Height)
                .ok_or_else(|| "usage: sequence height <positive number>".into()),
            ("fasta", "") => Ok(Self::Fasta),
            ("structure", "") => Ok(Self::Structure),
            ("record", value) => value
                .parse::<usize>()
                .map(Self::FastaRecord)
                .map_err(|_| "usage: sequence record <1-based FASTA record number>".into()),
            ("clear", "") => Ok(Self::ClearFasta),
            ("select", _) => Ok(Self::Select(Mode::Replace, positions)),
            ("add", _) => Ok(Self::Select(Mode::Add, positions)),
            ("toggle", _) => Ok(Self::Select(Mode::Toggle, positions)),
            _ => Err(HELP.into()),
        }
    }
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Self::Replace => "select",
            Self::Add => "add",
            Self::Toggle => "toggle",
        }
    }
}

type RecordKey = (ObjectKey, InstanceKey, TopologyId, TopologyRevision);

pub(crate) struct SequencePanel {
    pub(crate) open: bool,
    height: Option<f32>,
    fasta: fasta::FastaPanel,
    show_fasta: bool,
    record: Option<RecordKey>,
    entries: Vec<Entry>,
    rows: Vec<ChainRow>,
    anchor: Option<usize>,
    drag: Option<Drag>,
}

impl Default for SequencePanel {
    fn default() -> Self {
        Self {
            open: true,
            height: None,
            fasta: fasta::FastaPanel::default(),
            show_fasta: false,
            record: None,
            entries: Vec::new(),
            rows: Vec::new(),
            anchor: None,
            drag: None,
        }
    }
}

struct Entry {
    residue: ResidueKey,
    atom_slots: Vec<usize>,
    text: String,
    number: String,
    tick: bool,
    tooltip: String,
    left: f32,
    right: f32,
}

struct ChainRow {
    label: String,
    entries: Range<usize>,
    top: f32,
}

#[derive(Clone, Copy)]
struct Drag {
    start: usize,
    mode: Mode,
}

pub(crate) fn residue_code(name: &str) -> Option<&'static str> {
    Some(match name.to_ascii_uppercase().as_str() {
        "ALA" | "A" | "DA" | "APN" => "A",
        "ARG" => "R",
        "ASN" => "N",
        "ASP" => "D",
        "CYS" | "CYX" | "C" | "DC" | "CPN" => "C",
        "GLN" => "Q",
        "GLU" => "E",
        "GLY" | "G" | "DG" | "GPN" => "G",
        "HIS" | "HID" | "HIE" | "HIP" => "H",
        "ILE" | "I" | "DI" | "IPN" => "I",
        "LEU" => "L",
        "LYS" => "K",
        "MET" | "MSE" | "MEE" => "M",
        "PHE" => "F",
        "PRO" => "P",
        "SER" => "S",
        "THR" | "T" | "DT" | "TPN" => "T",
        "TRP" => "W",
        "TYR" | "PTR" => "Y",
        "VAL" => "V",
        "U" | "DU" => "U",
        _ => return None,
    })
}

fn build_entries(topology: &Topology) -> (Vec<Entry>, Vec<ChainRow>) {
    let mut chains = BTreeMap::<_, Vec<_>>::new();
    let mut atoms = HashMap::<_, Vec<_>>::new();
    for (slot, atom) in topology.atoms().iter().enumerate() {
        atoms.entry(atom.residue()).or_default().push(slot);
    }
    for residue in topology.residues() {
        if atoms.contains_key(&residue.key()) && !is_water_residue(residue.name()) {
            chains.entry(residue.chain()).or_default().push(residue);
        }
    }

    let mut entries = Vec::new();
    let mut rows = Vec::new();
    let mut top = 0.0;
    for (key, mut residues) in chains {
        sort_residues(&mut residues);
        let chain = topology
            .chain(key)
            .and_then(|chain| chain.auth_asym_id().or_else(|| chain.label_asym_id()))
            .filter(|id| !id.is_empty())
            .unwrap_or("—");
        let start = entries.len();
        let mut x = 0.0;
        for (index, residue) in residues.into_iter().enumerate() {
            let sequence = residue.auth_sequence().or_else(|| residue.label_sequence());
            let number = sequence.map_or("—", axmol_core::ResidueNumber::raw);
            let number = format!("{number}{}", residue.insertion_code().unwrap_or(""));
            let label = residue_code(residue.name()).unwrap_or_else(|| residue.name());
            let label: String = label.chars().take(14).collect();
            let right = x + RESIDUE_WIDTH.max(text_width(&label) + 4.0);
            let tooltip = format!("{} {number} · chain {chain}", residue.name());
            let tick = index == 0
                || (residue.insertion_code().is_none()
                    && sequence
                        .and_then(axmol_core::ResidueNumber::numeric)
                        .is_some_and(|n| n % NUMBER_INTERVAL == 0));
            entries.push(Entry {
                residue: residue.key(),
                atom_slots: atoms.remove(&residue.key()).unwrap_or_default(),
                text: label,
                number,
                tick,
                tooltip,
                left: x,
                right,
            });
            x = right;
        }
        rows.push(ChainRow {
            label: chain.to_owned(),
            entries: start..entries.len(),
            top,
        });
        top += ROW_HEIGHT;
    }
    (entries, rows)
}

impl SequencePanel {
    pub(crate) fn show_structure(&mut self) {
        self.show_fasta = false;
    }

    fn showing_fasta(&self, has_structure: bool) -> bool {
        !self.fasta.is_empty() && (self.show_fasta || !has_structure)
    }

    fn refresh(&mut self, active: Option<(ObjectKey, InstanceKey, &Topology)>) {
        let key = active.map(|(object, instance, topology)| {
            (object, instance, topology.identity(), topology.revision())
        });
        if self.record != key {
            self.record = key;
            (self.entries, self.rows) =
                active.map_or_else(Default::default, |(_, _, topology)| build_entries(topology));
            self.anchor = None;
            self.drag = None;
        }
    }

    fn model_range(&self, first: usize, last: usize) -> String {
        let mut parts = Vec::new();
        for row in &self.rows {
            let lo = row.entries.start.max(first.min(last));
            let hi = (row.entries.end - 1).min(first.max(last));
            if lo > hi {
                continue;
            }
            let mut part = format!("{}:{}", row.label, self.entries[lo].number);
            if hi != lo {
                part.push('-');
                part.push_str(&self.entries[hi].number);
            }
            parts.push(part);
        }
        parts.join(" ")
    }

    fn model_keys(&self, positions: &str) -> Result<HashSet<ResidueKey>, String> {
        let mut keys = HashSet::new();
        for token in positions.split_whitespace() {
            let (chain, range) = token
                .split_once(':')
                .map_or((None, token), |(chain, range)| (Some(chain), range));
            // A leading minus belongs to the first residue, as in A:-4--1.
            let split = range.char_indices().skip(1).find(|&(_, c)| c == '-');
            let (first, last) =
                split.map_or((range, range), |(i, _)| (&range[..i], &range[i + 1..]));
            let mut found_chain = false;
            for row in &self.rows {
                if chain.is_some_and(|id| id != row.label) {
                    continue;
                }
                let entries = &self.entries[row.entries.clone()];
                let find = |id: &str| {
                    let mut matches = entries
                        .iter()
                        .enumerate()
                        .filter(|(_, entry)| entry.number == id);
                    let index = matches.next().map(|(index, _)| index);
                    if matches.next().is_some() {
                        return Err(format!("ambiguous model residue {}:{id}", row.label));
                    }
                    Ok(index)
                };
                if let (Some(start), Some(end)) = (find(first)?, find(last)?) {
                    if found_chain && chain.is_some() {
                        return Err(format!("ambiguous model residue or range {token:?}"));
                    }
                    found_chain = true;
                    keys.extend(
                        entries[start.min(end)..=start.max(end)]
                            .iter()
                            .map(|entry| entry.residue),
                    );
                }
            }
            if !found_chain {
                return Err(format!("unknown model residue or range {token:?}"));
            }
        }
        Ok(keys)
    }
}

impl AxmolApp {
    pub(crate) fn load_fasta(
        &mut self,
        records: Vec<axmol_io::FastaRecord>,
        name: &str,
        mode: crate::import_jobs::Mode,
    ) -> Result<(), String> {
        let count = records.len();
        self.sequence_panel.fasta.load(records, name, mode)?;
        self.sequence_panel.open = true;
        self.sequence_panel.show_fasta = true;
        self.sequence_panel.drag = None;
        self.say(format!("loaded FASTA {name}: {count} sequence record(s)"));
        Ok(())
    }

    fn refresh_sequence(&mut self) {
        let active = self
            .loaded
            .as_ref()
            .and_then(LoadedFile::identity)
            .and_then(|(key, instance)| {
                Some((key, instance, self.document.object(key).ok()?.topology()))
            });
        self.sequence_panel.refresh(active);
    }

    pub(crate) fn execute_sequence(&mut self, command: SequenceCommand<'_>) -> Result<(), String> {
        let (mode, positions) = match command {
            SequenceCommand::Panel(open) => {
                self.sequence_panel.open = open;
                self.sequence_panel.drag = None;
                return Ok(());
            }
            SequenceCommand::Height(height) => {
                self.sequence_panel.height = Some(height);
                return Ok(());
            }
            SequenceCommand::Fasta | SequenceCommand::FastaRecord(_) => {
                if self.sequence_panel.fasta.is_empty() {
                    return Err("open a FASTA file first".into());
                }
                if let SequenceCommand::FastaRecord(record) = command {
                    self.sequence_panel.fasta.select(record)?;
                }
                self.sequence_panel.open = true;
                self.sequence_panel.show_fasta = true;
                self.sequence_panel.drag = None;
                return Ok(());
            }
            SequenceCommand::Structure => {
                if self.mol.is_none() {
                    return Err("load a molecule first".into());
                }
                self.sequence_panel.open = true;
                self.sequence_panel.show_structure();
                return Ok(());
            }
            SequenceCommand::ClearFasta => {
                self.sequence_panel.fasta = fasta::FastaPanel::default();
                self.sequence_panel.show_structure();
                return Ok(());
            }
            SequenceCommand::Select(mode, positions) => (mode, positions),
        };
        self.require_structure_sequence()?;
        self.refresh_sequence();
        if positions.is_empty() {
            return Err(HELP.into());
        }
        let keys = self.sequence_panel.model_keys(positions)?;
        self.select_sequence_residues(mode, &keys)
    }

    fn require_structure_sequence(&self) -> Result<(), String> {
        if self.sequence_panel.showing_fasta(self.mol.is_some()) {
            return Err(
                "sequence selection uses structure chains. Switch with sequence structure".into(),
            );
        }
        Ok(())
    }

    fn select_sequence_residues(
        &mut self,
        mode: Mode,
        keys: &HashSet<ResidueKey>,
    ) -> Result<(), String> {
        let mol = self.mol.as_mut().ok_or("load a molecule first")?;
        // Toggle a partially selected residue on, matching the 3D residue picker.
        let add: HashSet<_> = if matches!(mode, Mode::Toggle) {
            mol.atoms
                .iter()
                .zip(&mol.selected)
                .filter(|(atom, selected)| !**selected && keys.contains(&atom.residue_key))
                .map(|(atom, _)| atom.residue_key)
                .collect()
        } else {
            HashSet::new()
        };
        for (atom, selected) in mol.atoms.iter().zip(&mut mol.selected) {
            let included = keys.contains(&atom.residue_key);
            *selected = match mode {
                Mode::Replace => included,
                Mode::Add => *selected || included,
                Mode::Toggle => {
                    if included {
                        add.contains(&atom.residue_key)
                    } else {
                        *selected
                    }
                }
            };
        }
        if matches!(mode, Mode::Replace) {
            for entry in &mut self.other_objects {
                entry.molecule.clear_selection();
            }
        }
        self.sele.needs_redraw = true;
        self.report_sele();
        Ok(())
    }

    pub(crate) fn draw_sequence_panel(&mut self, ui: &mut Ui) {
        let has_structure = self.mol.is_some();
        let fasta = self.sequence_panel.showing_fasta(has_structure);
        if !self.sequence_panel.open || (!has_structure && !fasta) {
            return;
        }
        if !fasta {
            self.refresh_sequence();
        }
        let mut focus = None;
        let active = self.loaded.as_ref().map(|file| file.node);
        let max_height = (ui.available_height() * 0.65).max(1.0);
        let min_height = if fasta { 52.0 } else { ROW_HEIGHT + 12.0 }.min(max_height);
        let default_height = if fasta {
            112.0
        } else {
            self.sequence_panel
                .rows
                .last()
                .map_or(ROW_HEIGHT, |row| row.top + ROW_HEIGHT)
                .min(3.0 * ROW_HEIGHT)
                + 12.0
        };
        let mut panel = egui::Panel::top("sequence_panel")
            .resizable(true)
            .min_size(min_height)
            .max_size(max_height)
            .default_size(default_height.clamp(min_height, max_height));
        if let Some(height) = self.sequence_panel.height.take() {
            panel = panel.exact_size(height.clamp(min_height, max_height));
            ui.ctx().request_repaint();
        }
        let mut selection = None;
        let edit = panel
            .show(ui, |ui| {
                if fasta {
                    return self.sequence_panel.fasta.draw(ui, has_structure);
                }
                let mol = self.mol.as_ref()?;
                let edit = ui
                    .horizontal_top(|ui| {
                        let name = active
                            .and_then(|id| self.object_tree.node(id).ok())
                            .map_or(mol.name.as_str(), |node| node.name.as_str());
                        egui::ComboBox::from_id_salt("sequence_object")
                            .width((ui.available_width() * 0.20).clamp(60.0, 112.0))
                            .truncate()
                            .selected_text(name)
                            .show_ui(ui, |ui| {
                                let active_object = self.loaded.iter().map(|file| (file, mol));
                                let other_objects = self
                                    .other_objects
                                    .iter()
                                    .map(|entry| (&entry.file, &entry.molecule));
                                for (file, molecule) in active_object.chain(other_objects) {
                                    let name = self
                                        .object_tree
                                        .node(file.node)
                                        .map_or(molecule.name.as_str(), |node| node.name.as_str());
                                    if ui
                                        .selectable_label(active == Some(file.node), name)
                                        .clicked()
                                    {
                                        focus = Some(file.node);
                                    }
                                }
                            });
                        if !self.sequence_panel.fasta.is_empty() && ui.button("FASTA").clicked() {
                            return Some(SequenceCommand::Fasta);
                        }
                        selection = self.sequence_panel.draw_strip(ui, mol);
                        None
                    })
                    .inner;
                ui.take_available_height();
                edit.map(|edit| (edit, None))
            })
            .inner;
        if let Some(size) = Self::resized_panel(ui, "sequence_panel") {
            self.echo_command(&SequenceCommand::Height(size.y).console_text());
        }
        if let Some((mode, start, end)) = selection {
            let range = self.sequence_panel.model_range(start, end);
            self.submit(Command::Sequence(SequenceCommand::Select(mode, &range)));
        }
        if let Some((edit, control)) = edit {
            if let Some(response) = control {
                match self.execute(Command::Sequence(edit)) {
                    Ok(()) => self.log_control(&response, edit.console_text()),
                    Err(error) => self.say(error),
                }
            } else {
                self.submit(Command::Sequence(edit));
            }
        }
        if let Some(id) = focus {
            self.submit(Command::Scene(SceneCommand::Focus(id)));
        }
    }
}

impl SequencePanel {
    fn draw_strip(&mut self, ui: &mut Ui, mol: &crate::Molecule) -> Option<(Mode, usize, usize)> {
        let Some(content_height) = self.rows.last().map(|row| row.top + ROW_HEIGHT) else {
            ui.label("No sequence residues");
            ui.take_available_height();
            return None;
        };
        let label_width = self
            .rows
            .iter()
            .map(|row| width_of_chain(&row.label))
            .fold(0.0, f32::max);
        let sequence_width = self
            .rows
            .iter()
            .map(|row| self.entries[row.entries.end - 1].right)
            .fold(0.0, f32::max);
        egui::ScrollArea::both()
            .id_salt(("sequence_strip", self.record))
            .scroll_source(
                egui::scroll_area::ScrollSource::SCROLL_BAR
                    | egui::scroll_area::ScrollSource::MOUSE_WHEEL,
            )
            .auto_shrink([false, false])
            .show_viewport(ui, |ui, viewport| {
                let content_width = sequence_width + label_width + 24.0;
                let response = ui.allocate_response(
                    vec2(content_width, content_height),
                    egui::Sense::click_and_drag(),
                );
                let labels_left = response.rect.left() + viewport.left();
                let clip = ui.clip_rect().intersect(response.rect);
                let cells_clip = Rect::from_min_max(
                    egui::pos2((labels_left + label_width).min(clip.right()), clip.top()),
                    clip.right_bottom(),
                );
                let cells = Rect::from_min_max(
                    response.rect.left_top() + vec2(label_width, 0.0),
                    response.rect.right_bottom(),
                );
                let gesture = self.interaction(ui, &response, cells, cells_clip);
                for row in &self.rows {
                    let top = response.rect.top() + row.top;
                    if top + ROW_HEIGHT < clip.top() || top > clip.bottom() {
                        continue;
                    }
                    paint_chain(ui, &row.label, egui::pos2(labels_left, top));
                    self.paint_row(
                        ui,
                        row,
                        egui::pos2(cells.left(), top),
                        cells_clip,
                        mol,
                        gesture.range,
                    );
                }
                if let Some(index) = response.hover_pos().and_then(|p| {
                    cells_clip
                        .contains(p)
                        .then(|| self.index_at(cells, p, false))
                        .flatten()
                }) {
                    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if self.drag.is_none() {
                        response.on_hover_text_at_pointer(&self.entries[index].tooltip);
                    }
                }
                gesture.edit
            })
            .inner
    }

    fn paint_row(
        &self,
        ui: &Ui,
        row: &ChainRow,
        origin: Pos2,
        clip: Rect,
        mol: &crate::Molecule,
        preview: Option<(usize, usize)>,
    ) {
        let painter = ui.painter().with_clip_rect(clip);
        let visuals = ui.visuals();
        let tick_color = visuals.weak_text_color();
        let Pos2 { x: left, y: top } = origin;
        let entries = &self.entries[row.entries.clone()];
        let first_visible = entries.partition_point(|entry| entry.right < clip.left() - left);
        // A number can extend past the left edge of its residue cell.
        let first = entries[..first_visible]
            .iter()
            .rposition(|entry| entry.tick)
            .unwrap_or(first_visible);
        for (index, entry) in entries.iter().enumerate().skip(first) {
            if left + entry.left > clip.right() {
                break;
            }
            let rect = Rect::from_min_max(
                egui::pos2(left + entry.left, top),
                egui::pos2(left + entry.right, top + ROW_HEIGHT),
            );
            let states = || entry.atom_slots.iter().map(|&slot| mol.selected[slot]);
            let selected = states().any(|value| value);
            let partial = selected && states().any(|value| !value);
            paint_entry(
                &painter,
                visuals,
                entry,
                rect,
                selected,
                partial,
                preview.is_some_and(|(a, b)| {
                    (a.min(b)..=a.max(b)).contains(&(row.entries.start + index))
                }),
            );
            if entry.tick {
                let next_tick = entries[index + 1..]
                    .iter()
                    .find(|entry| entry.tick)
                    .map_or(f32::INFINITY, |entry| entry.left);
                let label = painter.layout_no_wrap(
                    entry.number.clone(),
                    egui::FontId::monospace(9.0),
                    tick_color,
                );
                if label.size().x + 2.0 <= next_tick - entry.left {
                    painter.galley(rect.left_top() + vec2(1.0, 14.0), label, tick_color);
                }
            }
        }
    }

    fn index_at(&self, cells: Rect, pos: Pos2, clamp: bool) -> Option<usize> {
        let y = pos.y - cells.top();
        let row = self.rows.partition_point(|row| row.top + ROW_HEIGHT <= y);
        let row = self.rows.get(if clamp {
            row.min(self.rows.len() - 1)
        } else {
            row
        })?;
        if !clamp && y < row.top {
            return None;
        }
        let x = pos.x - cells.left();
        let entries = &self.entries[row.entries.clone()];
        let index = entries.partition_point(|entry| entry.right <= x);
        let index = if clamp {
            index.min(entries.len() - 1)
        } else {
            index
        };
        entries
            .get(index)
            .filter(|entry| clamp || x >= entry.left)
            .map(|_| row.entries.start + index)
    }

    fn interaction(&mut self, ui: &Ui, response: &Response, cells: Rect, clip: Rect) -> Gesture {
        let primary = egui::PointerButton::Primary;
        let (modifiers, origin) = ui.input(|input| (input.modifiers, input.pointer.press_origin()));
        let modified = modifiers.command || modifiers.ctrl;
        if response.drag_started_by(primary) {
            self.drag = origin
                .filter(|&pos| clip.contains(pos))
                .and_then(|pos| self.index_at(cells, pos, false))
                .map(|start| Drag {
                    start,
                    mode: if modified || modifiers.shift {
                        Mode::Add
                    } else {
                        Mode::Replace
                    },
                });
        }
        let stopped = response.drag_stopped_by(primary);
        if let Some(drag) = self.drag {
            let pos = response
                .interact_pointer_pos()
                .or_else(|| ui.input(|i| i.pointer.latest_pos()));
            let end = pos.and_then(|pos| self.index_at(cells, clip.clamp(pos), true));
            if stopped {
                self.drag = None;
                self.anchor = Some(drag.start);
                return Gesture {
                    edit: end.map(|end| (drag.mode, drag.start, end)),
                    range: None,
                };
            }
            if response.dragged_by(primary) {
                return Gesture {
                    edit: None,
                    range: end.map(|end| (drag.start, end)),
                };
            }
            self.drag = None;
        }
        let mut edit = None;
        if response.clicked_by(primary)
            && let Some(index) = response
                .interact_pointer_pos()
                .filter(|&pos| clip.contains(pos))
                .and_then(|p| self.index_at(cells, p, false))
        {
            let (start, mode) = if modifiers.shift {
                (self.anchor.unwrap_or(index), Mode::Add)
            } else {
                self.anchor = Some(index);
                (
                    index,
                    if modified {
                        Mode::Toggle
                    } else {
                        Mode::Replace
                    },
                )
            };
            edit = Some((mode, start, index));
        }
        Gesture { edit, range: None }
    }
}

struct Gesture {
    edit: Option<(Mode, usize, usize)>,
    range: Option<(usize, usize)>,
}

fn width_of_chain(name: &str) -> f32 {
    (text_width(name) + 13.0).max(23.0)
}

fn paint_chain(ui: &Ui, chain: &str, start: Pos2) {
    let tag = Rect::from_min_max(
        start + vec2(3.0, 1.0),
        start + vec2(width_of_chain(chain) - 4.0, 14.0),
    );
    ui.painter()
        .rect_filled(tag, 3.0, ui.visuals().faint_bg_color);
    ui.painter().text(
        tag.center(),
        egui::Align2::CENTER_CENTER,
        chain,
        egui::FontId::monospace(10.0),
        ui.visuals().weak_text_color(),
    );
}

fn text_width(text: &str) -> f32 {
    let characters = text.chars().take(14).fold(0_u8, |count, _| count + 1);
    8.0 * f32::from(characters)
}

pub(crate) fn sort_residues(residues: &mut [&Residue]) {
    if residues
        .iter()
        .all(|residue| label_number(residue).is_some())
    {
        residues.sort_by_key(|residue| (label_number(residue), residue.insertion_code()));
    } else if residues
        .iter()
        .all(|residue| author_number(residue).is_some())
    {
        residues.sort_by_key(|residue| (author_number(residue), residue.insertion_code()));
    }
}

fn label_number(residue: &Residue) -> Option<i32> {
    residue.label_sequence()?.numeric()
}

fn author_number(residue: &Residue) -> Option<i32> {
    residue.auth_sequence()?.numeric()
}

fn paint_entry(
    painter: &egui::Painter,
    visuals: &egui::Visuals,
    entry: &Entry,
    rect: Rect,
    selected: bool,
    partial: bool,
    preview: bool,
) {
    if selected || preview {
        let fill = visuals.selection.bg_fill;
        painter.rect_filled(
            Rect::from_min_max(
                rect.left_top() + vec2(1.0, 0.0),
                rect.right_top() + vec2(-1.0, 14.0),
            ),
            3.0,
            if preview || !partial {
                fill
            } else {
                fill.gamma_multiply(0.55)
            },
        );
    }
    painter.text(
        Pos2::new(rect.center().x, rect.top() + 7.0),
        egui::Align2::CENTER_CENTER,
        &entry.text,
        egui::FontId::monospace(12.0),
        visuals.text_color(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use axmol_io::ImportFormat;

    const MIXED: &str = concat!(
        "ATOM      1  CA  GLY A  10A      4.000   0.000   0.000  1.00  0.00           C\n",
        "ATOM      2  CA  ALA A  10       0.000   0.000   0.000  1.00  0.00           C\n",
        "ATOM      3  N   ALA A  10       1.500   0.000   0.000  1.00  0.00           N\n",
        "ATOM      4  P    DT B  10       8.000   0.000   0.000  1.00  0.00           P\n",
        "HETATM    5  C1  LIG B  13      12.000   0.000   0.000  1.00  0.00           C\n",
        "HETATM    6  O   HOH B  14      16.000   0.000   0.000  1.00  0.00           O\n",
        "END\n",
    );

    fn app() -> AxmolApp {
        let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        app.load_text(MIXED, ImportFormat::Pdb, "mixed.pdb");
        app
    }

    fn mask(app: &AxmolApp) -> &[bool] {
        &app.mol.as_ref().unwrap().selected
    }

    #[test]
    fn ticks_and_reverse_ranges_follow_signed_model_numbers() {
        let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        let pdb = [-4, -1, 0, 18, 20].into_iter().enumerate().map(|(i,n)|
            format!("ATOM  {:5}  CA  ALA A{n:4}       {i}.000   0.000   0.000  1.00  0.00           C\n",i+1)
        ).collect::<String>();
        app.load_text(&pdb, ImportFormat::Pdb, "signed.pdb");
        app.run_command("sequence select A:-4--1");
        assert_eq!(mask(&app), &[true, true, false, false, false]);
        let panel = &app.sequence_panel;
        assert_eq!(panel.model_range(1, 0), "A:-4--1");
        assert_eq!(
            panel
                .entries
                .iter()
                .filter(|e| e.tick)
                .map(|e| e.number.as_str())
                .collect::<Vec<_>>(),
            ["-4", "0", "20"]
        );
    }

    #[test]
    fn sequence_commands_resolve_numbering_and_edit_the_shared_selection() {
        let mut app = app();
        app.run_command("sequence select A:10-10A");
        assert_eq!(
            app.sequence_panel
                .entries
                .iter()
                .map(|entry| (entry.text.as_str(), entry.tooltip.lines().next().unwrap()))
                .collect::<Vec<_>>(),
            [
                ("A", "ALA 10 · chain A"),
                ("G", "GLY 10A · chain A"),
                ("T", "DT 10 · chain B"),
                ("LIG", "LIG 13 · chain B"),
            ],
        );
        assert_eq!(mask(&app), &[true, true, true, false, false, false]);
        let [first, inserted, nucleic, ligand] = app.sequence_panel.entries.as_slice() else {
            panic!("expected four sequence entries");
        };
        for entry in [first, inserted, nucleic] {
            assert!((entry.right - entry.left - RESIDUE_WIDTH).abs() < f32::EPSILON);
        }
        assert!(ligand.right - ligand.left > RESIDUE_WIDTH);
        assert!(first.tick && nucleic.tick && !inserted.tick);
        assert_eq!(inserted.tooltip, "GLY 10A · chain A");
        app.run_command("sequence add B:13");
        assert_eq!(mask(&app), &[true, true, true, false, true, false]);
        app.run_command("sequence toggle 10");
        assert_eq!(mask(&app), &[true, false, false, true, true, false]);
        app.run_command("sequence select A:10A B:5");
        assert_eq!(mask(&app), &[true, false, false, true, true, false]);
        assert!(app.log.last().unwrap().contains("unknown model residue"));
        app.run_command("select name N");
        app.run_command("sequence toggle A:10");
        assert_eq!(mask(&app), &[false, true, true, false, false, false]);
        app.run_command("sequence hide");
        assert!(!app.sequence_panel.open);
        app.run_command("sequence add B:10");
        assert_eq!(mask(&app), &[false, true, true, true, false, false]);
        app.run_command("sequence show");
        assert!(app.sequence_panel.open);

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("other.xyz");
        std::fs::write(&path, "1\nOther molecule\nHe 0.0 0.0 0.0\n").unwrap();
        app.execute(Command::Append(&path)).unwrap();
        app.wait_for_imports();
        app.run_command("sequence add —");
        assert_eq!(mask(&app), &[true]);
        assert_eq!(app.selection_count(), 4);
        app.run_command("object 1");
        app.run_command("sequence select A:10A B:10");
        assert_eq!(mask(&app), &[true, false, false, true, false, false]);
        assert_eq!(app.selection_count(), 2);
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "exercises single-click, modified selection, drag selection and resize in one viewport"
    )]
    fn sequence_pointer_selects_toggles_and_drags_without_changing_camera() {
        let mut app = app();
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(640.0, 200.0));
        let draw = |app: &mut AxmolApp, mut events: Vec<egui::Event>, modifiers| {
            events.insert(0, egui::Event::ModifiersChanged(modifiers));
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    app.draw_sequence_panel(ui);
                    app.draw_viewport(ui);
                },
            );
            output.textures_delta.clear();
            output.shapes
        };
        draw(&mut app, Vec::new(), egui::Modifiers::NONE);
        let shapes = draw(&mut app, Vec::new(), egui::Modifiers::NONE);
        let locate = |name| {
            shapes
                .iter()
                .rev()
                .find_map(|entry| match &entry.shape {
                    egui::Shape::Text(text)
                        if text.galley.text() == name
                            && entry.clip_rect.contains_rect(text.visual_bounding_rect()) =>
                    {
                        Some(text.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap()
        };
        let [a, g, t, ligand] = ["A", "G", "T", "LIG"].map(locate);
        assert!((g.x - a.x - RESIDUE_WIDTH).abs() < 1.0);
        assert!((t.x - a.x).abs() < 1.0);
        assert!((t.y - a.y - ROW_HEIGHT).abs() < 1.0);
        let pointer = |pos, pressed, modifiers| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        };
        let click = |app: &mut AxmolApp, pos, modifiers| {
            draw(
                app,
                vec![
                    egui::Event::PointerMoved(pos),
                    pointer(pos, true, modifiers),
                ],
                modifiers,
            );
            draw(app, vec![pointer(pos, false, modifiers)], modifiers);
        };
        let camera = app.cam.axes.map(|axis| axis.map(f32::to_bits));
        let plain = egui::Modifiers::NONE;
        click(&mut app, a, plain);
        assert_eq!(mask(&app), &[false, true, true, false, false, false]);
        click(&mut app, t, egui::Modifiers::COMMAND);
        assert_eq!(mask(&app), &[false, true, true, true, false, false]);
        click(&mut app, ligand, egui::Modifiers::SHIFT);
        assert_eq!(mask(&app), &[false, true, true, true, true, false]);
        draw(
            &mut app,
            vec![
                egui::Event::PointerMoved(ligand),
                pointer(ligand, true, plain),
            ],
            plain,
        );
        draw(&mut app, vec![egui::Event::PointerMoved(g)], plain);
        assert_eq!(mask(&app), &[false, true, true, true, true, false]);
        draw(&mut app, vec![pointer(g, false, plain)], plain);
        assert_eq!(mask(&app), &[true, false, false, true, true, false]);
        assert_eq!(app.cam.axes.map(|axis| axis.map(f32::to_bits)), camera);
        let commands: Vec<_> = app
            .log
            .iter()
            .filter(|line| line.starts_with("> sequence "))
            .cloned()
            .collect();
        assert_eq!(commands.len(), 4);
        assert_eq!(commands[0], "> sequence select A:10");
        assert_eq!(commands[3], "> sequence select A:10A B:10-13");
        let mut replay = self::app();
        for command in commands {
            replay.run_command(&command);
        }
        assert_eq!(mask(&app), mask(&replay));

        let panel = || {
            egui::containers::panel::PanelState::load(&ctx, egui::Id::new("sequence_panel"))
                .unwrap()
                .outer_rect
        };
        let before = panel();
        let edge = before.center_bottom() - vec2(0.0, 2.0);
        let moved = edge + vec2(0.0, 34.0);
        draw(&mut app, vec![egui::Event::PointerMoved(edge)], plain);
        draw(&mut app, vec![pointer(edge, true, plain)], plain);
        draw(&mut app, vec![egui::Event::PointerMoved(moved)], plain);
        draw(&mut app, vec![pointer(moved, false, plain)], plain);
        assert!(
            panel().height() > before.height() + 20.0,
            "{before:?} -> {:?}",
            panel()
        );
        assert_eq!(app.cam.axes.map(|axis| axis.map(f32::to_bits)), camera);
        let resized = panel().height();
        let commands: Vec<_> = app
            .log
            .iter()
            .filter(|line| line.starts_with("> sequence height "))
            .cloned()
            .collect();
        assert_eq!(commands, [format!("> sequence height {resized}")]);
        replay.run_command(&commands[0]);
        draw(&mut replay, Vec::new(), plain);
        assert!((panel().height() - resized).abs() < 0.01);
    }
}
