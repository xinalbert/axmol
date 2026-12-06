//! Composes the GPU viewport with egui and keeps pick requests tied to its frame.

use std::{collections::VecDeque, sync::Arc};

use eframe::{egui_wgpu::RenderState, wgpu};
use egui::{Color32, Pos2, Rect, TextureHandle, TextureId, TextureOptions};

use crate::{
    gpu, raster,
    render_data::{self, Overlay, Primitive, Sweep},
    representation::Backbone,
    scene::{Camera, Molecule, Representation, Style},
    surface::{PreparedSurface, PreparedSurfaceDots, SurfaceDrawMode, SurfaceError},
    volume::Volume,
};

#[derive(Clone, Copy, PartialEq)]
pub struct Layout {
    bounds: Rect,
    scale: f32,
    pub size: [u32; 2],
}

impl Layout {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "bounds are rounded physical pixels"
    )]
    pub fn new(bounds: Rect, scale: f32) -> Self {
        Self {
            bounds,
            scale,
            size: [
                bounds.width().max(0.0) as u32,
                bounds.height().max(0.0) as u32,
            ],
        }
    }

    pub fn rect(self) -> Rect {
        Rect::from_min_max(self.bounds.min / self.scale, self.bounds.max / self.scale)
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "point is checked against pixel bounds"
    )]
    pub fn pixel(self, pos: Pos2) -> Option<[u32; 2]> {
        let pos = pos * self.scale;
        (pos.x >= self.bounds.min.x
            && pos.y >= self.bounds.min.y
            && pos.x < self.bounds.max.x
            && pos.y < self.bounds.max.y)
            .then_some({
                [
                    (pos.x - self.bounds.min.x) as u32,
                    (pos.y - self.bounds.min.y) as u32,
                ]
            })
    }
}

#[derive(Default)]
pub struct Viewport {
    gpu: Option<GpuViewport>,
    cpu_texture: Option<TextureHandle>,
    cpu_picks: Vec<i64>,
    layout: Option<Layout>,
    picks: PickQueue,
}

struct GpuViewport {
    state: RenderState,
    renderer: gpu::Renderer,
    targets: Option<gpu::Targets>,
    texture: Option<TextureId>,
    surface_key: Option<u64>,
    surface_dots_key: Option<u64>,
    surface_issue: Option<String>,
    surface_retry_spacing: Option<f32>,
    volume_key: Option<(Arc<axmol_io::DxGrid>, u32)>,
}

impl GpuViewport {
    fn clear(&mut self) {
        if let Some(id) = self.texture.take() {
            self.state.renderer.write().free_texture(&id);
        }
        self.targets = None;
        self.renderer.clear_scene();
        self.surface_key = None;
        self.surface_dots_key = None;
        self.surface_issue = None;
        self.surface_retry_spacing = None;
        self.volume_key = None;
    }

    fn render(
        &mut self,
        frame: &Frame<'_>,
        geometry_changed: bool,
        selection_changed: bool,
    ) -> Result<(), String> {
        let device = self.state.device.clone();
        let queue = self.state.queue.clone();
        let upload_geometry = geometry_changed || self.texture.is_none();
        if upload_geometry {
            self.upload_geometry(&device, &queue, frame)?;
            self.upload_surface_geometry(&device, frame);
            self.upload_volume_geometry(&device, frame.volume);
            self.upload_surface_materials(&device, &queue, frame)?;
        } else if let Some(spacing) = self.surface_retry_spacing.take() {
            self.build_surface(&device, frame, spacing);
            self.upload_surface_materials(&device, &queue, frame)?;
        }
        if upload_geometry || selection_changed {
            self.renderer
                .upload_selection(&device, &frame.selection_slots())?;
        }
        if self
            .targets
            .as_ref()
            .is_none_or(|targets| targets.size != frame.size)
        {
            let targets = gpu::Targets::new(&device, frame.size)?;
            let mut egui_renderer = self.state.renderer.write();
            let filter = wgpu::FilterMode::Linear;
            if let Some(id) = self.texture {
                egui_renderer.update_egui_texture_from_wgpu_texture(
                    &device,
                    &targets.color_view,
                    filter,
                    id,
                );
            } else {
                self.texture = Some(egui_renderer.register_native_texture(
                    &device,
                    &targets.color_view,
                    filter,
                ));
            }
            self.targets = Some(targets);
        }
        let targets = self.targets.as_mut().expect("viewport targets allocated");
        self.renderer.prepare_frame(
            &queue,
            targets,
            frame.camera,
            frame.molecule.center,
            frame.style,
            frame.overlay.map(Overlay::line),
        )?;
        // The host submits egui's composition on this same queue after UI.
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        self.renderer
            .encode(&device, &mut encoder, targets, frame.style, None);
        queue.submit([encoder.finish()]);
        Ok(())
    }

