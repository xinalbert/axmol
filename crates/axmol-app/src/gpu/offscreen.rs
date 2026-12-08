//! Windowless rendering into the shared molecular color attachment.

use std::{
    fmt,
    path::Path,
    sync::mpsc,
    time::{Duration, Instant},
};

use crate::{
    render_data::{self, Geometry, RenderObject},
    scene::{Camera, Representation, Style},
    surface::{SurfaceError, SurfaceGeometry, coarser_surface_spacing},
};

use super::{Renderer, SurfaceDrawOptions, SurfaceProgress, Targets, extent};

const MAX_PIXELS: u64 = 4096 * 4096;
const TIMEOUT: Duration = Duration::from_secs(30);

/// Device and pipelines are retained per rendering session.
pub struct Offscreen {
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
    targets: Option<Targets>,
    backend: wgpu::Backend,
}

impl fmt::Debug for Offscreen {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Offscreen")
            .field("backend", &self.backend)
            .finish_non_exhaustive()
    }
}

pub struct Image<'a, I> {
    pub geometry: Geometry<I>,
    pub camera: &'a Camera,
    pub style: &'a Style,
    pub size: [u32; 2],
    pub center: [f32; 3],
    pub volume: Option<(&'a axmol_io::DxGrid, f32)>,
}

impl Offscreen {
    pub fn new() -> Result<Self, String> {
        let (adapter, device, queue) = request_device(wgpu::Features::empty())?;
        let backend = adapter.get_info().backend;
        let renderer = checked_gpu(&device, || Renderer::new(&adapter, &device))?;
        Ok(Self {
            device,
            queue,
            renderer,
            targets: None,
            backend,
        })
    }

    pub fn write_png<'a>(
        &mut self,
        path: &Path,
        image: Image<'_, impl Iterator<Item = RenderObject<'a>> + Clone>,
    ) -> Result<&'static str, String> {
        let size = image.size;
        let mut pixels = self.render_rgba(image)?;
        straight_alpha(&mut pixels);
        write_rgba_png(path, size, &pixels).map_err(|error| error.to_string())?;
        Ok(self.backend.to_str())
    }

    /// Returns tightly packed, premultiplied RGBA from the molecular color target.
    pub fn render_rgba<'a>(
        &mut self,
        image: Image<'_, impl Iterator<Item = RenderObject<'a>> + Clone>,
    ) -> Result<Vec<u8>, String> {
        validate_size(image.size)?;
        let device = self.device.clone();
        checked_gpu(&device, || self.render(image))
    }

    fn render<'a>(
        &mut self,
        image: Image<'_, impl Iterator<Item = RenderObject<'a>> + Clone>,
    ) -> Result<Vec<u8>, String> {
        let device = &self.device;
        let queue = &self.queue;
        // Reset all per-image uploads on both success and failure. The device
        // and immutable pipelines are retained.
        self.renderer.clear_scene();
        let result = (|| {
            let (primitives, sweeps) = image.geometry.geometry()?;
            if primitives.is_empty()
                && sweeps.is_empty()
                && image.volume.is_none()
                && !image.geometry.0.clone().any(has_surface)
            {
                return Err("scene has no visible molecular geometry to export".into());
            }
            if self
                .targets
                .as_ref()
                .is_none_or(|target| target.size != image.size)
            {
                self.targets = Some(Targets::new(device, image.size)?);
            }
            let targets = self.targets.as_mut().ok_or("missing offscreen target")?;
            self.renderer.upload(device, queue, &primitives)?;
            self.renderer.upload_sweeps(device, queue, &sweeps)?;
            self.renderer
                .upload_selection(device, &image.geometry.selection_slots())?;
            self.renderer.upload_volume(device, image.volume)?;

            let mut offset = 0;
            let mut surfaces = Vec::new();
            for view in image.geometry.0 {
                if has_surface(view) {
                    let pick_base =
                        u32::try_from(offset).map_err(|_| "scene exceeds GPU pick capacity")?;
                    if prepare_surface(&mut self.renderer, device, queue, view, pick_base)? {
                        surfaces.push((view, pick_base));
                    }
                }
                offset += view.pick_slots();
            }
            self.renderer.prepare_frame(
                queue,
                targets,
                image.camera,
                image.center,
                image.style,
                None,
            )?;
            Self::finish_surfaces(&mut self.renderer, device, queue, targets, surfaces)?;

            let mut encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            self.renderer
                .encode_transparent(device, &mut encoder, targets);
            let pixels = read_pixels(device, queue, encoder, targets.color())?;
            if let Some(issue) = self.renderer.take_render_issue(device, queue) {
                return Err(issue);
            }
            Ok(pixels)
        })();
        self.renderer.clear_scene();
        result
    }

    fn finish_surfaces(
        renderer: &mut Renderer,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        targets: &mut Targets,
        mut surfaces: Vec<(RenderObject<'_>, u32)>,
    ) -> Result<(), String> {
        // Generated surfaces may resize their output buffer. Finish the
        // extraction before copying the final image.
        let started = Instant::now();
        while !surfaces.is_empty() || renderer.volume_status_pending() {
            if started.elapsed() >= TIMEOUT {
                return Err("GPU surface extraction timed out".into());
            }
            let mut encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            renderer.encode_transparent(device, &mut encoder, targets);
            wait(device, Some(queue.submit([encoder.finish()])))?;
            if let Some(issue) = renderer.take_render_issue(device, queue) {
                return Err(issue);
            }
            let mut pending = Vec::new();
            for (view, pick_base) in surfaces {
                match renderer.poll_surface(device, queue, view.node) {
                    Some(Ok(SurfaceProgress::Ready(_))) => {}
                    Some(Err(SurfaceError::Budget(error))) => {
                        let spacing = renderer
                            .surface_spacing(view.node)
                            .and_then(coarser_surface_spacing)
                            .ok_or(error)?;
                        let style = Style {
                            surface_spacing: spacing,
                            ..view.style.clone()
                        };
                        let retry = RenderObject {
                            style: &style,
                            ..view
                        };
                        renderer.clear_surface(view.node);
                        if prepare_surface(renderer, device, queue, retry, pick_base)? {
                            pending.push((view, pick_base));
                        }
                    }
                    Some(Err(error)) => return Err(error.to_string()),
                    Some(Ok(SurfaceProgress::Resized)) | None => {
                        pending.push((view, pick_base));
                    }
                }
            }
            surfaces = pending;
        }
        Ok(())
    }
}

