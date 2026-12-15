//! Composes the GPU viewport with egui and keeps pick requests tied to its frame.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::Arc,
};

use eframe::{egui_wgpu::RenderState, wgpu};

use egui::{Color32, Pos2, Rect, TextureHandle, TextureId, TextureOptions};
pub use render_data::RenderObject;

use crate::{
    gpu,
    jobs::Job,
    object_tree::NodeId,
    raster,
    render_data::{self, Overlay, Primitive, SurfaceLayer, Sweep},
    representation::Backbone,
    scene::{Camera, Molecule, Representation, Style},
    surface::{
        PreparedSurface, SurfaceDrawMode, SurfaceError, SurfaceGeometry, SurfaceInput,
        coarser_surface_spacing,
    },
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
    pub(crate) effects: [bool; 3],
    gpu: Option<GpuViewport>,
    cpu_texture: Option<TextureHandle>,
    cpu_picks: Vec<i64>,
    layout: Option<Layout>,
    picks: PickQueue,
}

struct GpuViewport {
    preview: Option<gpu::offscreen::Preview>,
    state: RenderState,
    renderer: gpu::Renderer,
    targets: Option<gpu::Targets>,
    texture: Option<TextureId>,
    surfaces: BTreeMap<u64, SurfaceState>,
    surface_issues: Vec<String>,
    surface_work: Option<SurfaceWork>,
    surface_upload: Option<SurfaceUpload>,
    surface_refresh_materials: bool,
    show_surface_preview: bool,
    lighting_dirty: bool,
    viewport_light: [u32; 5],
    volume_key: Option<(Arc<axmol_io::DxGrid>, u32)>,
}

struct SurfaceState {
    key: SurfaceKey,
    displayed_key: Option<SurfaceKey>,
    requested_spacing: f32,
    retry_spacing: Option<f32>,
    prepared: Option<Arc<PreparedSurface>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SurfaceKey {
    topology: axmol_core::TopologyId,
    dots: bool,
    geometry: u64,
}

struct SurfaceWork {
    id: u64,
    key: SurfaceKey,
    job: Job<Result<SurfaceGeometry, SurfaceError>>,
}

struct SurfaceUpload {
    id: u64,
    key: SurfaceKey,
    geometry: gpu::SurfaceRenderer,
    prepared: Arc<PreparedSurface>,
}

impl SurfaceWork {
    fn cancel_if_stale(&self, current_key: Option<SurfaceKey>) {
        if current_key != Some(self.key) {
            self.job.cancel();
        }
    }
}

impl GpuViewport {
    fn clear(&mut self) {
        if let Some(id) = self.texture.take() {
            self.state.renderer.write().free_texture(&id);
        }
        self.targets = None;
        self.preview = None;
        self.renderer.clear_scene();
        self.invalidate_surfaces();
        self.surface_issues.clear();
        self.volume_key = None;
    }