    fn upload_geometry(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: &Frame<'_>,
    ) -> Result<(), String> {
        let (primitives, sweeps) = frame.geometry()?;
        self.renderer.upload(device, queue, &primitives)?;
        self.renderer.upload_sweeps(device, queue, &sweeps)
    }

    fn upload_surface_geometry(&mut self, device: &wgpu::Device, frame: &Frame<'_>) {
        if !frame.active_visible {
            self.renderer.clear_surface();
            let _ = self.renderer.upload_surface_dots(device, None);
            self.surface_key = None;
            self.surface_dots_key = None;
            self.surface_issue = None;
            self.surface_retry_spacing = None;
            return;
        }
        if frame.style.surface_draw_mode == SurfaceDrawMode::Dots {
            let dots_key = PreparedSurfaceDots::cache_key(frame.molecule, frame.style);
            let dots_changed = self.surface_dots_key != Some(dots_key);
            if self.surface_key.is_some() || dots_changed {
                self.renderer.clear_surface();
                self.surface_key = None;
                self.surface_retry_spacing = None;
            }
            if dots_changed {
                match PreparedSurfaceDots::build(frame.molecule, frame.style) {
                    Ok(prepared) => {
                        match self.renderer.upload_surface_dots(device, prepared.as_ref()) {
                            Ok(()) => self.surface_issue = None,
                            Err(error) => {
                                let _ = self.renderer.upload_surface_dots(device, None);
                                self.surface_issue = Some(error);
                            }
                        }
                    }
                    Err(error) => {
                        let _ = self.renderer.upload_surface_dots(device, None);
                        self.surface_issue = Some(error);
                    }
                }
                self.surface_dots_key = Some(dots_key);
            }
            return;
        }

        let _ = self.renderer.upload_surface_dots(device, None);
        self.surface_dots_key = None;
        let surface_key = PreparedSurface::cache_key(frame.molecule, frame.style);
        if self.surface_key != Some(surface_key) {
            self.renderer.clear_surface();
            self.surface_retry_spacing = None;
            self.build_surface(device, frame, frame.style.surface_spacing);
            self.surface_key = Some(surface_key);
        } else if let Some(spacing) = self.surface_retry_spacing.take() {
            self.build_surface(device, frame, spacing);
        }
    }

    fn build_surface(&mut self, device: &wgpu::Device, frame: &Frame<'_>, spacing: f32) {
        let mut style = frame.style.clone();
        style.surface_spacing = spacing;
        self.surface_issue = None;
        loop {
            let result = PreparedSurface::build(frame.molecule, &style).and_then(|prepared| {
                if let Some(prepared) = prepared {
                    self.renderer.upload_surface(device, &prepared)?;
                }
                Ok(())
            });
            match result {
                Ok(()) => return,
                Err(SurfaceError::Budget(message)) => {
                    if let Some(next) = coarser_surface_spacing(style.surface_spacing) {
                        style.surface_spacing = next;
                        continue;
                    }
                    self.surface_issue = Some(surface_budget_diagnostic(message));
                }
                Err(error) => self.surface_issue = Some(error.to_string()),
            }
            self.renderer.clear_surface();
            return;
        }
    }

    fn upload_surface_materials(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: &Frame<'_>,
    ) -> Result<(), String> {
        let mut materials = if frame.active_visible
            && frame
                .molecule
                .has_representation(frame.style, Representation::Surface)
        {
            render_data::surface_materials(frame.molecule)
        } else {
            Vec::new()
        };
        if materials.is_empty() && frame.volume.is_some() {
            materials.push([0.0; 4]);
        }
        self.renderer
            .upload_surface_materials(device, queue, &materials)
    }

    fn upload_volume_geometry(&mut self, device: &wgpu::Device, volume: Option<&Volume>) {
        let Some(volume) = volume else {
            if self.volume_key.take().is_some() {
                let _ = self.renderer.upload_volume(device, None);
            }
            return;
        };
        let level = volume.level.to_bits();
        if self
            .volume_key
            .as_ref()
            .is_some_and(|(grid, old_level)| Arc::ptr_eq(grid, &volume.grid) && *old_level == level)
        {
            return;
        }
        if let Err(error) = self
            .renderer
            .upload_volume(device, Some((&volume.grid, volume.level)))
        {
            let _ = self.renderer.upload_volume(device, None);
            self.surface_issue = Some(error);
        }
        self.volume_key = Some((Arc::clone(&volume.grid), level));
    }