pub fn validate_size([width, height]: [u32; 2]) -> Result<(), String> {
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(format!(
            "invalid PNG dimensions {width} × {height}, expected positive dimensions with at most {MAX_PIXELS} total pixels"
        ));
    }
    Ok(())
}

pub fn request_device(
    optional_features: wgpu::Features,
) -> Result<(wgpu::Adapter, wgpu::Device, wgpu::Queue), String> {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle().with_env());
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .map_err(|error| format!("no windowless wgpu adapter: {error}"))?;
    let limits = wgpu::Limits {
        max_texture_dimension_2d: adapter.limits().max_texture_dimension_2d,
        ..Default::default()
    };
    let descriptor = wgpu::DeviceDescriptor {
        label: Some("AXMol offscreen renderer"),
        required_features: adapter.features() & optional_features,
        required_limits: limits,
        ..Default::default()
    };
    let (device, queue) =
        pollster::block_on(adapter.request_device(&descriptor)).map_err(|error| {
            format!(
                "cannot open {} device: {error}",
                adapter.get_info().backend.to_str()
            )
        })?;
    Ok((adapter, device, queue))
}

pub fn wait(
    device: &wgpu::Device,
    submission_index: Option<wgpu::SubmissionIndex>,
) -> Result<(), String> {
    device
        .poll(wgpu::PollType::Wait {
            submission_index,
            timeout: Some(TIMEOUT),
        })
        .map_err(|error| format!("GPU did not finish the render: {error}"))?;
    Ok(())
}

fn checked_gpu<T>(
    device: &wgpu::Device,
    operation: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let filters = [
        wgpu::ErrorFilter::OutOfMemory,
        wgpu::ErrorFilter::Internal,
        wgpu::ErrorFilter::Validation,
    ];
    let scopes = filters.map(|filter| device.push_error_scope(filter));
    let result = operation();
    let mut gpu_error = None;
    for scope in scopes.into_iter().rev() {
        if let Some(error) = pollster::block_on(scope.pop()) {
            gpu_error = Some(format!("wgpu PNG rendering failed: {error}"));
        }
    }
    gpu_error.map_or(result, Err)
}

