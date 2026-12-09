//! Translates coordinates in the viewport plane and commits one edit per drag.

use std::{mem, sync::Arc};

use axmol_app::ObjectKey;
use axmol_core::{AtomIndex, AtomKey, CoordinateFrame, PositionAngstrom};
use egui::{Key, PointerButton, Pos2, Rect, Response, Ui};

use crate::{
    AxmolApp, LoadedFile, Molecule, Representation,
    command::Command,
    mouse_mode::DragAction,
    object_tree::NodeId,
    representation::Backbone,
    viewport::{Layout, Pick, RenderObject},
};

#[cfg(test)]
mod tests;

const MOVE_USAGE: &str = "usage: move [#ID:SLOT[,SLOT...]] X Y Z (translation in Å)";

#[derive(Clone, Copy)]
enum MoveTarget<'a> {
    Selection,
    Explicit(&'a str),
    Picked(NodeId, &'a [usize]),
}

#[derive(Clone, Copy)]
pub(super) struct MoveCommand<'a> {
    target: MoveTarget<'a>,
    offset: PositionAngstrom,
}

impl<'a> MoveCommand<'a> {
    pub(super) fn parse(arguments: &'a str) -> Result<Self, String> {
        let mut words = arguments.split_whitespace();
        let first = words.next().ok_or(MOVE_USAGE)?;
        let (target, x) = if let Some(address) = first.strip_prefix('#') {
            (
                MoveTarget::Explicit(address),
                words.next().ok_or(MOVE_USAGE)?,
            )
        } else {
            (MoveTarget::Selection, first)
        };
        let offset = [
            x,
            words.next().ok_or(MOVE_USAGE)?,
            words.next().ok_or(MOVE_USAGE)?,
        ]
        .map(str::parse::<f64>);
        match offset {
            [Ok(x), Ok(y), Ok(z)]
                if words.next().is_none() && [x, y, z].into_iter().all(f64::is_finite) =>
            {
                Ok(Self {
                    target,
                    offset: [x, y, z],
                })
            }
            _ => Err(MOVE_USAGE.into()),
        }
    }

    pub(super) fn console_text(self) -> String {
        let address = match self.target {
            MoveTarget::Selection => String::new(),
            MoveTarget::Explicit(address) => format!("#{address} "),
            MoveTarget::Picked(node, slots) => {
                let slots = slots
                    .iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join(",");
                format!("#{node}:{slots} ")
            }
        };
        let [x, y, z] = self.offset;
        format!("move {address}{x} {y} {z}")
    }
}

pub(super) type AtomPosition = (AtomKey, PositionAngstrom);

pub(super) struct CoordinatePatch {
    object: ObjectKey,
    frame: usize,
    previous: Vec<AtomPosition>,
}

impl CoordinatePatch {
    pub(super) fn bytes(&self) -> usize {
        self.previous.len() * mem::size_of::<AtomPosition>()
    }
}

pub(super) struct AtomDrag {
    origin: Pos2,
    pointer: Pos2,
    requested: bool,
    released: bool,
    motion: Option<DragMotion>,
}

impl AtomDrag {
    pub(super) fn preview(&self) -> Option<&DragPreview> {
        self.motion.as_ref()?.preview.as_ref()
    }
}

struct DragMotion {
    node: NodeId,
    object: ObjectKey,
    slots: Vec<usize>,
    frame: Arc<CoordinateFrame>,
    depth: f32,
    offset: PositionAngstrom,
    preview: Option<DragPreview>,
}

pub(super) struct DragPreview {
    node: NodeId,
    molecule: Molecule,
    backbone: Option<Backbone>,
}

impl DragPreview {
    pub(super) fn for_node(&self, node: NodeId) -> Option<&Self> {
        (self.node == node).then_some(self)
    }

    pub(super) fn render_object<'a>(&'a self, view: RenderObject<'a>) -> RenderObject<'a> {
        RenderObject {
            molecule: &self.molecule,
            backbone: self.backbone.as_ref(),
            ..view
        }
    }
}