    fn poll_surface(&mut self, requested_spacing: f32) -> (bool, Option<String>) {
        let device = &self.state.device;
        let queue = &self.state.queue;
        let mut redraw = false;
        let message = match self.renderer.poll_surface(device, queue) {
            Some(Ok(gpu::SurfaceProgress::Resized)) => {
                redraw = true;
                None
            }
            Some(Ok(gpu::SurfaceProgress::Ready(spacing))) => {
                redraw = true;
                (spacing > requested_spacing).then(|| format!(
                    "surface rendered at {spacing:.3} Å (requested {requested_spacing:.3} Å) to fit the surface budget"
                ))
            }
            Some(Err(SurfaceError::Budget(message))) => {
                self.surface_retry_spacing = self
                    .renderer
                    .surface_spacing()
                    .and_then(coarser_surface_spacing);
                redraw = self.surface_retry_spacing.is_some();
                if redraw {
                    self.renderer.clear_surface();
                    None
                } else {
                    Some(surface_budget_diagnostic(message))
                }
            }
            Some(Err(error)) => Some(error.to_string()),
            _ => None,
        };
        let issue = message
            .or_else(|| self.surface_issue.take())
            .or_else(|| self.renderer.take_render_issue(device, queue));
        (redraw, issue)
    }

    fn surface_status_pending(&self) -> bool {
        self.surface_retry_spacing.is_some() || self.renderer.surface_status_pending()
    }

    fn supports_surface_transparency(&self) -> bool {
        self.renderer.supports_surface_transparency()
    }
}

fn coarser_surface_spacing(spacing: f32) -> Option<f32> {
    (spacing < 1.0).then(|| (spacing * 1.25).min(1.0))
}

fn surface_budget_diagnostic(message: String) -> String {
    message + ". Narrow the surface selection or hide distant atoms"
}

impl Drop for GpuViewport {
    fn drop(&mut self) {
        self.clear();
    }
}

pub struct Frame<'a> {
    pub molecule: &'a Molecule,
    pub active_visible: bool,
    pub camera: &'a Camera,
    pub style: &'a Style,
    pub size: [u32; 2],
    pub overlay: Option<&'a Overlay>,
    pub backbone: Option<&'a Backbone>,
    pub volume: Option<&'a Volume>,
    pub additional: &'a [RenderObject<'a>],
}

#[derive(Clone, Copy)]
pub struct RenderObject<'a> {
    pub molecule: &'a Molecule,
    pub style: &'a Style,
    pub backbone: Option<&'a Backbone>,
}

impl RenderObject<'_> {
    pub fn residue_slots(self) -> usize {
        self.backbone.map_or(0, |backbone| backbone.anchors.len())
    }

    pub fn first_bond_slot(self) -> usize {
        self.molecule.atoms.len() + self.residue_slots()
    }

    pub fn pick_slots(self) -> usize {
        self.first_bond_slot() + self.molecule.bonds.len()
    }
}

impl Frame<'_> {
    fn objects(&self) -> impl Iterator<Item = RenderObject<'_>> {
        self.active_visible
            .then_some(RenderObject {
                molecule: self.molecule,
                style: self.style,
                backbone: self.backbone,
            })
            .into_iter()
            .chain(self.additional.iter().copied())
    }

    fn selection_slots(&self) -> Vec<u32> {
        if !self
            .objects()
            .any(|view| view.molecule.highlight_selection && view.molecule.selected.contains(&true))
        {
            return Vec::new();
        }
        let mut slots = Vec::new();
        for view in self.objects() {
            render_data::append_selection_slots(&mut slots, view.molecule, view.residue_slots());
        }
        slots
    }

    fn primitives(&self) -> Vec<Primitive> {
        let mut primitives = Vec::new();
        let mut offset = 0;
        for view in self.objects() {
            let start = primitives.len();
            primitives.extend(render_data::primitives(
                view.molecule,
                view.style,
                view.residue_slots(),
            ));
            for primitive in &mut primitives[start..] {
                primitive.offset_pick_slots(offset);
            }
            offset += view.pick_slots();
        }
        primitives
    }

    pub(super) fn geometry(&self) -> Result<(Vec<Primitive>, Vec<Sweep>), String> {
        let mut sweeps = Vec::new();
        let mut offset = 0;
        for view in self.objects() {
            let base = u32::try_from(offset).map_err(|_| "scene exceeds GPU pick capacity")?;
            offset += view.pick_slots();
            if offset > gpu::VOLUME_PICK_SLOT {
                return Err("scene exceeds GPU pick capacity".into());
            }
            if let Some(backbone) = view.backbone {
                let start = sweeps.len();
                sweeps.extend(render_data::sweeps(backbone, view.molecule, view.style)?);
                for sweep in &mut sweeps[start..] {
                    sweep.id += base;
                }
            }
        }
        Ok((self.primitives(), sweeps))
    }
}