    fn render(
        &mut self,
        frame: &Frame<'_>,
        geometry_changed: bool,
        selection_changed: bool,
        effects: [bool; 3],
    ) -> Result<(), String> {
        let device = self.state.device.clone();
        let queue = self.state.queue.clone();
        let upload_geometry = geometry_changed || self.texture.is_none();
        if upload_geometry
            || self.surface_work_ready()
            || self.surface_has_retry()
            || self.surface_refresh_materials
        {
            self.upload_surfaces(&device, &queue, frame)?;
            self.surface_refresh_materials = false;
        }
        let show_surface_preview = frame.active_has_multiple_frames
            && frame.active_visible
            && frame
                .molecule
                .has_representation(frame.style, Representation::Surface)
            && !self.renderer.surface_exists(u64::from(frame.active_node));
        if upload_geometry || show_surface_preview != self.show_surface_preview {
            self.upload_geometry(&device, &queue, frame, show_surface_preview)?;
            self.show_surface_preview = show_surface_preview;
        }
        if upload_geometry {
            self.upload_volume_geometry(&device, frame.volume);
        }
        for view in frame.draw_data().surfaces(frame.surface_layers) {
            self.renderer
                .update_surface_opacity(&queue, view.id, view.input.style.surface_opacity);
        }
        if upload_geometry || selection_changed {
            self.renderer
                .upload_selection(&device, &frame.draw_data().selection_slots())?;
        }
        let viewport_light = frame.style.lighting().map(f32::to_bits);
        if upload_geometry || self.lighting_dirty || self.viewport_light != viewport_light {
            self.renderer
                .upload_lighting(&device, frame.draw_data().lighting(frame.style))?;
            self.lighting_dirty = false;
            self.viewport_light = viewport_light;
        }
        let filtered = effects.contains(&true);
        if filtered != self.preview.is_some()
            || self
                .targets
                .as_ref()
                .is_none_or(|targets| targets.size != frame.size)
        {
            let targets = gpu::Targets::with_depth(&device, frame.size, filtered)?;
            self.preview = filtered.then(|| gpu::offscreen::Preview::new(&device, &targets));
            let color = self
                .preview
                .as_ref()
                .map_or(&targets.color_view, |p| &p.color);
            let mut egui_renderer = self.state.renderer.write();
            let filter = wgpu::FilterMode::Linear;
            if let Some(id) = self.texture {
                egui_renderer.update_egui_texture_from_wgpu_texture(&device, color, filter, id);
            } else {
                self.texture = Some(egui_renderer.register_native_texture(&device, color, filter));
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
        if let Some(upload) = &mut self.surface_upload {
            upload.geometry.encode_compute(&mut encoder);
        }
        self.renderer
            .encode_transparent(&device, &mut encoder, targets);
        if let Some(preview) = &self.preview {
            preview.encode(
                &queue,
                &mut encoder,
                frame.camera,
                frame.style.lights,
                effects,
            );
        }
        queue.submit([encoder.finish()]);
        Ok(())
    }

    fn upload_geometry(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: &Frame<'_>,
        show_surface_preview: bool,
    ) -> Result<(), String> {
        let (primitives, sweeps) = frame.geometry_with_preview(show_surface_preview)?;
        self.renderer.upload(device, queue, &primitives)?;
        self.renderer.upload_sweeps(device, queue, &sweeps)
    }

    fn upload_surfaces(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: &Frame<'_>,
    ) -> Result<(), String> {
        let mut visible = BTreeSet::new();
        let geometry = frame.draw_data();
        for view in geometry
            .surfaces(frame.surface_layers)
            .filter(|view| view.input.is_enabled())
        {
            visible.insert(view.id);
            let style = view.input.style;
            let key = SurfaceKey {
                topology: view.input.molecule.topology_id,
                dots: style.surface_draw_mode == SurfaceDrawMode::Dots,
                geometry: view.input.cache_key(),
            };
            let state = self.surfaces.entry(view.id).or_insert(SurfaceState {
                key,
                displayed_key: None,
                requested_spacing: style.surface_spacing,
                retry_spacing: Some(style.surface_spacing),
                prepared: None,
            });
            if state.key.topology != key.topology {
                self.renderer.clear_surface(view.id);
                state.prepared = None;
                state.displayed_key = None;
            }
            if state.key != key {
                state.key = key;
                state.retry_spacing =
                    (state.displayed_key != Some(key)).then_some(style.surface_spacing);
            }
            state.requested_spacing = style.surface_spacing;
        }
        self.surfaces.retain(|id, _| visible.contains(id));
        self.renderer.retain_surfaces(|id| visible.contains(&id));
        if self.surface_upload.as_ref().is_some_and(|upload| {
            self.surfaces
                .get(&upload.id)
                .is_none_or(|state| state.key != upload.key)
        }) {
            self.surface_upload = None;
        }
        self.finish_surface_work(device);
        self.start_surface_work(frame);

        for view in geometry.surfaces(frame.surface_layers) {
            if self.renderer.surface_exists(view.id) {
                let pick_base =
                    u32::try_from(view.pick_base).map_err(|_| "scene exceeds GPU pick capacity")?;
                let mut style = view.input.style.clone();
                if self
                    .renderer
                    .surface_geometry(view.id)
                    .is_some_and(gpu::SurfaceRenderer::has_dots)
                {
                    style.surface_draw_mode = SurfaceDrawMode::Dots;
                } else if style.surface_draw_mode == SurfaceDrawMode::Dots {
                    style.surface_draw_mode = SurfaceDrawMode::Solid;
                }
                self.renderer.upload_object_surface_materials(
                    device,
                    queue,
                    view.id,
                    pick_base,
                    view.input.molecule,
                    &style,
                )?;
            }
        }
        Ok(())
    }

    fn finish_surface_work(&mut self, device: &wgpu::Device) {
        let Some(work) = &self.surface_work else {
            return;
        };
        work.cancel_if_stale(self.surfaces.get(&work.id).map(|state| state.key));
        if !work.job.is_finished() {
            return;
        }
        let Some(work) = self.surface_work.take() else {
            return;
        };
        let Some(result) = work.job.finish() else {
            return;
        };
        let mut spacing = None;
        let state = self
            .surfaces
            .get_mut(&work.id)
            .expect("current surface request");
        let result = result
            .map_err(SurfaceError::from)
            .and_then(|geometry| match geometry? {
                SurfaceGeometry::Mesh(Some(mesh)) => {
                    spacing = Some(mesh.grid.spacing);
                    let mut geometry = self.renderer.new_surface_geometry();
                    let previous = self
                        .renderer
                        .surface_geometry(work.id)
                        .zip(state.prepared.as_deref());
                    geometry.prepare_update(device, &mesh, previous)?;
                    self.surface_upload = Some(SurfaceUpload {
                        id: work.id,
                        key: work.key,
                        geometry,
                        prepared: Arc::new(mesh),
                    });
                    Ok(())
                }
                SurfaceGeometry::Dots(Some(dots)) => {
                    let mut geometry = self.renderer.new_surface_geometry();
                    geometry.upload_dots(device, Some(&dots))?;
                    self.renderer.replace_surface_geometry(work.id, geometry);
                    state.prepared = None;
                    state.displayed_key = Some(work.key);
                    Ok(())
                }
                _ => {
                    self.renderer.clear_surface(work.id);
                    state.prepared = None;
                    state.displayed_key = Some(work.key);
                    Ok(())
                }
            });
        if let Err(error) = result {
            if matches!(error, SurfaceError::Budget(_))
                && let Some(next) = spacing.and_then(coarser_surface_spacing)
            {
                state.retry_spacing = Some(next);
            } else {
                self.surface_issues.push(surface_issue(work.id, error));
            }
        }
    }

    fn start_surface_work(&mut self, frame: &Frame<'_>) {
        if self.surface_work.is_some() || self.surface_upload.is_some() {
            return;
        }
        for view in frame.draw_data().surfaces(frame.surface_layers) {
            let Some(state) = self.surfaces.get_mut(&view.id) else {
                continue;
            };
            let Some(spacing) = state.retry_spacing.take() else {
                continue;
            };
            let mut style = view.input.style.clone();
            style.surface_spacing = spacing;
            let molecule = view.input.molecule.clone();
            let mask = view.input.mask.map(<[bool]>::to_vec);
            let previous = state.prepared.clone();
            match Job::spawn("axmol-surface", move |cancel| {
                SurfaceGeometry::prepare_scoped(
                    SurfaceInput {
                        molecule: &molecule,
                        style: &style,
                        mask: mask.as_deref(),
                    },
                    previous.as_deref(),
                    cancel,
                )
            }) {
                Ok(job) => {
                    self.surface_work = Some(SurfaceWork {
                        id: view.id,
                        key: state.key,
                        job,
                    });
                    return;
                }
                Err(error) => self.surface_issues.push(surface_issue(
                    view.id,
                    format!("cannot start surface worker: {error}").into(),
                )),
            }
        }
    }

    fn surface_work_ready(&self) -> bool {
        self.surface_work
            .as_ref()
            .is_some_and(|work| work.job.is_finished())
    }

    fn surface_has_retry(&self) -> bool {
        self.surface_work.is_none()
            && self.surface_upload.is_none()
            && self
                .surfaces
                .values()
                .any(|state| state.retry_spacing.is_some())
    }

    fn cancel_surfaces(&mut self) -> bool {
        let mut cancelled = false;
        if let Some(work) = &self.surface_work
            && !work.job.is_cancelled()
        {
            work.job.cancel();
            cancelled = true;
        }
        cancelled |= self.surface_upload.take().is_some();
        for state in self.surfaces.values_mut() {
            cancelled |= state.retry_spacing.take().is_some();
        }
        cancelled
    }

    fn invalidate_surfaces(&mut self) {
        if let Some(work) = &self.surface_work {
            work.job.cancel();
        }
        self.surface_upload = None;
        self.surfaces.clear();
        self.renderer.retain_surfaces(|_| false);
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
            self.surface_issues.push(error);
        }
        self.volume_key = Some((Arc::clone(&volume.grid), level));
    }

    fn poll_surface(&mut self) -> (bool, Vec<String>) {
        let device = &self.state.device;
        let queue = &self.state.queue;
        if self.surface_work_ready()
            && self
                .surface_work
                .as_ref()
                .is_some_and(|work| work.job.is_cancelled())
        {
            self.surface_work = None;
        }
        let mut redraw = self.surface_work_ready() || self.surface_has_retry();
        if let Some(upload) = &mut self.surface_upload {
            match upload.geometry.poll_status(device, queue) {
                Some(Ok(gpu::SurfaceProgress::Resized)) => redraw = true,
                Some(Ok(gpu::SurfaceProgress::Ready(spacing))) => {
                    let upload = self.surface_upload.take().expect("polled surface upload");
                    redraw = true;
                    let id = upload.id;
                    let state = self.surfaces.get_mut(&id).expect("pending visible surface");
                    let requested = state.requested_spacing;
                    state.prepared = Some(upload.prepared);
                    state.displayed_key = Some(upload.key);
                    self.renderer.replace_surface_geometry(id, upload.geometry);
                    self.surface_refresh_materials = true;
                    if spacing > requested {
                        self.surface_issues.push(format!(
                            "surface rendered at {spacing:.3} Å (requested {requested:.3} Å) to fit the surface budget {}",
                            surface_target(id)
                        ));
                    }
                }
                Some(Err(error)) => {
                    let upload = self.surface_upload.take().expect("polled surface upload");
                    let id = upload.id;
                    let state = self.surfaces.get_mut(&id).expect("pending visible surface");
                    if matches!(error, SurfaceError::Budget(_)) {
                        state.retry_spacing =
                            upload.geometry.spacing().and_then(coarser_surface_spacing);
                    }
                    redraw = true;
                    if state.retry_spacing.is_none() {
                        self.surface_issues.push(surface_issue(id, error));
                    }
                }
                None => {}
            }
        }
        if let Some(issue) = self.renderer.take_render_issue(device, queue) {
            self.surface_issues.push(issue);
        }
        (redraw, std::mem::take(&mut self.surface_issues))
    }

    fn molecular_surface_pending(&self) -> bool {
        self.surface_work
            .as_ref()
            .is_some_and(|work| !work.job.is_cancelled())
            || self.surface_upload.is_some()
            || self
                .surfaces
                .values()
                .any(|state| state.retry_spacing.is_some())
    }

    fn surface_status_pending(&self) -> bool {
        self.molecular_surface_pending() || self.renderer.volume_status_pending()
    }

    fn supports_transparency(&self) -> bool {
        self.renderer.supports_transparency()
    }
}

fn surface_target(id: u64) -> String {
    let source = SurfaceLayer::source_from_id(id);
    if id == source {
        format!("[object #{source}]")
    } else {
        format!("[selection surface on object #{source}]")
    }
}

fn surface_issue(id: u64, error: SurfaceError) -> String {
    let target = surface_target(id);
    match error {
        SurfaceError::Budget(message) => {
            format!("{target} {message}. Narrow the surface selection or hide distant atoms")
        }
        error @ SurfaceError::Invalid(_) => format!("{target} {error}"),
    }
}

impl Drop for GpuViewport {
    fn drop(&mut self) {
        self.clear();
    }
}

pub struct Frame<'a> {
    pub active_node: NodeId,
    pub molecule: &'a Molecule,
    pub active_visible: bool,
    pub active_has_multiple_frames: bool,
    pub camera: &'a Camera,
    pub style: &'a Style,
    pub size: [u32; 2],
    pub overlay: Option<&'a Overlay>,
    pub backbone: Option<&'a Backbone>,
    pub volume: Option<&'a Volume>,
    pub additional: &'a [RenderObject<'a>],
    pub surface_layers: &'a [SurfaceLayer],
}