fn selected_slots(molecule: &Molecule) -> Vec<usize> {
    molecule
        .selected
        .iter()
        .enumerate()
        .filter_map(|(slot, &selected)| (selected && molecule.atoms[slot].present).then_some(slot))
        .collect()
}

fn translated(position: PositionAngstrom, offset: PositionAngstrom) -> PositionAngstrom {
    std::array::from_fn(|axis| position[axis] + offset[axis])
}

impl AxmolApp {
    fn move_target(&self, target: MoveTarget<'_>) -> Result<(NodeId, Vec<usize>), String> {
        match target {
            MoveTarget::Selection => {
                let mut selections = self.visible_objects().filter_map(|(file, view)| {
                    let slots = selected_slots(view.molecule);
                    (!slots.is_empty()).then_some((file.node, slots))
                });
                let selection = selections
                    .next()
                    .ok_or("select an atom or fragment to move")?;
                if selections.next().is_some() {
                    return Err("move requires a selection in one visible object".into());
                }
                Ok(selection)
            }
            MoveTarget::Explicit(address) => {
                let (node, slots) = address.split_once(':').ok_or(MOVE_USAGE)?;
                let node = node.parse().map_err(|_| MOVE_USAGE)?;
                let slots = slots
                    .split(',')
                    .map(str::parse)
                    .collect::<Result<_, _>>()
                    .map_err(|_| MOVE_USAGE)?;
                Ok((node, slots))
            }
            MoveTarget::Picked(node, slots) => Ok((node, slots.to_vec())),
        }
    }

    fn movement_view(&self, node: NodeId) -> Result<(&LoadedFile, RenderObject<'_>), String> {
        self.visible_objects()
            .find(|(file, _)| file.node == node)
            .ok_or_else(|| format!("no visible object #{node}"))
    }