#[derive(Default)]
struct PickQueue {
    requests: VecDeque<([u32; 2], gpu::PickReadback)>,
}

impl PickQueue {
    // The ID attachment and its coordinate mapping describe only one frame.
    // Dropping the receivers cancels delivery while wgpu finishes the copies.
    fn invalidate(&mut self) {
        self.requests.clear();
    }

    fn try_get(&mut self) -> Option<Pick> {
        let (pixel, request) = self.requests.front()?;
        let hit = request.try_get_hit()?;
        let pixel = *pixel;
        self.requests.pop_front();
        let surface = hit.as_ref().ok().and_then(|hit| hit.as_ref()?.surface);
        let result = hit.map(|hit| hit.map(|hit| hit.slot));
        Some(Pick {
            pixel,
            result,
            surface,
        })
    }
}

pub struct Pick {
    pub pixel: [u32; 2],
    pub result: Result<Option<usize>, String>,
    pub surface: Option<gpu::SurfaceHit>,
}

impl Viewport {
    pub fn gpu_enabled(&self) -> bool {
        self.gpu.is_some()
    }

    pub fn supports_surface_transparency(&self) -> Option<bool> {
        self.gpu
            .as_ref()
            .map(GpuViewport::supports_surface_transparency)
    }

    pub fn with_gpu(state: RenderState) -> Result<Self, String> {
        let renderer = gpu::Renderer::new(&state.adapter, &state.device)?;
        Ok(Self {
            gpu: Some(GpuViewport {
                state,
                renderer,
                targets: None,
                texture: None,
                surface_key: None,
                surface_dots_key: None,
                volume_key: None,
                surface_issue: None,
                surface_retry_spacing: None,
            }),
            ..Default::default()
        })
    }

    pub fn set_layout(&mut self, layout: Layout) -> bool {
        let changed = self.layout != Some(layout);
        if changed {
            self.picks.invalidate();
            self.layout = Some(layout);
        }
        changed
    }

    pub(super) fn aspect_ratio(&self) -> Option<f32> {
        self.layout.map(|layout| {
            let rect = layout.rect();
            if rect.width() > 0.0 && rect.height() > 0.0 {
                rect.width() / rect.height()
            } else {
                1.0
            }
        })
    }

    pub fn clear(&mut self) {
        self.picks.invalidate();
        self.cpu_texture = None;
        self.cpu_picks = Vec::new();
        if let Some(gpu) = &mut self.gpu {
            gpu.clear();
        }
    }

    pub fn render(
        &mut self,
        ctx: &egui::Context,
        frame: &Frame<'_>,
        geometry_changed: bool,
        selection_changed: bool,
        invalidate_picks: bool,
    ) -> Option<String> {
        // Selection-only redraws preserve the slot mapping of copies already submitted.
        if invalidate_picks {
            self.picks.invalidate();
        }
        let error = if let Some(gpu) = &mut self.gpu {
            match gpu.render(frame, geometry_changed, selection_changed) {
                Ok(()) => {
                    self.cpu_texture = None;
                    self.cpu_picks = Vec::new();
                    if gpu.surface_status_pending() {
                        ctx.request_repaint();
                    }
                    return None;
                }
                Err(error) => {
                    self.picks.invalidate();
                    gpu.clear();
                    Some(error)
                }
            }
        } else {
            None
        };
        let mut cpu = raster::render_primitives(
            frame.molecule.center,
            frame.camera,
            frame.style,
            frame.size,
            frame
                .primitives()
                .into_iter()
                .chain(frame.overlay.map(Overlay::line)),
        );
        cpu.outline_selection(&frame.selection_slots(), frame.style.selection_color);
        self.cpu_picks = std::mem::take(&mut cpu.pick_id);
        let image = cpu.to_color_image();
        if let Some(texture) = &mut self.cpu_texture {
            texture.set(image, TextureOptions::LINEAR);
        } else {
            self.cpu_texture =
                Some(ctx.load_texture("AXMol CPU viewport", image, TextureOptions::LINEAR));
        }
        error
    }