impl Frame<'_> {
    fn objects(&self) -> impl Iterator<Item = RenderObject<'_>> + Clone {
        self.active_visible
            .then_some(RenderObject {
                node: self.active_node,
                molecule: self.molecule,
                style: self.style,
                backbone: self.backbone,
            })
            .into_iter()
            .chain(self.additional.iter().copied())
    }

    fn draw_data(&self) -> render_data::Geometry<impl Iterator<Item = RenderObject<'_>> + Clone> {
        render_data::Geometry(self.objects())
    }

    #[cfg(test)]
    pub(crate) fn geometry(&self) -> Result<(Vec<Primitive>, Vec<Sweep>), String> {
        self.geometry_with_preview(false)
    }

    fn geometry_with_preview(
        &self,
        show_surface_preview: bool,
    ) -> Result<(Vec<Primitive>, Vec<Sweep>), String> {
        let (mut primitives, sweeps) = self.draw_data().geometry()?;
        if self.active_visible && self.active_has_multiple_frames {
            let active = RenderObject {
                node: self.active_node,
                molecule: self.molecule,
                style: self.style,
                backbone: self.backbone,
            };
            active.append_protein_preview(&mut primitives, &sweeps, show_surface_preview);
        }
        Ok((primitives, sweeps))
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

    pub fn supports_transparency(&self) -> Option<bool> {
        self.gpu.as_ref().map(GpuViewport::supports_transparency)
    }

    pub fn with_gpu(state: RenderState) -> Result<Self, String> {
        let renderer = gpu::Renderer::new(&state.adapter, &state.device)?;
        Ok(Self {
            gpu: Some(GpuViewport {
                preview: None,
                state,
                renderer,
                targets: None,
                texture: None,
                volume_key: None,
                surfaces: BTreeMap::new(),
                surface_issues: Vec::new(),
                surface_work: None,
                surface_upload: None,
                surface_refresh_materials: false,
                show_surface_preview: false,
                lighting_dirty: true,
                viewport_light: [0; 5],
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

    pub(crate) fn aspect_ratio(&self) -> Option<f32> {
        self.layout.map(|layout| {
            let rect = layout.rect();
            if rect.width() > 0.0 && rect.height() > 0.0 {
                rect.width() / rect.height()
            } else {
                1.0
            }
        })
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "the GPU viewport fits in the f32 pixel range"
    )]
    pub(crate) fn pixel_height(&self) -> Option<f32> {
        self.layout
            .filter(|layout| layout.size[1] > 0)
            .map(|layout| layout.size[1] as f32)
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
            match gpu.render(frame, geometry_changed, selection_changed, self.effects) {
                Ok(()) => {
                    self.cpu_texture = None;
                    self.cpu_picks = Vec::new();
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
        let mut cpu = raster::render_lit_primitives(
            frame.molecule.center,
            frame.camera,
            &frame.draw_data().lighting(frame.style),
            frame.size,
            frame
                .draw_data()
                .primitives()
                .into_iter()
                .chain(frame.overlay.map(Overlay::line)),
            [0; 4],
        );
        cpu.outline_selection(
            &frame.draw_data().selection_slots(),
            frame.style.selection_color,
        );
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

    pub fn poll_surface(&mut self, ctx: &egui::Context) -> (bool, Vec<String>) {
        let Some(gpu) = self.gpu.as_mut() else {
            return (false, Vec::new());
        };
        let update = gpu.poll_surface();
        if gpu.surface_status_pending() || gpu.surface_work.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
        update
    }

    pub(crate) fn cancel_surfaces(&mut self) -> bool {
        self.gpu.as_mut().is_some_and(GpuViewport::cancel_surfaces)
    }

    pub(crate) fn invalidate_surfaces(&mut self) {
        if let Some(gpu) = &mut self.gpu {
            gpu.invalidate_surfaces();
        }
    }

    pub(crate) fn invalidate_lighting(&mut self) {
        if let Some(gpu) = &mut self.gpu {
            gpu.lighting_dirty = true;
        }
    }

    pub(crate) fn forget_surface(&mut self, node: NodeId) {
        if let Some(gpu) = &mut self.gpu {
            let matches_source = |id| SurfaceLayer::source_from_id(id) == u64::from(node);
            if let Some(work) = &gpu.surface_work
                && matches_source(work.id)
            {
                work.job.cancel();
            }
            gpu.surfaces.retain(|&id, _| !matches_source(id));
            if gpu
                .surface_upload
                .as_ref()
                .is_some_and(|upload| matches_source(upload.id))
            {
                gpu.surface_upload = None;
            }
            gpu.renderer.retain_surfaces(|id| !matches_source(id));
        }
    }

    pub fn surface_status_pending(&self) -> bool {
        self.gpu
            .as_ref()
            .is_some_and(GpuViewport::surface_status_pending)
    }

    pub(crate) fn molecular_surface_pending(&self) -> bool {
        self.gpu
            .as_ref()
            .is_some_and(GpuViewport::molecular_surface_pending)
    }

    pub fn paint(&self, painter: &egui::Painter, rect: Rect) {
        let id = self
            .gpu
            .as_ref()
            .and_then(|gpu| gpu.texture)
            .or_else(|| self.cpu_texture.as_ref().map(TextureHandle::id));
        if let Some(id) = id {
            let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
            painter.image(id, rect, uv, Color32::WHITE);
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

    pub(crate) fn cancel_picks(&mut self) {
        self.picks.invalidate();
    }

    pub(crate) fn has_pending_picks(&self) -> bool {
        !self.picks.requests.is_empty()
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
    fn surface_completion_requires_the_same_visible_geometry_key() {
        let mut tree = crate::object_tree::ObjectTree::default();
        let node = tree.add_source("surface").unwrap();
        let topology = axmol_core::TopologyBuilder::new().build().unwrap();
        let key = SurfaceKey {
            topology: topology.identity(),
            dots: false,
            geometry: 1,
        };
        let other_topology = axmol_core::TopologyBuilder::new().build().unwrap();
        for current_key in [
            Some(key),
            Some(SurfaceKey { geometry: 2, ..key }),
            Some(SurfaceKey {
                topology: other_topology.identity(),
                ..key
            }),
            None,
        ] {
            let work = SurfaceWork {
                id: u64::from(node),
                key,
                job: Job::spawn("surface-test", |_| Ok(SurfaceGeometry::Mesh(None))).unwrap(),
            };
            work.cancel_if_stale(current_key);
            assert_eq!(work.job.finish().is_some(), current_key == Some(key));
        }
    }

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
        let (_, device, queue) = gpu::offscreen::request_device(wgpu::Features::empty()).unwrap();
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
        gpu::offscreen::wait(&device, None).unwrap();
        assert!(view.picks.try_get().is_none());
        assert!(view.picks.requests.is_empty());
    }
}