    pub(super) fn move_atoms(&mut self, command: MoveCommand<'_>) -> Result<(), String> {
        let (node, mut slots) = self.move_target(command.target)?;
        slots.sort_unstable();
        slots.dedup();
        let (file, _) = self.movement_view(node)?;
        let (record, frame) = file.active.ok_or("object has no active frame")?;
        let (object, _) = file.identity().ok_or("object has no active record")?;
        let structure = &file.result.structures()[record];
        structure.validate_inline_edit(frame)?;
        let topology = structure.topology();
        let data = self
            .document
            .object(object)
            .map_err(|error| error.to_string())?
            .frame();
        let previous = slots
            .iter()
            .map(|&slot| {
                let atom = topology
                    .atoms()
                    .get(slot)
                    .ok_or_else(|| format!("no atom {slot} in object #{node}"))?
                    .key();
                let index = topology.atom_index(atom).ok_or("invalid atom identity")?;
                let position = data
                    .position(index)
                    .ok_or_else(|| format!("atom {slot} has no coordinate in this frame"))?;
                Ok::<_, String>((atom, position))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let next: Vec<_> = previous
            .iter()
            .map(|&(atom, position)| (atom, translated(position, command.offset)))
            .collect();
        self.commit_positions(node, object, frame, previous, &next)
    }

    pub(super) fn commit_positions(
        &mut self,
        node: NodeId,
        object: ObjectKey,
        frame: usize,
        previous: Vec<AtomPosition>,
        next: &[AtomPosition],
    ) -> Result<(), String> {
        if previous == next {
            return Ok(());
        }
        self.install_positions(node, object, frame, next)?;
        self.focus_object(Some(&object.get().to_string()))?;
        let order = self.record_edit_order();
        if !self.history.record_coordinates(
            order,
            CoordinatePatch {
                object,
                frame,
                previous,
            },
        ) {
            self.say("coordinate edit exceeded the undo budget and cleared earlier history");
        }
        Ok(())
    }

    pub(super) fn exchange_positions(&mut self, patch: &mut CoordinatePatch) -> Result<(), String> {
        let file = self.loaded.as_ref().ok_or("load a molecule first")?;
        let object = self
            .document
            .object(patch.object)
            .map_err(|error| error.to_string())?;
        let current = patch
            .previous
            .iter()
            .map(|&(atom, _)| {
                let index = object
                    .topology()
                    .atom_index(atom)
                    .ok_or("the edited topology has changed")?;
                let position = object
                    .frame()
                    .position(index)
                    .ok_or("the edited atom has no coordinate")?;
                Ok::<_, &str>((atom, position))
            })
            .collect::<Result<Vec<_>, _>>()?;
        self.install_positions(file.node, patch.object, patch.frame, &patch.previous)?;
        patch.previous = current;
        Ok(())
    }

    fn install_positions(
        &mut self,
        node: NodeId,
        object: ObjectKey,
        frame: usize,
        positions: &[AtomPosition],
    ) -> Result<(), String> {
        let center = self.mol.as_ref().ok_or("load a molecule first")?.center;
        let (file, previous, backbone) =
            if self.loaded.as_ref().is_some_and(|file| file.node == node) {
                (
                    self.loaded.as_mut().ok_or("no active source")?,
                    self.mol.as_mut().ok_or("no active molecule")?,
                    &mut self.backbone,
                )
            } else {
                let entry = self
                    .other_objects
                    .iter_mut()
                    .find(|entry| entry.file.node == node)
                    .ok_or("object has closed")?;
                (&mut entry.file, &mut entry.molecule, &mut entry.backbone)
            };
        let (record, displayed_frame) = file.active.ok_or("object has no active frame")?;
        if file.identity().map(|(key, _)| key) != Some(object) || displayed_frame != frame {
            return Err(format!(
                "switch to the edited record and frame {} first",
                frame + 1
            ));
        }
        let structure = &file.result.structures()[record];
        structure.validate_inline_edit(frame)?;
        let updates = positions
            .iter()
            .map(|&(atom, position)| {
                let index = structure
                    .topology()
                    .atom_index(atom)
                    .ok_or("the edited topology has changed")?;
                if !position
                    .iter()
                    .all(|value| value.abs() <= f64::from(f32::MAX))
                {
                    return Err("a moved atom is outside the supported coordinate range");
                }
                Ok((index, position))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let data = structure.frames()[frame]
            .with_updated_positions(&updates)
            .map_err(|error| error.to_string())?;
        let mut molecule = Molecule::from_record_frame(structure, frame, &data, &previous.name)
            .map_err(|error| error.to_string())?;
        if !molecule.radius.is_finite() {
            return Err("the moved coordinates exceed the viewport bounds".into());
        }
        let mut document = self.document.clone();
        document
            .set_object_frame(object, Arc::new(data.clone()))
            .map_err(|error| error.to_string())?;
        file.result.replace_inline_frame(record, frame, data)?;
        file.dssp
            .invalidate_record(record, file.result.structures()[record].frame_count());
        self.document = document;
        molecule.highlight_selection = previous.highlight_selection;
        mem::swap(&mut molecule.color, &mut previous.color);
        mem::swap(&mut molecule.explicit_color, &mut previous.explicit_color);
        mem::swap(&mut molecule.property_colors, &mut previous.property_colors);
        mem::swap(&mut molecule.surface_fields, &mut previous.surface_fields);
        mem::swap(&mut molecule.visible, &mut previous.visible);
        mem::swap(&mut molecule.selected, &mut previous.selected);
        mem::swap(
            &mut molecule.representation_masks,
            &mut previous.representation_masks,
        );
        mem::swap(&mut molecule.cartoon_dash, &mut previous.cartoon_dash);
        *previous = molecule;
        *backbone = None;
        self.cam.target.get_or_insert(center);
        self.playback.pause();
        self.viewport.forget_surface(node);
        self.invalidate_geometry();
        Ok(())
    }

    pub(super) fn cancel_atom_drag(&mut self) {
        if let Some(drag) = self.atom_drag.take() {
            self.viewport.cancel_picks();
            if drag.motion.is_some_and(|motion| motion.preview.is_some()) {
                self.invalidate_geometry();
            }
        }
    }

    /// Returns whether atom editing has claimed this pointer gesture.
    pub(super) fn update_atom_drag(
        &mut self,
        ui: &Ui,
        response: &Response,
        visible: Rect,
        on_viewport: bool,
    ) -> bool {
        let primary = PointerButton::Primary;
        if response.drag_started_by(primary)
            && self.viewport_press == Some((primary, DragAction::MoveAtoms))
        {
            self.viewport_press = None;
            self.cancel_atom_drag();
            self.viewport.cancel_picks();
            if let Some((pointer, delta)) = response
                .interact_pointer_pos()
                .zip(response.total_drag_delta())
                && on_viewport
                && visible.contains(pointer - delta)
                && ui.ctx().layer_id_at(pointer - delta) == Some(response.layer_id)
                && self.measure_pick.is_none()
                && !ui.input(|input| input.key_pressed(Key::Escape) || !input.focused)
            {
                self.playback.pause();
                self.atom_drag = Some(AtomDrag {
                    origin: pointer - delta,
                    pointer,
                    requested: false,
                    released: false,
                    motion: None,
                });
            }
            return true;
        }
        let Some(drag) = &mut self.atom_drag else {
            return false;
        };
        if ui.input(|input| input.key_pressed(Key::Escape)) || !ui.input(|input| input.focused) {
            self.cancel_atom_drag();
            return true;
        }
        if !drag.released {
            if on_viewport && let Some(pointer) = response.interact_pointer_pos() {
                drag.pointer = pointer;
            }
            drag.released = response.drag_stopped_by(primary);
            if !drag.released && !response.dragged_by(primary) {
                self.cancel_atom_drag();
            }
        }
        true
    }

    pub(super) fn request_atom_pick(&mut self, layout: Layout, size: [f32; 2]) {
        if let Some(drag) = &mut self.atom_drag
            && !drag.requested
        {
            drag.requested = true;
            if let Some(pick) = self.viewport.click(layout, drag.origin) {
                self.receive_atom_pick(pick, size);
            }
        }
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "viewport pixels fit exactly in f32"
    )]
    pub(super) fn receive_atom_pick(&mut self, pick: Pick, [width, height]: [f32; 2]) {
        let hit = match pick.result {
            Ok(Some(hit)) if pick.surface.is_none() => hit,
            Ok(_) => {
                self.cancel_atom_drag();
                return;
            }
            Err(error) => {
                self.cancel_atom_drag();
                self.say(format!("GPU pick readback failed: {error}"));
                return;
            }
        };
        let pixel = pick.pixel.map(|coordinate| coordinate as f32);
        let atom_id = self
            .resolve_bond_pick(hit, pixel, [width, height])
            .map_or(hit, |(slot, _)| slot);
        let Some(hit) = self.resolve_pick(atom_id) else {
            self.cancel_atom_drag();
            return;
        };
        let result = (|| {
            let (file, view) = self.movement_view(hit.node)?;
            let (record, frame) = file.active.ok_or("object has no active frame")?;
            file.result.structures()[record].validate_inline_edit(frame)?;
            let object = hit.identity.object();
            let frame = self
                .document
                .object(object)
                .map_err(|error| error.to_string())?
                .shared_frame();
            let center = self.mol.as_ref().ok_or("load a molecule first")?.center;
            let anchor = self
                .cam
                .project(view.molecule.atoms[hit.slot].pos, center, width, height)
                .ok_or("atom is outside the camera depth range")?;
            let slots = if view.molecule.selected[hit.slot] {
                selected_slots(view.molecule)
            } else {
                vec![hit.slot]
            };
            Ok::<_, String>(DragMotion {
                node: hit.node,
                object,
                slots,
                frame,
                depth: anchor.depth,
                offset: [0.0; 3],
                preview: None,
            })
        })();
        match result {
            Ok(motion) => {
                if let Some(drag) = &mut self.atom_drag {
                    drag.motion = Some(motion);
                }
            }
            Err(error) => {
                self.cancel_atom_drag();
                self.say(error);
            }
        }
    }

    pub(super) fn refresh_atom_preview(&mut self, ui: &Ui, height: f32) {
        let Some(mut drag) = self.atom_drag.take() else {
            return;
        };
        let Some(motion) = &mut drag.motion else {
            if self.viewport.has_pending_picks() || !drag.requested {
                self.atom_drag = Some(drag);
            }
            return;
        };
        let current = self
            .document
            .object(motion.object)
            .is_ok_and(|object| std::ptr::eq(object.frame(), motion.frame.as_ref()));
        if !current || !self.object_tree.visible(motion.node) {
            if motion.preview.is_some() {
                self.invalidate_geometry();
            }
            return;
        }
        let delta = (drag.pointer - drag.origin) * ui.pixels_per_point();
        // Use the same precision for the preview, committed coordinates and replay.
        let offset = self
            .cam
            .view_plane_offset(delta.into(), motion.depth, height)
            .map(|value| (value * 1e6).round() / 1e6);
        if drag.released {
            if motion.preview.is_some() {
                self.invalidate_geometry();
            }
            if offset.iter().any(|component| component.abs() > 0.0) {
                self.submit(Command::Move(MoveCommand {
                    target: MoveTarget::Picked(motion.node, &motion.slots),
                    offset,
                }));
            }
        } else if offset.map(f64::to_bits) != motion.offset.map(f64::to_bits) {
            match self.drag_preview(motion, offset) {
                Ok(preview) => {
                    motion.offset = offset;
                    motion.preview = Some(preview);
                    self.invalidate_geometry();
                    self.atom_drag = Some(drag);
                }
                Err(error) => {
                    self.invalidate_geometry();
                    self.say(error);
                }
            }
        } else {
            self.atom_drag = Some(drag);
        }
    }

    fn drag_preview(
        &self,
        motion: &DragMotion,
        offset: PositionAngstrom,
    ) -> Result<DragPreview, String> {
        let (file, view) = self.movement_view(motion.node)?;
        let (record, frame) = file.active.ok_or("object has no active frame")?;
        let structure = &file.result.structures()[record];
        let topology = structure.topology();
        let updates: Vec<(AtomIndex, PositionAngstrom)> = motion
            .slots
            .iter()
            .map(|&slot| {
                let index = topology
                    .atom_index(topology.atoms()[slot].key())
                    .ok_or("invalid atom identity")?;
                let position = motion
                    .frame
                    .position(index)
                    .ok_or("missing atom coordinate")?;
                Ok::<_, &str>((index, translated(position, offset)))
            })
            .collect::<Result<_, _>>()?;
        let mut molecule = view.molecule.clone();
        for &(index, position) in &updates {
            #[expect(
                clippy::cast_possible_truncation,
                reason = "render coordinates use f32, domain edits use f64"
            )]
            let position = position.map(|value| value as f32);
            molecule.atoms[index.get()].pos = position;
        }
        if molecule.has_representation(view.style, Representation::Surface) {
            molecule.representation_masks[Representation::Surface as usize] =
                Some(vec![false; molecule.atoms.len()]);
        }
        let backbone = view
            .backbone
            .map(|_| {
                let data = motion
                    .frame
                    .with_updated_positions(&updates)
                    .map_err(|error| error.to_string())?;
                Backbone::build_styled_frame(
                    structure,
                    frame,
                    &data,
                    &molecule,
                    file.dssp.assignment(record, motion.object, &motion.frame),
                    view.style.representation_styles.cartoon,
                )
            })
            .transpose()?;
        Ok(DragPreview {
            node: motion.node,
            molecule,
            backbone,
        })
    }
}
