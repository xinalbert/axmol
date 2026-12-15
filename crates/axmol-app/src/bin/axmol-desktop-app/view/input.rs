use std::{path::Path, sync::atomic::Ordering};

use axmol_app::{gpu, raster};
use egui::Color32;

use crate::{
    AxmolApp, ViewportDrag, atom_move, capture,
    command::{Command, Selection},
    desktop_scene,
    mouse_mode::DragAction,
    viewport,
};

impl AxmolApp {
    #[expect(
        clippy::cast_precision_loss,
        reason = "viewport extents fit exactly in f32 pixels"
    )]
    #[expect(
        clippy::too_many_lines,
        reason = "viewport pointer, layout, capture and picking lifecycle share frame-local state"
    )]
    pub(crate) fn draw_viewport(&mut self, ui: &mut egui::Ui) {
        let scale = ui.pixels_per_point();
        let resp = ui.allocate_response(ui.available_size(), egui::Sense::click_and_drag());
        let bounds = capture::pixel_bounds(resp.rect, scale);
        let layout = viewport::Layout::new(bounds, scale);
        let changed = self.viewport.set_layout(layout);
        if changed {
            self.cancel_atom_drag();
            self.label_drag = None;
            self.viewport_press = None;
        }
        if layout.size.contains(&0) {
            self.viewport_drag = None;
            self.viewport_scrolling = false;
            self.finish_camera_gestures(false, false);
            return;
        }
        let rect = layout.rect();
        let visible_rect = rect.intersect(ui.clip_rect());
        let [w, h] = layout.size.map(|dim| dim as f32);
        let pointer_on_viewport = resp.contains_pointer() && ui.rect_contains_pointer(visible_rect);
        if let Some(origin) = self.capture_drag_button(ui, &resp, visible_rect) {
            self.begin_label_drag(ui, rect, visible_rect, [w, h], origin);
        }
        let label_gesture = self.update_label_drag(ui, &resp);
        if label_gesture {
            self.viewport_scrolling = false;
            self.finish_camera_gestures(false, false);
        } else {
            self.move_viewport_camera(ui, &resp, visible_rect, pointer_on_viewport);
        }
        self.refresh_atom_preview(ui, h);
        if pointer_on_viewport && resp.secondary_clicked() {
            let action = if self.measure_pick.is_some() {
                "cancel"
            } else {
                "clear"
            };
            self.run_command(&format!("measure {action}"));
        }

        let active_visible = self
            .loaded
            .as_ref()
            .is_some_and(|file| self.object_tree.visible(file.node));
        let overlay = active_visible.then(|| self.overlay()).flatten();
        let frame_changed = self.dirty || changed;
        if frame_changed || self.sele.needs_redraw {
            self.prepare_backbone();
            if self.geometry_dirty {
                self.selection_surfaces = self.visible_selection_surfaces();
            }
            if let Some(molecule) = &self.mol {
                let preview = self
                    .atom_drag
                    .as_ref()
                    .and_then(atom_move::AtomDrag::preview);
                let additional: Vec<_> = self
                    .other_objects
                    .iter()
                    .filter(|entry| self.object_tree.visible(entry.file.node))
                    .map(desktop_scene::ObjectWorkspace::render_object)
                    .map(|view| {
                        preview
                            .and_then(|preview| preview.for_node(view.node))
                            .map_or(view, |preview| preview.render_object(view))
                    })
                    .collect();
                let active_node = self.loaded.as_ref().map_or(0, |file| file.node);
                let active = viewport::RenderObject {
                    node: active_node,
                    molecule,
                    style: &self.style,
                    backbone: self
                        .backbone
                        .as_ref()
                        .and_then(|result| result.as_ref().ok()),
                };
                let active = preview
                    .and_then(|preview| preview.for_node(active_node))
                    .map_or(active, |preview| preview.render_object(active));
                let frame = viewport::Frame {
                    active_node,
                    molecule: active.molecule,
                    active_visible,
                    active_has_multiple_frames: self
                        .active_structure()
                        .is_some_and(|structure| structure.frame_count() > 1),
                    camera: &self.cam,
                    style: &self.style,
                    size: layout.size,
                    overlay: overlay.as_ref(),
                    volume: self.volume.as_ref(),
                    additional: &additional,
                    surface_layers: &self.selection_surfaces,
                    backbone: active.backbone,
                };
                if let Some(error) = self.viewport.render(
                    ui.ctx(),
                    &frame,
                    self.geometry_dirty,
                    self.sele.needs_redraw,
                    frame_changed,
                ) {
                    self.say(format!("using CPU viewport: {error}"));
                }
            } else {
                self.viewport.clear();
            }
            self.dirty = false;
            self.geometry_dirty = false;
            self.sele.needs_redraw = false;
        }

        let (redraw, surface_issues) = self.viewport.poll_surface(ui.ctx());
        self.dirty |= redraw;
        for issue in surface_issues {
            self.say(issue);
        }

        let [red, green, blue] = raster::to_u8(self.style.background);
        ui.painter()
            .rect_filled(rect, 0.0, Color32::from_rgb(red, green, blue));
        let first = self.first_scene_shape(ui.painter());
        self.viewport.paint(ui.painter(), rect);
        self.paint_scene_labels(
            &ui.painter().with_clip_rect(visible_rect),
            rect,
            [w, h],
            scale,
        );
        self.paint_named_measurements(
            &self.cam,
            &ui.painter().with_clip_rect(visible_rect),
            rect,
            [w, h],
            scale,
            active_visible,
        );
        if let (Some(ov), Some(mol)) = (&overlay, &self.mol) {
            let mid = std::array::from_fn(|axis| ov.a[axis].midpoint(ov.b[axis]));
            if let Some(s) = self.cam.project(mid, mol.center, w, h) {
                ui.painter().text(
                    rect.min + egui::vec2(s.x / scale, s.y / scale),
                    egui::Align2::CENTER_BOTTOM,
                    &ov.label,
                    egui::FontId::proportional(13.0),
                    Color32::from_rgb(240, 230, 120),
                );
            }
        }

        self.request_atom_pick(layout, [w, h]);
        if !label_gesture
            && self.atom_drag.is_none()
            && pointer_on_viewport
            && resp.clicked_by(egui::PointerButton::Primary)
            && let Some(pos) = resp.interact_pointer_pos()
            && let Some(pick) = self.viewport.click(layout, pos)
        {
            self.on_pick(pick, w, h);
        }
        while let Some(pick) = self.viewport.poll_pick(ui.ctx()) {
            if self.atom_drag.is_some() {
                self.receive_atom_pick(pick, [w, h]);
            } else {
                self.on_pick(pick, w, h);
            }
        }
        self.refresh_atom_preview(ui, h);
        let visible = capture::pixel_bounds(visible_rect, scale);
        let ready = !redraw
            && !self.dirty
            && !self.sele.needs_redraw
            && self.atom_drag.is_none()
            && self.label_drag.is_none()
            && !self.viewport.surface_status_pending();
        self.capture_viewport(ui.painter(), first, visible, ready);
        if self.dirty || self.sele.needs_redraw {
            ui.ctx().request_repaint();
        }
    }

    pub(crate) fn first_scene_shape(&self, painter: &egui::Painter) -> Option<usize> {
        (!self.viewport_exports.is_empty()).then(|| capture::SceneExport::first_shape(painter))
    }

    pub(crate) fn capture_viewport(
        &mut self,
        painter: &egui::Painter,
        first: Option<usize>,
        bounds: egui::Rect,
        ready: bool,
    ) {
        let ctx = painter.ctx();
        if let Some(request) = &mut self.capture {
            request.update(ctx);
        } else if ready && !self.dssp_pending() && !self.imports_pending() && !ctx.will_discard() {
            if let Some(first) = first {
                self.scene_export = Some(capture::SceneExport::new(
                    painter,
                    first,
                    bounds,
                    std::mem::take(&mut self.viewport_exports),
                ));
            } else if self.scene_export.is_none()
                && self.commands.is_empty()
                && self.video_export.is_none()
                && !self.playback.is_playing()
                && let Some(path) = self.shot.take()
            {
                self.capture = Some(capture::Capture::request(ctx, path));
                self.deadline = Some(capture::Deadline::new(
                    self.occluded_frames.load(Ordering::Relaxed),
                ));
            }
        }
        if self.capture.is_some() || self.scene_export.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
    }

    fn move_viewport_camera(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        visible_rect: egui::Rect,
        pointer_on_viewport: bool,
    ) {
        let (has_pointer, wheel_moved, scroll) = ui.input(|input| {
            let wheel_moved = input.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::MouseWheel {
                        phase: egui::TouchPhase::Move,
                        ..
                    }
                )
            });
            (
                input.pointer.has_pointer(),
                wheel_moved,
                input.smooth_scroll_delta().y,
            )
        });
        let pointer_on_viewport = pointer_on_viewport && has_pointer;
        if self.update_atom_drag(ui, response, visible_rect, pointer_on_viewport) {
            self.viewport_scrolling = false;
            self.finish_camera_gestures(false, false);
            return;
        }
        self.move_viewport_drag(ui, response, visible_rect, pointer_on_viewport);

        // egui smooths wheel input over several frames. Do not pick up a tail from the log
        // after the pointer moves into the viewport.
        self.viewport_scrolling = pointer_on_viewport && (wheel_moved || self.viewport_scrolling);
        let scrolling =
            self.viewport_scrolling && response.hovered() && scroll.abs() > f32::EPSILON;
        if scrolling {
            self.preview_zoom(1.0 + scroll * 0.002);
        }
        let zoom_drag = self
            .viewport_drag
            .as_ref()
            .is_some_and(|drag| drag.action == DragAction::Zoom);
        self.finish_camera_gestures(self.viewport_drag.is_some(), scrolling || zoom_drag);
        if scrolling && self.pending_zoom.is_some() {
            ui.ctx().request_repaint();
        }
    }

    fn capture_drag_button(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        visible: egui::Rect,
    ) -> Option<egui::Pos2> {
        if ui.input(|input| !input.focused || input.key_pressed(egui::Key::Escape)) {
            self.viewport_press = None;
            return None;
        }
        if let Some((pos, button, modifiers)) = ui.input(|input| {
            input.events.iter().rev().find_map(|event| match event {
                egui::Event::PointerButton {
                    pos,
                    button,
                    modifiers,
                    pressed: true,
                } => Some((*pos, *button, *modifiers)),
                _ => None,
            })
        }) {
            self.viewport_press = visible
                .contains(pos)
                .then(|| self.mouse_mode.drag(button, modifiers))
                .flatten()
                .filter(|_| ui.ctx().layer_id_at(pos) == Some(response.layer_id))
                .map(|action| (button, action));
            if self.viewport_press == Some((button, DragAction::MoveAtoms)) {
                return Some(pos);
            }
        }
        None
    }

    fn preview_zoom(&mut self, factor: f32) {
        let zoom = (self.cam.zoom * factor).clamp(0.05, 50.0);
        if zoom.to_bits() != self.cam.zoom.to_bits() {
            self.cam.zoom = zoom;
            self.pending_zoom = Some(zoom);
            self.dirty = true;
        }
    }

    fn move_viewport_drag(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        visible_rect: egui::Rect,
        pointer_on_viewport: bool,
    ) {
        let pointer = response
            .interact_pointer_pos()
            .filter(|_| pointer_on_viewport);
        if let Some((button, action)) = self
            .viewport_press
            .take_if(|(button, _)| response.drag_started_by(*button))
        {
            // Include movement before egui distinguished a drag from a click.
            let previous = pointer
                .zip(response.total_drag_delta())
                .map(|(pos, delta)| pos - delta);
            self.viewport_drag = Some(ViewportDrag {
                button,
                action,
                previous,
            });
        }
        let Some(drag) = self.viewport_drag.as_mut() else {
            return;
        };
        let button = drag.button;
        let action = drag.action;
        let previous = std::mem::replace(&mut drag.previous, pointer);
        if !response.dragged_by(button) {
            self.viewport_drag = None;
            if !response.drag_stopped_by(button) {
                return;
            }
        }
        let Some((previous, pointer)) = previous.zip(pointer).filter(|&(previous, pointer)| {
            previous != pointer
                && visible_rect.contains(previous)
                && ui.ctx().layer_id_at(previous) == Some(response.layer_id)
        }) else {
            return;
        };
        match action {
            DragAction::Pan => {
                let delta = (pointer - previous) * ui.pixels_per_point();
                let offset = [self.cam.pan[0] + delta.x, self.cam.pan[1] + delta.y];
                if self.execute(Command::Pan(offset)).is_ok() {
                    self.pending_pan = Some(offset);
                }
            }
            DragAction::Zoom => {
                self.preview_zoom(((pointer.y - previous.y) / 400.0).exp());
            }
            DragAction::Rotate => {
                let rect = response.rect;
                let center = rect.center();
                let radius = 0.45 * rect.width().min(rect.height());
                if self.cam.orbit(
                    ((previous - center) / radius).into(),
                    ((pointer - center) / radius).into(),
                ) {
                    self.pending_orientation = Some(self.cam.axes);
                    self.dirty = true;
                }
            }
            DragAction::MoveAtoms => {}
        }
    }

    pub(crate) fn finish_camera_gestures(&mut self, dragging: bool, scrolling: bool) {
        if !dragging {
            if let Some(axes) = self.pending_orientation.take() {
                self.echo_command(&Command::Orientation(axes).console_text(self));
            }
            if let Some(offset) = self.pending_pan.take() {
                self.echo_command(&Command::Pan(offset).console_text(self));
            }
        }
        if !scrolling && let Some(zoom) = self.pending_zoom.take() {
            self.echo_command(&Command::Zoom(zoom).console_text(self));
        }
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "viewport pixels fit exactly in f32"
    )]
    pub(crate) fn on_pick(&mut self, pick: viewport::Pick, width: f32, height: f32) {
        let exact = match pick.result {
            Ok(hit) => hit,
            Err(error) => {
                self.say(format!("GPU pick readback failed: {error}"));
                return;
            }
        };
        if exact == Some(gpu::VOLUME_PICK_SLOT) {
            self.run_command("volume");
            return;
        }
        let pixel = pick.pixel.map(|coord| coord as f32);
        let mut hit = exact;
        if let Some((endpoint, label)) =
            exact.and_then(|id| self.resolve_bond_pick(id, pixel, [width, height]))
        {
            if self.measure_pick.is_none() {
                self.say(format!("pick: {label}"));
            }
            hit = Some(endpoint);
        }
        if self.measure_pick.is_some() && hit.is_none() {
            hit = self.nearest_object_atom(pixel, [width, height]);
        }
        let Some(hit) = hit.and_then(|id| self.resolve_pick(id)) else {
            if self.measure_pick.is_none() && exact.is_none() && self.selection_count() != 0 {
                self.submit(Command::Select(Selection::Clear));
            }
            return;
        };
        let object = hit.identity.object();
        let instance = hit.identity.instance();
        let label = format!(
            "{} [object {}, instance {}]",
            hit.label,
            object.get(),
            instance.get()
        );
        if let Some(surface) = pick.surface
            && let Some(molecule) = &self.mol
        {
            let [x, y, z] =
                self.cam
                    .unproject(pixel, surface.view_depth, molecule.center, [width, height]);
            let primitive = match surface.primitive {
                gpu::SurfacePrimitive::Triangle(index) => format!("triangle {index}"),
                gpu::SurfacePrimitive::Dot(index) => format!("dot {index}"),
            };
            self.say(format!(
                "surface pick: {primitive} at ({x:.3}, {y:.3}, {z:.3}) Å, atom {label} [source #{}]",
                hit.node
            ));
        }
        if self.measure_pick.is_some() {
            self.run_command(&format!("measure point #{}:{}", hit.node, hit.slot));
            return;
        }
        self.submit(Command::Select(Selection::Toggle(hit.identity)));
        self.say(format!("pick: {label}"));
    }

    pub(crate) fn save_viewport_png(&mut self, path: impl AsRef<Path>) {
        self.viewport_exports.push(path.as_ref().to_path_buf());
        if !self.dssp_pending() && !self.imports_pending() {
            self.start_capture_deadline();
        }
    }
}