fn has_surface(view: RenderObject<'_>) -> bool {
    view.molecule
        .has_representation(view.style, Representation::Surface)
}

fn prepare_surface(
    renderer: &mut Renderer,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    view: RenderObject<'_>,
    pick_base: u32,
) -> Result<bool, String> {
    let cancel = crate::jobs::Cancellation::default();
    let mut style = view.style.clone();
    let pending = loop {
        match SurfaceGeometry::prepare(view.molecule, style.clone(), &cancel)
            .map_err(|error| error.to_string())?
        {
            SurfaceGeometry::Mesh(Some(mesh)) => {
                match renderer.upload_surface(device, view.node, &mesh) {
                    Ok(()) => break true,
                    Err(SurfaceError::Budget(error)) => {
                        style.surface_spacing =
                            coarser_surface_spacing(mesh.grid.spacing).ok_or(error)?;
                    }
                    Err(error) => return Err(error.to_string()),
                }
            }
            SurfaceGeometry::Dots(Some(dots)) => {
                renderer.upload_surface_dots(device, view.node, &dots)?;
                break false;
            }
            _ => return Ok(false),
        }
    };
    renderer.upload_surface_materials(
        device,
        queue,
        view.node,
        SurfaceDrawOptions {
            mode: view.style.surface_draw_mode,
            opacity: view.style.surface_opacity,
            pick_base,
        },
        &render_data::object_surface_materials(view.molecule, view.style),
    )?;
    Ok(pending)
}

/// Reads an 8-bit color target in RGBA order, preserving its alpha.
pub fn read_pixels(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    mut encoder: wgpu::CommandEncoder,
    texture: &wgpu::Texture,
) -> Result<Vec<u8>, String> {
    let bgra = match texture.format() {
        wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => false,
        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb => true,
        format => return Err(format!("cannot read PNG pixels from {format:?}")),
    };
    let size = [texture.width(), texture.height()];
    let row = size[0] * 4;
    let stride = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer_size = u64::from(stride) * u64::from(size[1]);
    if buffer_size > device.limits().max_buffer_size {
        return Err("PNG readback exceeds the GPU buffer limit".into());
    }
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("AXMol PNG readback"),
        size: buffer_size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(stride),
                rows_per_image: None,
            },
        },
        extent(size),
    );
    let submission = queue.submit([encoder.finish()]);
    let (sender, receiver) = mpsc::channel();
    buffer.map_async(wgpu::MapMode::Read, .., move |result| {
        let _ = sender.send(result);
    });
    wait(device, Some(submission))?;
    receiver
        .recv_timeout(TIMEOUT)
        .map_err(|error| format!("GPU readback did not complete: {error}"))?
        .map_err(|error| format!("cannot map GPU readback: {error}"))?;
    let mapped = buffer
        .get_mapped_range(..)
        .map_err(|error| error.to_string())?;
    let mut pixels = Vec::with_capacity(row as usize * size[1] as usize);
    for padded_row in mapped.chunks_exact(stride as usize) {
        pixels.extend_from_slice(&padded_row[..row as usize]);
    }
    drop(mapped);
    buffer.unmap();
    if bgra {
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
    }
    Ok(pixels)
}

pub fn straight_alpha(rgba: &mut [u8]) {
    for [red, green, blue, alpha] in rgba.as_chunks_mut::<4>().0 {
        let alpha = u16::from(*alpha);
        if alpha == 0 {
            [*red, *green, *blue] = [0; 3];
        } else if alpha < 255 {
            for channel in [red, green, blue] {
                let value = (u16::from(*channel) * 255 + alpha / 2) / alpha;
                *channel = u8::try_from(value).unwrap_or(255);
            }
        }
    }
}

pub fn write_rgba_png(path: &Path, [width, height]: [u32; 2], rgba: &[u8]) -> std::io::Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    let mut encoder = png::Encoder::new(file.as_file_mut(), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    // The shared Rgba8Unorm color attachment stores display-encoded RGB.
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(rgba)?;
    writer.finish()?;
    file.persist(path)?;
    Ok(())
}