    pub fn poll_surface(
        &mut self,
        ctx: &egui::Context,
        requested_spacing: f32,
    ) -> (bool, Option<String>) {
        let Some(gpu) = self.gpu.as_mut() else {
            return (false, None);
        };
        let update = gpu.poll_surface(requested_spacing);
        if gpu.surface_status_pending() {
            ctx.request_repaint();
        }
        update
    }

    pub fn surface_status_pending(&self) -> bool {
        self.gpu
            .as_ref()
            .is_some_and(GpuViewport::surface_status_pending)
    }

    pub fn paint(&self, painter: &egui::Painter, rect: Rect, background: [f32; 3]) {
        let id = self
            .gpu
            .as_ref()
            .and_then(|gpu| gpu.texture)
            .or_else(|| self.cpu_texture.as_ref().map(TextureHandle::id));
        if let Some(id) = id {
            let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
            painter.image(id, rect, uv, Color32::WHITE);
        } else {
            let [r, g, b] = raster::to_u8(background);
            painter.rect_filled(rect, 0.0, Color32::from_rgb(r, g, b));
        }
    }

    pub fn click(&mut self, layout: Layout, pos: Pos2) -> Option<Pick> {
        let pixel = layout.pixel(pos)?;
        if let Some(gpu) = &self.gpu
            && let Some(targets) = &gpu.targets
        {
            self.picks.requests.push_back((
                pixel,
                targets.request_pick(&gpu.state.device, &gpu.state.queue, pixel),
            ));
            return None;
        }
        let index = pixel[1] as usize * layout.size[0] as usize + pixel[0] as usize;
        let hit = self
            .cpu_picks
            .get(index)
            .and_then(|&slot| usize::try_from(slot).ok());
        Some(Pick {
            pixel,
            result: Ok(hit),
            surface: None,
        })
    }

    pub fn poll_pick(&mut self, ctx: &egui::Context) -> Option<Pick> {
        if self.picks.requests.is_empty() {
            return None;
        }
        if let Some(gpu) = &self.gpu
            && let Err(error) = gpu.state.device.poll(wgpu::PollType::Poll)
        {
            let (pixel, _) = self.picks.requests.pop_front()?;
            return Some(Pick {
                pixel,
                result: Err(error.to_string()),
                surface: None,
            });
        }
        if let Some(pick) = self.picks.try_get() {
            return Some(pick);
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(8));
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn physical_pixel_mapping_uses_rounded_bounds_and_excludes_far_edges() {
        let logical = Rect::from_min_max(pos2(1.3, 0.8), pos2(3.6, 2.6));
        let scale = 1.5;
        let layout = Layout::new(crate::capture::pixel_bounds(logical, scale), scale);
        assert_eq!(layout.size, [3, 3]);
        assert_eq!(layout.pixel(pos2(2.1 / scale, 1.1 / scale)), Some([0, 0]));
        assert_eq!(layout.pixel(pos2(4.9 / scale, 3.9 / scale)), Some([2, 2]));
        assert_eq!(layout.pixel(pos2(5.0 / scale, 3.0 / scale)), None);
        assert_eq!(layout.pixel(pos2(2.5 / scale, 4.0 / scale)), None);
        let empty = Layout::new(Rect::from_min_max(Pos2::ZERO, pos2(0.0, 1.0)), scale);
        assert_eq!(empty.pixel(Pos2::ZERO), None);
    }

    #[test]
    #[ignore = "requires a native wgpu adapter"]
    fn layout_changes_discard_in_flight_picks() {
        let (_, device, queue) = gpu::tests::device();
        let targets = gpu::Targets::new(&device, [4, 4]).unwrap();
        let mut view = Viewport::default();
        let bounds = Rect::from_min_max(Pos2::ZERO, pos2(4.0, 4.0));
        let layout = Layout::new(bounds, 1.0);
        assert!(view.set_layout(layout));
        let pick = targets.request_pick(&device, &queue, [1, 1]);
        view.picks.requests.push_back(([1, 1], pick));
        assert!(!view.set_layout(layout));
        assert_eq!(view.picks.requests.len(), 1);
        assert!(view.set_layout(Layout::new(bounds, 2.0)));
        gpu::tests::wait(&device);
        assert!(view.picks.try_get().is_none());
        assert!(view.picks.requests.is_empty());
    }
}
